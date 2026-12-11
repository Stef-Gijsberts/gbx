// lib/proxy.js -- the proxy that a sandbox reaches the network through.  The
// daemon runs one per sandbox, on a Unix socket only that sandbox sees, so the
// socket says which sandbox is asking.  It also answers http://git.gbx/, the
// sandbox's git remote (gitremote.js).
// SPDX-License-Identifier: MIT
'use strict';
const fs = require('node:fs');
const http = require('node:http');
const https = require('node:https');
const net = require('node:net');
const path = require('node:path');
const tls = require('node:tls');
const { REMOTE_HOST } = require('./config');
const { loadCA, leafContexts } = require('./certs');
const codex = require('./codex');
const { injectSecrets, endToEnd, rawHead } = require('./headers');
const gitremote = require('./gitremote');
const { compileRules, loginRules, decide, ipBytes } = require('./policy');
const { scopeFor, servicesFor } = require('./services');
const { loadPolicy, loadSecrets, saveSecrets } = require('./store');

function parseTarget(text, defaultPort) {
  const m = /^(?:\[([^\]]+)\]|([^:\[\]]+))(?::(\d+))?$/.exec(text || '');
  if (!m) return null;
  const port = m[3] ? Number(m[3]) : defaultPort;
  if (!(port >= 1 && port <= 65535)) return null;
  return { host: (m[1] || m[2]).toLowerCase().replace(/\.$/, ''), port };
}

function pinnedLookup(address, family) {
  return (_host, options, callback) => {
    if (options && options.all) callback(null, [{ address, family }]);
    else callback(null, address, family);
  };
}

function reject(socket, status, reason) {
  const text = { 400: 'Bad Request', 403: 'Forbidden', 502: 'Bad Gateway' }[status];
  const body = `gbx: ${reason}\n`;
  socket.end(`HTTP/1.1 ${status} ${text}\r\nX-Gbx-Reason: ${reason}\r\n` +
             `Content-Type: text/plain\r\nContent-Length: ${Buffer.byteLength(body)}\r\n` +
             `Connection: close\r\n\r\n${body}`);
}

function hint(host, port, reason) {
  return reason === 'not allowed by policy'
    ? `${host}:${port} ${reason}; allow ${
      port === 443 || port === 80 ? host : `${host}:${port}`} in the gbx UI (Network tab)`
    : `${host}:${port} ${reason}`;
}

// Loopback addresses, which the UI listens on.
const isLoopback = (address) => {
  const b = ipBytes(address);
  return !!b && (b.length === 4 ? b[0] === 127 : b.every((x, i) => x === (i === 15 ? 1 : 0)));
};

class Proxy {
  // REMOTE: { gitDir, onPush } for the git remote, or null.  UIPORT: the
  // port of the UI, which no rule can open.
  constructor({ state, name, offline, inspect, login, agent, remote = null, uiPort = null }) {
    Object.assign(this, { state, name, offline, inspect, login, agent, remote, uiPort });
    this.scope = scopeFor(agent);
    this.logFile = path.join(state, name, 'network.log');
    this.ca = loadCA(state);
    this.leaf = leafContexts(this.ca);
    this.httpsAgent = new https.Agent({ keepAlive: true });
    this.mitm = http.createServer((req, res) => this.mitmRequest(req, res));
    this.mitm.on('upgrade', (req, socket, head) => this.mitmUpgrade(req, socket, head));
    this.mitm.on('clientError', (_err, socket) => socket.destroy());
    this.server = http.createServer((req, res) => this.httpRequest(req, res));
    this.server.on('connect', (req, socket, head) => this.connect(req, socket, head));
    this.server.on('upgrade', (req, socket, head) => this.httpUpgrade(req, socket, head));
    this.server.on('clientError', (_err, socket) => socket.destroy());
    this.writes = 0;
  }

  log(entry) {
    try {
      if (this.writes++ % 1000 === 0 && fs.statSync(this.logFile).size > 10e6) {
        fs.renameSync(this.logFile, this.logFile + '.1');
      }
    } catch { /* no log yet */ }
    try {
      fs.appendFileSync(this.logFile, JSON.stringify({ time: new Date().toISOString(),
                                                       sandbox: this.name, ...entry }) + '\n');
    } catch { /* best effort */ }
  }

  async decide(host, port) {
    if (this.offline) return { allow: false, reason: 'network disabled (--no-network)' };
    let rules;
    try {
      rules = this.login ? loginRules(this.login)
        : compileRules(loadPolicy(this.state), this.name, [], this.scope.deny);
    } catch (err) {
      return { allow: false, reason: `bad policy file: ${err.message}` };
    }
    const d = await decide(rules, host, port);
    if (d.allow && this.uiPort && port === this.uiPort && isLoopback(d.address)) {
      return { allow: false, reason: 'the gbx UI is never reachable from sandboxes' };
    }
    return d;
  }

  async connect(req, client, head) {
    client.on('error', () => client.destroy());
    const target = parseTarget(req.url, 443);
    if (!target) return reject(client, 400, 'bad CONNECT target');
    const { host, port } = target;
    const d = await this.decide(host, port);
    if (!d.allow) {
      this.log({ decision: 'deny', rule: d.reason, host, port, kind: 'tunnel' });
      return reject(client, 403, hint(host, port, d.reason));
    }
    const secrets = loadSecrets(this.state);
    const services = this.login ? [] : servicesFor(secrets, host, this.scope);
    if (port === 443 && (this.inspect || services.length > 0)) {
      client.write('HTTP/1.1 200 Connection Established\r\n\r\n');
      if (head.length) client.unshift(head);
      const secure = new tls.TLSSocket(client, {
        isServer: true, secureContext: this.leaf(host), ALPNProtocols: ['http/1.1'],
      });
      secure.gbx = { host, port, address: d.address, family: d.family, rule: d.reason };
      secure.on('error', () => secure.destroy());
      this.mitm.emit('connection', secure);
      return;
    }
    const upstream = net.connect({ host: d.address, port });
    let sent = 0, received = 0, open = false;
    upstream.on('connect', () => {
      open = true;
      client.write('HTTP/1.1 200 Connection Established\r\n\r\n');
      if (head.length) { sent += head.length; upstream.write(head); }
      client.on('data', (c) => { sent += c.length; });
      upstream.on('data', (c) => { received += c.length; });
      client.pipe(upstream).pipe(client);
    });
    upstream.on('error', (err) => {
      if (!open) reject(client, 502, `${host}:${port}: ${err.message}`);
      else client.destroy();
    });
    client.on('close', () => upstream.destroy());
    upstream.on('close', () => {
      client.destroy();
      this.log({ decision: 'allow', rule: d.reason, host, port, kind: 'tunnel',
                 address: d.address, sent, received, ...(open ? {} : { error: 'connect failed' }) });
    });
  }

  // The request line's target and headers to send upstream.  Secrets are only
  // injected into decrypted HTTPS, and never in a login session.
  prepare(req, { host }, secure, keepUpgrade) {
    const secrets = loadSecrets(this.state);
    const services = secure && !this.login ? servicesFor(secrets, host, this.scope) : [];
    const url = secure ? null : new URL(req.url);
    return { target: secure ? req.url : url.pathname + url.search, services,
             headers: injectSecrets(endToEnd(req.rawHeaders, keepUpgrade), secrets, services) };
  }

  // Codex's token refresh: the one request whose body and answer carry tokens.
  isCodexRefresh(req, { host }, secure) {
    return secure && !this.login && host === 'auth.openai.com' && req.method === 'POST' &&
      req.url.split('?')[0] === '/oauth/token' && this.scope.services &&
      this.scope.services.has('codex') && codex.isCodex(loadSecrets(this.state).codex);
  }

  // Send the real refresh token, keep the new tokens on the host, and give the
  // sandbox placeholders for them.
  codexRefresh(req, res, t) {
    const { host, port, address, family, rule } = t;
    const entry = { decision: 'allow', rule, host, port, kind: 'https', method: req.method,
                    path: '/oauth/token', secrets: ['codex'] };
    const fail = (message) => {
      this.log({ ...entry, error: message });
      if (!res.headersSent) {
        res.writeHead(502, { 'Content-Type': 'text/plain' });
        res.end(`gbx: ${host}:${port}: ${message}\n`);
      } else res.destroy();
    };
    const chunks = [];
    req.on('data', (c) => chunks.push(c));
    req.on('end', () => {
      const secret = loadSecrets(this.state).codex;
      if (!codex.isCodex(secret)) return fail('no codex login stored');
      const body = Buffer.from(codex.refreshRequest(Buffer.concat(chunks).toString('utf8'), secret));
      const { headers: injected } = this.prepare(req, t, true, false);
      const headers = ['Content-Length', String(body.length), 'Accept-Encoding', 'identity'];
      for (let i = 0; i < injected.length; i += 2) {
        if (!['content-length', 'accept-encoding'].includes(injected[i].toLowerCase())) {
          headers.push(injected[i], injected[i + 1]);
        }
      }
      const upstream = https.request({ host, port, method: 'POST', path: req.url, headers,
                                       agent: this.httpsAgent, servername: host,
                                       lookup: pinnedLookup(address, family) }, (upRes) => {
        const parts = [];
        upRes.on('data', (c) => parts.push(c));
        upRes.on('end', () => {
          let answer = Buffer.concat(parts);
          if (upRes.statusCode === 200) {
            const refreshed = codex.refreshResponse(answer.toString('utf8'), secret);
            if (!refreshed) return fail('unexpected answer to the token refresh');
            saveSecrets(this.state, { ...loadSecrets(this.state), codex: refreshed.secret });
            answer = Buffer.from(refreshed.body);
          }
          const kept = endToEnd(upRes.rawHeaders, false);
          const out = ['Content-Length', String(answer.length)];
          for (let i = 0; i < kept.length; i += 2) {
            if (!['content-length', 'content-encoding', 'transfer-encoding']
              .includes(kept[i].toLowerCase())) out.push(kept[i], kept[i + 1]);
          }
          res.writeHead(upRes.statusCode, upRes.statusMessage, out);
          res.end(answer);
          this.log({ ...entry, status: upRes.statusCode, bytes: answer.length });
        });
      });
      upstream.on('error', (err) => fail(err.message));
      upstream.end(body);
    });
  }

  forward(req, res, t, secure, kind) {
    if (this.isCodexRefresh(req, t, secure)) return this.codexRefresh(req, res, t);
    const { host, port, address, family, rule } = t;
    const { target, headers, services } = this.prepare(req, t, secure, false);
    const entry = { decision: 'allow', rule, host, port, kind, method: req.method,
                    path: target.split('?')[0], ...(services.length ? { secrets: services } : {}) };
    let sent = 0;
    req.on('data', (c) => { sent += c.length; });
    const options = { host, port, method: req.method, path: target, headers,
                      lookup: pinnedLookup(address, family) };
    if (secure && !net.isIP(host)) options.servername = host;
    const upstream = (secure ? https : http).request(
      secure ? { ...options, agent: this.httpsAgent } : options, (upRes) => {
        let bytes = 0;
        res.writeHead(upRes.statusCode, upRes.statusMessage, endToEnd(upRes.rawHeaders, false));
        upRes.on('data', (c) => { bytes += c.length; });
        upRes.on('end', () => this.log({ ...entry, status: upRes.statusCode, sent, bytes }));
        upRes.pipe(res);
      });
    upstream.on('error', (err) => {
      this.log({ ...entry, sent, error: err.message });
      if (!res.headersSent) {
        res.writeHead(502, { 'Content-Type': 'text/plain' });
        res.end(`gbx: ${host}:${port}: ${err.message}\n`);
      } else res.destroy();
    });
    req.pipe(upstream);
  }

  upgrade(req, socket, head, t, secure, kind) {
    const { host, port, address, rule } = t;
    socket.on('error', () => socket.destroy());
    const { target, headers, services } = this.prepare(req, t, secure, true);
    this.log({ decision: 'allow', rule, host, port, kind, method: req.method,
               path: target.split('?')[0], upgrade: req.headers.upgrade,
               ...(services.length ? { secrets: services } : {}) });
    const options = { host: address, port };
    if (secure && !net.isIP(host)) options.servername = host;
    const upstream = secure ? tls.connect({ ...options, ALPNProtocols: ['http/1.1'] })
                            : net.connect(options);
    upstream.on(secure ? 'secureConnect' : 'connect', () => {
      upstream.write(rawHead(req.method, target, headers));
      if (head.length) upstream.write(head);
      socket.pipe(upstream).pipe(socket);
    });
    upstream.on('error', () => socket.destroy());
    socket.on('close', () => upstream.destroy());
  }

  mitmRequest(req, res) {
    this.forward(req, res, req.socket.gbx, true, 'https');
  }

  mitmUpgrade(req, socket, head) {
    this.upgrade(req, socket, head, socket.gbx, true, 'https');
  }

  async plainTarget(req) {
    let url;
    try { url = new URL(req.url); } catch { return { error: 'not a proxy request' }; }
    if (url.protocol !== 'http:') return { error: `unsupported scheme ${url.protocol}` };
    const target = parseTarget(url.host, 80);
    if (!target) return { error: 'bad host' };
    const d = await this.decide(target.host, target.port);
    if (!d.allow) {
      this.log({ decision: 'deny', rule: d.reason, ...target, kind: 'http', method: req.method });
      return { denied: hint(target.host, target.port, d.reason) };
    }
    return { ...target, address: d.address, family: d.family, rule: d.reason };
  }

  async httpRequest(req, res) {
    let host = null;
    try { host = new URL(req.url).host.toLowerCase(); } catch { /* not a proxy request */ }
    if (host === REMOTE_HOST) {
      if (!this.remote) {
        res.writeHead(404, { 'Content-Type': 'text/plain' });
        return res.end('gbx: this sandbox has no git remote\n');
      }
      return gitremote.serve(req, res, { gitDir: this.remote.gitDir, name: this.name,
                                         onPush: this.remote.onPush });
    }
    const t = await this.plainTarget(req);
    if (t.error || t.denied) {
      const status = t.error ? 400 : 403;
      const reason = t.error || t.denied;
      res.writeHead(status, { 'Content-Type': 'text/plain', 'X-Gbx-Reason': reason });
      return res.end(`gbx: ${reason}\n`);
    }
    this.forward(req, res, t, false, 'http');
  }

  async httpUpgrade(req, socket, head) {
    const t = await this.plainTarget(req);
    if (t.error) return reject(socket, 400, t.error);
    if (t.denied) return reject(socket, 403, t.denied);
    this.upgrade(req, socket, head, t, false, 'http');
  }
}

module.exports = { Proxy };
