// Shared by the tests: temporary repositories, and a launcher that runs
// "containers" as plain local processes, so that everything but guix shell
// and nsenter can be tested with Node and git alone.
'use strict';
const fs = require('node:fs');
const net = require('node:net');
const os = require('node:os');
const path = require('node:path');
const { spawn, execFileSync } = require('node:child_process');
const { which } = require('../lib/pty');

const RELAY = path.join(__dirname, '..', 'sandbox', 'relay.js');
const GIT_ENV = { GIT_AUTHOR_NAME: 'Test', GIT_AUTHOR_EMAIL: 't@example.org',
                  GIT_COMMITTER_NAME: 'Test', GIT_COMMITTER_EMAIL: 't@example.org',
                  GIT_CONFIG_NOSYSTEM: '1', GIT_CONFIG_GLOBAL: '/dev/null' };
Object.assign(process.env, GIT_ENV);

const tmp = (prefix = 'gbx-test-') => fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), prefix)));

function git(cwd, ...args) {
  return execFileSync('git', args, { cwd, encoding: 'utf8', env: { ...process.env, ...GIT_ENV } }).trim();
}

// A repository with one commit on main.
function repo() {
  const dir = tmp('gbx-repo-');
  git(dir, 'init', '-q', '-b', 'main');
  fs.writeFileSync(path.join(dir, 'README'), 'hello\n');
  git(dir, 'add', 'README');
  git(dir, 'commit', '-q', '-m', 'first');
  return dir;
}

const freePort = () => new Promise((resolve) => {
  const s = net.createServer().listen(0, '127.0.0.1', () => { const { port } = s.address(); s.close(() => resolve(port)); });
});

// "Containers" are the relay, run locally; sessions run in the clone.
function localLauncher() {
  const ports = new Map();
  const sh = which('sh');
  return {
    start(meta, paths, log) {
      const port = ports.get(meta.name);
      const child = spawn(process.execPath, [RELAY, '--ready'], {
        env: { ...process.env, GBX_PROXY_SOCKET: paths.socket, GBX_RELAY_PORT: String(port) },
        stdio: ['ignore', 'pipe', 'pipe'], detached: true,
      });
      const ready = new Promise((resolve, reject) => {
        child.stdout.on('data', (d) => { log.write(d); if (String(d).includes('gbx-ready')) resolve(child.pid); });
        child.stderr.on('data', (d) => log.write(d));
        child.on('exit', (code) => reject(new Error(`relay exited ${code}`)));
      });
      return { child, ready };
    },
    sessionArgv: (_pid, workdir, command) => [sh, '-c', 'cd "$1" && shift && exec "$@"', 'gbx-test', workdir,
                                              ...command],
    workdir: (_meta, paths) => paths.work,
    env: (meta) => {
      const proxy = `http://127.0.0.1:${ports.get(meta.name)}`;
      return { HTTP_PROXY: proxy, http_proxy: proxy, HTTPS_PROXY: proxy, https_proxy: proxy,
               PATH: process.env.PATH, GIT_TERMINAL_PROMPT: '0', ...GIT_ENV };
    },
    async prepare(name) { ports.set(name, await freePort()); },
  };
}

const waitFor = async (fn, ms = 10000) => {
  const end = Date.now() + ms;
  for (;;) {
    const v = await fn();
    if (v) return v;
    if (Date.now() > end) throw new Error('timed out');
    await new Promise((r) => setTimeout(r, 50));
  }
};

module.exports = { tmp, git, repo, localLauncher, waitFor, freePort, GIT_ENV };
