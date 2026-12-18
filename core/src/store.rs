// The secrets, the policy and the settings, as files in the state directory.
// SPDX-License-Identifier: MIT

use std::io;
use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

use crate::util::{mkdir_p, pretty_json, read_json, write_atomic};

pub fn secrets_file(state: &Path) -> PathBuf { state.join(".secrets.json") }
pub fn policy_file(state: &Path) -> PathBuf { state.join(".policy.json") }
fn project_environments_file(state: &Path) -> PathBuf { state.join("project-environments.json") }
fn project_settings_file(state: &Path) -> PathBuf { state.join("project-settings.json") }
fn backlog_file(state: &Path) -> PathBuf { state.join("backlog.json") }

fn save(state: &Path, file: PathBuf, value: &Value) -> io::Result<()> {
    mkdir_p(state, 0o700)?;
    write_atomic(&file, pretty_json(value).as_bytes(), 0o600)
}

fn object(v: Value) -> Map<String, Value> {
    match v {
        Value::Object(m) => m,
        _ => Map::new(),
    }
}

/// Secrets by service: a string, or (codex) an object.
pub fn load_secrets(state: &Path) -> Map<String, Value> {
    object(read_json(&secrets_file(state), json!({})).unwrap_or(json!({})))
}

pub fn save_secrets(state: &Path, secrets: &Map<String, Value>) -> io::Result<()> {
    save(state, secrets_file(state), &Value::Object(secrets.clone()))
}

/// The policy: { default, rules: [{ id, action, resource, sandbox }] }.
pub fn load_policy(state: &Path) -> io::Result<Value> {
    read_json(&policy_file(state), json!({ "default": "balanced", "rules": [] }))
}

pub fn save_policy(state: &Path, policy: &Value) -> io::Result<()> {
    save(state, policy_file(state), policy)
}

pub fn load_project_environments(state: &Path) -> Map<String, Value> {
    object(read_json(&project_environments_file(state), json!({})).unwrap_or(json!({})))
}

pub fn save_project_environments(state: &Path, envs: &Map<String, Value>) -> io::Result<()> {
    save(state, project_environments_file(state), &Value::Object(envs.clone()))
}

/// Per project: how its issues are reviewed by default, which agent takes
/// them, and how many at once.
pub fn load_project_settings(state: &Path) -> Map<String, Value> {
    object(read_json(&project_settings_file(state), json!({})).unwrap_or(json!({})))
}

pub fn save_project_settings(state: &Path, settings: &Map<String, Value>) -> io::Result<()> {
    save(state, project_settings_file(state), &Value::Object(settings.clone()))
}

/// Issues waiting for an agent.
pub fn load_backlog(state: &Path) -> Vec<Value> {
    match read_json(&backlog_file(state), json!([])) {
        Ok(Value::Array(items)) => items,
        _ => Vec::new(),
    }
}

pub fn save_backlog(state: &Path, items: &[Value]) -> io::Result<()> {
    save(state, backlog_file(state), &Value::Array(items.to_vec()))
}
