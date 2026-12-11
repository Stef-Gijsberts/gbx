// Terminals the daemon owns.
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { Session, which } = require('../lib/pty');
const { tmp } = require('./helpers');

const run = (session) => new Promise((resolve) => {
  let out = '';
  session.on('data', (c) => { out += c; });
  session.on('exit', (code) => resolve({ out, code }));
});

test('a session gets its size without PATH, follows resizes, and takes input', async () => {
  // As in the daemon: no PATH from the host.
  const s = new Session({ argv: [which('sh'), '-c', `${which('stty')} size; trap '${which('stty')} size' WINCH; read x; echo "got $x"; exit 3`],
                          env: {}, cols: 101, rows: 33 });
  const done = run(s);
  await new Promise((r) => setTimeout(r, 300));
  assert.equal(await s.resize(120, 40), true);
  assert.match(s.device(), /^\/dev\/pts\/\d+$/);
  s.write('hi\r');
  const { out, code } = await done;
  assert.match(out, /^33 101\r\n/);
  assert.match(out, /40 120/);
  assert.match(out, /got hi/);
  assert.equal(code, 3);
  assert.equal(s.running, false);
});

test('replay keeps the latest output, and a log gets all of it', async () => {
  const log = path.join(tmp(), 'typescript');
  const s = new Session({ argv: [which('sh'), '-c', 'i=0; while [ $i -lt 4000 ]; do echo line$i; i=$((i+1)); done'],
                          env: {}, log });
  await run(s);
  const replay = s.replay().toString();
  assert.ok(replay.length <= 300 * 1024);
  assert.match(replay, /line3999/);
  const all = fs.readFileSync(log, 'utf8');
  assert.match(all, /line0\r\n/);
  assert.equal(fs.statSync(log).mode & 0o777, 0o600);
});
