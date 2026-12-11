// lib/pty.js -- a terminal session the daemon owns, so that it outlives the gbx
// command that started it, and the terminal and the UI can both attach.
// SPDX-License-Identifier: MIT
//
// 'script' (util-linux) runs the command on a fresh pseudo-terminal and copies
// it to and from pipes, which the daemon holds.  The sandbox never gets one of
// your terminals, so it cannot type into them (TIOCSTI).  The size of the
// terminal is set with 'stty -F' on its device, which also tells the program
// (SIGWINCH).
'use strict';
const fs = require('node:fs');
const { spawn, execFile } = require('node:child_process');
const { EventEmitter } = require('node:events');
const { TOOLS } = require('./config');

const REPLAY = 256 * 1024;

// An executable in PATH, as an absolute file name.
function which(name) {
  if (name.includes('/')) return name;
  for (const dir of (process.env.PATH || '').split(':')) {
    const file = require('node:path').join(dir || '.', name);
    try { fs.accessSync(file, fs.constants.X_OK); return file; } catch { /* next */ }
  }
  return name;
}

const shellQuote = (s) => `'${String(s).replace(/'/g, `'\\''`)}'`;

let counter = 0;

class Session extends EventEmitter {
  // ARGV runs with ENV on a terminal of COLS x ROWS.  LOG, if given, gets a
  // copy of everything the session prints.
  constructor({ argv, env, cols = 80, rows = 24, label, log }) {
    super();
    this.id = `${Date.now().toString(36)}${(counter++).toString(36)}`;
    this.label = label || argv.join(' ');
    this.started = new Date().toISOString();
    this.lastOutput = Date.now();
    this.size = { cols: clamp(cols, 80), rows: clamp(rows, 24) };
    this.buffer = [];
    this.buffered = 0;
    this.code = null;
    this.log = log ? fs.openSync(log, 'a', 0o600) : null;
    // Sessions get no PATH from the host: the tools are named in full.
    const command = `${shellQuote(which(TOOLS.stty))} rows ${this.size.rows} cols ${this.size.cols} 2>/dev/null; exec ${
      argv.map(shellQuote).join(' ')}`;
    this.child = spawn(which(TOOLS.script), ['-q', '-e', '-c', command, '/dev/null'], {
      env: { ...env, SHELL: '/bin/sh' }, stdio: ['pipe', 'pipe', 'pipe'],
    });
    this.child.stdin.on('error', () => {});
    const output = (chunk) => {
      this.lastOutput = Date.now();
      this.buffer.push(chunk);
      this.buffered += chunk.length;
      while (this.buffered > REPLAY && this.buffer.length > 1) this.buffered -= this.buffer.shift().length;
      if (this.log !== null) { try { fs.writeSync(this.log, chunk); } catch { /* full disk */ } }
      this.emit('data', chunk);
    };
    this.child.stdout.on('data', output);
    this.child.stderr.on('data', output);
    this.child.on('error', (err) => output(Buffer.from(`gbx: ${err.message}\r\n`)));
    this.child.on('close', (code, signal) => {
      this.code = code ?? 128 + (signal ? require('node:os').constants.signals[signal] || 0 : 0);
      if (this.log !== null) { try { fs.closeSync(this.log); } catch { /* closed */ } this.log = null; }
      this.emit('exit', this.code);
    });
  }

  get running() { return this.code === null; }

  // What the session printed lately, for a client that attaches.
  replay() { return Buffer.concat(this.buffer); }

  write(data) {
    if (this.running) this.child.stdin.write(data);
  }

  // The terminal device: what fd 0 of the process 'script' runs is.
  device() {
    if (this.tty) return this.tty;
    try {
      const pid = this.child.pid;
      const children = fs.readFileSync(`/proc/${pid}/task/${pid}/children`, 'utf8').trim().split(/\s+/);
      const tty = fs.readlinkSync(`/proc/${children[0]}/fd/0`);
      if (/^\/dev\/pts\/\d+$/.test(tty)) this.tty = tty;
    } catch { /* not started yet, or gone */ }
    return this.tty || null;
  }

  resize(cols, rows) {
    this.size = { cols: clamp(cols, this.size.cols), rows: clamp(rows, this.size.rows) };
    const tty = this.running && this.device();
    if (!tty) return Promise.resolve(false);
    return new Promise((resolve) => execFile(which(TOOLS.stty), ['-F', tty, 'rows', String(this.size.rows),
                                                           'cols', String(this.size.cols)],
                                             (err) => resolve(!err)));
  }

  kill(signal = 'SIGHUP') {
    if (this.running) { try { this.child.kill(signal); } catch { /* gone */ } }
  }

  summary() {
    return { id: this.id, label: this.label, started: this.started, running: this.running,
             code: this.code, size: this.size, clients: this.listenerCount('data') };
  }
}

function clamp(n, fallback) {
  n = Number(n);
  return Number.isInteger(n) && n >= 2 && n <= 1000 ? n : fallback;
}

module.exports = { Session, shellQuote, which };
