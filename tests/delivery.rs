// Issues: a delivery of 'merge' lands finished work, unless it needs a look.
// SPDX-License-Identifier: MIT

mod common;

use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use common::*;
use gbx::artifact::Artifacts;
use gbx::backlog::Backlog;
use gbx::delivery::Delivery;
use gbx::pty::Session;
use gbx::sandbox::{CreateOptions, Sandboxes, SessionOptions};
use serde_json::json;

struct Setup {
    sandboxes: Sandboxes,
    project: PathBuf,
    delivering: Arc<Delivery>,
    _children: Children,
}

async fn setup(delivery: &str) -> Setup {
    let state = state();
    let (launcher, children, _) = local_launcher();
    let sandboxes = Sandboxes::new(&state, launcher);
    let project = repo();
    let mut o = CreateOptions::new("claude", &s(&project));
    o.name = Some("sb".into());
    o.issue = Some("add a file".into());
    o.delivery = Some(delivery.into());
    sandboxes.create(o).await.unwrap();
    let delivering = Delivery::new(sandboxes.clone());
    Setup { sandboxes, project, delivering, _children: children }
}

async fn session(sandboxes: &Sandboxes, script: &str) -> Arc<Session> {
    sandboxes.session("sb", SessionOptions { command: Some(vec!["sh".into(), "-c".into(), script.into()]), ..Default::default() })
        .await.unwrap()
}

fn printed(session: &Session, text: &str) -> bool {
    String::from_utf8_lossy(&session.replay()).contains(text)
}

async fn state_of(sandboxes: &Sandboxes) -> String {
    sandboxes.summary("sb").await.unwrap()["state"].as_str().unwrap().to_string()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_push_merges_an_automatic_issue_and_stops_its_open_session() {
    let t = setup("merge").await;
    assert_eq!(state_of(&t.sandboxes).await, "stopped");
    let s = session(&t.sandboxes, &[
        "echo hi > new.txt && git add new.txt && git commit -qm 'add new.txt' && echo ready",
        "read -r line && git push -q origin && echo published && read -r line",
    ].join(" && ")).await;
    wait_until(|| printed(&s, "ready")).await;
    t.delivering.tick().await;
    assert!(!t.project.join("new.txt").exists());
    s.write(b"publish\n");
    wait_until(|| printed(&s, "published")).await;
    assert!(s.running());
    assert!(!t.sandboxes.idle("sb"));
    assert_eq!(state_of(&t.sandboxes).await, "merging");
    t.delivering.tick().await;
    wait_until(|| !s.running()).await;
    assert_eq!(fs::read_to_string(t.project.join("new.txt")).unwrap(), "hi\n");
    let summary = t.sandboxes.summary("sb").await.unwrap();
    assert_eq!(summary["state"], "merged");
    assert_eq!(summary["status"], "stopped");
    assert_eq!(summary["note"], serde_json::Value::Null);
    let (launcher, _c, _) = local_launcher();
    let reloaded = Sandboxes::new(&t.sandboxes.state, launcher);
    assert_eq!(state_of(&reloaded).await, "merged");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_merge_issue_that_changes_files_that_run_on_your_machine_waits_for_review() {
    let t = setup("merge").await;
    let s = session(&t.sandboxes,
        "echo all: > Makefile && git add Makefile && git commit -qm 'add build' && git push -q origin && echo published && read -r line").await;
    wait_until(|| printed(&s, "published")).await;
    t.delivering.tick().await;
    assert!(s.running());
    assert!(!t.project.join("Makefile").exists());
    let summary = t.sandboxes.summary("sb").await.unwrap();
    assert_eq!(summary["state"], "review");
    assert!(summary["note"].as_str().unwrap().contains("run on your machine"));
    // The same work is not tried again.
    t.delivering.deliver("sb").await;
    assert!(t.sandboxes.summary("sb").await.unwrap()["note"].as_str().unwrap().contains("run on your machine"));
    s.kill();
}

#[test]
fn the_agent_workflow_upgrades_the_existing_instructions_in_place() {
    let dir = tmp("gbx-instructions-");
    let file = dir.join("AGENTS.md");
    let previous = "## gbx review workflow

When you make changes for an issue, always commit them and run git push origin
before you report back. Stage only changes you intend to submit. gbx configures
origin to publish to your sandbox's branches, where gbx picks them up to
merge or review. Push even when the terminal session will stay open.
If the commit or push fails and you cannot fix it, report the failure.
";
    fs::write(&file, format!("{previous}\nUser instructions.\n")).unwrap();
    let install = || {
        let status = std::process::Command::new(env!("CARGO_BIN_EXE_gbx-sandbox")).args(["instructions", "codex"])
            .env("CODEX_HOME", &dir).status().unwrap();
        assert!(status.success());
    };
    install();
    let updated = fs::read_to_string(&file).unwrap();
    assert!(updated.contains("git push origin\nonce, when your work is complete"));
    assert!(updated.ends_with("\n\nUser instructions.\n"));
    assert!(!updated.contains(previous));
    install();
    assert_eq!(fs::read_to_string(&file).unwrap(), updated);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_review_issue_is_never_merged() {
    let t = setup("review").await;
    let s = session(&t.sandboxes, "echo hi > new.txt && git add -A && git commit -q -m 'add new.txt'").await;
    s.wait().await;
    wait_until(|| t.sandboxes.session_entry(&s.id, |e| e.after.is_some()).unwrap_or(false)).await;
    t.delivering.deliver("sb").await;
    assert!(!t.project.join("new.txt").exists());
    assert_eq!(state_of(&t.sandboxes).await, "review");
}

#[tokio::test(flavor = "multi_thread")]
async fn agents_that_cannot_take_an_issue_refuse_one() {
    let (launcher, _c, _) = local_launcher();
    let sandboxes = Sandboxes::new(tmp("gbx-state-"), launcher);
    let mut o = CreateOptions::new("shell", &s(&repo()));
    o.issue = Some("x".into());
    assert!(sandboxes.create(o).await.unwrap_err().message.contains("can't be given an issue"));
}

#[tokio::test(flavor = "multi_thread")]
async fn accept_merges_on_request_and_past_files_that_run_on_your_machine_when_forced() {
    let t = setup("review").await;
    let s = session(&t.sandboxes,
        "echo all: > Makefile && git add Makefile && git commit -qm 'add build' && git push -q origin && echo published && read -r line").await;
    wait_until(|| printed(&s, "published")).await;
    let held = t.delivering.land("sb", false).await.unwrap();
    assert_eq!((held["ok"].clone(), held["host"].clone()), (json!(false), json!(["Makefile"])));
    assert!(!t.project.join("Makefile").exists());
    assert!(s.running());
    assert_eq!(t.delivering.land("sb", true).await.unwrap()["ok"], true);
    assert!(t.project.join("Makefile").exists());
    let summary = t.sandboxes.summary("sb").await.unwrap();
    assert_eq!(summary["state"], "merged");
    assert_eq!(summary["status"], "stopped");
    assert_eq!(t.delivering.land("sb", false).await.unwrap()["message"], "There is nothing to merge.");
}

#[tokio::test(flavor = "multi_thread")]
async fn send_back_types_your_feedback_into_the_agent_session() {
    let t = setup("review").await;
    let s = t.sandboxes.session("sb", SessionOptions { command: Some(vec!["cat".into()]), ..Default::default() }).await.unwrap();
    t.sandboxes.send_back("sb", "use tabs").await.unwrap();
    wait_until(|| printed(&s, "use tabs")).await;
    s.kill();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_artifact_is_served_from_the_sandbox_and_nothing_outside_it() {
    let t = setup("artifact").await;
    let artifacts = Arc::new(Artifacts::new(t.sandboxes.clone()));
    assert!(artifacts.info("sb").await.is_none());
    let dir = artifacts.dir("sb");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("index.html"), "<h1>done</h1>").unwrap();
    fs::write(dir.join("app.js"), "x").unwrap();
    fs::write(dir.parent().unwrap().join("secret"), "secret").unwrap();
    std::os::unix::fs::symlink(dir.parent().unwrap().join("secret"), dir.join("leak")).unwrap();
    let info = artifacts.info("sb").await.unwrap();
    let url = url::Url::parse(info["url"].as_str().unwrap()).unwrap();
    let port = url.port().unwrap();
    let host = format!("localhost:{port}");
    let get = |path: String| {
        let host = host.clone();
        async move { call(To::Port(port), "GET", &path, &[("Host", &host)], None).await }
    };
    assert_eq!(get(format!("{}?{}", url.path(), url.query().unwrap())).await.text, "<h1>done</h1>");
    let js = get("/sb/app.js".into()).await;
    assert!(js.header("content-security-policy").unwrap().starts_with("sandbox "));
    assert_eq!(get("/sb/leak".into()).await.status, 404);
    assert_eq!(get("/nothing/".into()).await.status, 404);
    assert_eq!(get("/sb/../secret".into()).await.status, 404);
    assert_eq!(call(To::Port(port), "GET", "/sb/", &[("Host", "evil.example")], None).await.status, 403);
    artifacts.close();
}

#[tokio::test(flavor = "multi_thread")]
async fn agents_pick_up_the_backlog_as_many_at_a_time_as_the_project_allows() {
    let t = setup("review").await;
    let state = t.sandboxes.state.clone();
    let mut secrets = serde_json::Map::new();
    secrets.insert("claude".into(), json!("x"));
    gbx::store::save_secrets(&state, &secrets).unwrap();
    let started = Arc::new(Mutex::new(Vec::<String>::new()));
    let s2 = started.clone();
    let backlog = Backlog::new(t.sandboxes.clone(), Arc::new(move |item| {
        let s2 = s2.clone();
        Box::pin(async move {
            s2.lock().unwrap().push(item["text"].as_str().unwrap().to_string());
            Ok(())
        })
    }), Arc::new(|| {}));
    let project = s(&t.project);
    let settings = |paused: bool| {
        let mut all = serde_json::Map::new();
        all.insert(project.clone(), json!({ "delivery": "artifact", "agent": "claude", "parallel": 2, "paused": paused }));
        gbx::store::save_project_settings(&state, &all).unwrap();
    };
    settings(true);
    let a = backlog.add(&project, "one", None, None).unwrap();
    assert_eq!(a["delivery"], "artifact"); // the project's default
    assert_eq!(backlog.add(&project, "two", Some("merge"), None).unwrap()["delivery"], "merge");
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert!(started.lock().unwrap().is_empty()); // paused
    settings(false);
    backlog.kick();
    wait_until(|| started.lock().unwrap().len() == 2).await;
    assert_eq!(*started.lock().unwrap(), ["one", "two"]);
    assert!(backlog.list().is_empty());
    backlog.close();
}
