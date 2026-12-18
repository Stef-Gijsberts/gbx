// Codex's ChatGPT login.  Unlike the other services it is not one token:
// ~/.codex/auth.json holds an id, an access and a refresh token, and Codex
// refreshes them itself.  The host keeps the real ones as the secret
// 'codex'; a sandbox only gets an auth.json of placeholders, and the proxy
// swaps in the real access token in request headers, and the real refresh
// token in the refresh request, whose answer it stores and replaces by
// placeholders.
// SPDX-License-Identifier: MIT

use std::path::Path;
use std::sync::OnceLock;

use regex::Regex;
use serde_json::{json, Map, Value};

use crate::util::{mkdir_p, now_iso};

const SUFFIX: &str = "gbx-placeholder-codex";
pub const REFRESH_PLACEHOLDER: &str = "gbx-placeholder-codex-refresh";
const TOKEN_KEYS: &[&str] = &["id_token", "access_token", "refresh_token"];

/// A placeholder token: the real token's header and claims (not a
/// credential, Codex reads them) with a signature that is none.
fn placeholder_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    // The JavaScript pattern ends with (?![\w-]), which Rust's regex lacks;
    // it is checked by hand in substitute().
    RE.get_or_init(|| {
        Regex::new(r"(?:[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\.gbx-placeholder-codex|gbx-placeholder-codex-token)").unwrap()
    })
}

pub fn is_codex(secret: Option<&Value>) -> bool {
    matches!(secret, Some(Value::Object(m))
        if m.get("access_token").is_some_and(Value::is_string) && m.get("refresh_token").is_some_and(Value::is_string))
}

fn placeholder_token(real: &Value) -> String {
    let parts: Vec<&str> = real.as_str().map(|s| s.split('.').collect()).unwrap_or_default();
    if parts.len() == 3 { format!("{}.{}.{SUFFIX}", parts[0], parts[1]) } else { format!("{SUFFIX}-token") }
}

pub fn placeholders(real: &Map<String, Value>) -> Map<String, Value> {
    let mut out = Map::new();
    for key in TOKEN_KEYS {
        let Some(v) = real.get(*key) else { continue };
        let p = if *key == "refresh_token" { REFRESH_PLACEHOLDER.to_string() } else { placeholder_token(v) };
        out.insert(key.to_string(), Value::String(p));
    }
    out
}

/// The credential in the real auth.json that a login leaves, or None.
pub fn from_auth_file(file: &Path) -> Option<Value> {
    let auth: Value = serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()?;
    let t = auth.get("tokens")?;
    if !t.get("access_token").is_some_and(Value::is_string) || !t.get("refresh_token").is_some_and(Value::is_string) {
        return None;
    }
    let mut out = Map::new();
    for key in ["id_token", "access_token", "refresh_token", "account_id"] {
        if let Some(v) = t.get(key) {
            out.insert(key.into(), v.clone());
        }
    }
    let last = auth.get("last_refresh").filter(|v| crate::util::truthy(v)).cloned().unwrap_or_else(|| Value::String(now_iso()));
    out.insert("last_refresh".into(), last);
    Some(Value::Object(out))
}

fn auth_json(real: &Map<String, Value>) -> String {
    let mut tokens = placeholders(real);
    if let Some(id) = real.get("account_id") {
        tokens.insert("account_id".into(), id.clone());
    }
    let mut auth = json!({ "auth_mode": "chatgpt", "OPENAI_API_KEY": null, "tokens": tokens });
    if let Some(last) = real.get("last_refresh") {
        auth["last_refresh"] = last.clone();
    }
    crate::util::pretty_json(&auth)
}

/// Write the placeholder auth.json into a sandbox's home.
pub fn seed(secret: Option<&Value>, home: &Path) -> bool {
    if !is_codex(secret) {
        return false;
    }
    let real = secret.unwrap().as_object().unwrap();
    let dir = home.join(".codex");
    if mkdir_p(&dir, 0o700).is_err() {
        return false;
    }
    crate::util::write_atomic(&dir.join("auth.json"), auth_json(real).as_bytes(), 0o600).is_ok()
}

/// Replace placeholders in a header value.
pub fn substitute(value: &str, secret: Option<&Value>) -> String {
    if !is_codex(secret) {
        return value.to_string();
    }
    let token = secret.unwrap()["access_token"].as_str().unwrap();
    let mut out = String::new();
    let mut last = 0;
    for m in placeholder_re().find_iter(value) {
        let next = value[m.end()..].chars().next();
        if next.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
            continue;
        }
        out.push_str(&value[last..m.start()]);
        out.push_str(token);
        last = m.end();
    }
    out.push_str(&value[last..]);
    out
}

/// The refresh request: the real refresh token goes in.
pub fn refresh_request(body: &str, secret: &Value) -> String {
    body.replace(REFRESH_PLACEHOLDER, secret["refresh_token"].as_str().unwrap_or(""))
}

/// The answer to a refresh: what to store, and what the sandbox gets.  None
/// if it is not a successful refresh.
pub fn refresh_response(text: &str, secret: &Value) -> Option<(Value, String)> {
    let answer: Value = serde_json::from_str(text).ok()?;
    let answer = answer.as_object()?;
    answer.get("access_token")?.as_str()?;
    let mut next = secret.as_object().cloned().unwrap_or_default();
    next.insert("last_refresh".into(), Value::String(now_iso()));
    for key in TOKEN_KEYS {
        if let Some(Value::String(v)) = answer.get(*key) {
            next.insert(key.to_string(), Value::String(v.clone()));
        }
    }
    let mut body = answer.clone();
    body.extend(placeholders(&next));
    Some((Value::Object(next), Value::Object(body).to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jwt(claims: &str, sig: &str) -> String {
        format!("{}.{}.{sig}", crate::util::base64url(br#"{"alg":"RS256"}"#), crate::util::base64url(claims.as_bytes()))
    }

    fn tmp() -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("gbx-test-{}", crate::util::random_hex(6)));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn login_seed_and_substitution() {
        let home = tmp();
        std::fs::create_dir_all(home.join(".codex")).unwrap();
        let real = json!({ "id_token": jwt(r#"{"email":"a@b.c"}"#, "realsig"), "access_token": jwt(r#"{"exp":1}"#, "realsig"),
                           "refresh_token": "rt_real", "account_id": "acc" });
        std::fs::write(home.join(".codex/auth.json"), json!({ "tokens": real, "last_refresh": "T" }).to_string()).unwrap();
        let secret = crate::services::extract_login("codex", Path::new("/nonexistent"), &home).unwrap();
        assert_eq!(secret["refresh_token"], "rt_real");
        assert_eq!(from_auth_file(&home.join("nothing")), None);

        let target = tmp();
        assert!(seed(Some(&secret), &target));
        let text = std::fs::read_to_string(target.join(".codex/auth.json")).unwrap();
        assert!(!text.contains("realsig") && !text.contains("rt_real"));
        let seeded: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(seeded["tokens"]["account_id"], "acc");
        assert_eq!(seeded["last_refresh"], "T");
        let access = seeded["tokens"]["access_token"].as_str().unwrap();
        assert_eq!(access.split('.').nth(1), secret["access_token"].as_str().unwrap().split('.').nth(1));
        assert!(!seed(None, &tmp()));
        assert_eq!(substitute(&format!("Bearer {access}"), Some(&secret)), format!("Bearer {}", secret["access_token"].as_str().unwrap()));
        assert_eq!(substitute(&format!("{access}-x"), Some(&secret)), format!("{access}-x"));
    }

    #[test]
    fn refresh() {
        let secret = json!({ "id_token": jwt("{\"a\":1}", "s"), "access_token": jwt("{\"b\":1}", "s"), "refresh_token": "rt_old",
                             "account_id": "acc", "last_refresh": "T" });
        let body = json!({ "refresh_token": REFRESH_PLACEHOLDER }).to_string();
        let sent: Value = serde_json::from_str(&refresh_request(&body, &secret)).unwrap();
        assert_eq!(sent["refresh_token"], "rt_old");
        let answer = json!({ "id_token": jwt("{\"a\":2}", "s"), "access_token": jwt("{\"b\":2}", "s"), "refresh_token": "rt_new",
                             "token_type": "Bearer" });
        let (stored, given) = refresh_response(&answer.to_string(), &secret).unwrap();
        assert_eq!(stored["refresh_token"], "rt_new");
        assert_eq!(stored["access_token"], answer["access_token"]);
        assert_eq!(stored["account_id"], "acc");
        let given_json: Value = serde_json::from_str(&given).unwrap();
        assert_eq!(given_json["refresh_token"], REFRESH_PLACEHOLDER);
        assert_eq!(given_json["token_type"], "Bearer");
        assert!(!given.contains("rt_new") && !given.contains(answer["access_token"].as_str().unwrap()));
        assert!(refresh_response("not json", &secret).is_none());
        assert!(refresh_response("{\"error\":\"x\"}", &secret).is_none());
    }
}
