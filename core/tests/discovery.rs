// Repository discovery under $HOME.  Its own test binary: it sets HOME.
// SPDX-License-Identifier: MIT

mod common;

use std::fs;

use common::*;
use gbx::daemon::{find_repositories, Daemon};
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn repository_discovery_lists_unregistered_git_projects_and_worktrees_under_home() {
    let state = state();
    let root = tmp("gbx-discovery-");
    let home = root.join("home");
    fs::create_dir(&home).unwrap();
    std::env::set_var("HOME", &home);
    let (launcher, _children, _) = local_launcher();
    let daemon = Daemon::new(&state, launcher, Some(0));
    daemon.listen().await.unwrap();
    let registered = home.join("registered");
    fs::rename(repo(), &registered).unwrap();
    daemon.save_projects(&[s(&registered)], "projects.json").unwrap();
    let nested = registered.join("nested repo");
    fs::rename(repo(), &nested).unwrap();
    let worktree = home.join(".hidden/worktree");
    let external = root.join("external");
    fs::rename(repo(), &external).unwrap();
    fs::create_dir(worktree.parent().unwrap()).unwrap();
    git(&registered, &["worktree", "add", "--detach", &s(&worktree), "HEAD"]);
    fs::create_dir(home.join("plain")).unwrap();
    std::os::unix::fs::symlink(&home, home.join("loop")).unwrap();
    std::os::unix::fs::symlink(&state, home.join("daemon-state")).unwrap();

    let cookie = format!("gbx_token={}", daemon.token());
    let headers = [("Cookie", cookie.as_str())];
    let port = daemon.ui_port();
    assert_eq!(call(To::Port(port), "GET", "/api/info", &headers, None).await.json["home"], json!(home));
    let discovered = call(To::Port(port), "GET", "/api/repositories", &headers, None).await;
    assert_eq!(discovered.status, 200);
    assert_eq!(discovered.json, json!([{ "path": nested, "name": "nested repo" }, { "path": worktree, "name": "worktree" }]));
    let outside = find_repositories(&s(&root), &[s(&state), s(&home)]).unwrap();
    assert_eq!(outside, [(s(&external), "external".to_string())]);
    daemon.close().await;
    fs::remove_dir_all(&root).ok();
}
