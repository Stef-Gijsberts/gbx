// SPDX-License-Identifier: MIT
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { spawnSync } = require('node:child_process');

test('diagnose checks required tools and exits unsuccessfully when they are missing', (t) => {
  const state = fs.mkdtempSync(path.join(os.tmpdir(), 'gbx-cli-'));
  t.after(() => fs.rmSync(state, { recursive: true, force: true }));
  const result = spawnSync(process.execPath, [path.join(__dirname, '..', 'gbx'), 'diagnose'], {
    encoding: 'utf8',
    env: { ...process.env, GBX_HOME: state, PATH: state },
    timeout: 10000,
  });
  assert.ifError(result.error);
  assert.equal(result.status, 1, result.stderr);
  for (const [tool, pkg] of Object.entries({ guix: 'Guix', git: 'git', nsenter: 'util-linux',
                                           script: 'util-linux', stty: 'coreutils', flock: 'util-linux' })) {
    assert.match(result.stdout, new RegExp(`FAIL ${tool} .*install ${pkg}`));
  }
  assert.match(result.stdout, /gbxd not running/);
});
