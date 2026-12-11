// Sandboxes end to end, with local "containers": clone, sessions, the proxy's
// git remote, pushes and what the remote refuses.
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { Sandboxes, manifestText, parseMount } = require('../lib/sandbox');
const gitremote = require('../lib/gitremote');
const { tmp, git, repo, localLauncher, waitFor } = require('./helpers');

async function setup(t, opts = {}) {
  const state = tmp('gbx-state-');
  fs.writeFileSync(path.join(state, '.policy.json'), JSON.stringify({ default: 'deny-all', rules: [] }));
  const launcher = localLauncher();
  const sandboxes = new Sandboxes({ state, launcher });
  const project = repo();
  await launcher.prepare(opts.name || 'sb');
  const meta = await sandboxes.create({ agent: 'shell', project, name: opts.name || 'sb', ...opts });
  t.after(() => sandboxes.stop(meta.name));
  return { state, sandboxes, project, meta };
}

const run = async (sandboxes, name, command) => {
  const session = await sandboxes.session(name, { command });
  let out = '';
  session.on('data', (c) => { out += c; });
  const code = await new Promise((resolve) => session.once('exit', resolve));
  await waitFor(() => sandboxes.sessions.get(session.id).after);
  return { code, out, after: sandboxes.sessions.get(session.id).after };
};

test('create clones the committed tree, and sets up the remote', async () => {
  const project = repo();
  fs.writeFileSync(path.join(project, 'README'), 'staged\n');
  fs.writeFileSync(path.join(project, 'staged-file'), 'staged addition\n');
  git(project, 'add', 'README', 'staged-file');
  fs.writeFileSync(path.join(project, 'README'), 'unstaged\n');
  fs.writeFileSync(path.join(project, 'untracked'), 'x\n');
  git(project, 'branch', 'gbx/other/secret');
  const state = tmp('gbx-state-');
  const sandboxes = new Sandboxes({ state, launcher: localLauncher() });
  const meta = await sandboxes.create({ agent: 'claude', project: path.join(project), branch: 'fix' });
  assert.equal(meta.name, `${path.basename(project)}-fix-claude`);
  const work = sandboxes.paths(meta.name).work;
  assert.equal(fs.readFileSync(path.join(work, 'README'), 'utf8'), 'hello\n');
  assert.equal(git(work, 'status', '--porcelain'), '');
  assert.ok(!fs.existsSync(path.join(work, 'staged-file')));
  assert.ok(!fs.existsSync(path.join(work, 'untracked')));
  assert.equal(git(project, 'show', ':README'), 'staged');
  assert.equal(fs.readFileSync(path.join(project, 'README'), 'utf8'), 'unstaged\n');
  assert.equal(git(work, 'branch', '--show-current'), 'fix');
  assert.equal(git(work, 'config', 'remote.origin.url'), 'http://git.gbx/');
  assert.equal(git(work, 'config', 'remote.origin.push'), `+refs/heads/*:refs/heads/gbx/${meta.name}/*`);
  // Other sandboxes' branches are not in the clone.
  assert.ok(!git(work, 'branch', '-a').includes('secret'));
  // The project is never mounted: only the clone, at the project's path.
  assert.equal(meta.mountpoint, project);
  assert.ok(fs.existsSync(path.join(sandboxes.paths(meta.name).home, '.claude.json')));
  await assert.rejects(sandboxes.create({ agent: 'claude', project, name: meta.name }), /already exists/);
  const next = await sandboxes.create({ agent: 'claude', project, branch: 'fix' });
  assert.equal(next.name, `${meta.name}-2`);
  await assert.rejects(sandboxes.create({ agent: 'shell', project: tmp() }), /not in a git repository/);
});

test('a fresh Codex sandbox trusts its project mountpoint before launch', async () => {
  const project = repo();
  const sandboxes = new Sandboxes({ state: tmp('gbx-state-'), launcher: localLauncher() });
  const meta = await sandboxes.create({ agent: 'codex', project });
  const file = path.join(sandboxes.paths(meta.name).home, '.codex', 'config.toml');
  assert.equal(fs.readFileSync(file, 'utf8'),
               `[projects.${JSON.stringify(meta.mountpoint)}]\ntrust_level = "trusted"\n`);
});

test('a session commits; when it ends its branch is pushed and the sandbox stops', async (t) => {
  const { sandboxes, project, state } = await setup(t);
  const { code, after } = await run(sandboxes, 'sb', ['sh', '-c',
    'echo agent > work.txt && git add work.txt && git commit -q -m "agent work" && echo done']);
  assert.equal(code, 0);
  assert.deepEqual(after.pushed.map((c) => c.branch), ['main']);
  assert.equal(git(project, 'log', '-1', '--format=%s', 'gbx/sb/main'), 'agent work');
  // Your branch and working tree are untouched.
  assert.equal(git(project, 'log', '-1', '--format=%s', 'main'), 'first');
  assert.ok(!fs.existsSync(path.join(project, 'work.txt')));
  assert.equal(sandboxes.status('sb'), 'stopped');
  const events = fs.readFileSync(path.join(state, 'audit.log'), 'utf8').trim().split('\n').map(JSON.parse);
  assert.deepEqual(events.map((e) => e.event),
                   ['create', 'sandbox-start', 'session-start', 'session-end', 'push', 'sandbox-stop']);
  const summary = await sandboxes.summary('sb');
  assert.deepEqual(summary.branches.map((b) => [b.branch, b.ahead, b.subject]), [['main', 1, 'agent work']]);
});

test('uncommitted work comes back as gbx/NAME/wip, and goes once committed', async (t) => {
  const { sandboxes, project } = await setup(t);
  await run(sandboxes, 'sb', ['sh', '-c', 'echo draft > draft.txt && echo more >> README']);
  assert.equal(git(project, 'show', 'gbx/sb/wip:draft.txt'), 'draft');
  assert.equal(git(project, 'log', '-1', '--format=%s', 'gbx/sb/wip'), 'gbx: uncommitted work');
  await run(sandboxes, 'sb', ['sh', '-c', 'git add -A && git commit -q -m done']);
  assert.throws(() => git(project, 'rev-parse', '-q', '--verify', 'refs/heads/gbx/sb/wip'));
  assert.equal(git(project, 'log', '-1', '--format=%s', 'gbx/sb/main'), 'done');
});

test('the remote refuses everything but the sandbox\'s own branches', async (t) => {
  const { sandboxes, project } = await setup(t);
  git(project, 'branch', 'gbx/other/x');
  const before = git(project, 'for-each-ref', '--format=%(refname) %(objectname)');
  const { out } = await run(sandboxes, 'sb', ['sh', '-c', [
    'git commit -q --allow-empty -m evil',
    'git push origin HEAD:refs/heads/main 2>&1',
    'git push origin HEAD:refs/tags/v1 2>&1',
    'git push origin HEAD:refs/heads/gbx/other/x 2>&1',
    'git push origin :refs/heads/gbx/other/x 2>&1',
    'echo LS; git ls-remote origin 2>&1',
  ].join('; ')]);
  assert.equal((out.match(/deny updating a hidden ref|deny deleting a hidden ref/g) || []).length, 4, out);
  const listed = out.slice(out.indexOf('LS'));
  assert.match(listed, /refs\/heads\/main/);
  assert.ok(!listed.includes('gbx/other'), 'other sandboxes are hidden');
  const after = git(project, 'for-each-ref', '--format=%(refname) %(objectname)', '--exclude=refs/heads/gbx/sb/*');
  assert.equal(after, before);
});

test('your hooks never run for a sandbox\'s push', async (t) => {
  const { sandboxes, project } = await setup(t);
  const marker = path.join(tmp(), 'ran');
  fs.mkdirSync(path.join(project, '.git', 'hooks'), { recursive: true });
  fs.writeFileSync(path.join(project, '.git', 'hooks', 'pre-receive'), `#!/bin/sh\ntouch ${marker}\n`, { mode: 0o755 });
  await run(sandboxes, 'sb', ['sh', '-c', 'git commit -q --allow-empty -m x']);
  assert.equal(git(project, 'log', '-1', '--format=%s', 'gbx/sb/main'), 'x');
  assert.ok(!fs.existsSync(marker));
});

test('diff, merge and deleting a branch', async (t) => {
  const { sandboxes, project } = await setup(t);
  await run(sandboxes, 'sb', ['sh', '-c',
    'echo all: > Makefile && echo new > lib.c && git add -A && git commit -q -m "add build"']);
  const d = await gitremote.diff(project, 'sb', 'main');
  assert.deepEqual(d.files.map((f) => [f.file, f.runsOnHost]), [['Makefile', true], ['lib.c', false]]);
  assert.deepEqual(d.commits.map((c) => c.subject), ['add build']);
  assert.match(d.patch, /\+all:/);

  fs.writeFileSync(path.join(project, 'README'), 'dirty\n');
  assert.match((await gitremote.merge(project, 'sb', 'main')).message, /uncommitted changes/);
  git(project, 'checkout', '-q', 'README');
  const m = await gitremote.merge(project, 'sb', 'main');
  assert.ok(m.ok, m.message);
  assert.ok(fs.existsSync(path.join(project, 'Makefile')));

  await gitremote.deleteBranch(project, 'sb', 'main');
  assert.deepEqual(await gitremote.branches(project, 'sb'), []);
  await assert.rejects(gitremote.diff(project, 'sb', '../../main'), /bad branch/);
});

test('remove deletes the sandbox and keeps its branches', async (t) => {
  const { sandboxes, project } = await setup(t);
  await run(sandboxes, 'sb', ['sh', '-c', 'git commit -q --allow-empty -m kept']);
  await sandboxes.remove('sb');
  assert.ok(!sandboxes.exists('sb'));
  assert.equal(git(project, 'log', '-1', '--format=%s', 'gbx/sb/main'), 'kept');
});

test('manifest: your project\'s, from your checkout, with the agent', () => {
  const project = repo();
  fs.writeFileSync(path.join(project, 'manifest.scm'), '(specifications->manifest \'("hello"))\n');
  const meta = { name: 'x', agent: 'claude', project, autoManifest: true, manifest: null, packages: ['jq'],
                 login: null };
  const text = manifestText(meta);
  assert.match(text, new RegExp(`\\(load "${project}/manifest.scm"\\)`));
  assert.ok(text.includes(`(set! %load-path (append %load-path (list "${project}")))`));
  assert.match(text, /\(packages->manifest \(list claude-code\)\)/);
  assert.match(text, /"git" "jq"\)\)/);
  assert.doesNotMatch(manifestText({ ...meta, autoManifest: false, agent: 'shell' }), /gbx-agents|manifest\.scm/);
  assert.throws(() => manifestText({ ...meta, manifest: '/tmp/a\nb' }), /unsupported file name/);
});

test('extra directories are read-only mounts', () => {
  const dir = tmp();
  assert.deepEqual(parseMount(dir), { source: dir, target: dir });
  assert.deepEqual(parseMount(`${dir}:/data:ro`), { source: dir, target: '/data' });
  assert.throws(() => parseMount(`${dir}:data`), /absolute/);
});
