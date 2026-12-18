// gbx: starts gbxd if needed and opens the UI, where everything else
// happens.  Only what must work without the UI is here.
// SPDX-License-Identifier: MIT

use std::path::PathBuf;
use std::process::{Command, Stdio};

use gbx::client;
use gbx::config::{self, TOOLS, VERSION};
use serde_json::json;

const USAGE: &str = "Usage: gbx [DIRECTORY] [--no-open]
       gbx COMMAND

gbx opens its desktop window, starting gbxd (the daemon) if needed.  Start
agents in sandboxes, log in, set keys and network rules, and review and merge
what the agents commit (branches gbx/NAME/*), all from there.

  app [DIRECTORY] add the repository and open the desktop window
  ui [DIRECTORY]  add the repository and open the default browser
  --no-open       print the web link
  terminal SESSION  attach to a sandbox terminal
  daemon status | stop | run
  diagnose      check that what gbx needs is installed
  version
";

fn die(message: &str) -> ! {
    eprintln!("gbx: error: {message}");
    std::process::exit(1);
}

fn msg(message: &str) {
    eprintln!("gbx: {message}");
}

fn quiet(cmd: &str, args: &[&str]) -> bool {
    Command::new(cmd).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

fn open_browser(url: &str) -> bool {
    ["xdg-open", "open"].iter().any(|opener| quiet(opener, &[url]))
}

fn open_window(link: &str) -> Result<(), String> {
    use std::os::unix::process::CommandExt;
    let mut cmd = Command::new(config::native_window());
    cmd.arg(link).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let mut child = cmd.spawn().map_err(|_| "desktop window unavailable; install the Guix package or use gbx ui".to_string())?;
    std::thread::spawn(move || child.wait());
    // Give it a moment to hand the link to a window that is already open.
    std::thread::sleep(std::time::Duration::from_millis(200));
    Ok(())
}

fn cmd_ui(state: &PathBuf, args: &[String], browser: bool) -> i32 {
    let mut project: Option<String> = None;
    let mut no_open = false;
    let mut positional_only = false;
    for arg in args {
        if !positional_only && arg == "--" {
            positional_only = true;
        } else if !positional_only && arg == "--no-open" {
            no_open = true;
        } else if !positional_only && arg.starts_with('-') {
            die(&format!("unknown option: {arg}"));
        } else if project.is_some() {
            die("expected one project directory");
        } else {
            project = Some(arg.clone());
        }
    }
    let info = client::ensure_daemon(state).unwrap_or_else(|e| die(&e));
    if info["revision"] != config::daemon_revision() {
        msg("opening the previous version while sessions are active. Run gbx again when they finish to upgrade.");
    }
    let mut url = url::Url::parse(info["ui"].as_str().unwrap_or("")).unwrap_or_else(|_| die("gbxd gave no UI link"));
    let dir = gbx::util::resolve_path(project.as_deref().unwrap_or("."));
    match client::request(state, "POST", "/api/projects", Some(&json!({ "path": dir }))) {
        Ok(added) => {
            url.query_pairs_mut().append_pair("project", added["path"].as_str().unwrap_or(""));
        }
        Err(e) if project.is_none() && e.status == Some(400) => {}
        Err(e) => die(&e.message),
    }
    let link = url.to_string();
    if no_open || browser {
        println!("{link}");
    }
    if no_open {
        return 0;
    }
    if browser {
        if !open_browser(&link) {
            msg("open the link above in your browser");
        }
    } else if let Err(e) = open_window(&link) {
        die(&e);
    }
    0
}

fn sysctl(file: &str) -> Option<i64> {
    std::fs::read_to_string(file).ok()?.trim().parse().ok()
}

fn cmd_diagnose(state: &PathBuf) -> i32 {
    let mut failed = false;
    let mut check = |label: &str, ok: bool, hint: &str| {
        if !ok {
            failed = true;
        }
        println!("{} {label}{}", if ok { "ok  " } else { "FAIL" }, if ok { String::new() } else { format!("  ({hint})") });
    };
    println!("gbx {VERSION}");
    check("guix", quiet(TOOLS.guix, &["--version"]), "install Guix; gbx uses the 'guix' in PATH");
    check("git", quiet(TOOLS.git, &["--version"]), "install git");
    check("nsenter", quiet(TOOLS.nsenter, &["--version"]), "install util-linux");
    let max = sysctl("/proc/sys/user/max_user_namespaces");
    check("user namespaces", max.is_none_or(|m| m > 0), "set user.max_user_namespaces > 0");
    let clone = sysctl("/proc/sys/kernel/unprivileged_userns_clone");
    check("unprivileged user namespaces", clone.is_none_or(|c| c == 1), "sysctl kernel.unprivileged_userns_clone=1");
    let aa = sysctl("/proc/sys/kernel/apparmor_restrict_unprivileged_userns");
    check("AppArmor allows user namespaces", aa.is_none_or(|a| a == 0), "sysctl kernel.apparmor_restrict_unprivileged_userns=0");
    check("native terminal", quiet(TOOLS.terminal, &["--version"]), "install Alacritty or attach with gbx terminal SESSION");
    check("sandbox helper", config::sandbox_helper().is_file(), "build gbx-sandbox statically (see README)");
    let up = client::request(state, "GET", "/api/info", None).is_ok();
    println!("{} gbxd {}", if up { "ok  " } else { "-   " }, if up { "running" } else { "not running (starts with gbx)" });
    if failed { 1 } else { 0 }
}

fn cmd_daemon(state: &PathBuf, args: &[String]) -> i32 {
    match args.first().map(String::as_str) {
        Some("run") => {
            let state = match args.get(1).map(String::as_str) {
                Some("--state") => args.get(2).map(PathBuf::from).unwrap_or_else(|| die("usage: gbx daemon run [--state DIR]")),
                Some(_) => die("usage: gbx daemon run [--state DIR]"),
                None => state.clone(),
            };
            let runtime = tokio::runtime::Runtime::new().unwrap_or_else(|e| die(&e.to_string()));
            match runtime.block_on(gbx::daemon::run(state)) {
                Ok(()) => {
                    runtime.shutdown_timeout(std::time::Duration::from_secs(1));
                    0
                }
                Err(e) => {
                    eprintln!("gbxd: {e}");
                    1
                }
            }
        }
        Some("stop") => {
            match client::request(state, "POST", "/api/shutdown", None) {
                Ok(_) => msg("gbxd stopped"),
                Err(_) => msg("gbxd is not running"),
            }
            0
        }
        Some("status") | None => {
            match client::request(state, "GET", "/api/info", None) {
                Ok(info) => println!("gbxd {}, pid {}, state {}", info["version"].as_str().unwrap_or("?"), info["pid"],
                                     info["state"].as_str().unwrap_or("?")),
                Err(_) => println!("gbxd is not running"),
            }
            0
        }
        _ => die("usage: gbx daemon status | stop | run"),
    }
}

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let state = config::state_root();
    let code = match argv.first().map(String::as_str) {
        None => cmd_ui(&state, &[], false),
        Some("app") => cmd_ui(&state, &argv[1..], false),
        Some("ui") => cmd_ui(&state, &argv[1..], true),
        Some("help" | "-h" | "--help") => {
            print!("{USAGE}");
            0
        }
        Some("version" | "--version") => {
            println!("gbx {VERSION}");
            0
        }
        Some("daemon") => cmd_daemon(&state, &argv[1..]),
        Some("terminal") => {
            let [_, session] = argv.as_slice() else { die("usage: gbx terminal SESSION") };
            let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()
                .unwrap_or_else(|e| die(&e.to_string()));
            runtime.block_on(gbx::terminal::attach(&state, session)).unwrap_or_else(|e| die(&e.to_string()));
            0
        }
        Some("diagnose") => cmd_diagnose(&state),
        Some(_) => cmd_ui(&state, &argv, false),
    };
    std::process::exit(code);
}
