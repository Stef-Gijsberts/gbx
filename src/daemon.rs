// gbxd: runs the sandboxes, their proxies and terminals, and serves its API
// to the gbx command (on a Unix socket) and to the UI (on localhost).
// SPDX-License-Identifier: MIT
//
// The UI is how gbx is used: it starts sandboxes, stores secrets, merges into
// your repository and opens the network, so whatever drives it controls gbx.
// It only answers:
//   - on 127.0.0.1, with a Host header naming that address (no DNS rebinding);
//   - with a cookie holding a random token, set by the link 'gbx ui' opens;
//   - for changes, with a JSON body and the UI's own Origin (no cross-site
//     requests);
// and its pages run only their own scripts (Content-Security-Policy), and put
// what sandboxes write (branch names, commit messages, hosts) into the page as
// text, never as markup.  Sandboxes cannot reach it: the proxy refuses its port.

use std::collections::{BTreeSet, HashMap};
use std::convert::Infallible;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use http_body_util::{combinators::BoxBody, BodyExt, Full, StreamBody};
use hyper::body::{Frame, Incoming};
use hyper::{Method, Request, Response};
use serde_json::{json, Map, Value};
use tokio::sync::{broadcast, mpsc, watch, Notify};

use crate::artifact::Artifacts;
use crate::audit::{audit, audit_file};
use crate::backlog::{project_settings, Backlog};
use crate::commands::add_rules;
use crate::config::{self, AGENTS, LOGINS, VERSION};
use crate::delivery::Delivery;
use crate::error::{Error, Result};
use crate::gitremote;
use crate::issues;
use crate::pty;
use crate::sandbox::{CreateOptions, Event, Launcher, Sandboxes, SessionOptions, LOGIN_NAME, PROJECT_MANIFESTS};
use crate::services::{self, PRESET_NAMES, SERVICES};
use crate::store::*;
use crate::util::{base64, basename, dirname, js_string, now_iso, now_ms, random_bytes, base64url, resolve_path, truthy};

const MAX_BODY: usize = 1024 * 1024;

pub type Body = BoxBody<Bytes, Infallible>;

const STATIC: &[(&str, &str, &str)] = &[
    ("/", "index.html", "text/html; charset=utf-8"),
    ("/app.js", "app.js", "text/javascript; charset=utf-8"),
    ("/style.css", "style.css", "text/css; charset=utf-8"),
    // Built from source by tools/build-xterm.
    ("/xterm/xterm.js", "xterm/xterm.js", "text/javascript; charset=utf-8"),
    ("/xterm/xterm.css", "xterm/xterm.css", "text/css; charset=utf-8"),
];

pub const SECURITY_HEADERS: &[(&str, &str)] = &[
    // xterm.js sets styles from script; scripts and connections stay our own.
    ("Content-Security-Policy", "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
connect-src 'self'; img-src 'self' data:; font-src 'self'; base-uri 'none'; form-action 'none'; \
frame-ancestors 'none'; frame-src http://localhost:*"),
    ("X-Content-Type-Options", "nosniff"),
    ("Referrer-Policy", "no-referrer"),
    ("Cross-Origin-Opener-Policy", "same-origin"),
    ("Cross-Origin-Resource-Policy", "same-origin"),
    ("Cache-Control", "no-store"),
];

fn idle_after() -> u64 {
    std::env::var("GBX_IDLE").ok().and_then(|v| v.parse::<f64>().ok()).map(|s| (s * 1000.0) as u64).unwrap_or(15 * 60 * 1000)
}

fn builder(status: u16) -> hyper::http::response::Builder {
    let mut b = Response::builder().status(status);
    for (k, v) in SECURITY_HEADERS {
        b = b.header(*k, *v);
    }
    b
}

fn full(data: impl Into<Bytes>) -> Body {
    Full::new(data.into()).boxed()
}

fn send(status: u16, body: &Value) -> Response<Body> {
    let data = body.to_string();
    builder(status).header("Content-Type", "application/json").header("Content-Length", data.len()).body(full(data)).unwrap()
}

fn fail(status: u16, message: impl Into<String>) -> Error {
    Error::new(status, message)
}

/// A server-sent event stream: what is sent on the returned channel.
fn event_stream() -> (mpsc::UnboundedSender<Bytes>, Response<Body>) {
    let (tx, rx) = mpsc::unbounded_channel::<Bytes>();
    let stream = futures_util::stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|b| (Ok::<_, Infallible>(Frame::data(b)), rx))
    });
    let res = builder(200).header("Content-Type", "text/event-stream").body(BodyExt::boxed(StreamBody::new(stream))).unwrap();
    (tx, res)
}

fn read_json_lines(file: &Path, keep: impl Fn(&Value) -> bool) -> Vec<Value> {
    let Ok(text) = fs::read_to_string(file) else { return Vec::new() };
    text.lines().filter(|l| !l.is_empty()).filter_map(|l| serde_json::from_str::<Value>(l).ok()).filter(|e| keep(e)).collect()
}

fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// String(v), for strings and numbers; the empty string for what JS would
/// treat as false.
fn text_of(v: &Value) -> String {
    if truthy(v) { js_string(v) } else { String::new() }
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().map(js_string).filter(|s| !s.is_empty()).collect()).unwrap_or_default()
}

fn query(req: &Request<Incoming>) -> HashMap<String, String> {
    url::form_urlencoded::parse(req.uri().query().unwrap_or("").as_bytes()).into_owned().collect()
}

/// Locale-ish order: case-insensitive first.
fn name_order(a: &str, b: &str) -> std::cmp::Ordering {
    a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| a.cmp(b))
}

#[derive(Clone, Copy)]
struct Ui {
    port: u16,
}

pub struct Inner {
    pub state: PathBuf,
    token: String,
    port: Mutex<Ui>,
    pub sandboxes: Sandboxes,
    delivery: Arc<Delivery>,
    artifacts: Arc<Artifacts>,
    backlog: Arc<Backlog>,
    changes: broadcast::Sender<()>,
    last_activity: AtomicU64,
    streams: AtomicUsize,
    closing: AtomicBool,
    closed: watch::Sender<bool>,
    done: Notify,
    tasks: Mutex<Vec<tokio::task::JoinHandle<()>>>,
    socket: PathBuf,
}

#[derive(Clone)]
pub struct Daemon(Arc<Inner>);

impl std::ops::Deref for Daemon {
    type Target = Inner;
    fn deref(&self) -> &Inner {
        &self.0
    }
}

/// Counts an open stream while it lives.
struct StreamGuard(Daemon);

impl Drop for StreamGuard {
    fn drop(&mut self) {
        self.0.streams.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Daemon {
    pub fn new(state: impl Into<PathBuf>, launcher: Box<dyn Launcher>, ui_port: Option<u16>) -> Daemon {
        let state: PathBuf = state.into();
        let saved = fs::read_to_string(state.join("ui.json")).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .unwrap_or(json!({}));
        let port = ui_port.or_else(|| saved["port"].as_u64().map(|p| p as u16)).unwrap_or(0);
        let token = saved["token"].as_str().filter(|t| !t.is_empty()).map(str::to_string)
            .unwrap_or_else(|| base64url(&random_bytes(24)));
        let sandboxes = Sandboxes::new(&state, launcher);
        sandboxes.set_ui_port(port);
        let (changes, _) = broadcast::channel(64);
        let delivery = Delivery::new(sandboxes.clone());
        let artifacts = Arc::new(Artifacts::new(sandboxes.clone()));
        let daemon = Arc::new_cyclic(|weak: &std::sync::Weak<Inner>| {
            let w = weak.clone();
            let start: crate::backlog::Start = Arc::new(move |item: Value| {
                let w = w.clone();
                Box::pin(async move {
                    match w.upgrade() {
                        Some(d) => Daemon(d).start_issue(item).await,
                        None => Err("gbxd is shutting down".into()),
                    }
                })
            });
            let c = changes.clone();
            let backlog = Backlog::new(sandboxes.clone(), start, Arc::new(move || {
                let _ = c.send(());
            }));
            Inner {
                socket: state.join("gbxd.sock"), state: state.clone(), token, port: Mutex::new(Ui { port }), sandboxes, delivery,
                artifacts, backlog, changes, last_activity: AtomicU64::new(now_ms()), streams: AtomicUsize::new(0),
                closing: AtomicBool::new(false), closed: watch::channel(false).0, done: Notify::new(), tasks: Mutex::new(Vec::new()),
            }
        });
        Daemon(daemon)
    }

    pub fn ui_port(&self) -> u16 {
        self.port.lock().unwrap().port
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    pub fn socket(&self) -> &Path {
        &self.socket
    }

    pub fn ui_url(&self, page: &str) -> String {
        let page = if page.is_empty() { String::new() } else {
            format!("&page={}", url::form_urlencoded::byte_serialize(page.as_bytes()).collect::<String>())
        };
        format!("http://127.0.0.1:{}/login?token={}{page}", self.ui_port(), self.token)
    }

    fn spawn(&self, task: impl std::future::Future<Output = ()> + Send + 'static) {
        self.tasks.lock().unwrap().push(tokio::spawn(task));
    }

    pub async fn listen(&self) -> Result<()> {
        crate::util::mkdir_p(&self.state, 0o700)?;
        self.sandboxes.clean_up().await;
        let _ = fs::remove_file(&self.socket);
        let unix = tokio::net::UnixListener::bind(&self.socket).map_err(|e| format!("{}: {e}", self.socket.display()))?;
        fs::set_permissions(&self.socket, fs::Permissions::from_mode(0o600))?;
        let port = self.ui_port();
        let web = match tokio::net::TcpListener::bind(("127.0.0.1", port)).await {
            Ok(l) => l,
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse && port != 0 => tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?,
            Err(e) => return Err(e.into()),
        };
        let port = web.local_addr()?.port();
        self.port.lock().unwrap().port = port;
        self.sandboxes.set_ui_port(port);
        crate::util::write_atomic(&self.state.join("ui.json"),
                                  format!("{}\n", json!({ "port": port, "token": self.token })).as_bytes(), 0o600)?;
        let d = self.clone();
        self.spawn(async move {
            loop {
                let Ok((stream, _)) = unix.accept().await else { continue };
                d.serve_connection(hyper_util::rt::TokioIo::new(stream), true);
            }
        });
        let d = self.clone();
        self.spawn(async move {
            loop {
                let Ok((stream, _)) = web.accept().await else { continue };
                d.serve_connection(hyper_util::rt::TokioIo::new(stream), false);
            }
        });
        let mut events = self.sandboxes.subscribe();
        let changes = self.changes.clone();
        self.spawn(async move {
            loop {
                match events.recv().await {
                    Ok(Event::Change(_)) => {
                        let _ = changes.send(());
                    }
                    Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(_) => break,
                }
            }
        });
        let d = self.clone();
        self.spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(30));
            interval.tick().await;
            loop {
                interval.tick().await;
                if !d.sandboxes.busy() && d.streams.load(Ordering::SeqCst) == 0
                    && now_ms().saturating_sub(d.last_activity.load(Ordering::SeqCst)) > idle_after() {
                    d.close().await;
                    break;
                }
            }
        });
        audit(&self.state, "daemon-start", json!({ "version": VERSION, "ui": port }));
        Ok(())
    }

    fn serve_connection<I>(&self, io: I, trusted: bool)
    where I: hyper::rt::Read + hyper::rt::Write + Unpin + Send + 'static {
        let d = self.clone();
        let mut closed = self.closed.subscribe();
        tokio::spawn(async move {
            let service = hyper::service::service_fn(move |req| {
                let d = d.clone();
                async move { Ok::<_, Infallible>(d.handle(req, trusted).await) }
            });
            let conn = hyper::server::conn::http1::Builder::new().serve_connection(io, service);
            tokio::pin!(conn);
            let closing = tokio::select! {
                _ = conn.as_mut() => false,
                _ = closed.wait_for(|c| *c) => true,
            };
            if closing {
                conn.as_mut().graceful_shutdown();
                let _ = tokio::time::timeout(Duration::from_secs(2), conn).await;
            }
        });
    }

    /// Wait until the daemon has closed (idle, or asked to shut down).
    pub async fn closed(&self) {
        let mut rx = self.closed.subscribe();
        let _ = rx.wait_for(|c| *c).await;
        self.done.notified().await;
    }

    pub async fn close(&self) {
        if self.closing.swap(true, Ordering::SeqCst) {
            let mut rx = self.closed.subscribe();
            let _ = rx.wait_for(|c| *c).await;
            return;
        }
        self.delivery.close();
        self.backlog.close();
        self.artifacts.close();
        for name in self.sandboxes.runtime_names() {
            self.sandboxes.stop(&name).await;
        }
        let tasks: Vec<_> = self.tasks.lock().unwrap().drain(..).collect();
        for t in tasks {
            t.abort();
        }
        let _ = fs::remove_file(&self.socket);
        let _ = self.closed.send(true);
        self.done.notify_waiters();
        self.done.notify_one();
    }

    /// UI clients listen for changes on /api/events, and reload what they show.
    pub fn notify(&self) {
        let _ = self.changes.send(());
    }

    /// The UI's checks, before anything else.  Whether it is the login link.
    fn check_web(&self, req: &Request<Incoming>) -> Result<bool> {
        let port = self.ui_port();
        let allowed = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
        let header = |name: &str| req.headers().get(name).and_then(|h| h.to_str().ok()).unwrap_or("");
        if !allowed.iter().any(|h| h == header("host")) {
            return Err(fail(403, "wrong host"));
        }
        if req.uri().path() == "/login" {
            return Ok(true);
        }
        let cookie = regex::Regex::new(r"(?:^|;\s*)gbx_token=([A-Za-z0-9_-]+)").unwrap();
        let given = cookie.captures(header("cookie")).map(|c| c[1].to_string()).unwrap_or_default();
        if !same(given.as_bytes(), self.token.as_bytes()) {
            return Err(fail(401, "not signed in: run 'gbx ui' to open the UI"));
        }
        if req.method() != Method::GET && req.method() != Method::HEAD {
            if !allowed.iter().any(|h| format!("http://{h}") == header("origin")) {
                return Err(fail(403, "wrong origin"));
            }
            if !regex::Regex::new(r"^application/json\b").unwrap().is_match(header("content-type")) {
                return Err(fail(415, "expected JSON"));
            }
        }
        Ok(false)
    }

    pub async fn handle(&self, req: Request<Incoming>, trusted: bool) -> Response<Body> {
        self.last_activity.store(now_ms(), Ordering::SeqCst);
        let result = async {
            if !trusted {
                if self.check_web(&req)? {
                    return self.login(&req);
                }
                if req.method() == Method::GET {
                    if let Some((_, file, kind)) = STATIC.iter().find(|(p, _, _)| *p == req.uri().path()) {
                        return self.static_file(file, kind);
                    }
                }
            }
            if !req.uri().path().starts_with("/api/") {
                return Err(fail(404, "not found"));
            }
            self.api(req, trusted).await
        }.await;
        result.unwrap_or_else(|err| {
            let mut body = json!({ "error": err.message });
            if err.suggest_standard_packages {
                body["suggestStandardPackages"] = json!(true);
            }
            send(err.status, &body)
        })
    }

    fn login(&self, req: &Request<Incoming>) -> Result<Response<Body>> {
        let q = query(req);
        if !same(q.get("token").map(String::as_str).unwrap_or("").as_bytes(), self.token.as_bytes()) {
            return Err(fail(401, "invalid link: run 'gbx ui' again"));
        }
        let location = match q.get("project") {
            Some(p) => format!("/#{}", url::form_urlencoded::Serializer::new(String::new()).append_pair("project", p).finish()),
            None => "/".into(),
        };
        Ok(builder(303).header("Location", location)
            .header("Set-Cookie", format!("gbx_token={}; HttpOnly; SameSite=Strict; Path=/", self.token))
            .body(full(Bytes::new())).unwrap())
    }

    fn static_file(&self, file: &str, kind: &str) -> Result<Response<Body>> {
        let data = fs::read(config::ui_dir().join(file)).map_err(|_| fail(404, format!("missing {file}")))?;
        Ok(builder(200).header("Content-Type", kind).header("Content-Length", data.len()).body(full(data)).unwrap())
    }

    fn session_entry(&self, id: &str) -> Result<(String, Arc<pty::Session>, Option<Value>)> {
        self.sandboxes.session_entry(id, |e| (e.name.clone(), e.session.clone(), e.after.clone()))
            .ok_or_else(|| fail(404, format!("no such session: {id}")))
    }

    fn sandbox(&self, name: &str) -> Result<crate::sandbox::Meta> {
        if !self.sandboxes.exists(name) || name == LOGIN_NAME {
            return Err(fail(404, format!("no such sandbox: {name}")));
        }
        self.sandboxes.load(name)
    }

    async fn read_body(req: Request<Incoming>) -> Result<Value> {
        let mut body = req.into_body();
        let mut data = Vec::new();
        while let Some(frame) = body.frame().await {
            let frame = frame.map_err(|e| fail(400, e.to_string()))?;
            if let Some(chunk) = frame.data_ref() {
                data.extend_from_slice(chunk);
                if data.len() > MAX_BODY {
                    return Err(fail(413, "request too large"));
                }
            }
        }
        if data.is_empty() {
            return Ok(json!({}));
        }
        let text = String::from_utf8_lossy(&data);
        serde_json::from_str(&text).map_err(|_| fail(400, "bad JSON"))
    }

    async fn api(&self, req: Request<Incoming>, trusted: bool) -> Result<Response<Body>> {
        let mut parts = Vec::new();
        for p in req.uri().path().split('/').skip(2) {
            let decoded: Vec<u8> = percent_encoding::percent_decode_str(p).collect();
            parts.push(String::from_utf8(decoded).map_err(|_| fail(400, "bad URL"))?);
        }
        // /sandboxes/NAME/... and /sessions/ID/...: the second part is a parameter.
        let param = ["sandboxes", "sessions", "backlog"].contains(&parts[0].as_str());
        let route = format!("{} /{}", req.method(), parts.iter().enumerate()
            .map(|(i, p)| if param && i == 1 { ":" } else { p.as_str() }).collect::<Vec<_>>().join("/"));
        let q = query(&req);
        let method = req.method().clone();
        let body = if [Method::POST, Method::PUT, Method::DELETE].contains(&method) { Self::read_body(req).await? } else { json!({}) };
        if self.closing.load(Ordering::SeqCst) && method == Method::POST {
            return Err(fail(503, "gbxd is shutting down"));
        }
        let unix_only = || if trusted { Ok(()) } else { Err(fail(403, "only from the gbx command")) };
        let sb = &self.sandboxes;
        let p1 = parts.get(1).cloned().unwrap_or_default();
        let ok = || send(200, &json!({ "ok": true }));
        let state = &self.state;
        Ok(match route.as_str() {
            "GET /info" => {
                let mut info = json!({ "version": VERSION, "state": state, "pid": std::process::id(), "home": config::home_dir() });
                if trusted {
                    info["revision"] = json!(config::daemon_revision());
                    info["busy"] = json!(sb.busy());
                }
                info["ui"] = if trusted { json!(self.ui_url("")) } else { Value::Null };
                info["agents"] = json!(AGENTS.iter().map(|a| a.name).collect::<Vec<_>>());
                info["issues"] = json!(AGENTS.iter().filter(|a| a.issue.is_some()).map(|a| a.name).collect::<Vec<_>>());
                let mut logins = Map::new();
                for l in LOGINS {
                    logins.insert(l.service.into(), json!({ "label": l.label, "hint": l.hint, "agent": l.agent, "secrets": l.secrets,
                                                            "cols": if l.wide { 500 } else { 200 } }));
                }
                info["logins"] = Value::Object(logins);
                send(200, &info)
            }
            "POST /shutdown" => {
                unix_only()?;
                if body["ifIdle"] == true && sb.busy() {
                    return Err(fail(409, "an agent or sign-in is still running"));
                }
                let d = self.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    d.close().await;
                });
                ok()
            }
            "GET /sandboxes" => {
                let mut all = Vec::new();
                for n in sb.names() {
                    if let Ok(s) = self.summary(&n).await {
                        all.push(s);
                    }
                }
                send(200, &Value::Array(all))
            }
            "POST /sandboxes" => {
                let launch_id = body["launchId"].as_str()
                    .filter(|id| regex::Regex::new(r"(?i)^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$").unwrap().is_match(id))
                    .map(str::to_string);
                let explicit = truthy(&body["manifest"]) || body.get("autoManifest").is_some();
                let mut o = CreateOptions::new(&js_string(&body["agent"]), &text_of(&body["project"]));
                o.name = Some(text_of(&body["name"])).filter(|s| !s.is_empty());
                o.branch = Some(text_of(&body["branch"])).filter(|s| !s.is_empty());
                o.base_branch = body["baseBranch"].as_str().map(str::to_string);
                o.default_base = body["defaultBase"] == true;
                o.launch_id = launch_id;
                o.env = strings(&body["env"]);
                o.mounts = strings(&body["mounts"]);
                o.network = body["network"] != false;
                o.inspect = truthy(&body["inspect"]);
                o.manifest = Some(text_of(&body["manifest"])).filter(|s| !s.is_empty());
                o.auto_manifest = body["autoManifest"] != false;
                o.project_environments = if explicit { Map::new() } else { load_project_environments(state) };
                o.packages = strings(&body["packages"]);
                o.channels = Some(text_of(&body["channels"])).filter(|s| !s.is_empty());
                let meta = sb.create(o).await?;
                send(201, &self.summary(&meta.name).await?)
            }
            "GET /sandboxes/:" => {
                self.sandbox(&p1)?;
                send(200, &self.summary(&p1).await?)
            }
            "DELETE /sandboxes/:" => {
                self.sandbox(&p1)?;
                sb.remove(&p1).await?;
                ok()
            }
            "POST /sandboxes/:/rename" => {
                self.sandbox(&p1)?;
                let label = body["label"].as_str().map(str::trim).unwrap_or("").to_string();
                if label.is_empty() || label.chars().any(|c| (c as u32) < 0x20 || c as u32 == 0x7f) {
                    return Err(fail(400, "Enter a sandbox name."));
                }
                if !sb.rename(&p1, &label)? {
                    return Err(fail(409, "That name is already in use in this project."));
                }
                send(200, &json!({ "label": label }))
            }
            "POST /sandboxes/:/start" => {
                self.sandbox(&p1)?;
                sb.start(&p1).await?;
                send(200, &sb.summary(&p1).await?)
            }
            "POST /sandboxes/:/stop" => {
                self.sandbox(&p1)?;
                if sb.status(&p1) == "running" {
                    sb.push(&p1).await?;
                }
                send(200, &json!({ "stopped": sb.stop(&p1).await }))
            }
            "POST /sandboxes/:/push" => {
                self.sandbox(&p1)?;
                if sb.status(&p1) != "running" {
                    return Err(fail(409, format!("{p1} is not running")));
                }
                send(200, &sb.push(&p1).await?)
            }
            "POST /sandboxes/:/sessions" => {
                self.sandbox(&p1)?;
                let command = body["command"].as_array().filter(|c| !c.is_empty()).map(|c| c.iter().map(js_string).collect());
                let s = sb.session(&p1, SessionOptions {
                    command,
                    args: body["args"].as_array().map(|a| a.iter().map(js_string).collect()).unwrap_or_default(),
                    workdir: Some(text_of(&body["workdir"])).filter(|w| trusted && !w.is_empty()),
                    env: strings(&body["env"]),
                    cols: body.get("cols").cloned(), rows: body.get("rows").cloned(),
                    issue: None,
                }).await?;
                send(201, &s.summary())
            }
            "GET /backlog" => send(200, &json!(self.backlog.list())),
            "POST /backlog" => {
                let projects = self.projects();
                let project = projects.iter().find(|p| p["path"] == body["project"]);
                let Some(project) = project.filter(|p| p["missing"] != true) else { return Err(fail(404, "No such project.")) };
                let text = body["text"].as_str().map(str::trim).unwrap_or("");
                if text.is_empty() || text.encode_utf16().count() > 20000 {
                    return Err(fail(400, "Describe the issue."));
                }
                let item = self.backlog.add(project["path"].as_str().unwrap(), text, Some(text_of(&body["delivery"]).as_str()),
                                            body["agent"].as_str())?;
                self.notify();
                send(201, &item)
            }
            "POST /backlog/:" => {
                let patch = json!({ "text": body["text"], "delivery": body["delivery"], "agent": body["agent"] });
                let Some(item) = self.backlog.update(&p1, &patch)? else { return Err(fail(404, "No such issue.")) };
                self.notify();
                send(200, &item)
            }
            "DELETE /backlog/:" => {
                if !self.backlog.remove(&p1)? {
                    return Err(fail(404, "No such issue."));
                }
                self.notify();
                ok()
            }
            "POST /sandboxes/:/accept" => {
                if self.sandbox(&p1)?.issue.is_none() {
                    return Err(fail(400, "Only issues can be accepted."));
                }
                let result = self.delivery.land(&p1, body["force"] == true).await?;
                self.notify();
                send(if result["ok"] == true { 200 } else { 409 }, &result)
            }
            "POST /sandboxes/:/send-back" => {
                let meta = self.sandbox(&p1)?;
                if meta.issue.is_none() {
                    return Err(fail(400, "Only issues can be sent back."));
                }
                let text = body["text"].as_str().map(str::trim).unwrap_or("");
                if text.is_empty() || text.encode_utf16().count() > 20000 {
                    return Err(fail(400, "Write what should change."));
                }
                sb.send_back(&p1, &issues::feedback(text, meta.delivery.as_deref())).await?;
                ok()
            }
            "POST /projects/settings" => {
                let projects = self.projects();
                let Some(project) = projects.iter().find(|p| p["path"] == body["path"]) else { return Err(fail(404, "No such project.")) };
                let delivery = body["delivery"].as_str().unwrap_or("");
                if !issues::DELIVERIES.contains(&delivery) {
                    return Err(fail(400, "Choose how to review issues."));
                }
                let agent = body["agent"].as_str().unwrap_or("");
                if !config::agent(agent).is_some_and(|a| a.issue.is_some()) {
                    return Err(fail(400, "Choose an agent that can take issues."));
                }
                let parallel = match &body["parallel"] {
                    Value::Number(n) => n.as_f64(),
                    Value::String(s) => Some(if s.trim().is_empty() { 0.0 } else { s.trim().parse::<f64>().unwrap_or(f64::NAN) }),
                    Value::Bool(b) => Some(*b as u8 as f64),
                    Value::Null => Some(0.0),
                    _ => None,
                }.filter(|p| p.fract() == 0.0 && (1.0..=8.0).contains(p));
                let Some(parallel) = parallel else { return Err(fail(400, "Agents at a time: 1 to 8.")) };
                let mut all = load_project_settings(state);
                let path = project["path"].as_str().unwrap().to_string();
                let settings = json!({ "delivery": delivery, "agent": agent, "parallel": parallel as i64, "paused": body["paused"] == true });
                all.insert(path, settings.clone());
                save_project_settings(state, &all)?;
                self.backlog.kick();
                self.notify();
                send(200, &settings)
            }
            "GET /sandboxes/:/diff" => {
                let meta = self.sandbox(&p1)?;
                let branch = q.get("branch").filter(|b| !b.is_empty()).cloned().or(meta.branch.clone()).unwrap_or_else(|| "main".into());
                send(200, &gitremote::diff(meta.project.as_deref().unwrap_or(""), &p1, &branch, meta.base_branch.as_deref(), None).await?)
            }
            "POST /sandboxes/:/merge" => {
                self.sandbox(&p1)?;
                let result = self.delivery.land_branch(&p1, &text_of(&body["branch"])).await?;
                self.notify();
                send(if result["ok"] == true { 200 } else { 409 }, &result)
            }
            "POST /sandboxes/:/delete-branch" => {
                let meta = self.sandbox(&p1)?;
                gitremote::delete_branch(meta.project.as_deref().unwrap_or(""), &p1, &text_of(&body["branch"])).await?;
                audit(state, "delete-branch", json!({ "sandbox": p1, "branch": body["branch"] }));
                self.notify();
                ok()
            }
            "GET /sessions/:" => {
                let (name, session, after) = self.session_entry(&p1)?;
                let mut info = session.summary();
                info["sandbox"] = json!(name);
                info["after"] = after.unwrap_or(Value::Null);
                send(200, &info)
            }
            "GET /sessions/:/stream" => {
                let (_, session, _) = self.session_entry(&p1)?;
                self.stream(session)
            }
            "POST /sessions/:/input" => {
                let (_, session, _) = self.session_entry(&p1)?;
                let Some(data) = body["data"].as_str().filter(|d| d.encode_utf16().count() <= 65536) else {
                    return Err(fail(400, "bad input"));
                };
                // binary: each character is one byte (xterm's legacy mouse reports).
                if truthy(&body["binary"]) {
                    session.write(&data.chars().map(|c| c as u32 as u8).collect::<Vec<u8>>());
                } else {
                    session.write(data.as_bytes());
                }
                ok()
            }
            "POST /sessions/:/resize" => {
                let (_, session, _) = self.session_entry(&p1)?;
                send(200, &json!({ "ok": session.resize(body.get("cols"), body.get("rows")) }))
            }
            "POST /sessions/:/kill" => {
                self.session_entry(&p1)?.1.kill();
                ok()
            }
            "POST /login" => {
                let service = text_of(&body["service"]);
                if config::login(&service).is_none() {
                    return Err(fail(400, format!("no login for {}", js_string(&body["service"]))));
                }
                if sb.status(LOGIN_NAME) != "stopped" {
                    return Err(fail(409, "another login is running"));
                }
                sb.create_login(&service)?;
                let s = sb.session(LOGIN_NAME, SessionOptions { cols: body.get("cols").cloned(), rows: body.get("rows").cloned(),
                                                                ..Default::default() }).await?;
                send(201, &s.summary())
            }
            // Projects: git repositories you added, and those with sandboxes.
            "GET /projects" => send(200, &Value::Array(self.projects())),
            "GET /projects/branches" => {
                let project = q.get("path").filter(|p| !p.is_empty()).ok_or_else(|| fail(400, "choose a Git repository first"))?;
                send(200, &gitremote::project_branches(project).await.map_err(|e| fail(400, e))?)
            }
            "POST /projects" => {
                let repo = gitremote::repo_info(&resolve_path(&text_of(&body["path"]))).await.map_err(|e| fail(400, e))?;
                let saved = self.saved_projects("projects.json");
                if !saved.contains(&repo.top) {
                    let mut list = saved;
                    list.push(repo.top.clone());
                    self.save_projects(&list, "projects.json")?;
                }
                let hidden = self.saved_projects("hidden-projects.json");
                if hidden.contains(&repo.top) {
                    self.save_projects(&hidden.into_iter().filter(|p| *p != repo.top).collect::<Vec<_>>(), "hidden-projects.json")?;
                }
                self.notify();
                send(200, &json!({ "path": repo.top }))
            }
            "POST /projects/remove" => {
                let project = text_of(&body["path"]);
                if !project.starts_with('/') {
                    return Err(fail(400, "choose a project first"));
                }
                if body["deleteSandboxes"] == true {
                    if !sb.remove_project(&project).await? {
                        return Err(fail(409, "This project is being removed."));
                    }
                    for item in self.backlog.items() {
                        if item["project"] == project.as_str() {
                            self.backlog.remove(item["id"].as_str().unwrap_or(""))?;
                        }
                    }
                    let mut settings = load_project_settings(state);
                    if settings.remove(&project).is_some() {
                        save_project_settings(state, &settings)?;
                    }
                    let mut environments = load_project_environments(state);
                    if environments.remove(&project).is_some() {
                        save_project_environments(state, &environments)?;
                    }
                }
                let mut hidden = self.saved_projects("hidden-projects.json");
                hidden.push(project);
                self.save_projects(&hidden, "hidden-projects.json")?;
                self.notify();
                ok()
            }
            "POST /projects/environment" => {
                let projects = self.projects();
                let Some(project) = projects.iter().find(|p| p["path"] == body["path"]) else { return Err(fail(404, "No such project.")) };
                let env = body["environment"].as_str().unwrap_or("");
                let manifests: Vec<&str> = project["manifests"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
                if !(env == "automatic" || env == "none" || manifests.contains(&env)) {
                    return Err(fail(400, "Choose an environment available in this project."));
                }
                let path = project["path"].as_str().unwrap().to_string();
                let mut environments = load_project_environments(state);
                if env == "automatic" {
                    environments.remove(&path);
                } else {
                    environments.insert(path, json!(env));
                }
                save_project_environments(state, &environments)?;
                self.notify();
                send(200, &json!({ "environment": env }))
            }
            // Folders, for choosing a project: names only.
            "GET /browse" => {
                let dir = q.get("path").filter(|p| !p.is_empty()).cloned().unwrap_or_else(config::home_dir);
                send(200, &browse(&dir)?)
            }
            "GET /repositories" => {
                let home = config::home_dir();
                let outside = q.get("scope").map(String::as_str) == Some("outside");
                let mut excluded = vec![self.state.to_string_lossy().into_owned()];
                if outside {
                    excluded.extend([home.as_str(), "/dev", "/proc", "/sys", "/run", "/gnu/store", "/nix/store", "/var/cache",
                                     "/var/lib/docker", "/var/lib/containers"].map(String::from));
                }
                let root = if outside { "/".to_string() } else { home };
                let found = tokio::task::spawn_blocking(move || find_repositories(&root, &excluded)).await.map_err(|e| e.to_string())??;
                let added: BTreeSet<String> = self.projects().iter().filter_map(|p| p["path"].as_str().map(str::to_string)).collect();
                let mut entries: Vec<(String, String)> = found.into_iter().filter(|(p, _)| !added.contains(p)).collect();
                entries.sort_by(|a, b| name_order(&a.1, &b.1).then_with(|| a.0.cmp(&b.0)));
                send(200, &Value::Array(entries.into_iter().map(|(p, n)| json!({ "path": p, "name": n })).collect()))
            }
            "GET /network" => {
                let limit = q.get("limit").and_then(|l| l.parse::<usize>().ok()).filter(|l| *l > 0).unwrap_or(200);
                send(200, &Value::Array(self.network(q.get("sandbox").filter(|s| !s.is_empty()).map(String::as_str), limit)))
            }
            "GET /audit" => {
                let limit = q.get("limit").and_then(|l| l.parse::<usize>().ok()).filter(|l| *l > 0).unwrap_or(200);
                send(200, &Value::Array(self.audit_entries(q.get("sandbox").filter(|s| !s.is_empty()).map(String::as_str), limit)))
            }
            "GET /policy" => {
                let policy = load_policy(state)?;
                let default = policy["default"].as_str().unwrap_or("").to_string();
                send(200, &json!({ "default": policy["default"], "rules": if policy["rules"].is_array() { policy["rules"].clone() } else { json!([]) },
                                   "presets": PRESET_NAMES, "hosts": services::preset(&default),
                                   "exists": policy_file(state).exists() }))
            }
            "POST /policy/reset" => {
                let _ = fs::remove_file(policy_file(state));
                audit(state, "policy-reset", json!({}));
                self.notify();
                ok()
            }
            // Which services have a secret; never the secrets themselves.
            "GET /secrets" => {
                let secrets = load_secrets(state);
                send(200, &Value::Array(SERVICES.iter().map(|s| json!({
                    "service": s.name, "set": secrets.get(s.name).is_some_and(truthy), "env": s.env, "hosts": s.hosts,
                    "structured": s.structured, "login": config::login(s.name).is_some(),
                })).collect()))
            }
            "POST /secrets" => {
                let service = js_string(&body["service"]);
                let Some(info) = services::service(&service) else { return Err(fail(400, format!("unknown service: {service}"))) };
                if info.structured {
                    return Err(fail(400, format!("{service} cannot be set by hand; log in instead")));
                }
                let value = body["value"].as_str().map(str::trim).unwrap_or("");
                if value.is_empty() {
                    return Err(fail(400, "empty secret, nothing stored"));
                }
                if value.chars().any(char::is_whitespace) {
                    return Err(fail(400, "secret contains whitespace"));
                }
                let mut secrets = load_secrets(state);
                secrets.insert(service.clone(), json!(value));
                save_secrets(state, &secrets)?;
                audit(state, "secret-set", json!({ "service": service }));
                self.notify();
                ok()
            }
            "POST /secrets/remove" => {
                let service = js_string(&body["service"]);
                if services::service(&service).is_none() {
                    return Err(fail(400, format!("unknown service: {service}")));
                }
                let mut secrets = load_secrets(state);
                secrets.remove(&service);
                save_secrets(state, &secrets)?;
                audit(state, "secret-rm", json!({ "services": [service] }));
                self.notify();
                ok()
            }
            "POST /policy/rules" => {
                let sandbox = Some(text_of(&body["sandbox"])).filter(|s| !s.is_empty());
                if let Some(s) = &sandbox {
                    self.sandbox(s)?;
                }
                let resources: Vec<String> = match body["resources"].as_array() {
                    Some(a) => a.iter().map(js_string).collect(),
                    None => vec![if body.get("resource").is_some() { js_string(&body["resource"]) } else { "undefined".into() }],
                };
                let action = if body["action"] == "deny" { "deny" } else { "allow" };
                let added = add_rules(state, action, &resources, sandbox.as_deref()).map_err(|e| fail(400, e))?;
                self.notify();
                send(200, &Value::Array(added))
            }
            "POST /policy/remove-rule" => {
                let mut policy = load_policy(state)?;
                let rules: Vec<Value> = policy["rules"].as_array().cloned().unwrap_or_default().into_iter()
                    .filter(|r| r["id"] != body["id"]).collect();
                policy["rules"] = Value::Array(rules);
                save_policy(state, &policy)?;
                audit(state, "policy-rm", json!({ "id": body["id"] }));
                self.notify();
                ok()
            }
            "POST /policy/default" => {
                let preset = body["preset"].as_str().filter(|p| PRESET_NAMES.contains(p))
                    .ok_or_else(|| fail(400, format!("unknown preset: {}", js_string(&body["preset"]))))?;
                let mut policy = load_policy(state)?;
                policy["default"] = json!(preset);
                save_policy(state, &policy)?;
                audit(state, "policy-default", json!({ "preset": preset }));
                self.notify();
                ok()
            }
            "GET /events" => self.events(),
            _ => return Err(fail(404, format!("no such API: {route}"))),
        })
    }

    fn events(&self) -> Response<Body> {
        let (tx, res) = event_stream();
        let _ = tx.send(Bytes::from_static(b": gbx\n\n"));
        self.streams.fetch_add(1, Ordering::SeqCst);
        let guard = StreamGuard(self.clone());
        let mut changes = self.changes.subscribe();
        let mut closed = self.closed.subscribe();
        tokio::spawn(async move {
            let _guard = guard;
            let mut ping = tokio::time::interval(Duration::from_secs(25));
            ping.tick().await;
            loop {
                let chunk: &'static [u8] = tokio::select! {
                    r = changes.recv() => match r {
                        Ok(()) | Err(broadcast::error::RecvError::Lagged(_)) => b"event: change\ndata: {}\n\n",
                        Err(_) => break,
                    },
                    _ = ping.tick() => b": ping\n\n",
                    _ = closed.wait_for(|c| *c) => break,
                    _ = tx.closed() => break,
                };
                if tx.send(Bytes::from_static(chunk)).is_err() {
                    break;
                }
            }
        });
        res
    }

    /// A session's output as server-sent events, starting with what it
    /// printed lately.
    fn stream(&self, session: Arc<pty::Session>) -> Response<Body> {
        let (tx, res) = event_stream();
        let event = |kind: &str, data: &str| Bytes::from(format!("event: {kind}\ndata: {data}\n\n"));
        let (replay, rx) = session.attach();
        let _ = tx.send(event("data", &base64(&replay)));
        let Some(mut rx) = rx else {
            let code = session.code();
            let _ = tx.send(event("exit", &json!({ "code": code }).to_string()));
            return res;
        };
        self.streams.fetch_add(1, Ordering::SeqCst);
        let guard = StreamGuard(self.clone());
        let mut closed = self.closed.subscribe();
        tokio::spawn(async move {
            let _guard = guard;
            loop {
                tokio::select! {
                    e = rx.recv() => match e {
                        Some(pty::Event::Data(chunk)) => {
                            if tx.send(event("data", &base64(&chunk))).is_err() {
                                break;
                            }
                        }
                        Some(pty::Event::Exit(code)) => {
                            let _ = tx.send(event("exit", &json!({ "code": code }).to_string()));
                            break;
                        }
                        None => break,
                    },
                    _ = closed.wait_for(|c| *c) => break,
                    _ = tx.closed() => break,
                }
            }
        });
        res
    }

    pub fn saved_projects(&self, file: &str) -> Vec<String> {
        fs::read_to_string(self.state.join(file)).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| v.as_array().map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()))
            .unwrap_or_default()
    }

    pub fn save_projects(&self, list: &[String], file: &str) -> Result<()> {
        crate::util::mkdir_p(&self.state, 0o700)?;
        let mut seen = BTreeSet::new();
        let unique: Vec<&String> = list.iter().filter(|p| seen.insert(p.as_str())).collect();
        let target = self.state.join(file);
        let temporary = self.state.join(format!("{file}.tmp"));
        crate::util::write_atomic(&temporary, crate::util::pretty_json(&json!(unique)).as_bytes(), 0o600)?;
        fs::rename(temporary, target)?;
        Ok(())
    }

    /// A sandbox summary, with the artifact its agent presented.
    async fn summary(&self, name: &str) -> Result<Value> {
        let mut summary = self.sandboxes.summary(name).await?;
        if summary.get("issue").is_some() {
            summary["artifact"] = self.artifacts.info(name).await.unwrap_or(Value::Null);
        }
        Ok(summary)
    }

    /// An agent picks up an issue of the backlog: its sandbox, and the agent on it.
    async fn start_issue(&self, item: Value) -> Result<()> {
        let mut o = CreateOptions::new(item["agent"].as_str().unwrap_or(""), item["project"].as_str().unwrap_or(""));
        let text = item["text"].as_str().unwrap_or("").to_string();
        o.issue = Some(text.clone());
        o.delivery = item["delivery"].as_str().map(str::to_string);
        o.default_base = true;
        o.project_environments = load_project_environments(&self.state);
        let meta = self.sandboxes.create(o).await?;
        let sb = self.sandboxes.clone();
        let issue = issues::prompt(&text, item["delivery"].as_str());
        tokio::spawn(async move {
            let _ = sb.session(&meta.name, SessionOptions { issue: Some(issue), ..Default::default() }).await;
        });
        Ok(())
    }

    fn projects(&self) -> Vec<Value> {
        let mut used: HashMap<String, usize> = HashMap::new();
        for meta in self.sandboxes.saved_sandboxes() {
            if let Some(p) = meta.project {
                *used.entry(p).or_default() += 1;
            }
        }
        let saved: BTreeSet<String> = self.saved_projects("projects.json").into_iter().collect();
        let hidden: BTreeSet<String> = self.saved_projects("hidden-projects.json").into_iter().collect();
        let environments = load_project_environments(&self.state);
        let all: BTreeSet<String> = saved.iter().cloned().chain(used.keys().cloned()).filter(|p| !hidden.contains(p)).collect();
        all.into_iter().map(|p| {
            let mut v = json!({ "path": p, "name": basename(&p), "sandboxes": used.get(&p).copied().unwrap_or(0),
                                "missing": !Path::new(&p).exists(), "saved": saved.contains(&p),
                                "environment": environments.get(&p).cloned().unwrap_or(json!("automatic")) });
            if let Value::Object(s) = project_settings(&self.state, &p) {
                v.as_object_mut().unwrap().extend(s);
            }
            v["manifests"] = json!(PROJECT_MANIFESTS.iter().filter(|f| Path::new(&p).join(f).is_file()).collect::<Vec<_>>());
            v
        }).collect()
    }

    fn network(&self, sandbox: Option<&str>, limit: usize) -> Vec<Value> {
        let names = match sandbox {
            Some(s) => vec![s.to_string()],
            None => self.sandboxes.names(),
        };
        let mut entries = Vec::new();
        for n in names {
            if n.contains('/') || n == ".." {
                continue;
            }
            for f in ["network.log.1", "network.log"] {
                entries.extend(read_json_lines(&self.state.join(&n).join(f), |_| true));
            }
        }
        entries.sort_by(|a, b| a["time"].as_str().unwrap_or("").cmp(b["time"].as_str().unwrap_or("")));
        let keep = limit.min(5000);
        entries.split_off(entries.len().saturating_sub(keep))
    }

    fn audit_entries(&self, sandbox: Option<&str>, limit: usize) -> Vec<Value> {
        let file = audit_file(&self.state);
        let mut entries = Vec::new();
        for suffix in [".3", ".2", ".1", ""] {
            let f = PathBuf::from(format!("{}{suffix}", file.display()));
            entries.extend(read_json_lines(&f, |e| sandbox.is_none_or(|s| e["sandbox"] == s)));
        }
        let keep = limit.min(5000);
        entries.split_off(entries.len().saturating_sub(keep))
    }
}

fn is_repo(p: &Path) -> bool {
    p.join(".git").exists()
}

fn browse(dir: &str) -> Result<Value> {
    let here = resolve_path(dir);
    let entries = fs::read_dir(&here).map_err(|e| fail(400, format!("cannot read {here}: {}", io_code(&e))))?;
    let mut dirs: Vec<(String, bool)> = entries.flatten().filter_map(|e| {
        let name = e.file_name().into_string().ok()?;
        if name.starts_with('.') {
            return None;
        }
        let path = e.path();
        let ft = e.file_type().ok()?;
        let is_dir = ft.is_dir() || (ft.is_symlink() && fs::metadata(&path).is_ok_and(|m| m.is_dir()));
        is_dir.then(|| (name, is_repo(&path)))
    }).collect();
    dirs.sort_by(|a, b| name_order(&a.0, &b.0));
    dirs.truncate(1000);
    let parent = dirname(&here);
    Ok(json!({ "path": here, "parent": if parent == here { Value::Null } else { json!(parent) }, "repo": is_repo(Path::new(&here)),
               "entries": dirs.into_iter().map(|(name, repo)| json!({ "name": name, "repo": repo })).collect::<Vec<_>>() }))
}

fn io_code(e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::NotFound => "ENOENT".into(),
        std::io::ErrorKind::PermissionDenied => "EACCES".into(),
        std::io::ErrorKind::NotADirectory => "ENOTDIR".into(),
        _ => e.to_string(),
    }
}

/// Git repositories under ROOT: (path, name).
pub fn find_repositories(root: &str, excluded: &[String]) -> Result<Vec<(String, String)>> {
    let skipped: BTreeSet<String> = excluded.iter().map(|d| resolve_path(d)).collect();
    let state = resolve_path(&excluded[0]);
    let mut found = Vec::new();
    fn scan(dir: &Path, root: &str, skipped: &BTreeSet<String>, state: &str, found: &mut Vec<(String, String)>) -> Result<()> {
        let d = dir.to_string_lossy();
        if skipped.contains(d.as_ref()) || d.starts_with(&format!("{state}/")) {
            return Ok(());
        }
        let children: Vec<fs::DirEntry> = match fs::read_dir(dir) {
            Ok(r) => r.flatten().collect(),
            Err(e) if d == root => return Err(fail(400, format!("cannot read {root}: {}", io_code(&e)))),
            Err(_) => return Ok(()),
        };
        if children.iter().any(|e| e.file_name() == ".git") {
            let name = basename(&d);
            found.push((d.to_string(), if name.is_empty() { d.to_string() } else { name }));
        }
        let mut subdirs: Vec<PathBuf> = children.iter()
            .filter(|e| e.file_name() != ".git" && e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()).collect();
        subdirs.sort();
        for sub in subdirs {
            scan(&sub, root, skipped, state, found)?;
        }
        Ok(())
    }
    scan(Path::new(root), root, &skipped, &state, &mut found)?;
    Ok(found)
}

/// gbxd: run until closed.
pub async fn run(state: PathBuf) -> Result<()> {
    let daemon = Daemon::new(state, Box::new(crate::sandbox::GuixLauncher), None);
    daemon.listen().await?;
    eprintln!("gbxd {VERSION}: {}, UI on 127.0.0.1:{}", daemon.socket().display(), daemon.ui_port());
    let d = daemon.clone();
    tokio::spawn(async move {
        use tokio::signal::unix::{signal, SignalKind};
        let (mut term, mut int, mut hup) = (signal(SignalKind::terminate()).unwrap(), signal(SignalKind::interrupt()).unwrap(),
                                            signal(SignalKind::hangup()).unwrap());
        tokio::select! { _ = term.recv() => {}, _ = int.recv() => {}, _ = hup.recv() => {} }
        d.close().await;
    });
    let mut closed = daemon.closed.subscribe();
    let _ = closed.wait_for(|c| *c).await;
    let _ = now_iso();
    Ok(())
}
