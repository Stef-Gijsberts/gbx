// lib/delivery.js -- what happens to an issue's work when the agent is done.
// SPDX-License-Identifier: MIT
//
// With automatic delivery, gbx merges committed work when a push publishes
// it, then stops the sandbox. Host-evaluated files and failed merges wait
// for review.
'use strict';
const { audit } = require('./audit');
const gitremote = require('./gitremote');

const TICK = 5e3;

async function readyBranches({ project, name, baseBranch }) {
  const tip = await gitremote.baseTip(project, baseBranch).catch(() => null);
  return tip ? (await gitremote.branches(project, name, tip))
    .filter((b) => b.ahead > 0 && b.branch !== 'wip') : [];
}

class Delivery {
  constructor(sandboxes, state) {
    this.sandboxes = sandboxes;
    this.state = state;
    this.queue = Promise.resolve();   // merges take turns in your worktree
    this.dirty = new Set(sandboxes.names());   // pick up pushes after a restart
    this.onPush = (name) => this.dirty.add(name);
    sandboxes.on('push', this.onPush);
    this.timer = setInterval(() => this.tick(), TICK);
    this.timer.unref();
  }

  close() {
    clearInterval(this.timer);
    this.sandboxes.off('push', this.onPush);
  }

  // The UI shows idle issues differently, so tell it when one becomes idle.
  tick() {
    const sb = this.sandboxes;
    for (const [name, r] of sb.runtime) {
      if (!sb.exists(name)) continue;
      const idle = sb.idle(name);
      if (idle === !!r.wasIdle) continue;
      r.wasIdle = idle;
      if (sb.load(name).issue) sb.emit('change', name);
    }
    for (const name of [...this.dirty]) {
      this.dirty.delete(name);
      this.enqueue(() => this.deliver(name));
    }
  }

  enqueue(merge) {
    const run = this.queue.then(merge);
    this.queue = run.catch(() => {});
    return run;
  }

  // Merge the published work of NAME. Work that changes files that run on your
  // machine waits, unless FORCE.  Resolves to { ok, message, host }.
  land(name, force = false) {
    return this.enqueue(() => this.merge(name, force));
  }

  // The Code tab merges one selected branch at a time.
  landBranch(name, branch) {
    return this.enqueue(async () => {
      const meta = this.sandboxes.load(name);
      const result = await gitremote.merge(meta.project, name, branch, meta.baseBranch);
      if (result.ok) {
        audit(this.state, 'merge', { sandbox: name, branch });
        await this.completeIfMerged(meta);
      }
      return result;
    });
  }

  async merge(name, force, published) {
    const sb = this.sandboxes;
    const meta = sb.load(name);
    const ready = published ?? await readyBranches(meta);
    if (!ready.length) return { ok: false, message: 'There is nothing to merge.', host: [] };
    for (const b of ready) {
      // Check and merge the same commit, even if the agent pushes again.
      const d = await gitremote.diff(meta.project, name, b.branch, meta.baseBranch, b.sha);
      const host = d.files.filter((f) => f.runsOnHost).map((f) => f.file);
      if (host.length && !force) {
        return { ok: false, host, message: `It changes files that run on your machine (${host.join(', ')}).` };
      }
      const result = await gitremote.merge(meta.project, name, b.branch, meta.baseBranch, b.sha);
      if (!result.ok) return { ok: false, host: [], message: result.message };
      audit(this.state, 'merge', { sandbox: name, branch: b.branch, ...(published ? { auto: true } : {}) });
    }
    await this.completeIfMerged(meta);
    return { ok: true, message: 'Merged.', host: [] };
  }

  async completeIfMerged(meta) {
    if (!meta.issue || (await readyBranches(meta)).length) return;
    const sb = this.sandboxes;
    const { name } = meta;
    sb.save({ ...sb.load(name), merged: { at: new Date().toISOString() } });
    sb.rt(name).note = null;
    await sb.stop(name);
    sb.emit('change', name);
  }

  async deliver(name) {
    const sb = this.sandboxes;
    if (!sb.exists(name)) return;
    const meta = sb.load(name);
    if (!meta.issue || meta.delivery !== 'merge' || !meta.project) return;
    const r = sb.rt(name);
    const ready = await readyBranches(meta);
    if (!ready.length) return;
    const key = ready.map((b) => `${b.branch}:${b.sha}`).join(' ');
    if (r.deliveryKey === key) return;          // already tried this exact work
    r.deliveryKey = key;
    const result = await this.merge(name, false, ready).catch((err) => ({ ok: false, message: err.message }));
    if (!result.ok) {
      r.note = `Not merged: ${result.message}${result.host?.length ? ' Review it.' : ''}`;
      sb.emit('change', name);
    }
  }
}

module.exports = { Delivery };
