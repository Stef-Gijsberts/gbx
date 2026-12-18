// Shared by the tests: temporary repositories, and a launcher that runs
// "containers" as plain local processes (the relay of gbx-sandbox), so that
// everything but guix shell and nsenter can be tested with git alone.
// SPDX-License-Identifier: MIT
#![allow(dead_code)]

use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, Once};
use std::time::{Duration, Instant};

use gbx::sandbox::{watch_child, Launcher, Meta, Paths, Started};
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub const GIT_ENV: &[(&str, &str)] = &[
    ("GIT_AUTHOR_NAME", "Test"), ("GIT_AUTHOR_EMAIL", "t@example.org"), ("GIT_COMMITTER_NAME", "Test"),
    ("GIT_COMMITTER_EMAIL", "t@example.org"), ("GIT_CONFIG_NOSYSTEM", "1"), ("GIT_CONFIG_GLOBAL", "/dev/null"),
];

pub fn sandbox_helper() -> PathBuf {
    std::env::var_os("GBX_SANDBOX_HELPER")
        .or_else(|| option_env!("GBX_SANDBOX_HELPER").map(Into::into))
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_BIN_EXE_gbx")).with_file_name("gbx-sandbox"))
}

/// Git identity for the git that gbx runs, and the helper it copies.
pub fn init() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        for (k, v) in GIT_ENV {
            std::env::set_var(k, v);
        }
        std::env::set_var("GBX_SANDBOX_HELPER", sandbox_helper());
    });
}

pub fn tmp(prefix: &str) -> PathBuf {
    init();
    let dir = std::env::temp_dir().join(format!("{prefix}{}", gbx::util::random_hex(6)));
    std::fs::create_dir_all(&dir).unwrap();
    dir.canonicalize().unwrap()
}

pub fn s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// An absolute interpreter for test scripts, including in Guix builds.
pub fn shell() -> PathBuf {
    std::env::split_paths(&std::env::var_os("PATH").expect("tests need PATH"))
        .map(|dir| dir.join("sh"))
        .find(|path| path.is_file())
        .expect("tests need sh on PATH")
        .canonicalize()
        .expect("resolve sh")
}

pub fn try_git(cwd: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git").args(args).current_dir(cwd).envs(GIT_ENV.iter().copied()).output().unwrap();
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

pub fn git(cwd: &Path, args: &[&str]) -> String {
    try_git(cwd, args).unwrap_or_else(|e| panic!("git {args:?}: {e}"))
}

/// A repository with one commit on main.
pub fn repo() -> PathBuf {
    let dir = tmp("gbx-repo-");
    git(&dir, &["init", "-q", "-b", "main"]);
    std::fs::write(dir.join("README"), "hello\n").unwrap();
    git(&dir, &["add", "README"]);
    git(&dir, &["commit", "-q", "-m", "first"]);
    dir
}

/// A state directory that denies all network access.
pub fn state() -> PathBuf {
    let state = tmp("gbx-state-");
    std::fs::write(state.join(".policy.json"), r#"{"default":"deny-all","rules":[]}"#).unwrap();
    state
}

pub fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

/// Kills what a local launcher started, when the test ends.
pub struct Children(Arc<Mutex<Vec<u32>>>);

impl Drop for Children {
    fn drop(&mut self) {
        for pid in self.0.lock().unwrap().drain(..) {
            unsafe {
                libc::kill(-(pid as i32), libc::SIGKILL);
            }
        }
    }
}

/// "Containers" are the relay, run locally; sessions run in the clone.
pub struct LocalLauncher {
    ports: Mutex<HashMap<String, u16>>,
    children: Arc<Mutex<Vec<u32>>>,
    /// Launches fail, as guix shell does with a broken manifest.
    pub fail: Arc<std::sync::atomic::AtomicBool>,
}

pub fn local_launcher() -> (Box<LocalLauncher>, Children, Arc<std::sync::atomic::AtomicBool>) {
    init();
    let children = Arc::new(Mutex::new(Vec::new()));
    let fail = Arc::new(std::sync::atomic::AtomicBool::new(false));
    (Box::new(LocalLauncher { ports: Mutex::new(HashMap::new()), children: children.clone(), fail: fail.clone() }), Children(children), fail)
}

impl LocalLauncher {
    fn port(&self, name: &str) -> u16 {
        *self.ports.lock().unwrap().entry(name.to_string()).or_insert_with(free_port)
    }
}

impl Launcher for LocalLauncher {
    fn start(&self, meta: &Meta, paths: &Paths, log: File) -> Result<Started, String> {
        let mut cmd = Command::new(if self.fail.load(std::sync::atomic::Ordering::SeqCst) {
            PathBuf::from("false")
        } else {
            let helper = sandbox_helper();
            if !helper.is_file() {
                return Err(format!("Missing {}. Build it with cargo build -p gbx-sandbox.", helper.display()));
            }
            helper
        });
        cmd.args(["relay", "--ready"]).env("GBX_PROXY_SOCKET", &paths.socket)
            .env("GBX_RELAY_PORT", self.port(&meta.name).to_string())
            .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
        let child = tokio::process::Command::from(cmd).spawn().map_err(|e| e.to_string())?;
        let started = watch_child(child, log, paths.log.clone(), Some);
        self.children.lock().unwrap().push(started.pid);
        Ok(started)
    }

    fn session_argv(&self, _pid: u32, workdir: &str, command: &[String], _agent: &str) -> Vec<String> {
        let mut argv: Vec<String> = ["sh", "-c", "cd \"$1\" && shift && exec \"$@\"", "gbx-test", workdir]
            .map(String::from).to_vec();
        argv.extend(command.iter().cloned());
        argv
    }

    fn workdir(&self, _meta: &Meta, paths: &Paths) -> String {
        s(&paths.work)
    }

    fn env(&self, meta: &Meta, _paths: &Paths) -> Vec<(String, String)> {
        let proxy = format!("http://127.0.0.1:{}", self.port(&meta.name));
        let mut env: Vec<(String, String)> = ["HTTP_PROXY", "http_proxy", "HTTPS_PROXY", "https_proxy"]
            .iter().map(|k| (k.to_string(), proxy.clone())).collect();
        env.push(("PATH".into(), std::env::var("PATH").unwrap_or_default()));
        env.push(("GIT_TERMINAL_PROMPT".into(), "0".into()));
        env.extend(GIT_ENV.iter().map(|(k, v)| (k.to_string(), v.to_string())));
        env
    }
}

/// Wait until F holds (10 s at most).
pub async fn wait_until(mut f: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !f() {
        assert!(Instant::now() < end, "timed out");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

pub enum To<'a> {
    Unix(&'a Path),
    Port(u16),
}

#[derive(Debug)]
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub text: String,
    pub json: Value,
}

impl Reply {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
}

fn dechunk(mut data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(eol) = data.windows(2).position(|w| w == b"\r\n") {
        let size = usize::from_str_radix(String::from_utf8_lossy(&data[..eol]).trim(), 16).unwrap_or(0);
        data = &data[eol + 2..];
        if size == 0 || size > data.len() {
            break;
        }
        out.extend_from_slice(&data[..size]);
        data = &data[(size + 2).min(data.len())..];
    }
    out
}

fn request_text(to: &To, method: &str, url: &str, headers: &[(&str, &str)], body: Option<&str>) -> String {
    let mut head = format!("{method} {url} HTTP/1.1\r\nConnection: close\r\n");
    if !headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("host")) {
        head.push_str(&match to {
            To::Unix(_) => "Host: localhost\r\n".to_string(),
            To::Port(p) => format!("Host: 127.0.0.1:{p}\r\n"),
        });
    }
    for (k, v) in headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    if let Some(b) = body {
        head.push_str(&format!("Content-Length: {}\r\n", b.len()));
    }
    head.push_str("\r\n");
    head.push_str(body.unwrap_or(""));
    head
}

/// One HTTP request.
pub async fn call(to: To<'_>, method: &str, url: &str, headers: &[(&str, &str)], body: Option<&Value>) -> Reply {
    let body = body.map(|b| b.to_string());
    let mut headers = headers.to_vec();
    if body.is_some() && !headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("content-type")) {
        headers.push(("Content-Type", "application/json"));
    }
    call_raw(to, method, url, &headers, body.as_deref()).await
}

pub async fn call_raw(to: To<'_>, method: &str, url: &str, headers: &[(&str, &str)], body: Option<&str>) -> Reply {
    let text = request_text(&to, method, url, headers, body);
    let mut raw = Vec::new();
    match to {
        To::Unix(p) => {
            let mut s = tokio::net::UnixStream::connect(p).await.unwrap();
            s.write_all(text.as_bytes()).await.unwrap();
            s.read_to_end(&mut raw).await.unwrap();
        }
        To::Port(port) => {
            let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            s.write_all(text.as_bytes()).await.unwrap();
            s.read_to_end(&mut raw).await.unwrap();
        }
    }
    let end = raw.windows(4).position(|w| w == b"\r\n\r\n").expect("a response head");
    let head = String::from_utf8_lossy(&raw[..end]).into_owned();
    let mut lines = head.split("\r\n");
    let status = lines.next().unwrap().split(' ').nth(1).unwrap().parse().unwrap();
    let headers: Vec<(String, String)> = lines.filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_lowercase(), v.trim().to_string())).collect();
    let mut body = raw[end + 4..].to_vec();
    if headers.iter().any(|(k, v)| k == "transfer-encoding" && v.contains("chunked")) {
        body = dechunk(&body);
    }
    let text = String::from_utf8_lossy(&body).into_owned();
    let json = serde_json::from_str(&text).unwrap_or(Value::Null);
    Reply { status, headers, text, json }
}

/// Read a server-sent event stream into OUT until the test ends.
pub async fn stream(socket: &Path, url: &str, out: Arc<Mutex<String>>) -> tokio::task::JoinHandle<()> {
    let mut s = tokio::net::UnixStream::connect(socket).await.unwrap();
    s.write_all(request_text(&To::Unix(socket), "GET", url, &[], None).as_bytes()).await.unwrap();
    tokio::spawn(async move {
        let mut buf = [0u8; 8192];
        loop {
            match s.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => out.lock().unwrap().push_str(&String::from_utf8_lossy(&buf[..n])),
            }
        }
    })
}
