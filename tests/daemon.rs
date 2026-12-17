// gbxd: its API on the Unix socket, the UI's checks, and a whole session
// through the API, with local "containers".
// SPDX-License-Identifier: MIT

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use common::*;
use gbx::daemon::Daemon;
use gbx::sandbox::{CreateOptions, SessionOptions};
use serde_json::{json, Value};

struct Started {
    state: PathBuf,
    daemon: Daemon,
    port: u16,
    token: String,
    fail: Arc<AtomicBool>,
    _children: Children,
}

impl Started {
    fn socket(&self) -> &Path {
        self.daemon.socket()
    }

    async fn unix(&self, method: &str, url: &str, body: Option<Value>) -> Reply {
        call(To::Unix(self.socket()), method, url, &[], body.as_ref()).await
    }
}

async fn start() -> Started {
    let state = state();
    let (launcher, children, fail) = local_launcher();
    let daemon = Daemon::new(&state, launcher, Some(0));
    daemon.listen().await.unwrap();
    let port = daemon.ui_port();
    let token = daemon.token().to_string();
    Started { state, daemon, port, token, fail, _children: children }
}

fn enc(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_ui_needs_the_token_its_own_host_and_origin_and_json() {
    let t = start().await;
    let port = t.port;
    let host = format!("127.0.0.1:{port}");
    let origin = format!("http://{host}");
    let web = |method: &'static str, url: String, headers: Vec<(String, String)>, body: Option<Value>| {
        async move {
            let h: Vec<(&str, &str)> = headers.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
            match body {
                Some(b) => call_raw(To::Port(port), method, &url, &h, Some(&b.to_string())).await,
                None => call_raw(To::Port(port), method, &url, &h, None).await,
            }
        }
    };
    let h = |pairs: &[(&str, &str)]| pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<Vec<_>>();

    assert_eq!(web("GET", "/api/sandboxes".into(), vec![], None).await.status, 401);
    assert_eq!(web("GET", "/".into(), vec![], None).await.status, 401);
    assert_eq!(web("GET", "/login?token=wrong".into(), vec![], None).await.status, 401);
    // DNS rebinding: another name for this address.
    let evil = format!("evil.example:{port}");
    assert_eq!(web("GET", format!("/login?token={}", t.token), h(&[("Host", &evil)]), None).await.status, 403);

    let login = web("GET", format!("/login?token={}", t.token), vec![], None).await;
    assert_eq!(login.status, 303);
    let cookie = login.header("set-cookie").unwrap().to_string();
    assert!(cookie.contains("HttpOnly") && cookie.contains("SameSite=Strict"));
    let auth = cookie.split(';').next().unwrap().to_string();

    let page = web("GET", "/".into(), h(&[("Cookie", &auth)]), None).await;
    assert_eq!(page.status, 200);
    let csp = page.header("content-security-policy").unwrap();
    assert!(csp.contains("script-src 'none'") && csp.contains("frame-ancestors 'none'"));
    assert_eq!(page.header("x-content-type-options"), Some("nosniff"));
    assert_eq!(web("GET", "/api/sandboxes".into(), h(&[("Cookie", &auth)]), None).await.status, 200);
    assert!(page.text.contains("Repository path"));
    assert_eq!(web("GET", "/style.css".into(), h(&[("Cookie", &auth)]), None).await.status, 200);
    assert_eq!(web("GET", "/app.js".into(), h(&[("Cookie", &auth)]), None).await.status, 404);

    let form = |origin: &str| {
        let origin = origin.to_owned();
        let auth = auth.clone();
        async move {
            call_raw(To::Port(port), "POST", "/actions",
                &[("Cookie", &auth), ("Origin", &origin), ("Content-Type", "application/x-www-form-urlencoded")],
                Some("action=policy-default&preset=balanced&view=settings")).await
        }
    };
    assert_eq!(form("http://evil.example").await.status, 403);
    let response = form(&origin).await;
    assert_eq!(response.status, 303, "{}", response.text);
    assert_eq!(response.header("location"), Some("/?view=settings"));
    assert_eq!(t.unix("GET", "/api/policy", None).await.json["default"], "balanced");

    let change = json!({ "preset": "llm-only" });
    let json_type = ("Content-Type", "application/json");
    // No Origin, another site's Origin, or a form's content type: refused.
    assert_eq!(web("POST", "/api/policy/default".into(), h(&[("Cookie", &auth), json_type]), Some(change.clone())).await.status, 403);
    assert_eq!(web("POST", "/api/policy/default".into(), h(&[("Cookie", &auth), ("Origin", "http://evil.example"), json_type]),
                   Some(change.clone())).await.status, 403);
    assert_eq!(web("POST", "/api/policy/default".into(), h(&[("Cookie", &auth), ("Origin", &origin), ("Content-Type", "text/plain")]),
                   Some(change.clone())).await.status, 415);
    assert_eq!(web("POST", "/api/policy/default".into(), h(&[("Cookie", &auth), ("Origin", &origin), json_type]),
                   Some(change.clone())).await.status, 200);
    // Some things only the gbx command may do.
    let r = web("POST", "/api/shutdown".into(), h(&[("Cookie", &auth), ("Origin", &origin), json_type]), Some(json!({}))).await;
    assert!([403, 404].contains(&r.status), "{}", r.status);
    // The UI link is only for the gbx command.
    assert_eq!(web("GET", "/api/info".into(), h(&[("Cookie", &auth)]), None).await.json["ui"], Value::Null);
    t.daemon.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn quick_launch_prefers_main_then_master_then_the_current_branch() {
    let t = start().await;
    let project = repo();
    git(&project, &["branch", "master"]);
    git(&project, &["checkout", "-qb", "release"]);
    for (name, expected) in [("one", "main"), ("two", "master"), ("three", "release")] {
        let created = t.unix("POST", "/api/sandboxes", Some(json!({ "project": project, "agent": "shell", "name": name, "defaultBase": true }))).await;
        assert_eq!(created.status, 201, "{}", created.text);
        assert_eq!(created.json["baseBranch"], expected);
        assert_eq!(git(&t.daemon.sandboxes.paths(name).work, &["branch", "--show-current"]), expected);
        if expected != "release" {
            git(&project, &["branch", "-D", expected]);
        }
    }
    t.daemon.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn concurrent_launches_get_project_local_labels_and_remain_addressable_after_renaming() {
    let t = start().await;
    let project = repo();
    let ids = ["13bbd3d8-a8bc-4e31-b732-81bc4f3fcdf2", "8739327a-ee18-467e-b57d-1fa64b99c1e7"];
    let body = |id: &str| Some(json!({ "project": project, "agent": "shell", "defaultBase": true, "launchId": id }));
    let (a, b) = tokio::join!(t.unix("POST", "/api/sandboxes", body(ids[0])), t.unix("POST", "/api/sandboxes", body(ids[1])));
    assert_eq!((a.status, b.status), (201, 201), "{} {}", a.text, b.text);
    assert_eq!((a.json["launchId"].as_str().unwrap(), b.json["launchId"].as_str().unwrap()), (ids[0], ids[1]));
    assert_ne!(a.json["name"], b.json["name"]);
    let mut labels = vec![a.json["label"].as_str().unwrap().to_string(), b.json["label"].as_str().unwrap().to_string()];
    labels.sort();
    assert_eq!(labels, ["shell-1", "shell-2"]);
    let list = t.unix("GET", "/api/sandboxes", None).await;
    let mut listed: Vec<&str> = list.json.as_array().unwrap().iter().map(|s| s["launchId"].as_str().unwrap()).collect();
    listed.sort();
    assert_eq!(listed, ids);

    let first = if a.json["label"] == "shell-1" { a.json.clone() } else { b.json.clone() };
    let first_name = first["name"].as_str().unwrap().to_string();
    let sb = &t.daemon.sandboxes;
    let other = sb.create(CreateOptions::new("shell", &s(&repo()))).await.unwrap();
    assert_eq!(other.label.as_deref(), Some("shell-1"));
    let rename_url = format!("/api/sandboxes/{first_name}/rename");
    assert_eq!(t.unix("POST", &rename_url, Some(json!({ "label": "shell-2" }))).await.status, 409);
    assert_eq!(t.unix("POST", &rename_url, Some(json!({ "label": "Review fixes" }))).await.json, json!({ "label": "Review fixes" }));
    assert_eq!(t.unix("GET", &format!("/api/sandboxes/{first_name}"), None).await.json["label"], "Review fixes");
    assert_eq!(sb.create(CreateOptions::new("shell", &s(&project))).await.unwrap().label.as_deref(), Some("shell-3"));

    let mut legacy = sb.load(&other.name).unwrap();
    legacy.label = None;
    legacy.original_label = None;
    sb.save(&legacy).unwrap();
    sb.clean_up().await;
    assert_eq!(sb.load(&other.name).unwrap().label.as_deref(), Some("shell-1"));

    let session = sb.session(&first_name, SessionOptions { command: Some(vec!["sh".into(), "-c".into(), "read line".into()]),
                                                            ..Default::default() }).await.unwrap();
    assert!(session.running());
    let remove = t.unix("POST", "/api/projects/remove", Some(json!({ "path": project, "deleteSandboxes": true }))).await;
    assert_eq!(remove.status, 200, "{}", remove.text);
    assert_eq!(sb.names(), [other.name.clone()]);
    wait_until(|| !session.running()).await;
    t.daemon.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn new_sandboxes_use_the_project_environment_preference_and_keep_the_automatic_default() {
    let t = start().await;
    let project = repo();
    for file in ["manifest.scm", "guix.scm"] {
        fs::write(project.join(file), ";; test manifest\n").unwrap();
    }
    t.unix("POST", "/api/projects", Some(json!({ "path": project }))).await;
    let list = t.unix("GET", "/api/projects", None).await;
    assert_eq!(list.json[0]["manifests"], json!(["manifest.scm", "guix.scm"]));
    assert_eq!(list.json[0]["environment"], "automatic");
    let create = |extra: Value| {
        let mut body = json!({ "project": project, "agent": "shell", "defaultBase": true });
        body.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        t.unix("POST", "/api/sandboxes", Some(body))
    };
    let path = |f: &str| json!(s(&project.join(f)));
    assert_eq!(create(json!({})).await.json["manifest"], path("manifest.scm"));
    for (environment, expected) in [("none", None), ("guix.scm", Some("guix.scm")), ("manifest.scm", Some("manifest.scm")),
                                    ("automatic", Some("manifest.scm"))] {
        assert_eq!(t.unix("POST", "/api/projects/environment", Some(json!({ "path": project, "environment": environment }))).await.status, 200);
        let created = create(json!({})).await;
        assert_eq!(created.status, 201, "{}", created.text);
        assert_eq!(created.json["manifest"], expected.map(path).unwrap_or(Value::Null), "{environment}");
    }
    assert_eq!(create(json!({ "autoManifest": false })).await.json["manifest"], Value::Null);
    fs::remove_file(project.join("manifest.scm")).unwrap();
    assert_eq!(create(json!({})).await.json["manifest"], path("guix.scm"));
    assert_eq!(t.unix("POST", "/api/projects/environment", Some(json!({ "path": project, "environment": "manifest.scm" }))).await.status, 400);
    t.daemon.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_guix_launch_suggests_standard_packages_only_when_an_automatic_project_manifest_was_used() {
    let t = start().await;
    let project = repo();
    let manifest = project.join("manifest.scm");
    fs::write(&manifest, ";; test manifest\n").unwrap();
    t.fail.store(true, Ordering::SeqCst);
    for (options, suggested) in [(json!({}), true), (json!({ "autoManifest": false }), false), (json!({ "manifest": manifest }), false)] {
        let mut body = json!({ "project": project, "agent": "shell" });
        body.as_object_mut().unwrap().extend(options.as_object().unwrap().clone());
        let created = t.unix("POST", "/api/sandboxes", Some(body)).await;
        assert_eq!(created.status, 201, "{}", created.text);
        let url = format!("/api/sandboxes/{}", created.json["name"].as_str().unwrap());
        let failed = t.unix("POST", &format!("{url}/sessions"), Some(json!({}))).await;
        assert_eq!(failed.status, 500, "{}", failed.text);
        assert!(failed.json["error"].as_str().unwrap().contains("guix shell exited"), "{}", failed.text);
        assert_eq!(failed.json["suggestStandardPackages"] == true, suggested);
        let summary = t.unix("GET", &url, None).await;
        assert_eq!(summary.json["status"], "failed");
        assert_eq!(summary.json["suggestStandardPackages"] == true, suggested);
    }
    t.daemon.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn merging_the_last_issue_branch_in_code_marks_the_issue_merged_and_stops_its_sandbox() {
    let t = start().await;
    let project = repo();
    let sb = &t.daemon.sandboxes;
    let mut o = CreateOptions::new("claude", &s(&project));
    o.name = Some("issue".into());
    o.issue = Some("add two files".into());
    o.delivery = Some("code".into());
    sb.create(o).await.unwrap();
    let script = [
        "git checkout -qb first && touch first.txt && git add first.txt && git commit -qm first",
        "git checkout -qb second main && touch second.txt && git add second.txt && git commit -qm second",
        "git push -q origin && echo published && read -r line",
    ].join(" && ");
    let session = sb.session("issue", SessionOptions { command: Some(vec!["sh".into(), "-c".into(), script]), ..Default::default() })
        .await.unwrap();
    wait_until(|| String::from_utf8_lossy(&session.replay()).contains("published")).await;
    let first = t.unix("POST", "/api/sandboxes/issue/merge", Some(json!({ "branch": "first" }))).await;
    assert_eq!(first.status, 200, "{}", first.text);
    assert!(session.running());
    let pending = t.unix("GET", "/api/sandboxes/issue", None).await.json;
    assert_ne!(pending["state"], "merged");
    let ahead: Vec<&str> = pending["branches"].as_array().unwrap().iter().filter(|b| b["ahead"].as_u64().unwrap() > 0)
        .map(|b| b["branch"].as_str().unwrap()).collect();
    assert_eq!(ahead, ["second"]);
    let second = t.unix("POST", "/api/sandboxes/issue/merge", Some(json!({ "branch": "second" }))).await;
    assert_eq!(second.status, 200, "{}", second.text);
    let done = t.unix("GET", "/api/sandboxes/issue", None).await.json;
    assert_eq!(done["state"], "merged");
    assert_eq!(done["status"], "stopped");
    t.daemon.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_whole_session_through_the_api() {
    let t = start().await;
    let project = repo();
    git(&project, &["checkout", "-qb", "release"]);
    fs::write(project.join("release.txt"), "release baseline\n").unwrap();
    git(&project, &["add", "release.txt"]);
    git(&project, &["commit", "-qm", "release baseline"]);
    let release_tip = git(&project, &["rev-parse", "HEAD"]);
    git(&project, &["checkout", "-q", "main"]);

    let bases = t.unix("GET", &format!("/api/projects/branches?path={}", enc(&s(&project))), None).await;
    assert_eq!(bases.json, json!({ "current": "main", "branches": ["main", "release"] }));
    let created = t.unix("POST", "/api/sandboxes", Some(json!({ "agent": "shell", "project": project, "name": "app", "baseBranch": "release" }))).await;
    assert_eq!(created.status, 201, "{}", created.text);
    assert_eq!(created.json["status"], "stopped");
    assert_eq!(created.json["baseBranch"], "release");
    assert_eq!(git(&t.daemon.sandboxes.paths("app").work, &["rev-parse", "HEAD"]), release_tip);

    let session = t.unix("POST", "/api/sandboxes/app/sessions", Some(json!({
        "command": ["sh", "-c", "read line; echo \"$line\" > note.txt; git add note.txt; git commit -q -m \"$line\"; echo bye"],
        "cols": 100, "rows": 30,
    }))).await;
    assert_eq!(session.status, 201, "{}", session.text);
    let id = session.json["id"].as_str().unwrap().to_string();
    assert_eq!(t.unix("POST", "/api/shutdown", Some(json!({ "ifIdle": true }))).await.status, 409);

    assert_eq!(t.unix("POST", "/api/projects/remove", Some(json!({ "path": project }))).await.status, 200);
    assert_eq!(t.unix("GET", "/api/projects", None).await.json, json!([]));
    assert_eq!(t.unix("GET", &format!("/api/sessions/{id}"), None).await.json["running"], true);
    assert_eq!(t.unix("POST", "/api/projects", Some(json!({ "path": project }))).await.status, 200);
    let projects = t.unix("GET", "/api/projects", None).await.json;
    assert_eq!((projects[0]["path"].clone(), projects[0]["sandboxes"].clone()), (json!(project), json!(1)));

    // The UI's view of the terminal: server-sent events of base64 output.
    let raw = Arc::new(Mutex::new(String::new()));
    let reader = stream(t.socket(), &format!("/api/sessions/{id}/stream"), raw.clone()).await;
    let output = || {
        let re = regex::Regex::new(r"event: data\ndata: ([A-Za-z0-9+/=]*)\n").unwrap();
        let raw = raw.lock().unwrap();
        re.captures_iter(&raw).map(|c| String::from_utf8_lossy(&gbx::util::base64_decode_lenient(&c[1])).into_owned()).collect::<String>()
    };
    let resized = t.unix("POST", &format!("/api/sessions/{id}/resize"), Some(json!({ "cols": 120, "rows": 40 }))).await;
    assert_eq!(resized.json["ok"], true);
    assert_eq!(t.unix("POST", &format!("/api/sessions/{id}/input"), Some(json!({ "data": "fix the bug\r" }))).await.status, 200);

    let mut done = Value::Null;
    for _ in 0..200 {
        let r = t.unix("GET", &format!("/api/sessions/{id}"), None).await.json;
        if !r["after"].is_null() {
            done = r;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(done["code"], 0, "{done}");
    assert_eq!(done["after"]["pushed"][0]["branch"], "release", "{done}");
    wait_until(|| output().contains("bye")).await;
    assert!(output().contains("fix the bug"));
    assert!(raw.lock().unwrap().contains("event: exit"));
    reader.abort();

    let list = t.unix("GET", "/api/sandboxes", None).await.json;
    assert_eq!(list[0]["status"], "stopped");
    assert_eq!(list[0]["branches"].as_array().unwrap().len(), 1);
    assert_eq!((list[0]["branches"][0]["branch"].clone(), list[0]["branches"][0]["ahead"].clone(), list[0]["branches"][0]["subject"].clone()),
               (json!("release"), json!(1), json!("fix the bug")));

    let diff = t.unix("GET", "/api/sandboxes/app/diff?branch=release", None).await.json;
    assert_eq!(diff["base"], release_tip.as_str());
    assert_eq!(diff["files"][0]["file"], "note.txt");
    let refused = t.unix("POST", "/api/sandboxes/app/merge", Some(json!({ "branch": "release" }))).await;
    assert_eq!(refused.status, 409);
    assert!(refused.json["message"].as_str().unwrap().contains("check out release"), "{}", refused.text);
    assert_eq!(git(&project, &["log", "-1", "--format=%s"]), "first");
    git(&project, &["checkout", "-q", "release"]);
    let merged = t.unix("POST", "/api/sandboxes/app/merge", Some(json!({ "branch": "release" }))).await;
    assert_eq!(merged.status, 200, "{}", merged.text);
    assert_eq!(fs::read_to_string(project.join("note.txt")).unwrap(), "fix the bug\n");
    assert_eq!(git(&project, &["log", "-1", "--format=%s"]), "fix the bug");

    let audit = t.unix("GET", "/api/audit?sandbox=app", None).await.json;
    let events: Vec<&str> = audit.as_array().unwrap().iter().map(|e| e["event"].as_str().unwrap()).collect();
    assert_eq!(events, ["create", "sandbox-start", "session-start", "session-end", "push", "sandbox-stop", "merge"]);
    assert_eq!(t.unix("GET", "/api/network?sandbox=app", None).await.status, 200);

    // The allow button: a rule for this sandbox only.
    let rule = t.unix("POST", "/api/policy/rules", Some(json!({ "action": "allow", "resource": "example.org", "sandbox": "app" }))).await;
    assert_eq!(rule.json[0]["sandbox"], "app", "{}", rule.text);
    assert_eq!(t.unix("POST", "/api/policy/rules", Some(json!({ "action": "allow", "resource": "bad host" }))).await.status, 400);

    assert_eq!(t.unix("DELETE", "/api/sandboxes/app", None).await.status, 200);
    assert_eq!(t.unix("GET", "/api/sandboxes/app", None).await.status, 404);
    assert_eq!(git(&project, &["rev-parse", "gbx/app/release"]).len(), 40);
    assert!(t.state.join("audit.log").exists());
    t.daemon.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_ui_can_log_in_store_and_remove_secrets_and_add_projects() {
    let t = start().await;
    let port = t.port;
    let host = format!("127.0.0.1:{port}");
    let login = call(To::Port(port), "GET", &format!("/login?token={}", t.token), &[], None).await;
    let cookie = login.header("set-cookie").unwrap().split(';').next().unwrap().to_string();
    let origin = format!("http://{host}");
    let headers = [("Cookie", cookie.as_str()), ("Origin", origin.as_str())];
    let web = |method: &'static str, url: String, body: Option<Value>| {
        let headers = headers;
        async move { call(To::Port(port), method, &url, &headers, body.as_ref()).await }
    };

    // Secrets: set, listed without their values, removed.
    assert_eq!(web("POST", "/api/secrets".into(), Some(json!({ "service": "groq", "value": "gsk_abc" }))).await.status, 200);
    assert_eq!(web("POST", "/api/secrets".into(), Some(json!({ "service": "groq", "value": "a b" }))).await.status, 400);
    assert_eq!(web("POST", "/api/secrets".into(), Some(json!({ "service": "codex", "value": "x" }))).await.status, 400);
    let list = web("GET", "/api/secrets".into(), None).await;
    let groq = |l: &Value| l.as_array().unwrap().iter().find(|x| x["service"] == "groq").unwrap()["set"].clone();
    assert_eq!(groq(&list.json), true);
    assert!(!list.text.contains("gsk_abc"));
    assert_eq!(web("POST", "/api/secrets/remove".into(), Some(json!({ "service": "groq" }))).await.status, 200);
    assert_eq!(groq(&web("GET", "/api/secrets".into(), None).await.json), false);

    // Projects: a repository can be added, a plain directory cannot; folders can be browsed.
    let project = repo();
    assert_eq!(web("POST", "/api/projects".into(), Some(json!({ "path": tmp("gbx-plain-") }))).await.status, 400);
    assert_eq!(web("POST", "/api/projects".into(), Some(json!({ "path": project }))).await.status, 200);
    assert_eq!(web("GET", "/api/projects".into(), None).await.json[0]["path"], json!(project));
    let parent = project.parent().unwrap();
    let browse = web("GET", format!("/api/browse?path={}", enc(&s(parent))), None).await.json;
    let name = project.file_name().unwrap().to_str().unwrap();
    assert!(browse["entries"].as_array().unwrap().iter().any(|e| e["name"] == name && e["repo"] == true));
    assert_eq!(web("GET", "/api/browse?path=/nonexistent-gbx".into(), None).await.status, 400);

    // A login runs from the UI, and its terminal is the UI's to read.
    let login = web("POST", "/api/login".into(), Some(json!({ "service": "claude", "cols": 100, "rows": 20 }))).await;
    assert_eq!(login.status, 201, "{}", login.text);
    let id = login.json["id"].as_str().unwrap().to_string();
    assert_eq!(web("GET", format!("/api/sessions/{id}"), None).await.status, 200);
    t.daemon.sandboxes.session_entry(&id, |e| e.session.kill());
    assert_eq!(web("GET", "/api/sandboxes".into(), None).await.json, json!([]));
    t.daemon.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_backlog_add_edit_remove_and_the_project_settings_that_govern_it() {
    let t = start().await;
    let project = repo();
    fs::write(t.state.join("projects.json"), json!([project]).to_string()).unwrap();
    let settings = json!({ "path": project, "delivery": "artifact", "agent": "claude", "parallel": 1, "paused": true });
    let with = |k: &str, v: Value| {
        let mut s = settings.clone();
        s[k] = v;
        Some(s)
    };
    assert_eq!(t.unix("POST", "/api/projects/settings", Some(settings.clone())).await.status, 200);
    assert_eq!(t.unix("POST", "/api/projects/settings", with("delivery", json!("nope"))).await.status, 400);
    assert_eq!(t.unix("POST", "/api/projects/settings", with("parallel", json!(0))).await.status, 400);
    assert_eq!(t.unix("POST", "/api/projects/settings", with("agent", json!("shell"))).await.status, 400);
    assert_eq!(t.unix("POST", "/api/backlog", Some(json!({ "project": project, "text": "  " }))).await.status, 400);
    let added = t.unix("POST", "/api/backlog", Some(json!({ "project": project, "text": "add a page" }))).await.json;
    assert_eq!(added["delivery"], "artifact"); // the project's default
    assert_eq!(t.unix("GET", "/api/backlog", None).await.json.as_array().unwrap().len(), 1);
    let id = added["id"].as_str().unwrap();
    let edited = t.unix("POST", &format!("/api/backlog/{id}"), Some(json!({ "delivery": "merge" }))).await.json;
    assert_eq!(edited["delivery"], "merge");
    assert_eq!(t.unix("DELETE", &format!("/api/backlog/{id}"), None).await.status, 200);
    assert_eq!(t.unix("GET", "/api/backlog", None).await.json, json!([]));
    t.daemon.close().await;
}
