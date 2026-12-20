// SPDX-License-Identifier: MIT

mod common;

use std::fs;
use std::sync::Arc;

use common::*;
use gbx::artifact::Artifacts;
use gbx::sandbox::{CreateOptions, Sandboxes};

async fn setup() -> (Sandboxes, Children) {
    let state = state();
    let (launcher, children, _) = local_launcher();
    let sandboxes = Sandboxes::new(&state, launcher);
    let project = repo();
    let mut o = CreateOptions::new("claude", &s(&project));
    o.name = Some("sb".into());
    sandboxes.create(o).await.unwrap();
    (sandboxes, children)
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
        let status = std::process::Command::new(sandbox_helper()).args(["instructions", "codex"])
            .env("CODEX_HOME", &dir).status().unwrap();
        assert!(status.success());
    };
    install();
    let updated = fs::read_to_string(&file).unwrap();
    assert!(updated.contains("git push origin\nonce, when your work is complete"));
    assert!(updated.ends_with("\n\nUser instructions.\n"));
    assert!(!updated.contains(previous));
    assert!(!updated.contains("for an issue"));
    let prior = updated.replace("When you make changes,", "When you make changes for an issue,");
    fs::write(&file, prior).unwrap();
    install();
    assert_eq!(fs::read_to_string(&file).unwrap(), updated);
    install();
    assert_eq!(fs::read_to_string(&file).unwrap(), updated);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_artifact_is_served_from_the_sandbox_and_nothing_outside_it() {
    let (sandboxes, _children) = setup().await;
    let artifacts = Arc::new(Artifacts::new(sandboxes));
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
