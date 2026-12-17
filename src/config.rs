// What gbx knows without asking anyone: tools, agents, logins, packages and
// the state directory.
// SPDX-License-Identifier: MIT

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use sha2::{Digest, Sha256};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Absolute file names when built by the Guix package (which sets these at
/// build time); a PATH lookup otherwise.
pub struct Tools {
    pub git: &'static str,
    pub nsenter: &'static str,
    /// Always the user's own guix, so that sandboxes use what they pulled.
    pub guix: &'static str,
}

pub const TOOLS: Tools = Tools {
    git: match option_env!("GBX_GIT") { Some(p) => p, None => "git" },
    nsenter: match option_env!("GBX_NSENTER") { Some(p) => p, None => "nsenter" },
    guix: "guix",
};

/// The source tree, for running from a checkout.
const SOURCE: &str = env!("CARGO_MANIFEST_DIR");

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(Path::to_path_buf)
}

/// The web UI: the files the daemon serves.
pub fn ui_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("GBX_UI_DIR") {
        return dir.into();
    }
    PathBuf::from(option_env!("GBX_UI_DIR").unwrap_or(concat!(env!("CARGO_MANIFEST_DIR"), "/ui")))
}

/// The Guix module with the agents' packages.
pub fn agents_module() -> PathBuf {
    PathBuf::from(option_env!("GBX_AGENTS_MODULE").unwrap_or(concat!(env!("CARGO_MANIFEST_DIR"), "/.guix/modules/gbx-agents.scm")))
}

/// The helper that runs inside sandboxes (relay, sign-in, instructions).  It
/// must be static: sandboxes do not have the host's libraries.  From a
/// checkout, the static build (cargo build --target ...) wins over the
/// plain one, which only works in the tests' local "containers".
pub fn sandbox_helper() -> PathBuf {
    if let Ok(p) = std::env::var("GBX_SANDBOX_HELPER") {
        return p.into();
    }
    if let Some(p) = option_env!("GBX_SANDBOX_HELPER") {
        return p.into();
    }
    let Some(dir) = exe_dir() else { return "gbx-sandbox".into() };
    // target/PROFILE/gbx (or target/PROFILE/deps/TEST) -> target/TRIPLE/PROFILE/gbx-sandbox
    let mut candidates = Vec::new();
    for d in [dir.clone(), dir.parent().map(Path::to_path_buf).unwrap_or_default()] {
        if let (Some(profile), Some(target)) = (d.file_name(), d.parent()) {
            candidates.push(target.join("x86_64-unknown-linux-gnu").join(profile).join("gbx-sandbox"));
        }
        candidates.push(d.join("gbx-sandbox"));
    }
    candidates.into_iter().find(|p| p.is_file()).unwrap_or_else(|| dir.join("gbx-sandbox"))
}

/// The desktop window.
pub fn native_window() -> PathBuf {
    if let Some(p) = std::env::var_os("GBX_WINDOW").filter(|p| !p.is_empty()) {
        return p.into();
    }
    if let Some(p) = option_env!("GBX_WINDOW") {
        return p.into();
    }
    if let Some(dir) = exe_dir() {
        let p = dir.join("gbx-window");
        if p.is_file() {
            return p;
        }
    }
    "gbx-window".into()
}

/// What identifies the daemon's code: a daemon of another revision is
/// replaced when it is idle.
pub fn daemon_revision() -> &'static str {
    static REVISION: OnceLock<String> = OnceLock::new();
    REVISION.get_or_init(|| {
        let mut hash = Sha256::new();
        hash.update(SOURCE.as_bytes());
        match std::env::current_exe().and_then(std::fs::read) {
            Ok(bytes) => hash.update(&bytes),
            Err(_) => hash.update(VERSION.as_bytes()),
        }
        hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
    })
}

pub fn state_root() -> PathBuf {
    if let Ok(home) = std::env::var("GBX_HOME") {
        if !home.is_empty() {
            return home.into();
        }
    }
    let data = std::env::var("XDG_DATA_HOME").ok().filter(|s| !s.is_empty()).map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/".into())).join(".local").join("share")
    });
    data.join("gbx")
}

pub fn home_dir() -> String {
    std::env::var("HOME").unwrap_or_else(|_| "/".into())
}

/// An agent.  COMMAND is what runs; PACKAGE the variable in gbx-agents.scm
/// (none: none); ARGS the default arguments; ISSUE, the arguments that
/// start it, interactively, on an issue (agents without them can't be given
/// an issue when started).  The sandbox is the boundary, so agents run
/// without their own permission prompts.
pub struct Agent {
    pub name: &'static str,
    pub command: &'static str,
    pub package: Option<&'static str>,
    pub args: &'static [&'static str],
    pub issue: Option<fn(&str) -> Vec<String>>,
}

pub static AGENTS: &[Agent] = &[
    Agent { name: "claude", command: "claude", package: Some("claude-code"), args: &["--dangerously-skip-permissions"],
            issue: Some(|t| vec![t.to_string()]) },
    // xterm sends one mouse report per wheel event. Scroll several transcript
    // rows per report in Codex's fullscreen view.
    Agent { name: "codex", command: "codex", package: Some("codex"),
            args: &["--dangerously-bypass-approvals-and-sandbox", "-c", "tui.mouse_scroll_speed=3.0"],
            issue: Some(|t| vec![t.to_string()]) },
    Agent { name: "gemini", command: "gemini", package: Some("gemini-cli"), args: &["--yolo"],
            issue: Some(|t| vec!["-i".to_string(), t.to_string()]) },
    Agent { name: "opencode", command: "opencode", package: Some("opencode"), args: &[], issue: None },
    Agent { name: "mistral-vibe", command: "vibe", package: Some("mistral-vibe"), args: &["--agent", "auto-approve"], issue: None },
    Agent { name: "shell", command: "bash", package: None, args: &["-l"], issue: None },
];

pub fn agent(name: &str) -> Option<&'static Agent> {
    AGENTS.iter().find(|a| a.name == name)
}

/// The command line of AGENT with the user's arguments FORWARDED: options are
/// added to the defaults, anything else replaces them.
pub fn agent_command(agent: &str, forwarded: &[String]) -> Result<Vec<String>, String> {
    let a = self::agent(agent).ok_or_else(|| format!("unknown agent: {agent}"))?;
    let mut cmd = vec![a.command.to_string()];
    if forwarded.is_empty() || forwarded[0].starts_with('-') {
        cmd.extend(a.args.iter().map(|s| s.to_string()));
    }
    cmd.extend(forwarded.iter().cloned());
    Ok(cmd)
}

/// AGENT with its default arguments, started on ISSUE.
pub fn issue_command(agent: &str, issue: &str) -> Result<Vec<String>, String> {
    let a = self::agent(agent).filter(|a| a.issue.is_some())
        .ok_or_else(|| format!("{agent} can't be started on an issue; type it in its session"))?;
    let mut cmd = vec![a.command.to_string()];
    cmd.extend(a.args.iter().map(|s| s.to_string()));
    cmd.extend((a.issue.unwrap())(issue));
    Ok(cmd)
}

pub const DEFAULT_PACKAGES: &[&str] = &["bash", "coreutils", "grep", "sed", "gawk", "findutils", "diffutils",
    "patch", "tar", "gzip", "xz", "which", "less", "procps", "git", "openssh", "nss-certs",
    "curl", "ripgrep", "node", "python"];
/// Always added on top of a project's manifest.  procps: codex's app-server
/// runs 'ps'.  git: the sandbox's clone.
pub const REQUIRED_PACKAGES: &[&str] = &["bash", "coreutils", "nss-certs", "procps", "git"];

/// Sign-ins that run in a throwaway sandbox and leave a credential behind,
/// which becomes the secret of the service (the key).  WIDE: a very wide
/// terminal, so that a printed token is not wrapped.  HELPER: a command of
/// gbx-sandbox run instead of the agent.  SECRETS/ENV: what counts as logged
/// in.
pub struct Login {
    pub service: &'static str,
    pub agent: &'static str,
    pub label: &'static str,
    pub wide: bool,
    pub args: &'static [&'static str],
    pub helper: bool,
    pub hint: Option<&'static str>,
    pub secrets: &'static [&'static str],
    pub env: &'static [&'static str],
}

pub static LOGINS: &[Login] = &[
    Login { service: "claude", agent: "claude", label: "Claude", wide: true, args: &["setup-token"], helper: false, hint: None,
            secrets: &["claude", "anthropic"], env: &["CLAUDE_CODE_OAUTH_TOKEN", "ANTHROPIC_API_KEY"] },
    Login { service: "codex", agent: "codex", label: "Codex", wide: true, args: &["login", "--device-auth"], helper: false,
            hint: Some("open the URL it prints in any browser and enter the code"),
            secrets: &["codex", "openai"], env: &["OPENAI_API_KEY", "CODEX_API_KEY"] },
    Login { service: "mistral", agent: "mistral-vibe", label: "Mistral", wide: false, args: &[], helper: true, hint: None,
            secrets: &["mistral"], env: &["MISTRAL_API_KEY"] },
];

pub fn login(service: &str) -> Option<&'static Login> {
    LOGINS.iter().find(|l| l.service == service)
}

/// The git remote sandboxes push to: a name only the proxy answers.
pub const REMOTE_HOST: &str = "git.gbx";

/// Where the helper is inside a sandbox.
pub const HELPER_INSIDE: &str = "/run/gbx/gbx-sandbox";
