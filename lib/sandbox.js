// lib/sandbox.js -- sandboxes: creating, starting, sessions, stopping, removing.
// SPDX-License-Identifier: MIT
//
// A sandbox is a 'guix shell --container' that the daemon runs in the
// background.  It sees its own clone of your repository (gitremote.js) at the
// path of your repository, its own home, and /run/gbx, where its proxy
// listens.  It has a network namespace with only loopback: the proxy is its
// one way out.  Sessions join it with nsenter, each on its own terminal
// (pty.js).  When the last one ends, gbx pushes the clone's branches to your
// repository as gbx/NAME/* and stops the sandbox.
//
// State: STATE/NAME/
//   meta.json      what the sandbox is
//   home/          its $HOME
//   work/          its clone of your repository
//   run/           its proxy socket, the CA certificate and relay.js: /run/gbx
//   profile        GC root of its Guix profile
//   manifest.scm   the packages, written at each start
//   log            the output of the last start
//   network.log    its connections, one JSON object per line
//   launcher.json  the running 'guix shell', to clean up after a crash
'use strict';
const fs = require('node:fs');
const path = require('node:path');
const { spawn } = require('node:child_process');
const { EventEmitter } = require('node:events');
const config = require('./config');
const gitremote = require('./gitremote');
const { audit } = require('./audit');
const { Proxy } = require('./proxy');
const { Session, which } = require('./pty');
const { sessionEnv, loginToken, seed } = require('./commands');
const { loadSecrets, writeAtomic } = require('./store');

const READY = 'gbx-ready';
// A session that prints nothing for this long has finished its turn.
const IDLE_AFTER = 20e3;
const PROJECT_MANIFESTS = ['manifest.scm', 'guix.scm'];

// PID 1 of the container.  The relay prints the ready marker once it
// listens, and is restarted if it dies.
const INIT_SCRIPT = `
trap 'exit 0' TERM INT HUP
(ready=--ready; while :; do node /run/gbx/relay.js $ready; ready=; sleep 1; done) &
while :; do sleep 3600 & wait $!; done`;

// $1 is the working directory and $2 is the agent for project sessions.
const SESSION_SCRIPT = `
cd "$1" || exit 1
gbx_agent=$2
shift 2
. "$GUIX_ENVIRONMENT/etc/profile"
export SSL_CERT_DIR="$GUIX_ENVIRONMENT/etc/ssl/certs"
bundle="$SSL_CERT_DIR/ca-certificates.crt"
if [ -r /run/gbx/ca.crt ] && mkdir -p "$HOME/.gbx" &&
   cat "$bundle" /run/gbx/ca.crt > "$HOME/.gbx/ca-certificates.crt.$$" &&
   mv -f "$HOME/.gbx/ca-certificates.crt.$$" "$HOME/.gbx/ca-certificates.crt"; then
  bundle="$HOME/.gbx/ca-certificates.crt"
fi
export SSL_CERT_FILE="$bundle" GIT_SSL_CAINFO="$bundle" CURL_CA_BUNDLE="$bundle"
export REQUESTS_CA_BUNDLE="$bundle" CODEX_CA_CERTIFICATE="$bundle" NODE_EXTRA_CA_CERTS="$bundle"
export NPM_CONFIG_PREFIX="$HOME/.npm-global"
export PATH="$HOME/.local/bin:$HOME/.npm-global/bin:$PATH"
# No clipboard tool or display in here: xclip, xsel and wl-copy copy through
# the terminal (OSC 52) instead.  Last in PATH, so a real tool wins.
if mkdir -p "$HOME/.gbx/bin"; then
  cat > "$HOME/.gbx/bin/osc52-copy" <<'EOF'
#!/bin/sh
for a; do case $a in -o|-out|--output) exit 1;; esac; done
seq=$(printf '\\033]52;c;%s\\a' "$(base64 | tr -d '\\n')")
{ printf '%s' "$seq" > /dev/tty; } 2>/dev/null || printf '%s' "$seq" >&2
EOF
  chmod +x "$HOME/.gbx/bin/osc52-copy"
  for n in xclip xsel wl-copy; do ln -sf osc52-copy "$HOME/.gbx/bin/$n"; done
  PATH="$PATH:$HOME/.gbx/bin"
fi
[ -f "$HOME/.gbx/env" ] && . "$HOME/.gbx/env"
if [ -n "$gbx_agent" ]; then
  node /run/gbx/instructions.js "$gbx_agent" || exit 1
fi
exec "$@"`;


// Processes.

function procStat(pid) {
  try {
    const stat = fs.readFileSync(`/proc/${pid}/stat`, 'utf8');
    return stat.slice(stat.lastIndexOf(')') + 2).split(' ');
  } catch { return null; }
}
const startTime = (pid) => (procStat(pid) || [])[19] || null;
const alive = (pid) => { const s = procStat(pid); return !!s && s[0] !== 'Z'; };

function children(pid) {
  try {
    return fs.readFileSync(`/proc/${pid}/task/${pid}/children`, 'utf8').trim().split(/\s+/)
      .filter(Boolean).map(Number);
  } catch { return []; }
}

function processTree(pid) {
  const out = [];
  const queue = [pid];
  while (queue.length) { const p = queue.shift(); out.push(p); queue.push(...children(p)); }
  return out;
}

// True if PID is PID 1 of a nested PID namespace: the container's init.
function namespaceInit(pid) {
  try {
    const line = fs.readFileSync(`/proc/${pid}/status`, 'utf8').split('\n')
      .find((l) => l.startsWith('NSpid:'));
    const ids = line ? line.slice(6).trim().split(/\s+/) : [];
    return ids.length >= 2 && ids[ids.length - 1] === '1';
  } catch { return false; }
}

async function killTree(pid) {
  const tree = processTree(pid);
  for (const p of tree.reverse()) { try { process.kill(p, 'SIGTERM'); } catch { /* gone */ } }
  for (let i = 0; i < 50 && alive(pid); i++) await new Promise((r) => setTimeout(r, 100));
  if (alive(pid)) for (const p of processTree(pid)) { try { process.kill(p, 'SIGKILL'); } catch { /* gone */ } }
}

// nsenter flags for the namespaces PID does not share with us.  The container
// shares the host's cgroup and time namespaces; joining those fails with
// EPERM, which is what 'nsenter --all' does with newer util-linux.
function namespaceFlags(pid) {
  const flags = { user: '--user', mnt: '--mount', pid: '--pid', uts: '--uts', ipc: '--ipc',
                  net: '--net', cgroup: '--cgroup', time: '--time' };
  const out = [];
  for (const [ns, flag] of Object.entries(flags)) {
    let ours = null, theirs = null;
    try { ours = fs.readlinkSync(`/proc/self/ns/${ns}`); } catch { /* none */ }
    try { theirs = fs.readlinkSync(`/proc/${pid}/ns/${ns}`); } catch { continue; }
    if (ours !== theirs) out.push(flag);
  }
  return out;
}

// The real thing: guix shell --container.  The tests use another launcher.
const guixLauncher = {
  // Start the container of META; return { child, ready }, READY resolving
  // to the PID of the container's init.
  start(meta, paths, log) {
    const mounts = [
      `--share=${paths.home}=${process.env.HOME}`,
      `--expose=${paths.run}=/run/gbx`,
      `--share=${paths.work}${meta.mountpoint === paths.work ? '' : `=${meta.mountpoint}`}`,
      ...meta.mounts.map((m) => `--expose=${m.source}${m.target === m.source ? '' : `=${m.target}`}`),
    ];
    const argv = [
      ...(meta.channels ? [config.TOOLS.guix, 'time-machine', '-C', meta.channels, '--']
                        : [config.TOOLS.guix]),
      // No --network: a private network namespace with only loopback.
      'shell', '--container', '--emulate-fhs', '--no-cwd', ...mounts,
      '--preserve=^GBX_', `--root=${paths.profile}`, '-m', paths.manifest,
      '--', 'bash', '-c', INIT_SCRIPT,
    ];
    const user = userManifest(meta);
    const child = spawn(argv[0], argv.slice(1), {
      cwd: user ? path.dirname(user) : (meta.project || paths.work),
      stdio: ['ignore', 'pipe', 'pipe'], detached: true,
    });
    const ready = new Promise((resolve, reject) => {
      let seen = '';
      const watch = (chunk) => {
        log.write(chunk);
        seen = (seen + chunk.toString('latin1')).slice(-64);
        if (seen.includes(`${READY}\n`)) find();
      };
      const find = () => {
        const pid = processTree(child.pid).find(namespaceInit);
        if (pid) resolve(pid); else setTimeout(find, 100);
      };
      child.stdout.on('data', watch);
      child.stderr.on('data', watch);
      child.on('error', reject);
      child.on('exit', (code) => reject(new Error(`guix shell exited (${code}); see ${paths.log}`)));
    });
    return { child, ready };
  },

  // The command line that runs COMMAND in WORKDIR in the container.
  sessionArgv(pid, workdir, command, agent = '') {
    // No '--wd=DIR': nsenter would open DIR on the host, outside the
    // container's root.  The session script changes directory instead.
    return [which(config.TOOLS.nsenter), '--target', String(pid), ...namespaceFlags(pid),
            '--preserve-credentials', '--root', '--', '/bin/sh', '-c', SESSION_SCRIPT, 'gbx-session',
            workdir, agent, ...command];
  },

  // The working directory inside, and variables for sessions.
  workdir: (meta) => meta.mountpoint,
  env: () => ({}),
};

function userManifest(meta) {
  if (meta.manifest) return meta.manifest;
  if (!meta.autoManifest || !meta.project) return null;
  return PROJECT_MANIFESTS.map((f) => path.join(meta.project, f)).find((f) => fs.existsSync(f)) || null;
}

function schemeString(s) {
  if (/[\x00-\x1f]/.test(s)) throw new Error(`unsupported file name: ${JSON.stringify(s)}`);
  return `"${s.replace(/\\/g, '\\\\').replace(/"/g, '\\"')}"`;
}

// The manifest of META's profile: your project's manifest (from your own
// checkout, which the sandbox cannot change) or the default packages, the
// required ones, and the agent.
function manifestText(meta, user = userManifest(meta)) {
  const pkg = config.AGENTS[meta.agent] && config.AGENTS[meta.agent].package;
  const specs = meta.login ? config.DEFAULT_PACKAGES
    : [...(user ? config.REQUIRED_PACKAGES : config.DEFAULT_PACKAGES), ...meta.packages];
  const lines = ['(use-modules (guix profiles) (guix packages) (gnu packages))'];
  // Keep Guix modules ahead of project modules: a project's guix.scm can import (guix).
  if (user) lines.push(`(set! %load-path (append %load-path (list ${schemeString(path.dirname(user))})))`);
  if (pkg) lines.push(`(load ${schemeString(config.AGENTS_MODULE)})`, '(use-modules (gbx-agents))');
  const parts = [];
  if (user) {
    parts.push(`(let convert ((object (load ${schemeString(user)})))
       (cond ((package? object) (package->development-manifest object))
             ((manifest? object) object)
             ((list? object) (concatenate-manifests (map convert object)))
             (else (error "unsupported value from project file:" ${schemeString(user)} object))))`);
  }
  parts.push(`(specifications->manifest '(${specs.map(schemeString).join(' ')}))`);
  if (pkg) parts.push(`(packages->manifest (list ${pkg}))`);
  lines.push(`(concatenate-manifests\n (list ${parts.join('\n       ')}))`);
  return lines.join('\n') + '\n';
}

// Claude Code asks about onboarding, the bypass-permissions warning and folder
// trust in a fresh home: the sandbox is the boundary, so answer them up front.
function seedClaudeHome(home, dir) {
  const write = (rel, content) => {
    const file = path.join(home, rel);
    if (fs.existsSync(file)) return;
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, content);
  };
  write('.claude/settings.json', JSON.stringify({ theme: 'auto', skipDangerousModePermissionPrompt: true,
                                                 attribution: { commit: '', pr: '' } }) + '\n');
  write('.claude.json', JSON.stringify({ hasCompletedOnboarding: true,
                                         projects: { [dir]: { hasTrustDialogAccepted: true } } }) + '\n');
}

// Trust the repository at the path Codex sees inside the container.
function seedCodexHome(home, mountpoint) {
  const dir = path.join(home, '.codex');
  const project = JSON.stringify(mountpoint).replace(/\x7f/g, '\\u007f');
  fs.mkdirSync(dir, { mode: 0o700 });
  fs.writeFileSync(path.join(dir, 'config.toml'),
                   `[projects.${project}]\ntrust_level = "trusted"\n`, { mode: 0o600 });
}

// PATH[:TARGET][:ro] -> { source, target }.  Extra directories are always
// read-only: results come back through git, nothing else.
function parseMount(spec) {
  let parts = spec.split(':');
  if (parts[parts.length - 1] === 'ro') parts = parts.slice(0, -1);
  if (parts.length > 2 || !parts[0]) throw new Error(`bad mount: ${spec}`);
  const source = fs.realpathSync(parts[0]);
  const target = parts[1] || source;
  if (!target.startsWith('/')) throw new Error(`mount target must be absolute: ${target}`);
  if (/[=,]/.test(source + target)) throw new Error(`unsupported characters in mount: ${spec}`);
  return { source, target };
}

const validName = (name) => typeof name === 'string' && /^[A-Za-z0-9_][A-Za-z0-9_.-]{0,63}$/.test(name);
const LOGIN_NAME = '.login';

class Sandboxes extends EventEmitter {
  constructor({ state, launcher = guixLauncher, uiPort = null }) {
    super();
    Object.assign(this, { state, launcher, uiPort });
    this.runtime = new Map();   // name -> { status, proxy, child, pid, sessions, holds, error }
    this.sessions = new Map();  // id -> { name, session, after }
    this.creating = new Map();  // creation promise -> project
    this.removingProjects = new Set();
  }

  paths(name) {
    const dir = path.join(this.state, name);
    return { dir, meta: path.join(dir, 'meta.json'), home: path.join(dir, 'home'),
             work: path.join(dir, 'work'), run: path.join(dir, 'run'), profile: path.join(dir, 'profile'),
             manifest: path.join(dir, 'manifest.scm'), log: path.join(dir, 'log'),
             launcher: path.join(dir, 'launcher.json'), socket: path.join(dir, 'run', 'proxy.sock') };
  }

  names() {
    let entries = [];
    try { entries = fs.readdirSync(this.state); } catch { /* no state yet */ }
    return entries.filter((n) => validName(n) && fs.existsSync(this.paths(n).meta)).sort();
  }

  exists(name) { return (validName(name) || name === LOGIN_NAME) && fs.existsSync(this.paths(name).meta); }

  load(name) {
    if (!this.exists(name)) throw new Error(`no such sandbox: ${name}`);
    const meta = JSON.parse(fs.readFileSync(this.paths(name).meta, 'utf8'));
    // Issues used to be called tasks, and 'review' meant reading the code.
    if (meta.task !== undefined) { meta.issue = meta.task; delete meta.task; }
    if (meta.issue && meta.delivery === 'review') meta.delivery = 'code';
    return meta;
  }

  save(meta) {
    writeAtomic(this.paths(meta.name).meta, JSON.stringify(meta, null, 2) + '\n', 0o600);
  }

  savedSandboxes() {
    const sandboxes = [];
    for (const name of this.names()) {
      try { sandboxes.push(this.load(name)); } catch { /* unreadable metadata */ }
    }
    return sandboxes;
  }

  defaultLabel(meta, sandboxes) {
    const labels = new Set(sandboxes.filter((s) => s.project === meta.project)
      .flatMap((s) => [s.label?.toLowerCase(), s.originalLabel]));
    let number = 1;
    while (labels.has(`${meta.agent}-${number}`)) number++;
    return `${meta.agent}-${number}`;
  }

  rename(name, label) {
    const meta = this.load(name);
    if (this.savedSandboxes().some((s) => s.name !== name && s.project === meta.project
        && s.label?.toLowerCase() === label.toLowerCase())) return false;
    meta.label = label;
    this.save(meta);
    this.emit('change', name);
    return true;
  }

  rt(name) {
    if (!this.runtime.has(name)) {
      this.runtime.set(name, { status: 'stopped', sessions: new Set(), holds: 0, error: null });
    }
    return this.runtime.get(name);
  }

  // Kill containers left behind by a daemon that died.
  async cleanUp() {
    for (const name of [...this.names(), LOGIN_NAME]) {
      try {
        const { pid, start } = JSON.parse(fs.readFileSync(this.paths(name).launcher, 'utf8'));
        if (alive(pid) && startTime(pid) === start) await killTree(pid);
        fs.unlinkSync(this.paths(name).launcher);
      } catch { /* none */ }
    }
    if (fs.existsSync(this.paths(LOGIN_NAME).dir)) this.removeFiles(LOGIN_NAME);
    const sandboxes = this.savedSandboxes().sort((a, b) => (a.created || '').localeCompare(b.created || ''));
    for (const meta of sandboxes) {
      if (meta.label) continue;
      meta.label = meta.originalLabel = this.defaultLabel(meta, sandboxes);
      this.save(meta);
    }
  }

  // Create a sandbox for AGENT on the git repository of PROJECT.
  async create(options) {
    if (!config.AGENTS[options.agent]) throw new Error(`unknown agent: ${options.agent}`);
    if (options.issue && !config.AGENTS[options.agent].issue) {
      throw new Error(`${options.agent} can't be given an issue; start it and type the issue in its session`);
    }
    const repo = await gitremote.repoInfo(options.project);
    if (this.removingProjects.has(repo.top)) throw new Error('This project is being removed.');
    const creation = this.createInProject(repo, options);
    this.creating.set(creation, repo.top);
    try { return await creation; } finally { this.creating.delete(creation); }
  }

  async createInProject(repo, { agent, name, issue = null, delivery = 'review', branch = null, baseBranch = null, defaultBase = false, launchId = null,
                                env = [], mounts = [], network = true, inspect = false, manifest = null,
                                autoManifest = true, projectEnvironments = {}, packages = [], channels = null }) {
    const environment = projectEnvironments[repo.top];
    if (environment === 'none') autoManifest = false;
    if (PROJECT_MANIFESTS.includes(environment)) {
      manifest = path.join(repo.top, environment);
      if (!fs.existsSync(manifest)) throw new Error(`${environment} is missing from this project.`);
    }
    if (manifest) manifest = fs.realpathSync(manifest);
    if (defaultBase && !baseBranch) {
      const branches = await gitremote.localBranches(repo.top);
      baseBranch = ['main', 'master', repo.branch].find((candidate) => branches.includes(candidate));
      if (!baseBranch) throw new Error('The repository needs a local branch to start a sandbox.');
    }
    const projectName = path.basename(repo.top).replace(/[^A-Za-z0-9_.-]+/g, '-').replace(/^[.-]+/, '') || 'project';
    const baseName = name || `${projectName}${branch ? `-${branch.replace(/\//g, '-')}` : ''}-${agent}`;
    if (!validName(baseName)) throw new Error(`invalid name: ${baseName}`);
    for (const e of env) if (!/^[A-Za-z_][A-Za-z0-9_]*=/.test(e)) throw new Error(`bad variable: ${e}`);
    const parsedMounts = mounts.map(parseMount);
    fs.mkdirSync(this.state, { recursive: true, mode: 0o700 });
    let p;
    for (let suffix = 1; ; suffix += 1) {
      const candidate = suffix === 1 ? baseName : `${baseName}-${suffix}`;
      p = this.paths(candidate);
      try {
        fs.mkdirSync(p.dir, { mode: 0o700 });
        name = candidate;
        break;
      } catch (err) {
        if (err.code !== 'EEXIST') throw err;
        if (name) throw new Error(`sandbox ${name} already exists`);
      }
    }
    try {
      fs.mkdirSync(p.home);
      fs.mkdirSync(p.run);
      const cloned = await gitremote.cloneForSandbox({ repo, work: p.work, name, branch, baseBranch,
                                                       remoteUrl: `http://${config.REMOTE_HOST}/` });
      if (agent === 'claude') seedClaudeHome(p.home, repo.top);
      if (agent === 'codex') seedCodexHome(p.home, repo.top);
      const meta = {
        name, agent, project: repo.top, gitDir: repo.gitDir, mountpoint: repo.top,
        branch: cloned.branch, baseBranch: cloned.baseBranch, created: new Date().toISOString(), env, mounts: parsedMounts,
        ...(launchId ? { launchId } : {}),
        network, inspect, manifest,
        autoManifest: autoManifest && !manifest, packages, channels: channels ? fs.realpathSync(channels) : null,
        login: null,
        ...(issue ? { issue, delivery } : {}),
      };
      meta.label = meta.originalLabel = this.defaultLabel(meta, this.savedSandboxes());
      this.save(meta);
      audit(this.state, 'create', { sandbox: name, agent, project: repo.top, branch: cloned.branch });
      this.emit('change', name);
      return meta;
    } catch (err) {
      this.removeFiles(name);
      throw err;
    }
  }

  // A throwaway sandbox for signing in to SERVICE: no repository, no secrets,
  // only the hosts the sign-in needs.
  createLogin(service) {
    const login = config.LOGINS[service];
    if (!login) throw new Error(`no login for ${service}`);
    this.removeFiles(LOGIN_NAME);
    const p = this.paths(LOGIN_NAME);
    fs.mkdirSync(this.state, { recursive: true, mode: 0o700 });
    fs.mkdirSync(p.dir, { mode: 0o700 });
    for (const d of [p.home, p.run, p.work]) fs.mkdirSync(d);
    const meta = { name: LOGIN_NAME, agent: login.script ? 'shell' : login.agent, project: null,
                   gitDir: null, mountpoint: p.work, branch: null, created: new Date().toISOString(),
                   env: [], mounts: [], network: true, inspect: false, manifest: null, autoManifest: false,
                   packages: [], channels: null, login: service };
    this.save(meta);
    return meta;
  }

  status(name) { return this.runtime.has(name) ? this.runtime.get(name).status : 'stopped'; }

  // Start the container of NAME; resolve when it is up.
  start(name) {
    if (this.removingProjects.has(this.load(name).project)) return Promise.reject(new Error('This project is being removed.'));
    const r = this.rt(name);
    if (r.status === 'running') return Promise.resolve();
    if (r.starting) return r.starting;
    r.starting = this.boot(name, r).catch((err) => {
      r.status = 'failed';
      r.error = err.message;
      r.suggestStandardPackages = !!err.suggestStandardPackages;
      throw err;
    }).finally(() => { r.starting = null; this.emit('change', name); });
    return r.starting;
  }

  async boot(name, r) {
    const meta = this.load(name);
    const p = this.paths(name);
    r.status = 'starting';
    r.error = null;
    r.suggestStandardPackages = false;
    this.emit('change', name);
    if (Buffer.byteLength(p.socket) > 107) throw new Error(`state directory path too long for a socket: ${p.socket}`);
    const manifest = userManifest(meta);
    fs.writeFileSync(p.manifest, manifestText(meta, manifest));
    const markLaunchError = (err) => {
      if (meta.autoManifest && manifest) err.suggestStandardPackages = true;
    };
    fs.mkdirSync(p.run, { recursive: true, mode: 0o700 });
    const proxy = new Proxy({
      state: this.state, name, offline: !meta.network, inspect: meta.inspect, login: meta.login,
      agent: meta.agent, uiPort: this.uiPort,
      remote: meta.gitDir ? { gitDir: meta.gitDir, onPush: (changes) => this.pushed(name, changes) } : null,
    });
    fs.writeFileSync(path.join(p.run, 'ca.crt'), proxy.ca.certPem, { mode: 0o644 });
    for (const script of ['relay.js', 'signin.js', 'instructions.js']) {
      const copy = path.join(p.run, script);
      try { fs.unlinkSync(copy); } catch { /* first start */ }
      fs.copyFileSync(path.join(config.SANDBOX_SCRIPTS, script), copy);
      fs.chmodSync(copy, 0o644);
    }
    try { fs.unlinkSync(p.socket); } catch { /* not there */ }
    await new Promise((resolve, reject) => {
      proxy.server.once('error', reject);
      proxy.server.listen(p.socket, resolve);
    });
    const log = fs.createWriteStream(p.log);
    let started;
    try {
      started = this.launcher.start(meta, p, log);
    } catch (err) {
      proxy.server.close();
      log.end();
      markLaunchError(err);
      throw err;
    }
    const { child, ready } = started;
    fs.writeFileSync(p.launcher, JSON.stringify({ pid: child.pid, start: startTime(child.pid) }));
    Object.assign(r, { proxy, child });
    child.on('exit', (code) => {
      log.end();
      proxy.server.close();
      for (const s of r.sessions) s.kill();
      try { fs.unlinkSync(p.launcher); } catch { /* removed */ }
      const failed = r.status === 'starting' || r.status === 'failed';
      Object.assign(r, { status: failed ? 'failed' : 'stopped', proxy: null, child: null, pid: null });
      this.emit('stopped', name);
      if (failed && !r.error) r.error = `failed to start; see ${p.log}`;
      if (!meta.login) audit(this.state, 'sandbox-stop', { sandbox: name, code });
      this.emit('change', name);
    });
    try {
      r.pid = await ready;
    } catch (err) {
      r.error = err.message;
      markLaunchError(err);
      if (child.pid) await killTree(child.pid);
      else {
        log.end();
        proxy.server.close();
        try { fs.unlinkSync(p.launcher); } catch { /* removed */ }
        Object.assign(r, { proxy: null, child: null, pid: null });
      }
      throw err;
    }
    r.status = 'running';
    if (!meta.login) audit(this.state, 'sandbox-start', { sandbox: name, agent: meta.agent,
                                                          network: meta.network ? 'policy' : 'none' });
  }

  async stop(name) {
    const r = this.runtime.get(name);
    if (r && r.starting) await r.starting.catch(() => {});
    if (!r || !r.child) return false;
    const exited = new Promise((resolve) => r.child.once('exit', resolve));
    await killTree(r.child.pid);
    await exited;
    return true;
  }

  sessionEnvironment(meta, extra = []) {
    const vars = {};
    const set = (line) => { const i = line.indexOf('='); if (i > 0) vars[line.slice(0, i)] = line.slice(i + 1); };
    let profile = '';
    try { profile = fs.readlinkSync(this.paths(meta.name).profile); } catch { /* not built */ }
    Object.assign(vars, {
      HOME: process.env.HOME, GUIX_ENVIRONMENT: profile, GBX_SANDBOX: meta.name,
      TERM: 'xterm-256color', COLORTERM: 'truecolor',
    });
    for (const v of ['USER', 'LOGNAME', 'LANG', 'LC_ALL', 'LANGUAGE']) if (process.env[v]) vars[v] = process.env[v];
    sessionEnv(this.state, meta.login || '', meta.agent).forEach(set);
    Object.assign(vars, this.launcher.env(meta, this.paths(meta.name)));
    meta.env.forEach(set);
    extra.forEach(set);
    return vars;
  }

  // Start COMMAND (default: the agent with ARGS) in NAME on a new terminal.
  async session(name, { command = null, args = [], issue = null, workdir = null, env = [], cols, rows } = {}) {
    const meta = this.load(name);
    await this.start(name);
    const r = this.rt(name);
    const p = this.paths(name);
    const login = meta.login ? config.LOGINS[meta.login] : null;
    if (meta.agent === 'codex' && !meta.login) seed(this.state, 'codex', p.home);
    if (!command && issue) command = config.issueCommand(meta.agent, issue);
    if (!command) {
      command = login && login.script ? ['node', `/run/gbx/${login.script}`, meta.login]
        : config.agentCommand(meta.agent, login ? login.args : args);
    }
    const inside = workdir || this.launcher.workdir(meta, p);
    let log = null;
    if (login) {
      log = path.join(p.dir, 'typescript');
      fs.writeFileSync(log, '', { mode: 0o600 });
      if (login.wide) cols = 500;
    }
    const agent = meta.project && meta.agent !== 'shell' &&
      path.basename(command[0]) === config.AGENTS[meta.agent].command ? meta.agent : '';
    const session = new Session({ argv: this.launcher.sessionArgv(r.pid, inside, command, agent),
                                  env: this.sessionEnvironment(meta, env), cols, rows,
                                  label: command.join(' '), log });
    const entry = { name, session, after: null };
    this.sessions.set(session.id, entry);
    r.sessions.add(session);
    if (!meta.login) audit(this.state, 'session-start', { sandbox: name, session: session.id,
                                                          command: session.label });
    session.on('exit', async (code) => {
      r.sessions.delete(session);
      if (!meta.login) audit(this.state, 'session-end', { sandbox: name, session: session.id, code });
      entry.after = await this.afterSession(name, meta).catch((err) => ({ error: err.message }));
      this.emit('change', name);
      setTimeout(() => this.sessions.delete(session.id), 10 * 60e3).unref();
    });
    this.emit('change', name);
    return session;
  }

  // When a session ends: store a login's credential, or push the clone; then
  // stop the sandbox if nothing else uses it.
  async afterSession(name, meta) {
    const r = this.rt(name);
    const p = this.paths(name);
    let after = {};
    if (meta.login) {
      after.stored = loginToken(this.state, meta.login, path.join(p.dir, 'typescript'), p.home) === 0;
    } else if (r.status === 'running') {
      after = await this.push(name);
    }
    if (r.sessions.size === 0 && r.holds === 0) {
      await this.stop(name);
      if (meta.login) this.removeFiles(LOGIN_NAME);
    }
    return after;
  }

  // Push the clone's branches to your repository, from inside the sandbox.
  async push(name) {
    const meta = this.load(name);
    const r = this.rt(name);
    if (r.status !== 'running' || !meta.gitDir) return { pushed: [] };
    const inside = this.launcher.workdir(meta, this.paths(name));
    const argv = this.launcher.sessionArgv(r.pid, inside, ['sh', '-c', gitremote.PUSH_SCRIPT, 'gbx-push',
                                                           inside, name]);
    r.pushes = [];
    const output = await new Promise((resolve) => {
      const child = spawn(argv[0], argv.slice(1), { env: this.sessionEnvironment(meta), detached: true,
                                                    stdio: ['ignore', 'pipe', 'pipe'] });
      let out = '';
      const add = (c) => { if (out.length < 8192) out += c; };
      child.stdout.on('data', add);
      child.stderr.on('data', add);
      const timer = setTimeout(() => { try { process.kill(-child.pid, 'SIGKILL'); } catch { /* gone */ } }, 120e3);
      child.on('close', () => { clearTimeout(timer); resolve(out.trim()); });
      child.on('error', (err) => { clearTimeout(timer); resolve(err.message); });
    });
    const pushed = r.pushes;
    r.pushes = null;
    return { pushed, output };
  }

  // Called by the git remote after a push.
  pushed(name, changes) {
    const r = this.rt(name);
    if (r.pushes) r.pushes.push(...changes);
    audit(this.state, 'push', { sandbox: name, changes });
    this.emit('push', name);
    this.emit('change', name);
  }

  removeFiles(name) {
    const dir = this.paths(name).dir;
    if (!fs.existsSync(dir)) return;
    // npm leaves read-only directories behind.
    const writable = (d) => {
      for (const e of fs.readdirSync(d, { withFileTypes: true })) {
        if (e.isDirectory() && !e.isSymbolicLink()) {
          const p = path.join(d, e.name);
          try { fs.chmodSync(p, 0o700); } catch { /* not ours */ }
          writable(p);
        }
      }
    };
    try { fs.chmodSync(dir, 0o700); writable(dir); } catch { /* best effort */ }
    fs.rmSync(dir, { recursive: true, force: true });
  }

  // Remove NAME and its clone.  Its branches in your repository stay.
  async remove(name) {
    this.load(name);
    await this.stop(name);
    this.removeFiles(name);
    this.runtime.delete(name);
    audit(this.state, 'rm', { sandbox: name });
    this.emit('change', name);
  }

  async removeProject(project) {
    if (this.removingProjects.has(project)) return false;
    this.removingProjects.add(project);
    try {
      await Promise.allSettled([...this.creating].filter(([, path]) => path === project).map(([creation]) => creation));
      for (const meta of this.savedSandboxes()) {
        if (meta.project === project) await this.remove(meta.name);
      }
      return true;
    } finally {
      this.removingProjects.delete(project);
    }
  }

  // Give an agent of NAME your feedback: typed into its session if one is
  // open, else it starts again on the feedback.
  async sendBack(name, text) {
    const meta = this.load(name);
    const r = this.rt(name);
    const live = [...r.sessions].filter((s) => s.running && !s.kind).pop();
    if (meta.merged) {
      delete meta.merged;
      this.save(meta);
    }
    audit(this.state, 'send-back', { sandbox: name });
    if (live) {
      live.lastOutput = Date.now();
      live.write(`\x1b[200~${text}\x1b[201~\r`);
      this.emit('change', name);
      return live;
    }
    return this.session(name, { issue: `Continue the previous issue. Feedback on your work:\n${text}` });
  }

  // How many issues of PROJECT an agent is busy with.
  working(project) {
    let n = 0;
    for (const name of this.names()) {
      const meta = this.load(name);
      const r = this.runtime.get(name);
      if (!meta.issue || meta.project !== project || !r) continue;
      if (r.status === 'starting' || ([...r.sessions].some((s) => !s.kind) && !this.idle(name))) n++;
    }
    return n;
  }

  // Whether a session of NAME is running and has been quiet for a while: the
  // agent has finished its turn and waits for you.
  idle(name) {
    const r = this.runtime.get(name);
    const running = r ? [...r.sessions].filter((s) => !s.kind) : [];
    return running.length > 0 && running.every((s) => Date.now() - s.lastOutput >= IDLE_AFTER);
  }

  // Where an issue stands: working, waiting (for you), review (it has changes
  // for you), merging, merged, or stopped.
  issueState(name, meta, branches) {
    const r = this.runtime.get(name);
    const active = !!r && [...r.sessions].some((s) => !s.kind);
    const done = !active || this.idle(name);
    const automatic = meta.delivery === 'merge';
    const pending = branches.some((b) => b.ahead > 0 && b.branch !== 'wip');
    if (r?.status === 'failed') return 'failed';
    if (pending && (automatic || done)) {
      return automatic && !r?.note ? 'merging' : 'review';
    }
    if (meta.merged && !pending) return 'merged';
    if (active) return done ? 'waiting' : 'working';
    return 'stopped';
  }

  async summary(name) {
    const meta = this.load(name);
    const r = this.runtime.get(name);
    let branches = [];
    let baseTip = null;
    if (meta.project && fs.existsSync(meta.project)) {
      try {
        baseTip = await gitremote.baseTip(meta.project, meta.baseBranch);
        branches = await gitremote.branches(meta.project, name, baseTip);
      } catch { /* repository gone */ }
    }
    return {
      name, label: meta.label || name, agent: meta.agent, project: meta.project, branch: meta.branch, baseBranch: meta.baseBranch || null,
      baseTip, created: meta.created,
      ...(meta.launchId ? { launchId: meta.launchId } : {}),
      network: meta.network, inspect: meta.inspect, mounts: meta.mounts, packages: meta.packages,
      manifest: userManifest(meta), status: this.status(name), error: r ? r.error : null,
      ...(r?.suggestStandardPackages ? { suggestStandardPackages: true } : {}),
      sessions: r ? [...r.sessions].map((s) => s.summary()) : [], branches,
      ...(meta.issue ? { issue: meta.issue, delivery: meta.delivery, state: this.issueState(name, meta, branches),
                        note: r?.note || null } : {}),
      loggedIn: loggedIn(this.state, meta),
    };
  }
}

// Whether the agent of META has credentials, or needs a login.
function loggedIn(state, meta) {
  const found = Object.values(config.LOGINS).find((l) => l.agent === meta.agent);
  if (!found) return true;
  const secrets = loadSecrets(state);
  return found.secrets.some((s) => secrets[s]) ||
    meta.env.some((e) => found.env.some((v) => e.startsWith(`${v}=`)));
}

module.exports = { IDLE_AFTER, Sandboxes, guixLauncher, manifestText, parseMount, validName, LOGIN_NAME, SESSION_SCRIPT, PROJECT_MANIFESTS,
                   which, loggedIn };
