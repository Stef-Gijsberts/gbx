// Issues: a delivery of 'merge' lands finished work, unless it needs a look.
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { execFileSync } = require('node:child_process');
const { Sandboxes } = require('../lib/sandbox');
const { Delivery } = require('../lib/delivery');
const { tmp, repo, localLauncher, waitFor } = require('./helpers');

async function setup(t, delivery) {
  const state = tmp('gbx-state-');
  fs.writeFileSync(path.join(state, '.policy.json'), JSON.stringify({ default: 'deny-all', rules: [] }));
  const launcher = localLauncher();
  const sandboxes = new Sandboxes({ state, launcher });
  const project = repo();
  await launcher.prepare('sb');
  await sandboxes.create({ agent: 'claude', project, name: 'sb', issue: 'add a file', delivery });
  t.after(() => sandboxes.stop('sb'));
  const finish = async (script) => {
    const session = await sandboxes.session('sb', { command: ['sh', '-c', script] });
    await new Promise((resolve) => session.once('exit', resolve));
    await waitFor(() => sandboxes.sessions.get(session.id).after);
  };
  const delivering = new Delivery(sandboxes, state);
  t.after(() => delivering.close());
  return { sandboxes, project, finish, delivering };
}

test('a push merges an automatic issue and stops its open session', async (t) => {
  const { sandboxes, project, delivering } = await setup(t, 'merge');
  assert.equal((await sandboxes.summary('sb')).state, 'stopped');
  const session = await sandboxes.session('sb', { command: ['sh', '-c', [
    'echo hi > new.txt && git add new.txt && git commit -qm "add new.txt" && echo ready',
    'read -r line && git push -q origin && echo published && read -r line',
  ].join(' && ')] });
  await waitFor(() => session.replay().includes('ready'));
  delivering.tick();
  await delivering.queue;
  assert.ok(!fs.existsSync(path.join(project, 'new.txt')));
  session.write('publish\n');
  await waitFor(() => session.replay().includes('published'));
  assert.ok(session.running);
  assert.equal(sandboxes.idle('sb'), false);
  assert.equal((await sandboxes.summary('sb')).state, 'merging');
  delivering.tick();
  await delivering.queue;
  await waitFor(() => !session.running);
  assert.equal(fs.readFileSync(path.join(project, 'new.txt'), 'utf8'), 'hi\n');
  const s = await sandboxes.summary('sb');
  assert.equal(s.state, 'merged');
  assert.equal(s.status, 'stopped');
  assert.equal(s.note, null);
  const reloaded = new Sandboxes({ state: sandboxes.state });
  assert.equal((await reloaded.summary('sb')).state, 'merged');
});

test('a merge issue that changes files that run on your machine waits for review', async (t) => {
  const { sandboxes, project, delivering } = await setup(t, 'merge');
  const session = await sandboxes.session('sb', { command: ['sh', '-c',
    'echo all: > Makefile && git add Makefile && git commit -qm "add build" && git push -q origin && echo published && read -r line'] });
  await waitFor(() => session.replay().includes('published'));
  delivering.tick();
  await delivering.queue;
  assert.ok(session.running);
  assert.ok(!fs.existsSync(path.join(project, 'Makefile')));
  const s = await sandboxes.summary('sb');
  assert.equal(s.state, 'review');
  assert.match(s.note, /run on your machine/);
  // The same work is not tried again.
  await delivering.deliver('sb');
  assert.match((await sandboxes.summary('sb')).note, /run on your machine/);
});

test('the agent workflow upgrades the existing instructions in place', () => {
  const dir = tmp('gbx-instructions-');
  const file = path.join(dir, 'AGENTS.md');
  const previous = `## gbx review workflow

When you make changes for an issue, always commit them and run git push origin
before you report back. Stage only changes you intend to submit. gbx configures
origin to publish to your sandbox's branches, where gbx picks them up to
merge or review. Push even when the terminal session will stay open.
If the commit or push fails and you cannot fix it, report the failure.
`;
  fs.writeFileSync(file, `${previous}\nUser instructions.\n`);
  const install = () => execFileSync(process.execPath, [path.join(__dirname, '../sandbox/instructions.js'), 'codex'],
                                    { env: { ...process.env, CODEX_HOME: dir } });
  install();
  const updated = fs.readFileSync(file, 'utf8');
  assert.match(updated, /git push origin\nonce, when your work is complete/);
  assert.match(updated, /\n\nUser instructions\.\n$/);
  assert.equal(updated.includes(previous), false);
  install();
  assert.equal(fs.readFileSync(file, 'utf8'), updated);
});

test('a review issue is never merged', async (t) => {
  const { sandboxes, project, finish, delivering } = await setup(t, 'review');
  await finish('echo hi > new.txt && git add -A && git commit -q -m "add new.txt"');
  await delivering.deliver('sb');
  assert.ok(!fs.existsSync(path.join(project, 'new.txt')));
  assert.equal((await sandboxes.summary('sb')).state, 'review');
});

test('agents that cannot take an issue refuse one', async () => {
  const sandboxes = new Sandboxes({ state: tmp('gbx-state-'), launcher: localLauncher() });
  await assert.rejects(sandboxes.create({ agent: 'shell', project: repo(), issue: 'x' }), /can't be given an issue/);
});

test('accept merges on request, and past files that run on your machine when forced', async (t) => {
  const { sandboxes, project, delivering } = await setup(t, 'review');
  const session = await sandboxes.session('sb', { command: ['sh', '-c',
    'echo all: > Makefile && git add Makefile && git commit -qm "add build" && git push -q origin && echo published && read -r line'] });
  await waitFor(() => session.replay().includes('published'));
  const held = await delivering.land('sb');
  assert.deepEqual([held.ok, held.host], [false, ['Makefile']]);
  assert.ok(!fs.existsSync(path.join(project, 'Makefile')));
  assert.ok(session.running);
  assert.ok((await delivering.land('sb', true)).ok);
  assert.ok(fs.existsSync(path.join(project, 'Makefile')));
  const summary = await sandboxes.summary('sb');
  assert.equal(summary.state, 'merged');
  assert.equal(summary.status, 'stopped');
  assert.equal((await delivering.land('sb')).message, 'There is nothing to merge.');
});

test('send back types your feedback into the agent session', async (t) => {
  const { sandboxes } = await setup(t, 'review');
  const session = await sandboxes.session('sb', { command: ['cat'] });
  let out = '';
  session.on('data', (c) => { out += c; });
  await sandboxes.sendBack('sb', 'use tabs');
  await waitFor(() => out.includes('use tabs'));
  session.kill();
});

test('an artifact is served from the sandbox, and nothing outside it', async (t) => {
  const { sandboxes } = await setup(t, 'artifact');
  const { Artifacts } = require('../lib/artifact');
  const artifacts = new Artifacts(sandboxes);
  t.after(() => artifacts.close());
  assert.equal(await artifacts.info('sb'), null);
  const dir = artifacts.dir('sb');
  fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(path.join(dir, 'index.html'), '<h1>done</h1>');
  fs.writeFileSync(path.join(dir, 'app.js'), 'x');
  fs.writeFileSync(path.join(path.dirname(dir), 'secret'), 'secret');
  fs.symlinkSync(path.join(path.dirname(dir), 'secret'), path.join(dir, 'leak'));
  const { url } = await artifacts.info('sb');
  assert.equal(await (await fetch(url)).text(), '<h1>done</h1>');
  const res = await fetch(new URL('app.js', url));
  assert.match(res.headers.get('content-security-policy'), /^sandbox /);
  assert.equal((await fetch(new URL('leak', url))).status, 404);
  assert.equal((await fetch(new URL('../nothing/', url))).status, 404);
  const status = await new Promise((resolve) => require('node:http').get(url, { headers: { host: 'evil.example' } },
    (res) => { res.resume(); resolve(res.statusCode); }));
  assert.equal(status, 403);
});

test('agents pick up the backlog, as many at a time as the project allows', async (t) => {
  const { Backlog } = require('../lib/backlog');
  const { saveProjectSettings, saveSecrets } = require('../lib/store');
  const { sandboxes, project } = await setup(t, 'review');
  saveSecrets(sandboxes.state, { claude: 'x' });
  const started = [];
  const backlog = new Backlog({ sandboxes, state: sandboxes.state, notify() {},
                                start: async (item) => { started.push(item.text); } });
  t.after(() => backlog.close());
  saveProjectSettings(sandboxes.state, { [project]: { delivery: 'artifact', agent: 'claude', parallel: 2, paused: true } });
  const a = backlog.add(project, { text: 'one' });
  assert.equal(a.delivery, 'artifact');          // the project's default
  assert.equal(backlog.add(project, { text: 'two', delivery: 'merge' }).delivery, 'merge');
  await new Promise((r) => setTimeout(r, 100));
  assert.deepEqual(started, []);                 // paused
  saveProjectSettings(sandboxes.state, { [project]: { delivery: 'artifact', agent: 'claude', parallel: 2, paused: false } });
  backlog.kick();
  await waitFor(() => started.length === 2);
  assert.deepEqual(started, ['one', 'two']);
  assert.equal(backlog.list().length, 0);
});
