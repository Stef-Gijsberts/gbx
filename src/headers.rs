// Request headers: secret injection and hop-by-hop filtering.  Headers are
// (name, value) pairs in the order and case they came in.
// SPDX-License-Identifier: MIT

use std::collections::HashSet;

use serde_json::{Map, Value};

use crate::codex;
use crate::services::{placeholder, service};
use crate::util::{base64, base64_decode_lenient};

pub type Headers = Vec<(String, String)>;

/// The headers that carry credentials.  Placeholders anywhere else are left
/// alone, so that a host that echoes a request's headers back cannot reveal
/// a secret.
pub const AUTH_HEADERS: &[&str] = &["authorization", "x-api-key", "x-goog-api-key"];

/// Replace placeholders in the credential headers; also inside Basic
/// credentials.
pub fn inject_secrets(headers: &[(String, String)], secrets: &Map<String, Value>, services: &[String]) -> Headers {
    let replace = |value: &str| -> String {
        services.iter().fold(value.to_string(), |v, s| {
            if service(s).is_some_and(|x| x.structured) {
                codex::substitute(&v, secrets.get(s))
            } else {
                let real = secrets.get(s).map(crate::util::js_string).unwrap_or_default();
                v.replace(&placeholder(s), &real)
            }
        })
    };
    headers.iter().map(|(name, value)| {
        let lower = name.to_lowercase();
        if !AUTH_HEADERS.contains(&lower.as_str()) {
            return (name.clone(), value.clone());
        }
        let mut value = replace(value);
        if lower == "authorization" {
            let mut parts = value.splitn(2, char::is_whitespace);
            let scheme = parts.next().unwrap_or("");
            if scheme.eq_ignore_ascii_case("basic") {
                let rest = &value[scheme.len()..];
                let token = rest.trim_start();
                if !token.is_empty() && !token.chars().any(char::is_whitespace) {
                    let decoded = String::from_utf8_lossy(&base64_decode_lenient(token)).into_owned();
                    let replaced = replace(&decoded);
                    if replaced != decoded {
                        value = format!("{}{}", &value[..value.len() - token.len()], base64(replaced.as_bytes()));
                    }
                }
            }
        }
        (name.clone(), value)
    }).collect()
}

const HOP: &[&str] = &["connection", "keep-alive", "proxy-connection", "proxy-authorization",
                       "proxy-authenticate", "te", "trailer", "upgrade"];

/// The end-to-end headers: hop-by-hop ones, and those named by Connection,
/// are dropped; with KEEP_UPGRADE, Connection and Upgrade stay.
pub fn end_to_end(headers: &[(String, String)], keep_upgrade: bool) -> Headers {
    let mut drop: HashSet<String> = HOP.iter().map(|s| s.to_string()).collect();
    for (name, value) in headers {
        if name.eq_ignore_ascii_case("connection") {
            for t in value.split(',') {
                drop.insert(t.trim().to_lowercase());
            }
        }
    }
    if keep_upgrade {
        drop.remove("connection");
        drop.remove("upgrade");
    }
    headers.iter().filter(|(n, _)| !drop.contains(&n.to_lowercase())).cloned().collect()
}

/// An HTTP/1.1 request head.
pub fn raw_head(method: &str, target: &str, headers: &[(String, String)]) -> String {
    let mut head = format!("{method} {target} HTTP/1.1\r\n");
    for (n, v) in headers {
        head.push_str(&format!("{n}: {v}\r\n"));
    }
    head.push_str("\r\n");
    head
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn h(pairs: &[(&str, &str)]) -> Headers {
        pairs.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
    }

    #[test]
    fn injects_secrets_also_in_basic() {
        let secrets = json!({ "github": "ghp_real", "openai": "sk-real" });
        let secrets = secrets.as_object().unwrap();
        let ph = placeholder("github");
        let basic = format!("Basic {}", base64(format!("user:{ph}").as_bytes()));
        let out = inject_secrets(&h(&[("Authorization", &format!("Bearer {ph}")), ("X-Other", "keep"), ("Authorization", &basic)]),
                                 secrets, &["github".into()]);
        assert_eq!(out[0].1, "Bearer ghp_real");
        assert_eq!(out[1].1, "keep");
        assert_eq!(base64_decode_lenient(&out[2].1[6..]), b"user:ghp_real");
        let echo = inject_secrets(&h(&[("X-Echo", &ph), ("x-api-key", &ph), ("X-Goog-Api-Key", &ph)]), secrets, &["github".into()]);
        assert_eq!(echo, h(&[("X-Echo", &ph), ("x-api-key", "ghp_real"), ("X-Goog-Api-Key", "ghp_real")]));
        let other = placeholder("openai");
        assert_eq!(inject_secrets(&h(&[("Authorization", &other)]), secrets, &["github".into()])[0].1, other);
    }

    #[test]
    fn drops_hop_by_hop() {
        let out = end_to_end(&h(&[("Host", "a"), ("Connection", "x-foo, close"), ("X-Foo", "1"), ("Keep-Alive", "5"), ("A", "b")]), false);
        assert_eq!(out, h(&[("Host", "a"), ("A", "b")]));
        let up = end_to_end(&h(&[("Connection", "Upgrade"), ("Upgrade", "websocket")]), true);
        assert_eq!(up, h(&[("Connection", "Upgrade"), ("Upgrade", "websocket")]));
    }
}
