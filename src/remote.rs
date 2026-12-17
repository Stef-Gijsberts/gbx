// http://git.gbx/, the git remote of a sandbox: 'git http-backend' on your
// repository, with git's own settings limiting what the sandbox can do there
// (see gitremote.rs).
// SPDX-License-Identifier: MIT

use std::pin::Pin;
use std::process::Stdio;
use std::task::{Context, Poll};

use bytes::Bytes;
use http_body_util::BodyExt;
use hyper::body::{Frame, Incoming};
use hyper::header::{HeaderName, HeaderValue};
use hyper::{Method, Request, Response, StatusCode};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc;

use crate::config::TOOLS;
use crate::gitremote::{refs, upload_hide, PREFIX};
use crate::proxy::{text, Body, BoxError, OnPush};
use crate::util::{basename, dirname};

/// A response body fed by a channel.
struct Channel(mpsc::Receiver<Bytes>);

impl hyper::body::Body for Channel {
    type Data = Bytes;
    type Error = BoxError;

    fn poll_frame(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Result<Frame<Bytes>, BoxError>>> {
        self.0.poll_recv(cx).map(|c| c.map(|c| Ok(Frame::data(c))))
    }
}

fn header(req: &Request<Incoming>, name: &str) -> Option<String> {
    req.headers().get(name).map(|v| String::from_utf8_lossy(v.as_bytes()).into_owned())
}

/// Serve the remote of sandbox NAME for one HTTP request, with git
/// http-backend on GIT_DIR.  ON_PUSH(changes) is called after a push, with
/// the branches it changed.
pub async fn serve(req: Request<Incoming>, git_dir: &str, name: &str, on_push: Option<OnPush>) -> Response<Body> {
    let base = url::Url::parse("http://x").unwrap();
    let Ok(url) = url::Url::options().base_url(Some(&base)).parse(&req.uri().to_string()) else {
        return text(StatusCode::NOT_FOUND, "gbx: not a git remote path\n");
    };
    let path = url.path();
    if !["/info/refs", "/git-upload-pack", "/git-receive-pack", "/HEAD"].contains(&path) {
        return text(StatusCode::NOT_FOUND, "gbx: not a git remote path\n");
    }
    let service = url.query_pairs().find(|(k, _)| k == "service").map(|(_, v)| v.into_owned());
    let push = path == "/git-receive-pack" || (path == "/info/refs" && service.as_deref() == Some("git-receive-pack"));
    let mut config: Vec<(String, String)> = [
        ("http.receivepack", "true"), ("http.uploadpack", "true"),
        // Your hooks are yours: they don't run for a sandbox's pushes.
        ("core.hooksPath", "/dev/null"),
        ("receive.fsckObjects", "true"), ("transfer.fsckObjects", "true"),
        ("receive.maxInputSize", "2147483648"),
        ("receive.denyDeleteCurrent", "true"),
        // A sandbox writes gbx/NAME/* and nothing else.
        ("receive.hideRefs", "refs/"),
    ].iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    config.push(("receive.hideRefs".into(), format!("!{PREFIX}{name}/")));
    config.extend(upload_hide(name));

    let mut cmd = tokio::process::Command::new(TOOLS.git);
    cmd.arg("http-backend").env_clear();
    for var in ["PATH", "HOME"] {
        if let Some(v) = std::env::var_os(var) {
            cmd.env(var, v);
        }
    }
    cmd.env("GIT_PROJECT_ROOT", dirname(git_dir))
        .env("GIT_HTTP_EXPORT_ALL", "1")
        .env("PATH_INFO", format!("/{}{path}", basename(git_dir)))
        .env("QUERY_STRING", url.query().unwrap_or(""))
        .env("REQUEST_METHOD", req.method().as_str())
        .env("CONTENT_TYPE", header(&req, "content-type").unwrap_or_default())
        .env("REMOTE_USER", format!("gbx-{name}"))
        .env("REMOTE_ADDR", "127.0.0.1")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_COUNT", config.len().to_string());
    for (var, name) in [("CONTENT_LENGTH", "content-length"), ("HTTP_CONTENT_ENCODING", "content-encoding"),
                        ("GIT_PROTOCOL", "git-protocol")] {
        if let Some(v) = header(&req, name).filter(|v| !v.is_empty()) {
            cmd.env(var, v);
        }
    }
    for (i, (k, v)) in config.iter().enumerate() {
        cmd.env(format!("GIT_CONFIG_KEY_{i}"), k).env(format!("GIT_CONFIG_VALUE_{i}"), v);
    }
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());

    let failed = || text(StatusCode::INTERNAL_SERVER_ERROR, "");
    let before = if push && req.method() == Method::POST {
        match refs(git_dir, name).await {
            Ok(r) => Some(r),
            Err(_) => return failed(),
        }
    } else {
        None
    };
    let Ok(mut cgi) = cmd.spawn() else { return failed() };
    let (mut stdin, mut stdout, mut stderr) =
        (cgi.stdin.take().unwrap(), cgi.stdout.take().unwrap(), cgi.stderr.take().unwrap());
    let mut body = req.into_body();
    tokio::spawn(async move {
        while let Some(Ok(frame)) = body.frame().await {
            if let Ok(data) = frame.into_data() {
                if stdin.write_all(&data).await.is_err() {
                    return;
                }
            }
        }
    });
    let errors = tokio::spawn(async move {
        let mut text = Vec::new();
        let mut buf = [0u8; 4096];
        while let Ok(n) = stderr.read(&mut buf).await {
            if n == 0 {
                break;
            }
            if text.len() < 4096 {
                text.extend_from_slice(&buf[..n]);
            }
        }
        String::from_utf8_lossy(&text).into_owned()
    });

    // Before answering, so that the push is recorded when 'git push' returns.
    let git_dir = git_dir.to_string();
    let name = name.to_string();
    let finish = move |mut cgi: tokio::process::Child| async move {
        let code = cgi.wait().await.ok().and_then(|s| s.code());
        if let Some(before) = before {
            if let Ok(after) = refs(&git_dir, &name).await {
                let mut changes: Vec<Value> = Vec::new();
                for branch in before.keys().chain(after.keys().filter(|b| !before.contains_key(*b))) {
                    let (from, to) = (before.get(branch), after.get(branch));
                    if from != to {
                        changes.push(json!({ "branch": branch, "from": from, "to": to }));
                    }
                }
                if let (false, Some(on_push)) = (changes.is_empty(), &on_push) {
                    on_push(changes);
                }
            }
        }
        code
    };

    let mut head = Vec::new();
    let mut buf = vec![0u8; 65536];
    let end = loop {
        if let Some(i) = head.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
        match stdout.read(&mut buf).await {
            Ok(n) if n > 0 => head.extend_from_slice(&buf[..n]),
            _ => {
                let code = finish(cgi).await;
                let stderr = errors.await.unwrap_or_default();
                let code = code.map_or("null".to_string(), |c| c.to_string());
                return text(StatusCode::INTERNAL_SERVER_ERROR,
                            &format!("gbx: git http-backend failed ({code}): {stderr}\n"));
            }
        }
    };
    let mut status = StatusCode::OK;
    let mut res = Response::builder();
    for line in String::from_utf8_lossy(&head[..end]).split("\r\n") {
        let Some(i) = line.find(':').filter(|i| *i > 0) else { continue };
        let (k, v) = (line[..i].trim(), line[i + 1..].trim());
        if k.eq_ignore_ascii_case("status") {
            let digits: String = v.chars().take_while(char::is_ascii_digit).collect();
            status = digits.parse().ok().and_then(|n| StatusCode::from_u16(n).ok())
                .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        } else if let (Ok(k), Ok(v)) = (HeaderName::from_bytes(k.as_bytes()), HeaderValue::from_str(v)) {
            res = res.header(k, v);
        }
    }
    let (tx, rx) = mpsc::channel(16);
    let rest = Bytes::copy_from_slice(&head[end + 4..]);
    tokio::spawn(async move {
        let mut open = rest.is_empty() || tx.send(rest).await.is_ok();
        loop {
            match stdout.read(&mut buf).await {
                Ok(n) if n > 0 => {
                    // Keep reading if the client is gone, so that git finishes.
                    open = open && tx.send(Bytes::copy_from_slice(&buf[..n])).await.is_ok();
                }
                _ => break,
            }
        }
        finish(cgi).await;
        drop(tx);
    });
    res.status(status).body(Channel(rx).boxed_unsync()).unwrap_or_else(|_| failed())
}
