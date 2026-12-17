// The proxy that a sandbox reaches the network through.  The daemon runs one
// per sandbox, on a Unix socket only that sandbox sees, so the socket says
// which sandbox is asking.  It also answers http://git.gbx/, the sandbox's
// git remote (remote.rs).
// SPDX-License-Identifier: MIT

use std::collections::HashMap;
use std::convert::Infallible;
use std::fs;
use std::io::{self, Write};
use std::net::{IpAddr, SocketAddr};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::task::{ready, Context, Poll};
use std::time::{Duration, Instant};

use bytes::Bytes;
use http_body_util::combinators::UnsyncBoxBody;
use http_body_util::{BodyExt, Empty, Full};
use hyper::body::{Frame, Incoming, SizeHint};
use hyper::client::conn::http1::SendRequest;
use hyper::header::{HeaderMap, HeaderName, HeaderValue};
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode, Uri};
use hyper_util::rt::TokioIo;
use regex::Regex;
use rustls::pki_types::ServerName;
use serde_json::{json, Map, Value};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpStream, UnixListener};
use tokio::task::AbortHandle;

use crate::certs::{load_ca, Leaves};
use crate::codex;
use crate::config::REMOTE_HOST;
use crate::headers::{end_to_end, inject_secrets, Headers};
use crate::policy::{addr_bytes, compile_rules, decide, is_ip, login_rules, Decision};
use crate::services::{scope_for, services_for, Scope};
use crate::store::{load_policy, load_secrets, save_secrets};
use crate::util::now_iso;

/// Called after a push with the branches it changed:
/// [{ branch, from, to }], from/to being SHAs or null.
pub type OnPush = Arc<dyn Fn(Vec<Value>) + Send + Sync>;

/// The git remote a sandbox pushes to.
#[derive(Clone)]
pub struct Remote {
    /// The repository's (common) git directory.
    pub git_dir: String,
    pub on_push: OnPush,
}

pub struct ProxyOptions {
    pub state: PathBuf,
    /// The sandbox: its network log is STATE/NAME/network.log.
    pub name: String,
    /// --no-network: deny everything.
    pub offline: bool,
    /// Decrypt all HTTPS (not only that which gets secrets).
    pub inspect: bool,
    /// A login sandbox for this service: only its login hosts, no secrets.
    pub login: Option<String>,
    pub agent: String,
    pub remote: Option<Remote>,
    /// The port of the UI, which no rule can open.
    pub ui_port: Option<u16>,
}

pub type BoxError = Box<dyn std::error::Error + Send + Sync>;
/// The bodies the proxy sends, both ways.
pub type Body = UnsyncBoxBody<Bytes, BoxError>;

pub struct Proxy {
    inner: Arc<Inner>,
}

/// A listening proxy; closing (or dropping) it stops accepting connections.
/// Connections already open are served to their end.
pub struct ProxyHandle {
    task: AbortHandle,
    socket: PathBuf,
    /// The socket file's device and inode, so that only ours is removed.
    id: (u64, u64),
    closed: AtomicBool,
}

/// Where a connection was allowed to go: the address is the one that was
/// checked, and the only one connected to.
#[derive(Clone)]
struct Target {
    host: String,
    port: u16,
    address: IpAddr,
    rule: String,
}

type PoolKey = (bool, String, IpAddr, u16);
type Pool = Arc<Mutex<HashMap<PoolKey, Vec<(SendRequest<Body>, Instant)>>>>;

/// Idle upstream connections are kept this long, and this many per host.
const IDLE: Duration = Duration::from_secs(60);
const IDLE_PER_HOST: usize = 8;

struct Inner {
    state: PathBuf,
    name: String,
    offline: bool,
    inspect: bool,
    login: Option<String>,
    remote: Option<Remote>,
    ui_port: Option<u16>,
    scope: Scope,
    log_file: PathBuf,
    writes: AtomicU64,
    log_lock: Mutex<()>,
    leaves: Leaves,
    ca_pem: String,
    tls: Arc<rustls::ClientConfig>,
    pool: Pool,
}

trait Io: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Io for T {}

fn empty() -> Body {
    Empty::new().map_err(|e: Infallible| match e {}).boxed_unsync()
}

fn full(data: impl Into<Bytes>) -> Body {
    Full::new(data.into()).map_err(|e: Infallible| match e {}).boxed_unsync()
}

/// A plain-text answer.
pub(crate) fn text(status: StatusCode, body: &str) -> Response<Body> {
    let mut res = Response::new(full(body.to_string()));
    *res.status_mut() = status;
    if !body.is_empty() {
        res.headers_mut().insert("content-type", HeaderValue::from_static("text/plain"));
    }
    res
}

/// A header value from text that may not be one.
fn header_value(text: &str) -> HeaderValue {
    HeaderValue::from_str(text).unwrap_or_else(|_| {
        let clean: String = text.chars().map(|c| if c == '\t' || (' '..='~').contains(&c) { c } else { '?' }).collect();
        HeaderValue::from_str(&clean).unwrap_or(HeaderValue::from_static("gbx"))
    })
}

/// A refusal, with the reason in a header for programs and in the body for
/// people.
fn refuse(status: StatusCode, reason: &str, close: bool) -> Response<Body> {
    let mut res = text(status, &format!("gbx: {reason}\n"));
    res.headers_mut().insert("x-gbx-reason", header_value(reason));
    if close {
        res.headers_mut().insert("connection", HeaderValue::from_static("close"));
    }
    res
}

/// A refused CONNECT or upgrade: the connection ends with it.
fn reject(status: StatusCode, reason: &str) -> Response<Body> {
    refuse(status, reason, true)
}

fn bad_gateway(host: &str, port: u16, message: &str) -> Response<Body> {
    text(StatusCode::BAD_GATEWAY, &format!("gbx: {host}:{port}: {message}\n"))
}

fn hint(host: &str, port: u16, reason: &str) -> String {
    if reason == "not allowed by policy" {
        let what = if port == 443 || port == 80 { host.to_string() } else { format!("{host}:{port}") };
        format!("{host}:{port} {reason}; allow {what} in the gbx UI (Network tab)")
    } else {
        format!("{host}:{port} {reason}")
    }
}

fn parse_target(text: &str, default_port: u16) -> Option<(String, u16)> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"^(?:\[([^\]]+)\]|([^:\[\]]+))(?::(\d+))?$").unwrap());
    let c = re.captures(text)?;
    let port = match c.get(3) {
        Some(p) => p.as_str().parse::<u32>().ok().filter(|p| (1..=65535).contains(p))? as u16,
        None => default_port,
    };
    let host = c.get(1).or(c.get(2))?.as_str().to_lowercase();
    Some((host.strip_suffix('.').unwrap_or(&host).to_string(), port))
}

/// Loopback addresses, which the UI listens on.
fn is_loopback(address: &IpAddr) -> bool {
    let b = addr_bytes(address);
    if b.len() == 4 { b[0] == 127 } else { b.iter().enumerate().all(|(i, x)| *x == u8::from(i == 15)) }
}

/// Header values as Node gives them: bytes as Latin-1.
fn latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| b as char).collect()
}

fn unlatin1(text: &str) -> Vec<u8> {
    if text.chars().all(|c| (c as u32) < 256) { text.chars().map(|c| c as u8).collect() } else { text.as_bytes().to_vec() }
}

fn header_pairs(headers: &HeaderMap) -> Headers {
    headers.iter().map(|(n, v)| (n.as_str().to_string(), latin1(v.as_bytes()))).collect()
}

/// The pairs as a header map.  Names are lower case there; hyper writes
/// them as they came in (preserve_header_case), from the case map that the
/// request or response carries along in its extensions.
fn header_map(pairs: &[(String, String)]) -> HeaderMap {
    let mut map = HeaderMap::new();
    for (n, v) in pairs {
        if let (Ok(n), Ok(v)) = (HeaderName::from_bytes(n.as_bytes()), HeaderValue::from_bytes(&unlatin1(v))) {
            map.append(n, v);
        }
    }
    map
}

/// Whether Node would have emitted 'upgrade' for REQ.
fn is_upgrade<B>(req: &Request<B>) -> bool {
    req.headers().contains_key("upgrade")
        && req.headers().get_all("connection").iter()
            .any(|v| latin1(v.as_bytes()).split(',').any(|t| t.trim().eq_ignore_ascii_case("upgrade")))
}

fn server_name(host: &str) -> Result<ServerName<'static>, String> {
    if is_ip(host) != 0 {
        let ip: IpAddr = host.split('%').next().unwrap_or("").parse().map_err(|_| format!("bad address {host}"))?;
        return Ok(ServerName::IpAddress(ip.into()));
    }
    ServerName::try_from(host.to_string()).map_err(|e| e.to_string())
}

/// Told the bytes a body counted, and the error that ended it if any.
type OnEnd = Box<dyn FnOnce(u64, Option<String>) + Send>;

/// A body that counts the bytes going through it, and says how many when it
/// ends (or is dropped: a client that goes away still gets its request
/// logged).
struct Counted {
    inner: Incoming,
    count: Arc<AtomicU64>,
    error: Option<String>,
    on_end: Option<OnEnd>,
}

impl Counted {
    fn new(inner: Incoming, count: Arc<AtomicU64>, on_end: Option<OnEnd>) -> Counted {
        Counted { inner, count, error: None, on_end }
    }

    fn finish(&mut self) {
        if let Some(f) = self.on_end.take() {
            f(self.count.load(Ordering::Relaxed), self.error.take());
        }
    }
}

impl hyper::body::Body for Counted {
    type Data = Bytes;
    type Error = BoxError;

    fn poll_frame(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Result<Frame<Bytes>, BoxError>>> {
        let this = &mut *self;
        match ready!(Pin::new(&mut this.inner).poll_frame(cx)) {
            Some(Ok(frame)) => {
                if let Some(data) = frame.data_ref() {
                    this.count.fetch_add(data.len() as u64, Ordering::Relaxed);
                }
                Poll::Ready(Some(Ok(frame)))
            }
            Some(Err(e)) => {
                this.error = Some(e.to_string());
                this.finish();
                Poll::Ready(Some(Err(e.into())))
            }
            None => {
                this.finish();
                Poll::Ready(None)
            }
        }
    }

    fn is_end_stream(&self) -> bool {
        self.inner.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.inner.size_hint()
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        self.finish();
    }
}

/// Copy R to W, counting, and end W when R ends.
async fn copy_counting<R, W>(r: &mut R, w: &mut W, count: &mut u64) -> io::Result<()>
where R: AsyncRead + Unpin, W: AsyncWrite + Unpin {
    let mut buf = vec![0u8; 16384];
    loop {
        let n = r.read(&mut buf).await?;
        if n == 0 {
            return w.shutdown().await;
        }
        *count += n as u64;
        w.write_all(&buf[..n]).await?;
    }
}

/// Pipe A and B into each other until both ends are done, or one fails; the
/// bytes that went from A to B, and from B to A.
async fn pipe<A, B>(a: A, b: B) -> (u64, u64)
where A: AsyncRead + AsyncWrite, B: AsyncRead + AsyncWrite {
    let (mut ar, mut aw) = tokio::io::split(a);
    let (mut br, mut bw) = tokio::io::split(b);
    let (mut sent, mut received) = (0, 0);
    let _ = tokio::try_join!(copy_counting(&mut ar, &mut bw, &mut sent), copy_counting(&mut br, &mut aw, &mut received));
    (sent, received)
}

/// Headers go out as they came in; those of our own making, and any added,
/// in Title-Case as Node writes them.  A client may half-close while it
/// waits for the answer.
fn server() -> hyper::server::conn::http1::Builder {
    let mut b = hyper::server::conn::http1::Builder::new();
    b.preserve_header_case(true).title_case_headers(true).half_close(true);
    b
}

fn entry(pairs: Value) -> Map<String, Value> {
    match pairs {
        Value::Object(m) => m,
        _ => Map::new(),
    }
}

impl Proxy {
    /// Load (or create) the state directory's CA.
    pub fn new(opts: ProxyOptions) -> io::Result<Proxy> {
        let ca = Arc::new(load_ca(&opts.state)?);
        let ca_pem = ca.cert_pem().to_string();
        let leaves = Leaves::new(ca)?;
        let roots = rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
        let mut tls = rustls::ClientConfig::builder_with_provider(crate::certs::provider())
            .with_safe_default_protocol_versions().map_err(io::Error::other)?
            .with_root_certificates(roots)
            .with_no_client_auth();
        tls.alpn_protocols = vec![b"http/1.1".to_vec()];
        Ok(Proxy {
            inner: Arc::new(Inner {
                scope: scope_for(&opts.agent),
                log_file: opts.state.join(&opts.name).join("network.log"),
                state: opts.state,
                name: opts.name,
                offline: opts.offline,
                inspect: opts.inspect,
                login: opts.login.filter(|l| !l.is_empty()),
                remote: opts.remote,
                ui_port: opts.ui_port,
                writes: AtomicU64::new(0),
                log_lock: Mutex::new(()),
                leaves,
                ca_pem,
                tls: Arc::new(tls),
                pool: Arc::new(Mutex::new(HashMap::new())),
            }),
        })
    }

    /// The CA certificate, PEM, which sandboxes trust.
    pub fn ca_cert_pem(&self) -> String {
        self.inner.ca_pem.clone()
    }

    /// Serve on a new Unix socket at SOCKET (removed first if it exists).
    pub async fn listen(self, socket: &Path) -> io::Result<ProxyHandle> {
        match fs::remove_file(socket) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        let listener = UnixListener::bind(socket)?;
        let meta = fs::metadata(socket)?;
        let inner = self.inner;
        let task = tokio::spawn(async move {
            loop {
                match listener.accept().await {
                    Ok((stream, _)) => {
                        let inner = inner.clone();
                        tokio::spawn(async move {
                            let svc = service_fn(move |req| {
                                let inner = inner.clone();
                                async move { Ok::<_, Infallible>(inner.handle(req).await) }
                            });
                            let _ = server().serve_connection(TokioIo::new(stream), svc).with_upgrades().await;
                        });
                    }
                    // Out of file descriptors, say: wait a little.
                    Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
                }
            }
        });
        Ok(ProxyHandle { task: task.abort_handle(), socket: socket.to_path_buf(), id: (meta.dev(), meta.ino()),
                         closed: AtomicBool::new(false) })
    }
}

impl ProxyHandle {
    pub fn close(&self) {
        if self.closed.swap(true, Ordering::SeqCst) {
            return;
        }
        self.task.abort();
        if fs::metadata(&self.socket).is_ok_and(|m| (m.dev(), m.ino()) == self.id) {
            let _ = fs::remove_file(&self.socket);
        }
    }
}

impl Drop for ProxyHandle {
    fn drop(&mut self) {
        self.close();
    }
}

impl Inner {
    fn log(&self, entry: Map<String, Value>) {
        let mut line = Map::new();
        line.insert("time".into(), Value::String(now_iso()));
        line.insert("sandbox".into(), Value::String(self.name.clone()));
        line.extend(entry);
        let mut text = Value::Object(line).to_string();
        text.push('\n');
        let _guard = self.log_lock.lock().unwrap_or_else(|e| e.into_inner());
        if self.writes.fetch_add(1, Ordering::Relaxed) % 1000 == 0
            && fs::metadata(&self.log_file).is_ok_and(|m| m.len() > 10_000_000) {
            let mut old = self.log_file.clone().into_os_string();
            old.push(".1");
            let _ = fs::rename(&self.log_file, old);
        }
        // Best effort.
        if let Ok(mut f) = fs::OpenOptions::new().append(true).create(true).open(&self.log_file) {
            let _ = f.write_all(text.as_bytes());
        }
    }

    async fn decide(&self, host: &str, port: u16) -> Decision {
        if self.offline {
            return Decision::deny("network disabled (--no-network)");
        }
        let rules = match &self.login {
            Some(login) => login_rules(login),
            None => match load_policy(&self.state).map_err(|e| e.to_string())
                .and_then(|p| compile_rules(&p, &self.name, &[], &self.scope.deny)) {
                Ok(rules) => rules,
                Err(e) => return Decision::deny(format!("bad policy file: {e}")),
            },
        };
        let d = decide(&rules, host, port).await;
        if d.allow && self.ui_port == Some(port) && d.address.as_ref().is_some_and(is_loopback) {
            return Decision::deny("the gbx UI is never reachable from sandboxes");
        }
        d
    }

    async fn handle(self: Arc<Self>, req: Request<Incoming>) -> Response<Body> {
        if req.method() == Method::CONNECT {
            self.connect(req).await
        } else if is_upgrade(&req) {
            self.http_upgrade(req).await
        } else {
            self.http_request(req).await
        }
    }

    async fn connect(self: Arc<Self>, req: Request<Incoming>) -> Response<Body> {
        let text = req.uri().authority().map(|a| a.to_string()).unwrap_or_else(|| req.uri().to_string());
        let Some((host, port)) = parse_target(&text, 443) else { return reject(StatusCode::BAD_REQUEST, "bad CONNECT target") };
        let d = self.decide(&host, port).await;
        let Some(address) = d.address.filter(|_| d.allow) else {
            self.log(entry(json!({ "decision": "deny", "rule": d.reason, "host": host, "port": port, "kind": "tunnel" })));
            return reject(StatusCode::FORBIDDEN, &hint(&host, port, &d.reason));
        };
        let secrets = load_secrets(&self.state);
        let services = if self.login.is_some() { vec![] } else { services_for(&secrets, &host, &self.scope) };
        let t = Target { host, port, address, rule: d.reason };
        let upgrade = hyper::upgrade::on(req);
        let established = || {
            let mut res = Response::new(empty());
            res.extensions_mut().insert(hyper::ext::ReasonPhrase::from_static(b"Connection Established"));
            res
        };
        if t.port == 443 && (self.inspect || !services.is_empty()) {
            tokio::spawn(async move {
                if let Ok(client) = upgrade.await {
                    self.mitm(TokioIo::new(client), t).await;
                }
            });
            return established();
        }
        let tunnel = entry(json!({ "decision": "allow", "rule": t.rule, "host": t.host, "port": t.port, "kind": "tunnel",
                                   "address": t.address.to_string() }));
        let upstream = match TcpStream::connect(SocketAddr::new(t.address, t.port)).await {
            Ok(s) => s,
            Err(e) => {
                let mut tunnel = tunnel;
                tunnel.extend(entry(json!({ "sent": 0, "received": 0, "error": "connect failed" })));
                self.log(tunnel);
                return reject(StatusCode::BAD_GATEWAY, &format!("{}:{}: {e}", t.host, t.port));
            }
        };
        tokio::spawn(async move {
            let (sent, received) = match upgrade.await {
                Ok(client) => pipe(TokioIo::new(client), upstream).await,
                Err(_) => (0, 0),
            };
            let mut tunnel = tunnel;
            tunnel.extend(entry(json!({ "sent": sent, "received": received })));
            self.log(tunnel);
        });
        established()
    }

    /// Decrypt a tunnel with a certificate for its host, and serve the
    /// HTTP/1.1 inside.
    async fn mitm<S: AsyncRead + AsyncWrite + Unpin + Send + 'static>(self: Arc<Self>, client: S, t: Target) {
        let Ok(leaf) = self.leaves.get(&t.host) else { return };
        let Ok(tls) = tokio_rustls::TlsAcceptor::from(leaf.config.clone()).accept(client).await else { return };
        let svc = service_fn(move |req| {
            let (this, t) = (self.clone(), t.clone());
            async move {
                Ok::<_, Infallible>(if is_upgrade(&req) {
                    this.upgrade(req, t, true, "https").await
                } else {
                    this.forward(req, t, true, "https").await
                })
            }
        });
        let _ = server().serve_connection(TokioIo::new(tls), svc).with_upgrades().await;
    }

    /// The request line's target, the headers to send upstream and the
    /// services whose secrets they get.  Secrets are only injected into
    /// decrypted HTTPS, and never in a login session.
    fn prepare<B>(&self, req: &Request<B>, t: &Target, secure: bool, keep_upgrade: bool) -> (String, Headers, Vec<String>) {
        let secrets = load_secrets(&self.state);
        let services = if secure && self.login.is_none() { services_for(&secrets, &t.host, &self.scope) } else { vec![] };
        let target = if secure {
            req.uri().to_string()
        } else {
            match url::Url::parse(&req.uri().to_string()) {
                Ok(url) => match url.query() {
                    Some(q) => format!("{}?{q}", url.path()),
                    None => url.path().to_string(),
                },
                Err(_) => req.uri().path_and_query().map_or("/".into(), |p| p.to_string()),
            }
        };
        let mut headers = inject_secrets(&end_to_end(&header_pairs(req.headers()), keep_upgrade), &secrets, &services);
        if !headers.iter().any(|(n, _)| n.eq_ignore_ascii_case("host")) {
            let host = if t.host.contains(':') { format!("[{}]", t.host) } else { t.host.clone() };
            let default = if secure { 443 } else { 80 };
            headers.insert(0, ("Host".into(), if t.port == default { host } else { format!("{host}:{}", t.port) }));
        }
        (target, headers, services)
    }

    /// An HTTP/1.1 connection to the target: TCP to the address decided on,
    /// and for HTTPS, TLS with the host's name, verified as usual.
    async fn handshake(&self, t: &Target, secure: bool) -> Result<SendRequest<Body>, String> {
        let tcp = TcpStream::connect(SocketAddr::new(t.address, t.port)).await.map_err(|e| e.to_string())?;
        let _ = tcp.set_nodelay(true);
        let io: Box<dyn Io> = if secure {
            let name = server_name(&t.host)?;
            Box::new(tokio_rustls::TlsConnector::from(self.tls.clone()).connect(name, tcp).await.map_err(|e| e.to_string())?)
        } else {
            Box::new(tcp)
        };
        let (sender, conn) = hyper::client::conn::http1::Builder::new()
            .preserve_header_case(true)
            .title_case_headers(true)
            .handshake(TokioIo::new(io)).await.map_err(|e| e.to_string())?;
        tokio::spawn(async move {
            let _ = conn.with_upgrades().await;
        });
        Ok(sender)
    }

    /// Send REQ to the target on an idle connection if there is one (as
    /// Node's keep-alive agent), else on a new one.
    async fn send(&self, t: &Target, secure: bool, mut req: Request<Body>) -> Result<Response<Incoming>, String> {
        let key: PoolKey = (secure, t.host.clone(), t.address, t.port);
        loop {
            let idle = {
                let mut pool = self.pool.lock().unwrap();
                let list = pool.entry(key.clone()).or_default();
                let mut found = None;
                while let Some((sender, since)) = list.pop() {
                    if sender.is_ready() && since.elapsed() < IDLE {
                        found = Some(sender);
                        break;
                    }
                }
                found
            };
            let reused = idle.is_some();
            let mut sender = match idle {
                Some(s) => s,
                None => self.handshake(t, secure).await?,
            };
            match sender.try_send_request(req).await {
                Ok(res) => {
                    let pool = self.pool.clone();
                    tokio::spawn(async move {
                        // Ready again once the response has been read.
                        if sender.ready().await.is_ok() {
                            let mut pool = pool.lock().unwrap();
                            let list = pool.entry(key).or_default();
                            if list.len() < IDLE_PER_HOST {
                                list.push((sender, Instant::now()));
                            }
                        }
                    });
                    return Ok(res);
                }
                // An idle connection the server closed: try a new one.
                Err(mut e) => match e.take_message() {
                    Some(r) if reused => req = r,
                    _ => return Err(e.into_error().to_string()),
                },
            }
        }
    }

    fn upstream_request(parts: hyper::http::request::Parts, target: &str, headers: &Headers, body: Body) -> Option<Request<Body>> {
        let mut up = Request::new(body);
        *up.method_mut() = parts.method;
        *up.uri_mut() = target.parse::<Uri>().ok()?;
        *up.headers_mut() = header_map(headers);
        *up.extensions_mut() = parts.extensions;
        Some(up)
    }

    async fn forward(self: Arc<Self>, req: Request<Incoming>, t: Target, secure: bool, kind: &str) -> Response<Body> {
        if self.is_codex_refresh(&req, &t, secure) {
            return self.codex_refresh(req, t).await;
        }
        let (target, headers, services) = self.prepare(&req, &t, secure, false);
        let mut e = entry(json!({ "decision": "allow", "rule": t.rule, "host": t.host, "port": t.port, "kind": kind,
                                  "method": req.method().as_str(), "path": target.split('?').next() }));
        if !services.is_empty() {
            e.insert("secrets".into(), json!(services));
        }
        let (parts, body) = req.into_parts();
        let sent = Arc::new(AtomicU64::new(0));
        let body = Counted::new(body, sent.clone(), None).boxed_unsync();
        let Some(up) = Self::upstream_request(parts, &target, &headers, body) else {
            return refuse(StatusCode::BAD_REQUEST, "bad request target", false);
        };
        match self.send(&t, secure, up).await {
            Err(err) => {
                e.extend(entry(json!({ "sent": sent.load(Ordering::Relaxed), "error": err })));
                self.log(e);
                bad_gateway(&t.host, t.port, &err)
            }
            Ok(res) => {
                let (p, body) = res.into_parts();
                let status = p.status.as_u16();
                let this = self.clone();
                let on_end = Box::new(move |bytes: u64, error: Option<String>| {
                    e.extend(entry(json!({ "status": status, "sent": sent.load(Ordering::Relaxed), "bytes": bytes })));
                    if let Some(error) = error {
                        e.insert("error".into(), Value::String(error));
                    }
                    this.log(e);
                });
                let mut out = Response::new(Counted::new(body, Arc::new(AtomicU64::new(0)), Some(on_end)).boxed_unsync());
                *out.status_mut() = p.status;
                *out.headers_mut() = header_map(&end_to_end(&header_pairs(&p.headers), false));
                *out.extensions_mut() = p.extensions;
                out
            }
        }
    }

    async fn upgrade(self: Arc<Self>, mut req: Request<Incoming>, t: Target, secure: bool, kind: &str) -> Response<Body> {
        let (target, headers, services) = self.prepare(&req, &t, secure, true);
        let mut e = entry(json!({ "decision": "allow", "rule": t.rule, "host": t.host, "port": t.port, "kind": kind,
                                  "method": req.method().as_str(), "path": target.split('?').next(),
                                  "upgrade": req.headers().get("upgrade").map(|v| latin1(v.as_bytes())) }));
        if !services.is_empty() {
            e.insert("secrets".into(), json!(services));
        }
        self.log(e);
        let client = hyper::upgrade::on(&mut req);
        let (parts, body) = req.into_parts();
        let body = body.map_err(BoxError::from).boxed_unsync();
        let Some(up) = Self::upstream_request(parts, &target, &headers, body) else {
            return reject(StatusCode::BAD_REQUEST, "bad request target");
        };
        let mut sender = match self.handshake(&t, secure).await {
            Ok(s) => s,
            Err(err) => return bad_gateway(&t.host, t.port, &err),
        };
        let mut res = match sender.send_request(up).await {
            Ok(r) => r,
            Err(err) => return bad_gateway(&t.host, t.port, &err.to_string()),
        };
        if res.status() == StatusCode::SWITCHING_PROTOCOLS {
            let upstream = hyper::upgrade::on(&mut res);
            tokio::spawn(async move {
                if let (Ok(a), Ok(b)) = tokio::join!(client, upstream) {
                    pipe(TokioIo::new(a), TokioIo::new(b)).await;
                }
            });
        }
        // The answer goes back as it came, Connection and Upgrade included.
        res.map(|b| b.map_err(BoxError::from).boxed_unsync())
    }

    /// Codex's token refresh: the one request whose body and answer carry
    /// tokens.
    fn is_codex_refresh<B>(&self, req: &Request<B>, t: &Target, secure: bool) -> bool {
        secure && self.login.is_none() && t.host == "auth.openai.com" && req.method() == Method::POST
            && req.uri().to_string().split('?').next() == Some("/oauth/token")
            && self.scope.services.as_ref().is_some_and(|s| s.contains("codex"))
            && codex::is_codex(load_secrets(&self.state).get("codex"))
    }

    /// Send the real refresh token, keep the new tokens on the host, and give
    /// the sandbox placeholders for them.
    async fn codex_refresh(self: Arc<Self>, req: Request<Incoming>, t: Target) -> Response<Body> {
        let mut e = entry(json!({ "decision": "allow", "rule": t.rule, "host": t.host, "port": t.port, "kind": "https",
                                  "method": req.method().as_str(), "path": "/oauth/token", "secrets": ["codex"] }));
        let fail = |mut e: Map<String, Value>, message: &str| {
            e.insert("error".into(), Value::String(message.to_string()));
            self.log(e);
            bad_gateway(&t.host, t.port, message)
        };
        let (target, injected, _) = self.prepare(&req, &t, true, false);
        let (parts, body) = req.into_parts();
        let body = match body.collect().await {
            Ok(b) => b.to_bytes(),
            Err(err) => return fail(e, &err.to_string()),
        };
        let secret = load_secrets(&self.state).get("codex").cloned();
        let Some(secret) = secret.filter(|s| codex::is_codex(Some(s))) else { return fail(e, "no codex login stored") };
        let body = codex::refresh_request(&String::from_utf8_lossy(&body), &secret);
        let mut headers: Headers = vec![("Content-Length".into(), body.len().to_string()), ("Accept-Encoding".into(), "identity".into())];
        headers.extend(injected.into_iter().filter(|(n, _)| !["content-length", "accept-encoding"].contains(&n.to_lowercase().as_str())));
        let Some(up) = Self::upstream_request(parts, &target, &headers, full(body)) else { return fail(e, "bad request target") };
        let res = match self.send(&t, true, up).await {
            Ok(r) => r,
            Err(err) => return fail(e, &err),
        };
        let (p, body) = res.into_parts();
        let mut answer = match body.collect().await {
            Ok(b) => b.to_bytes(),
            Err(err) => return fail(e, &err.to_string()),
        };
        if p.status == StatusCode::OK {
            let Some((stored, given)) = codex::refresh_response(&String::from_utf8_lossy(&answer), &secret) else {
                return fail(e, "unexpected answer to the token refresh");
            };
            let mut secrets = load_secrets(&self.state);
            secrets.insert("codex".into(), stored);
            let _ = save_secrets(&self.state, &secrets);
            answer = Bytes::from(given);
        }
        let mut out: Headers = vec![("Content-Length".into(), answer.len().to_string())];
        out.extend(end_to_end(&header_pairs(&p.headers), false).into_iter()
            .filter(|(n, _)| !["content-length", "content-encoding", "transfer-encoding"].contains(&n.to_lowercase().as_str())));
        e.extend(entry(json!({ "status": p.status.as_u16(), "bytes": answer.len() })));
        self.log(e);
        let mut res = Response::new(full(answer));
        *res.status_mut() = p.status;
        *res.headers_mut() = header_map(&out);
        *res.extensions_mut() = p.extensions;
        res
    }

    /// An absolute-form request's target, if allowed; else the status and
    /// reason to refuse it with.
    async fn plain_target<B>(&self, req: &Request<B>) -> Result<Target, (StatusCode, String)> {
        let bad = |reason: String| Err((StatusCode::BAD_REQUEST, reason));
        let Ok(url) = url::Url::parse(&req.uri().to_string()) else { return bad("not a proxy request".into()) };
        if url.scheme() != "http" {
            return bad(format!("unsupported scheme {}:", url.scheme()));
        }
        let Some((host, port)) = parse_target(&url_host(&url), 80) else { return bad("bad host".into()) };
        let d = self.decide(&host, port).await;
        let Some(address) = d.address.filter(|_| d.allow) else {
            self.log(entry(json!({ "decision": "deny", "rule": d.reason, "host": host, "port": port, "kind": "http",
                                   "method": req.method().as_str() })));
            return Err((StatusCode::FORBIDDEN, hint(&host, port, &d.reason)));
        };
        Ok(Target { host, port, address, rule: d.reason })
    }

    async fn http_request(self: Arc<Self>, req: Request<Incoming>) -> Response<Body> {
        let host = url::Url::parse(&req.uri().to_string()).ok().map(|u| url_host(&u).to_lowercase());
        if host.as_deref() == Some(REMOTE_HOST) {
            return match &self.remote {
                None => text(StatusCode::NOT_FOUND, "gbx: this sandbox has no git remote\n"),
                Some(remote) => crate::remote::serve(req, &remote.git_dir, &self.name, Some(remote.on_push.clone())).await,
            };
        }
        match self.plain_target(&req).await {
            Err((status, reason)) => refuse(status, &reason, false),
            Ok(t) => self.forward(req, t, false, "http").await,
        }
    }

    async fn http_upgrade(self: Arc<Self>, req: Request<Incoming>) -> Response<Body> {
        match self.plain_target(&req).await {
            Err((status, reason)) => reject(status, &reason),
            Ok(t) => self.upgrade(req, t, false, "http").await,
        }
    }
}

/// HOST[:PORT] of URL, as URL#host: the port only if not the default.
fn url_host(url: &url::Url) -> String {
    let host = url.host_str().unwrap_or("");
    match url.port() {
        Some(p) => format!("{host}:{p}"),
        None => host.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets() {
        assert_eq!(parse_target("Example.COM.:8443", 443), Some(("example.com".into(), 8443)));
        assert_eq!(parse_target("[::1]", 443), Some(("::1".into(), 443)));
        assert_eq!(parse_target("x:0", 443), None);
        assert_eq!(parse_target("x:65536", 443), None);
        assert_eq!(parse_target("a:b:c", 443), None);
        assert_eq!(hint("x.org", 443, "not allowed by policy"),
                   "x.org:443 not allowed by policy; allow x.org in the gbx UI (Network tab)");
        assert_eq!(hint("x.org", 22, "not allowed by policy"),
                   "x.org:22 not allowed by policy; allow x.org:22 in the gbx UI (Network tab)");
        assert!(is_loopback(&"127.0.0.2".parse().unwrap()));
        assert!(is_loopback(&"::1".parse().unwrap()));
        assert!(!is_loopback(&"::2".parse().unwrap()));
    }
}
