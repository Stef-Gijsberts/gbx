// gbxd: its API on the Unix socket, the UI's checks, and a whole session
// through the API, with local "containers".
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const http = require('node:http');
const os = require('node:os');
const path = require('node:path');
const { execFile, spawn } = require('node:child_process');
const { promisify } = require('node:util');
const client = require('../lib/client');
const { DAEMON_REVISION } = require('../lib/config');
const { Daemon } = require('../lib/daemon');
const { tmp, git, repo, localLauncher, waitFor } = require('./helpers');

async function start(t) {
  const state = tmp('gbx-state-');
  fs.writeFileSync(path.join(state, '.policy.json'), JSON.stringify({ default: 'deny-all', rules: [] }));
  const launcher = localLauncher();
  const daemon = new Daemon({ state, launcher, uiPort: 0 });
  await daemon.listen();
  t.after(() => daemon.close());
  return { state, daemon, launcher, port: daemon.ui.port, token: daemon.ui.token };
}

test('the CLI opens the requested or current repository in the desktop app', async (t) => {
  const { state, daemon, port } = await start(t);
  const bin = tmp('gbx-bin-');
  const opened = path.join(bin, 'opened');
  const opener = '#!/bin/sh\nprintf "%s\\n" "$1" > "$GBX_TEST_OPENED"\n';
  fs.writeFileSync(path.join(bin, 'gbx-window'), opener, { mode: 0o700 });
  fs.writeFileSync(path.join(bin, 'xdg-open'), opener, { mode: 0o700 });
  const env = { ...process.env, GBX_HOME: state, GBX_TEST_OPENED: opened, PATH: `${bin}:${process.env.PATH}` };
  const run = (args, cwd) => promisify(execFile)(process.execPath, [path.join(__dirname, '../gbx'), ...args], { cwd, env });
  const current = repo();
  const explicit = repo();
  const nested = path.join(explicit, 'a directory');
  fs.mkdirSync(nested);

  const readLink = async () => new URL(await waitFor(() => fs.existsSync(opened) && fs.readFileSync(opened, 'utf8').trim()));
  await run([nested], current);
  const explicitLink = await readLink();
  assert.equal(explicitLink.searchParams.get('project'), explicit);
  assert.equal(fs.readFileSync(opened, 'utf8').trim(), explicitLink.href);
  const redirect = await call('GET', explicitLink.pathname + explicitLink.search, { port });
  assert.equal(redirect.status, 303);
  assert.equal(new URLSearchParams(redirect.headers.location.slice(2)).get('project'), explicit);

  fs.unlinkSync(opened);
  await run([], current);
  const currentLink = await readLink();
  assert.equal(currentLink.searchParams.get('project'), current);
  assert.equal(fs.readFileSync(opened, 'utf8').trim(), currentLink.href);
  const browserLink = new URL((await run(['ui', nested], current)).stdout.trim());
  assert.equal(browserLink.searchParams.get('project'), explicit);
  assert.equal(fs.readFileSync(opened, 'utf8').trim(), browserLink.href);
  const empty = tmp('gbx-no-repo-');
  assert.equal(new URL((await run(['--no-open'], empty)).stdout.trim()).searchParams.get('project'), null);
  assert.equal(fs.readFileSync(opened, 'utf8').trim(), browserLink.href);
  assert.deepEqual(daemon.savedProjects().sort(), [explicit, current].sort());
});

test('concurrent launches replace an outdated idle daemon once', async (t) => {
  const state = tmp('gbx-upgrade-');
  const previous = tmp('gbx-installed-');
  for (const dir of ['lib', 'sandbox']) fs.cpSync(path.join(__dirname, '..', dir), path.join(previous, dir), { recursive: true });
  const old = spawn(process.execPath, [path.join(previous, 'lib/daemon.js'), '--state', state], { stdio: 'ignore' });
  t.after(() => old.kill());
  t.after(async () => { try { await client.request(state, 'POST', '/api/shutdown'); } catch { /* already stopped */ } });
  const started = await waitFor(async () => {
    try { return await client.request(state, 'GET', '/api/info'); } catch { return null; }
  });
  assert.notEqual(started.revision, DAEMON_REVISION);
  const [first, second] = await Promise.all([client.ensureDaemon(state), client.ensureDaemon(state)]);
  assert.equal(first.revision, DAEMON_REVISION);
  assert.notEqual(first.pid, started.pid);
  assert.equal(second.pid, first.pid);
});

// One HTTP request; OPTS: { socketPath } or { port }, headers, body.
function call(method, url, { socketPath, port, headers = {}, body } = {}) {
  return new Promise((resolve, reject) => {
    const data = body === undefined ? null : (typeof body === 'string' ? body : JSON.stringify(body));
    const req = http.request({ socketPath, host: '127.0.0.1', port, method, path: url,
                               headers: { ...(data ? { 'Content-Length': Buffer.byteLength(data) } : {}), ...headers } },
    (res) => {
      let text = '';
      res.on('data', (c) => { text += c; });
      res.on('end', () => {
        let json = null;
        try { json = JSON.parse(text); } catch { /* not JSON */ }
        resolve({ status: res.statusCode, headers: res.headers, text, json });
      });
    });
    req.on('error', reject);
    req.end(data);
  });
}

test('the UI needs the token, its own host and origin, and JSON', async (t) => {
  const { port, token } = await start(t);
  const host = `127.0.0.1:${port}`;
  const web = (method, url, opts = {}) => call(method, url, { port, ...opts, headers: { Host: host, ...opts.headers } });

  assert.equal((await web('GET', '/api/sandboxes')).status, 401);
  assert.equal((await web('GET', '/')).status, 401);
  assert.equal((await web('GET', '/login?token=wrong')).status, 401);
  // DNS rebinding: another name for this address.
  assert.equal((await call('GET', `/login?token=${token}`, { port, headers: { Host: `evil.example:${port}` } })).status, 403);

  const login = await web('GET', `/login?token=${token}`);
  assert.equal(login.status, 303);
  const cookie = login.headers['set-cookie'][0];
  assert.match(cookie, /HttpOnly/);
  assert.match(cookie, /SameSite=Strict/);
  const auth = { Cookie: cookie.split(';')[0] };

  const page = await web('GET', '/', { headers: auth });
  assert.equal(page.status, 200);
  assert.match(page.headers['content-security-policy'], /script-src 'self'/);
  assert.match(page.headers['content-security-policy'], /frame-ancestors 'none'/);
  assert.equal(page.headers['x-content-type-options'], 'nosniff');
  assert.equal((await web('GET', '/api/sandboxes', { headers: auth })).status, 200);

  const change = { preset: 'llm-only' };
  // No Origin, another site's Origin, or a form's content type: refused.
  assert.equal((await web('POST', '/api/policy/default', { headers: { ...auth, 'Content-Type': 'application/json' }, body: change })).status, 403);
  assert.equal((await web('POST', '/api/policy/default', { headers: { ...auth, Origin: 'http://evil.example', 'Content-Type': 'application/json' }, body: change })).status, 403);
  assert.equal((await web('POST', '/api/policy/default', { headers: { ...auth, Origin: `http://${host}`, 'Content-Type': 'text/plain' }, body: change })).status, 415);
  const ok = await web('POST', '/api/policy/default', { headers: { ...auth, Origin: `http://${host}`, 'Content-Type': 'application/json' }, body: change });
  assert.equal(ok.status, 200);

  // Some things only the gbx command may do.
  for (const [method, url] of [['POST', '/api/shutdown']]) {
    const r = await web(method, url, { headers: { ...auth, Origin: `http://${host}`, 'Content-Type': 'application/json' }, body: {} });
    assert.ok([403, 404].includes(r.status), `${url}: ${r.status}`);
  }
  // The UI link is only for the gbx command.
  assert.equal((await web('GET', '/api/info', { headers: auth })).json.ui, null);
});

test('quick launch prefers main, then master, then the current branch', async (t) => {
  const { daemon } = await start(t);
  const project = repo();
  git(project, 'branch', 'master');
  git(project, 'checkout', '-qb', 'release');
  for (const [name, expected] of [['one', 'main'], ['two', 'master'], ['three', 'release']]) {
    const created = await call('POST', '/api/sandboxes', {
      socketPath: daemon.socket, headers: { 'Content-Type': 'application/json' },
      body: { project, agent: 'shell', name, defaultBase: true },
    });
    assert.equal(created.status, 201, created.text);
    assert.equal(created.json.baseBranch, expected);
    assert.equal(git(daemon.sandboxes.paths(name).work, 'branch', '--show-current'), expected);
    if (expected !== 'release') git(project, 'branch', '-D', expected);
  }
});

test('concurrent launches get project-local labels and remain addressable after renaming', async (t) => {
  const { daemon, launcher } = await start(t);
  const project = repo();
  const launchIds = ['13bbd3d8-a8bc-4e31-b732-81bc4f3fcdf2', '8739327a-ee18-467e-b57d-1fa64b99c1e7'];
  const launches = await Promise.all(launchIds.map((launchId) => call('POST', '/api/sandboxes', {
    socketPath: daemon.socket, headers: { 'Content-Type': 'application/json' },
    body: { project, agent: 'shell', defaultBase: true, launchId },
  })));
  assert.deepEqual(launches.map((r) => r.status), [201, 201], launches.map((r) => r.text).join('\n'));
  assert.deepEqual(launches.map((r) => r.json.launchId), launchIds);
  assert.notEqual(launches[0].json.name, launches[1].json.name);
  assert.deepEqual(launches.map((r) => r.json.label).sort(), ['shell-1', 'shell-2']);
  const list = await call('GET', '/api/sandboxes', { socketPath: daemon.socket });
  assert.deepEqual(list.json.map((s) => s.launchId).sort(), [...launchIds].sort());

  const first = launches.find((r) => r.json.label === 'shell-1').json;
  const other = await daemon.sandboxes.create({ project: repo(), agent: 'shell' });
  assert.equal(other.label, 'shell-1');
  const rename = (label) => call('POST', `/api/sandboxes/${first.name}/rename`, {
    socketPath: daemon.socket, headers: { 'Content-Type': 'application/json' }, body: { label },
  });
  assert.equal((await rename('shell-2')).status, 409);
  assert.deepEqual((await rename('Review fixes')).json, { label: 'Review fixes' });
  assert.equal((await call('GET', `/api/sandboxes/${first.name}`, { socketPath: daemon.socket })).json.label, 'Review fixes');
  assert.equal((await daemon.sandboxes.create({ project, agent: 'shell' })).label, 'shell-3');

  const legacy = daemon.sandboxes.load(other.name);
  delete legacy.label;
  delete legacy.originalLabel;
  daemon.sandboxes.save(legacy);
  await daemon.sandboxes.cleanUp();
  assert.equal(daemon.sandboxes.load(other.name).label, 'shell-1');

  await launcher.prepare(first.name);
  const session = await daemon.sandboxes.session(first.name, { command: ['sh', '-c', 'read line'] });
  assert.equal(session.running, true);
  const remove = await call('POST', '/api/projects/remove', {
    socketPath: daemon.socket, headers: { 'Content-Type': 'application/json' },
    body: { path: project, deleteSandboxes: true },
  });
  assert.equal(remove.status, 200, remove.text);
  assert.deepEqual(daemon.sandboxes.names(), [other.name]);
  await waitFor(() => !session.running);
});

test('new sandboxes use the project environment preference and keep the automatic default', async (t) => {
  const { daemon } = await start(t);
  const socketPath = daemon.socket;
  const post = (url, body) => call('POST', url, { socketPath, headers: { 'Content-Type': 'application/json' }, body });
  const project = repo();
  for (const file of ['manifest.scm', 'guix.scm']) fs.writeFileSync(path.join(project, file), ';; test manifest\n');
  await post('/api/projects', { path: project });
  const list = await call('GET', '/api/projects', { socketPath });
  assert.deepEqual(list.json[0].manifests, ['manifest.scm', 'guix.scm']);
  assert.equal(list.json[0].environment, 'automatic');
  const create = (extra = {}) => post('/api/sandboxes', { project, agent: 'shell', defaultBase: true, ...extra });
  assert.equal((await create()).json.manifest, path.join(project, 'manifest.scm'));
  for (const [environment, expected] of [['none', null], ['guix.scm', 'guix.scm'], ['manifest.scm', 'manifest.scm'], ['automatic', 'manifest.scm']]) {
    assert.equal((await post('/api/projects/environment', { path: project, environment })).status, 200);
    const created = await create();
    assert.equal(created.status, 201, created.text);
    assert.equal(created.json.manifest, expected ? path.join(project, expected) : null);
  }
  assert.equal((await create({ autoManifest: false })).json.manifest, null);
  fs.unlinkSync(path.join(project, 'manifest.scm'));
  assert.equal((await create()).json.manifest, path.join(project, 'guix.scm'));
  assert.equal((await post('/api/projects/environment', { path: project, environment: 'manifest.scm' })).status, 400);
});

test('a failed Guix launch suggests standard packages only when an automatic project manifest was used', async (t) => {
  const { daemon, launcher } = await start(t);
  const socketPath = daemon.socket;
  const post = (url, body) => call('POST', url, { socketPath, headers: { 'Content-Type': 'application/json' }, body });
  const project = repo();
  const manifest = path.join(project, 'manifest.scm');
  fs.writeFileSync(manifest, ';; test manifest\n');
  launcher.start = (_meta, paths) => {
    const child = spawn(process.execPath, ['-e', 'process.exitCode = 1'], { stdio: 'ignore' });
    const ready = new Promise((resolve, reject) => {
      child.once('error', reject);
      child.once('exit', (code) => reject(new Error(`guix shell exited (${code}); see ${paths.log}`)));
    });
    return { child, ready };
  };
  for (const [options, expectSuggestion] of [[{}, true], [{ autoManifest: false }, false], [{ manifest }, false]]) {
    const created = await post('/api/sandboxes', { project, agent: 'shell', ...options });
    assert.equal(created.status, 201, created.text);
    const url = `/api/sandboxes/${created.json.name}`;
    const failed = await post(`${url}/sessions`, {});
    assert.equal(failed.status, 500);
    assert.match(failed.json.error, /guix shell exited/);
    assert.equal(!!failed.json.suggestStandardPackages, expectSuggestion);
    const summary = await call('GET', url, { socketPath });
    assert.equal(summary.json.status, 'failed');
    assert.equal(!!summary.json.suggestStandardPackages, expectSuggestion);
  }
});

test('merging the last issue branch in Code marks the issue merged and stops its sandbox', async (t) => {
  const { daemon, launcher } = await start(t);
  const { socket: socketPath, sandboxes } = daemon;
  const project = repo();
  await launcher.prepare('issue');
  await sandboxes.create({ agent: 'claude', project, name: 'issue', issue: 'add two files', delivery: 'code' });
  const session = await sandboxes.session('issue', { command: ['sh', '-c', [
    'git checkout -qb first && touch first.txt && git add first.txt && git commit -qm first',
    'git checkout -qb second main && touch second.txt && git add second.txt && git commit -qm second',
    'git push -q origin && echo published && read -r line',
  ].join(' && ')] });
  await waitFor(() => session.replay().includes('published'));
  const url = '/api/sandboxes/issue';
  const merge = (branch) => call('POST', `${url}/merge`, { socketPath, body: { branch },
    headers: { 'Content-Type': 'application/json' } });

  const first = await merge('first');
  assert.equal(first.status, 200, first.text);
  assert.ok(session.running);
  const pending = (await call('GET', url, { socketPath })).json;
  assert.notEqual(pending.state, 'merged');
  assert.deepEqual(pending.branches.filter((b) => b.ahead > 0).map((b) => b.branch), ['second']);

  const second = await merge('second');
  assert.equal(second.status, 200, second.text);
  const done = (await call('GET', url, { socketPath })).json;
  assert.equal(done.state, 'merged');
  assert.equal(done.status, 'stopped');
});

test('a whole session through the API: create, terminal, push, review, merge', async (t) => {
  const { state, daemon, launcher } = await start(t);
  const socketPath = daemon.socket;
  const unix = (method, url, body) => call(method, url, { socketPath, body,
    headers: body === undefined ? {} : { 'Content-Type': 'application/json' } });
  const project = repo();
  git(project, 'checkout', '-qb', 'release');
  fs.writeFileSync(path.join(project, 'release.txt'), 'release baseline\n');
  git(project, 'add', 'release.txt');
  git(project, 'commit', '-qm', 'release baseline');
  const releaseTip = git(project, 'rev-parse', 'HEAD');
  git(project, 'checkout', '-q', 'main');
  await launcher.prepare('app');

  const bases = await unix('GET', `/api/projects/branches?path=${encodeURIComponent(project)}`);
  assert.deepEqual(bases.json, { current: 'main', branches: ['main', 'release'] });
  const created = await unix('POST', '/api/sandboxes', { agent: 'shell', project, name: 'app', baseBranch: 'release' });
  assert.equal(created.status, 201, created.text);
  assert.equal(created.json.status, 'stopped');
  assert.equal(created.json.baseBranch, 'release');
  assert.equal(git(daemon.sandboxes.paths('app').work, 'rev-parse', 'HEAD'), releaseTip);

  const s = await unix('POST', '/api/sandboxes/app/sessions', {
    command: ['sh', '-c', 'read line; echo "$line" > note.txt; git add note.txt; git commit -q -m "$line"; echo bye'],
    cols: 100, rows: 30,
  });
  assert.equal(s.status, 201, s.text);
  const id = s.json.id;
  assert.equal((await unix('POST', '/api/shutdown', { ifIdle: true })).status, 409);

  assert.equal((await unix('POST', '/api/projects/remove', { path: project })).status, 200);
  assert.deepEqual((await unix('GET', '/api/projects')).json, []);
  assert.equal((await unix('GET', `/api/sessions/${id}`)).json.running, true);
  assert.equal((await unix('POST', '/api/projects', { path: project })).status, 200);
  assert.deepEqual((await unix('GET', '/api/projects')).json.map((p) => [p.path, p.sandboxes]), [[project, 1]]);

  // The UI's view of the terminal: server-sent events of base64 output.
  let output = '';
  const stream = http.get({ socketPath, path: `/api/sessions/${id}/stream` }, (res) => {
    res.setEncoding('utf8');
    res.on('data', (c) => {
      for (const m of c.matchAll(/event: data\ndata: ([A-Za-z0-9+/=]*)\n/g)) output += Buffer.from(m[1], 'base64');
    });
  });
  t.after(() => stream.destroy());
  await waitFor(async () => (await unix('POST', `/api/sessions/${id}/resize`, { cols: 120, rows: 40 })).json.ok);
  assert.equal((await unix('POST', `/api/sessions/${id}/input`, { data: 'fix the bug\r' })).status, 200);

  const done = await waitFor(async () => { const r = await unix('GET', `/api/sessions/${id}`); return r.json.after && r.json; });
  assert.equal(done.code, 0);
  assert.deepEqual(done.after.pushed.map((c) => c.branch), ['release']);
  await waitFor(() => output.includes('bye'));
  assert.match(output, /fix the bug/);

  const list = await unix('GET', '/api/sandboxes');
  assert.equal(list.json[0].status, 'stopped');
  assert.deepEqual(list.json[0].branches.map((b) => [b.branch, b.ahead, b.subject]), [['release', 1, 'fix the bug']]);

  const diff = await unix('GET', '/api/sandboxes/app/diff?branch=release');
  assert.equal(diff.json.base, releaseTip);
  assert.deepEqual(diff.json.files.map((f) => f.file), ['note.txt']);
  const refused = await unix('POST', '/api/sandboxes/app/merge', { branch: 'release' });
  assert.equal(refused.status, 409);
  assert.match(refused.json.message, /check out release/);
  assert.equal(git(project, 'log', '-1', '--format=%s'), 'first');
  git(project, 'checkout', '-q', 'release');
  const merged = await unix('POST', '/api/sandboxes/app/merge', { branch: 'release' });
  assert.equal(merged.status, 200, merged.text);
  assert.equal(fs.readFileSync(path.join(project, 'note.txt'), 'utf8'), 'fix the bug\n');
  assert.equal(git(project, 'log', '-1', '--format=%s'), 'fix the bug');

  const audit = await unix('GET', '/api/audit?sandbox=app');
  assert.deepEqual(audit.json.map((e) => e.event),
                   ['create', 'sandbox-start', 'session-start', 'session-end', 'push', 'sandbox-stop', 'merge']);

  // The network tab: the sandbox's connections (here, only its git remote,
  // which is not a connection out).
  assert.equal((await unix('GET', '/api/network?sandbox=app')).status, 200);

  // The allow button: a rule for this sandbox only.
  const rule = await unix('POST', '/api/policy/rules', { action: 'allow', resource: 'example.org', sandbox: 'app' });
  assert.equal(rule.json[0].sandbox, 'app');
  assert.equal((await unix('POST', '/api/policy/rules', { action: 'allow', resource: 'bad host' })).status, 400);

  assert.equal((await unix('DELETE', '/api/sandboxes/app')).status, 200);
  assert.equal((await unix('GET', '/api/sandboxes/app')).status, 404);
  assert.equal(git(project, 'rev-parse', 'gbx/app/release').length, 40);
  assert.ok(fs.existsSync(path.join(state, 'audit.log')));
});

test('the UI can log in, store and remove secrets, and add projects', async (t) => {
  const { state, daemon, launcher, port, token } = await start(t);
  const host = `127.0.0.1:${port}`;
  const cookie = (await call('GET', `/login?token=${token}`, { port, headers: { Host: host } })).headers['set-cookie'][0].split(';')[0];
  const web = (method, url, body) => call(method, url, { port, body, headers: { Host: host, Cookie: cookie, Origin: `http://${host}`,
                                                                 'Content-Type': 'application/json' } });

  // Secrets: set, listed without their values, removed.
  assert.equal((await web('POST', '/api/secrets', { service: 'groq', value: 'gsk_abc' })).status, 200);
  assert.equal((await web('POST', '/api/secrets', { service: 'groq', value: 'a b' })).status, 400);
  assert.equal((await web('POST', '/api/secrets', { service: 'codex', value: 'x' })).status, 400);
  const list = await web('GET', '/api/secrets');
  assert.equal(list.json.find((x) => x.service === 'groq').set, true);
  assert.ok(!list.text.includes('gsk_abc'));
  assert.equal((await web('POST', '/api/secrets/remove', { service: 'groq' })).status, 200);
  assert.equal((await web('GET', '/api/secrets')).json.find((x) => x.service === 'groq').set, false);

  // Projects: a repository can be added, a plain directory cannot; folders can be browsed.
  const project = repo();
  assert.equal((await web('POST', '/api/projects', { path: tmp('gbx-plain-') })).status, 400);
  assert.equal((await web('POST', '/api/projects', { path: project })).status, 200);
  assert.deepEqual((await web('GET', '/api/projects')).json.map((p) => p.path), [fs.realpathSync(project)]);
  const browse = (await web('GET', `/api/browse?path=${encodeURIComponent(path.dirname(project))}`)).json;
  assert.ok(browse.entries.some((e) => e.name === path.basename(project) && e.repo));
  assert.equal((await web('GET', '/api/browse?path=/nonexistent-gbx')).status, 400);

  // A login runs from the UI, and its terminal is the UI's to read.
  await launcher.prepare('.login');
  const login = await web('POST', '/api/login', { service: 'claude', cols: 100, rows: 20 });
  assert.equal(login.status, 201);
  assert.equal((await web('GET', `/api/sessions/${login.json.id}`)).status, 200);
  daemon.sandboxes.sessions.get(login.json.id).session.kill();
  assert.deepEqual((await web('GET', '/api/sandboxes')).json, []);
});

test('repository discovery lists unregistered Git projects and worktrees under home', async (t) => {
  const { state, daemon, port, token } = await start(t);
  const root = tmp('gbx-discovery-');
  const home = path.join(root, 'home');
  fs.mkdirSync(home);
  t.mock.method(os, 'homedir', () => home);
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const registered = path.join(home, 'registered');
  fs.renameSync(repo(), registered);
  daemon.saveProjects([registered]);
  const nested = path.join(registered, 'nested repo');
  fs.renameSync(repo(), nested);
  const worktree = path.join(home, '.hidden', 'worktree');
  const external = path.join(root, 'external');
  fs.renameSync(repo(), external);
  fs.mkdirSync(path.dirname(worktree));
  git(registered, 'worktree', 'add', '--detach', worktree, 'HEAD');
  fs.mkdirSync(path.join(home, 'plain'));
  fs.symlinkSync(home, path.join(home, 'loop'));
  fs.symlinkSync(state, path.join(home, 'daemon-state'));

  const headers = { Host: `127.0.0.1:${port}`, Cookie: `gbx_token=${token}` };
  assert.equal((await call('GET', '/api/info', { port, headers })).json.home, home);
  const discovered = await call('GET', '/api/repositories', { port, headers });
  assert.equal(discovered.status, 200);
  assert.deepEqual(discovered.json, [
    { path: nested, name: 'nested repo' },
    { path: worktree, name: 'worktree' },
  ]);
  assert.deepEqual(await daemon.findRepositories(root, { destroyed: false }, [home]), [
    { path: external, name: 'external' },
  ]);
});

test('the backlog: add, edit, remove, and the project settings that govern it', async (t) => {
  const { daemon } = await start(t);
  const project = repo();
  fs.writeFileSync(path.join(daemon.state, 'projects.json'), JSON.stringify([project]));
  daemon.backlog.close();
  const web = (method, url, body) => call(method, url, { socketPath: daemon.socket, body, headers: { 'Content-Type': 'application/json' } });
  const settings = { path: project, delivery: 'artifact', agent: 'claude', parallel: 1, paused: true };
  assert.equal((await web('POST', '/api/projects/settings', settings)).status, 200);
  assert.equal((await web('POST', '/api/projects/settings', { ...settings, delivery: 'nope' })).status, 400);
  assert.equal((await web('POST', '/api/projects/settings', { ...settings, parallel: 0 })).status, 400);
  assert.equal((await web('POST', '/api/projects/settings', { ...settings, agent: 'shell' })).status, 400);
  assert.equal((await web('POST', '/api/backlog', { project, text: '  ' })).status, 400);
  const added = (await web('POST', '/api/backlog', { project, text: 'add a page' })).json;
  assert.equal(added.delivery, 'artifact');      // the project's default
  assert.equal((await web('GET', '/api/backlog')).json.length, 1);
  const edited = (await web('POST', `/api/backlog/${added.id}`, { delivery: 'merge' })).json;
  assert.equal(edited.delivery, 'merge');
  assert.equal((await web('DELETE', `/api/backlog/${added.id}`)).status, 200);
  assert.equal((await web('GET', '/api/backlog')).json.length, 0);
});
