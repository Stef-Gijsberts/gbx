// The boundary between your repository and a sandbox: git.
// SPDX-License-Identifier: MIT
//
// A sandbox works in its own clone and never sees your repository's files or
// .git.  Its remote 'origin' is http://git.gbx/, which only the proxy
// answers, by running 'git http-backend' on your repository (see
// remote.rs).  Git's own settings limit what the sandbox can do there:
//
//   - it can fetch your branches and tags, but not other sandboxes' branches;
//   - it can push to gbx/NAME/* and nothing else (receive.hideRefs);
//   - your hooks do not run for its pushes, and what it sends is checked
//     (receive.fsckObjects) and held apart until the push is accepted.
//
// You review and merge its branches like any other.  Git on the host only
// ever runs on your repository, with your settings: nothing the sandbox
// writes is ever run or read as configuration.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Stdio;
use std::sync::OnceLock;

use regex::Regex;
use serde_json::{json, Value};
use tokio::io::AsyncReadExt;

use crate::config::TOOLS;
use crate::util::shell_quote;

pub const PREFIX: &str = "refs/heads/gbx/";
const MAX_OUTPUT: usize = 4 * 1024 * 1024;

pub struct Output {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
    pub truncated: bool,
}

/// Run git with ARGS in CWD (None: here).
pub async fn git(args: &[&str], cwd: Option<&Path>) -> std::io::Result<Output> {
    let mut cmd = tokio::process::Command::new(TOOLS.git);
    cmd.args(args).env("GIT_TERMINAL_PROMPT", "0").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    if let Some(cwd) = cwd {
        cmd.current_dir(cwd);
    }
    let mut child = cmd.spawn()?;
    let mut stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    let read_out = async {
        let mut out = Vec::new();
        let mut buf = vec![0u8; 65536];
        let mut size = 0usize;
        loop {
            let n = stdout.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            size += n;
            if size <= MAX_OUTPUT {
                out.extend_from_slice(&buf[..n]);
            }
        }
        Ok::<_, std::io::Error>((out, size > MAX_OUTPUT))
    };
    let read_err = async {
        let mut err = Vec::new();
        stderr.read_to_end(&mut err).await?;
        Ok::<_, std::io::Error>(err)
    };
    let ((out, truncated), err) = tokio::try_join!(read_out, read_err)?;
    let status = child.wait().await?;
    Ok(Output {
        code: status.code().unwrap_or(128),
        stdout: String::from_utf8_lossy(&out).into_owned(),
        stderr: String::from_utf8_lossy(&err).into_owned(),
        truncated,
    })
}

/// Run git; its output, or an error with what it printed.
pub async fn git_ok(args: &[&str], cwd: Option<&Path>) -> Result<String, String> {
    let r = git(args, cwd).await.map_err(|e| format!("git: {e}"))?;
    if r.code != 0 {
        let err = r.stderr.trim();
        return Err(format!("git {}: {}", args.join(" "), if err.is_empty() { format!("exit {}", r.code) } else { err.to_string() }));
    }
    Ok(r.stdout)
}

fn re(pattern: &'static str, cell: &'static OnceLock<Regex>) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pattern).unwrap())
}

pub fn valid_name(s: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    re(r"^[A-Za-z0-9_][A-Za-z0-9_.-]*$", &RE).is_match(s)
}

pub fn valid_branch(s: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    !s.is_empty() && s.len() < 256 && re(r"^[A-Za-z0-9_][A-Za-z0-9_./-]*$", &RE).is_match(s)
        && !s.contains("..") && !s.contains("//") && !s.ends_with('/') && !s.ends_with(".lock") && !s.ends_with('.')
}

async fn branch_ref(name: &str, branch: &str) -> Result<String, String> {
    let r = format!("{PREFIX}{name}/{branch}");
    let ok = valid_name(name) && !branch.is_empty()
        && git(&["check-ref-format", &r], None).await.map(|o| o.code == 0).unwrap_or(false);
    if ok { Ok(r) } else { Err(format!("bad branch: {branch}")) }
}

async fn checked_out_branch(top: &Path) -> Option<String> {
    let out = git(&["-C", &top.to_string_lossy(), "symbolic-ref", "-q", "HEAD"], None).await.ok()?;
    let b = out.stdout.trim().strip_prefix("refs/heads/").unwrap_or("").to_string();
    (!b.is_empty()).then_some(b)
}

/// The repository PROJECT is in.
#[derive(Debug, Clone)]
pub struct Repo {
    /// Its top directory.
    pub top: String,
    /// The git directory to serve (the common one, also for a worktree).
    pub git_dir: String,
    /// The current branch.
    pub branch: Option<String>,
}

pub async fn repo_info(project: &str) -> Result<Repo, String> {
    let top = git(&["-C", project, "rev-parse", "--show-toplevel"], None).await
        .map(|o| o.stdout.trim().to_string()).unwrap_or_default();
    if top.is_empty() {
        return Err(format!("not in a git repository: {project} (run 'git init' there first)"));
    }
    let git_dir = git_ok(&["-C", &top, "rev-parse", "--path-format=absolute", "--git-common-dir"], None).await?.trim().to_string();
    let branch = checked_out_branch(Path::new(&top)).await;
    Ok(Repo { top, git_dir, branch })
}

pub async fn project_branches(project: &str) -> Result<Value, String> {
    let repo = repo_info(project).await?;
    Ok(json!({ "branches": local_branches(&repo.top).await?, "current": repo.branch }))
}

pub async fn local_branches(top: &str) -> Result<Vec<String>, String> {
    let out = git_ok(&["-C", top, "for-each-ref", "--format=%(refname)", "refs/heads/"], None).await?;
    Ok(out.lines().filter(|r| !r.is_empty() && !r.starts_with(PREFIX))
        .map(|r| r.trim_start_matches("refs/heads/").to_string()).collect())
}

pub async fn base_tip(top: &str, branch: Option<&str>) -> Option<String> {
    let r = match branch {
        Some(b) if !b.is_empty() => format!("refs/heads/{b}"),
        _ => "HEAD".into(),
    };
    let out = git(&["-C", top, "show-ref", "--verify", "--hash", &r], None).await.ok()?;
    let tip = out.stdout.trim().to_string();
    (!tip.is_empty()).then_some(tip)
}

/// Settings for the upload-pack that serves a sandbox: other sandboxes'
/// branches stay hidden.
pub fn upload_hide(name: &str) -> Vec<(String, String)> {
    vec![
        ("uploadpack.hideRefs".into(), PREFIX.into()),
        ("uploadpack.hideRefs".into(), format!("!{PREFIX}{name}/")),
        ("uploadpack.hideRefs".into(), "refs/gbx/".into()),
    ]
}

pub struct Cloned {
    pub branch: Option<String>,
    pub base_branch: Option<String>,
}

/// Clone the repository into WORK at its checked-out commit (or BASE_BRANCH),
/// optionally starting a new BRANCH.  The Git transport copies the objects
/// reachable from visible refs, not the host's index or worktree.
pub async fn clone_for_sandbox(repo: &Repo, work: &Path, name: &str, branch: Option<&str>, base_branch: Option<&str>,
                               remote_url: &str) -> Result<Cloned, String> {
    let top = &repo.top;
    if let Some(base) = base_branch {
        if base_tip(top, Some(base)).await.is_none() || base.starts_with("gbx/") {
            return Err(format!("no such local base branch: {base}"));
        }
    }
    let settings: Vec<String> = upload_hide(name).iter().map(|(k, v)| format!("-c {}", shell_quote(&format!("{k}={v}")))).collect();
    let upload_pack = format!("{} {} upload-pack", shell_quote(TOOLS.git), settings.join(" "));
    let work_s = work.to_string_lossy().into_owned();
    let mut args = vec!["clone".to_string(), "-q".into(), "--no-local".into(), format!("--upload-pack={upload_pack}")];
    if let Some(base) = base_branch {
        args.push(format!("--branch={base}"));
    }
    args.extend(["--".into(), top.clone(), work_s.clone()]);
    git_ok(&args.iter().map(String::as_str).collect::<Vec<_>>(), None).await?;
    if let Some(base) = base_branch {
        if checked_out_branch(work).await.as_deref() != Some(base) {
            return Err(format!("no such local base branch: {base}"));
        }
    }
    if let Some(b) = branch {
        if !valid_branch(b) {
            return Err(format!("bad branch name: {b}"));
        }
        let head = git(&["-C", &work_s, "rev-parse", "-q", "--verify", "HEAD"], None).await.map(|o| o.code == 0).unwrap_or(false);
        git_ok(&["-C", &work_s, "checkout", "-q", if head { "-b" } else { "--orphan" }, b], None).await?;
    }
    let mut config = vec![
        ("remote.origin.url".to_string(), remote_url.to_string()),
        ("remote.origin.push".to_string(), format!("+refs/heads/*:{PREFIX}{name}/*")),
    ];
    // Your name on the agent's commits, as on yours; or one that says gbx.
    for (key, fallback) in [("user.name", "gbx agent"), ("user.email", "agent@gbx.invalid")] {
        let v = git(&["-C", top, "config", key], None).await.map(|o| o.stdout.trim().to_string()).unwrap_or_default();
        config.push((key.into(), if v.is_empty() { fallback.into() } else { v }));
    }
    for (k, v) in &config {
        git_ok(&["-C", &work_s, "config", k, v], None).await?;
    }
    Ok(Cloned {
        branch: branch.map(str::to_string).or(base_branch.map(str::to_string)).or(repo.branch.clone()),
        base_branch: base_branch.map(str::to_string).or(repo.branch.clone()),
    })
}

/// Shell code, run inside the sandbox when a session ends: push every branch
/// to gbx/NAME/*, and uncommitted work, if any, to gbx/NAME/wip.  $1 is the
/// clone.  Runs with the sandbox's git and settings, so it can only push to
/// what the remote allows.
pub const PUSH_SCRIPT: &str = r#"
cd "$1" 2>/dev/null || exit 0
git rev-parse -q --verify HEAD >/dev/null 2>&1 || exit 0
name=$2
git push -q origin "+refs/heads/*:refs/heads/gbx/$name/*" 2>&1 | grep -v '^Everything up-to-date' >&2
if [ -n "$(git status --porcelain 2>/dev/null)" ]; then
  tmp=$(mktemp -d) && index=$tmp/index && cp "$(git rev-parse --git-path index)" "$index" 2>/dev/null
  tree=$(GIT_INDEX_FILE=$index git add -A >/dev/null 2>&1 && GIT_INDEX_FILE=$index git write-tree)
  rm -rf "$tmp"
  [ -n "$tree" ] && commit=$(git commit-tree "$tree" -p HEAD -m "gbx: uncommitted work") &&
    git push -q -f origin "$commit:refs/heads/gbx/$name/wip"
else
  git ls-remote -q --exit-code origin "refs/heads/gbx/$name/wip" >/dev/null 2>&1 &&
    git push -q origin ":refs/heads/gbx/$name/wip"
fi
exit 0"#;

/// The branches of sandbox NAME in GIT_DIR, as BRANCH -> SHA.
pub async fn refs(git_dir: &str, name: &str) -> Result<BTreeMap<String, String>, String> {
    let prefix = format!("{PREFIX}{name}/");
    let out = git(&["--git-dir", git_dir, "for-each-ref", "--format=%(refname) %(objectname)", &prefix], None)
        .await.map_err(|e| e.to_string())?;
    let mut result = BTreeMap::new();
    for line in out.stdout.lines() {
        if let Some((r, sha)) = line.split_once(' ') {
            if let Some(b) = r.strip_prefix(&prefix) {
                result.insert(b.to_string(), sha.to_string());
            }
        }
    }
    Ok(result)
}

/// The branches of sandbox NAME, and their commit counts past TIP.
pub async fn branches(top: &str, name: &str, tip: Option<&str>) -> Result<Vec<Value>, String> {
    let prefix = format!("{PREFIX}{name}/");
    let out = git(&["-C", top, "for-each-ref",
                    "--format=%(refname)%00%(objectname)%00%(committerdate:iso-strict)%00%(subject)", &prefix], None)
        .await.map_err(|e| e.to_string())?;
    let mut list = Vec::new();
    for line in out.stdout.split('\n') {
        let parts: Vec<&str> = line.split('\0').collect();
        if parts[0].is_empty() {
            continue;
        }
        let get = |i: usize| parts.get(i).copied().unwrap_or("");
        let (r, sha) = (get(0), get(1));
        let ahead = match tip {
            Some(tip) => git(&["-C", top, "rev-list", "--count", &format!("{tip}..{sha}")], None).await
                .ok().and_then(|o| o.stdout.trim().parse::<u64>().ok()).unwrap_or(0),
            None => 0,
        };
        list.push(json!({
            "branch": r.strip_prefix(&prefix).unwrap_or(r), "ref": r.strip_prefix("refs/heads/").unwrap_or(r),
            "sha": sha, "date": get(2), "subject": get(3), "ahead": ahead,
        }));
    }
    Ok(list)
}

/// Files that run on your machine when you build, test or open the project.
/// A change to one deserves a closer look before merging.
pub fn runs_on_host(file: &str) -> bool {
    static RES: OnceLock<Vec<Regex>> = OnceLock::new();
    RES.get_or_init(|| [
        r"(^|/)(GNU)?[Mm]akefile$", r"\.mk$", r"(^|/)\.envrc$", r"(^|/)\.env(\..*)?$", r"(^|/)package\.json$",
        r"\.scm$", r"(^|/)\.github/", r"(^|/)\.gitlab-ci\.yml$", r"(^|/)\.vscode/", r"(^|/)\.idea/",
        r"(^|/)(setup\.py|setup\.cfg|pyproject\.toml|conftest\.py|noxfile\.py|tox\.ini)$",
        r"(^|/)build\.rs$", r"(^|/)Cargo\.toml$", r"(^|/)(Gemfile|Rakefile|build\.gradle(\.kts)?|pom\.xml)$",
        r"(^|/)(CMakeLists\.txt|meson\.build|configure(\.ac)?)$", r"(^|/)\.pre-commit-config\.yaml$",
        r"(^|/)\.gitattributes$", r"(^|/)\.gitmodules$", r"(^|/)(flake\.nix|shell\.nix|default\.nix)$",
        r"\.sh$",
    ].iter().map(|p| Regex::new(p).unwrap()).collect()).iter().any(|re| re.is_match(file))
}

/// What merging BRANCH of sandbox NAME into its review base would bring.
/// SHA: check this commit of the branch.
pub async fn diff(top: &str, name: &str, branch: &str, base_branch: Option<&str>, sha: Option<&str>) -> Result<Value, String> {
    static NUMSTAT: OnceLock<Regex> = OnceLock::new();
    let r = branch_ref(name, branch).await?;
    let commit = sha.unwrap_or(&r).to_string();
    let tip = base_tip(top, base_branch).await;
    if let (Some(b), None) = (base_branch.filter(|b| !b.is_empty()), &tip) {
        return Err(format!("base branch {b} no longer exists"));
    }
    let base = match &tip {
        Some(tip) => git(&["-C", top, "merge-base", tip, &commit], None).await.ok()
            .map(|o| o.stdout.trim().to_string()).filter(|s| !s.is_empty()),
        None => None,
    };
    let range: Vec<String> = match &base { Some(b) => vec![b.clone(), commit.clone()], None => vec!["--root".into(), commit.clone()] };
    let mut args = vec!["-C", top, "diff", "--no-ext-diff", "--no-textconv", "--numstat", "-z"];
    args.extend(range.iter().map(String::as_str));
    let numstat = git(&args, None).await.map_err(|e| e.to_string())?;
    let parts: Vec<&str> = numstat.stdout.split('\0').collect();
    let mut files = Vec::new();
    let mut i = 0;
    while i < parts.len() {
        if let Some(m) = re(r"^(\d+|-)\t(\d+|-)\t((?s).*)$", &NUMSTAT).captures(parts[i]) {
            let mut file = m[3].to_string();
            if file.is_empty() {
                file = format!("{} -> {}", parts.get(i + 1).unwrap_or(&""), parts.get(i + 2).unwrap_or(&""));
                i += 2;
            }
            let real = file.split(" -> ").nth(1).unwrap_or(&file).to_string();
            let count = |s: &str| if s == "-" { Value::Null } else { json!(s.parse::<u64>().unwrap_or(0)) };
            files.push(json!({ "file": file, "added": count(&m[1]), "removed": count(&m[2]), "runsOnHost": runs_on_host(&real) }));
        }
        i += 1;
    }
    let span = match &base { Some(b) => format!("{b}..{commit}"), None => commit.clone() };
    let log = git(&["-C", top, "log", "--format=%H%x00%an%x00%cI%x00%s", &span], None).await.map_err(|e| e.to_string())?;
    let commits: Vec<Value> = log.stdout.lines().filter(|l| !l.is_empty()).map(|l| {
        let p: Vec<&str> = l.split('\0').collect();
        let g = |i: usize| p.get(i).copied().unwrap_or("");
        json!({ "sha": g(0), "author": g(1), "date": g(2), "subject": g(3) })
    }).collect();
    let mut args = vec!["-C", top, "diff", "--no-ext-diff", "--no-textconv", "--no-color"];
    args.extend(range.iter().map(String::as_str));
    let patch = git(&args, None).await.map_err(|e| e.to_string())?;
    Ok(json!({
        "branch": branch, "ref": r.strip_prefix("refs/heads/").unwrap_or(&r), "base": base, "files": files,
        "commits": commits, "patch": patch.stdout, "truncated": patch.truncated,
    }))
}

/// The result of a merge: { ok, message }.
pub async fn merge(top: &str, name: &str, branch: &str, base_branch: Option<&str>, sha: Option<&str>) -> Result<Value, String> {
    let r = branch_ref(name, branch).await?;
    let dirty = git_ok(&["-C", top, "status", "--porcelain", "--untracked-files=no"], None).await?;
    if let Some(base) = base_branch.filter(|b| !b.is_empty()) {
        if checked_out_branch(Path::new(top)).await.as_deref() != Some(base) {
            return Ok(json!({ "ok": false, "message": format!("check out {base} in {top} to merge this sandbox branch") }));
        }
    }
    if !dirty.trim().is_empty() {
        return Ok(json!({ "ok": false, "message": "your working tree has uncommitted changes; commit or stash them first" }));
    }
    let short = r.strip_prefix("refs/heads/").unwrap_or(&r);
    let out = git(&["-C", top, "merge", "--no-edit", "-m", &format!("Merge {short}"), sha.unwrap_or(&r)], None)
        .await.map_err(|e| e.to_string())?;
    let text = format!("{}{}", out.stdout, out.stderr).trim().to_string();
    if out.code == 0 {
        return Ok(json!({ "ok": true, "message": text }));
    }
    let aborted = out.code == 1 && git(&["-C", top, "merge", "--abort"], None).await.map(|o| o.code == 0).unwrap_or(false);
    Ok(json!({ "ok": false, "message": format!("merge failed{}:\n{text}", if aborted { " and was undone" } else { "" }) }))
}

pub async fn delete_branch(top: &str, name: &str, branch: &str) -> Result<(), String> {
    let r = branch_ref(name, branch).await?;
    git_ok(&["-C", top, "update-ref", "-d", &r], None).await.map(|_| ())
}

