// lib/client.js -- talking to gbxd over its Unix socket, starting it if needed.
// SPDX-License-Identifier: MIT
'use strict';
const fs = require('node:fs');
const http = require('node:http');
const path = require('node:path');
const { spawn, execFile } = require('node:child_process');
const { promisify } = require('node:util');
const config = require('./config');

const socketPath = (state) => path.join(state, 'gbxd.sock');

function request(state, method, url, body) {
  return new Promise((resolve, reject) => {
    const data = body === undefined ? null : JSON.stringify(body);
    const req = http.request({ socketPath: socketPath(state), method, path: url,
                               headers: data ? { 'Content-Type': 'application/json',
                                                 'Content-Length': Buffer.byteLength(data) } : {} },
    (res) => {
      let text = '';
      res.setEncoding('utf8');
      res.on('data', (c) => { text += c; });
      res.on('end', () => {
        let json = null;
        try { json = text ? JSON.parse(text) : null; } catch { json = { error: text }; }
        if (res.statusCode >= 400) {
          const err = new Error((json && json.error) || `${method} ${url}: ${res.statusCode}`);
          err.status = res.statusCode;
          err.body = json;
          return reject(err);
        }
        resolve(json);
      });
    });
    req.on('error', reject);
    req.end(data);
  });
}

async function daemonInfo(state) {
  try {
    const info = await request(state, 'GET', '/api/info');
    return new URL(info.ui).port === '0' ? null : info;
  } catch (err) {
    if (['ENOENT', 'ECONNREFUSED', 'ECONNRESET'].includes(err.code)) return null;
    throw err;
  }
}

// Keep startup and replacement serialized across simultaneous CLI invocations.
async function ensureDaemon(state) {
  const info = await daemonInfo(state);
  if (info?.revision === config.DAEMON_REVISION) return info;
  fs.mkdirSync(state, { recursive: true, mode: 0o700 });
  try {
    const { stdout } = await promisify(execFile)(config.TOOLS.flock,
      ['-x', '-o', path.join(state, '.startup.lock'), process.execPath, __filename, state]);
    return JSON.parse(stdout);
  } catch (err) {
    throw new Error(err.stderr?.trim() || 'could not start gbxd');
  }
}

async function startOrReplace(state) {
  const info = await daemonInfo(state);
  if (info?.revision === config.DAEMON_REVISION) return info;
  if (info) {
    let busy = info.busy;
    if (busy === undefined) {
      const sandboxes = await request(state, 'GET', '/api/sandboxes');
      busy = sandboxes.some((s) => !['failed', 'stopped'].includes(s.status)) ||
        fs.existsSync(path.join(state, '.login', 'launcher.json'));
    }
    if (busy) return info;
    try { await request(state, 'POST', '/api/shutdown', { ifIdle: true }); } catch (err) {
      if (err.status === 409) return info;
      throw err;
    }
    for (let i = 0; fs.existsSync(socketPath(state)); i++) {
      if (i === 100) throw new Error('the previous gbxd did not shut down');
      await new Promise((resolve) => setTimeout(resolve, 100));
    }
  }
  const log = fs.openSync(path.join(state, 'gbxd.log'), 'a', 0o600);
  const child = spawn(process.execPath, [path.join(__dirname, 'daemon.js'), '--state', state], {
    detached: true, stdio: ['ignore', log, log], cwd: '/', env: process.env,
  });
  child.unref();
  fs.closeSync(log);
  for (let i = 0; i < 100; i++) {
    await new Promise((r) => setTimeout(r, 100));
    const started = await daemonInfo(state);
    if (started?.revision === config.DAEMON_REVISION) return started;
  }
  throw new Error(`gbxd did not start; see ${path.join(state, 'gbxd.log')}`);
}

if (require.main === module) {
  startOrReplace(process.argv[2]).then((info) => process.stdout.write(JSON.stringify(info)), (err) => {
    process.stderr.write(`${err.message}\n`);
    process.exitCode = 1;
  });
}

module.exports = { request, ensureDaemon, socketPath, VERSION: config.VERSION };
