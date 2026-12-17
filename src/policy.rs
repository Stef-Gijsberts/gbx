// Network policy: addresses, resources, rules and the decision.
// SPDX-License-Identifier: MIT

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::OnceLock;

use regex::Regex;
use serde_json::Value;

use crate::services;

/// 4 or 6 if TEXT is an IP address (IPv6 may have a zone), else 0, as
/// Node's net.isIP.
pub fn is_ip(text: &str) -> u8 {
    if text.parse::<Ipv4Addr>().is_ok() {
        return 4;
    }
    let v6 = text.split('%').next().unwrap_or("");
    if v6.parse::<Ipv6Addr>().is_ok() && (text == v6 || text.len() > v6.len() + 1) {
        return 6;
    }
    0
}

/// IP address -> 4 or 16 bytes; IPv4-mapped IPv6 becomes IPv4.  None if not
/// an IP.
pub fn ip_bytes(text: &str) -> Option<Vec<u8>> {
    match is_ip(text) {
        4 => Some(text.parse::<Ipv4Addr>().ok()?.octets().to_vec()),
        6 => {
            let addr: Ipv6Addr = text.split('%').next()?.parse().ok()?;
            Some(addr_bytes(&IpAddr::V6(addr)))
        }
        _ => None,
    }
}

pub fn addr_bytes(addr: &IpAddr) -> Vec<u8> {
    match addr {
        IpAddr::V4(a) => a.octets().to_vec(),
        IpAddr::V6(a) => match a.to_ipv4_mapped() {
            Some(v4) => v4.octets().to_vec(),
            None => a.octets().to_vec(),
        },
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cidr {
    pub bytes: Vec<u8>,
    pub prefix: u32,
}

pub fn parse_cidr(text: &str) -> Option<Cidr> {
    let (ip, bits) = match text.split_once('/') {
        Some((ip, bits)) => (ip, Some(bits)),
        None => (text, None),
    };
    let bytes = ip_bytes(ip)?;
    // An IPv4-mapped prefix is an IPv4 one.
    let offset: i64 = if bytes.len() == 4 && is_ip(ip) == 6 { 96 } else { 0 };
    let prefix = match bits {
        None => bytes.len() as i64 * 8,
        Some(b) => {
            if b.is_empty() || !b.bytes().all(|c| c.is_ascii_digit()) {
                return None;
            }
            b.parse::<i64>().ok()? - offset
        }
    };
    if prefix < 0 || prefix > bytes.len() as i64 * 8 {
        return None;
    }
    Some(Cidr { bytes, prefix: prefix as u32 })
}

pub fn in_cidr(cidr: &Cidr, bytes: &[u8]) -> bool {
    if bytes.len() != cidr.bytes.len() {
        return false;
    }
    let mut bit = 0;
    while bit < cidr.prefix {
        let n = (cidr.prefix - bit).min(8);
        let mask = (0xffu16 << (8 - n)) as u8;
        let i = (bit / 8) as usize;
        if bytes[i] & mask != cidr.bytes[i] & mask {
            return false;
        }
        bit += 8;
    }
    true
}

/// Never reachable through '**' or a host name: only a rule naming the IP.
fn private_ranges() -> &'static [Cidr] {
    static PRIVATE: OnceLock<Vec<Cidr>> = OnceLock::new();
    PRIVATE.get_or_init(|| {
        ["0.0.0.0/8", "10.0.0.0/8", "100.64.0.0/10", "127.0.0.0/8", "169.254.0.0/16",
         "172.16.0.0/12", "192.0.0.0/24", "192.168.0.0/16", "198.18.0.0/15",
         "224.0.0.0/4", "240.0.0.0/4", "::/128", "::1/128", "64:ff9b::/96",
         "2002::/16", "fc00::/7", "fe80::/10", "ff00::/8"]
            .iter().map(|c| parse_cidr(c).unwrap()).collect()
    })
}

pub fn is_private(bytes: &[u8]) -> bool {
    private_ranges().iter().any(|c| in_cidr(c, bytes))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    Any,
    Ip(Cidr),
    Host(String),
    Wildcard(String),
}

/// A resource: host, *.host, **, IP or CIDR, with ports (None: any).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resource {
    pub text: String,
    pub ports: Option<Vec<u16>>,
    pub kind: Kind,
}

impl Resource {
    pub fn kind_name(&self) -> &'static str {
        match self.kind {
            Kind::Any => "any",
            Kind::Ip(_) => "ip",
            Kind::Host(_) => "host",
            Kind::Wildcard(_) => "wildcard",
        }
    }
}

fn re(pattern: &'static str, cell: &'static OnceLock<Regex>) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pattern).unwrap())
}

/// host, *.host, **, IP or CIDR, with an optional :PORT or :*.
pub fn parse_resource(text: &str) -> Option<Resource> {
    static BRACKET: OnceLock<Regex> = OnceLock::new();
    static CIDR: OnceLock<Regex> = OnceLock::new();
    static PORT: OnceLock<Regex> = OnceLock::new();
    static NAME: OnceLock<Regex> = OnceLock::new();
    let lower = text.trim().to_lowercase();
    let s = lower.strip_suffix('.').unwrap_or(&lower);
    let (host, port): (String, Option<String>) =
        if let Some(c) = re(r"^\[([^\]]+)\](?::(\d+|\*))?$", &BRACKET).captures(s) {
            (c[1].to_string(), c.get(2).map(|m| m.as_str().to_string()))
        } else if let Some(c) = re(r"^([^/]+/\d+)(?::(\d+|\*))?$", &CIDR).captures(s) {
            (c[1].to_string(), c.get(2).map(|m| m.as_str().to_string()))
        } else if is_ip(s) != 0 {
            (s.to_string(), None)
        } else if let Some(c) = re(r"^(.*):(\d+|\*)$", &PORT).captures(s) {
            (c[1].to_string(), Some(c[2].to_string()))
        } else {
            (s.to_string(), None)
        };
    let ports = match port.as_deref() {
        None => Some(vec![80, 443]),
        Some("*") => None,
        Some(p) => {
            let n: u64 = p.parse().ok()?;
            if !(1..=65535).contains(&n) {
                return None;
            }
            Some(vec![n as u16])
        }
    };
    let r = |kind| Some(Resource { text: text.trim().to_string(), ports: ports.clone(), kind });
    if host == "**" {
        return r(Kind::Any);
    }
    if host.contains('/') || is_ip(&host) != 0 {
        return parse_cidr(&host).and_then(|c| r(Kind::Ip(c)));
    }
    let (wildcard, name) = match host.strip_prefix("*.") {
        Some(rest) => (true, rest.to_string()),
        None => (false, host.clone()),
    };
    if !re(r"^[a-z0-9_]([a-z0-9_-]*[a-z0-9_])?(\.[a-z0-9_]([a-z0-9_-]*[a-z0-9_])?)*$", &NAME).is_match(&name) {
        return None;
    }
    r(if wildcard { Kind::Wildcard(name) } else { Kind::Host(name) })
}

fn port_matches(r: &Resource, port: u16) -> bool {
    r.ports.as_ref().is_none_or(|p| p.contains(&port))
}

/// Whether R matches the host name HOST (not an IP literal).
fn name_matches(r: &Resource, host: &str, port: u16) -> bool {
    if !port_matches(r, port) {
        return false;
    }
    match &r.kind {
        Kind::Any => true,
        Kind::Host(name) => host == name,
        Kind::Wildcard(name) => host.ends_with(&format!(".{name}")),
        Kind::Ip(_) => false,
    }
}

/// Whether R matches the address BYTES.  '**' only covers public addresses.
fn address_matches(r: &Resource, bytes: &[u8], port: u16) -> bool {
    if !port_matches(r, port) {
        return false;
    }
    match &r.kind {
        Kind::Ip(cidr) => in_cidr(cidr, bytes),
        Kind::Any => !is_private(bytes),
        _ => false,
    }
}

#[derive(Debug, Clone)]
pub struct Rule {
    pub action: String,
    pub id: String,
    pub r: Resource,
}

/// The rules for SANDBOX: DENY first (by 'scope'), then the default preset and
/// EXTRA, then the policy's own rules.
pub fn compile_rules(policy: &Value, sandbox: &str, extra: &[String], deny: &[String]) -> Result<Vec<Rule>, String> {
    let default = policy.get("default").and_then(Value::as_str).unwrap_or("");
    let preset = services::preset(default).ok_or_else(|| format!("unknown default policy: {}",
        policy.get("default").map(crate::util::js_string).unwrap_or_else(|| "undefined".into())))?;
    let mut rules = Vec::new();
    for text in deny {
        if let Some(r) = parse_resource(text) {
            rules.push(Rule { action: "deny".into(), id: "scope".into(), r });
        }
    }
    for text in preset.iter().chain(extra.iter()) {
        if let Some(r) = parse_resource(text) {
            rules.push(Rule { action: "allow".into(), id: format!("preset:{default}"), r });
        }
    }
    for rule in policy.get("rules").and_then(Value::as_array).into_iter().flatten() {
        let sb = rule.get("sandbox").filter(|v| crate::util::truthy(v)).map(crate::util::js_string);
        if sb.is_some_and(|s| s != sandbox) {
            continue;
        }
        let Some(r) = parse_resource(&rule.get("resource").map(crate::util::js_string).unwrap_or_default()) else { continue };
        rules.push(Rule {
            action: rule.get("action").map(crate::util::js_string).unwrap_or_default(),
            id: rule.get("id").map(crate::util::js_string).unwrap_or_default(),
            r,
        });
    }
    Ok(rules)
}

/// Rules for a login session: its service's login hosts, nothing else.
pub fn login_rules(service: &str) -> Vec<Rule> {
    services::login_hosts(service).iter()
        .filter_map(|text| parse_resource(text))
        .map(|r| Rule { action: "allow".into(), id: format!("login:{service}"), r })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decision {
    pub allow: bool,
    pub reason: String,
    /// The address to connect to, when allowed.
    pub address: Option<IpAddr>,
}

impl Decision {
    pub fn deny(reason: impl Into<String>) -> Self {
        Decision { allow: false, reason: reason.into(), address: None }
    }
}

async fn lookup_all(host: &str) -> Vec<IpAddr> {
    let mut out: Vec<IpAddr> = Vec::new();
    if let Ok(addrs) = tokio::net::lookup_host((host, 0)).await {
        for a in addrs {
            if !out.contains(&a.ip()) {
                out.push(a.ip());
            }
        }
    }
    out
}

/// Decide on a connection to HOST:PORT.  Names are checked before they are
/// resolved, so denied names never reach DNS; the address is then checked
/// again, and is the one the proxy connects to (no DNS rebinding).
pub async fn decide(rules: &[Rule], host: &str, port: u16) -> Decision {
    let host = host.to_lowercase();
    let host = host.strip_suffix('.').unwrap_or(&host).to_string();
    let literal = is_ip(&host) != 0;
    if !literal {
        if let Some(deny) = rules.iter().find(|x| x.action == "deny" && name_matches(&x.r, &host, port)) {
            return Decision::deny(format!("denied by {}", deny.id));
        }
        if !rules.iter().any(|x| x.action == "allow" && name_matches(&x.r, &host, port)) {
            return Decision::deny("not allowed by policy");
        }
    }
    let addresses: Vec<IpAddr> = if literal {
        host.split('%').next().and_then(|h| h.parse().ok()).into_iter().collect()
    } else {
        lookup_all(&host).await
    };
    if addresses.is_empty() {
        return Decision::deny("cannot resolve");
    }
    let mut reason = "not allowed by policy".to_string();
    for address in addresses {
        let bytes = addr_bytes(&address);
        if let Some(deny) = rules.iter().find(|x| x.action == "deny" && address_matches(&x.r, &bytes, port)) {
            return Decision::deny(format!("denied by {}", deny.id));
        }
        let explicit = rules.iter().find(|x| x.action == "allow" && matches!(x.r.kind, Kind::Ip(_))
                                        && address_matches(&x.r, &bytes, port));
        if is_private(&bytes) && explicit.is_none() {
            reason = format!("private address {address}");
            continue;
        }
        let allow = explicit.or_else(|| if literal {
            rules.iter().find(|x| x.action == "allow" && address_matches(&x.r, &bytes, port))
        } else {
            rules.iter().find(|x| x.action == "allow" && name_matches(&x.r, &host, port))
        });
        if let Some(allow) = allow {
            return Decision { allow: true, reason: allow.id.clone(), address: Some(address) };
        }
    }
    Decision::deny(reason)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rules(extra: &[&str], policy: Value) -> Vec<Rule> {
        compile_rules(&policy, "sb", &extra.iter().map(|s| s.to_string()).collect::<Vec<_>>(), &[]).unwrap()
    }

    #[test]
    fn ip_bytes_handles_v4_v6_and_mapped() {
        assert_eq!(ip_bytes("10.1.2.3"), Some(vec![10, 1, 2, 3]));
        assert_eq!(ip_bytes("::ffff:10.1.2.3"), Some(vec![10, 1, 2, 3]));
        assert_eq!(ip_bytes("::1").unwrap().len(), 16);
        assert_eq!(ip_bytes("example.com"), None);
    }

    #[test]
    fn private_addresses() {
        for a in ["127.0.0.1", "10.0.0.1", "192.168.1.1", "169.254.1.1", "100.64.0.1", "::1", "fe80::1", "fd00::1", "::ffff:127.0.0.1"] {
            assert!(is_private(&ip_bytes(a).unwrap()), "{a}");
        }
        for a in ["1.1.1.1", "8.8.8.8", "2606:4700::1111"] {
            assert!(!is_private(&ip_bytes(a).unwrap()), "{a}");
        }
    }

    #[test]
    fn resources() {
        assert_eq!(parse_resource("example.com").unwrap().ports, Some(vec![80, 443]));
        assert_eq!(parse_resource("example.com:*").unwrap().ports, None);
        assert_eq!(parse_resource("example.com:22").unwrap().ports, Some(vec![22]));
        assert_eq!(parse_resource("*.example.com").unwrap().kind_name(), "wildcard");
        assert_eq!(parse_resource("**").unwrap().kind_name(), "any");
        assert_eq!(parse_resource("10.0.0.0/8").unwrap().kind_name(), "ip");
        assert_eq!(parse_resource("[::1]:8080").unwrap().kind_name(), "ip");
        assert_eq!(parse_resource("bad host"), None);
        assert_eq!(parse_resource("example.com:99999"), None);
        assert_eq!(parse_resource("10.0.0.0/99"), None);
    }

    #[tokio::test]
    async fn decisions() {
        let r = rules(&["*.example.org", "api.test:8443"], json!({ "default": "deny-all", "rules": [] }));
        assert!(!decide(&r, "127.0.0.1", 80).await.allow);
        assert_eq!(decide(&r, "nope.invalid", 443).await.reason, "not allowed by policy");
        assert_eq!(decide(&r, "x.example.org", 22).await.reason, "not allowed by policy");

        let all = rules(&[], json!({ "default": "allow-all", "rules": [] }));
        assert!(decide(&all, "1.1.1.1", 443).await.allow);
        let lan = decide(&all, "192.168.1.5", 80).await;
        assert!(!lan.allow);
        assert!(lan.reason.contains("private address"));
        let named = rules(&[], json!({ "default": "allow-all",
            "rules": [{ "id": "a1", "action": "allow", "resource": "192.168.1.0/24", "sandbox": null }] }));
        assert!(decide(&named, "192.168.1.5", 80).await.allow);
        assert!(!decide(&named, "192.168.2.5", 80).await.allow);

        let policy = json!({ "default": "deny-all", "rules": [
            { "id": "d", "action": "deny", "resource": "1.2.3.4", "sandbox": null },
            { "id": "a", "action": "allow", "resource": "1.2.3.0/24", "sandbox": null },
            { "id": "s", "action": "allow", "resource": "8.8.8.8", "sandbox": "other" }] });
        let r = compile_rules(&policy, "sb", &[], &[]).unwrap();
        assert_eq!(decide(&r, "1.2.3.4", 80).await.reason, "denied by d");
        assert!(decide(&r, "1.2.3.9", 80).await.allow);
        assert!(!decide(&r, "8.8.8.8", 80).await.allow);
        assert!(compile_rules(&json!({ "default": "nope" }), "sb", &[], &[]).unwrap_err().contains("unknown default policy"));
    }

    #[test]
    fn login_rules_allow_only_login_hosts() {
        let names = |s| login_rules(s).into_iter().map(|r| match r.r.kind { Kind::Host(n) => n, _ => String::new() }).collect::<Vec<_>>();
        assert_eq!(names("mistral"), vec!["console.mistral.ai"]);
        assert!(names("openai").is_empty());
        let mut codex = names("codex");
        codex.sort();
        assert_eq!(codex, vec!["auth.openai.com", "chatgpt.com"]);
    }
}
