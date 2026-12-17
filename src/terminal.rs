// SPDX-License-Identifier: MIT

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::time::Duration;

use base64::{engine::general_purpose::STANDARD, Engine};
use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::{Method, Request};
use serde_json::{json, Value};
use tokio::io::unix::AsyncFd;
use tokio::net::UnixStream;
use tokio::signal::unix::{signal, SignalKind};

struct Terminal {
    tty: AsyncFd<File>,
    original: libc::termios,
}

impl Terminal {
    fn open() -> io::Result<Self> {
        let tty = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY)
            .open("/dev/tty")?;
        // SAFETY: AsyncFd owns the File, which keeps the same open fd until drop.
        let tty = unsafe { AsyncFd::register_with_interest(tty, tokio::io::Interest::READABLE) }?;
        let fd = tty.get_ref().as_raw_fd();
        // SAFETY: fd is an open terminal, and the termios values have valid storage.
        let original = unsafe {
            let mut original = std::mem::zeroed();
            if libc::tcgetattr(fd, &mut original) < 0 {
                return Err(io::Error::last_os_error());
            }
            let mut raw = original;
            libc::cfmakeraw(&mut raw);
            if libc::tcsetattr(fd, libc::TCSANOW, &raw) < 0 {
                return Err(io::Error::last_os_error());
            }
            original
        };
        Ok(Self { tty, original })
    }

    fn size(&self) -> io::Result<Value> {
        // SAFETY: TIOCGWINSZ writes a winsize into the provided storage.
        unsafe {
            let mut size: libc::winsize = std::mem::zeroed();
            if libc::ioctl(self.tty.get_ref().as_raw_fd(), libc::TIOCGWINSZ, &mut size) < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(json!({"cols": size.ws_col, "rows": size.ws_row}))
        }
    }

    async fn read(&self, buffer: &mut [u8]) -> io::Result<usize> {
        loop {
            let mut ready = self.tty.readable().await?;
            if let Ok(result) = ready.try_io(|tty| tty.get_ref().read(buffer)) {
                return result;
            }
        }
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        // SAFETY: restores the saved settings while the same fd is still open.
        unsafe {
            libc::tcsetattr(
                self.tty.get_ref().as_raw_fd(),
                libc::TCSANOW,
                &self.original,
            )
        };
    }
}

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

async fn request(
    state: &Path,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> Result<hyper::body::Incoming> {
    let stream = UnixStream::connect(crate::client::socket_path(state)).await?;
    let (mut client, connection) =
        hyper::client::conn::http1::handshake(hyper_util::rt::TokioIo::new(stream)).await?;
    tokio::spawn(connection);
    let response = client
        .send_request(
            Request::builder()
                .method(method)
                .uri(path)
                .header("Host", "gbx")
                .header("Connection", "close")
                .header("Content-Type", "application/json")
                .body(Full::new(body.map_or_else(Bytes::new, |data| {
                    Bytes::from(data.to_string())
                })))?,
        )
        .await?;
    if !response.status().is_success() {
        let status = response.status();
        let data = response.into_body().collect().await?.to_bytes();
        let value: Value = serde_json::from_slice(&data).unwrap_or_default();
        return Err(value["error"]
            .as_str()
            .map_or_else(|| status.to_string(), str::to_owned)
            .into());
    }
    Ok(response.into_body())
}

async fn post(state: &Path, path: &str, body: Value) -> Result<()> {
    tokio::time::timeout(Duration::from_secs(5), async {
        request(state, Method::POST, path, Some(body))
            .await?
            .collect()
            .await?;
        Ok(())
    })
    .await?
}

pub async fn attach(state: &Path, id: &str) -> Result<()> {
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err("invalid terminal session ID".into());
    }
    let path = format!("/api/sessions/{id}");
    let info = request(state, Method::GET, &path, None)
        .await?
        .collect()
        .await?
        .to_bytes();
    let info: Value = serde_json::from_slice(&info)?;
    let running = info["running"] == true;

    let mut resize = signal(SignalKind::window_change())?;
    let mut hangup = signal(SignalKind::hangup())?;
    let mut terminate = signal(SignalKind::terminate())?;
    eprintln!("Press Ctrl+] to detach.");
    let tty = Terminal::open()?;
    let resize_path = format!("{path}/resize");
    let input_path = format!("{path}/input");
    if running {
        post(state, &resize_path, tty.size()?).await?;
    }
    let mut stream = request(state, Method::GET, &format!("{path}/stream"), None).await?;
    let mut pending = Vec::new();
    let mut input = [0; 4096];
    let mut stdout = io::stdout();
    loop {
        tokio::select! {
            _ = hangup.recv() => break,
            _ = terminate.recv() => break,
            _ = resize.recv(), if running => post(state, &resize_path, tty.size()?).await?,
            read = tty.read(&mut input), if running => {
                let read = read?;
                if read == 0 { break; }
                let end = input[..read].iter().position(|&b| b == 0x1d);
                let bytes = &input[..end.unwrap_or(read)];
                if !bytes.is_empty() {
                    let data: String = bytes.iter().copied().map(char::from).collect();
                    post(state, &input_path, json!({"binary": true, "data": data})).await?;
                }
                if end.is_some() { break; }
            }
            frame = stream.frame() => {
                let Some(frame) = frame else { return Err("terminal stream closed".into()) };
                let Ok(data) = frame?.into_data() else { continue };
                pending.extend_from_slice(&data);
                let mut consumed = 0;
                for line in pending.split_inclusive(|&byte| byte == b'\n') {
                    let Some(line) = line.strip_suffix(b"\n") else { break };
                    consumed += line.len() + 1;
                    if let Some(data) = line.strip_prefix(b"data: ") {
                        if data.starts_with(b"{") {
                            return Ok(());
                        }
                        stdout.write_all(&STANDARD.decode(data)?)?;
                        stdout.flush()?;
                    }
                }
                pending.drain(..consumed);
            }
        }
    }
    Ok(())
}
