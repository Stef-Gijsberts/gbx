// Session environment, policy rules, login tokens.
// SPDX-License-Identifier: MIT

use std::path::Path;

use serde_json::{json, Value};

use crate::audit::audit;
use crate::codex;
use crate::config::HELPER_INSIDE;
use crate::policy::parse_resource;
use crate::services::{placeholder, scope_for, PROXY_URL, SERVICES};
use crate::store::{load_policy, load_secrets, save_policy, save_secrets};
use crate::util::random_hex;

/// Variables every session of a sandbox gets: the proxy, and placeholders for
/// the stored secrets AGENT may use.  LOGIN: a login sandbox, which gets none.
pub fn session_env(state: &Path, login: &str, agent: &str) -> Vec<String> {
    let mut lines = Vec::new();
    for v in ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "http_proxy", "https_proxy", "all_proxy"] {
        lines.push(format!("{v}={PROXY_URL}"));
    }
    lines.push("NO_PROXY=localhost,127.0.0.1,::1".into());
    lines.push("no_proxy=localhost,127.0.0.1,::1".into());
    lines.push("NODE_USE_ENV_PROXY=1".into());
    lines.push(format!("GIT_SSH_COMMAND=ssh -o ProxyCommand='{HELPER_INSIDE} connect %h %p'"));
    if login.is_empty() {
        let scope = scope_for(agent);
        let secrets = load_secrets(state);
        for s in SERVICES {
            if scope.services.as_ref().is_some_and(|set| !set.contains(s.name)) {
                continue;
            }
            if secrets.get(s.name).is_some_and(crate::util::truthy) {
                for v in s.env {
                    lines.push(format!("{v}={}", placeholder(s.name)));
                }
            }
        }
    }
    lines
}

/// Add rules: ACTION ('allow' or 'deny') RESOURCES, for SANDBOX or all
/// (None).  Returns the new rules.
pub fn add_rules(state: &Path, action: &str, resources: &[String], sandbox: Option<&str>) -> Result<Vec<Value>, String> {
    if action != "allow" && action != "deny" {
        return Err(format!("bad action: {action}"));
    }
    for r in resources {
        if parse_resource(r).is_none() {
            return Err(format!("bad resource: {r} (host, *.host, **, IP or CIDR, optional :PORT)"));
        }
    }
    let mut policy = load_policy(state).map_err(|e| e.to_string())?;
    if !policy.is_object() {
        policy = json!({ "default": "balanced", "rules": [] });
    }
    let added: Vec<Value> = resources.iter()
        .map(|resource| json!({ "id": random_hex(4), "action": action, "resource": resource, "sandbox": sandbox }))
        .collect();
    let rules = policy.as_object_mut().unwrap().entry("rules").or_insert_with(|| json!([]));
    if !rules.is_array() {
        *rules = json!([]);
    }
    rules.as_array_mut().unwrap().extend(added.iter().cloned());
    save_policy(state, &policy).map_err(|e| e.to_string())?;
    let mut fields = json!({ "resources": resources });
    if let Some(s) = sandbox {
        fields["sandbox"] = json!(s);
    }
    audit(state, &format!("policy-{action}"), fields);
    Ok(added)
}

/// Store the credential a login of SERVICE left in FILE (its typescript) or
/// HOME.  Whether there was one.
pub fn login_token(state: &Path, service: &str, file: &Path, home: &Path) -> bool {
    let Some(token) = crate::services::extract_login(service, file, home) else { return false };
    let mut secrets = load_secrets(state);
    secrets.insert(service.into(), token);
    if save_secrets(state, &secrets).is_err() {
        return false;
    }
    audit(state, "login", json!({ "service": service }));
    true
}

/// Put the placeholder credentials of Codex in a sandbox's home.  Whether
/// there was such a secret.
pub fn seed_codex(state: &Path, home: &Path) -> bool {
    codex::seed(load_secrets(state).get("codex"), home)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_env_has_proxy_and_only_stored_in_scope_placeholders() {
        let state = std::env::temp_dir().join(format!("gbx-test-{}", random_hex(6)));
        std::fs::create_dir_all(&state).unwrap();
        std::fs::write(state.join(".secrets.json"), r#"{"anthropic":"real-a","openai":"real-o","codex":{"access_token":"a","refresh_token":"r"}}"#).unwrap();
        let env = session_env(&state, "", "claude");
        assert!(env.contains(&"HTTPS_PROXY=http://127.0.0.1:3128".to_string()));
        assert!(env.contains(&format!("ANTHROPIC_API_KEY={}", placeholder("anthropic"))));
        assert!(!env.iter().any(|l| l.starts_with("OPENAI_API_KEY")));
        assert!(!env.iter().any(|l| l.contains("real-")));
        assert!(!session_env(&state, "", "shell").iter().any(|l| l.contains("API_KEY")));
        assert!(!session_env(&state, "claude", "claude").iter().any(|l| l.contains("API_KEY")));
        assert!(!session_env(&state, "", "codex").iter().any(|l| l.contains("codex")));
    }
}
