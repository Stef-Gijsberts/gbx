// End-to-end tests: a real proxy on a Unix socket, a real upstream on
// loopback.
// SPDX-License-Identifier: MIT

use std::convert::Infallible;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use gbx::certs::{load_ca, Leaves};
use gbx::proxy::{Proxy, ProxyHandle, ProxyOptions, Remote};
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::{Request, Response};
use hyper_util::rt::TokioIo;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, UnixStream};

fn tmp(prefix: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("{prefix}{}", gbx::util::random_hex(6)));
    std::fs::create_dir_all(&dir).unwrap();
    dir.canonicalize().unwrap()
}

fn sandbox_state(name: &str, policy: Option<Value>) -> PathBuf {
    let state = tmp("gbx-e2e-");
    std::fs::create_dir_all(state.join(name)).unwrap();
    std::fs::write(state.join(name).join("meta.json"), "{}").unwrap();
    if let Some(policy) = policy {
        std::fs::write(state.join(".policy.json"), policy.to_string()).unwrap();
    }
    state
}

fn allow(resources: &[String]) -> Value {
    let rules: Vec<Value> = resources.iter().enumerate()
        .map(|(i, r)| json!({ "id": format!("r{i}"), "action": "allow", "resource": r, "sandbox": null }))
        .collect();
    json!({ "default": "deny-all", "rules": rules })
}

fn options(state: &Path) -> ProxyOptions {
    ProxyOptions { state: state.to_path_buf(), name: "sb".into(), offline: false, inspect: false, login: None,
                   agent: "shell".into(), remote: None, ui_port: None }
}

async fn start(opts: ProxyOptions) -> (ProxyHandle, PathBuf) {
    let socket = opts.state.join("proxy.sock");
    let handle = Proxy::new(opts).unwrap().listen(&socket).await.unwrap();
    (handle, socket)
}

/// An upstream on loopback, answering with F; its port.
async fn upstream<F, Fut>(f: F) -> u16
where F: Fn(Request<Incoming>) -> Fut + Clone + Send + Sync + 'static,
      Fut: std::future::Future<Output = Response<Full<Bytes>>> + Send + 'static {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let f = f.clone();
            tokio::spawn(async move {
                let svc = hyper::service::service_fn(move |req| {
                    let f = f.clone();
                    async move { Ok::<_, Infallible>(f(req).await) }
                });
                let _ = hyper::server::conn::http1::Builder::new().serve_connection(TokioIo::new(stream), svc).await;
            });
        }
    });
    port
}

struct Answer {
    status: u16,
    headers: hyper::HeaderMap,
    body: String,
}

async fn request(socket: &Path, method: &str, url: &str, body: Vec<u8>) -> Answer {
    let stream = UnixStream::connect(socket).await.unwrap();
    let (mut sender, conn) = hyper::client::conn::http1::handshake(TokioIo::new(stream)).await.unwrap();
    tokio::spawn(conn);
    let uri: hyper::Uri = url.parse().unwrap();
    let req = Request::builder().method(method).uri(url).header("host", uri.authority().unwrap().as_str())
        .body(Full::new(Bytes::from(body))).unwrap();
    let res = sender.send_request(req).await.unwrap();
    let status = res.status().as_u16();
    let headers = res.headers().clone();
    let body = String::from_utf8_lossy(&res.into_body().collect().await.unwrap().to_bytes()).into_owned();
    Answer { status, headers, body }
}

async fn get(socket: &Path, url: &str) -> Answer {
    request(socket, "GET", url, Vec::new()).await
}

fn reason(a: &Answer) -> String {
    a.headers.get("x-gbx-reason").map(|v| v.to_str().unwrap().to_string()).unwrap_or_default()
}

fn read_log(state: &Path) -> Vec<Value> {
    std::fs::read_to_string(state.join("sb").join("network.log")).unwrap_or_default()
        .lines().map(|l| serde_json::from_str(l).unwrap()).collect()
}

/// The log, once it has N entries: some are written when a connection ends.
async fn wait_log(state: &Path, n: usize) -> Vec<Value> {
    for _ in 0..200 {
        let log = read_log(state);
        if log.len() >= n {
            return log;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("log has fewer than {n} entries: {:?}", read_log(state));
}

/// Send a CONNECT on a new connection to the proxy; the connection and the
/// answer's head.
async fn connect(socket: &Path, target: &str) -> (UnixStream, String) {
    let mut stream = UnixStream::connect(socket).await.unwrap();
    stream.write_all(format!("CONNECT {target} HTTP/1.1\r\nHost: {target}\r\n\r\n").as_bytes()).await.unwrap();
    let head = read_head(&mut stream).await;
    (stream, head)
}

async fn read_head<S: tokio::io::AsyncRead + Unpin>(stream: &mut S) -> String {
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if stream.read(&mut byte).await.unwrap() == 0 {
            break;
        }
        head.push(byte[0]);
    }
    String::from_utf8(head).unwrap()
}

#[tokio::test]
async fn proxy_forwards_allowed_hosts_denies_the_rest_and_logs_both() {
    let port = upstream(|req: Request<Incoming>| async move {
        let test = req.headers().get("x-test").map(|v| v.to_str().unwrap().to_string()).unwrap_or_default();
        Response::new(Full::new(Bytes::from(format!("hello {test}"))))
    }).await;
    // Loopback is private: only a rule naming the IP lets it through.
    let state = sandbox_state("sb", Some(allow(&[format!("127.0.0.1:{port}")])));
    let (_proxy, socket) = start(options(&state)).await;

    let ok = get(&socket, &format!("http://127.0.0.1:{port}/x")).await;
    assert_eq!(ok.status, 200);
    assert_eq!(ok.body, "hello ");

    let denied = get(&socket, &format!("http://127.0.0.1:{}/x", port + 1)).await;
    assert_eq!(denied.status, 403);
    assert!(reason(&denied).contains("private address") || reason(&denied).contains("not allowed"), "{}", reason(&denied));

    let named = get(&socket, "http://example.invalid/").await;
    assert_eq!(named.status, 403);
    assert!(reason(&named).contains("allow example.invalid in the gbx UI"), "{}", reason(&named));

    // Again, on the idle upstream connection.
    for _ in 0..2 {
        assert_eq!(get(&socket, &format!("http://127.0.0.1:{port}/x")).await.body, "hello ");
    }

    let log = wait_log(&state, 5).await;
    let decisions: Vec<&str> = log.iter().map(|e| e["decision"].as_str().unwrap()).collect();
    assert_eq!(decisions, ["allow", "deny", "deny", "allow", "allow"]);
    assert_eq!(log[0]["status"], 200);
    assert_eq!(log[0]["path"], "/x");
    assert_eq!(log[0]["sandbox"], "sb");
}

#[tokio::test]
async fn no_network_denies_everything() {
    let state = sandbox_state("sb", Some(json!({ "default": "allow-all", "rules": [] })));
    let (_proxy, socket) = start(ProxyOptions { offline: true, ..options(&state) }).await;
    let res = get(&socket, "http://1.1.1.1/").await;
    assert_eq!(res.status, 403);
    assert!(reason(&res).contains("network disabled"));
}

#[tokio::test]
async fn no_rule_opens_the_ui_port_to_a_sandbox() {
    let port = upstream(|_| async { Response::new(Full::new(Bytes::from("ui"))) }).await;
    let state = sandbox_state("sb", Some(allow(&[format!("127.0.0.1:{port}")])));
    let (_proxy, socket) = start(ProxyOptions { ui_port: Some(port), ..options(&state) }).await;
    let res = get(&socket, &format!("http://127.0.0.1:{port}/")).await;
    assert_eq!(res.status, 403);
    assert!(reason(&res).contains("UI is never reachable"));
}

#[tokio::test]
async fn git_gbx_answers_only_for_sandboxes_with_a_remote() {
    let state = sandbox_state("sb", Some(json!({ "default": "allow-all", "rules": [] })));
    let (_proxy, socket) = start(ProxyOptions { offline: true, ..options(&state) }).await;
    let res = get(&socket, "http://git.gbx/info/refs?service=git-upload-pack").await;
    assert_eq!(res.status, 404);
    assert!(res.body.contains("no git remote"));
}

#[tokio::test]
async fn the_log_records_the_bytes_a_request_sent_and_the_body_arrives_whole() {
    let received = Arc::new(Mutex::new(0usize));
    let r = received.clone();
    let port = upstream(move |req: Request<Incoming>| {
        let r = r.clone();
        async move {
            let body = req.into_body().collect().await.unwrap().to_bytes();
            *r.lock().unwrap() += body.len();
            Response::new(Full::new(Bytes::from("ok")))
        }
    }).await;
    let state = sandbox_state("sb", Some(allow(&[format!("127.0.0.1:{port}")])));
    let (_proxy, socket) = start(options(&state)).await;

    let body = vec![b'x'; 100_000];
    let res = request(&socket, "POST", &format!("http://127.0.0.1:{port}/up"), body.clone()).await;
    assert_eq!(res.status, 200);
    assert_eq!(*received.lock().unwrap(), body.len());
    let log = wait_log(&state, 1).await;
    assert_eq!(log[0]["sent"], body.len());
    assert_eq!(log[0]["method"], "POST");
    assert_eq!(log[0]["bytes"], 2);
    assert!(log[0].get("secrets").is_none());
}

#[test]
fn ca_and_leaf_certificates_verify() {
    let state = tmp("gbx-test-");
    let ca = load_ca(&state).unwrap();
    let mode = std::fs::metadata(state.join(".proxy").join("ca.pem")).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    assert_eq!(load_ca(&state).unwrap().cert_pem(), ca.cert_pem(), "CA is persistent");
    // basicConstraints, critical, cA true.
    let bc = [0x06, 0x03, 0x55, 0x1d, 0x13, 0x01, 0x01, 0xff, 0x04, 0x05, 0x30, 0x03, 0x01, 0x01, 0xff];
    assert!(ca.cert_der().windows(bc.len()).any(|w| w == bc), "CA certificate is a CA");
    let ca = Arc::new(ca);
    let leaves = Leaves::new(ca.clone()).unwrap();
    for host in ["api.example.com", "127.0.0.1", "::1"] {
        let leaf = leaves.get(host).unwrap();
        assert!(Arc::ptr_eq(&leaf, &leaves.get(host).unwrap()), "leaves are cached");
        verify(ca.cert_der(), &leaf.chain, host).unwrap();
    }
    let leaf = leaves.get("api.example.com").unwrap();
    assert!(verify(ca.cert_der(), &leaf.chain, "other.example.com").is_err());
    let stranger = load_ca(&tmp("gbx-test-")).unwrap();
    assert!(verify(stranger.cert_der(), &leaf.chain, "api.example.com").is_err());
}

fn verifier(ca: &CertificateDer<'static>) -> Arc<rustls::client::WebPkiServerVerifier> {
    let mut roots = rustls::RootCertStore::empty();
    roots.add(ca.clone()).unwrap();
    rustls::client::WebPkiServerVerifier::builder_with_provider(Arc::new(roots), gbx::certs::provider()).build().unwrap()
}

fn verify(ca: &CertificateDer<'static>, chain: &[CertificateDer<'static>], host: &str) -> Result<(), rustls::Error> {
    use rustls::client::danger::ServerCertVerifier;
    let name = ServerName::try_from(host.to_string()).unwrap();
    verifier(ca).verify_server_cert(&chain[0], &chain[1..], &name, &[], UnixTime::now()).map(|_| ())
}

#[tokio::test]
async fn connect_tunnels_to_an_allowed_upstream() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let (mut s, _) = listener.accept().await.unwrap();
        let mut buf = [0u8; 4];
        s.read_exact(&mut buf).await.unwrap();
        s.write_all(&buf).await.unwrap();
        s.write_all(b"!").await.unwrap();
    });
    let state = sandbox_state("sb", Some(allow(&[format!("127.0.0.1:{port}")])));
    let (_proxy, socket) = start(options(&state)).await;

    let (_, head) = connect(&socket, &format!("127.0.0.1:{}", port + 1)).await;
    assert!(head.starts_with("HTTP/1.1 403"), "{head}");
    assert!(head.contains("\r\nX-Gbx-Reason: 127.0.0.1:"), "{head}");
    assert!(head.contains("not allowed by policy") || head.contains("private address"), "{head}");

    let (mut stream, head) = connect(&socket, &format!("127.0.0.1:{port}")).await;
    assert!(head.starts_with("HTTP/1.1 200 Connection Established\r\n"), "{head}");
    stream.write_all(b"ping").await.unwrap();
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).await.unwrap();
    assert_eq!(answer, b"ping!");
    drop(stream);

    let log = wait_log(&state, 2).await;
    assert_eq!(log[0]["decision"], "deny");
    assert_eq!(log[0]["kind"], "tunnel");
    let tunnel = &log[1];
    assert_eq!(tunnel["decision"], "allow");
    assert_eq!(tunnel["kind"], "tunnel");
    assert_eq!(tunnel["address"], "127.0.0.1");
    assert_eq!((tunnel["sent"].as_u64(), tunnel["received"].as_u64()), (Some(4), Some(5)));
}

#[tokio::test]
async fn upgrades_are_relayed_with_their_header_case() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(String::new()));
    let s2 = seen.clone();
    tokio::spawn(async move {
        let (mut s, _) = listener.accept().await.unwrap();
        *s2.lock().unwrap() = read_head(&mut s).await;
        s.write_all(b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: echo\r\nConnection: Upgrade\r\nX-Up: Yes\r\n\r\n").await.unwrap();
        let mut buf = [0u8; 5];
        s.read_exact(&mut buf).await.unwrap();
        s.write_all(&buf).await.unwrap();
    });
    let state = sandbox_state("sb", Some(allow(&[format!("127.0.0.1:{port}")])));
    let (_proxy, socket) = start(options(&state)).await;

    let mut stream = UnixStream::connect(&socket).await.unwrap();
    stream.write_all(format!("GET http://127.0.0.1:{port}/ws?a=1 HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nX-Mixed-Case: 1\r\n\
                              Proxy-Connection: keep-alive\r\nConnection: Upgrade\r\nUpgrade: echo\r\n\r\n").as_bytes()).await.unwrap();
    let head = read_head(&mut stream).await;
    assert!(head.starts_with("HTTP/1.1 101"), "{head}");
    assert!(head.contains("X-Up: Yes"), "{head}");
    stream.write_all(b"hello").await.unwrap();
    let mut buf = [0u8; 5];
    stream.read_exact(&mut buf).await.unwrap();
    assert_eq!(&buf, b"hello");

    let upstream_head = seen.lock().unwrap().clone();
    assert!(upstream_head.starts_with("GET /ws?a=1 HTTP/1.1\r\n"), "{upstream_head}");
    assert!(upstream_head.contains("X-Mixed-Case: 1\r\n"), "{upstream_head}");
    assert!(upstream_head.contains("Upgrade: echo\r\n"), "{upstream_head}");
    assert!(!upstream_head.to_lowercase().contains("proxy-connection"), "{upstream_head}");
    let log = wait_log(&state, 1).await;
    assert_eq!(log[0]["upgrade"], "echo");
    assert_eq!(log[0]["path"], "/ws");
}

#[tokio::test]
async fn https_is_intercepted_with_a_certificate_the_ca_vouches_for() {
    // Nothing answers on port 443 here: the TLS the client sees is the proxy's.
    let state = sandbox_state("sb", Some(allow(&["localhost:443".into(), "127.0.0.1:443".into(), "[::1]:443".into()])));
    let proxy = Proxy::new(ProxyOptions { inspect: true, ..options(&state) }).unwrap();
    let ca_pem = proxy.ca_cert_pem();
    assert!(ca_pem.starts_with("-----BEGIN CERTIFICATE-----"));
    let socket = state.join("proxy.sock");
    let _handle = proxy.listen(&socket).await.unwrap();
    let ca = load_ca(&state).unwrap();
    assert_eq!(ca.cert_pem(), ca_pem);

    let mut roots = rustls::RootCertStore::empty();
    roots.add(ca.cert_der().clone()).unwrap();
    let config = rustls::ClientConfig::builder_with_provider(gbx::certs::provider())
        .with_safe_default_protocol_versions().unwrap()
        .with_root_certificates(roots).with_no_client_auth();
    let connector = tokio_rustls::TlsConnector::from(Arc::new(config));
    for host in ["localhost", "127.0.0.1"] {
        let (stream, head) = connect(&socket, &format!("{host}:443")).await;
        assert!(head.starts_with("HTTP/1.1 200 Connection Established\r\n"), "{head}");
        let name = ServerName::try_from(host.to_string()).unwrap();
        let mut tls = connector.connect(name, stream).await.expect("a certificate valid for the host");
        let (_, conn) = tls.get_ref();
        assert_eq!(conn.peer_certificates().unwrap().len(), 2);
        assert_eq!(conn.alpn_protocol(), None);
        tls.write_all(format!("GET /inside?q=1 HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n").as_bytes()).await.unwrap();
        let mut answer = Vec::new();
        let _ = tls.read_to_end(&mut answer).await;
        let answer = String::from_utf8_lossy(&answer);
        assert!(answer.starts_with("HTTP/1.1 502"), "{answer}");
        assert!(answer.contains(&format!("gbx: {host}:443: ")), "{answer}");
    }
    let log = wait_log(&state, 2).await;
    assert_eq!(log[0]["kind"], "https");
    assert_eq!(log[0]["path"], "/inside");
    assert!(log[0]["error"].is_string());
}

// The git remote, through a TCP relay as in a sandbox (git cannot use a
// proxy on a Unix socket).

const GIT_ENV: &[(&str, &str)] = &[("GIT_AUTHOR_NAME", "Test"), ("GIT_AUTHOR_EMAIL", "t@example.org"),
                                    ("GIT_COMMITTER_NAME", "Test"), ("GIT_COMMITTER_EMAIL", "t@example.org"),
                                    ("GIT_CONFIG_NOSYSTEM", "1"), ("GIT_CONFIG_GLOBAL", "/dev/null"),
                                    ("GIT_TERMINAL_PROMPT", "0")];

fn git(cwd: &Path, args: &[&str]) -> std::process::Output {
    Command::new("git").args(args).current_dir(cwd).envs(GIT_ENV.iter().copied())
        .env_remove("http_proxy").env_remove("HTTP_PROXY").output().unwrap()
}

fn git_ok(cwd: &Path, args: &[&str]) -> String {
    let out = git(cwd, args);
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

async fn relay(socket: PathBuf) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let (mut client, _) = listener.accept().await.unwrap();
            let socket = socket.clone();
            tokio::spawn(async move {
                if let Ok(mut upstream) = UnixStream::connect(&socket).await {
                    let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
                }
            });
        }
    });
    port
}

#[tokio::test(flavor = "multi_thread")]
async fn the_git_remote_takes_pushes_to_the_sandbox_branches_only() {
    let repo = tmp("gbx-repo-");
    git_ok(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("README"), "hello\n").unwrap();
    git_ok(&repo, &["add", "README"]);
    git_ok(&repo, &["commit", "-q", "-m", "first"]);
    let main = git_ok(&repo, &["rev-parse", "HEAD"]);
    git_ok(&repo, &["update-ref", "refs/heads/gbx/other/y", "HEAD"]);

    let pushes: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
    let p = pushes.clone();
    let remote = Remote { git_dir: repo.join(".git").to_string_lossy().into_owned(),
                          on_push: Arc::new(move |changes| p.lock().unwrap().extend(changes)) };
    let state = sandbox_state("sb", None);
    let (_proxy, socket) = start(ProxyOptions { offline: true, remote: Some(remote), ..options(&state) }).await;
    let proxy = format!("http.proxy=http://127.0.0.1:{}", relay(socket).await);

    let work = tmp("gbx-work-");
    let clone = work.join("clone");
    tokio::task::spawn_blocking(move || {
        let out = git(&work, &["-c", &proxy, "clone", "-q", "http://git.gbx/", "clone"]);
        assert!(out.status.success(), "clone: {}", String::from_utf8_lossy(&out.stderr));
        git_ok(&clone, &["config", "http.proxy", &proxy["http.proxy=".len()..]]);
        let heads = git_ok(&clone, &["ls-remote", "origin"]);
        assert!(heads.contains("refs/heads/main") && !heads.contains("gbx/other"), "{heads}");

        std::fs::write(clone.join("README"), "changed\n").unwrap();
        git_ok(&clone, &["commit", "-q", "-am", "second"]);
        let second = git_ok(&clone, &["rev-parse", "HEAD"]);
        git_ok(&clone, &["push", "-q", "origin", "HEAD:refs/heads/gbx/sb/x"]);
        // Recorded by the time 'git push' returns.
        assert_eq!(*pushes.lock().unwrap(), vec![json!({ "branch": "x", "from": null, "to": second })]);
        assert_eq!(git_ok(&repo, &["rev-parse", "refs/heads/gbx/sb/x"]), second);

        let refused = git(&clone, &["push", "-q", "origin", "HEAD:refs/heads/main"]);
        assert!(!refused.status.success());
        let refused = git(&clone, &["push", "-q", "origin", "HEAD:refs/heads/gbx/other/z"]);
        assert!(!refused.status.success());
        assert_eq!(git_ok(&repo, &["rev-parse", "refs/heads/main"]), main);
        assert!(!git(&repo, &["rev-parse", "-q", "--verify", "refs/heads/gbx/other/z"]).status.success());
        assert_eq!(pushes.lock().unwrap().len(), 1);
    }).await.unwrap();
}
