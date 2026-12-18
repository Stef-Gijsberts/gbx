// The gbx command: opening projects, starting and replacing gbxd, diagnose.
// SPDX-License-Identifier: MIT

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};

use common::*;
use gbx::daemon::Daemon;
use serde_json::json;

const GBX: &str = env!("CARGO_BIN_EXE_gbx");

fn gbx(args: &[&str], cwd: &Path, env: &[(&str, String)]) -> Output {
    let out = Command::new(GBX).args(args).current_dir(cwd).envs(env.iter().map(|(k, v)| (*k, v.as_str()))).output().unwrap();
    assert!(out.status.success(), "gbx {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    out
}

fn stdout(out: &Output) -> url::Url {
    url::Url::parse(String::from_utf8_lossy(&out.stdout).trim()).unwrap()
}

fn project_of(url: &url::Url) -> Option<String> {
    url.query_pairs().find(|(k, _)| k == "project").map(|(_, v)| v.into_owned())
}

fn shutdown(state: &Path) {
    let _ = gbx::client::request(state, "POST", "/api/shutdown", None);
    for _ in 0..100 {
        if !state.join("gbxd.sock").exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

#[test]
fn the_cli_opens_the_requested_or_current_repository_in_the_desktop_app() {
    let state = state();
    let bin = tmp("gbx-bin-");
    let opened = bin.join("opened");
    let opener = format!(
        "#!{}\nprintf '%s\\n' \"$1\" > \"$GBX_TEST_OPENED\"\n",
        shell().display(),
    );
    for tool in ["gbx-window", "xdg-open"] {
        fs::write(bin.join(tool), &opener).unwrap();
        fs::set_permissions(bin.join(tool), fs::Permissions::from_mode(0o700)).unwrap();
    }
    let env = [("GBX_HOME", s(&state)), ("GBX_TEST_OPENED", s(&opened)), ("GBX_WINDOW", s(&bin.join("gbx-window"))),
               ("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap()))];
    let current = repo();
    let explicit = repo();
    let nested = explicit.join("a directory");
    fs::create_dir(&nested).unwrap();
    let read_link = || {
        for _ in 0..100 {
            if let Ok(text) = fs::read_to_string(&opened) {
                if !text.trim().is_empty() {
                    return url::Url::parse(text.trim()).unwrap();
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        panic!("nothing opened");
    };
    gbx(&[&s(&nested)], &current, &env);
    let link = read_link();
    assert_eq!(project_of(&link), Some(s(&explicit)));
    // The link signs in and opens the project.
    let login = tokio::runtime::Runtime::new().unwrap().block_on(
        call(To::Port(link.port().unwrap()), "GET", &format!("{}?{}", link.path(), link.query().unwrap()), &[], None));
    assert_eq!(login.status, 303);
    assert_eq!(login.header("location").unwrap(), format!("/?{}", url::form_urlencoded::Serializer::new(String::new()).append_pair("project", &s(&explicit)).finish()));
    fs::remove_file(&opened).unwrap();
    gbx(&[], &current, &env);
    assert_eq!(project_of(&read_link()), Some(s(&current)));
    let browser = stdout(&gbx(&["ui", &s(&nested)], &current, &env));
    assert_eq!(project_of(&browser), Some(s(&explicit)));
    assert_eq!(read_link(), browser);
    let empty = tmp("gbx-no-repo-");
    assert_eq!(project_of(&stdout(&gbx(&["--no-open"], &empty, &env))), None);
    assert_eq!(read_link(), browser);
    let mut saved: Vec<String> = serde_json::from_str(&fs::read_to_string(state.join("projects.json")).unwrap()).unwrap();
    saved.sort();
    let mut expected = vec![s(&explicit), s(&current)];
    expected.sort();
    assert_eq!(saved, expected);
    shutdown(&state);
}

#[tokio::test(flavor = "multi_thread")]
async fn concurrent_launches_replace_an_outdated_idle_daemon_once() {
    let state = tmp("gbx-upgrade-");
    // A daemon of another revision: this test's own.
    let (launcher, _children, _) = local_launcher();
    let old = Daemon::new(&state, launcher, Some(0));
    old.listen().await.unwrap();
    let env = [("GBX_HOME", s(&state))];
    let cwd = tmp("gbx-cwd-");
    let launch = || {
        let (cwd, env) = (cwd.clone(), env.clone());
        tokio::task::spawn_blocking(move || stdout(&gbx(&["--no-open"], &cwd, &env)))
    };
    let (a, b) = tokio::join!(launch(), launch());
    let (a, b) = (a.unwrap(), b.unwrap());
    assert_eq!(a.port(), b.port());
    let info = tokio::task::spawn_blocking({
        let state = state.clone();
        move || gbx::client::request(&state, "GET", "/api/info", None).unwrap()
    }).await.unwrap();
    assert_ne!(info["pid"], json!(std::process::id()));
    assert_ne!(info["revision"], json!(gbx::config::daemon_revision()));
    let log = fs::read_to_string(state.join("gbxd.log")).unwrap();
    assert_eq!(log.matches("UI on").count(), 1, "{log}");
    tokio::task::spawn_blocking(move || shutdown(&state)).await.unwrap();
}

#[test]
fn diagnose_checks_required_tools_and_exits_unsuccessfully_when_they_are_missing() {
    let state = tmp("gbx-cli-");
    let out = Command::new(GBX).arg("diagnose").env("GBX_HOME", &state).env("PATH", &state).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(1), "{text}");
    let tools: &[(&str, &str, &str)] = &[("guix", "guix", "Guix"), ("git", gbx::config::TOOLS.git, "git"),
                                         ("nsenter", gbx::config::TOOLS.nsenter, "util-linux")];
    for (tool, command, package) in tools {
        // Built by Guix, gbx runs git and nsenter by their file names.
        if !command.starts_with('/') {
            assert!(regex::Regex::new(&format!("FAIL {tool} .*install {package}")).unwrap().is_match(&text), "{text}");
        }
    }
    assert!(text.contains("gbxd not running"), "{text}");
}
