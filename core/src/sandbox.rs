// Sandboxes: creating, starting, sessions, stopping, removing.
// SPDX-License-Identifier: MIT
//
// A sandbox is a 'guix shell --container' that the daemon runs in the
// background.  It sees its own clone of your repository (gitremote.rs) at the
// path of your repository, its own home, and /run/gbx, where its proxy
// listens.  It has a network namespace with only loopback: the proxy is its
// one way out.  Sessions join it with nsenter, each on its own terminal
// (pty.rs).  When the last one ends, gbx pushes the clone's branches to your
// repository as gbx/NAME/* and stops the sandbox.
//
// State: STATE/NAME/
//   meta.json      what the sandbox is
//   home/          its $HOME
//   work/          its clone of your repository
//   run/           its proxy socket, the CA certificate and gbx-sandbox: /run/gbx
//   profile        GC root of its Guix profile
//   manifest.scm   the packages, written at each start
//   log            the output of the last start
//   network.log    its connections, one JSON object per line
//   launcher.json  the running 'guix shell', to clean up after a crash

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU16, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use tokio::io::AsyncReadExt;
use tokio::sync::{broadcast, oneshot, watch, Notify};

use crate::audit::audit;
use crate::commands::{login_token, seed_codex, session_env};
use crate::config::{self, HELPER_INSIDE, TOOLS};
use crate::error::{Error, Result};
use crate::gitremote;
use crate::proxy::{Proxy, ProxyHandle, ProxyOptions, Remote};
use crate::pty::{clamp, Session, Spec};
use crate::store::load_secrets;
use crate::util::{mkdir_p, now_iso, now_ms, pretty_json, which, write_atomic};

const READY: &str = "gbx-ready";
/// A session that prints nothing for this long has finished its turn.
pub const IDLE_AFTER: u64 = 20_000;
pub const PROJECT_MANIFESTS: &[&str] = &["manifest.scm", "guix.scm"];
pub const LOGIN_NAME: &str = ".login";

/// PID 1 of the container.  The relay prints the ready marker once it
/// listens, and is restarted if it dies.
fn init_script() -> String {
    format!(r#"
trap 'exit 0' TERM INT HUP
(ready=--ready; while :; do {HELPER_INSIDE} relay $ready; ready=; sleep 1; done) &
while :; do sleep 3600 & wait $!; done"#)
}

/// $1 is the working directory and $2 is the agent for project sessions.
pub fn session_script() -> String {
    format!(r#"
cd "$1" || exit 1
gbx_agent=$2
shift 2
. "$GUIX_ENVIRONMENT/etc/profile"
export SSL_CERT_DIR="$GUIX_ENVIRONMENT/etc/ssl/certs"
bundle="$SSL_CERT_DIR/ca-certificates.crt"
if [ -r /run/gbx/ca.crt ] && mkdir -p "$HOME/.gbx" &&
   cat "$bundle" /run/gbx/ca.crt > "$HOME/.gbx/ca-certificates.crt.$$" &&
   mv -f "$HOME/.gbx/ca-certificates.crt.$$" "$HOME/.gbx/ca-certificates.crt"; then
  bundle="$HOME/.gbx/ca-certificates.crt"
fi
export SSL_CERT_FILE="$bundle" GIT_SSL_CAINFO="$bundle" CURL_CA_BUNDLE="$bundle"
export REQUESTS_CA_BUNDLE="$bundle" CODEX_CA_CERTIFICATE="$bundle" NODE_EXTRA_CA_CERTS="$bundle"
export NPM_CONFIG_PREFIX="$HOME/.npm-global"
export PATH="$HOME/.local/bin:$HOME/.npm-global/bin:$PATH"
# No clipboard tool or display in here: xclip, xsel and wl-copy copy through
# the terminal (OSC 52) instead.  Last in PATH, so a real tool wins.
if mkdir -p "$HOME/.gbx/bin"; then
  cat > "$HOME/.gbx/bin/osc52-copy" <<'EOF'
#!/bin/sh
for a; do case $a in -o|-out|--output) exit 1;; esac; done
seq=$(printf '\033]52;c;%s\a' "$(base64 | tr -d '\n')")
{{ printf '%s' "$seq" > /dev/tty; }} 2>/dev/null || printf '%s' "$seq" >&2
EOF
  chmod +x "$HOME/.gbx/bin/osc52-copy"
  for n in xclip xsel wl-copy; do ln -sf osc52-copy "$HOME/.gbx/bin/$n"; done
  PATH="$PATH:$HOME/.gbx/bin"
fi
[ -f "$HOME/.gbx/env" ] && . "$HOME/.gbx/env"
if [ -n "$gbx_agent" ]; then
  {HELPER_INSIDE} instructions "$gbx_agent" || exit 1
fi
exec "$@""#)
}

// Processes.

fn proc_stat(pid: u32) -> Option<Vec<String>> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let rest = &stat[stat.rfind(')')? + 2..];
    Some(rest.split(' ').map(str::to_string).collect())
}

pub fn start_time(pid: u32) -> Option<String> {
    proc_stat(pid)?.get(19).cloned()
}

pub fn alive(pid: u32) -> bool {
    proc_stat(pid).is_some_and(|s| s.first().map(String::as_str) != Some("Z"))
}

fn children(pid: u32) -> Vec<u32> {
    fs::read_to_string(format!("/proc/{pid}/task/{pid}/children"))
        .map(|s| s.split_whitespace().filter_map(|x| x.parse().ok()).collect())
        .unwrap_or_default()
}

pub fn process_tree(pid: u32) -> Vec<u32> {
    let mut out = Vec::new();
    let mut queue = std::collections::VecDeque::from([pid]);
    while let Some(p) = queue.pop_front() {
        out.push(p);
        queue.extend(children(p));
    }
    out
}

/// True if PID is PID 1 of a nested PID namespace: the container's init.
fn namespace_init(pid: u32) -> bool {
    let Ok(status) = fs::read_to_string(format!("/proc/{pid}/status")) else { return false };
    let ids: Vec<&str> = status.lines().find_map(|l| l.strip_prefix("NSpid:")).map(|l| l.split_whitespace().collect())
        .unwrap_or_default();
    ids.len() >= 2 && ids.last() == Some(&"1")
}

fn kill(pid: u32, sig: i32) {
    unsafe {
        libc::kill(pid as i32, sig);
    }
}

pub async fn kill_tree(pid: u32) {
    for p in process_tree(pid).into_iter().rev() {
        kill(p, libc::SIGTERM);
    }
    for _ in 0..50 {
        if !alive(pid) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    if alive(pid) {
        for p in process_tree(pid) {
            kill(p, libc::SIGKILL);
        }
    }
}

/// nsenter flags for the namespaces PID does not share with us.  The
/// container shares the host's cgroup and time namespaces; joining those
/// fails with EPERM, which is what 'nsenter --all' does with newer util-linux.
fn namespace_flags(pid: u32) -> Vec<String> {
    let flags = [("user", "--user"), ("mnt", "--mount"), ("pid", "--pid"), ("uts", "--uts"), ("ipc", "--ipc"),
                 ("net", "--net"), ("cgroup", "--cgroup"), ("time", "--time")];
    let mut out = Vec::new();
    for (ns, flag) in flags {
        let ours = fs::read_link(format!("/proc/self/ns/{ns}")).ok();
        let Ok(theirs) = fs::read_link(format!("/proc/{pid}/ns/{ns}")) else { continue };
        if ours.as_ref() != Some(&theirs) {
            out.push(flag.to_string());
        }
    }
    out
}

/// A mount: an extra directory, always read-only (results come back through
/// git, nothing else).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Mount {
    pub source: String,
    pub target: String,
}

/// What a sandbox is: STATE/NAME/meta.json.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Meta {
    pub name: String,
    pub agent: String,
    #[serde(default)]
    pub project: Option<String>,
    #[serde(default)]
    pub git_dir: Option<String>,
    #[serde(default)]
    pub mountpoint: String,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub base_branch: Option<String>,
    #[serde(default)]
    pub created: String,
    #[serde(default)]
    pub env: Vec<String>,
    #[serde(default)]
    pub mounts: Vec<Mount>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launch_id: Option<String>,
    #[serde(default = "yes")]
    pub network: bool,
    #[serde(default)]
    pub inspect: bool,
    #[serde(default)]
    pub manifest: Option<String>,
    #[serde(default)]
    pub auto_manifest: bool,
    #[serde(default)]
    pub packages: Vec<String>,
    #[serde(default)]
    pub channels: Option<String>,
    #[serde(default)]
    pub login: Option<String>,
    // Issues used to be called tasks.
    #[serde(default, alias = "task", skip_serializing_if = "Option::is_none")]
    pub issue: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged: Option<Value>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

fn yes() -> bool {
    true
}

pub struct Paths {
    pub dir: PathBuf,
    pub meta: PathBuf,
    pub home: PathBuf,
    pub work: PathBuf,
    pub run: PathBuf,
    pub profile: PathBuf,
    pub manifest: PathBuf,
    pub log: PathBuf,
    pub launcher: PathBuf,
    pub socket: PathBuf,
}

/// A container that was started.
pub struct Started {
    /// The launcher process ('guix shell'), whose tree is the sandbox.
    pub pid: u32,
    /// The PID of the container's init, once it is up.
    pub ready: oneshot::Receiver<std::result::Result<u32, String>>,
    /// The launcher's exit code, when it exits.
    pub exited: oneshot::Receiver<Option<i32>>,
}

/// How sandboxes are run: guix shell --container (GuixLauncher); the tests
/// use another launcher.
pub trait Launcher: Send + Sync {
    /// Start the container of META, its output going to LOG.
    fn start(&self, meta: &Meta, paths: &Paths, log: File) -> std::result::Result<Started, String>;
    /// The command line that runs COMMAND in WORKDIR in the container of PID.
    fn session_argv(&self, pid: u32, workdir: &str, command: &[String], agent: &str) -> Vec<String>;
    /// The working directory inside.
    fn workdir(&self, meta: &Meta, paths: &Paths) -> String;
    /// Variables for sessions.
    fn env(&self, meta: &Meta, paths: &Paths) -> Vec<(String, String)>;
}

/// Watch CHILD: copy its output to LOG, and report ready once it prints the
/// ready marker and FIND_INIT finds the container's init in its tree.
pub fn watch_child(mut child: tokio::process::Child, mut log: File, log_path: PathBuf,
                   find_init: fn(u32) -> Option<u32>) -> Started {
    let pid = child.id().unwrap_or(0);
    let (ready_tx, ready) = oneshot::channel();
    let (exit_tx, exited) = oneshot::channel();
    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();
    tokio::spawn(async move {
        let mut ready_tx = Some(ready_tx);
        let mut seen = String::new();
        let mut out_buf = vec![0u8; 8192];
        let mut err_buf = vec![0u8; 8192];
        let mut finding = false;
        let mut status = None;
        loop {
            let chunk: Option<Vec<u8>> = tokio::select! {
                n = async { stdout.as_mut().unwrap().read(&mut out_buf).await }, if stdout.is_some() => match n {
                    Ok(n) if n > 0 => Some(out_buf[..n].to_vec()),
                    _ => { stdout = None; None }
                },
                n = async { stderr.as_mut().unwrap().read(&mut err_buf).await }, if stderr.is_some() => match n {
                    Ok(n) if n > 0 => Some(err_buf[..n].to_vec()),
                    _ => { stderr = None; None }
                },
                _ = tokio::time::sleep(Duration::from_millis(100)), if finding => None,
                st = child.wait(), if stdout.is_none() && stderr.is_none() => {
                    status = Some(st.ok().and_then(|s| s.code()));
                    None
                }
            };
            if let Some(chunk) = chunk {
                let _ = log.write_all(&chunk);
                seen.push_str(&String::from_utf8_lossy(&chunk));
                let keep = seen.len().saturating_sub(64);
                let keep = (keep..=seen.len()).find(|i| seen.is_char_boundary(*i)).unwrap_or(seen.len());
                if seen.contains(&format!("{READY}\n")) {
                    finding = true;
                }
                seen = seen[keep..].to_string();
            }
            if finding && ready_tx.is_some() {
                if let Some(init) = find_init(pid) {
                    let _ = ready_tx.take().unwrap().send(Ok(init));
                    finding = false;
                }
            }
            if let Some(code) = status {
                if let Some(tx) = ready_tx.take() {
                    let shown = code.map(|c| c.to_string()).unwrap_or_else(|| "null".into());
                    let _ = tx.send(Err(format!("guix shell exited ({shown}); see {}", log_path.display())));
                }
                let _ = exit_tx.send(code);
                return;
            }
        }
    });
    Started { pid, ready, exited }
}

/// The real thing: guix shell --container.
pub struct GuixLauncher;

impl Launcher for GuixLauncher {
    fn start(&self, meta: &Meta, paths: &Paths, log: File) -> std::result::Result<Started, String> {
        let home = config::home_dir();
        let mut mounts = vec![
            format!("--share={}={home}", paths.home.display()),
            format!("--expose={}=/run/gbx", paths.run.display()),
            if meta.mountpoint == paths.work.to_string_lossy() {
                format!("--share={}", paths.work.display())
            } else {
                format!("--share={}={}", paths.work.display(), meta.mountpoint)
            },
        ];
        for m in &meta.mounts {
            mounts.push(if m.target == m.source { format!("--expose={}", m.source) } else { format!("--expose={}={}", m.source, m.target) });
        }
        let mut argv: Vec<String> = match &meta.channels {
            Some(ch) => vec![TOOLS.guix.into(), "time-machine".into(), "-C".into(), ch.clone(), "--".into()],
            None => vec![TOOLS.guix.into()],
        };
        // No --network: a private network namespace with only loopback.
        argv.extend(["shell", "--container", "--emulate-fhs", "--no-cwd"].map(String::from));
        argv.extend(mounts);
        argv.extend(["--preserve=^GBX_".to_string(), format!("--root={}", paths.profile.display()), "-m".into(),
                     paths.manifest.to_string_lossy().into_owned(), "--".into(), "bash".into(), "-c".into(), init_script()]);
        let cwd = match user_manifest(meta) {
            Some(user) => PathBuf::from(crate::util::dirname(&user)),
            None => meta.project.clone().map(PathBuf::from).unwrap_or_else(|| paths.work.clone()),
        };
        let mut cmd = std::process::Command::new(&argv[0]);
        cmd.args(&argv[1..]).current_dir(cwd).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        unsafe {
            cmd.pre_exec(|| {
                libc::setsid();
                Ok(())
            });
        }
        let child = tokio::process::Command::from(cmd).spawn().map_err(|e| format!("{}: {e}", argv[0]))?;
        Ok(watch_child(child, log, paths.log.clone(), |pid| process_tree(pid).into_iter().find(|p| namespace_init(*p))))
    }

    fn session_argv(&self, pid: u32, workdir: &str, command: &[String], agent: &str) -> Vec<String> {
        // No '--wd=DIR': nsenter would open DIR on the host, outside the
        // container's root.  The session script changes directory instead.
        let mut argv = vec![which(TOOLS.nsenter), "--target".into(), pid.to_string()];
        argv.extend(namespace_flags(pid));
        argv.extend(["--preserve-credentials", "--root", "--", "/bin/sh", "-c"].map(String::from));
        argv.extend([session_script(), "gbx-session".into(), workdir.into(), agent.into()]);
        argv.extend(command.iter().cloned());
        argv
    }

    fn workdir(&self, meta: &Meta, _paths: &Paths) -> String {
        meta.mountpoint.clone()
    }

    fn env(&self, _meta: &Meta, _paths: &Paths) -> Vec<(String, String)> {
        Vec::new()
    }
}

fn user_manifest(meta: &Meta) -> Option<String> {
    if let Some(m) = &meta.manifest {
        return Some(m.clone());
    }
    let project = meta.project.as_ref().filter(|_| meta.auto_manifest)?;
    PROJECT_MANIFESTS.iter().map(|f| format!("{project}/{f}")).find(|f| Path::new(f).exists())
}

fn scheme_string(s: &str) -> Result<String> {
    if s.chars().any(|c| (c as u32) < 0x20) {
        return Err(format!("unsupported file name: {}", serde_json::to_string(s).unwrap()).into());
    }
    Ok(format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"")))
}

/// The manifest of META's profile: your project's manifest (from your own
/// checkout, which the sandbox cannot change) or the default packages, the
/// required ones, and the agent.
pub fn manifest_text(meta: &Meta) -> Result<String> {
    let user = user_manifest(meta);
    let pkg = config::agent(&meta.agent).and_then(|a| a.package);
    let specs: Vec<String> = if meta.login.is_some() {
        config::DEFAULT_PACKAGES.iter().map(|s| s.to_string()).collect()
    } else {
        let base = if user.is_some() { config::REQUIRED_PACKAGES } else { config::DEFAULT_PACKAGES };
        base.iter().map(|s| s.to_string()).chain(meta.packages.iter().cloned()).collect()
    };
    let mut lines = vec!["(use-modules (guix profiles) (guix packages) (gnu packages))".to_string()];
    // Keep Guix modules ahead of project modules: a project's guix.scm can import (guix).
    if let Some(user) = &user {
        lines.push(format!("(set! %load-path (append %load-path (list {})))", scheme_string(&crate::util::dirname(user))?));
    }
    if pkg.is_some() {
        lines.push(format!("(load {})", scheme_string(&config::agents_module().to_string_lossy())?));
        lines.push("(use-modules (gbx-agents))".into());
    }
    let mut parts = Vec::new();
    if let Some(user) = &user {
        let u = scheme_string(user)?;
        parts.push(format!(r#"(let convert ((object (load {u})))
       (cond ((package? object) (package->development-manifest object))
             ((manifest? object) object)
             ((list? object) (concatenate-manifests (map convert object)))
             (else (error "unsupported value from project file:" {u} object))))"#));
    }
    let quoted: Vec<String> = specs.iter().map(|s| scheme_string(s)).collect::<Result<_>>()?;
    parts.push(format!("(specifications->manifest '({}))", quoted.join(" ")));
    if let Some(pkg) = pkg {
        parts.push(format!("(packages->manifest (list {pkg}))"));
    }
    lines.push(format!("(concatenate-manifests\n (list {}))", parts.join("\n       ")));
    Ok(lines.join("\n") + "\n")
}

fn write_new(file: &Path, content: &str) {
    if file.exists() {
        return;
    }
    if let Some(dir) = file.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let _ = fs::write(file, content);
}

/// Claude Code asks about onboarding, the bypass-permissions warning and
/// folder trust in a fresh home: the sandbox is the boundary, so answer them
/// up front.
fn seed_claude_home(home: &Path, dir: &str) {
    write_new(&home.join(".claude/settings.json"), &(json!({
        "theme": "auto", "skipDangerousModePermissionPrompt": true, "attribution": { "commit": "", "pr": "" },
    }).to_string() + "\n"));
    write_new(&home.join(".claude.json"), &(json!({
        "hasCompletedOnboarding": true, "projects": { dir: { "hasTrustDialogAccepted": true } },
    }).to_string() + "\n"));
}

/// Trust the repository at the path Codex sees inside the container.
fn seed_codex_home(home: &Path, mountpoint: &str) -> std::io::Result<()> {
    let dir = home.join(".codex");
    fs::DirBuilder::new().mode(0o700).create(&dir)?;
    let project = serde_json::to_string(mountpoint).unwrap().replace('\u{7f}', "\\u007f");
    let file = dir.join("config.toml");
    fs::write(&file, format!("[projects.{project}]\ntrust_level = \"trusted\"\n"))?;
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600))
}

/// PATH[:TARGET][:ro] -> Mount.
pub fn parse_mount(spec: &str) -> Result<Mount> {
    let mut parts: Vec<&str> = spec.split(':').collect();
    if parts.last() == Some(&"ro") {
        parts.pop();
    }
    if parts.len() > 2 || parts.first().is_none_or(|p| p.is_empty()) {
        return Err(format!("bad mount: {spec}").into());
    }
    let source = fs::canonicalize(parts[0]).map_err(|e| format!("{}: {e}", parts[0]))?.to_string_lossy().into_owned();
    let target = parts.get(1).map(|s| s.to_string()).unwrap_or_else(|| source.clone());
    if !target.starts_with('/') {
        return Err(format!("mount target must be absolute: {target}").into());
    }
    if source.contains(['=', ',']) || target.contains(['=', ',']) {
        return Err(format!("unsupported characters in mount: {spec}").into());
    }
    Ok(Mount { source, target })
}

pub fn valid_name(name: &str) -> bool {
    let b = name.as_bytes();
    !b.is_empty() && b.len() <= 64
        && (b[0].is_ascii_alphanumeric() || b[0] == b'_')
        && b.iter().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'-'))
}

/// Something that changed, for whoever listens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Change(String),
    Push(String),
    Stopped(String),
}

/// What a sandbox is doing, while the daemon runs.
pub struct Runtime {
    pub status: &'static str,
    pub error: Option<String>,
    pub suggest_standard_packages: bool,
    pub sessions: Vec<Arc<Session>>,
    pub holds: u32,
    /// The container's init.
    pub pid: Option<u32>,
    /// The launcher, and whether it exited.
    pub child: Option<u32>,
    exited: Option<watch::Receiver<bool>>,
    proxy: Option<ProxyHandle>,
    starting: Option<watch::Receiver<Option<Result<()>>>>,
    pushes: Option<Vec<Value>>,
    /// Why an automatic merge did not happen.
    pub note: Option<String>,
    pub was_idle: bool,
    pub delivery_key: Option<String>,
}

impl Default for Runtime {
    fn default() -> Self {
        Runtime {
            status: "stopped", error: None, suggest_standard_packages: false, sessions: Vec::new(), holds: 0,
            pid: None, child: None, exited: None, proxy: None, starting: None, pushes: None, note: None,
            was_idle: false, delivery_key: None,
        }
    }
}

pub struct SessionEntry {
    pub name: String,
    pub session: Arc<Session>,
    /// What happened when it ended: { pushed, output } or { stored }.
    pub after: Option<Value>,
}

#[derive(Default)]
pub struct CreateOptions {
    pub agent: String,
    pub project: String,
    pub name: Option<String>,
    pub issue: Option<String>,
    pub delivery: Option<String>,
    pub branch: Option<String>,
    pub base_branch: Option<String>,
    pub default_base: bool,
    pub launch_id: Option<String>,
    pub env: Vec<String>,
    pub mounts: Vec<String>,
    pub network: bool,
    pub inspect: bool,
    pub manifest: Option<String>,
    pub auto_manifest: bool,
    pub project_environments: Map<String, Value>,
    pub packages: Vec<String>,
    pub channels: Option<String>,
}

impl CreateOptions {
    pub fn new(agent: &str, project: &str) -> Self {
        CreateOptions { agent: agent.into(), project: project.into(), network: true, auto_manifest: true, ..Default::default() }
    }
}

#[derive(Default)]
pub struct SessionOptions {
    pub command: Option<Vec<String>>,
    pub args: Vec<String>,
    pub issue: Option<String>,
    pub workdir: Option<String>,
    pub env: Vec<String>,
    pub cols: Option<Value>,
    pub rows: Option<Value>,
}

pub struct Inner {
    pub state: PathBuf,
    launcher: Box<dyn Launcher>,
    ui_port: AtomicU16,
    runtime: Mutex<HashMap<String, Runtime>>,
    sessions: Mutex<HashMap<String, SessionEntry>>,
    creating: Mutex<HashMap<u64, String>>,
    created: Notify,
    removing_projects: Mutex<HashSet<String>>,
    events: broadcast::Sender<Event>,
}

/// The sandboxes of a state directory.
#[derive(Clone)]
pub struct Sandboxes(Arc<Inner>);

impl std::ops::Deref for Sandboxes {
    type Target = Inner;
    fn deref(&self) -> &Inner {
        &self.0
    }
}

static CREATION: AtomicU64 = AtomicU64::new(0);

impl Sandboxes {
    pub fn new(state: impl Into<PathBuf>, launcher: Box<dyn Launcher>) -> Self {
        Sandboxes(Arc::new(Inner {
            state: state.into(), launcher, ui_port: AtomicU16::new(0), runtime: Mutex::new(HashMap::new()),
            sessions: Mutex::new(HashMap::new()), creating: Mutex::new(HashMap::new()), created: Notify::new(),
            removing_projects: Mutex::new(HashSet::new()), events: broadcast::channel(1024).0,
        }))
    }

    pub fn set_ui_port(&self, port: u16) {
        self.ui_port.store(port, Ordering::Relaxed);
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }

    pub fn emit(&self, event: Event) {
        let _ = self.events.send(event);
    }

    fn change(&self, name: &str) {
        self.emit(Event::Change(name.to_string()));
    }

    pub fn paths(&self, name: &str) -> Paths {
        let dir = self.state.join(name);
        Paths {
            meta: dir.join("meta.json"), home: dir.join("home"), work: dir.join("work"), run: dir.join("run"),
            profile: dir.join("profile"), manifest: dir.join("manifest.scm"), log: dir.join("log"),
            launcher: dir.join("launcher.json"), socket: dir.join("run").join("proxy.sock"), dir,
        }
    }

    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(&self.state).into_iter().flatten().flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| valid_name(n) && self.paths(n).meta.exists())
            .collect();
        names.sort();
        names
    }

    pub fn exists(&self, name: &str) -> bool {
        (valid_name(name) || name == LOGIN_NAME) && self.paths(name).meta.exists()
    }

    pub fn load(&self, name: &str) -> Result<Meta> {
        if !self.exists(name) {
            return Err(Error::new(404, format!("no such sandbox: {name}")));
        }
        let text = fs::read_to_string(self.paths(name).meta)?;
        let mut meta: Meta = serde_json::from_str(&text).map_err(|e| format!("{name}: {e}"))?;
        // 'review' used to mean reading the code.
        if meta.issue.is_some() && meta.delivery.as_deref() == Some("review") {
            meta.delivery = Some("code".into());
        }
        Ok(meta)
    }

    pub fn save(&self, meta: &Meta) -> Result<()> {
        let value = serde_json::to_value(meta).map_err(|e| e.to_string())?;
        write_atomic(&self.paths(&meta.name).meta, pretty_json(&value).as_bytes(), 0o600)?;
        Ok(())
    }

    pub fn saved_sandboxes(&self) -> Vec<Meta> {
        self.names().iter().filter_map(|n| self.load(n).ok()).collect()
    }

    fn default_label(meta: &Meta, sandboxes: &[Meta]) -> String {
        let labels: HashSet<String> = sandboxes.iter().filter(|s| s.project == meta.project)
            .flat_map(|s| [s.label.as_ref().map(|l| l.to_lowercase()), s.original_label.clone()])
            .flatten().collect();
        let mut number = 1;
        while labels.contains(&format!("{}-{number}", meta.agent)) {
            number += 1;
        }
        format!("{}-{number}", meta.agent)
    }

    pub fn rename(&self, name: &str, label: &str) -> Result<bool> {
        let mut meta = self.load(name)?;
        if self.saved_sandboxes().iter().any(|s| s.name != name && s.project == meta.project
                                            && s.label.as_ref().is_some_and(|l| l.to_lowercase() == label.to_lowercase())) {
            return Ok(false);
        }
        meta.label = Some(label.to_string());
        self.save(&meta)?;
        self.change(name);
        Ok(true)
    }

    /// Run F on the runtime of NAME.
    pub fn with_rt<T>(&self, name: &str, f: impl FnOnce(&mut Runtime) -> T) -> T {
        let mut map = self.runtime.lock().unwrap();
        f(map.entry(name.to_string()).or_default())
    }

    /// Run F on the runtime of NAME, if it has one.
    pub fn peek_rt<T>(&self, name: &str, f: impl FnOnce(&Runtime) -> T) -> Option<T> {
        self.runtime.lock().unwrap().get(name).map(f)
    }

    pub fn runtime_names(&self) -> Vec<String> {
        self.runtime.lock().unwrap().keys().cloned().collect()
    }

    pub fn session_entry<T>(&self, id: &str, f: impl FnOnce(&SessionEntry) -> T) -> Option<T> {
        self.sessions.lock().unwrap().get(id).map(f)
    }

    /// Whether anything is being created or removed, or any sandbox runs.
    pub fn busy(&self) -> bool {
        !self.creating.lock().unwrap().is_empty() || !self.removing_projects.lock().unwrap().is_empty()
            || self.runtime.lock().unwrap().values().any(|r| r.status != "stopped" && r.status != "failed")
    }

    /// Kill containers left behind by a daemon that died.
    pub async fn clean_up(&self) {
        let mut names = self.names();
        names.push(LOGIN_NAME.into());
        for name in names {
            let file = self.paths(&name).launcher;
            let Ok(text) = fs::read_to_string(&file) else { continue };
            if let Ok(v) = serde_json::from_str::<Value>(&text) {
                if let Some(pid) = v["pid"].as_u64().map(|p| p as u32) {
                    let start = v["start"].as_str().map(str::to_string);
                    if alive(pid) && start_time(pid) == start {
                        kill_tree(pid).await;
                    }
                }
            }
            let _ = fs::remove_file(file);
        }
        if self.paths(LOGIN_NAME).dir.exists() {
            self.remove_files(LOGIN_NAME);
        }
        let mut sandboxes = self.saved_sandboxes();
        sandboxes.sort_by(|a, b| a.created.cmp(&b.created));
        for i in 0..sandboxes.len() {
            if sandboxes[i].label.is_some() {
                continue;
            }
            let label = Self::default_label(&sandboxes[i], &sandboxes);
            sandboxes[i].label = Some(label.clone());
            sandboxes[i].original_label = Some(label);
            let _ = self.save(&sandboxes[i]);
        }
    }

    /// Create a sandbox for AGENT on the git repository of PROJECT.
    pub async fn create(&self, options: CreateOptions) -> Result<Meta> {
        let agent = config::agent(&options.agent).ok_or_else(|| format!("unknown agent: {}", options.agent))?;
        if options.issue.is_some() && agent.issue.is_none() {
            return Err(format!("{} can't be given an issue; start it and type the issue in its session", options.agent).into());
        }
        let repo = gitremote::repo_info(&options.project).await?;
        if self.removing_projects.lock().unwrap().contains(&repo.top) {
            return Err("This project is being removed.".into());
        }
        let id = CREATION.fetch_add(1, Ordering::Relaxed);
        self.creating.lock().unwrap().insert(id, repo.top.clone());
        let result = self.create_in_project(&repo, options).await;
        self.creating.lock().unwrap().remove(&id);
        self.created.notify_waiters();
        result
    }

    async fn create_in_project(&self, repo: &gitremote::Repo, mut o: CreateOptions) -> Result<Meta> {
        let environment = o.project_environments.get(&repo.top).and_then(Value::as_str).map(str::to_string);
        if environment.as_deref() == Some("none") {
            o.auto_manifest = false;
        }
        if let Some(env) = environment.as_deref().filter(|e| PROJECT_MANIFESTS.contains(e)) {
            let file = format!("{}/{env}", repo.top);
            if !Path::new(&file).exists() {
                return Err(format!("{env} is missing from this project.").into());
            }
            o.manifest = Some(file);
        }
        if let Some(m) = &o.manifest {
            o.manifest = Some(fs::canonicalize(m).map_err(|e| format!("{m}: {e}"))?.to_string_lossy().into_owned());
        }
        if o.default_base && o.base_branch.is_none() {
            let branches = gitremote::local_branches(&repo.top).await?;
            let candidates = [Some("main".to_string()), Some("master".to_string()), repo.branch.clone()];
            o.base_branch = candidates.into_iter().flatten().find(|c| branches.contains(c));
            if o.base_branch.is_none() {
                return Err("The repository needs a local branch to start a sandbox.".into());
            }
        }
        let project_name = {
            let base = crate::util::basename(&repo.top);
            let re = regex::Regex::new(r"[^A-Za-z0-9_.-]+").unwrap();
            let n = re.replace_all(&base, "-").trim_start_matches(['.', '-']).to_string();
            if n.is_empty() { "project".to_string() } else { n }
        };
        let base_name = o.name.clone().unwrap_or_else(|| {
            let branch = o.branch.as_ref().map(|b| format!("-{}", b.replace('/', "-"))).unwrap_or_default();
            format!("{project_name}{branch}-{}", o.agent)
        });
        if !valid_name(&base_name) {
            return Err(format!("invalid name: {base_name}").into());
        }
        let env_re = regex::Regex::new(r"^[A-Za-z_][A-Za-z0-9_]*=").unwrap();
        for e in &o.env {
            if !env_re.is_match(e) {
                return Err(format!("bad variable: {e}").into());
            }
        }
        let mounts = o.mounts.iter().map(|m| parse_mount(m)).collect::<Result<Vec<_>>>()?;
        mkdir_p(&self.state, 0o700)?;
        let mut suffix = 1;
        let name = loop {
            let candidate = if suffix == 1 { base_name.clone() } else { format!("{base_name}-{suffix}") };
            match fs::DirBuilder::new().mode(0o700).create(self.paths(&candidate).dir) {
                Ok(()) => break candidate,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    if o.name.is_some() {
                        return Err(format!("sandbox {base_name} already exists").into());
                    }
                }
                Err(e) => return Err(e.into()),
            }
            suffix += 1;
        };
        let p = self.paths(&name);
        let result: Result<Meta> = async {
            fs::create_dir(&p.home)?;
            fs::create_dir(&p.run)?;
            let cloned = gitremote::clone_for_sandbox(repo, &p.work, &name, o.branch.as_deref(), o.base_branch.as_deref(),
                                                      &format!("http://{}/", config::REMOTE_HOST)).await?;
            if o.agent == "claude" {
                seed_claude_home(&p.home, &repo.top);
            }
            if o.agent == "codex" {
                seed_codex_home(&p.home, &repo.top)?;
            }
            let channels = match &o.channels {
                Some(c) => Some(fs::canonicalize(c).map_err(|e| format!("{c}: {e}"))?.to_string_lossy().into_owned()),
                None => None,
            };
            let mut meta = Meta {
                name: name.clone(), agent: o.agent.clone(), project: Some(repo.top.clone()), git_dir: Some(repo.git_dir.clone()),
                mountpoint: repo.top.clone(), branch: cloned.branch, base_branch: cloned.base_branch, created: now_iso(),
                env: o.env.clone(), mounts, launch_id: o.launch_id.clone(), network: o.network, inspect: o.inspect,
                auto_manifest: o.auto_manifest && o.manifest.is_none(), manifest: o.manifest.clone(), packages: o.packages.clone(),
                channels, login: None, issue: o.issue.clone(),
                delivery: o.issue.as_ref().map(|_| o.delivery.clone().unwrap_or_else(|| "review".into())),
                label: None, original_label: None, merged: None, extra: Map::new(),
            };
            let label = Self::default_label(&meta, &self.saved_sandboxes());
            meta.label = Some(label.clone());
            meta.original_label = Some(label);
            self.save(&meta)?;
            audit(&self.state, "create", json!({ "sandbox": name, "agent": o.agent, "project": repo.top, "branch": meta.branch }));
            self.change(&name);
            Ok(meta)
        }.await;
        if result.is_err() {
            self.remove_files(&name);
        }
        result
    }

    /// A throwaway sandbox for signing in to SERVICE: no repository, no
    /// secrets, only the hosts the sign-in needs.
    pub fn create_login(&self, service: &str) -> Result<Meta> {
        let login = config::login(service).ok_or_else(|| format!("no login for {service}"))?;
        self.remove_files(LOGIN_NAME);
        let p = self.paths(LOGIN_NAME);
        mkdir_p(&self.state, 0o700)?;
        fs::DirBuilder::new().mode(0o700).create(&p.dir)?;
        for d in [&p.home, &p.run, &p.work] {
            fs::create_dir(d)?;
        }
        let meta = Meta {
            name: LOGIN_NAME.into(), agent: if login.helper { "shell".into() } else { login.agent.into() }, project: None,
            git_dir: None, mountpoint: p.work.to_string_lossy().into_owned(), branch: None, base_branch: None, created: now_iso(),
            env: vec![], mounts: vec![], launch_id: None, network: true, inspect: false, manifest: None, auto_manifest: false,
            packages: vec![], channels: None, login: Some(service.into()), issue: None, delivery: None, label: None,
            original_label: None, merged: None, extra: Map::new(),
        };
        self.save(&meta)?;
        Ok(meta)
    }

    pub fn status(&self, name: &str) -> &'static str {
        self.peek_rt(name, |r| r.status).unwrap_or("stopped")
    }

    pub fn removing(&self, project: &str) -> bool {
        self.removing_projects.lock().unwrap().contains(project)
    }

    /// Start the container of NAME; return when it is up.
    pub async fn start(&self, name: &str) -> Result<()> {
        let meta = self.load(name)?;
        if meta.project.as_deref().is_some_and(|p| self.removing(p)) {
            return Err("This project is being removed.".into());
        }
        let mut waiting = {
            let mut map = self.runtime.lock().unwrap();
            let r = map.entry(name.to_string()).or_default();
            if r.status == "running" {
                return Ok(());
            }
            match &r.starting {
                Some(rx) => rx.clone(),
                None => {
                    let (tx, rx) = watch::channel(None);
                    r.starting = Some(rx.clone());
                    let this = self.clone();
                    let name = name.to_string();
                    tokio::spawn(async move {
                        let result = this.boot(&name).await;
                        this.with_rt(&name, |r| {
                            if let Err(err) = &result {
                                r.status = "failed";
                                r.error = Some(err.message.clone());
                                r.suggest_standard_packages = err.suggest_standard_packages;
                            }
                            r.starting = None;
                        });
                        this.change(&name);
                        let _ = tx.send(Some(result));
                    });
                    rx
                }
            }
        };
        loop {
            if let Some(result) = waiting.borrow_and_update().clone() {
                return result;
            }
            if waiting.changed().await.is_err() {
                return Err("the sandbox failed to start".into());
            }
        }
    }

    async fn boot(&self, name: &str) -> Result<()> {
        let meta = self.load(name)?;
        let p = self.paths(name);
        self.with_rt(name, |r| {
            r.status = "starting";
            r.error = None;
            r.suggest_standard_packages = false;
        });
        self.change(name);
        if p.socket.as_os_str().len() > 107 {
            return Err(format!("state directory path too long for a socket: {}", p.socket.display()).into());
        }
        let manifest = user_manifest(&meta);
        let mark = |mut err: Error| {
            if meta.auto_manifest && manifest.is_some() {
                err.suggest_standard_packages = true;
            }
            err
        };
        fs::write(&p.manifest, manifest_text(&meta)?)?;
        mkdir_p(&p.run, 0o700)?;
        let weak: Weak<Inner> = Arc::downgrade(&self.0);
        let remote = meta.git_dir.clone().map(|git_dir| {
            let name = name.to_string();
            Remote {
                git_dir,
                on_push: Arc::new(move |changes: Vec<Value>| {
                    if let Some(inner) = weak.upgrade() {
                        Sandboxes(inner).pushed(&name, changes);
                    }
                }),
            }
        });
        let ui_port = self.ui_port.load(Ordering::Relaxed);
        let proxy = Proxy::new(ProxyOptions {
            state: self.state.clone(), name: name.to_string(), offline: !meta.network, inspect: meta.inspect,
            login: meta.login.clone(), agent: meta.agent.clone(), remote, ui_port: (ui_port != 0).then_some(ui_port),
        })?;
        let ca = p.run.join("ca.crt");
        let _ = fs::remove_file(&ca);
        fs::write(&ca, proxy.ca_cert_pem())?;
        fs::set_permissions(&ca, fs::Permissions::from_mode(0o644))?;
        // The helper the container runs: relay, sign-in, instructions.
        let helper = p.run.join("gbx-sandbox");
        let _ = fs::remove_file(&helper);
        let source = config::sandbox_helper();
        fs::copy(&source, &helper).map_err(|e| format!("{}: {e}", source.display()))?;
        fs::set_permissions(&helper, fs::Permissions::from_mode(0o755))?;
        let _ = fs::remove_file(&p.socket);
        let handle = proxy.listen(&p.socket).await?;
        let log = File::create(&p.log)?;
        let started = match self.launcher.start(&meta, &p, log) {
            Ok(s) => s,
            Err(e) => {
                handle.close();
                return Err(mark(e.into()));
            }
        };
        let _ = fs::write(&p.launcher, json!({ "pid": started.pid, "start": start_time(started.pid) }).to_string());
        let (exited_tx, exited_rx) = watch::channel(false);
        self.with_rt(name, |r| {
            r.proxy = Some(handle);
            r.child = Some(started.pid);
            r.exited = Some(exited_rx);
        });
        let this = self.clone();
        let n = name.to_string();
        let login = meta.login.is_some();
        let launcher_file = p.launcher.clone();
        let log_path = p.log.clone();
        let exited = started.exited;
        tokio::spawn(async move {
            let code = exited.await.ok().flatten();
            let sessions = this.with_rt(&n, |r| {
                if let Some(proxy) = r.proxy.take() {
                    proxy.close();
                }
                let failed = r.status == "starting" || r.status == "failed";
                r.status = if failed { "failed" } else { "stopped" };
                r.child = None;
                r.pid = None;
                if failed && r.error.is_none() {
                    r.error = Some(format!("failed to start; see {}", log_path.display()));
                }
                r.sessions.clone()
            });
            for s in sessions {
                s.kill();
            }
            let _ = fs::remove_file(&launcher_file);
            this.emit(Event::Stopped(n.clone()));
            if !login {
                audit(&this.state, "sandbox-stop", json!({ "sandbox": n, "code": code }));
            }
            this.change(&n);
            let _ = exited_tx.send(true);
        });
        match started.ready.await {
            Ok(Ok(pid)) => {
                self.with_rt(name, |r| {
                    r.pid = Some(pid);
                    r.status = "running";
                });
            }
            result => {
                let message = match result {
                    Ok(Err(m)) => m,
                    _ => "the sandbox did not start".to_string(),
                };
                self.with_rt(name, |r| r.error = Some(message.clone()));
                kill_tree(started.pid).await;
                self.wait_exited(name).await;
                return Err(mark(message.into()));
            }
        }
        if !login {
            audit(&self.state, "sandbox-start", json!({ "sandbox": name, "agent": meta.agent,
                                                        "network": if meta.network { "policy" } else { "none" } }));
        }
        Ok(())
    }

    async fn wait_exited(&self, name: &str) {
        let Some(mut rx) = self.peek_rt(name, |r| r.exited.clone()).flatten() else { return };
        while !*rx.borrow_and_update() {
            if rx.changed().await.is_err() {
                break;
            }
        }
    }

    /// Stop NAME; whether it was running.
    pub async fn stop(&self, name: &str) -> bool {
        if let Some(Some(mut starting)) = self.peek_rt(name, |r| r.starting.clone()) {
            while starting.borrow_and_update().is_none() {
                if starting.changed().await.is_err() {
                    break;
                }
            }
        }
        let Some(Some(child)) = self.peek_rt(name, |r| r.child) else { return false };
        kill_tree(child).await;
        self.wait_exited(name).await;
        true
    }

    pub fn session_environment(&self, meta: &Meta, extra: &[String]) -> Vec<(String, String)> {
        let mut vars: Vec<(String, String)> = Vec::new();
        let mut set = |k: &str, v: &str| {
            if let Some(slot) = vars.iter_mut().find(|(n, _)| n == k) {
                slot.1 = v.to_string();
            } else {
                vars.push((k.to_string(), v.to_string()));
            }
        };
        let profile = fs::read_link(self.paths(&meta.name).profile).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        set("HOME", &config::home_dir());
        set("GUIX_ENVIRONMENT", &profile);
        set("GBX_SANDBOX", &meta.name);
        set("TERM", "xterm-256color");
        set("COLORTERM", "truecolor");
        for v in ["USER", "LOGNAME", "LANG", "LC_ALL", "LANGUAGE"] {
            if let Ok(value) = std::env::var(v) {
                if !value.is_empty() {
                    set(v, &value);
                }
            }
        }
        let lines = session_env(&self.state, meta.login.as_deref().unwrap_or(""), &meta.agent);
        let launcher_env = self.launcher.env(meta, &self.paths(&meta.name));
        for line in lines.iter() {
            if let Some((k, v)) = line.split_once('=').filter(|(k, _)| !k.is_empty()) {
                set(k, v);
            }
        }
        for (k, v) in &launcher_env {
            set(k, v);
        }
        for line in meta.env.iter().chain(extra.iter()) {
            if let Some((k, v)) = line.split_once('=').filter(|(k, _)| !k.is_empty()) {
                set(k, v);
            }
        }
        vars
    }

    /// Start COMMAND (default: the agent with ARGS) in NAME on a new terminal.
    pub async fn session(&self, name: &str, o: SessionOptions) -> Result<Arc<Session>> {
        let meta = self.load(name)?;
        self.start(name).await?;
        let p = self.paths(name);
        let login = meta.login.as_deref().and_then(config::login);
        if meta.agent == "codex" && meta.login.is_none() {
            seed_codex(&self.state, &p.home);
        }
        let command = match (o.command, &o.issue) {
            (Some(c), _) => c,
            (None, Some(issue)) => config::issue_command(&meta.agent, issue)?,
            (None, None) => match login {
                Some(l) if l.helper => vec![HELPER_INSIDE.into(), "signin".into(), l.service.into()],
                Some(l) => config::agent_command(&meta.agent, &l.args.iter().map(|s| s.to_string()).collect::<Vec<_>>())?,
                None => config::agent_command(&meta.agent, &o.args)?,
            },
        };
        let inside = o.workdir.clone().unwrap_or_else(|| self.launcher.workdir(&meta, &p));
        let mut cols = clamp(o.cols.as_ref(), 80);
        let rows = clamp(o.rows.as_ref(), 24);
        let mut log = None;
        if let Some(l) = login {
            let file = p.dir.join("typescript");
            write_atomic(&file, b"", 0o600)?;
            log = Some(file);
            if l.wide {
                cols = 500;
            }
        }
        let agent_name = config::agent(&meta.agent);
        let agent = if meta.project.is_some() && meta.agent != "shell"
            && agent_name.is_some_and(|a| crate::util::basename(&command[0]) == a.command) { meta.agent.clone() } else { String::new() };
        let pid = self.peek_rt(name, |r| r.pid).flatten().unwrap_or(0);
        let argv = self.launcher.session_argv(pid, &inside, &command, &agent);
        let env = self.session_environment(&meta, &o.env);
        let session = Session::spawn(Spec { argv: &argv, env: &env, cols, rows, label: Some(command.join(" ")), log: log.as_deref() })?;
        self.sessions.lock().unwrap().insert(session.id.clone(),
            SessionEntry { name: name.to_string(), session: session.clone(), after: None });
        self.with_rt(name, |r| r.sessions.push(session.clone()));
        if meta.login.is_none() {
            audit(&self.state, "session-start", json!({ "sandbox": name, "session": session.id, "command": session.label }));
        }
        let this = self.clone();
        let s = session.clone();
        let n = name.to_string();
        tokio::spawn(async move {
            let code = s.wait().await;
            this.with_rt(&n, |r| r.sessions.retain(|x| !Arc::ptr_eq(x, &s)));
            if meta.login.is_none() {
                audit(&this.state, "session-end", json!({ "sandbox": n, "session": s.id, "code": code }));
            }
            let after = match this.after_session(&n, &meta).await {
                Ok(v) => v,
                Err(e) => json!({ "error": e.message }),
            };
            if let Some(entry) = this.sessions.lock().unwrap().get_mut(&s.id) {
                entry.after = Some(after);
            }
            this.change(&n);
            tokio::time::sleep(Duration::from_secs(600)).await;
            this.sessions.lock().unwrap().remove(&s.id);
        });
        self.change(name);
        Ok(session)
    }

    /// When a session ends: store a login's credential, or push the clone;
    /// then stop the sandbox if nothing else uses it.
    async fn after_session(&self, name: &str, meta: &Meta) -> Result<Value> {
        let p = self.paths(name);
        let mut after = json!({});
        if let Some(service) = &meta.login {
            after = json!({ "stored": login_token(&self.state, service, &p.dir.join("typescript"), &p.home) });
        } else if self.status(name) == "running" {
            after = self.push(name).await?;
        }
        let idle = self.peek_rt(name, |r| r.sessions.is_empty() && r.holds == 0).unwrap_or(true);
        if idle {
            self.stop(name).await;
            if meta.login.is_some() {
                self.remove_files(LOGIN_NAME);
            }
        }
        Ok(after)
    }

    /// Push the clone's branches to your repository, from inside the sandbox.
    pub async fn push(&self, name: &str) -> Result<Value> {
        let meta = self.load(name)?;
        let pid = self.peek_rt(name, |r| (r.status == "running").then_some(r.pid).flatten()).flatten();
        let (Some(pid), Some(_)) = (pid, &meta.git_dir) else { return Ok(json!({ "pushed": [] })) };
        let inside = self.launcher.workdir(&meta, &self.paths(name));
        let script = vec!["sh".to_string(), "-c".into(), gitremote::PUSH_SCRIPT.into(), "gbx-push".into(), inside.clone(), name.into()];
        let argv = self.launcher.session_argv(pid, &inside, &script, "");
        self.with_rt(name, |r| r.pushes = Some(Vec::new()));
        let env = self.session_environment(&meta, &[]);
        let mut cmd = std::process::Command::new(&argv[0]);
        cmd.args(&argv[1..]).env_clear().envs(env).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped())
            .process_group(0);
        let output = match tokio::process::Command::from(cmd).spawn() {
            Err(e) => e.to_string(),
            Ok(mut child) => {
                let child_pid = child.id().unwrap_or(0) as i32;
                let mut out = child.stdout.take().unwrap();
                let mut err = child.stderr.take().unwrap();
                let collect = async {
                    let mut text = Vec::new();
                    let (mut a, mut b) = (vec![0u8; 4096], vec![0u8; 4096]);
                    let (mut out_done, mut err_done) = (false, false);
                    while !out_done || !err_done {
                        tokio::select! {
                            n = out.read(&mut a), if !out_done => match n { Ok(n) if n > 0 => text.extend_from_slice(&a[..n]), _ => out_done = true },
                            n = err.read(&mut b), if !err_done => match n { Ok(n) if n > 0 => text.extend_from_slice(&b[..n]), _ => err_done = true },
                        }
                    }
                    let _ = child.wait().await;
                    text
                };
                match tokio::time::timeout(Duration::from_secs(120), collect).await {
                    Ok(text) => {
                        let text = String::from_utf8_lossy(&text).into_owned();
                        text.chars().take(8192).collect::<String>().trim().to_string()
                    }
                    Err(_) => {
                        unsafe { libc::kill(-child_pid, libc::SIGKILL) };
                        String::from("gbx: the push timed out")
                    }
                }
            }
        };
        let pushed = self.with_rt(name, |r| r.pushes.take()).unwrap_or_default();
        Ok(json!({ "pushed": pushed, "output": output }))
    }

    /// Called by the git remote after a push.
    pub fn pushed(&self, name: &str, changes: Vec<Value>) {
        self.with_rt(name, |r| {
            if let Some(p) = r.pushes.as_mut() {
                p.extend(changes.iter().cloned());
            }
        });
        audit(&self.state, "push", json!({ "sandbox": name, "changes": changes }));
        self.emit(Event::Push(name.to_string()));
        self.change(name);
    }

    pub fn remove_files(&self, name: &str) {
        let dir = self.paths(name).dir;
        if !dir.exists() {
            return;
        }
        // npm leaves read-only directories behind.
        fn writable(d: &Path) {
            for e in fs::read_dir(d).into_iter().flatten().flatten() {
                if e.file_type().is_ok_and(|t| t.is_dir()) {
                    let p = e.path();
                    let _ = fs::set_permissions(&p, fs::Permissions::from_mode(0o700));
                    writable(&p);
                }
            }
        }
        let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700));
        writable(&dir);
        let _ = fs::remove_dir_all(&dir);
    }

    /// Remove NAME and its clone.  Its branches in your repository stay.
    pub async fn remove(&self, name: &str) -> Result<()> {
        self.load(name)?;
        self.stop(name).await;
        self.remove_files(name);
        self.runtime.lock().unwrap().remove(name);
        audit(&self.state, "rm", json!({ "sandbox": name }));
        self.change(name);
        Ok(())
    }

    /// Remove the sandboxes of PROJECT; false if that is already happening.
    pub async fn remove_project(&self, project: &str) -> Result<bool> {
        if !self.removing_projects.lock().unwrap().insert(project.to_string()) {
            return Ok(false);
        }
        let result: Result<()> = async {
            loop {
                let notified = self.created.notified();
                tokio::pin!(notified);
                notified.as_mut().enable();
                if !self.creating.lock().unwrap().values().any(|p| p == project) {
                    break;
                }
                notified.await;
            }
            for meta in self.saved_sandboxes() {
                if meta.project.as_deref() == Some(project) {
                    self.remove(&meta.name).await?;
                }
            }
            Ok(())
        }.await;
        self.removing_projects.lock().unwrap().remove(project);
        result.map(|_| true)
    }

    /// Give an agent of NAME your feedback: typed into its session if one is
    /// open, else it starts again on the feedback.
    pub async fn send_back(&self, name: &str, text: &str) -> Result<Arc<Session>> {
        let mut meta = self.load(name)?;
        let live = self.peek_rt(name, |r| r.sessions.iter().filter(|s| s.running()).last().cloned()).flatten();
        if meta.merged.is_some() {
            meta.merged = None;
            self.save(&meta)?;
        }
        audit(&self.state, "send-back", json!({ "sandbox": name }));
        if let Some(live) = live {
            live.touch();
            live.write(format!("\x1b[200~{text}\x1b[201~\r").as_bytes());
            self.change(name);
            return Ok(live);
        }
        self.session(name, SessionOptions { issue: Some(format!("Continue the previous issue. Feedback on your work:\n{text}")),
                                            ..Default::default() }).await
    }

    /// How many issues of PROJECT an agent is busy with.
    pub fn working(&self, project: &str) -> usize {
        let mut n = 0;
        for name in self.names() {
            let Ok(meta) = self.load(&name) else { continue };
            if meta.issue.is_none() || meta.project.as_deref() != Some(project) {
                continue;
            }
            let Some((starting, active)) = self.peek_rt(&name, |r| (r.status == "starting", !r.sessions.is_empty())) else { continue };
            if starting || (active && !self.idle(&name)) {
                n += 1;
            }
        }
        n
    }

    /// Whether a session of NAME is running and has been quiet for a while:
    /// the agent has finished its turn and waits for you.
    pub fn idle(&self, name: &str) -> bool {
        let now = now_ms();
        self.peek_rt(name, |r| !r.sessions.is_empty() && r.sessions.iter().all(|s| now.saturating_sub(s.last_output()) >= IDLE_AFTER))
            .unwrap_or(false)
    }

    /// Where an issue stands: working, waiting (for you), review (it has
    /// changes for you), merging, merged, failed or stopped.
    fn issue_state(&self, name: &str, meta: &Meta, branches: &[Value]) -> &'static str {
        let (exists, active, failed, note) = self.peek_rt(name, |r| (true, !r.sessions.is_empty(), r.status == "failed", r.note.is_some()))
            .unwrap_or((false, false, false, false));
        let done = !active || self.idle(name);
        let automatic = meta.delivery.as_deref() == Some("merge");
        let pending = branches.iter().any(|b| b["ahead"].as_u64().unwrap_or(0) > 0 && b["branch"] != "wip");
        if exists && failed {
            return "failed";
        }
        if pending && (automatic || done) {
            return if automatic && !note { "merging" } else { "review" };
        }
        if meta.merged.is_some() && !pending {
            return "merged";
        }
        if active {
            return if done { "waiting" } else { "working" };
        }
        "stopped"
    }

    pub async fn summary(&self, name: &str) -> Result<Value> {
        let meta = self.load(name)?;
        let mut branches = Vec::new();
        let mut base_tip = None;
        if let Some(project) = meta.project.as_deref().filter(|p| Path::new(p).exists()) {
            base_tip = gitremote::base_tip(project, meta.base_branch.as_deref()).await;
            branches = gitremote::branches(project, name, base_tip.as_deref()).await.unwrap_or_default();
        }
        let (error, suggest, sessions, note) = self.peek_rt(name, |r| {
            (r.error.clone(), r.suggest_standard_packages, r.sessions.iter().map(|s| s.summary()).collect::<Vec<_>>(), r.note.clone())
        }).unwrap_or((None, false, Vec::new(), None));
        let mut s = json!({
            "name": name, "label": meta.label.clone().unwrap_or_else(|| name.to_string()), "agent": meta.agent,
            "project": meta.project, "branch": meta.branch, "baseBranch": meta.base_branch, "baseTip": base_tip,
            "created": meta.created,
        });
        let o = s.as_object_mut().unwrap();
        if let Some(id) = &meta.launch_id {
            o.insert("launchId".into(), json!(id));
        }
        o.insert("network".into(), json!(meta.network));
        o.insert("inspect".into(), json!(meta.inspect));
        o.insert("mounts".into(), json!(meta.mounts));
        o.insert("packages".into(), json!(meta.packages));
        o.insert("manifest".into(), json!(user_manifest(&meta)));
        o.insert("status".into(), json!(self.status(name)));
        o.insert("error".into(), json!(error));
        if suggest {
            o.insert("suggestStandardPackages".into(), json!(true));
        }
        o.insert("sessions".into(), json!(sessions));
        if let Some(issue) = &meta.issue {
            o.insert("issue".into(), json!(issue));
            o.insert("delivery".into(), json!(meta.delivery));
            o.insert("state".into(), json!(self.issue_state(name, &meta, &branches)));
            o.insert("note".into(), json!(note));
        }
        o.insert("branches".into(), Value::Array(branches));
        o.insert("loggedIn".into(), json!(logged_in(&self.state, &meta.agent, &meta.env)));
        Ok(s)
    }
}

/// Whether AGENT has credentials (a secret, or one of ENV), or needs a login.
pub fn logged_in(state: &Path, agent: &str, env: &[String]) -> bool {
    let Some(found) = config::LOGINS.iter().find(|l| l.agent == agent) else { return true };
    let secrets = load_secrets(state);
    found.secrets.iter().any(|s| secrets.get(*s).is_some_and(crate::util::truthy))
        || env.iter().any(|e| found.env.iter().any(|v| e.starts_with(&format!("{v}="))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(project: &str) -> Meta {
        serde_json::from_value(json!({ "name": "x", "agent": "claude", "project": project, "autoManifest": true,
                                       "manifest": null, "packages": ["jq"], "login": null })).unwrap()
    }

    #[test]
    fn manifest_uses_your_project_and_the_agent() {
        let project = std::env::temp_dir().join(format!("gbx-manifest-{}", crate::util::random_hex(6)));
        fs::create_dir_all(&project).unwrap();
        let project = project.to_string_lossy().into_owned();
        fs::write(format!("{project}/manifest.scm"), "(specifications->manifest '(\"hello\"))\n").unwrap();
        let m = meta(&project);
        let text = manifest_text(&m).unwrap();
        assert!(text.contains(&format!("(load \"{project}/manifest.scm\")")));
        assert!(text.contains(&format!("(set! %load-path (append %load-path (list \"{project}\")))")));
        assert!(text.contains("(packages->manifest (list claude-code))"));
        assert!(text.contains("\"git\" \"jq\"))"));
        let plain = Meta { auto_manifest: false, agent: "shell".into(), ..m.clone() };
        let text = manifest_text(&plain).unwrap();
        assert!(!text.contains("gbx-agents") && !text.contains("manifest.scm"));
        let bad = Meta { manifest: Some("/tmp/a\nb".into()), ..m };
        assert!(manifest_text(&bad).unwrap_err().message.contains("unsupported file name"));
    }

    #[test]
    fn mounts_are_read_only_and_absolute() {
        let dir = fs::canonicalize(std::env::temp_dir()).unwrap().to_string_lossy().into_owned();
        assert_eq!(parse_mount(&dir).unwrap(), Mount { source: dir.clone(), target: dir.clone() });
        assert_eq!(parse_mount(&format!("{dir}:/data:ro")).unwrap(), Mount { source: dir.clone(), target: "/data".into() });
        assert!(parse_mount(&format!("{dir}:data")).unwrap_err().message.contains("absolute"));
    }

    #[test]
    fn legacy_meta_loads() {
        let m: Meta = serde_json::from_value(json!({ "name": "a", "agent": "claude", "task": "do it", "delivery": "review",
                                                     "custom": 1 })).unwrap();
        assert_eq!(m.issue.as_deref(), Some("do it"));
        let v = serde_json::to_value(&m).unwrap();
        assert_eq!(v["issue"], "do it");
        assert_eq!(v["custom"], 1);
        assert!(m.network);
    }
}
