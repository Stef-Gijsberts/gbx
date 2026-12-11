// lib/artifact.js -- show the artifact an issue's agent presented.  The agent
// writes files to ~/artifact in its sandbox; this serves them, read-only, on a
// localhost port of their own.  That is another origin than the UI, and every
// response is sandboxed (no same-origin access), so what a page runs cannot
// reach gbx or another artifact.  The agent controls the directory, so every
// path is resolved and must stay inside it (no symlinks out).
// SPDX-License-Identifier: MIT
'use strict';
const fs = require('node:fs');
const http = require('node:http');
const path = require('node:path');

const TYPES = {
  '.html': 'text/html; charset=utf-8', '.css': 'text/css; charset=utf-8', '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8', '.json': 'application/json', '.svg': 'image/svg+xml', '.png': 'image/png',
  '.jpg': 'image/jpeg', '.jpeg': 'image/jpeg', '.gif': 'image/gif', '.webp': 'image/webp', '.txt': 'text/plain; charset=utf-8',
  '.md': 'text/plain; charset=utf-8', '.woff2': 'font/woff2', '.wasm': 'application/wasm', '.ico': 'image/x-icon',
};
const HEADERS = {
  'Content-Security-Policy': "sandbox allow-scripts allow-forms allow-modals; default-src 'self' data: blob: 'unsafe-inline' 'unsafe-eval'",
  'X-Content-Type-Options': 'nosniff', 'Cache-Control': 'no-store', 'Access-Control-Allow-Origin': '*',
};

class Artifacts {
  constructor(sandboxes) {
    this.sandboxes = sandboxes;
    this.listening = null;
  }

  dir(name) { return path.join(this.sandboxes.paths(name).home, 'artifact'); }

  // The real path of REL inside the artifact of NAME, or null.
  resolve(name, rel) {
    try {
      const base = fs.realpathSync(this.dir(name));
      const file = fs.realpathSync(path.join(base, rel));
      return file.startsWith(base + path.sep) && fs.statSync(file).isFile() ? file : null;
    } catch { return null; }
  }

  // { url, at } when NAME presented an artifact, else null.
  async info(name) {
    const index = this.resolve(name, 'index.html');
    if (!index) return null;
    const { port } = await this.listen();
    const { mtimeMs } = fs.statSync(index);
    return { url: `http://localhost:${port}/${encodeURIComponent(name)}/?v=${Math.round(mtimeMs)}`,
             at: new Date(mtimeMs).toISOString() };
  }

  listen() {
    if (!this.listening) {
      this.listening = new Promise((resolve, reject) => {
        const server = http.createServer((req, res) => this.serve(req, res, server));
        server.once('error', reject);
        server.listen(0, '127.0.0.1', () => resolve({ server, port: server.address().port }));
      });
      this.listening.catch(() => { this.listening = null; });
    }
    return this.listening;
  }

  serve(req, res, server) {
    const fail = (code) => { res.writeHead(code, HEADERS); res.end(); };
    if (req.headers.host !== `localhost:${server.address().port}`) return fail(403);
    if (req.method !== 'GET' && req.method !== 'HEAD') return fail(405);
    let name; let rel;
    try {
      const parts = new URL(req.url, 'http://x').pathname.split('/').slice(1).map(decodeURIComponent);
      name = parts.shift();
      rel = parts.join('/');
    } catch { return fail(400); }
    if (!name || rel.includes('\0') || !this.sandboxes.exists(name)) return fail(404);
    const file = this.resolve(name, rel === '' || rel.endsWith('/') ? `${rel}index.html` : rel);
    if (!file) return fail(404);
    res.writeHead(200, { ...HEADERS, 'Content-Type': TYPES[path.extname(file).toLowerCase()] || 'application/octet-stream' });
    if (req.method === 'HEAD') return res.end();
    fs.createReadStream(file).on('error', () => res.destroy()).pipe(res);
  }

  async close() {
    const l = await this.listening?.catch(() => null);
    if (l) { l.server.closeAllConnections(); await new Promise((r) => l.server.close(r)); }
    this.listening = null;
  }
}

module.exports = { Artifacts };
