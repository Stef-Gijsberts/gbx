// Show the artifact an issue's agent presented.  The agent writes files to
// ~/artifact in its sandbox; this serves them, read-only, on a localhost port
// of their own.  That is another origin than the UI, and every response is
// sandboxed (no same-origin access), so what a page runs cannot reach gbx or
// another artifact.  The agent controls the directory, so every path is
// resolved and must stay inside it (no symlinks out).
// SPDX-License-Identifier: MIT

use std::convert::Infallible;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use bytes::Bytes;
use http_body_util::Full;
use hyper::{Request, Response, StatusCode};
use serde_json::{json, Value};

use crate::sandbox::Sandboxes;
use crate::util::iso_time;

fn content_type(file: &Path) -> &'static str {
    match file.extension().and_then(|e| e.to_str()).map(str::to_lowercase).as_deref() {
        Some("html") => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("js") | Some("mjs") => "text/javascript; charset=utf-8",
        Some("json") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("txt") | Some("md") => "text/plain; charset=utf-8",
        Some("woff2") => "font/woff2",
        Some("wasm") => "application/wasm",
        Some("ico") => "image/x-icon",
        _ => "application/octet-stream",
    }
}

const HEADERS: &[(&str, &str)] = &[
    ("Content-Security-Policy", "sandbox allow-scripts allow-forms allow-modals; default-src 'self' data: blob: 'unsafe-inline' 'unsafe-eval'"),
    ("X-Content-Type-Options", "nosniff"),
    ("Cache-Control", "no-store"),
    ("Access-Control-Allow-Origin", "*"),
];

pub struct Artifacts {
    sandboxes: Sandboxes,
    listening: Mutex<Option<(u16, tokio::task::JoinHandle<()>)>>,
}

impl Artifacts {
    pub fn new(sandboxes: Sandboxes) -> Self {
        Artifacts { sandboxes, listening: Mutex::new(None) }
    }

    pub fn dir(&self, name: &str) -> PathBuf {
        self.sandboxes.paths(name).home.join("artifact")
    }

    /// The real path of REL inside the artifact of NAME, if it is a file there.
    fn resolve(&self, name: &str, rel: &str) -> Option<PathBuf> {
        let base = std::fs::canonicalize(self.dir(name)).ok()?;
        let file = std::fs::canonicalize(base.join(rel)).ok()?;
        (file.starts_with(&base) && file != base && file.is_file()).then_some(file)
    }

    /// { url, at } when NAME presented an artifact.
    pub async fn info(self: &std::sync::Arc<Self>, name: &str) -> Option<Value> {
        let index = self.resolve(name, "index.html")?;
        let port = self.listen().await.ok()?;
        let mtime = std::fs::metadata(&index).ok()?.modified().ok()?;
        let ms = mtime.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as u64;
        let encoded: String = url::form_urlencoded::byte_serialize(name.as_bytes()).collect();
        Some(json!({ "url": format!("http://localhost:{port}/{encoded}/?v={ms}"), "at": iso_time(ms) }))
    }

    async fn listen(self: &std::sync::Arc<Self>) -> std::io::Result<u16> {
        if let Some((port, _)) = &*self.listening.lock().unwrap() {
            return Ok(*port);
        }
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
        let port = listener.local_addr()?.port();
        let weak = std::sync::Arc::downgrade(self);
        let task = tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else { continue };
                let weak = weak.clone();
                tokio::spawn(async move {
                    let service = hyper::service::service_fn(move |req| {
                        let this = weak.upgrade();
                        async move {
                            Ok::<_, Infallible>(match this {
                                Some(this) => this.serve(req, port).await,
                                None => reply(StatusCode::SERVICE_UNAVAILABLE, None, Bytes::new()),
                            })
                        }
                    });
                    let _ = hyper::server::conn::http1::Builder::new()
                        .serve_connection(hyper_util::rt::TokioIo::new(stream), service).await;
                });
            }
        });
        let mut slot = self.listening.lock().unwrap();
        if let Some((port, _)) = &*slot {
            task.abort();
            return Ok(*port);
        }
        *slot = Some((port, task));
        Ok(port)
    }

    async fn serve(&self, req: Request<hyper::body::Incoming>, port: u16) -> Response<Full<Bytes>> {
        let host = req.headers().get("host").and_then(|h| h.to_str().ok()).unwrap_or("");
        if host != format!("localhost:{port}") {
            return reply(StatusCode::FORBIDDEN, None, Bytes::new());
        }
        if req.method() != hyper::Method::GET && req.method() != hyper::Method::HEAD {
            return reply(StatusCode::METHOD_NOT_ALLOWED, None, Bytes::new());
        }
        let mut parts: Vec<String> = Vec::new();
        for p in req.uri().path().split('/').skip(1) {
            match percent_decode(p) {
                Some(s) => parts.push(s),
                None => return reply(StatusCode::BAD_REQUEST, None, Bytes::new()),
            }
        }
        if parts.is_empty() {
            return reply(StatusCode::NOT_FOUND, None, Bytes::new());
        }
        let name = parts.remove(0);
        let rel = parts.join("/");
        if name.is_empty() || rel.contains('\0') || !self.sandboxes.exists(&name) {
            return reply(StatusCode::NOT_FOUND, None, Bytes::new());
        }
        let target = if rel.is_empty() || rel.ends_with('/') { format!("{rel}index.html") } else { rel };
        let Some(file) = self.resolve(&name, &target) else { return reply(StatusCode::NOT_FOUND, None, Bytes::new()) };
        let Ok(data) = tokio::fs::read(&file).await else { return reply(StatusCode::NOT_FOUND, None, Bytes::new()) };
        let body = if req.method() == hyper::Method::HEAD { Bytes::new() } else { Bytes::from(data) };
        reply(StatusCode::OK, Some(content_type(&file)), body)
    }

    pub fn close(&self) {
        if let Some((_, task)) = self.listening.lock().unwrap().take() {
            task.abort();
        }
    }
}

fn percent_decode(s: &str) -> Option<String> {
    let bytes: Vec<u8> = percent_encoding::percent_decode_str(s).collect();
    String::from_utf8(bytes).ok()
}

fn reply(status: StatusCode, content_type: Option<&str>, body: Bytes) -> Response<Full<Bytes>> {
    let mut res = Response::builder().status(status);
    for (k, v) in HEADERS {
        res = res.header(*k, *v);
    }
    if let Some(t) = content_type {
        res = res.header("Content-Type", t);
    }
    res.body(Full::new(body)).unwrap()
}
