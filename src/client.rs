// Talking to gbxd over its Unix socket, starting it if needed.
// SPDX-License-Identifier: MIT

use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::io::AsRawFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::{json, Value};

use crate::config;

pub fn socket_path(state: &Path) -> PathBuf {
    state.join("gbxd.sock")
}

#[derive(Debug)]
pub struct ClientError {
    /// The HTTP status, or none if gbxd could not be reached.
    pub status: Option<u16>,
    pub message: String,
    pub unreachable: bool,
}

impl std::fmt::Display for ClientError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

fn unreachable(e: std::io::Error) -> ClientError {
    use std::io::ErrorKind::*;
    let gone = matches!(e.kind(), NotFound | ConnectionRefused | ConnectionReset);
    ClientError { status: None, message: e.to_string(), unreachable: gone }
}

pub fn request(state: &Path, method: &str, url: &str, body: Option<&Value>) -> Result<Value, ClientError> {
    let mut stream = UnixStream::connect(socket_path(state)).map_err(unreachable)?;
    stream.set_read_timeout(Some(Duration::from_secs(600))).ok();
    let data = body.map(|b| b.to_string());
    let mut head = format!("{method} {url} HTTP/1.1\r\nHost: gbx\r\nConnection: close\r\n");
    if let Some(d) = &data {
        head.push_str(&format!("Content-Type: application/json\r\nContent-Length: {}\r\n", d.len()));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).and_then(|_| stream.write_all(data.as_deref().unwrap_or("").as_bytes()))
        .map_err(unreachable)?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).map_err(unreachable)?;
    let end = raw.windows(4).position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| ClientError { status: None, message: "bad response from gbxd".into(), unreachable: true })?;
    let head = String::from_utf8_lossy(&raw[..end]).into_owned();
    let status: u16 = head.split(' ').nth(1).and_then(|s| s.parse().ok()).unwrap_or(500);
    let chunked = head.lines().any(|l| l.to_lowercase().starts_with("transfer-encoding:") && l.to_lowercase().contains("chunked"));
    let mut body = raw[end + 4..].to_vec();
    if chunked {
        body = dechunk(&body);
    }
    let text = String::from_utf8_lossy(&body).into_owned();
    let parsed: Value = if text.is_empty() { Value::Null } else { serde_json::from_str(&text).unwrap_or(json!({ "error": text })) };
    if status >= 400 {
        let message = parsed["error"].as_str().map(str::to_string).unwrap_or_else(|| format!("{method} {url}: {status}"));
        return Err(ClientError { status: Some(status), message, unreachable: false });
    }
    Ok(parsed)
}

fn dechunk(mut data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(eol) = data.windows(2).position(|w| w == b"\r\n") {
        let size = usize::from_str_radix(String::from_utf8_lossy(&data[..eol]).split(';').next().unwrap_or("").trim(), 16).unwrap_or(0);
        data = &data[eol + 2..];
        if size == 0 || size > data.len() {
            break;
        }
        out.extend_from_slice(&data[..size]);
        data = &data[(size + 2).min(data.len())..];
    }
    out
}

pub fn daemon_info(state: &Path) -> Result<Option<Value>, ClientError> {
    match request(state, "GET", "/api/info", None) {
        Ok(info) => {
            let port = info["ui"].as_str().and_then(|u| url::Url::parse(u).ok()).and_then(|u| u.port());
            Ok(if port.is_none_or(|p| p == 0) { None } else { Some(info) })
        }
        Err(e) if e.unreachable => Ok(None),
        Err(e) => Err(e),
    }
}

fn current(info: &Option<Value>) -> bool {
    info.as_ref().is_some_and(|i| i["revision"] == config::daemon_revision())
}

/// Start gbxd, or replace an idle one of another revision; startup and
/// replacement are serialized across simultaneous gbx commands.
pub fn ensure_daemon(state: &Path) -> Result<Value, String> {
    let info = daemon_info(state).map_err(|e| e.message)?;
    if current(&info) {
        return Ok(info.unwrap());
    }
    crate::util::mkdir_p(state, 0o700).map_err(|e| e.to_string())?;
    let lock = OpenOptions::new().create(true).truncate(false).write(true).mode(0o600).open(state.join(".startup.lock"))
        .map_err(|e| e.to_string())?;
    if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX) } != 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    let result = start_or_replace(state);
    drop(lock);
    result
}

fn start_or_replace(state: &Path) -> Result<Value, String> {
    let info = daemon_info(state).map_err(|e| e.message)?;
    if current(&info) {
        return Ok(info.unwrap());
    }
    if let Some(info) = info {
        let busy = match info.get("busy").and_then(Value::as_bool) {
            Some(b) => b,
            None => {
                let sandboxes = request(state, "GET", "/api/sandboxes", None).map_err(|e| e.message)?;
                sandboxes.as_array().into_iter().flatten().any(|s| s["status"] != "failed" && s["status"] != "stopped")
                    || state.join(".login").join("launcher.json").exists()
            }
        };
        if busy {
            return Ok(info);
        }
        match request(state, "POST", "/api/shutdown", Some(&json!({ "ifIdle": true }))) {
            Ok(_) => {}
            Err(e) if e.status == Some(409) => return Ok(info),
            Err(e) => return Err(e.message),
        }
        let mut i = 0;
        while socket_path(state).exists() {
            if i == 100 {
                return Err("the previous gbxd did not shut down".into());
            }
            std::thread::sleep(Duration::from_millis(100));
            i += 1;
        }
    }
    let log_file = state.join("gbxd.log");
    let log = OpenOptions::new().create(true).append(true).mode(0o600).open(&log_file).map_err(|e| e.to_string())?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut cmd = Command::new(exe);
    cmd.args(["daemon", "run", "--state"]).arg(state).current_dir("/").stdin(Stdio::null())
        .stdout(log.try_clone().map_err(|e| e.to_string())?).stderr(log);
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    // Reap it if it exits early; the daemon is otherwise on its own.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    for _ in 0..100 {
        std::thread::sleep(Duration::from_millis(100));
        let started = daemon_info(state).map_err(|e| e.message)?;
        if current(&started) {
            return Ok(started.unwrap());
        }
    }
    let _ = fs::metadata(&log_file);
    Err(format!("gbxd did not start; see {}", log_file.display()))
}
