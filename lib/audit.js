// lib/audit.js -- STATE/audit.log: what gbx did, one JSON object per line.
// SPDX-License-Identifier: MIT
//
// Sandboxes starting and stopping, sessions, approvals of host-evaluated and
// git files, policy and secret changes (never secret values), and logins.  The
// sandbox cannot write it; the UI shows it.
'use strict';
const fs = require('node:fs');
const path = require('node:path');
const { die } = require('./util');

const MAX_SIZE = 10e6;
const KEEP = 3;

const auditFile = (state) => path.join(state, 'audit.log');

function rotate(file) {
  try { if (fs.statSync(file).size < MAX_SIZE) return; } catch { return; }
  for (let i = KEEP - 1; i >= 1; i--) {
    try { fs.renameSync(`${file}.${i}`, `${file}.${i + 1}`); } catch { /* not there */ }
  }
  try { fs.renameSync(file, `${file}.1`); } catch { /* raced */ }
}

function audit(state, event, fields = {}) {
  const file = auditFile(state);
  try {
    fs.mkdirSync(state, { recursive: true });
    rotate(file);
    fs.appendFileSync(file, JSON.stringify({ time: new Date().toISOString(), event, ...fields }) + '\n',
                      { mode: 0o600 });
  } catch { /* best effort: never stop gbx */ }
}

// 'audit add EVENT KEY=VALUE...', for gbx itself.
function auditAdd(state, args) {
  if (!args[0]) die('usage: audit add EVENT [KEY=VALUE...]');
  const fields = {};
  for (const a of args.slice(1)) {
    const i = a.indexOf('=');
    if (i <= 0) die(`bad field: ${a}`);
    fields[a.slice(0, i)] = a.slice(i + 1);
  }
  audit(state, args[0], fields);
  return 0;
}

module.exports = { audit, auditAdd, auditFile };
