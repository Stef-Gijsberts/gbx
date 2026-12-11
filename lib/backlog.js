// lib/backlog.js -- each project's backlog: issues waiting for an agent.
// SPDX-License-Identifier: MIT
//
// Agents pick up the oldest issue of a project when fewer than the project's
// limit are working on its issues.  A picked-up issue leaves the backlog and
// becomes an issue sandbox, which carries it from there.
'use strict';
const crypto = require('node:crypto');
const config = require('./config');
const { loadBacklog, saveBacklog, loadProjectSettings } = require('./store');
const { loggedIn } = require('./sandbox');
const { normalize } = require('./issues');

const TICK = 3e3;

// The settings of PROJECT, with defaults.
function projectSettings(state, project) {
  const s = loadProjectSettings(state)[project] || {};
  return { delivery: normalize(s.delivery), agent: config.AGENTS[s.agent]?.issue ? s.agent : 'claude',
           parallel: Number.isInteger(s.parallel) && s.parallel >= 1 ? Math.min(s.parallel, 8) : 1, paused: !!s.paused };
}

class Backlog {
  // START(item) creates the issue's sandbox and starts its agent.
  constructor({ sandboxes, state, start, notify }) {
    this.sandboxes = sandboxes;
    this.state = state;
    this.startItem = start;
    this.notify = notify;
    this.blocked = new Map();   // id -> why it can't start
    this.starting = new Set();
    this.busy = false;
    sandboxes.on('change', () => this.kick());
    this.timer = setInterval(() => this.kick(), TICK);
    this.timer.unref();
  }

  close() { clearInterval(this.timer); }

  items() { return loadBacklog(this.state); }

  list() { return this.items().map((i) => ({ ...i, blocked: this.blocked.get(i.id) || null })); }

  add(project, { text, delivery, agent }) {
    const settings = projectSettings(this.state, project);
    const item = { id: crypto.randomUUID(), project, text, delivery: normalize(delivery || settings.delivery),
                   agent: config.AGENTS[agent]?.issue ? agent : settings.agent, created: new Date().toISOString() };
    saveBacklog(this.state, [...this.items(), item]);
    this.kick();
    return item;
  }

  update(id, patch) {
    const items = this.items();
    const item = items.find((i) => i.id === id);
    if (!item) return null;
    if (typeof patch.text === 'string' && patch.text.trim()) item.text = patch.text.trim();
    if (patch.delivery) item.delivery = normalize(patch.delivery);
    if (config.AGENTS[patch.agent]?.issue) item.agent = patch.agent;
    saveBacklog(this.state, items);
    this.blocked.delete(id);
    this.kick();
    return item;
  }

  remove(id) {
    const items = this.items();
    if (!items.some((i) => i.id === id)) return false;
    saveBacklog(this.state, items.filter((i) => i.id !== id));
    this.blocked.delete(id);
    return true;
  }

  // Start what the agents have room for.
  kick() {
    if (this.busy) return;
    this.busy = true;
    this.dispatch().catch(() => {}).finally(() => { this.busy = false; });
  }

  async dispatch() {
    const sb = this.sandboxes;
    for (const item of this.items()) {
      if (this.blocked.has(item.id) || this.starting.has(item.id)) continue;
      const settings = projectSettings(this.state, item.project);
      if (settings.paused) continue;
      const running = sb.working(item.project) + [...this.starting].filter((id) => this.items().find((i) => i.id === id)?.project === item.project).length;
      if (running >= settings.parallel) continue;
      if (!loggedIn(this.state, { agent: item.agent, env: [] })) {
        this.blocked.set(item.id, `${item.agent} is not signed in; see Settings → Credentials.`);
        this.notify();
        continue;
      }
      this.starting.add(item.id);
      try {
        await this.startItem(item);
        saveBacklog(this.state, this.items().filter((i) => i.id !== item.id));
      } catch (err) {
        this.blocked.set(item.id, err.message);
      } finally {
        this.starting.delete(item.id);
        this.notify();
      }
    }
  }
}

module.exports = { Backlog, projectSettings };
