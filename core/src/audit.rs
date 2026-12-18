// STATE/audit.log: what gbx did, one JSON object per line.
// SPDX-License-Identifier: MIT
//
// Sandboxes starting and stopping, sessions, merges, policy and secret
// changes (never secret values), and logins.  The sandbox cannot write it;
// the UI shows it.

use std::fs;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::util::{mkdir_p, now_iso};

const MAX_SIZE: u64 = 10_000_000;
const KEEP: u32 = 3;

pub fn audit_file(state: &Path) -> PathBuf {
    state.join("audit.log")
}

fn rotate(file: &Path) {
    match fs::metadata(file) {
        Ok(m) if m.len() >= MAX_SIZE => {}
        _ => return,
    }
    let name = file.to_string_lossy();
    for i in (1..KEEP).rev() {
        let _ = fs::rename(format!("{name}.{i}"), format!("{name}.{}", i + 1));
    }
    let _ = fs::rename(file, format!("{name}.1"));
}

/// Record EVENT with FIELDS (an object).  Best effort: never stops gbx.
pub fn audit(state: &Path, event: &str, fields: Value) {
    let file = audit_file(state);
    let mut entry = Map::new();
    entry.insert("time".into(), Value::String(now_iso()));
    entry.insert("event".into(), Value::String(event.into()));
    if let Value::Object(m) = fields {
        entry.extend(m);
    }
    let _ = (|| -> std::io::Result<()> {
        mkdir_p(state, 0o700)?;
        rotate(&file);
        let mut f = fs::OpenOptions::new().append(true).create(true).mode(0o600).open(&file)?;
        f.write_all(format!("{}\n", Value::Object(entry)).as_bytes())
    })();
}
