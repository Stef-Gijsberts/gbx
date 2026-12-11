// lib/util.js -- small helpers shared by the proxy modules.
// SPDX-License-Identifier: MIT
'use strict';

function die(message) {
  process.stderr.write(`gbx: error: ${message}\n`);
  process.exit(1);
}

function table(rows) {
  const widths = rows[0].map((_, i) => Math.max(...rows.map((r) => String(r[i]).length)));
  for (const r of rows) {
    console.log(r.map((c, i) => i === r.length - 1 ? c : String(c).padEnd(widths[i])).join('  '));
  }
}

module.exports = { die, table };
