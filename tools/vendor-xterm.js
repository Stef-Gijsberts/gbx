#!/usr/bin/env node
// tools/vendor-xterm.js -- put xterm.js, the terminal of 'gbx ui', in ui/vendor/.
// SPDX-License-Identifier: MIT
//
// The UI never loads code from the internet: the files are committed.  This
// downloads pinned versions from the npm registry, checks each tarball against
// the registry's sha512, and records what it installed in ui/vendor/VERSIONS.
//
// Usage: node tools/vendor-xterm.js
'use strict';
const crypto = require('node:crypto');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { execFileSync } = require('node:child_process');

const PACKAGES = [
  { name: '@xterm/xterm', version: '5.5.0',
    files: { 'lib/xterm.js': 'xterm.js', 'css/xterm.css': 'xterm.css', LICENSE: 'LICENSE.xterm' } },
  { name: '@xterm/addon-fit', version: '0.10.0',
    files: { 'lib/addon-fit.js': 'addon-fit.js', LICENSE: 'LICENSE.addon-fit' } },
];

const VENDOR = path.join(__dirname, '..', 'ui', 'vendor');

async function main() {
  fs.mkdirSync(VENDOR, { recursive: true });
  const lines = [];
  for (const p of PACKAGES) {
    const meta = await (await fetch(`https://registry.npmjs.org/${p.name.replace('/', '%2f')}/${p.version}`)).json();
    const { tarball, integrity } = meta.dist;
    if (!integrity || !integrity.startsWith('sha512-')) throw new Error(`${p.name}: no sha512 in the registry`);
    const data = Buffer.from(await (await fetch(tarball)).arrayBuffer());
    const got = `sha512-${crypto.createHash('sha512').update(data).digest('base64')}`;
    if (got !== integrity) throw new Error(`${p.name}@${p.version}: checksum mismatch (${got} != ${integrity})`);
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'gbx-vendor-'));
    try {
      fs.writeFileSync(path.join(dir, 'package.tgz'), data);
      execFileSync('tar', ['-xzf', path.join(dir, 'package.tgz'), '-C', dir]);
      for (const [from, to] of Object.entries(p.files)) {
        fs.copyFileSync(path.join(dir, 'package', from), path.join(VENDOR, to));
      }
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
    lines.push(`${p.name}@${p.version} ${meta.license} ${integrity}`);
    console.log(`${p.name}@${p.version}: ok`);
  }
  fs.writeFileSync(path.join(VENDOR, 'VERSIONS'), `${lines.join('\n')}\n`);
}

main().catch((err) => { console.error(`vendor-xterm: ${err.message}`); process.exit(1); });
