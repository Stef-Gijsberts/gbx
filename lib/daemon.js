// lib/daemon.js -- gbxd: runs the sandboxes, their proxies and terminals, and
// serves its API to the gbx command (on a Unix socket) and to the UI (on
// localhost).
// SPDX-License-Identifier: MIT
//
// The UI is how gbx is used: it starts sandboxes, stores secrets, merges into
// your repository and opens the network, so whatever drives it controls gbx.  It only answers:
//   - on 127.0.0.1, with a Host header naming that address (no DNS rebinding);
//   - with a cookie holding a random token, set by the link 'gbx ui' opens;
//   - for changes, with a JSON body and the UI's own Origin (no cross-site
//     requests);
// and its pages run only their own scripts (Content-Security-Policy), and put
// what sandboxes write (branch names, commit messages, hosts) into the page as
// text, never as markup.  Sandboxes cannot reach it: the proxy refuses its port.
'use strict';
const crypto = require('node:crypto');
const fs = require('node:fs');
const http = require('node:http');
const os = require('node:os');
const path = require('node:path');
const config = require('./config');
const gitremote = require('./gitremote');
const { audit, auditFile } = require('./audit');
const { addRules } = require('./commands');
const { PRESETS } = require('./services');
const { Delivery } = require('./delivery');
const { Artifacts } = require('./artifact');
const { Backlog, projectSettings } = require('./backlog');
const issues = require('./issues');
const { Sandboxes, LOGIN_NAME, PROJECT_MANIFESTS } = require('./sandbox');
const { SERVICES } = require('./services');
const { loadPolicy, loadSecrets, policyFile, savePolicy, saveSecrets,
        loadProjectEnvironments, saveProjectEnvironments, loadProjectSettings, saveProjectSettings } = require('./store');

const IDLE = Number(process.env.GBX_IDLE || 15 * 60) * 1000;
const MAX_BODY = 1024 * 1024;

const STATIC = {
  '/': ['index.html', 'text/html; charset=utf-8'],
  '/app.js': ['app.js', 'text/javascript; charset=utf-8'],
  '/style.css': ['style.css', 'text/css; charset=utf-8'],
  '/vendor/xterm.js': ['vendor/xterm.js', 'text/javascript; charset=utf-8'],
  '/vendor/xterm.css': ['vendor/xterm.css', 'text/css; charset=utf-8'],
  '/vendor/addon-fit.js': ['vendor/addon-fit.js', 'text/javascript; charset=utf-8'],
};

const SECURITY_HEADERS = {
  // xterm.js sets styles from script; scripts and connections stay our own.
  'Content-Security-Policy': "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; " +
    "connect-src 'self'; img-src 'self' data:; font-src 'self'; base-uri 'none'; form-action 'none'; " +
    "frame-ancestors 'none'; frame-src http://localhost:*",
  'X-Content-Type-Options': 'nosniff',
  'Referrer-Policy': 'no-referrer',
  'Cross-Origin-Opener-Policy': 'same-origin',
  'Cross-Origin-Resource-Policy': 'same-origin',
  'Cache-Control': 'no-store',
};

class HttpError extends Error {
  constructor(status, message) { super(message); this.status = status; }
}

function readBody(req) {
  return new Promise((resolve, reject) => {
    const chunks = [];
    let size = 0;
    req.on('data', (c) => {
      size += c.length;
      if (size > MAX_BODY) { reject(new HttpError(413, 'request too large')); req.destroy(); } else chunks.push(c);
    });
    req.on('end', () => {
      const text = Buffer.concat(chunks).toString('utf8');
      if (!text) return resolve({});
      try { resolve(JSON.parse(text)); } catch { reject(new HttpError(400, 'bad JSON')); }
    });
    req.on('error', reject);
  });
}

function send(res, status, body) {
  const data = JSON.stringify(body);
  res.writeHead(status, { ...SECURITY_HEADERS, 'Content-Type': 'application/json',
                          'Content-Length': Buffer.byteLength(data) });
  res.end(data);
}

function readJsonLines(file, keep) {
  let text;
  try { text = fs.readFileSync(file, 'utf8'); } catch { return []; }
  const out = [];
  for (const line of text.split('\n')) {
    if (!line) continue;
    try { const e = JSON.parse(line); if (keep(e)) out.push(e); } catch { /* torn line */ }
  }
  return out;
}

class Daemon {
  constructor({ state, launcher, uiPort = null }) {
    this.state = state;
    this.lastActivity = Date.now();
    this.ui = this.loadUi(uiPort);
    this.sandboxes = new Sandboxes({ state, launcher, uiPort: this.ui.port });
    this.delivery = new Delivery(this.sandboxes, state);
    this.artifacts = new Artifacts(this.sandboxes);
    this.backlog = new Backlog({ sandboxes: this.sandboxes, state, notify: () => this.notify(),
                                start: (item) => this.startIssue(item) });
    this.streams = new Set();
  }

  loadUi(port) {
    const file = path.join(this.state, 'ui.json');
    let saved = {};
    try { saved = JSON.parse(fs.readFileSync(file, 'utf8')); } catch { /* first run */ }
    const ui = { port: port ?? saved.port ?? 0, token: saved.token || crypto.randomBytes(24).toString('base64url') };
    this.uiFile = file;
    return ui;
  }

  saveUi() {
    fs.writeFileSync(this.uiFile, JSON.stringify(this.ui) + '\n', { mode: 0o600 });
  }

  uiUrl(page = '') {
    return `http://127.0.0.1:${this.ui.port}/login?token=${this.ui.token}${page ? `&page=${encodeURIComponent(page)}` : ''}`;
  }

  async listen() {
    fs.mkdirSync(this.state, { recursive: true, mode: 0o700 });
    await this.sandboxes.cleanUp();
    const socket = path.join(this.state, 'gbxd.sock');
    try { fs.unlinkSync(socket); } catch { /* not there */ }
    this.unix = http.createServer((req, res) => this.handle(req, res, true));
    await new Promise((resolve, reject) => {
      this.unix.once('error', reject);
      this.unix.listen(socket, resolve);
    });
    fs.chmodSync(socket, 0o600);
    this.socket = socket;
    this.web = http.createServer((req, res) => this.handle(req, res, false));
    await new Promise((resolve, reject) => {
      const tryListen = (port) => {
        this.web.once('error', (err) => {
          if (err.code === 'EADDRINUSE' && port !== 0) tryListen(0); else reject(err);
        });
        this.web.listen(port, '127.0.0.1', resolve);
      };
      tryListen(this.ui.port);
    });
    this.ui.port = this.web.address().port;
    this.sandboxes.uiPort = this.ui.port;
    this.saveUi();
    this.sandboxes.on('change', () => this.notify());
    this.idleTimer = setInterval(() => this.idleCheck(), 30e3);
    this.idleTimer.unref();
    audit(this.state, 'daemon-start', { version: config.VERSION, ui: this.ui.port });
  }

  idleCheck() {
    if (!this.busy() && this.streams.size === 0 && Date.now() - this.lastActivity > IDLE) this.close().then(() => process.exit(0));
  }

  busy() {
    return this.sandboxes.creating.size > 0 || this.sandboxes.removingProjects.size > 0 ||
      [...this.sandboxes.runtime.values()].some((r) => r.status !== 'stopped' && r.status !== 'failed');
  }

  async close() {
    this.closing = true;
    clearInterval(this.idleTimer);
    this.delivery.close();
    this.backlog.close();
    await this.artifacts.close();
    for (const name of this.sandboxes.runtime.keys()) await this.sandboxes.stop(name).catch(() => {});
    for (const s of this.streams) s.end();
    await new Promise((r) => (this.unix ? this.unix.close(r) : r()));
    await new Promise((r) => (this.web ? this.web.close(r) : r()));
    try { fs.unlinkSync(this.socket); } catch { /* gone */ }
  }

  // UI clients listen for changes on /api/events, and reload what they show.
  notify() {
    for (const s of this.streams) { if (s.events) s.write('event: change\ndata: {}\n\n'); }
  }

  // The UI's checks, before anything else.
  checkWeb(req, url) {
    const allowedHosts = [`127.0.0.1:${this.ui.port}`, `localhost:${this.ui.port}`];
    if (!allowedHosts.includes(req.headers.host)) throw new HttpError(403, 'wrong host');
    if (url.pathname === '/login') return 'login';
    const cookie = /(?:^|;\s*)gbx_token=([A-Za-z0-9_-]+)/.exec(req.headers.cookie || '');
    const given = Buffer.from(cookie ? cookie[1] : '');
    const token = Buffer.from(this.ui.token);
    if (given.length !== token.length || !crypto.timingSafeEqual(given, token)) {
      throw new HttpError(401, "not signed in: run 'gbx ui' to open the UI");
    }
    if (req.method !== 'GET' && req.method !== 'HEAD') {
      const origins = allowedHosts.map((h) => `http://${h}`);
      if (!origins.includes(req.headers.origin)) throw new HttpError(403, 'wrong origin');
      if (!/^application\/json\b/.test(req.headers['content-type'] || '')) {
        throw new HttpError(415, 'expected JSON');
      }
    }
    return 'ok';
  }

  async handle(req, res, trusted) {
    this.lastActivity = Date.now();
    let url;
    try { url = new URL(req.url, 'http://gbx'); } catch { return send(res, 400, { error: 'bad URL' }); }
    try {
      if (!trusted) {
        if (this.checkWeb(req, url) === 'login') return this.login(req, res, url);
        if (req.method === 'GET' && STATIC[url.pathname]) return this.static(res, url.pathname);
      }
      if (!url.pathname.startsWith('/api/')) throw new HttpError(404, 'not found');
      await this.api(req, res, url, trusted);
    } catch (err) {
      if (res.headersSent) { res.destroy(); return; }
      send(res, err.status || 500, {
        error: err.message, ...(err.suggestStandardPackages ? { suggestStandardPackages: true } : {}),
      });
    }
  }

  login(req, res, url) {
    const given = Buffer.from(url.searchParams.get('token') || '');
    const token = Buffer.from(this.ui.token);
    if (given.length !== token.length || !crypto.timingSafeEqual(given, token)) {
      throw new HttpError(401, "invalid link: run 'gbx ui' again");
    }
    const project = url.searchParams.get('project');
    const location = project ? `/#${new URLSearchParams({ project })}` : '/';
    res.writeHead(303, { ...SECURITY_HEADERS, Location: location,
                         'Set-Cookie': `gbx_token=${this.ui.token}; HttpOnly; SameSite=Strict; Path=/` });
    res.end();
  }

  static(res, pathname) {
    const [file, type] = STATIC[pathname];
    let data;
    try { data = fs.readFileSync(path.join(config.UI_DIR, file)); } catch {
      throw new HttpError(404, `missing ${file}`);
    }
    res.writeHead(200, { ...SECURITY_HEADERS, 'Content-Type': type, 'Content-Length': data.length });
    res.end(data);
  }

  session(id) {
    const entry = this.sandboxes.sessions.get(id);
    if (!entry) throw new HttpError(404, `no such session: ${id}`);
    return entry;
  }

  sandbox(name) {
    if (!this.sandboxes.exists(name) || name === LOGIN_NAME) throw new HttpError(404, `no such sandbox: ${name}`);
    return this.sandboxes.load(name);
  }

  async api(req, res, url, trusted) {
    const parts = url.pathname.split('/').slice(2).map(decodeURIComponent);
    // /sandboxes/NAME/... and /sessions/ID/...: the second part is a parameter.
    const param = ['sandboxes', 'sessions', 'backlog'].includes(parts[0]);
    const route = `${req.method} /${parts.map((p, i) => (param && i === 1 ? ':' : p)).join('/')}`;
    const body = ['POST', 'PUT', 'DELETE'].includes(req.method) ? await readBody(req) : {};
    if (this.closing && req.method === 'POST') throw new HttpError(503, 'gbxd is shutting down');
    const strings = (v) => (Array.isArray(v) ? v.map(String).filter(Boolean) : []);
    const unixOnly = () => { if (!trusted) throw new HttpError(403, 'only from the gbx command'); };
    const sb = this.sandboxes;
    switch (route) {
      case 'GET /info':
        return send(res, 200, { version: config.VERSION, state: this.state, pid: process.pid, home: os.homedir(),
                                ...(trusted ? { revision: config.DAEMON_REVISION, busy: this.busy() } : {}),
                                ui: trusted ? this.uiUrl() : null, agents: Object.keys(config.AGENTS),
                                issues: Object.keys(config.AGENTS).filter((a) => config.AGENTS[a].issue),
                                logins: Object.fromEntries(Object.entries(config.LOGINS).map(([k, l]) =>
                                  [k, { label: l.label, hint: l.hint || null, agent: l.agent, secrets: l.secrets, cols: l.wide ? 500 : 200 }])) });
      case 'POST /shutdown':
        unixOnly();
        if (body.ifIdle && this.busy()) throw new HttpError(409, 'an agent or sign-in is still running');
        send(res, 200, { ok: true });
        return this.close().then(() => process.exit(0));
      case 'GET /sandboxes':
        return send(res, 200, await Promise.all(sb.names().map((n) => this.summary(n))));
      case 'POST /sandboxes': {
        const meta = await sb.create({
          agent: body.agent, project: body.project, name: body.name || null, branch: body.branch || null,
          baseBranch: typeof body.baseBranch === 'string' ? body.baseBranch : null,
          defaultBase: body.defaultBase === true,
          launchId: typeof body.launchId === 'string' && /^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/i.test(body.launchId)
            ? body.launchId : null,
          env: strings(body.env), mounts: strings(body.mounts),
          network: body.network !== false, inspect: !!body.inspect,
          manifest: body.manifest ? String(body.manifest) : null, autoManifest: body.autoManifest !== false,
          projectEnvironments: body.manifest || Object.hasOwn(body, 'autoManifest') ? {} : loadProjectEnvironments(this.state),
          packages: strings(body.packages), channels: body.channels ? String(body.channels) : null,
        });
        return send(res, 201, await this.summary(meta.name));
      }
      case 'GET /sandboxes/:':
        this.sandbox(parts[1]);
        return send(res, 200, await this.summary(parts[1]));
      case 'DELETE /sandboxes/:':
        this.sandbox(parts[1]);
        await sb.remove(parts[1]);
        return send(res, 200, { ok: true });
      case 'POST /sandboxes/:/rename': {
        this.sandbox(parts[1]);
        const label = typeof body.label === 'string' ? body.label.trim() : '';
        if (!label || /[\u0000-\u001f\u007f]/u.test(label)) throw new HttpError(400, 'Enter a sandbox name.');
        if (!sb.rename(parts[1], label)) throw new HttpError(409, 'That name is already in use in this project.');
        return send(res, 200, { label });
      }
      case 'POST /sandboxes/:/start':
        this.sandbox(parts[1]);
        await sb.start(parts[1]);
        return send(res, 200, await sb.summary(parts[1]));
      case 'POST /sandboxes/:/stop':
        this.sandbox(parts[1]);
        if (sb.status(parts[1]) === 'running') await sb.push(parts[1]);
        return send(res, 200, { stopped: await sb.stop(parts[1]) });
      case 'POST /sandboxes/:/push': {
        this.sandbox(parts[1]);
        if (sb.status(parts[1]) !== 'running') throw new HttpError(409, `${parts[1]} is not running`);
        return send(res, 200, await sb.push(parts[1]));
      }
      case 'POST /sandboxes/:/sessions': {
        this.sandbox(parts[1]);
        const s = await sb.session(parts[1], {
          command: Array.isArray(body.command) && body.command.length ? body.command.map(String) : null,
          args: Array.isArray(body.args) ? body.args.map(String) : [],
          workdir: trusted && body.workdir ? String(body.workdir) : null,
          env: strings(body.env),
          cols: body.cols, rows: body.rows,
        });
        return send(res, 201, s.summary());
      }
      case 'GET /backlog': return send(res, 200, this.backlog.list());
      case 'POST /backlog': {
        const project = (await this.projects()).find((p) => p.path === body.project);
        if (!project || project.missing) throw new HttpError(404, 'No such project.');
        const text = typeof body.text === 'string' ? body.text.trim() : '';
        if (!text || text.length > 20000) throw new HttpError(400, 'Describe the issue.');
        const item = this.backlog.add(project.path, { text, delivery: body.delivery, agent: body.agent });
        this.notify();
        return send(res, 201, item);
      }
      case 'POST /backlog/:': {
        const item = this.backlog.update(parts[1], { text: body.text, delivery: body.delivery, agent: body.agent });
        if (!item) throw new HttpError(404, 'No such issue.');
        this.notify();
        return send(res, 200, item);
      }
      case 'DELETE /backlog/:':
        if (!this.backlog.remove(parts[1])) throw new HttpError(404, 'No such issue.');
        this.notify();
        return send(res, 200, { ok: true });
      case 'POST /sandboxes/:/accept': {
        if (!this.sandbox(parts[1]).issue) throw new HttpError(400, 'Only issues can be accepted.');
        const result = await this.delivery.land(parts[1], body.force === true);
        this.notify();
        return send(res, result.ok ? 200 : 409, result);
      }
      case 'POST /sandboxes/:/send-back': {
        if (!this.sandbox(parts[1]).issue) throw new HttpError(400, 'Only issues can be sent back.');
        const text = typeof body.text === 'string' ? body.text.trim() : '';
        if (!text || text.length > 20000) throw new HttpError(400, 'Write what should change.');
        await sb.sendBack(parts[1], issues.feedback(text, this.sandbox(parts[1]).delivery));
        return send(res, 200, { ok: true });
      }
      case 'POST /projects/settings': {
        const project = (await this.projects()).find((p) => p.path === body.path);
        if (!project) throw new HttpError(404, 'No such project.');
        if (!issues.DELIVERIES.includes(body.delivery)) throw new HttpError(400, 'Choose how to review issues.');
        if (!config.AGENTS[body.agent]?.issue) throw new HttpError(400, 'Choose an agent that can take issues.');
        const parallel = Number(body.parallel);
        if (!Number.isInteger(parallel) || parallel < 1 || parallel > 8) throw new HttpError(400, 'Agents at a time: 1 to 8.');
        const all = loadProjectSettings(this.state);
        all[project.path] = { delivery: body.delivery, agent: body.agent, parallel, paused: body.paused === true };
        saveProjectSettings(this.state, all);
        this.backlog.kick();
        this.notify();
        return send(res, 200, all[project.path]);
      }
      case 'GET /sandboxes/:/diff': {
        const meta = this.sandbox(parts[1]);
        const branch = url.searchParams.get('branch') || meta.branch || 'main';
        return send(res, 200, await gitremote.diff(meta.project, parts[1], branch, meta.baseBranch));
      }
      case 'POST /sandboxes/:/merge': {
        this.sandbox(parts[1]);
        const result = await this.delivery.landBranch(parts[1], String(body.branch || ''));
        this.notify();
        return send(res, result.ok ? 200 : 409, result);
      }
      case 'POST /sandboxes/:/delete-branch': {
        const meta = this.sandbox(parts[1]);
        await gitremote.deleteBranch(meta.project, parts[1], String(body.branch || ''));
        audit(this.state, 'delete-branch', { sandbox: parts[1], branch: body.branch });
        this.notify();
        return send(res, 200, { ok: true });
      }
      case 'GET /sessions/:':
        return send(res, 200, this.sessionInfo(parts[1]));
      case 'GET /sessions/:/stream':
        return this.stream(req, res, this.session(parts[1]).session);
      case 'POST /sessions/:/input': {
        const { session } = this.session(parts[1]);
        if (typeof body.data !== 'string' || body.data.length > 65536) throw new HttpError(400, 'bad input');
        // binary: each character is one byte (xterm's legacy mouse reports).
        session.write(body.binary ? Buffer.from(body.data, 'latin1') : body.data);
        return send(res, 200, { ok: true });
      }
      case 'POST /sessions/:/resize': {
        const { session } = this.session(parts[1]);
        return send(res, 200, { ok: await session.resize(body.cols, body.rows) });
      }
      case 'POST /sessions/:/kill':
        this.session(parts[1]).session.kill();
        return send(res, 200, { ok: true });
      case 'POST /login': {
        if (!config.LOGINS[body.service]) throw new HttpError(400, `no login for ${body.service}`);
        if (sb.status(LOGIN_NAME) !== 'stopped') throw new HttpError(409, 'another login is running');
        sb.createLogin(body.service);
        const s = await sb.session(LOGIN_NAME, { cols: body.cols, rows: body.rows });
        return send(res, 201, s.summary());
      }
      // Projects: git repositories you added, and those with sandboxes.
      case 'GET /projects': return send(res, 200, await this.projects());
      case 'GET /projects/branches': {
        const project = url.searchParams.get('path');
        if (!project) throw new HttpError(400, 'choose a Git repository first');
        try {
          return send(res, 200, await gitremote.projectBranches(project));
        } catch (err) {
          throw new HttpError(400, err.message);
        }
      }
      case 'POST /projects': {
        let repo;
        try { repo = await gitremote.repoInfo(path.resolve(String(body.path || ''))); } catch (err) {
          throw new HttpError(400, err.message);
        }
        const saved = this.savedProjects();
        if (!saved.includes(repo.top)) this.saveProjects([...saved, repo.top]);
        const hidden = this.savedProjects('hidden-projects.json');
        if (hidden.includes(repo.top)) this.saveProjects(hidden.filter((p) => p !== repo.top), 'hidden-projects.json');
        this.notify();
        return send(res, 200, { path: repo.top });
      }
      case 'POST /projects/remove': {
        const project = String(body.path || '');
        if (!path.isAbsolute(project)) throw new HttpError(400, 'choose a project first');
        if (body.deleteSandboxes === true && !await sb.removeProject(project)) {
          throw new HttpError(409, 'This project is being removed.');
        }
        if (body.deleteSandboxes === true) {
          for (const item of this.backlog.items()) if (item.project === project) this.backlog.remove(item.id);
          const settings = loadProjectSettings(this.state);
          if (Object.hasOwn(settings, project)) { delete settings[project]; saveProjectSettings(this.state, settings); }
          const environments = loadProjectEnvironments(this.state);
          if (Object.hasOwn(environments, project)) {
            delete environments[project];
            saveProjectEnvironments(this.state, environments);
          }
        }
        this.saveProjects([...this.savedProjects('hidden-projects.json'), project], 'hidden-projects.json');
        this.notify();
        return send(res, 200, { ok: true });
      }
      case 'POST /projects/environment': {
        const project = (await this.projects()).find((p) => p.path === body.path);
        if (!project) throw new HttpError(404, 'No such project.');
        if (!['automatic', 'none', ...project.manifests].includes(body.environment)) {
          throw new HttpError(400, 'Choose an environment available in this project.');
        }
        const environments = loadProjectEnvironments(this.state);
        if (body.environment === 'automatic') delete environments[project.path];
        else environments[project.path] = body.environment;
        saveProjectEnvironments(this.state, environments);
        this.notify();
        return send(res, 200, { environment: body.environment });
      }
      // Folders, for choosing a project: names only.
      case 'GET /browse': return send(res, 200, this.browse(url.searchParams.get('path') || os.homedir()));
      case 'GET /repositories': {
        const home = os.homedir();
        const outside = url.searchParams.get('scope') === 'outside';
        const excluded = outside ? [home, '/dev', '/proc', '/sys', '/run', '/gnu/store', '/nix/store',
          '/var/cache', '/var/lib/docker', '/var/lib/containers'] : [];
        const result = await this.findRepositories(outside ? path.parse(home).root : home, res, excluded);
        if (!res.destroyed) return send(res, 200, result);
        return;
      }
      case 'GET /network':
        return send(res, 200, this.network(url.searchParams.get('sandbox'), Number(url.searchParams.get('limit')) || 200));
      case 'GET /audit':
        return send(res, 200, this.auditEntries(url.searchParams.get('sandbox'), Number(url.searchParams.get('limit')) || 200));
      case 'GET /policy': {
        const policy = loadPolicy(this.state);
        return send(res, 200, { default: policy.default, rules: policy.rules || [], presets: Object.keys(PRESETS),
                                hosts: PRESETS[policy.default], exists: fs.existsSync(policyFile(this.state)) });
      }
      case 'POST /policy/reset':
        try { fs.unlinkSync(policyFile(this.state)); } catch { /* none */ }
        audit(this.state, 'policy-reset');
        this.notify();
        return send(res, 200, { ok: true });
      // Which services have a secret; never the secrets themselves.
      case 'GET /secrets': {
        const secrets = loadSecrets(this.state);
        return send(res, 200, Object.entries(SERVICES).map(([service, info]) => ({
          service, set: !!secrets[service], env: info.env, hosts: info.hosts,
          structured: !!info.structured, login: !!config.LOGINS[service] })));
      }
      case 'POST /secrets': {
        const service = String(body.service);
        if (!SERVICES[service]) throw new HttpError(400, `unknown service: ${service}`);
        if (SERVICES[service].structured) throw new HttpError(400, `${service} cannot be set by hand; log in instead`);
        const value = typeof body.value === 'string' ? body.value.trim() : '';
        if (!value) throw new HttpError(400, 'empty secret, nothing stored');
        if (/\s/.test(value)) throw new HttpError(400, 'secret contains whitespace');
        saveSecrets(this.state, { ...loadSecrets(this.state), [service]: value });
        audit(this.state, 'secret-set', { service });
        this.notify();
        return send(res, 200, { ok: true });
      }
      case 'POST /secrets/remove': {
        const service = String(body.service);
        if (!SERVICES[service]) throw new HttpError(400, `unknown service: ${service}`);
        const secrets = loadSecrets(this.state);
        delete secrets[service];
        saveSecrets(this.state, secrets);
        audit(this.state, 'secret-rm', { services: [service] });
        this.notify();
        return send(res, 200, { ok: true });
      }
      case 'POST /policy/rules': {
        const sandbox = body.sandbox ? String(body.sandbox) : null;
        if (sandbox) this.sandbox(sandbox);
        const resources = (Array.isArray(body.resources) ? body.resources : [body.resource]).map(String);
        let added;
        try { added = addRules(this.state, body.action === 'deny' ? 'deny' : 'allow', resources, sandbox); } catch (err) {
          throw new HttpError(400, err.message);
        }
        this.notify();
        return send(res, 200, added);
      }
      case 'POST /policy/remove-rule': {
        const policy = loadPolicy(this.state);
        const rules = (policy.rules || []).filter((r) => r.id !== body.id);
        savePolicy(this.state, { ...policy, rules });
        audit(this.state, 'policy-rm', { id: body.id });
        this.notify();
        return send(res, 200, { ok: true });
      }
      case 'POST /policy/default': {
        if (!PRESETS[body.preset]) throw new HttpError(400, `unknown preset: ${body.preset}`);
        savePolicy(this.state, { ...loadPolicy(this.state), default: body.preset });
        audit(this.state, 'policy-default', { preset: body.preset });
        this.notify();
        return send(res, 200, { ok: true });
      }
      case 'GET /events': {
        res.writeHead(200, { ...SECURITY_HEADERS, 'Content-Type': 'text/event-stream' });
        res.write(': gbx\n\n');
        res.events = true;
        this.streams.add(res);
        req.socket.setTimeout(0);
        const ping = setInterval(() => res.write(': ping\n\n'), 25e3);
        res.on('close', () => { clearInterval(ping); this.streams.delete(res); });
        return undefined;
      }
      default:
        throw new HttpError(404, `no such API: ${route}`);
    }
  }

  sessionInfo(id) {
    const { name, session, after } = this.session(id);
    return { ...session.summary(), sandbox: name, after };
  }

  // A session's output as server-sent events, starting with what it printed
  // lately.
  stream(req, res, session) {
    res.writeHead(200, { ...SECURITY_HEADERS, 'Content-Type': 'text/event-stream' });
    req.socket.setTimeout(0);
    const send1 = (event, data) => res.write(`event: ${event}\ndata: ${data}\n\n`);
    send1('data', session.replay().toString('base64'));
    const onData = (c) => send1('data', c.toString('base64'));
    const onExit = (code) => { send1('exit', JSON.stringify({ code })); res.end(); };
    if (!session.running) return onExit(session.code);
    session.on('data', onData);
    session.once('exit', onExit);
    this.streams.add(res);
    res.on('close', () => { session.off('data', onData); session.off('exit', onExit); this.streams.delete(res); });
    return undefined;
  }

  savedProjects(file = 'projects.json') {
    try {
      const list = JSON.parse(fs.readFileSync(path.join(this.state, file), 'utf8'));
      return Array.isArray(list) ? list.filter((p) => typeof p === 'string') : [];
    } catch { return []; }
  }

  saveProjects(list, file = 'projects.json') {
    fs.mkdirSync(this.state, { recursive: true, mode: 0o700 });
    const target = path.join(this.state, file);
    const temporary = `${target}.tmp`;
    fs.writeFileSync(temporary, JSON.stringify([...new Set(list)], null, 2) + '\n', { mode: 0o600 });
    fs.renameSync(temporary, target);
  }

  // A sandbox summary, with the artifact its agent presented.
  async summary(name) {
    const summary = await this.sandboxes.summary(name);
    return summary.issue ? { ...summary, artifact: await this.artifacts.info(name).catch(() => null) } : summary;
  }

  // An agent picks up an issue of the backlog: its sandbox, and the agent on it.
  async startIssue(item) {
    const meta = await this.sandboxes.create({ agent: item.agent, project: item.project, issue: item.text,
                                               delivery: item.delivery, defaultBase: true,
                                               projectEnvironments: loadProjectEnvironments(this.state) });
    this.sandboxes.session(meta.name, { issue: issues.prompt(item.text, item.delivery) }).catch(() => {});
  }

  async projects() {
    const used = new Map();
    for (const n of this.sandboxes.names()) {
      const meta = this.sandboxes.load(n);
      if (meta.project) used.set(meta.project, (used.get(meta.project) || 0) + 1);
    }
    const saved = new Set(this.savedProjects());
    const hidden = new Set(this.savedProjects('hidden-projects.json'));
    const environments = loadProjectEnvironments(this.state);
    const all = [...new Set([...saved, ...used.keys()])].filter((p) => !hidden.has(p)).sort();
    return all.map((p) => ({ path: p, name: path.basename(p), sandboxes: used.get(p) || 0,
                             missing: !fs.existsSync(p), saved: saved.has(p),
                             environment: environments[p] || 'automatic',
                             ...projectSettings(this.state, p),
                             manifests: PROJECT_MANIFESTS.filter((file) => {
                               try { return fs.statSync(path.join(p, file)).isFile(); } catch { return false; }
                             }) }));
  }

  browse(dir) {
    const here = path.resolve(dir);
    let entries;
    try { entries = fs.readdirSync(here, { withFileTypes: true }); } catch (err) {
      throw new HttpError(400, `cannot read ${here}: ${err.code || err.message}`);
    }
    const isRepo = (p) => fs.existsSync(path.join(p, '.git'));
    const dirs = entries.filter((e) => !e.name.startsWith('.') && (e.isDirectory() ||
      (e.isSymbolicLink() && (() => { try { return fs.statSync(path.join(here, e.name)).isDirectory(); } catch { return false; } })())))
      .map((e) => ({ name: e.name, repo: isRepo(path.join(here, e.name)) }))
      .sort((a, b) => a.name.localeCompare(b.name)).slice(0, 1000);
    return { path: here, parent: path.dirname(here) === here ? null : path.dirname(here), repo: isRepo(here), entries: dirs };
  }

  async findRepositories(root, response, excluded = []) {
    const state = path.resolve(this.state);
    const skipped = new Set([state, ...excluded.map((dir) => path.resolve(dir))]);
    const entries = [];
    async function scan(dir) {
      if (response.destroyed || skipped.has(dir) || dir.startsWith(state + path.sep)) return;
      let children;
      try { children = await fs.promises.readdir(dir, { withFileTypes: true }); } catch (err) {
        if (dir === root && !response.destroyed) throw new HttpError(400, `cannot read ${root}: ${err.code || err.message}`);
        return;
      }
      if (children.some((entry) => entry.name === '.git' && (entry.isDirectory() || entry.isFile() || entry.isSymbolicLink()))) {
        entries.push({ path: dir, name: path.basename(dir) || dir });
      }
      for (const entry of children) {
        if (entry.name !== '.git' && entry.isDirectory()) await scan(path.join(dir, entry.name));
        if (response.destroyed) return;
      }
    }

    await scan(root);
    if (response.destroyed) return;
    const added = new Set((await this.projects()).map((project) => project.path));
    return entries.filter((entry) => !added.has(entry.path))
      .sort((a, b) => a.name.localeCompare(b.name) || a.path.localeCompare(b.path));
  }

  network(sandbox, limit) {
    const names = sandbox ? [sandbox] : this.sandboxes.names();
    const entries = [];
    for (const n of names) {
      for (const f of ['network.log.1', 'network.log']) {
        entries.push(...readJsonLines(path.join(this.state, n, f), () => true));
      }
    }
    entries.sort((a, b) => (a.time < b.time ? -1 : a.time > b.time ? 1 : 0));
    return entries.slice(-Math.min(limit, 5000));
  }

  auditEntries(sandbox, limit) {
    const file = auditFile(this.state);
    const entries = [];
    for (const f of [`${file}.3`, `${file}.2`, `${file}.1`, file]) {
      entries.push(...readJsonLines(f, (e) => !sandbox || e.sandbox === sandbox));
    }
    return entries.slice(-Math.min(limit, 5000));
  }
}

module.exports = { Daemon, SECURITY_HEADERS };

if (require.main === module) {
  const state = process.argv[2] === '--state' && process.argv[3] ? process.argv[3] : config.stateRoot();
  const daemon = new Daemon({ state });
  process.on('uncaughtException', (err) => process.stderr.write(`gbxd: ${err.stack}\n`));
  for (const sig of ['SIGTERM', 'SIGINT', 'SIGHUP']) {
    process.on(sig, () => daemon.close().then(() => process.exit(0)));
  }
  daemon.listen().then(() => {
    process.stderr.write(`gbxd ${config.VERSION}: ${daemon.socket}, UI on 127.0.0.1:${daemon.ui.port}\n`);
  }, (err) => { process.stderr.write(`gbxd: ${err.message}\n`); process.exit(1); });
}
