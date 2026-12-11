// lib/gitremote.js -- the boundary between your repository and a sandbox: git.
// SPDX-License-Identifier: MIT
//
// A sandbox works in its own clone and never sees your repository's files or
// .git.  Its remote 'origin' is http://git.gbx/, which only the proxy answers,
// by running 'git http-backend' on your repository.  Git's own settings limit
// what the sandbox can do there:
//
//   - it can fetch your branches and tags, but not other sandboxes' branches;
//   - it can push to gbx/NAME/* and nothing else (receive.hideRefs);
//   - your hooks do not run for its pushes, and what it sends is checked
//     (receive.fsckObjects) and held apart until the push is accepted.
//
// You review and merge its branches like any other.  Git on the host only ever
// runs on your repository, with your settings: nothing the sandbox writes is
// ever run or read as configuration.
'use strict';
const fs = require('node:fs');
const path = require('node:path');
const { spawn } = require('node:child_process');
const { TOOLS } = require('./config');

const PREFIX = 'refs/heads/gbx/';
const MAX_OUTPUT = 4 * 1024 * 1024;

// Run git; resolve to { code, stdout, stderr }.
function git(args, { cwd, input, env } = {}) {
  return new Promise((resolve, reject) => {
    const child = spawn(TOOLS.git, args, { cwd, env: { ...process.env, ...env, GIT_TERMINAL_PROMPT: '0' } });
    const out = [], err = [];
    let size = 0;
    child.stdout.on('data', (c) => { size += c.length; if (size <= MAX_OUTPUT) out.push(c); });
    child.stderr.on('data', (c) => err.push(c));
    child.on('error', reject);
    child.on('close', (code) => resolve({
      code, stdout: Buffer.concat(out).toString('utf8'), stderr: Buffer.concat(err).toString('utf8'),
      truncated: size > MAX_OUTPUT,
    }));
    if (input !== undefined) child.stdin.end(input);
    else child.stdin.end();
  });
}

async function gitOk(args, opts) {
  const r = await git(args, opts);
  if (r.code !== 0) throw new Error(`git ${args.join(' ')}: ${r.stderr.trim() || `exit ${r.code}`}`);
  return r.stdout;
}

const validName = (s) => typeof s === 'string' && /^[A-Za-z0-9_][A-Za-z0-9_.-]*$/.test(s);
const validBranch = (s) => typeof s === 'string' && s.length > 0 && s.length < 256 &&
  /^[A-Za-z0-9_][A-Za-z0-9_./-]*$/.test(s) && !s.includes('..') && !s.includes('//') &&
  !s.endsWith('/') && !s.endsWith('.lock') && !s.endsWith('.');

async function branchRef(name, branch) {
  const ref = `${PREFIX}${name}/${branch}`;
  if (!validName(name) || !branch || (await git(['check-ref-format', ref])).code !== 0) {
    throw new Error(`bad branch: ${branch}`);
  }
  return ref;
}

async function checkedOutBranch(top) {
  const { stdout } = await git(['-C', top, 'symbolic-ref', '-q', 'HEAD']);
  return stdout.trim().slice('refs/heads/'.length) || null;
}

// The repository PROJECT is in: its top directory, the git directory to serve
// (the common one, also for a worktree), and the current branch.
async function repoInfo(project) {
  const top = (await git(['-C', project, 'rev-parse', '--show-toplevel'])).stdout.trim();
  if (!top) throw new Error(`not in a git repository: ${project} (run 'git init' there first)`);
  const gitDir = (await gitOk(['-C', top, 'rev-parse', '--path-format=absolute',
                                '--git-common-dir'])).trim();
  const branch = await checkedOutBranch(top);
  return { top, gitDir, branch };
}

async function projectBranches(project) {
  const { top, branch } = await repoInfo(project);
  return { branches: await localBranches(top), current: branch };
}

async function localBranches(top) {
  const out = await gitOk(['-C', top, 'for-each-ref', '--format=%(refname)', 'refs/heads/']);
  return out.split('\n').filter((ref) => ref && !ref.startsWith(PREFIX))
    .map((ref) => ref.slice('refs/heads/'.length));
}

async function baseTip(top, branch) {
  const ref = branch ? `refs/heads/${branch}` : 'HEAD';
  return (await git(['-C', top, 'show-ref', '--verify', '--hash', ref])).stdout.trim() || null;
}

// Settings for the upload-pack that serves a sandbox: other sandboxes'
// branches stay hidden.
const uploadHide = (name) => [
  ['uploadpack.hideRefs', PREFIX], ['uploadpack.hideRefs', `!${PREFIX}${name}/`],
  ['uploadpack.hideRefs', 'refs/gbx/'],
];

// Clone PROJECT into WORK at its checked-out commit, optionally starting a
// new branch. Use the Git transport to copy objects reachable from visible
// refs without copying the host index or worktree.
async function cloneForSandbox({ repo, work, name, branch, baseBranch, remoteUrl }) {
  const { top, branch: current } = repo;
  if (baseBranch && (!await baseTip(top, baseBranch) || baseBranch.startsWith('gbx/'))) {
    throw new Error(`no such local base branch: ${baseBranch}`);
  }
  const quote = (s) => `'${s.replace(/'/g, `'\\''`)}'`;
  const settings = uploadHide(name).map(([k, v]) => `-c ${quote(`${k}=${v}`)}`).join(' ');
  const uploadPack = `${quote(TOOLS.git)} ${settings} upload-pack`;
  await gitOk(['clone', '-q', '--no-local', `--upload-pack=${uploadPack}`,
               ...(baseBranch ? [`--branch=${baseBranch}`] : []), '--', top, work]);
  if (baseBranch && await checkedOutBranch(work) !== baseBranch) {
    throw new Error(`no such local base branch: ${baseBranch}`);
  }
  if (branch) {
    if (!validBranch(branch)) throw new Error(`bad branch name: ${branch}`);
    const head = (await git(['-C', work, 'rev-parse', '-q', '--verify', 'HEAD'])).code === 0;
    await gitOk(['-C', work, 'checkout', '-q', ...(head ? ['-b', branch] : ['--orphan', branch])]);
  }
  const config = [
    ['remote.origin.url', remoteUrl],
    ['remote.origin.push', `+refs/heads/*:${PREFIX}${name}/*`],
  ];
  // Your name on the agent's commits, as on yours; or one that says gbx.
  const fallback = { 'user.name': 'gbx agent', 'user.email': 'agent@gbx.invalid' };
  for (const key of ['user.name', 'user.email']) {
    const v = (await git(['-C', top, 'config', key])).stdout.trim();
    config.push([key, v || fallback[key]]);
  }
  for (const [k, v] of config) await gitOk(['-C', work, 'config', k, v]);
  return { top, branch: branch || baseBranch || current, baseBranch: baseBranch || current };
}

// Shell code, run inside the sandbox when a session ends: push every branch
// to gbx/NAME/*, and uncommitted work, if any, to gbx/NAME/wip.  $1 is the
// clone.  Runs with the sandbox's git and settings, so it can only push to
// what the remote allows.
const PUSH_SCRIPT = `
cd "$1" 2>/dev/null || exit 0
git rev-parse -q --verify HEAD >/dev/null 2>&1 || exit 0
name=$2
git push -q origin "+refs/heads/*:refs/heads/gbx/$name/*" 2>&1 | grep -v '^Everything up-to-date' >&2
if [ -n "$(git status --porcelain 2>/dev/null)" ]; then
  tmp=$(mktemp -d) && index=$tmp/index && cp "$(git rev-parse --git-path index)" "$index" 2>/dev/null
  tree=$(GIT_INDEX_FILE=$index git add -A >/dev/null 2>&1 && GIT_INDEX_FILE=$index git write-tree)
  rm -rf "$tmp"
  [ -n "$tree" ] && commit=$(git commit-tree "$tree" -p HEAD -m "gbx: uncommitted work") &&
    git push -q -f origin "$commit:refs/heads/gbx/$name/wip"
else
  git ls-remote -q --exit-code origin "refs/heads/gbx/$name/wip" >/dev/null 2>&1 &&
    git push -q origin ":refs/heads/gbx/$name/wip"
fi
exit 0`;

// Serve the remote of sandbox NAME for one HTTP request, with git
// http-backend on GITDIR.  ONPUSH(changes) is called after a push, with the
// branches it changed.
function serve(req, res, { gitDir, name, onPush }) {
  const url = new URL(req.url, 'http://x');
  if (!/^\/(info\/refs|git-upload-pack|git-receive-pack|HEAD)$/.test(url.pathname)) {
    res.writeHead(404, { 'Content-Type': 'text/plain' });
    return res.end('gbx: not a git remote path\n');
  }
  const push = url.pathname === '/git-receive-pack' ||
    (url.pathname === '/info/refs' && url.searchParams.get('service') === 'git-receive-pack');
  const config = [
    ['http.receivepack', 'true'], ['http.uploadpack', 'true'],
    // Your hooks are yours: they don't run for a sandbox's pushes.
    ['core.hooksPath', '/dev/null'],
    ['receive.fsckObjects', 'true'], ['transfer.fsckObjects', 'true'],
    ['receive.maxInputSize', String(2 * 1024 * 1024 * 1024)],
    ['receive.denyDeleteCurrent', 'true'],
    // A sandbox writes gbx/NAME/* and nothing else.
    ['receive.hideRefs', 'refs/'], ['receive.hideRefs', `!${PREFIX}${name}/`],
    ...uploadHide(name),
  ];
  const env = {
    PATH: process.env.PATH, HOME: process.env.HOME,
    GIT_PROJECT_ROOT: path.dirname(gitDir), GIT_HTTP_EXPORT_ALL: '1',
    PATH_INFO: `/${path.basename(gitDir)}${url.pathname}`, QUERY_STRING: url.search.slice(1),
    REQUEST_METHOD: req.method, CONTENT_TYPE: req.headers['content-type'] || '',
    REMOTE_USER: `gbx-${name}`, REMOTE_ADDR: '127.0.0.1',
    GIT_CONFIG_NOSYSTEM: '1', GIT_CONFIG_COUNT: String(config.length),
  };
  if (req.headers['content-length']) env.CONTENT_LENGTH = req.headers['content-length'];
  if (req.headers['content-encoding']) env.HTTP_CONTENT_ENCODING = req.headers['content-encoding'];
  if (req.headers['git-protocol']) env.GIT_PROTOCOL = req.headers['git-protocol'];
  config.forEach(([k, v], i) => { env[`GIT_CONFIG_KEY_${i}`] = k; env[`GIT_CONFIG_VALUE_${i}`] = v; });

  const run = async () => {
    const before = push && req.method === 'POST' ? await refs(gitDir, name) : null;
    const cgi = spawn(TOOLS.git, ['http-backend'], { env });
    req.pipe(cgi.stdin);
    cgi.stdin.on('error', () => {});
    let head = Buffer.alloc(0), started = false;
    cgi.stdout.on('data', (chunk) => {
      if (started) return res.write(chunk);
      head = Buffer.concat([head, chunk]);
      const end = head.indexOf('\r\n\r\n');
      if (end < 0) return;
      started = true;
      let status = 200;
      const headers = {};
      for (const line of head.subarray(0, end).toString('latin1').split('\r\n')) {
        const i = line.indexOf(':');
        if (i <= 0) continue;
        const k = line.slice(0, i).trim(), v = line.slice(i + 1).trim();
        if (k.toLowerCase() === 'status') status = parseInt(v, 10) || 500;
        else headers[k] = v;
      }
      res.writeHead(status, headers);
      res.write(head.subarray(end + 4));
    });
    let stderr = '';
    cgi.stderr.on('data', (c) => { if (stderr.length < 4096) stderr += c; });
    cgi.on('close', async (code) => {
      // Before answering, so that the push is recorded when 'git push' returns.
      if (before) {
        try {
          const after = await refs(gitDir, name);
          const changes = [];
          for (const br of new Set([...Object.keys(before), ...Object.keys(after)])) {
            if (before[br] !== after[br]) changes.push({ branch: br, from: before[br] || null, to: after[br] || null });
          }
          if (changes.length && onPush) onPush(changes);
        } catch { /* the push itself is done */ }
      }
      if (!started) {
        res.writeHead(500, { 'Content-Type': 'text/plain' });
        res.end(`gbx: git http-backend failed (${code}): ${stderr}\n`);
      } else res.end();
    });
    cgi.on('error', () => { if (!res.headersSent) { res.writeHead(500); res.end(); } });
  };
  run().catch(() => { if (!res.headersSent) { res.writeHead(500); res.end(); } });
}

// The branches of sandbox NAME in GITDIR, as { BRANCH: SHA }.
async function refs(gitDir, name) {
  const out = await git(['--git-dir', gitDir, 'for-each-ref', '--format=%(refname) %(objectname)',
                         `${PREFIX}${name}/`]);
  const result = {};
  for (const line of out.stdout.split('\n')) {
    const [ref, sha] = line.split(' ');
    if (ref && sha) result[ref.slice(`${PREFIX}${name}/`.length)] = sha;
  }
  return result;
}

// The branches of sandbox NAME and their commit counts relative to the review base.
async function branches(top, name, tip) {
  const out = await git(['-C', top, 'for-each-ref',
    '--format=%(refname)%00%(objectname)%00%(committerdate:iso-strict)%00%(subject)', `${PREFIX}${name}/`]);
  const list = [];
  for (const line of out.stdout.split('\n')) {
    const [ref, sha, date, subject] = line.split('\0');
    if (!ref) continue;
    const ahead = tip && (await git(['-C', top, 'rev-list', '--count', `${tip}..${sha}`])).stdout.trim();
    list.push({ branch: ref.slice(`${PREFIX}${name}/`.length), ref: ref.slice('refs/heads/'.length),
                sha, date, subject, ahead: Number(ahead) || 0 });
  }
  return list;
}

// Files that run on your machine when you build, test or open the project.
// A change to one deserves a closer look before merging.
const RUNS_ON_HOST = [
  /(^|\/)(GNU)?[Mm]akefile$/, /\.mk$/, /(^|\/)\.envrc$/, /(^|\/)\.env(\..*)?$/, /(^|\/)package\.json$/,
  /\.scm$/, /(^|\/)\.github\//, /(^|\/)\.gitlab-ci\.yml$/, /(^|\/)\.vscode\//, /(^|\/)\.idea\//,
  /(^|\/)(setup\.py|setup\.cfg|pyproject\.toml|conftest\.py|noxfile\.py|tox\.ini)$/,
  /(^|\/)build\.rs$/, /(^|\/)Cargo\.toml$/, /(^|\/)(Gemfile|Rakefile|build\.gradle(\.kts)?|pom\.xml)$/,
  /(^|\/)(CMakeLists\.txt|meson\.build|configure(\.ac)?)$/, /(^|\/)\.pre-commit-config\.yaml$/,
  /(^|\/)\.gitattributes$/, /(^|\/)\.gitmodules$/, /(^|\/)(flake\.nix|shell\.nix|default\.nix)$/,
  /\.sh$/,
];
const runsOnHost = (file) => RUNS_ON_HOST.some((re) => re.test(file));

// What merging BRANCH of sandbox NAME into its review base would bring.
async function diff(top, name, branch, baseBranch, sha) {
  const ref = await branchRef(name, branch);
  const commit = sha || ref;
  const tip = await baseTip(top, baseBranch);
  if (baseBranch && !tip) throw new Error(`base branch ${baseBranch} no longer exists`);
  const base = tip && ((await git(['-C', top, 'merge-base', tip, commit])).stdout.trim() || null);
  const range = base ? [base, commit] : ['--root', commit];
  const numstat = await git(['-C', top, 'diff', '--no-ext-diff', '--no-textconv', '--numstat', '-z',
                             ...range]);
  const files = [];
  const parts = numstat.stdout.split('\0');
  for (let i = 0; i < parts.length; i++) {
    const m = /^(\d+|-)\t(\d+|-)\t(.*)$/.exec(parts[i]);
    if (!m) continue;
    let file = m[3];
    if (file === '') { file = `${parts[i + 1]} -> ${parts[i + 2]}`; i += 2; }
    const real = file.includes(' -> ') ? file.split(' -> ')[1] : file;
    files.push({ file, added: m[1] === '-' ? null : Number(m[1]), removed: m[2] === '-' ? null : Number(m[2]),
                 runsOnHost: runsOnHost(real) });
  }
  const log = await git(['-C', top, 'log', '--format=%H%x00%an%x00%cI%x00%s',
                         base ? `${base}..${commit}` : commit]);
  const commits = log.stdout.split('\n').filter(Boolean).map((l) => {
    const [sha, author, date, subject] = l.split('\0');
    return { sha, author, date, subject };
  });
  const patch = await git(['-C', top, 'diff', '--no-ext-diff', '--no-textconv', '--no-color',
                           ...range]);
  return { branch, ref: ref.slice('refs/heads/'.length), base, files, commits,
           patch: patch.stdout, truncated: patch.truncated };
}

// Merge into the selected branch in the host worktree, preserving its checkout.
async function merge(top, name, branch, baseBranch, sha) {
  const ref = await branchRef(name, branch);
  const dirty = (await gitOk(['-C', top, 'status', '--porcelain', '--untracked-files=no'])).trim();
  if (baseBranch && await checkedOutBranch(top) !== baseBranch) {
    return { ok: false, message: `check out ${baseBranch} in ${top} to merge this sandbox branch` };
  }
  if (dirty) return { ok: false, message: 'your working tree has uncommitted changes; commit or stash them first' };
  const r = await git(['-C', top, 'merge', '--no-edit', '-m', `Merge ${ref.slice('refs/heads/'.length)}`, sha || ref]);
  if (r.code === 0) return { ok: true, message: (r.stdout + r.stderr).trim() };
  const aborted = r.code === 1 && (await git(['-C', top, 'merge', '--abort'])).code === 0;
  return { ok: false, message: `merge failed${aborted ? ' and was undone' : ''}:\n${(r.stdout + r.stderr).trim()}` };
}

async function deleteBranch(top, name, branch) {
  await gitOk(['-C', top, 'update-ref', '-d', await branchRef(name, branch)]);
}

module.exports = { PREFIX, PUSH_SCRIPT, git, repoInfo, projectBranches, localBranches, baseTip, cloneForSandbox, serve, refs, branches, diff,
                   merge, deleteBranch, runsOnHost, validName, validBranch };
