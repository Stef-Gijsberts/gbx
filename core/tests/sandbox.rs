// Sandboxes end to end, with local "containers": clone, sessions, the proxy's
// git remote, pushes and what the remote refuses.
// SPDX-License-Identifier: MIT

mod common;

use std::fs;
use std::path::PathBuf;

use common::*;
use gbx::gitremote;
use gbx::sandbox::{CreateOptions, Sandboxes, SessionOptions};
use serde_json::Value;

struct Setup {
    state: PathBuf,
    sandboxes: Sandboxes,
    project: PathBuf,
    _children: Children,
}

async fn setup() -> Setup {
    let state = state();
    let (launcher, children, _) = local_launcher();
    let sandboxes = Sandboxes::new(&state, launcher);
    let project = repo();
    let mut o = CreateOptions::new("shell", &s(&project));
    o.name = Some("sb".into());
    sandboxes.create(o).await.unwrap();
    Setup { state, sandboxes, project, _children: children }
}

pub struct Ran {
    pub code: i32,
    pub out: String,
    pub after: Value,
}

pub async fn run(sandboxes: &Sandboxes, name: &str, script: &str) -> Ran {
    let session = sandboxes.session(name, SessionOptions {
        command: Some(vec!["sh".into(), "-c".into(), script.into()]), ..Default::default()
    }).await.unwrap();
    let code = session.wait().await;
    wait_until(|| sandboxes.session_entry(&session.id, |e| e.after.is_some()).unwrap_or(false)).await;
    let after = sandboxes.session_entry(&session.id, |e| e.after.clone().unwrap()).unwrap();
    Ran { code, out: String::from_utf8_lossy(&session.replay()).into_owned(), after }
}

#[tokio::test(flavor = "multi_thread")]
async fn create_clones_the_committed_tree_and_sets_up_the_remote() {
    let project = repo();
    fs::write(project.join("README"), "staged\n").unwrap();
    fs::write(project.join("staged-file"), "staged addition\n").unwrap();
    git(&project, &["add", "README", "staged-file"]);
    fs::write(project.join("README"), "unstaged\n").unwrap();
    fs::write(project.join("untracked"), "x\n").unwrap();
    git(&project, &["branch", "gbx/other/secret"]);
    let (launcher, _children, _) = local_launcher();
    let sandboxes = Sandboxes::new(tmp("gbx-state-"), launcher);
    let mut o = CreateOptions::new("claude", &s(&project));
    o.branch = Some("fix".into());
    let meta = sandboxes.create(o).await.unwrap();
    assert_eq!(meta.name, format!("{}-fix-claude", gbx::util::basename(&s(&project))));
    let work = sandboxes.paths(&meta.name).work;
    assert_eq!(fs::read_to_string(work.join("README")).unwrap(), "hello\n");
    assert_eq!(git(&work, &["status", "--porcelain"]), "");
    assert!(!work.join("staged-file").exists());
    assert!(!work.join("untracked").exists());
    assert_eq!(git(&project, &["show", ":README"]), "staged");
    assert_eq!(fs::read_to_string(project.join("README")).unwrap(), "unstaged\n");
    assert_eq!(git(&work, &["branch", "--show-current"]), "fix");
    assert_eq!(git(&work, &["config", "remote.origin.url"]), "http://git.gbx/");
    assert_eq!(git(&work, &["config", "remote.origin.push"]), format!("+refs/heads/*:refs/heads/gbx/{}/*", meta.name));
    // Other sandboxes' branches are not in the clone.
    assert!(!git(&work, &["branch", "-a"]).contains("secret"));
    // The project is never mounted: only the clone, at the project's path.
    assert_eq!(meta.mountpoint, s(&project));
    assert!(sandboxes.paths(&meta.name).home.join(".claude.json").exists());
    let mut again = CreateOptions::new("claude", &s(&project));
    again.name = Some(meta.name.clone());
    assert!(sandboxes.create(again).await.unwrap_err().message.contains("already exists"));
    let mut next = CreateOptions::new("claude", &s(&project));
    next.branch = Some("fix".into());
    assert_eq!(sandboxes.create(next).await.unwrap().name, format!("{}-2", meta.name));
    let err = sandboxes.create(CreateOptions::new("shell", &s(&tmp("gbx-plain-")))).await.unwrap_err();
    assert!(err.message.contains("not in a git repository"), "{}", err.message);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fresh_codex_sandbox_trusts_its_project_mountpoint_before_launch() {
    let (launcher, _children, _) = local_launcher();
    let sandboxes = Sandboxes::new(tmp("gbx-state-"), launcher);
    let meta = sandboxes.create(CreateOptions::new("codex", &s(&repo()))).await.unwrap();
    let file = sandboxes.paths(&meta.name).home.join(".codex/config.toml");
    assert_eq!(fs::read_to_string(file).unwrap(),
               format!("[projects.{}]\ntrust_level = \"trusted\"\n", serde_json::to_string(&meta.mountpoint).unwrap()));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_session_commits_and_when_it_ends_its_branch_is_pushed_and_the_sandbox_stops() {
    let t = setup().await;
    let ran = run(&t.sandboxes, "sb", "echo agent > work.txt && git add work.txt && git commit -q -m 'agent work' && echo done").await;
    assert_eq!(ran.code, 0, "{}", ran.out);
    let pushed: Vec<&str> = ran.after["pushed"].as_array().unwrap().iter().map(|c| c["branch"].as_str().unwrap()).collect();
    assert_eq!(pushed, ["main"], "{}", ran.after);
    assert_eq!(git(&t.project, &["log", "-1", "--format=%s", "gbx/sb/main"]), "agent work");
    // Your branch and working tree are untouched.
    assert_eq!(git(&t.project, &["log", "-1", "--format=%s", "main"]), "first");
    assert!(!t.project.join("work.txt").exists());
    wait_until(|| t.sandboxes.status("sb") == "stopped").await;
    let events: Vec<String> = fs::read_to_string(t.state.join("audit.log")).unwrap().lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap()["event"].as_str().unwrap().to_string()).collect();
    assert_eq!(events, ["create", "sandbox-start", "session-start", "session-end", "push", "sandbox-stop"]);
    let summary = t.sandboxes.summary("sb").await.unwrap();
    let branches: Vec<(String, u64, String)> = summary["branches"].as_array().unwrap().iter()
        .map(|b| (b["branch"].as_str().unwrap().into(), b["ahead"].as_u64().unwrap(), b["subject"].as_str().unwrap().into())).collect();
    assert_eq!(branches, [("main".to_string(), 1, "agent work".to_string())]);
}

#[tokio::test(flavor = "multi_thread")]
async fn uncommitted_work_comes_back_as_wip_and_goes_once_committed() {
    let t = setup().await;
    run(&t.sandboxes, "sb", "echo draft > draft.txt && echo more >> README").await;
    assert_eq!(git(&t.project, &["show", "gbx/sb/wip:draft.txt"]), "draft");
    assert_eq!(git(&t.project, &["log", "-1", "--format=%s", "gbx/sb/wip"]), "gbx: uncommitted work");
    run(&t.sandboxes, "sb", "git add -A && git commit -q -m done").await;
    assert!(try_git(&t.project, &["rev-parse", "-q", "--verify", "refs/heads/gbx/sb/wip"]).is_err());
    assert_eq!(git(&t.project, &["log", "-1", "--format=%s", "gbx/sb/main"]), "done");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_remote_refuses_everything_but_the_sandboxes_own_branches() {
    let t = setup().await;
    git(&t.project, &["branch", "gbx/other/x"]);
    let before = git(&t.project, &["for-each-ref", "--format=%(refname) %(objectname)"]);
    let ran = run(&t.sandboxes, "sb", &[
        "git commit -q --allow-empty -m evil",
        "git push origin HEAD:refs/heads/main 2>&1",
        "git push origin HEAD:refs/tags/v1 2>&1",
        "git push origin HEAD:refs/heads/gbx/other/x 2>&1",
        "git push origin :refs/heads/gbx/other/x 2>&1",
        "echo LS; git ls-remote origin 2>&1",
    ].join("; ")).await;
    let denied = regex::Regex::new("deny updating a hidden ref|deny deleting a hidden ref").unwrap();
    assert_eq!(denied.find_iter(&ran.out).count(), 4, "{}", ran.out);
    let listed = &ran.out[ran.out.find("LS").unwrap()..];
    assert!(listed.contains("refs/heads/main"));
    assert!(!listed.contains("gbx/other"), "other sandboxes are hidden");
    let after = git(&t.project, &["for-each-ref", "--format=%(refname) %(objectname)", "--exclude=refs/heads/gbx/sb/*"]);
    assert_eq!(after, before);
}

#[tokio::test(flavor = "multi_thread")]
async fn your_hooks_never_run_for_a_sandboxes_push() {
    let t = setup().await;
    let marker = tmp("gbx-hook-").join("ran");
    let hooks = t.project.join(".git/hooks");
    fs::create_dir_all(&hooks).unwrap();
    let hook = format!("#!{}\ntouch {}\n", shell().display(), marker.display());
    fs::write(hooks.join("pre-receive"), hook).unwrap();
    fs::set_permissions(hooks.join("pre-receive"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    run(&t.sandboxes, "sb", "git commit -q --allow-empty -m x").await;
    assert_eq!(git(&t.project, &["log", "-1", "--format=%s", "gbx/sb/main"]), "x");
    assert!(!marker.exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn diff_merge_and_deleting_a_branch() {
    let t = setup().await;
    let p = s(&t.project);
    run(&t.sandboxes, "sb", "echo all: > Makefile && echo new > lib.c && git add -A && git commit -q -m 'add build'").await;
    let d = gitremote::diff(&p, "sb", "main", None, None).await.unwrap();
    let files: Vec<(&str, bool)> = d["files"].as_array().unwrap().iter()
        .map(|f| (f["file"].as_str().unwrap(), f["runsOnHost"].as_bool().unwrap())).collect();
    assert_eq!(files, [("Makefile", true), ("lib.c", false)]);
    assert_eq!(d["commits"][0]["subject"], "add build");
    assert!(d["patch"].as_str().unwrap().contains("+all:"));

    fs::write(t.project.join("README"), "dirty\n").unwrap();
    let refused = gitremote::merge(&p, "sb", "main", None, None).await.unwrap();
    assert!(refused["message"].as_str().unwrap().contains("uncommitted changes"), "{refused}");
    git(&t.project, &["checkout", "-q", "README"]);
    let m = gitremote::merge(&p, "sb", "main", None, None).await.unwrap();
    assert_eq!(m["ok"], true, "{m}");
    assert!(t.project.join("Makefile").exists());

    gitremote::delete_branch(&p, "sb", "main").await.unwrap();
    assert!(gitremote::branches(&p, "sb", None).await.unwrap().is_empty());
    assert!(gitremote::diff(&p, "sb", "../../main", None, None).await.unwrap_err().contains("bad branch"));
}

#[tokio::test(flavor = "multi_thread")]
async fn remove_deletes_the_sandbox_and_keeps_its_branches() {
    let t = setup().await;
    run(&t.sandboxes, "sb", "git commit -q --allow-empty -m kept").await;
    t.sandboxes.remove("sb").await.unwrap();
    assert!(!t.sandboxes.exists("sb"));
    assert_eq!(git(&t.project, &["log", "-1", "--format=%s", "gbx/sb/main"]), "kept");
}
