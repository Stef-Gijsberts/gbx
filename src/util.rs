// Small helpers: time stamps, random ids, files written atomically, JSON.
// SPDX-License-Identifier: MIT

use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;

/// Milliseconds since the epoch.
pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or(Duration::ZERO).as_millis() as u64
}

/// Days since 1970-01-01 to (year, month, day), proleptic Gregorian.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let m = m as i64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// MS since the epoch as JavaScript's Date#toISOString: 2026-01-02T03:04:05.678Z.
pub fn iso_time(ms: u64) -> String {
    let secs = (ms / 1000) as i64;
    let (y, mo, d) = civil_from_days(secs.div_euclid(86_400));
    let rem = secs.rem_euclid(86_400);
    format!("{y:04}-{mo:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z", rem / 3600, rem % 3600 / 60, rem % 60, ms % 1000)
}

pub fn now_iso() -> String {
    iso_time(now_ms())
}

/// Parse an RFC 3339 time (as servers and toISOString write them) to ms
/// since the epoch.
pub fn parse_iso(text: &str) -> Option<u64> {
    let re = regex::Regex::new(
        r"^(\d{4})-(\d{2})-(\d{2})[Tt ](\d{2}):(\d{2}):(\d{2})(?:\.(\d+))?(?:([Zz])|([+-])(\d{2}):?(\d{2}))$",
    )
    .ok()?;
    let c = re.captures(text.trim())?;
    let n = |i: usize| c.get(i).map(|m| m.as_str().parse::<i64>().unwrap_or(0)).unwrap_or(0);
    let days = days_from_civil(n(1), n(2) as u32, n(3) as u32);
    let mut secs = days * 86_400 + n(4) * 3600 + n(5) * 60 + n(6);
    if c.get(9).is_some() {
        let offset = n(10) * 3600 + n(11) * 60;
        secs -= if &c[9] == "+" { offset } else { -offset };
    }
    let frac = c.get(7).map(|m| format!("{:0<3}", &m.as_str()[..m.as_str().len().min(3)])).unwrap_or_default();
    let ms = frac.parse::<i64>().unwrap_or(0);
    u64::try_from(secs * 1000 + ms).ok()
}

pub fn random_bytes(n: usize) -> Vec<u8> {
    let mut buf = vec![0u8; n];
    getrandom::fill(&mut buf).expect("no randomness from the system");
    buf
}

pub fn random_hex(n: usize) -> String {
    random_bytes(n).iter().map(|b| format!("{b:02x}")).collect()
}

/// A random (version 4) UUID.
pub fn uuid() -> String {
    let mut b = random_bytes(16);
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

pub fn base64url(data: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(data)
}

pub fn base64(data: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(data)
}

/// Decode base64 leniently, as Node's Buffer.from(text, 'base64') does.
pub fn base64_decode_lenient(text: &str) -> Vec<u8> {
    use base64::Engine;
    let clean: String = text
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '-' | '_'))
        .map(|c| match c {
            '-' => '+',
            '_' => '/',
            c => c,
        })
        .collect();
    let trimmed = &clean[..clean.len() - clean.len() % 4 + if clean.len() % 4 > 1 { clean.len() % 4 } else { 0 }];
    let mut padded = trimmed.to_string();
    while padded.len() % 4 != 0 {
        padded.push('=');
    }
    base64::engine::general_purpose::STANDARD.decode(padded).unwrap_or_default()
}

/// Write DATA to FILE through a temporary file and a rename, with MODE.
pub fn write_atomic(file: &Path, data: &[u8], mode: u32) -> io::Result<()> {
    let name = file.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let tmp = file.with_file_name(format!("{name}.{}.{}", std::process::id(), random_hex(4)));
    let result = (|| {
        let mut f = fs::OpenOptions::new().write(true).create_new(true).mode(mode).open(&tmp)?;
        f.write_all(data)?;
        f.set_permissions(fs::Permissions::from_mode(mode))?;
        drop(f);
        fs::rename(&tmp, file)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// JSON as JSON.stringify(value, null, 2) writes it, with a newline.
pub fn pretty_json(value: &Value) -> String {
    let mut s = serde_json::to_string_pretty(value).unwrap_or_else(|_| "null".into());
    s.push('\n');
    s
}

/// The JSON in FILE; FALLBACK if there is none.  Unreadable JSON is an error.
pub fn read_json(file: &Path, fallback: Value) -> io::Result<Value> {
    match fs::read_to_string(file) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(fallback),
        Err(e) => Err(e),
    }
}

pub fn mkdir_p(dir: &Path, mode: u32) -> io::Result<()> {
    fs::DirBuilder::new().recursive(true).mode(mode).create(dir)
}

/// Quote S for sh.
pub fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// An executable in PATH, as an absolute file name; NAME itself if it has a
/// slash or is not found.
pub fn which(name: &str) -> String {
    if name.contains('/') {
        return name.to_string();
    }
    let path = std::env::var("PATH").unwrap_or_default();
    for dir in path.split(':') {
        let dir = if dir.is_empty() { "." } else { dir };
        let file = Path::new(dir).join(name);
        if let Ok(meta) = fs::metadata(&file) {
            if meta.is_file() && meta.permissions().mode() & 0o111 != 0 {
                return file.to_string_lossy().into_owned();
            }
        }
    }
    name.to_string()
}

/// Truthiness as in JavaScript, for JSON values.
pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0 && !x.is_nan()),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

/// The string in V, if it is one.
pub fn str_of(v: &Value) -> Option<&str> {
    v.as_str()
}

/// String(v) as JavaScript would write it, for values from request bodies.
pub fn js_string(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::String(s) => s.clone(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::Array(a) => a.iter().map(|x| if x.is_null() { String::new() } else { js_string(x) }).collect::<Vec<_>>().join(","),
        Value::Object(_) => "[object Object]".into(),
    }
}

/// The base name of a path, as path.basename.
pub fn basename(p: &str) -> String {
    let trimmed = p.trim_end_matches('/');
    trimmed.rsplit('/').next().unwrap_or("").to_string()
}

/// The directory of a path, as path.dirname.
pub fn dirname(p: &str) -> String {
    let trimmed = p.trim_end_matches('/');
    match trimmed.rfind('/') {
        Some(0) => "/".into(),
        Some(i) => trimmed[..i].to_string(),
        None => if p.starts_with('/') { "/".into() } else { ".".into() },
    }
}

/// path.resolve for one path: absolute, normalized, without touching the
/// file system.
pub fn resolve_path(p: &str) -> String {
    let base = if p.starts_with('/') {
        String::new()
    } else {
        std::env::current_dir().map(|d| d.to_string_lossy().into_owned()).unwrap_or_else(|_| "/".into())
    };
    let mut parts: Vec<&str> = Vec::new();
    for part in base.split('/').chain(p.split('/')) {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            x => parts.push(x),
        }
    }
    format!("/{}", parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_times() {
        assert_eq!(iso_time(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso_time(1_766_000_000_123), "2025-12-17T19:33:20.123Z");
        assert_eq!(parse_iso("2025-12-17T19:33:20.123Z"), Some(1_766_000_000_123));
        assert_eq!(parse_iso("2025-12-17T20:33:20+01:00"), Some(1_766_000_000_000));
        assert_eq!(parse_iso("nope"), None);
    }

    #[test]
    fn paths() {
        assert_eq!(basename("/a/b/"), "b");
        assert_eq!(dirname("/a/b"), "/a");
        assert_eq!(dirname("/a"), "/");
        assert_eq!(resolve_path("/a/./b/../c"), "/a/c");
        assert_eq!(base64_decode_lenient("dXNlcjpw"), b"user:p");
        assert_eq!(base64_decode_lenient("dXNlcjo"), b"user:");
    }
}
