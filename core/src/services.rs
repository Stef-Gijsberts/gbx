// The services whose secrets gbx injects, the network presets, and which
// agent may use which service.
// SPDX-License-Identifier: MIT

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::OnceLock;

use regex::Regex;
use serde_json::{Map, Value};

use crate::codex;

pub const PROXY_URL: &str = "http://127.0.0.1:3128";

const ANTHROPIC_HOSTS: &[&str] = &["api.anthropic.com", "console.anthropic.com", "claude.ai",
                                   "platform.claude.com", "mcp-proxy.anthropic.com"];

/// How a login leaves its credential behind.  FILE is the session's
/// typescript, HOME the sandbox's home directory.
pub enum Extract {
    /// The last match of a pattern in what the session printed.
    Typescript(&'static str),
    /// Codex's auth.json.
    CodexAuth,
    /// A file in the home directory (gbx-sandbox signin writes it).
    KeyFile(&'static str),
}

pub struct LoginInfo {
    /// Allowed, instead of the policy, while the agent signs in.
    pub hosts: &'static [&'static str],
    pub extract: Extract,
}

pub struct Service {
    pub name: &'static str,
    pub env: &'static [&'static str],
    pub prefix: &'static str,
    /// Codex with a ChatGPT account: the secret is an object (see codex.rs),
    /// not a string, so it has no variable and cannot be set by hand.
    pub structured: bool,
    pub hosts: &'static [&'static str],
    /// Hosts its agents use without its secret.
    pub also: &'static [&'static str],
    pub login: Option<LoginInfo>,
}

/// Secrets the proxy can inject.
pub static SERVICES: &[Service] = &[
    Service { name: "claude", env: &["CLAUDE_CODE_OAUTH_TOKEN"], prefix: "sk-ant-oat01-", structured: false,
              hosts: ANTHROPIC_HOSTS, also: &[],
              login: Some(LoginInfo { hosts: ANTHROPIC_HOSTS, extract: Extract::Typescript(r"sk-ant-oat01-[A-Za-z0-9_-]{40,}") }) },
    Service { name: "anthropic", env: &["ANTHROPIC_API_KEY"], prefix: "sk-ant-api03-", structured: false,
              hosts: ANTHROPIC_HOSTS, also: &[], login: None },
    Service { name: "codex", env: &[], prefix: "", structured: true,
              hosts: &["api.openai.com", "chatgpt.com", "auth.openai.com"], also: &[],
              login: Some(LoginInfo { hosts: &["auth.openai.com", "chatgpt.com"], extract: Extract::CodexAuth }) },
    Service { name: "openai", env: &["OPENAI_API_KEY"], prefix: "sk-", structured: false,
              hosts: &["api.openai.com", "openai.com", "chatgpt.com"], also: &["auth.openai.com"], login: None },
    Service { name: "google", env: &["GEMINI_API_KEY", "GOOGLE_API_KEY"], prefix: "AIza", structured: false,
              hosts: &["generativelanguage.googleapis.com", "oauth2.googleapis.com", "aiplatform.googleapis.com"],
              also: &["cloudcode-pa.googleapis.com"], login: None },
    Service { name: "github", env: &["GH_TOKEN", "GITHUB_TOKEN"], prefix: "ghp_", structured: false,
              hosts: &["api.github.com", "github.com", "raw.githubusercontent.com"], also: &[], login: None },
    Service { name: "groq", env: &["GROQ_API_KEY"], prefix: "gsk_", structured: false, hosts: &["api.groq.com"], also: &[], login: None },
    Service { name: "mistral", env: &["MISTRAL_API_KEY"], prefix: "", structured: false, hosts: &["api.mistral.ai"], also: &[],
              login: Some(LoginInfo { hosts: &["console.mistral.ai"], extract: Extract::KeyFile(".gbx/login-key") }) },
    Service { name: "openrouter", env: &["OPENROUTER_API_KEY"], prefix: "sk-or-v1-", structured: false,
              hosts: &["openrouter.ai"], also: &[], login: None },
    Service { name: "xai", env: &["XAI_API_KEY"], prefix: "xai-", structured: false, hosts: &["api.x.ai"], also: &[], login: None },
];

pub fn service(name: &str) -> Option<&'static Service> {
    SERVICES.iter().find(|s| s.name == name)
}

pub fn placeholder(service: &str) -> String {
    let prefix = self::service(service).map(|s| s.prefix).unwrap_or("");
    format!("{prefix}gbx-placeholder-{service}")
}

/// Telemetry (statsig, sentry) is deliberately left out.
fn balanced() -> Vec<String> {
    let mut hosts: Vec<String> = Vec::new();
    for s in SERVICES {
        for h in s.hosts {
            if !hosts.iter().any(|x| x == h) {
                hosts.push(h.to_string());
            }
        }
    }
    hosts.extend([
        "auth.openai.com", "cloudcode-pa.googleapis.com", "opencode.ai", "models.dev",
        "downloads.claude.ai",
        "registry.npmjs.org", "*.npmjs.org", "registry.yarnpkg.com", "pypi.org",
        "files.pythonhosted.org", "crates.io", "static.crates.io", "index.crates.io",
        "proxy.golang.org", "sum.golang.org", "rubygems.org",
        "github.com", "*.github.com", "*.githubusercontent.com", "gitlab.com", "codeberg.org",
        "git.sr.ht", "github.com:22", "gitlab.com:22", "codeberg.org:22", "git.sr.ht:22",
    ].iter().map(|s| s.to_string()));
    hosts
}

/// Only the model APIs (and the hosts logins to them use): no registries,
/// no git forges.  Agents must come with the sandbox's packages.
fn llm_only() -> Vec<String> {
    let mut hosts: Vec<String> = ANTHROPIC_HOSTS.iter().map(|s| s.to_string()).collect();
    hosts.extend([
        "api.openai.com", "chatgpt.com", "auth.openai.com",
        "generativelanguage.googleapis.com", "oauth2.googleapis.com",
        "cloudcode-pa.googleapis.com", "aiplatform.googleapis.com",
        "api.groq.com", "api.mistral.ai", "openrouter.ai", "api.x.ai",
    ].iter().map(|s| s.to_string()));
    hosts
}

pub const PRESET_NAMES: &[&str] = &["allow-all", "balanced", "llm-only", "deny-all"];

/// The resources a preset allows, or None for an unknown preset.
pub fn preset(name: &str) -> Option<&'static [String]> {
    static PRESETS: OnceLock<Vec<(&'static str, Vec<String>)>> = OnceLock::new();
    let presets = PRESETS.get_or_init(|| vec![
        ("allow-all", vec!["**:*".to_string()]),
        ("balanced", balanced()),
        ("llm-only", llm_only()),
        ("deny-all", vec![]),
    ]);
    presets.iter().find(|(n, _)| *n == name).map(|(_, v)| v.as_slice())
}

/// Hosts allowed while logging in to SERVICE.  A login session is only for
/// that: it gets these hosts and nothing else (not the policy), and no
/// secrets.
pub fn login_hosts(service: &str) -> &'static [&'static str] {
    self::service(service).and_then(|s| s.login.as_ref()).map(|l| l.hosts).unwrap_or(&[])
}

/// What an agent's sessions may use: SERVICES (None: any) and hosts denied
/// whatever the policy says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scope {
    pub services: Option<BTreeSet<String>>,
    pub deny: Vec<String>,
}

const SHARED_SERVICES: &[&str] = &["github"];

fn agent_services(agent: &str) -> Option<&'static [&'static str]> {
    match agent {
        "claude" => Some(&["claude", "anthropic"]),
        "codex" => Some(&["openai", "codex"]),
        "gemini" => Some(&["google"]),
        "mistral-vibe" => Some(&["mistral"]),
        _ => None,
    }
}

/// An agent only gets the secrets and the hosts of its own services, plus
/// the shared ones; the hosts of every other service, and the ones only its
/// own login uses, are denied whatever the policy says.  A shell gets no
/// secrets, but the hosts the policy allows.  Agents not listed (opencode)
/// are not restricted.
pub fn scope_for(agent: &str) -> Scope {
    if agent == "shell" {
        return Scope { services: Some(BTreeSet::new()), deny: vec![] };
    }
    let Some(own) = agent_services(agent) else { return Scope { services: None, deny: vec![] } };
    let mut services: Vec<&str> = own.to_vec();
    for s in SHARED_SERVICES {
        if !services.contains(s) {
            services.push(s);
        }
    }
    let used = |s: &Service| s.hosts.iter().chain(s.also.iter()).copied().collect::<Vec<_>>();
    let keep: BTreeSet<&str> = services.iter().filter_map(|n| service(n)).flat_map(used).collect();
    let mut deny: Vec<String> = Vec::new();
    for s in SERVICES {
        for host in used(s).into_iter().chain(login_hosts(s.name).iter().copied()) {
            if !keep.contains(host) && !deny.iter().any(|d| d == host) {
                deny.push(host.to_string());
            }
        }
    }
    Scope { services: Some(services.iter().map(|s| s.to_string()).collect()), deny }
}

/// Services whose secrets may be sent to HOST.
pub fn services_for(secrets: &Map<String, Value>, host: &str, scope: &Scope) -> Vec<String> {
    SERVICES.iter()
        .filter(|s| secrets.get(s.name).is_some_and(crate::util::truthy) && s.hosts.contains(&host)
                && scope.services.as_ref().is_none_or(|set| set.contains(s.name)))
        .map(|s| s.name.to_string())
        .collect()
}

pub fn strip_ansi(text: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\x1b\[[0-?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)|\x1b[@-_]").unwrap())
        .replace_all(text, "")
        .into_owned()
}

/// The credential a login of SERVICE left behind, or None.
pub fn extract_login(service: &str, typescript: &Path, home: &Path) -> Option<Value> {
    let login = self::service(service)?.login.as_ref()?;
    match &login.extract {
        Extract::Typescript(pattern) => {
            let text = std::fs::read(typescript).ok()?;
            let text = strip_ansi(&String::from_utf8_lossy(&text));
            Regex::new(pattern).ok()?.find_iter(&text).last().map(|m| Value::String(m.as_str().to_string()))
        }
        Extract::CodexAuth => codex::from_auth_file(&home.join(".codex/auth.json")),
        Extract::KeyFile(rel) => {
            let key = std::fs::read_to_string(home.join(rel)).ok()?;
            let key = key.trim();
            (!key.is_empty()).then(|| Value::String(key.to_string()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn scope_keeps_agents_apart() {
        let claude = scope_for("claude");
        let services = claude.services.clone().unwrap();
        assert!(services.contains("anthropic") && services.contains("github"));
        assert!(!services.contains("openai"));
        assert!(claude.deny.iter().any(|h| h == "api.openai.com"));
        assert!(!claude.deny.iter().any(|h| h == "api.anthropic.com"));
        assert!(scope_for("mistral-vibe").deny.iter().any(|h| h == "console.anthropic.com"));
        assert_eq!(scope_for("shell"), Scope { services: Some(BTreeSet::new()), deny: vec![] });
        let secrets = json!({ "anthropic": "x" });
        assert!(services_for(secrets.as_object().unwrap(), "api.anthropic.com", &scope_for("shell")).is_empty());
        assert_eq!(scope_for("opencode"), Scope { services: None, deny: vec![] });
    }

    #[test]
    fn services_for_honors_host_and_scope() {
        let secrets = json!({ "anthropic": "x", "openai": "y" });
        let secrets = secrets.as_object().unwrap();
        let any = Scope { services: None, deny: vec![] };
        assert_eq!(services_for(secrets, "api.anthropic.com", &any), vec!["anthropic"]);
        assert!(services_for(secrets, "api.openai.com", &scope_for("claude")).is_empty());
        assert!(services_for(secrets, "evil.example", &any).is_empty());
        let codex = json!({ "codex": { "access_token": "a", "refresh_token": "r" } });
        assert_eq!(services_for(codex.as_object().unwrap(), "auth.openai.com", &scope_for("codex")), vec!["codex"]);
        assert!(services_for(codex.as_object().unwrap(), "auth.openai.com", &scope_for("claude")).is_empty());
        assert!(scope_for("claude").deny.iter().any(|h| h == "auth.openai.com"));
    }

    #[test]
    fn strips_ansi() {
        assert_eq!(strip_ansi("\x1b[31mred\x1b[0m \x1b]8;;http://x\x07link"), "red link");
    }
}
