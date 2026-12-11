// End-to-end tests: a real proxy on a Unix socket, a real upstream on loopback.
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const http = require('node:http');
const os = require('node:os');
const path = require('node:path');
const { Proxy } = require('../lib/proxy');


function sandboxState(name, policy) {
  const state = fs.mkdtempSync(path.join(os.tmpdir(), 'gbx-e2e-'));
  fs.mkdirSync(path.join(state, name), { recursive: true });
  fs.writeFileSync(path.join(state, name, 'meta.json'), '{}');
  if (policy) fs.writeFileSync(path.join(state, '.policy.json'), JSON.stringify(policy));
  return state;
}

const listen = (server, ...args) => new Promise((ok) => server.listen(...args, ok));
const get = (socketPath, url) => new Promise((resolve, reject) => {
  http.get({ socketPath, path: url, headers: { host: new URL(url).host } }, (res) => {
    let body = '';
    res.on('data', (c) => { body += c; });
    res.on('end', () => resolve({ status: res.statusCode, body, headers: res.headers }));
  }).on('error', reject);
});

test('proxy forwards allowed hosts, denies the rest and logs both', async (t) => {
  const upstream = http.createServer((req, res) => res.end(`hello ${req.headers['x-test'] || ''}`));
  await listen(upstream, 0, '127.0.0.1');
  const port = upstream.address().port;

  // Loopback is private: only a rule naming the IP lets it through.
  const state = sandboxState('sb', { default: 'deny-all', rules: [
    { id: 'r1', action: 'allow', resource: `127.0.0.1:${port}`, sandbox: null }] });
  const proxy = new Proxy({ state, name: 'sb', offline: false, inspect: false, login: null,
                            agent: 'shell' });
  const socket = path.join(state, 'proxy.sock');
  await listen(proxy.server, socket);
  t.after(() => { proxy.server.close(); upstream.close(); });

  const ok = await get(socket, `http://127.0.0.1:${port}/x`);
  assert.equal(ok.status, 200);
  assert.equal(ok.body, 'hello ');

  const denied = await get(socket, `http://127.0.0.1:${port + 1}/x`);
  assert.equal(denied.status, 403);
  assert.match(denied.headers['x-gbx-reason'], /private address|not allowed/);

  const named = await get(socket, 'http://example.invalid/');
  assert.equal(named.status, 403);
  assert.match(named.headers['x-gbx-reason'], /allow example.invalid in the gbx UI/);

  const log = fs.readFileSync(path.join(state, 'sb', 'network.log'), 'utf8')
    .trim().split('\n').map(JSON.parse);
  assert.deepEqual(log.map((e) => e.decision), ['allow', 'deny', 'deny']);
});

test('--no-network denies everything', async (t) => {
  const state = sandboxState('sb', { default: 'allow-all', rules: [] });
  const proxy = new Proxy({ state, name: 'sb', offline: true, inspect: false, login: null,
                            agent: 'shell' });
  const socket = path.join(state, 'proxy.sock');
  await listen(proxy.server, socket);
  t.after(() => proxy.server.close());
  const res = await get(socket, 'http://1.1.1.1/');
  assert.equal(res.status, 403);
  assert.match(res.headers['x-gbx-reason'], /network disabled/);
});

test('no rule opens the UI port to a sandbox', async (t) => {
  const upstream = http.createServer((req, res) => res.end('ui'));
  await listen(upstream, 0, '127.0.0.1');
  const port = upstream.address().port;
  const state = sandboxState('sb', { default: 'deny-all', rules: [
    { id: 'r1', action: 'allow', resource: `127.0.0.1:${port}`, sandbox: null }] });
  const proxy = new Proxy({ state, name: 'sb', offline: false, inspect: false, login: null,
                            agent: 'shell', uiPort: port });
  const socket = path.join(state, 'proxy.sock');
  await listen(proxy.server, socket);
  t.after(() => { proxy.server.close(); upstream.close(); });
  const res = await get(socket, `http://127.0.0.1:${port}/`);
  assert.equal(res.status, 403);
  assert.match(res.headers['x-gbx-reason'], /UI is never reachable/);
});

test('git.gbx answers only for sandboxes with a remote', async (t) => {
  const state = sandboxState('sb', { default: 'allow-all', rules: [] });
  const proxy = new Proxy({ state, name: 'sb', offline: true, inspect: false, login: null, agent: 'shell' });
  const socket = path.join(state, 'proxy.sock');
  await listen(proxy.server, socket);
  t.after(() => proxy.server.close());
  const res = await get(socket, 'http://git.gbx/info/refs?service=git-upload-pack');
  assert.equal(res.status, 404);
  assert.match(res.body, /no git remote/);
});

test('the log records the bytes a request sent, and the body arrives whole', async (t) => {
  let received = '';
  const upstream = http.createServer((req, res) => {
    req.on('data', (c) => { received += c; });
    req.on('end', () => res.end('ok'));
  });
  await listen(upstream, 0, '127.0.0.1');
  const port = upstream.address().port;
  const state = sandboxState('sb', { default: 'deny-all', rules: [
    { id: 'r1', action: 'allow', resource: `127.0.0.1:${port}`, sandbox: null }] });
  const proxy = new Proxy({ state, name: 'sb', offline: false, inspect: false, login: null,
                            agent: 'shell' });
  const socket = path.join(state, 'proxy.sock');
  await listen(proxy.server, socket);
  t.after(() => { proxy.server.close(); upstream.close(); });

  const body = 'x'.repeat(100000);
  const status = await new Promise((resolve, reject) => {
    const req = http.request({ socketPath: socket, method: 'POST', path: `http://127.0.0.1:${port}/up`,
                               headers: { host: `127.0.0.1:${port}` } }, (res) => {
      res.resume();
      res.on('end', () => resolve(res.statusCode));
    });
    req.on('error', reject);
    req.end(body);
  });
  assert.equal(status, 200);
  assert.equal(received.length, body.length);
  const entry = JSON.parse(fs.readFileSync(path.join(state, 'sb', 'network.log'), 'utf8').trim());
  assert.equal(entry.sent, body.length);
  assert.equal(entry.method, 'POST');
  assert.equal(entry.secrets, undefined);
});

