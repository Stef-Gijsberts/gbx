// gbx-sandbox -- runs inside a gbx sandbox, which has only a loopback network.
// SPDX-License-Identifier: MIT
//
//   gbx-sandbox relay [--ready]      listen on 127.0.0.1:3128 and forward each
//                                    connection to the host's proxy
//   gbx-sandbox connect HOST PORT    tunnel stdin/stdout to HOST:PORT through
//                                    the proxy (ssh ProxyCommand)
//   gbx-sandbox instructions AGENT   install gbx's workflow in the agent's
//                                    user-level instructions
//   gbx-sandbox signin SERVICE       a browser sign-in in plain text
//
// The daemon copies it into the sandbox's /run/gbx, so it must not need the
// host's libraries: build it statically (see README).  The proxy socket is
// on a read-only mount.  Killing the relay only cuts the sandbox off from the
// network.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddrV4, TcpListener};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

#[path = "../../shared/util.rs"]
mod util;

use util::{base64url, now_ms, parse_iso, random_bytes, random_hex};

fn socket_path() -> String {
    std::env::var("GBX_PROXY_SOCKET").unwrap_or_else(|_| "/run/gbx/proxy.sock".into())
}

fn die(message: &str) -> ! {
    eprintln!("gbx relay: {message}");
    std::process::exit(1);
}

/// Copy A to B until either side is done, then close both.
fn splice(mut from: impl Read, mut to: impl Write, done: impl FnOnce()) {
    let _ = io::copy(&mut from, &mut to);
    done();
}

fn relay(ready: bool) {
    let port: u16 = std::env::var("GBX_RELAY_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(3128);
    let listener = TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)).unwrap_or_else(|e| die(&e.to_string()));
    if ready {
        println!("gbx-ready");
        let _ = io::stdout().flush();
    }
    let socket = socket_path();
    for client in listener.incoming() {
        let Ok(client) = client else { continue };
        let socket = socket.clone();
        thread::spawn(move || {
            let Ok(upstream) = UnixStream::connect(&socket) else { return };
            let (c2, u2) = (client.try_clone(), upstream.try_clone());
            let (Ok(c2), Ok(u2)) = (c2, u2) else { return };
            let u3 = upstream.try_clone();
            let c3 = client.try_clone();
            let a = thread::spawn(move || splice(client, upstream, move || {
                if let Ok(u) = u3 { let _ = u.shutdown(Shutdown::Write); }
            }));
            splice(u2, c2, move || {
                if let Ok(c) = c3 { let _ = c.shutdown(Shutdown::Write); }
            });
            let _ = a.join();
        });
    }
}

/// Read an HTTP head (up to the blank line) from R; the head, and what was
/// read past it.
fn read_head(r: &mut impl Read) -> io::Result<(String, Vec<u8>)> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            let rest = buf[end + 4..].to_vec();
            return Ok((String::from_utf8_lossy(&buf[..end]).into_owned(), rest));
        }
        if buf.len() > 65536 {
            return Err(io::Error::other("response head too large"));
        }
        let n = r.read(&mut chunk)?;
        if n == 0 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "connection closed"));
        }
        buf.extend_from_slice(&chunk[..n]);
    }
}

/// Open a tunnel to HOST:PORT through the proxy; what the proxy sent past
/// its answer comes first.
fn tunnel(host: &str, port: &str) -> Result<(UnixStream, Vec<u8>), String> {
    let target = if host.contains(':') { format!("[{host}]:{port}") } else { format!("{host}:{port}") };
    let mut socket = UnixStream::connect(socket_path()).map_err(|e| e.to_string())?;
    socket.write_all(format!("CONNECT {target} HTTP/1.1\r\nHost: {target}\r\n\r\n").as_bytes()).map_err(|e| e.to_string())?;
    let (head, rest) = read_head(&mut socket).map_err(|e| e.to_string())?;
    let lines: Vec<&str> = head.split("\r\n").collect();
    if lines[0].split(' ').nth(1) != Some("200") {
        let reason = lines.iter().find(|l| l.to_lowercase().starts_with("x-gbx-reason:")).map(|l| l[13..].trim());
        return Err(format!("{target}: {}{}", lines[0], reason.map(|r| format!(" ({r})")).unwrap_or_default()));
    }
    Ok((socket, rest))
}

fn connect(host: &str, port: &str) {
    let (socket, rest) = tunnel(host, port).unwrap_or_else(|e| {
        eprintln!("gbx: {e}");
        std::process::exit(1)
    });
    let mut stdout = io::stdout();
    if !rest.is_empty() {
        let _ = stdout.write_all(&rest);
        let _ = stdout.flush();
    }
    let writer = socket.try_clone().unwrap_or_else(|e| die(&e.to_string()));
    thread::spawn(move || {
        let mut writer = writer;
        let _ = io::copy(&mut io::stdin(), &mut writer);
        let _ = writer.shutdown(Shutdown::Write);
    });
    let mut reader = socket;
    let mut buf = [0u8; 65536];
    loop {
        match reader.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if stdout.write_all(&buf[..n]).and_then(|_| stdout.flush()).is_err() {
                    break;
                }
            }
        }
    }
    std::process::exit(0);
}

// Instructions.

const HEADING: &str = "## gbx review workflow";

fn previous_instructions() -> String {
    format!("{HEADING}

When you make changes for an issue, always commit them and run git push origin
before you report back. Stage only changes you intend to submit. gbx configures
origin to publish to your sandbox's branches, where gbx picks them up to
merge or review. Push even when the terminal session will stay open.
If the commit or push fails and you cannot fix it, report the failure.
")
}

fn instructions_text() -> String {
    format!("{HEADING}

When you make changes, finish the work and run your checks.
Stage only changes you intend to submit and commit them. Run git push origin
once, when your work is complete, before you report back. gbx configures origin
to publish to your sandbox's branches for merging or review.
If the commit or push fails and you cannot fix it, report the failure.
")
}

fn env_or(name: &str, fallback: impl FnOnce() -> PathBuf) -> PathBuf {
    std::env::var(name).ok().filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or_else(fallback)
}

fn instruction_file(agent: &str) -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into()));
    match agent {
        "claude" => Some(env_or("CLAUDE_CONFIG_DIR", || home.join(".claude")).join("CLAUDE.md")),
        "codex" => {
            let dir = env_or("CODEX_HOME", || home.join(".codex"));
            let over = dir.join("AGENTS.override.md");
            Some(if over.exists() { over } else { dir.join("AGENTS.md") })
        }
        "gemini" => Some(env_or("GEMINI_CLI_HOME", || home.clone()).join(".gemini").join("GEMINI.md")),
        "opencode" => Some(env_or("XDG_CONFIG_HOME", || home.join(".config")).join("opencode").join("AGENTS.md")),
        "mistral-vibe" => Some(env_or("VIBE_HOME", || home.join(".vibe")).join("AGENTS.md")),
        _ => None,
    }
}

fn instructions(agent: &str) -> io::Result<()> {
    let Some(file) = instruction_file(agent) else { return Ok(()) };
    let existing = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    let (previous, text) = (previous_instructions(), instructions_text());
    let prior = text.replace("When you make changes,", "When you make changes for an issue,");
    let updated = if existing.contains(&previous) {
        existing.replacen(&previous, &text, 1)
    } else if existing.contains(&prior) {
        existing.replacen(&prior, &text, 1)
    } else if !existing.lines().any(|l| l.trim_end_matches('\r') == HEADING) {
        if existing.is_empty() { text } else { format!("{text}\n{existing}") }
    } else {
        existing.clone()
    };
    if updated == existing {
        return Ok(());
    }
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = file.with_file_name(format!("{}.{}", file.file_name().unwrap().to_string_lossy(), random_hex(16)));
    let result = (|| {
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
        f.write_all(updated.as_bytes())?;
        drop(f);
        std::fs::rename(&tmp, &file)
    })();
    let _ = std::fs::remove_file(&tmp);
    result
}

// Sign-in.  Starts the sign-in, prints the URL for you to open in any
// browser, waits for you to finish there, and writes the key to
// $HOME/.gbx/login-key, where the host picks it up.  No browser, clipboard or
// full-screen UI is needed, so it works anywhere a terminal does.  The steps
// are those of Mistral Vibe's own sign-in: start, poll, exchange.
// Everything goes through the sandbox's proxy, which passes it on untouched.

struct SigninService {
    name: &'static str,
    start: &'static str,
    console: String,
}

fn signin_service(name: &str) -> Option<SigninService> {
    match name {
        "mistral" => Some(SigninService {
            name: "Mistral", start: "/api/vibe/sign-in",
            console: std::env::var("GBX_MISTRAL_CONSOLE_URL").unwrap_or_else(|_| "https://console.mistral.ai".into()),
        }),
        _ => None,
    }
}

fn say(text: &str) {
    println!("{text}");
    let _ = io::stdout().flush();
}

#[derive(Default)]
struct Reply {
    status: u16,
    json: Option<Value>,
    text: String,
    retry_ms: u64,
    server: Option<String>,
    error: Option<String>,
}

impl Reply {
    fn ok(&self) -> bool {
        self.error.is_none() && (200..300).contains(&self.status)
    }

    fn describe(&self) -> String {
        if let Some(e) = &self.error {
            return e.clone();
        }
        let body: String = self.text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect();
        format!("HTTP {}{}{}", self.status, self.server.as_ref().map(|s| format!(" ({s})")).unwrap_or_default(),
                if body.is_empty() { String::new() } else { format!(": {body}") })
    }
}

/// The origin of URL: scheme, host and port.
fn origin(url: &str) -> Option<(String, String, u16)> {
    let u = url::Url::parse(url).ok()?;
    let port = u.port_or_known_default()?;
    Some((u.scheme().to_string(), u.host_str()?.to_lowercase(), port))
}

fn tls_config() -> Arc<rustls::ClientConfig> {
    use rustls::pki_types::{pem::PemObject, CertificateDer};
    let mut roots = rustls::RootCertStore::empty();
    // The sandbox's bundle, which has the proxy's CA too.
    if let Ok(file) = std::env::var("SSL_CERT_FILE") {
        if let Ok(certs) = CertificateDer::pem_file_iter(&file) {
            for cert in certs.flatten() {
                let _ = roots.add(cert);
            }
        }
    }
    if roots.is_empty() {
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    }
    // ring builds from source with only a C compiler.  The post-quantum key
    // exchange it lacks is not worth aws-lc's build for a sign-in.
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    Arc::new(rustls::ClientConfig::builder_with_provider(provider).with_safe_default_protocol_versions().unwrap()
        .with_root_certificates(roots).with_no_client_auth())
}

/// Read a response: status, headers and body (by length, chunks, or to the
/// end).
fn read_response(r: &mut impl Read) -> io::Result<(u16, Vec<(String, String)>, Vec<u8>)> {
    let (head, rest) = read_head(r)?;
    let mut lines = head.split("\r\n");
    let status = lines.next().and_then(|l| l.split(' ').nth(1)).and_then(|s| s.parse().ok())
        .ok_or_else(|| io::Error::other("bad response"))?;
    let headers: Vec<(String, String)> = lines.filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_lowercase(), v.trim().to_string())).collect();
    let header = |name: &str| headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone());
    let mut reader = BufReader::new(io::Cursor::new(rest).chain(r));
    let mut body = Vec::new();
    if header("transfer-encoding").is_some_and(|t| t.to_lowercase().contains("chunked")) {
        loop {
            let mut line = String::new();
            reader.read_line(&mut line)?;
            let size = usize::from_str_radix(line.trim().split(';').next().unwrap_or(""), 16)
                .map_err(|_| io::Error::other("bad chunk"))?;
            if size == 0 {
                break;
            }
            let mut chunk = vec![0u8; size];
            reader.read_exact(&mut chunk)?;
            body.extend_from_slice(&chunk);
            let mut crlf = [0u8; 2];
            reader.read_exact(&mut crlf)?;
        }
    } else if let Some(len) = header("content-length").and_then(|l| l.parse::<usize>().ok()) {
        body.resize(len, 0);
        reader.read_exact(&mut body)?;
    } else if status != 204 && status != 304 {
        reader.read_to_end(&mut body)?;
    }
    Ok((status, headers, body))
}

/// One request through the proxy, no redirects.
fn call(url: &str, method: &str, body: Option<&Value>) -> Reply {
    let result = (|| -> Result<(u16, Vec<(String, String)>, Vec<u8>), String> {
        let (scheme, host, port) = origin(url).ok_or("bad URL")?;
        let u = url::Url::parse(url).map_err(|e| e.to_string())?;
        let data = body.map(|b| b.to_string()).unwrap_or_default();
        let mut head = format!("{method} {} HTTP/1.1\r\nHost: {}\r\naccept: application/json\r\nConnection: close\r\n",
                               if scheme == "https" { u[url::Position::BeforePath..].to_string() } else { u.to_string() },
                               u[url::Position::BeforeHost..url::Position::AfterPort].to_string());
        if body.is_some() {
            head.push_str(&format!("content-type: application/json\r\ncontent-length: {}\r\n", data.len()));
        }
        head.push_str("\r\n");
        let timeout = Some(Duration::from_secs(20));
        if scheme == "https" {
            let (socket, _) = tunnel(&host, &port.to_string())?;
            socket.set_read_timeout(timeout).ok();
            socket.set_write_timeout(timeout).ok();
            let name = rustls::pki_types::ServerName::try_from(host.clone()).map_err(|e| e.to_string())?;
            let conn = rustls::ClientConnection::new(tls_config(), name).map_err(|e| e.to_string())?;
            let mut tls = rustls::StreamOwned::new(conn, socket);
            tls.write_all(head.as_bytes()).and_then(|_| tls.write_all(data.as_bytes())).map_err(|e| e.to_string())?;
            read_response(&mut tls).map_err(|e| e.to_string())
        } else if scheme == "http" {
            let mut socket = UnixStream::connect(socket_path()).map_err(|e| e.to_string())?;
            socket.set_read_timeout(timeout).ok();
            socket.write_all(head.as_bytes()).and_then(|_| socket.write_all(data.as_bytes())).map_err(|e| e.to_string())?;
            read_response(&mut socket).map_err(|e| e.to_string())
        } else {
            Err(format!("unsupported scheme {scheme}"))
        }
    })();
    match result {
        Err(error) => Reply { error: Some(error), ..Default::default() },
        Ok((status, headers, body)) => {
            let text = String::from_utf8_lossy(&body).into_owned();
            let header = |name: &str| headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone());
            Reply {
                status, json: serde_json::from_str(&text).ok(), text,
                retry_ms: header("retry-after").and_then(|r| r.parse::<f64>().ok()).map(|s| (s * 1000.0) as u64).unwrap_or(0),
                server: header("server"), error: None,
            }
        }
    }
}

fn interval() -> u64 {
    std::env::var("GBX_SIGNIN_INTERVAL_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(5000)
}

/// Wait before the next try after trouble: what the server asks, else twice
/// the poll interval, doubling, up to a minute.
fn backoff(r: &Reply, failures: u32) -> u64 {
    r.retry_ms.max(60_000.min(interval().saturating_mul(1u64 << failures.min(20))))
}

fn sleep_ms(ms: u64) {
    thread::sleep(Duration::from_millis(ms));
}

fn sign_in(service: &SigninService) -> Option<String> {
    let base = service.console.trim_end_matches('/').to_string();
    let verifier = base64url(&random_bytes(64));
    let challenge = base64url(&Sha256::digest(verifier.as_bytes()));
    let started = call(&format!("{base}{}", service.start), "POST",
                       Some(&json!({ "code_challenge": challenge, "code_challenge_method": "S256" })));
    if !started.ok() {
        say(&format!("Could not start the sign-in: {}", started.describe()));
        if started.status == 429 {
            say("The server is rate limiting you; wait a while and try again.");
        }
        return None;
    }
    let j = started.json.unwrap_or(Value::Null);
    let s = |k: &str| j.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string);
    let (id, sign_in_url, poll_url, expires) = (s("process_id"), s("sign_in_url"), s("poll_url"), s("expires_at"));
    let same = |u: &Option<String>| u.as_deref().and_then(origin).is_some() && u.as_deref().and_then(origin) == origin(&base);
    // Only the console we started with: its page for you, its endpoint for us.
    let (Some(id), true, true) = (id, same(&sign_in_url), same(&poll_url)) else {
        say("The sign-in reply was not what was expected (or named another host); stopping.");
        return None;
    };
    let (sign_in_url, poll_url) = (sign_in_url.unwrap(), poll_url.unwrap());
    say(&format!("\nSign in to {}: open this URL in your browser\n\n  {sign_in_url}\n", service.name));
    say("Waiting for you to sign in (Ctrl+C to cancel).");
    let began = Instant::now();
    let began_ms = now_ms();
    let max_wait = 15 * 60 * 1000;
    let deadline = expires.as_deref().and_then(parse_iso).unwrap_or(u64::MAX).min(began_ms + max_wait);
    let mut failures = 0;
    let mut last_note = Instant::now();
    let token = loop {
        if now_ms() >= deadline {
            say("The sign-in timed out.");
            return None;
        }
        let r = call(&poll_url, "GET", None);
        let mut wait = interval();
        if r.error.is_some() || (!r.ok() && r.status != 410) {
            // Rate limits and hiccups are waited out, not fatal.
            failures += 1;
            wait = backoff(&r, failures);
            say(&format!("Trouble checking the sign-in ({}); trying again in {} s.", r.describe(), (wait as f64 / 1000.0).round()));
        } else {
            failures = 0;
            let j = r.json.clone().unwrap_or(Value::Null);
            let status = if r.status == 410 { Some("expired".to_string()) } else { j.get("status").and_then(Value::as_str).map(str::to_string) };
            match status.as_deref() {
                Some("completed") if j.get("exchange_token").and_then(Value::as_str).is_some() => {
                    break j["exchange_token"].as_str().unwrap().to_string();
                }
                Some("pending") => {
                    if last_note.elapsed() >= Duration::from_secs(30) {
                        say(&format!("Still waiting ({} s).", began.elapsed().as_secs()));
                        last_note = Instant::now();
                    }
                }
                other => {
                    let message = j.get("message").and_then(Value::as_str).map(|m| format!(": {m}")).unwrap_or_default();
                    say(&format!("The sign-in {}{message}.", other.unwrap_or("failed")));
                    return None;
                }
            }
        }
        sleep_ms(wait);
    };
    say("Signed in; fetching the key.");
    let exchange = format!("{base}/api/vibe/sign-in/{}/exchange", url::form_urlencoded::byte_serialize(id.as_bytes()).collect::<String>().replace('+', "%20"));
    for attempt in 1..=3 {
        let r = call(&exchange, "POST", Some(&json!({ "exchange_token": token, "code_verifier": verifier })));
        if r.ok() {
            return r.json.as_ref().and_then(|j| j.get("api_key")).and_then(Value::as_str).filter(|k| !k.is_empty()).map(str::to_string);
        }
        say(&format!("Could not fetch the key: {}", r.describe()));
        if !(r.error.is_some() || r.status == 429 || r.status >= 500) {
            return None;
        }
        sleep_ms(backoff(&r, attempt));
    }
    None
}

fn signin(name: &str) -> i32 {
    let Some(service) = signin_service(name) else {
        say("usage: gbx-sandbox signin mistral");
        return 2;
    };
    let Some(key) = sign_in(&service) else { return 1 };
    let dir = Path::new(&std::env::var("HOME").unwrap_or_else(|_| ".".into())).join(".gbx");
    let written = std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir).and_then(|_| {
        let file = dir.join("login-key");
        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(file)?;
        f.write_all(key.as_bytes())
    });
    if let Err(e) = written {
        say(&format!("Error: {e}"));
        return 1;
    }
    say("Done.");
    0
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["relay"] => relay(false),
        ["relay", "--ready"] => relay(true),
        ["connect", host, port] => connect(host, port),
        ["instructions", agent] => {
            if let Err(e) = instructions(agent) {
                eprintln!("gbx: instructions: {e}");
                std::process::exit(1);
            }
        }
        ["signin", service] => std::process::exit(signin(service)),
        _ => {
            eprintln!("usage: gbx-sandbox relay [--ready] | connect HOST PORT | instructions AGENT | signin SERVICE");
            std::process::exit(2);
        }
    }
}
