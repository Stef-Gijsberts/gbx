// gbx ui -- SPDX-License-Identifier: MIT
//
// Everything sandboxes write (branch names, commit messages, file names,
// hosts, terminal output) is untrusted.  It only ever reaches the page as text
// (textContent, text nodes) or through the terminal emulator; this file never
// uses innerHTML.
'use strict';
(() => {
  const $ = (id) => document.getElementById(id);

  // An element with properties, event listeners, and ARIA attributes.
  // Children are elements or text.
  function el(tag, props = {}, ...children) {
    const node = document.createElement(tag);
    for (const [k, v] of Object.entries(props)) {
      if (v === undefined || v === null || v === false) continue;
      if (k.startsWith('on')) node.addEventListener(k.slice(2), v);
      else if (k === 'class') node.className = v;
      else if (k === 'dataset') Object.assign(node.dataset, v);
      else if (k.startsWith('aria-')) node.setAttribute(k, v);
      else node[k] = v;
    }
    for (const c of children.flat()) {
      if (c === null || c === undefined || c === false) continue;
      node.append(typeof c === 'string' || typeof c === 'number' ? document.createTextNode(String(c)) : c);
    }
    return node;
  }

  async function api(method, url, body) {
    // gbxd wants JSON on every change, even an empty one.
    const change = method !== 'GET' && method !== 'HEAD';
    const res = await fetch(url, {
      method, credentials: 'same-origin',
      headers: change ? { 'Content-Type': 'application/json' } : {},
      body: change ? JSON.stringify(body === undefined ? {} : body) : undefined,
    });
    const text = await res.text();
    let json = null;
    try { json = text ? JSON.parse(text) : null; } catch { json = { error: text }; }
    if (!res.ok) {
      const err = new Error((json && (json.error || json.message)) || `${res.status}`);
      err.body = json;
      throw err;
    }
    return json;
  }

  const ui = {
    info: null, policy: null, secrets: [], projects: [], sandboxes: [], project: undefined, selected: null, tab: 'terminal',
    view: 'sandbox', settingsTab: 'credentials', theme: 'system', login: null, globalAudit: null,
    projectOrder: [], sandboxOrder: {}, backlog: [], queued: null,
    session: null, branch: null, diff: null, network: null, audit: null, error: null,
  };
  try { Object.assign(ui, JSON.parse(localStorage.getItem('gbx-ui') || '{}')); } catch { /* none */ }
  const remember = () => {
    try { localStorage.setItem('gbx-ui', JSON.stringify({ project: ui.project, selected: ui.selected, queued: ui.queued, tab: ui.tab, view: ui.view,
                                                        settingsTab: ui.settingsTab, theme: ui.theme,
                                                        projectOrder: ui.projectOrder, sandboxOrder: ui.sandboxOrder,
                                                        })); } catch { /* none */ }
  };

  let selectedLaunchId = null;
  const current = () => ui.sandboxes.find((s) =>
    s.name === ui.selected || (selectedLaunchId && s.launchId === selectedLaunchId)) || null;
  const sandboxLabel = (sandbox) => sandbox.label || sandbox.name;
  const when = (iso) => {
    if (!iso) return '';
    const d = new Date(iso), s = (Date.now() - d) / 1000;
    if (s < 60) return 'just now';
    if (s < 3600) return `${Math.floor(s / 60)} min ago`;
    if (s < 86400) return `${Math.floor(s / 3600)} h ago`;
    return d.toLocaleString();
  };
  const bytes = (n) => (n === undefined ? '' : n < 1024 ? `${n} B` : n < 1048576 ? `${(n / 1024).toFixed(1)} kB`
    : `${(n / 1048576).toFixed(1)} MB`);

  // Dialogs.

  function dialog(build) {
    const d = $('dialog');
    d.replaceChildren(...build(() => d.close()));
    d.querySelector('h3').id = 'dialog-title';
    d.showModal();
  }

  function localPanel(anchor, build, { onDismiss, contextTrigger } = {}) {
    const panel = $('local-panel');
    if (panel.matches(':popover-open')) panel.hidePopover();
    // A native light-dismiss popover can close on the release of the right click
    // that opened it. Context menus dismiss on the next press instead.
    panel.popover = contextTrigger ? 'manual' : 'auto';
    const bounds = anchor.getBoundingClientRect ? anchor.getBoundingClientRect() : anchor;
    panel.replaceChildren(...build(() => panel.hidePopover()));
    panel.querySelector('h3').id = 'local-panel-title';
    const position = () => {
      const { clientWidth, clientHeight } = document.documentElement;
      const { width, height } = panel.getBoundingClientRect();
      const gap = 8;
      const below = bounds.bottom + gap;
      const top = below + height <= clientHeight - gap ? below : bounds.top - height - gap;
      const onLeft = bounds.left < clientWidth / 2;
      const left = onLeft ? bounds.left : bounds.right - width;
      panel.classList.toggle('left-anchor', onLeft);
      panel.style.top = `${Math.max(gap, top)}px`;
      panel.style.left = `${Math.max(gap, Math.min(left, clientWidth - width - gap))}px`;
    };
    const observer = new ResizeObserver(position);
    const outside = (event) => {
      if (!panel.contains(event.target)) panel.hidePopover();
    };
    const escape = (event) => {
      if (event.key !== 'Escape') return;
      event.preventDefault();
      event.stopPropagation();
      panel.hidePopover();
      if (contextTrigger.isConnected) contextTrigger.focus({ preventScroll: true });
    };
    const dismissed = (event) => {
      if (event.newState !== 'closed') return;
      observer.disconnect();
      panel.removeEventListener('beforetoggle', dismissed);
      if (contextTrigger) {
        document.removeEventListener('pointerdown', outside, true);
        document.removeEventListener('keydown', escape, true);
      }
      if (onDismiss) onDismiss();
    };
    panel.addEventListener('beforetoggle', dismissed);
    panel.showPopover(anchor.isConnected ? { source: anchor } : undefined);
    if (contextTrigger) {
      document.addEventListener('pointerdown', outside, true);
      document.addEventListener('keydown', escape, true);
    }
    position();
    observer.observe(panel);
    (panel.querySelector('input') || panel.querySelector('button:not(:disabled)'))?.focus({ preventScroll: true });
  }

  function confirmDialog(title, lines, action, { danger = false, anchor } = {}) {
    return new Promise((resolve) => {
      const build = (close) => [el('div', { class: 'form' },
        el('h3', {}, title),
        ...lines.map((l) => (typeof l === 'string' ? el('p', {}, l) : l)),
        el('div', { class: 'buttons' },
          el('button', { type: 'button', onclick: () => { resolve(false); close(); } }, 'Cancel'),
          el('button', { type: 'button', class: danger ? 'danger' : 'primary',
                         onclick: () => { resolve(true); close(); } }, action)))];
      localPanel(anchor, build, { onDismiss: () => resolve(false) });
    });
  }

  function alertError(err) {
    dialog((close) => [el('div', { class: 'form' }, el('h3', {}, 'Something went wrong'),
      el('pre', { class: 'error' }, String(err.message || err)),
      el('div', { class: 'buttons' }, el('button', { type: 'button', onclick: close }, 'OK')))]);
  }

  const act = (fn) => async (...args) => { try { await fn(...args); } catch (err) { alertError(err); } };

  const AGENT_APPEARANCE = {
    claude: ['Claude', '✳'],
    codex: ['Codex', '⬡'],
    gemini: ['Gemini', '✦'],
    opencode: ['OpenCode', '▣'],
    'mistral-vibe': ['Mistral Vibe', 'M'],
    shell: ['Shell', '›_'],
  };
  const SETTINGS_SECTIONS = [
    ['appearance', 'Appearance'], ['credentials', 'Credentials'], ['network', 'Network'], ['activity', 'Activity'], ['cleanup', 'Cleanup'],
  ];
  const THEMES = [['system', 'System'], ['light', 'Light'], ['dark', 'Dark']];
  const systemDark = window.matchMedia('(prefers-color-scheme: dark)');
  const layout = $('layout');
  const pendingLaunches = new Map();
  const removingProjects = new Set();
  const updatingEnvironments = new Set();
  const startingSessions = new Set();
  let settingsReturnView = null;
  let linkedProject = new URLSearchParams(window.location.hash.slice(1)).get('project');

  function selectProject(project, view = 'project') {
    if (ui.project !== project) $('sandboxes').scrollTop = 0;
    ui.project = project;
    ui.view = view;
    ui.queued = null;
    selectedLaunchId = null;
    ui.selected = ui.session = ui.diff = null;
    remember();
    render();
  }

  function selectSandbox(name) {
    selectedLaunchId = null;
    ui.selected = name;
    ui.view = 'sandbox';
    ui.queued = null;
    const picked = ui.sandboxes.find((s) => s.name === name);
    // An issue that wants you opens on what the agent presented, else on its code.
    ui.tab = !picked?.issue ? 'terminal' : picked.state !== 'review' ? 'terminal'
      : picked.artifact && picked.delivery !== 'merge' ? 'result' : 'review';
    ui.branch = ui.diff = null;
    remember();
    render();
  }

  function selectQueued(id) {
    selectedLaunchId = null;
    ui.queued = id;
    ui.selected = ui.session = ui.diff = null;
    ui.view = 'queued';
    remember();
    render();
  }

  async function launchProjectAgent(project, agent) {
    const launchId = window.crypto.randomUUID();
    pendingLaunches.set(launchId, { project, agent });
    selectPendingLaunch(launchId);
    try {
      const sandbox = await api('POST', '/api/sandboxes', { agent, project, defaultBase: true, launchId });
      if (removingProjects.has(project) || !ui.projects.some((item) => item.path === project)) return;
      appliedLoadVersion = ++loadVersion;
      ui.sandboxes = [...ui.sandboxes.filter((s) => s.name !== sandbox.name), sandbox];
      if (selectedLaunchId === launchId) {
        selectedLaunchId = null;
        ui.selected = sandbox.name;
        remember();
      }
      await startSandboxSession(sandbox.name);
    } catch (err) {
      if (!removingProjects.has(project) && ui.projects.some((item) => item.path === project)) throw err;
    } finally {
      pendingLaunches.delete(launchId);
      if (selectedLaunchId === launchId) selectedLaunchId = null;
      render();
    }
  }

  function selectPendingLaunch(id) {
    selectedLaunchId = id;
    ui.selected = ui.session = ui.branch = ui.diff = null;
    ui.view = 'sandbox';
    ui.tab = 'terminal';
    render();
  }

  async function startSandboxSession(name, command) {
    if (startingSessions.has(name)) return;
    startingSessions.add(name);
    const { cols = 120, rows = 32 } = term?.xterm || {};
    render();
    try {
      const session = await api('POST', `/api/sandboxes/${encodeURIComponent(name)}/sessions`, { command, cols, rows });
      appliedLoadVersion = ++loadVersion;
      const sandbox = ui.sandboxes.find((s) => s.name === name);
      if (sandbox && session.running) {
        sandbox.status = 'running';
        sandbox.error = null;
        sandbox.suggestStandardPackages = false;
        if (!sandbox.sessions.some((s) => s.id === session.id)) sandbox.sessions.push(session);
      }
      if (ui.view === 'sandbox' && current()?.name === name && ui.tab === 'terminal') {
        ui.session = session.id;
        renderMain();
        if (term?.id === session.id) term.xterm?.focus();
      }
    } catch (err) {
      if (!err.body?.suggestStandardPackages) throw err;
      appliedLoadVersion = ++loadVersion;
      const sandbox = ui.sandboxes.find((s) => s.name === name);
      if (sandbox) Object.assign(sandbox, { status: 'failed', error: err.message, suggestStandardPackages: true });
    } finally {
      startingSessions.delete(name);
      render();
      reload();
    }
  }

  // Terminal: one at a time, kept across re-renders.

  let term = null;

  function terminalTheme() {
    const style = getComputedStyle(document.documentElement);
    const background = style.getPropertyValue('--term').trim();
    const foreground = style.getPropertyValue('--term-text').trim();
    const selectionBackground = style.getPropertyValue('--term-selection').trim();
    if (document.documentElement.dataset.theme === 'dark') {
      return {
        background, foreground, cursor: '#8bd1bd', selectionBackground, selectionForeground: foreground,
        black: background, red: '#e8969d', green: '#92cf9f', yellow: '#e0b778',
        blue: '#8cb3ef', magenta: '#c4a9eb', cyan: '#83c9cb', white: '#c7ced9',
        brightBlack: '#8995a5', brightRed: '#ffb2b8', brightGreen: '#b0e8bb', brightYellow: '#f5d399',
        brightBlue: '#b2cfff', brightMagenta: '#dec6ff', brightCyan: '#a8e3e3', brightWhite: '#f0f3f8',
      };
    }
    return {
      background, foreground, cursor: foreground, selectionBackground,
      black: '#192630', red: '#a32d40', green: '#17704e', yellow: '#835101', blue: '#205da5', magenta: '#78419a',
      cyan: '#17697a', white: '#516371', brightBlack: '#516371', brightRed: '#ba3047', brightGreen: '#12744c',
      brightYellow: '#865411', brightBlue: '#2869b7', brightMagenta: '#8847a8', brightCyan: '#147889', brightWhite: '#263741',
    };
  }

  function applyTheme() {
    const theme = ui.theme === 'light' || ui.theme === 'dark' ? ui.theme : systemDark.matches ? 'dark' : 'light';
    if (document.documentElement.dataset.theme === theme) return;
    document.documentElement.dataset.theme = theme;
    if (term?.xterm) term.xterm.options.theme = terminalTheme();
  }

  function endSession(id) {
    return act(async (event) => {
      const anchor = event.currentTarget;
      if (await confirmDialog('Close terminal?', ['Ends the running session.'], 'Close terminal', { danger: true, anchor })) {
        await api('POST', `/api/sessions/${id}/kill`);
      }
    });
  }

  function closeTerminal() {
    if (!term) return;
    term.source.close();
    if (term.stopResize) term.stopResize();
    if (term.xterm) term.xterm.dispose();
    if (term.observer) term.observer.disconnect();
    term = null;
  }

  function terminalKey(event, xterm) {
    if (event.key === 'Tab' && !event.isComposing &&
        !event.ctrlKey && !event.shiftKey && !event.altKey && !event.metaKey) {
      if (event.type === 'keydown') {
        event.preventDefault();
        event.stopPropagation();
        xterm.input('\t');
      }
      return false;
    }

    if (!event.ctrlKey || !event.shiftKey || event.altKey || event.metaKey) return true;
    const key = event.key.toLowerCase();
    // Let the browser dispatch its native paste event to xterm.
    if (key === 'v') return false;
    if (key !== 'c') return true;
    if (event.type === 'keydown') {
      event.preventDefault();
      const selected = xterm.getSelection();
      if (selected) {
        const copy = () => document.execCommand('copy');
        if (navigator.clipboard?.writeText) navigator.clipboard.writeText(selected).catch(copy);
        else copy();
      }
    }
    return false;
  }

  // FIXED: { cols, rows } for a terminal that must keep its size (a login's is
  // wide on purpose, so that a printed token isn't wrapped); it scrolls sideways.
  function openTerminal(id, fixed = null) {
    if (term && term.id === id) return term;
    closeTerminal();
    const box = el('div', { class: 'terminal' });
    const t = { id, box, ended: false };
    // Input goes out in order, one request at a time: mouse reports are
    // escape sequences, and two arriving swapped would type garbage.
    const send = (() => {
      const queue = [];   // { data, binary }
      let busy = false, timer = null;
      const flush = async () => {
        if (busy || !queue.length) return;
        busy = true;
        const item = queue.shift();
        // Merge what follows of the same kind.
        while (queue.length && queue[0].binary === item.binary && item.data.length + queue[0].data.length < 32768) {
          item.data += queue.shift().data;
        }
        try { await api('POST', `/api/sessions/${id}/input`, item); } catch { /* session gone */ }
        busy = false;
        flush();
      };
      return (data, binary = false) => {
        queue.push({ data, binary });
        if (!timer) timer = setTimeout(() => { timer = null; flush(); }, 8);
      };
    })();
    if (window.Terminal) {
      t.xterm = new window.Terminal({ cursorBlink: true, scrollback: 5000, fontSize: 13, theme: terminalTheme(),
                                      fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace' });
      t.fit = window.FitAddon && !fixed ? new window.FitAddon.FitAddon() : null;
      if (t.fit) t.xterm.loadAddon(t.fit);
      // FitAddon measures the parent of xterm, including any padding.
      const viewport = fixed ? box : el('div', { class: 'terminal-viewport' });
      const mount = t.fit ? el('div') : viewport;
      if (!fixed) box.append(viewport);
      if (t.fit) viewport.append(mount);
      t.xterm.open(mount);
      t.xterm.attachCustomKeyEventHandler((event) => terminalKey(event, t.xterm));
      if (fixed) { t.xterm.resize(fixed.cols, fixed.rows); box.classList.add('fixed'); }
      t.xterm.onData((d) => send(d));
      t.xterm.onBinary((d) => send(d, true));
      // A click on the terminal focuses it; the wheel scrolls it, or goes to
      // the program when it asked for the mouse.
      box.addEventListener('mousedown', () => t.xterm.focus());
      // The program must know the size this terminal really has, or its cursor
      // movements land on the wrong lines.  Sessions start with a guess, so
      // send the fitted size even when xterm's own size did not change.
      let applied = '', requested = '', attempts = 0, pending = false, resizeTimer = null;
      const sizeKey = () => `${t.xterm.cols}x${t.xterm.rows}`;
      const syncSize = () => {
        clearTimeout(resizeTimer);
        resizeTimer = setTimeout(async () => {
          if (fixed || t.ended || !viewport.isConnected || !viewport.clientWidth || pending) return;
          const { cols, rows } = t.xterm;
          const size = sizeKey();
          if (requested !== size) { requested = size; attempts = 0; }
          if (applied === size || attempts >= 10) return;
          attempts++;
          pending = true;
          // A newly started PTY may need a moment before it accepts a resize.
          try {
            const result = await api('POST', `/api/sessions/${id}/resize`, { cols, rows });
            if (result.ok) applied = size;
          } catch { /* retry below */ }
          pending = false;
          if (viewport.isConnected && (sizeKey() !== size || applied !== size)) syncSize();
        }, 100);
      };
      t.stopResize = () => clearTimeout(resizeTimer);
      t.xterm.onResize(syncSize);
      t.refit = () => {
        if (!viewport.isConnected) return;
        if (t.fit && viewport.clientWidth && viewport.clientHeight) {
          // Give FitAddon the measured viewport dimensions even during a layout
          // change, when percentage sizes may still resolve to an earlier height.
          mount.style.width = `${viewport.clientWidth}px`;
          mount.style.height = `${viewport.clientHeight}px`;
          try {
            const size = t.fit.proposeDimensions();
            if (size && Number.isFinite(size.cols) && Number.isFinite(size.rows)) {
              if (size.cols >= 16 && size.rows >= 2 &&
                  (t.xterm.cols !== size.cols || t.xterm.rows !== size.rows)) {
                t.xterm.resize(size.cols, size.rows);
              }
            }
          } catch { /* hidden */ }
        }
        syncSize();
      };
      t.observer = new ResizeObserver(t.refit);
      t.observer.observe(viewport);
    } else {
      t.pre = el('pre', {}, 'The terminal needs ui/xterm/xterm.js (see tools/build-xterm); showing plain output.\n\n');
      box.append(t.pre);
    }
    t.source = new EventSource(`/api/sessions/${id}/stream`);
    t.source.addEventListener('data', (e) => {
      const raw = atob(e.data);
      const data = Uint8Array.from(raw, (c) => c.charCodeAt(0));
      if (t.xterm) t.xterm.write(data);
      else {
        const text = new TextDecoder().decode(data)
          .replace(/\x1b\[[0-?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)|\x1b[@-_]/g, '').replace(/\r/g, '');
        t.pre.append(document.createTextNode(text));
        t.pre.scrollTop = t.pre.scrollHeight;
      }
    });
    t.source.addEventListener('exit', (e) => {
      t.ended = true;
      let code = '?';
      try { code = JSON.parse(e.data).code; } catch { /* none */ }
      const note = `\r\n[session ended with status ${code}]\r\n`;
      if (t.xterm) t.xterm.write(note); else t.pre.append(document.createTextNode(note));
      t.source.close();
      if (ui.login && ui.login.id === id) finishLogin(); else load();
    });
    term = t;
    return t;
  }

  // Loading.

  let loadVersion = 0;
  let appliedLoadVersion = 0;
  async function load() {
    const version = ++loadVersion;
    try {
      const [sandboxes, policy, secrets, projects, backlog] = await Promise.all([api('GET', '/api/sandboxes'), api('GET', '/api/policy'),
                                                                    api('GET', '/api/secrets'), api('GET', '/api/projects'),
                                                                    api('GET', '/api/backlog')]);
      if (version < appliedLoadVersion) return;
      ui.sandboxes = sandboxes;
      ui.policy = policy;
      ui.secrets = secrets;
      ui.projects = projects;
      ui.backlog = backlog;
      ui.error = null;
    } catch (err) {
      if (version < appliedLoadVersion) return;
      ui.error = err.message;
    }
    appliedLoadVersion = version;
    if (ui.selected && !current()) ui.selected = null;
    if (ui.view === 'queued' && !ui.backlog.some((i) => i.id === ui.queued)) { ui.view = 'project'; ui.queued = null; }
    if (ui.project === undefined && current()) ui.project = current().project;
    if (!ui.error && ui.project && !ui.projects.some((project) => project.path === ui.project)) {
      ui.project = ui.selected = ui.session = ui.diff = null;
      selectedLaunchId = null;
    }
    render();
    if (linkedProject && !ui.error) {
      const project = linkedProject;
      linkedProject = null;
      window.history.replaceState(window.history.state, '', window.location.pathname + window.location.search);
      if (ui.projects.some((item) => item.path === project)) {
        selectProject(project);
        return;
      }
    }
    if (ui.view === 'settings') { if (ui.settingsTab === 'activity') loadGlobalAudit(); return; }
    if (ui.view !== 'sandbox') return;
    if (ui.tab === 'network') loadNetwork();
    if (ui.tab === 'activity') loadAudit();
  }

  async function loadGlobalAudit() {
    ui.globalAudit = await api('GET', '/api/audit?limit=300');
    if (ui.view === 'settings' && ui.settingsTab === 'activity') renderMain();
  }

  // Network policy descriptions.
  const PRESET_TEXT = {
    balanced: 'AI APIs, package registries and git forges (default)', 'allow-all': 'any public host',
    'deny-all': 'nothing; add hosts yourself under Settings', 'llm-only': 'only the AI APIs',
  };

  async function finishLogin() {
    const lg = ui.login;
    for (let i = 0; i < 100; i++) {
      let s = null;
      try { s = await api('GET', `/api/sessions/${lg.id}`); } catch { break; }
      if (s.after) { lg.result = s.after.stored ? 'stored' : 'failed'; break; }
      await new Promise((r) => setTimeout(r, 100));
    }
    if (!lg.result) lg.result = 'failed';
    closeTerminal();
    load();
  }

  let loadTimer = null;
  const reload = () => { clearTimeout(loadTimer); loadTimer = setTimeout(load, 150); };

  async function loadNetwork() {
    const s = current();
    if (!s) return;
    ui.network = { name: s.name, entries: await api('GET', `/api/network?sandbox=${encodeURIComponent(s.name)}&limit=2000`) };
    if (ui.tab === 'network') renderMain();
  }

  async function loadAudit() {
    const s = current();
    if (!s) return;
    ui.audit = { name: s.name, entries: await api('GET', `/api/audit?sandbox=${encodeURIComponent(s.name)}&limit=300`) };
    if (ui.tab === 'activity') renderMain();
  }

  async function loadDiff(s, branch) {
    if (ui.diff?.name === s.name && ui.diff.ref === branch.ref && ui.diff.sha === branch.sha
        && ui.diff.baseTip === s.baseTip) return;
    const request = { name: s.name, ref: branch.ref, sha: branch.sha, baseTip: s.baseTip, loading: true };
    ui.diff = request;
    try {
      request.data = await api('GET', `/api/sandboxes/${encodeURIComponent(s.name)}/diff?branch=${encodeURIComponent(branch.branch)}`);
    } catch (err) {
      request.error = err.message;
    } finally {
      request.loading = false;
      if (ui.diff === request) renderMain();
    }
  }

  // Rendering.

  // What wants you: an issue with work to review, waiting for you, or failed;
  // any other sandbox with unmerged branches.
  const ISSUE_STATES = { working: 'Working', waiting: 'Waiting for you', merging: 'Merging', review: 'Review',
                        merged: 'Merged', failed: 'Failed', stopped: 'Stopped' };
  const DELIVERIES = [
    ['merge', 'Merge automatically', 'Merges into your branch when the agent pushes its commits.'],
    ['artifact', 'Review the result', 'The agent shows what it made. You accept it or send it back.'],
    ['code', 'Review result and code', 'The result, and you read the changes before merging.'],
  ];
  const deliveryLabel = (d) => (DELIVERIES.find(([v]) => v === d) || DELIVERIES[2])[1];
  const agentName = (a) => AGENT_APPEARANCE[a]?.[0] || a;
  const issueTitle = (text) => {
    const line = text.trim().split('\n')[0];
    return line.length > 80 ? `${line.slice(0, 79)}…` : line;
  };

  // How an issue is reviewed: three choices, and what the chosen one means.
  function deliveryPicker(initial, onchange = () => {}) {
    let value = DELIVERIES.some(([v]) => v === initial) ? initial : 'code';
    const hint = el('div', { class: 'note issue-hint' });
    const buttons = DELIVERIES.map(([v, label]) => el('button', {
      type: 'button', onclick: () => { value = v; paint(); onchange(v); },
    }, label));
    function paint() {
      buttons.forEach((b, i) => b.setAttribute('aria-pressed', String(DELIVERIES[i][0] === value)));
      hint.textContent = DELIVERIES.find(([v]) => v === value)[2];
    }
    paint();
    return { buttons: el('div', { class: 'theme-options', role: 'group', 'aria-label': 'How you review it' }, buttons),
             hint, value: () => value };
  }

  function agentSelect(selected) {
    const agents = ui.info?.issues || [];
    return el('select', { class: 'issue-agent', 'aria-label': 'Agent' },
      agents.map((a) => el('option', { value: a, selected: a === selected }, agentName(a))));
  }

  const needsYou = (s) => (s.issue ? ['review', 'waiting', 'failed'].includes(s.state)
    : s.branches.some((b) => b.ahead > 0));
  const projectAttention = (path) => ui.sandboxes.filter((s) => s.project === path && needsYou(s)).length;

  function projectIcon(path) {
    let hash = 2166136261;
    for (let i = 0; i < path.length; i++) hash = Math.imul(hash ^ path.charCodeAt(i), 16777619);
    hash >>>= 0;
    const radii = Array.from({ length: 8 }, (_, i) => `${25 + ((hash >>> (i * 4)) & 15) * 3}%`);
    const icon = el('span', { class: 'project-icon', 'aria-hidden': 'true' },
      el('span'), el('span'), el('span'));
    icon.style.setProperty('--project-hue', String(hash % 360));
    icon.style.setProperty('--project-rotation', `${(hash >>> 12) % 180}deg`);
    icon.style.setProperty('--project-contour', `${radii.slice(0, 4).join(' ')} / ${radii.slice(4).join(' ')}`);
    return icon;
  }

  function ordered(items, key, order) {
    const rank = new Map((order || []).map((id, index) => [id, index]));
    return [...items].sort((a, b) => (rank.get(key(a)) ?? rank.size) - (rank.get(key(b)) ?? rank.size));
  }

  const reorderType = 'application/x-gbx-reorder';
  let draggedItem = null;
  let reorderPreview = null;
  let pendingListRender = false;

  function moveRow(row, target, side) {
    if (!target?.dataset.orderKey || target === row || !row.parentElement || target.parentElement !== row.parentElement) return;
    const list = row.parentElement;
    target[side](row);
    const order = Array.from(list.children, (item) => item.dataset.orderKey).filter(Boolean);
    if (list.dataset.project) ui.sandboxOrder[list.dataset.project] = order;
    else ui.projectOrder = order;
    remember();
    row.focus();
  }

  function reorderActions(row) {
    const previous = row.previousElementSibling;
    const next = row.nextElementSibling;
    return [
      { label: 'Move up', disabled: !previous?.dataset.orderKey, run: () => moveRow(row, previous, 'before') },
      { label: 'Move down', disabled: !next?.dataset.orderKey, run: () => moveRow(row, next, 'after') },
    ];
  }

  function clearReorderPreview() {
    if (!reorderPreview) return;
    for (const row of reorderPreview.rows) row.style.removeProperty('order');
    delete reorderPreview.source.dataset.reordering;
    reorderPreview = null;
  }

  function finishReorder() {
    clearReorderPreview();
    draggedItem = null;
    if (pendingListRender) renderList();
  }

  const reorderListEvents = {
    ondragover: (event) => {
      const list = event.currentTarget;
      if (!draggedItem || draggedItem.project !== list.dataset.project ||
          !event.dataTransfer.types.includes(reorderType)) return;
      const rows = Array.from(list.children).filter((row) => row.dataset.orderKey);
      const source = rows.find((row) => row.dataset.orderKey === draggedItem.key);
      if (!source) return;
      event.preventDefault();
      event.dataTransfer.dropEffect = 'move';
      const visualRows = reorderPreview?.list === list ? reorderPreview.rows : rows;
      let index = 0;
      let nearest = Infinity;
      // Measure the visible slots so a row moving under the pointer does not change the target.
      for (const [slot, row] of visualRows.entries()) {
        const { top, height } = row.getBoundingClientRect();
        const distance = Math.abs(event.clientY - (top + height / 2));
        if (distance < nearest) {
          index = slot;
          nearest = distance;
        }
      }
      if (reorderPreview?.list === list && reorderPreview.index === index) return;
      clearReorderPreview();
      rows.splice(rows.indexOf(source), 1);
      rows.splice(index, 0, source);
      for (const [slot, row] of rows.entries()) row.style.order = String(slot - rows.length);
      source.dataset.reordering = '';
      reorderPreview = { list, source, index, rows };
    },
    ondrop: (event) => {
      if (reorderPreview?.list !== event.currentTarget) return;
      event.preventDefault();
      const { list, source, rows, index } = reorderPreview;
      if (list.children[index] !== source) {
        const following = rows[index + 1];
        if (following) moveRow(source, following, 'before');
        else moveRow(source, rows[index - 1], 'after');
      }
      finishReorder();
    },
  };

  function reorderable(key) {
    return {
      dataset: { orderKey: key },
      draggable: true,
      'aria-keyshortcuts': 'Alt+ArrowUp Alt+ArrowDown',
      onkeydown: (event) => {
        if (!event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
        const row = event.currentTarget;
        if (event.key === 'ArrowUp') moveRow(row, row.previousElementSibling, 'before');
        else if (event.key === 'ArrowDown') moveRow(row, row.nextElementSibling, 'after');
        else return;
        event.preventDefault();
      },
      ondragstart: (event) => {
        clearReorderPreview();
        draggedItem = { key, project: event.currentTarget.parentElement.dataset.project };
        event.dataTransfer.setData(reorderType, 'move');
        event.dataTransfer.effectAllowed = 'move';
      },
      ondragend: finishReorder,
    };
  }

  // Browser history: each navigation (project, issue, view, tab) is an entry, so Back works.
  let navKey = null;
  function syncHistory() {
    const state = { project: ui.project ?? null, selected: ui.selected ?? null, queued: ui.queued ?? null, view: ui.view,
                    tab: ui.tab, settingsTab: ui.settingsTab };
    const key = JSON.stringify(state);
    if (key === navKey) return;
    const first = navKey === null;
    navKey = key;
    try {
      if (first) window.history.replaceState(state, '');
      else window.history.pushState(state, '');
    } catch { /* none */ }
  }
  window.addEventListener('popstate', (event) => {
    const state = event.state;
    if (!state) return;
    navKey = JSON.stringify(state);
    selectedLaunchId = null;
    Object.assign(ui, state);
    ui.session = ui.branch = ui.diff = null;
    settingsReturnView = null;
    remember();
    render();
    load();
  });

  function render() {
    syncHistory();
    $('settings').setAttribute('aria-pressed', String(ui.view === 'settings'));
    renderList();
    renderMain();
  }

  function renderList() {
    pendingListRender = !!draggedItem;
    if (pendingListRender) return;
    const nav = $('projects');
    const sandboxes = $('sandboxes');
    const project = ui.projects.find((p) => p.path === ui.project);
    const globalSettings = ui.view === 'settings';
    layout.dataset.showSecondColumn = String(!ui.error && (!!project || globalSettings));
    sandboxes.setAttribute('aria-label', globalSettings ? 'Settings sections' : 'Project navigation');
    $('sandbox-divider').setAttribute('aria-label', globalSettings ? 'Settings navigation width' : 'Sandbox list width');
    if (ui.error) {
      nav.replaceChildren(el('div', { class: 'error' }, ui.error));
      sandboxes.replaceChildren();
      return;
    }
    const projectRows = el('section', { class: 'projects', ...reorderListEvents },
      ...ordered(ui.projects, (p) => p.path, ui.projectOrder).map((p) => {
        const selected = ui.project === p.path;
        const count = projectAttention(p.path);
        const id = `project-${encodeURIComponent(p.path)}`;
        return el('button', {
          ...reorderable(p.path),
          type: 'button', id, class: p.missing ? 'project-name missing' : 'project-name',
          title: `${p.name}\n${p.path}`, 'aria-label': count ? `${p.name}, ${count} need you` : p.name,
          'aria-controls': 'sandboxes', 'aria-current': selected ? 'true' : null,
          oncontextmenu: (event) => contextMenu(event, p.name, [
            ...reorderActions(event.currentTarget),
            { label: 'Remove project', danger: true, disabled: removingProjects.has(p.path), run: () => removeProject(p.path) },
          ]),
          onclick: () => {
            selectProject(p.path);
            $(id).focus({ preventScroll: true });
          },
        }, projectIcon(p.path), el('span', { class: 'project-label' }, p.name),
        count ? el('span', { class: 'badge review', 'aria-hidden': 'true' }, count) : null);
      }));
    if ($('add-project')) nav.lastElementChild.replaceWith(projectRows);
    else nav.replaceChildren(inlineRepositoryPicker(), projectRows);
    updateRepositoryOptions();
    if (globalSettings) {
      sandboxes.replaceChildren(
        el('div', { class: 'sandbox-heading' }, el('h2', {}, 'Settings')),
        el('div', { class: 'sandbox-list' }, SETTINGS_SECTIONS.map(([key, label]) => {
          const selected = ui.settingsTab === key;
          const id = `settings-section-${key}`;
          return el('button', {
            id, type: 'button', class: selected ? 'card selected' : 'card', 'aria-current': selected ? 'page' : null,
            onclick: () => {
              ui.settingsTab = key;
              remember();
              render();
              $(id)?.focus({ preventScroll: true });
              if (key === 'activity') loadGlobalAudit().catch(alertError);
            },
          }, label);
        })));
      return;
    }
    if (!project) {
      sandboxes.replaceChildren();
      return;
    }
    if ($('issue-rows')?.dataset.project !== project.path) {
      sandboxes.replaceChildren(
        el('div', { class: 'sandbox-heading' }, el('h2', { title: project.path }, el('button', { type: 'button', class: 'rename-title', title: 'Show the board', onclick: () => selectProject(project.path) }, project.name)),
          el('button', { id: 'project-settings', type: 'button', class: 'settings-gear',
                         'aria-label': 'Project settings', title: 'Project settings', 'aria-controls': 'main',
                         onclick: () => selectProject(project.path, ui.view === 'project-settings' ? 'project' : 'project-settings') }, '⚙')),
        el('div', { class: 'sandbox-list' },
          el('button', { id: 'new-issue', type: 'button', class: 'new-issue', disabled: !!project.missing,
                         onclick: () => newIssueDialog(project) }, '+ New issue'),
          el('div', { id: 'issue-rows', class: 'issue-rows', dataset: { project: project.path } }),
          el('div', { class: 'agents-section' },
            el('h3', { class: 'issue-group', title: 'Interactive sessions, not tied to an issue' }, 'Agents'),
            el('div', { id: 'sandbox-rows', class: 'sandbox-rows', ...reorderListEvents }),
            el('div', { id: 'sandbox-launchers', class: 'sandbox-launchers' }))));
    }
    $('project-settings').setAttribute('aria-pressed', String(ui.view === 'project-settings'));
    const agents = ui.info?.agents || Object.keys(AGENT_APPEARANCE);
    const launchers = $('sandbox-launchers');
    const disabled = !!project.missing || removingProjects.has(project.path);
    const signature = JSON.stringify([disabled, agents]);
    if (launchers.dataset.agents !== signature) {
      launchers.dataset.agents = signature;
      launchers.replaceChildren(el('div', { class: 'launchers-buttons' }, agents.map((agent) => {
          const [label, icon] = AGENT_APPEARANCE[agent] || [agent, '◇'];
          return el('button', {
            type: 'button', disabled, 'aria-label': `Start a ${label} agent`,
            onclick: act(() => launchProjectAgent(project.path, agent)),
          }, el('span', { class: 'agent-icon', dataset: { agent }, 'aria-hidden': 'true' }, icon), label);
        })));
    }
    const mine = ui.sandboxes.filter((x) => x.project === project.path);
    const issues = mine.filter((x) => x.issue).sort((a, b) => (b.created || '').localeCompare(a.created || ''));
    const queued = ui.backlog.filter((i) => i.project === project.path);
    const groups = [
      ['Needs you', issues.filter((x) => ['review', 'waiting', 'failed'].includes(x.state)).map(sandboxCard)],
      ['Working', issues.filter((x) => ['working', 'merging'].includes(x.state)).map(sandboxCard)],
      ['Backlog', queued.map(queuedCard)],
      ['Done', issues.filter((x) => ['merged', 'stopped'].includes(x.state)).map(sandboxCard)],
    ].filter(([, rows]) => rows.length);
    $('issue-rows').replaceChildren(...groups.flatMap(([label, rows]) => [el('h3', { class: 'issue-group' }, label), ...rows]));
    const existing = ordered(mine.filter((x) => !x.issue), (x) => x.name, ui.sandboxOrder[project.path]);
    const published = new Set(existing.map((x) => x.launchId));
    const pending = [...pendingLaunches].filter(([id, launch]) => launch.project === project.path && !published.has(id));
    $('sandbox-rows').replaceChildren(...existing.map(sandboxCard), ...pending.map(([id, launch]) =>
      el('button', { type: 'button', class: id === selectedLaunchId && ui.view === 'sandbox' ? 'card selected' : 'card',
                     'aria-current': id === selectedLaunchId && ui.view === 'sandbox' ? 'true' : null,
                     onclick: () => selectPendingLaunch(id) },
        el('span', { class: 'dot starting', 'aria-hidden': 'true' }),
        el('span', { class: 'sandbox-name' }, agentName(launch.agent)),
        el('span', { class: 'visually-hidden' }, 'Pending'))));
  }

  function queuedCard(i) {
    const selected = ui.view === 'queued' && ui.queued === i.id;
    return el('button', { type: 'button', class: selected ? 'card selected' : 'card', 'aria-current': selected ? 'true' : null,
                          onclick: () => selectQueued(i.id) },
      el('span', { class: 'sandbox-name', title: i.text }, issueTitle(i.text)),
      el('span', { class: i.blocked ? 'issue-state failed' : 'issue-state' }, i.blocked ? 'Blocked' : 'Queued'));
  }

  async function removeProject(project) {
    removingProjects.add(project);
    renderList();
    try {
      await api('POST', '/api/projects/remove', { path: project, deleteSandboxes: true });
      if (ui.project === project) {
        ui.project = ui.selected = ui.session = ui.diff = null;
        selectedLaunchId = null;
        ui.view = 'project';
        remember();
      }
      await load();
    } finally {
      removingProjects.delete(project);
      renderList();
    }
  }

  function contextMenu(event, name, actions) {
    event.preventDefault();
    const { clientX, clientY } = event;
    const anchor = clientX || clientY ? { left: clientX, right: clientX, top: clientY, bottom: clientY }
      : event.currentTarget;
    localPanel(anchor, (close) => [
      el('div', { class: 'context-menu' },
        el('h3', { class: 'visually-hidden' }, name),
        ...actions.map(({ label, danger, disabled, run }) => el('button', {
          type: 'button', class: danger ? 'danger' : '', disabled,
          onclick: act(async () => { close(); await run(anchor); }),
        }, label))),
    ], { contextTrigger: event.currentTarget });
  }

  function renameSandbox(sandbox, anchor) {
    const name = el('input', { 'aria-label': 'Sandbox name', value: sandboxLabel(sandbox), required: true });
    const error = el('div', { class: 'error', role: 'alert' });
    const save = el('button', { type: 'submit', class: 'primary' }, 'Save');
    localPanel(anchor, (close) => [
      el('form', { onsubmit: async (event) => {
        event.preventDefault();
        if (save.disabled) return;
        save.disabled = true;
        try {
          const result = await api('POST', `/api/sandboxes/${encodeURIComponent(sandbox.name)}/rename`, { label: name.value });
          appliedLoadVersion = ++loadVersion;
          const currentSandbox = ui.sandboxes.find((s) => s.name === sandbox.name);
          if (currentSandbox) currentSandbox.label = result.label;
          close();
          render();
          reload();
        } catch (err) {
          error.textContent = err.message;
          save.disabled = false;
        }
      } },
      el('h3', {}, 'Rename'), name, error,
      el('div', { class: 'buttons' }, el('button', { type: 'button', onclick: close }, 'Cancel'), save)),
    ]);
    name.select();
  }

  function sandboxCard(s) {
    const label = s.issue ? issueTitle(s.issue) : sandboxLabel(s);
    const pending = pendingLaunches.has(s.launchId) && s.status !== 'running';
    const review = s.branches.filter((b) => b.ahead > 0).length;
    const selected = ui.view === 'sandbox' && s.name === current()?.name;
    return el('button', {
      ...(s.issue ? {} : reorderable(s.name)),
      type: 'button', class: selected ? 'card selected' : 'card', 'aria-current': selected ? 'true' : null,
      'aria-label': `${label}, ${pending ? 'pending' : s.issue ? ISSUE_STATES[s.state] || s.state : s.status}${review && !s.issue ? `, ${review} to review` : ''}`,
      oncontextmenu: (event) => contextMenu(event, label, [
        ...(s.issue ? [] : reorderActions(event.currentTarget)),
        { label: 'Stop', disabled: s.status !== 'running', run: async () => {
          await api('POST', `/api/sandboxes/${encodeURIComponent(s.name)}/stop`);
          await load();
        } },
        ...(s.issue ? [] : [{ label: 'Rename', run: (anchor) => renameSandbox(s, anchor) }]),
        { label: s.issue ? 'Remove issue' : 'Remove', danger: true, disabled: pending, run: async () => {
          await api('DELETE', `/api/sandboxes/${encodeURIComponent(s.name)}`);
          if (ui.selected === s.name) {
            ui.selected = ui.session = null;
            ui.view = 'project';
            remember();
          }
          await load();
        } },
      ]),
      onclick: () => selectSandbox(s.name),
    },
    el('span', { class: `dot ${pending ? 'starting' : s.issue && s.state === 'working' ? 'starting' : s.status}`, 'aria-hidden': 'true' }),
    el('span', { class: 'sandbox-name', title: label }, label),
    s.issue ? el('span', { class: `issue-state ${s.state}` }, ISSUE_STATES[s.state] || s.state)
      : review ? el('span', { class: 'badge review', title: `${review} to review` }, review) : null);
  }

  function renderMain() {
    const main = $('main');
    const s = current();
    if (ui.view === 'settings') {
      if (!(ui.settingsTab === 'credentials' && ui.login && !ui.login.result)) closeTerminal();
      main.replaceChildren(settingsView());
      return;
    }
    if (ui.view === 'project' || ui.view === 'project-settings' || ui.view === 'queued') {
      const project = ui.projects.find((p) => p.path === ui.project);
      closeTerminal();
      if (!project || ui.view === 'project-settings') {
        main.replaceChildren(...(project ? [projectSettingsView(project)] : []));
        return;
      }
      if (ui.view === 'queued') {
        // Leave a half-edited issue alone when the list reloads.
        if ($('queued-form')?.dataset.id !== ui.queued) main.replaceChildren(...queuedView(project));
        return;
      }
      main.replaceChildren(...boardView(project));
      return;
    }
    if (!s) {
      closeTerminal();
      const launch = pendingLaunches.get(selectedLaunchId);
      main.replaceChildren(...(launch ? [el('div', { class: 'head', role: 'status' },
        el('h2', {}, AGENT_APPEARANCE[launch.agent]?.[0] || launch.agent),
        el('span', { class: 'dot starting', 'aria-label': 'Pending' }))] : []));
      return;
    }
    const head = s.issue ? issueHead(s) : el('div', { class: 'head' },
      el('div', { class: 'head-title' }, el('h2', {},
        el('button', { type: 'button', class: 'rename-title', title: 'Click to rename',
          onclick: (event) => renameSandbox(s, event.currentTarget) }, sandboxLabel(s))),
        el('div', { class: 'meta' },
          el('span', { class: `dot ${pendingLaunches.has(s.launchId) ? 'starting' : s.status}`, 'aria-hidden': 'true' }),
          pendingLaunches.has(s.launchId) || s.status === 'starting'
            ? el('span', { class: 'visually-hidden' }, 'Pending') : s.status,
          el('span', { class: 'badge' }, s.network ? 'Network policy' : 'Offline')),
        el('div', { class: 'meta project-path mono' }, `${s.agent} · ${s.project}${s.baseBranch ? ` · ${s.baseBranch}` : ''}`)));
    const review = s.branches.filter((b) => b.ahead > 0).length;
    const tabs = el('div', { class: 'tabs', 'aria-label': 'Sandbox view', role: 'group' },
      ...(s.issue
        ? [...(s.delivery !== 'merge' || s.artifact ? [['result', 'Result']] : []), ['review', `Code${review ? ` (${review})` : ''}`],
           ['terminal', 'Agent'], ['network', 'Network'], ['activity', 'Activity']]
        : [['terminal', 'Terminal'], ['review', `Review${review ? ` (${review})` : ''}`], ['network', 'Network'],
           ['activity', 'Activity']]).map(([key, label]) => el('button', {
        type: 'button', 'aria-pressed': String(ui.tab === key), class: ui.tab === key ? 'on' : '',
        onclick: () => { ui.tab = key; remember(); render(); if (key === 'network') loadNetwork(); if (key === 'activity') loadAudit(); },
      }, label)));
    // Creating the pane detaches the existing terminal, so remember focus before moving it.
    const active = document.activeElement;
    const refocus = term?.box.contains(active);
    let pane;
    if (ui.tab === 'preview') ui.tab = 'result';
    if (ui.tab === 'result' && s.issue) {
      closeTerminal();
      // Rebuilding the page would reload what the agent presented.
      const old = main.querySelector(`.result-pane[data-sandbox="${CSS.escape(s.name)}"]`);
      pane = old && old.dataset.version === `${s.state}|${s.artifact?.url || ''}` ? old : resultPane(s);
    } else if (ui.tab === 'review') { closeTerminal(); pane = reviewPane(s); }
    else if (ui.tab === 'network') { closeTerminal(); pane = networkPane(s); }
    else if (ui.tab === 'activity') { closeTerminal(); pane = activityPane(s); }
    else pane = terminalPane(s);
    const error = s.error ? el('div', { class: 'sandbox-error', role: 'alert' },
      el('div', { class: 'error' }, s.error),
      s.suggestStandardPackages ? el('div', { class: 'sandbox-suggestion' },
        el('span', {}, 'Try Standard packages for a new sandbox.'),
        el('button', { type: 'button', onclick: () => selectProject(s.project, 'project-settings') }, 'Project settings')) : null) : null;
    const note = s.note ? el('div', { class: 'warnbox issue-note', role: 'status' }, s.note) : null;
    const parts = [head, note, tabs, error].filter(Boolean);
    if (pane.parentNode === main) {
      for (const child of [...main.children]) if (child !== pane) child.remove();
      pane.before(...parts);
    } else main.replaceChildren(...parts, pane);
    if (refocus && active.isConnected) active.focus();
    if (term?.refit) term.refit();
  }

  function newIssueDialog(project) {
    const agents = ui.info?.issues || [];
    if (!agents.length) return alertError(new Error('No agent here can take an issue. Start an agent from the list.'));
    const picker = deliveryPicker(project.delivery);
    const text = el('textarea', { rows: 6, placeholder: 'What needs to be done?', 'aria-label': 'What needs to be done?' });
    const agent = agentSelect(project.agent);
    dialog((close) => {
      const add = el('button', { type: 'button', class: 'primary', disabled: true, onclick: act(async () => {
        add.disabled = true;
        try {
          await api('POST', '/api/backlog', { project: project.path, text: text.value, delivery: picker.value(), agent: agent.value });
        } catch (err) { add.disabled = false; throw err; }
        close();
        await load();
      }) }, 'Add to backlog');
      text.oninput = () => { add.disabled = !text.value.trim(); };
      text.addEventListener('keydown', (event) => {
        if (event.key === 'Enter' && (event.ctrlKey || event.metaKey) && !add.disabled) add.click();
      });
      return [el('div', { class: 'form new-issue-form' }, el('h3', {}, 'New issue'), text,
        el('div', { class: 'issue-delivery' },
          el('p', { class: 'issue-delivery-label' }, 'How you review it'), picker.buttons, picker.hint),
        el('div', { class: 'buttons' },
          agents.length > 1 ? el('label', { class: 'issue-agent-field' }, 'Agent', agent) : null,
          el('div', { class: 'issue-actions' }, el('button', { type: 'button', onclick: close }, 'Cancel'), add)))];
    });
    text.focus();
  }

  // The project page: its issues on a board, from the backlog to merged.
  function boardView(project) {
    const mine = ui.sandboxes.filter((x) => x.project === project.path && x.issue)
      .sort((a, b) => (b.created || '').localeCompare(a.created || ''));
    const queued = ui.backlog.filter((i) => i.project === project.path);
    const setting = (patch) => act(async () => {
      await api('POST', '/api/projects/settings', { path: project.path, delivery: project.delivery, agent: project.agent,
                                                    parallel: project.parallel, paused: project.paused, ...patch });
      await load();
    });
    const columns = [
      ['Backlog', queued.map((i) => card(i.text, [deliveryLabel(i.delivery), agentName(i.agent)], () => selectQueued(i.id),
        i.blocked ? [el('span', { class: 'bad' }, i.blocked)] : []))],
      ['Working', mine.filter((x) => ['working', 'merging'].includes(x.state)).map(issueCard)],
      ['Review', mine.filter((x) => ['review', 'waiting', 'failed'].includes(x.state)).map(issueCard)],
      ['Merged', mine.filter((x) => ['merged', 'stopped'].includes(x.state)).map(issueCard)],
    ];
    function card(text, meta, onclick, extra = [], state = null) {
      return el('button', { type: 'button', class: 'board-card', onclick },
        el('div', { class: 'board-title' }, issueTitle(text)),
        el('div', { class: 'board-meta' }, meta.join(' · '), ...extra),
        state);
    }
    function issueCard(x) {
      const commits = x.branches.filter((b) => b.branch !== 'wip').reduce((n, b) => n + b.ahead, 0);
      const extra = [];
      if (x.state === 'review' && commits) extra.push(` · ${commits} commit${commits === 1 ? '' : 's'}`);
      if (x.artifact && x.delivery !== 'merge') extra.push(' · result ready');
      return card(x.issue, [deliveryLabel(x.delivery), agentName(x.agent)], () => selectSandbox(x.name), extra,
        ['waiting', 'failed'].includes(x.state) || x.note
          ? el('div', { class: `board-state ${x.state}` }, x.note || ISSUE_STATES[x.state]) : null);
    }
    const pace = project.paused ? 'Paused: agents leave the backlog alone.'
      : `${project.parallel === 1 ? 'One agent' : `Up to ${project.parallel} agents`} at a time.`;
    return [
      el('div', { class: 'head' }, el('div', { class: 'head-title' }, el('h2', {}, project.name),
        el('div', { class: 'meta' }, el('span', { class: 'note' }, pace),
          queued.length || project.paused
            ? el('button', { type: 'button', class: 'link', onclick: setting({ paused: !project.paused }) }, project.paused ? 'Resume' : 'Pause') : null)),
        el('button', { type: 'button', class: 'primary', disabled: !!project.missing, onclick: () => newIssueDialog(project) }, '+ New issue')),
      mine.length || queued.length
        ? el('div', { class: 'board' }, columns.map(([label, cards]) => el('section', { class: 'board-column', 'aria-label': label },
          el('h3', {}, label, el('span', { class: 'board-count' }, cards.length || '')), el('div', { class: 'board-cards' }, cards))))
        : el('div', { class: 'pane board-empty' }, el('h3', {}, 'No issues yet'),
          el('div', { class: 'note' }, 'Write what needs doing. An agent picks it up, shows you the result, and you merge it.'),
          el('div', { class: 'reply' }, el('button', { type: 'button', class: 'primary', disabled: !!project.missing,
            onclick: () => newIssueDialog(project) }, '+ New issue'))),
    ];
  }

  // A queued issue: change it before an agent takes it, or remove it.
  function queuedView(project) {
    const item = ui.backlog.find((i) => i.id === ui.queued);
    if (!item) return [];
    const picker = deliveryPicker(item.delivery);
    const text = el('textarea', { rows: 8, 'aria-label': 'Issue' }, item.text);
    const agent = agentSelect(item.agent);
    const url = `/api/backlog/${encodeURIComponent(item.id)}`;
    return [
      el('div', { class: 'head' }, el('div', { class: 'head-title' }, el('h2', {}, 'Queued issue'),
        el('div', { class: 'meta project-path mono' }, project.path))),
      el('div', { class: 'pane issue-form', id: 'queued-form', dataset: { id: item.id } },
        item.blocked ? el('div', { class: 'warnbox', role: 'status' }, item.blocked, ' Save to try again.')
          : el('div', { class: 'note' }, project.paused ? 'Paused: no agent will take it.' : 'Waiting for an agent.'),
        el('div', { class: 'issue-card' }, text,
          el('div', { class: 'issue-bar' }, picker.buttons, el('span', { class: 'issue-spacer' }),
            (ui.info?.issues || []).length > 1 ? agent : null)),
        picker.hint,
        el('div', { class: 'reply' },
          el('button', { type: 'button', class: 'primary', onclick: act(async () => {
            if (!text.value.trim()) return;
            await api('POST', url, { text: text.value, delivery: picker.value(), agent: agent.value });
            await load();
            ui.view = 'project'; ui.queued = null; remember(); render();
          }) }, 'Save'),
          el('button', { type: 'button', class: 'danger', onclick: act(async () => {
            await api('DELETE', url);
            ui.view = 'project'; ui.queued = null; remember();
            await load();
          }) }, 'Remove'))),
    ];
  }

  // The head of an issue: what it asks, where it stands, how you review it.
  function issueHead(s) {
    const title = issueTitle(s.issue);
    return el('div', { class: 'head' },
      el('div', { class: 'head-title' }, el('h2', {}, title),
        s.issue.trim() !== title ? el('div', { class: 'issue-prompt' }, s.issue) : null,
        el('div', { class: 'meta' },
          el('span', { class: `issue-state ${s.state}` }, ISSUE_STATES[s.state] || s.state),
          el('span', { class: 'badge' }, deliveryLabel(s.delivery)),
          el('span', { class: 'badge' }, agentName(s.agent))),
        el('div', { class: 'meta project-path mono' }, `${s.project}${s.baseBranch ? ` · ${s.baseBranch}` : ''}`)));
  }

  async function acceptIssue(name, anchor) {
    const url = `/api/sandboxes/${encodeURIComponent(name)}/accept`;
    try { await api('POST', url, {}); } catch (err) {
      const host = err.body?.host;
      if (!host?.length) throw err;
      if (!(await confirmDialog(`Merge into ${current()?.baseBranch || 'the current branch'}?`,
        ['Changes files that run on your machine.', host.join(', ')], 'Merge', { anchor }))) return;
      await api('POST', url, { force: true });
    }
    await load();
  }

  // Ask the agent for changes: typed into its session, which opens.
  function sendBackDialog(name) {
    const text = el('textarea', { rows: 6, placeholder: 'What should change?', 'aria-label': 'Feedback' });
    dialog((close) => [el('div', { class: 'form' }, el('h3', {}, 'Send back'), text,
      el('div', { class: 'buttons' },
        el('button', { type: 'button', onclick: close }, 'Cancel'),
        el('button', { type: 'button', class: 'primary', onclick: act(async () => {
          if (!text.value.trim()) return;
          await api('POST', `/api/sandboxes/${encodeURIComponent(name)}/send-back`, { text: text.value });
          close();
          ui.tab = 'terminal';
          remember();
          await load();
        }) }, 'Send back')))]);
    text.focus();
  }

  // What the agent presented, in a frame of its own origin with no access to gbx.
  function resultPane(s) {
    const name = s.name;
    const url = s.artifact?.url;
    const open = s.state !== 'merged' && s.state !== 'merging';
    const bar = open ? el('div', { class: 'reply' },
      el('button', { type: 'button', class: 'primary', onclick: act((event) => acceptIssue(name, event.currentTarget)) },
        s.baseBranch ? `Merge into ${s.baseBranch}` : 'Merge'),
      el('button', { type: 'button', onclick: () => sendBackDialog(name) }, 'Send back'),
      el('button', { type: 'button', onclick: () => { ui.tab = 'review'; remember(); render(); } }, 'See the code')) : null;
    const body = url
      ? [el('iframe', { class: 'preview-frame', title: 'Result', src: url, sandbox: 'allow-scripts allow-forms allow-modals' }),
         el('div', { class: 'note' }, el('a', { href: url, target: '_blank', rel: 'noopener' }, 'Open in a browser'),
           ` · presented ${when(s.artifact.at)}`)]
      : [el('div', { class: 'note', role: 'status' }, s.state === 'merged' ? 'Merged.'
        : ['working', 'merging'].includes(s.state) ? 'The agent shows what it made here when it is done.'
        : 'The agent did not present a result. Read the code instead.')];
    return el('div', { class: 'pane result-pane', dataset: { sandbox: name, version: `${s.state}|${url || ''}` } },
      bar, el('div', { class: 'preview-body' }, ...body));
  }

  function terminalPane(s) {
    const starting = pendingLaunches.has(s.launchId) || startingSessions.has(s.name) || s.status === 'starting';
    const running = s.sessions.filter((x) => x.running);
    if (!running.find((x) => x.id === ui.session)) ui.session = running.length ? running[running.length - 1].id : null;
    const start = (command) => () => startSandboxSession(s.name, command);
    const bar = el('div', { class: 'sessions' },
      ...running.map((x) => el('div', {
        class: x.id === ui.session ? 'session-tab on' : 'session-tab',
        // Middle click closes the terminal, like a browser tab.
        onmousedown: (event) => { if (event.button === 1) event.preventDefault(); },
        onauxclick: (event) => { if (event.button === 1) { event.preventDefault(); endSession(x.id)(event); } },
      },
        el('button', { type: 'button', class: 'session-label', title: `started ${when(x.started)}`,
                       'aria-pressed': String(x.id === ui.session),
                       onclick: () => { ui.session = x.id; renderMain(); } },
          x.label.length > 40 ? `${x.label.slice(0, 40)}…` : x.label),
        el('button', { type: 'button', class: 'session-close', title: 'Close terminal',
                       'aria-label': `Close terminal: ${x.label}`, onclick: endSession(x.id) }, '×'))),
      running.length ? el('button', {
        type: 'button', class: 'terminal-more', 'aria-label': 'More terminals', title: 'More terminals', disabled: starting,
        onclick: (event) => contextMenu(event, 'More terminals', [
          { label: `New ${AGENT_APPEARANCE[s.agent]?.[0] || s.agent} terminal`, run: start(undefined) },
          ...(s.agent !== 'shell' ? [{ label: 'New shell', run: start(['bash', '-l']) }] : []),
        ]),
      }, '⋯') : !starting ? el('button', { type: 'button', onclick: act(start(undefined)) }, 'Start') : null);
    if (!ui.session) {
      closeTerminal();
      return el('div', { class: 'pane' }, bar);
    }
    const t = openTerminal(ui.session);
    return el('div', { class: 'pane terminal-pane' }, bar, t.box);
  }

  function patchView(patch) {
    const pre = el('pre', { class: 'patch' });
    const lines = patch.split('\n');
    const shown = lines.slice(0, 5000);
    for (const line of shown) {
      const cls = line.startsWith('diff --git') ? 'file' : line.startsWith('@@') ? 'hunk'
        : line.startsWith('+') && !line.startsWith('+++') ? 'add' : line.startsWith('-') && !line.startsWith('---') ? 'del' : '';
      pre.append(el('span', { class: cls }, line || ' '));
    }
    if (lines.length > shown.length) pre.append(el('span', { class: 'hunk' }, `… ${lines.length - shown.length} more lines`));
    return pre;
  }

  function reviewPane(s) {
    if (!s.branches.length) {
      return el('div', { class: 'pane' }, el('div', { class: 'note' },
        'Changes appear here when the session ends.'));
    }
    if (s.baseBranch && !s.baseTip) {
      return el('div', { class: 'pane' }, el('div', { class: 'error' }, `Base branch ${s.baseBranch} is missing.`));
    }
    const branch = s.branches.find((b) => b.branch === ui.branch) || s.branches.find((b) => b.ahead > 0) || s.branches[0];
    ui.branch = branch.branch;
    const list = el('div', { class: 'branches' }, ...s.branches.map((b) => el('button', {
      type: 'button', class: `branch${b.branch === ui.branch ? ' on' : ''}`,
      onclick: () => { ui.branch = b.branch; renderMain(); },
    }, el('code', { title: b.ref }, b.branch), el('span', { class: 'badge' }, b.ahead ? `+${b.ahead}` : 'merged'),
       el('span', {}, b.subject), el('span', { class: 'when' }, when(b.date)))));
    return el('div', { class: 'pane' }, list, reviewDetails(s, branch));
  }

  function reviewDetails(s, branch) {
    loadDiff(s, branch);
    const d = ui.diff;
    if (d.loading) return [el('div', { class: 'note', role: 'status' }, 'Loading…')];
    if (d.error) return [
      el('div', { class: 'error', role: 'alert' }, d.error),
      el('div', {}, el('button', { type: 'button', onclick: () => { ui.diff = null; renderMain(); } }, 'Retry')),
    ];

    const data = d.data;
    const hostFiles = data.files.filter((f) => f.runsOnHost);
    return [
      el('div', {}, el('strong', {}, `${data.commits.length} commit${data.commits.length === 1 ? '' : 's'}`),
        s.baseBranch ? ` against ${s.baseBranch}` : ''),
      el('ul', {}, ...data.commits.map((c) => el('li', {}, el('code', {}, c.sha.slice(0, 8)), ' ', c.subject,
                                                      el('span', { class: 'note' }, ` (${c.author}, ${when(c.date)})`)))),
      hostFiles.length ? el('div', { class: 'warnbox' },
        'Changes files that run on your machine when you build, test or open the project: ',
        hostFiles.map((f) => f.file).join(', '), '. Read them before merging.') : null,
      scrollTable('Changed files', 'files', ...data.files.map((f) => el('tr', {},
        el('td', { class: 'num' }, f.added === null ? 'bin' : `+${f.added}`),
        el('td', { class: 'num' }, f.removed === null ? '' : `-${f.removed}`),
        el('td', { class: f.runsOnHost ? 'hostfile' : '' }, f.file)))),
      el('div', { class: 'reply' },
        el('button', { type: 'button', class: 'primary', disabled: data.commits.length === 0, onclick: act(async (event) => {
          const anchor = event.currentTarget;
          if (hostFiles.length && !(await confirmDialog(`Merge into ${s.baseBranch || 'the current branch'}?`,
            ['Changes files that run on your machine.', hostFiles.map((f) => f.file).join(', ')], 'Merge', { anchor }))) return;
          await api('POST', `/api/sandboxes/${encodeURIComponent(s.name)}/merge`, { branch: branch.branch });
          await load();
        }) }, s.baseBranch ? `Merge into ${s.baseBranch}` : 'Merge'),
        el('button', { type: 'button', class: 'danger', onclick: act(async (event) => {
          const anchor = event.currentTarget;
          if (!(await confirmDialog(`Delete ${data.branch}?`, ['The sandbox keeps its copy and may push it again.'],
            'Delete', { danger: true, anchor }))) return;
          await api('POST', `/api/sandboxes/${encodeURIComponent(s.name)}/delete-branch`, { branch: branch.branch });
          await load();
        }) }, 'Delete branch'),
        s.issue ? el('button', { type: 'button', onclick: () => sendBackDialog(s.name) }, 'Send back') : null),
      patchView(data.patch),
      data.truncated ? el('div', { class: 'note' }, 'The diff is truncated; see it with git.') : null];
  }

  function networkPane(s) {
    const pane = el('div', { class: 'pane' });
    if (!ui.network || ui.network.name !== s.name) { pane.append(el('div', { class: 'note' }, 'Loading…')); return pane; }
    const groups = new Map();
    for (const e of ui.network.entries) {
      const key = `${e.decision} ${e.host}:${e.port}`;
      const g = groups.get(key) || { decision: e.decision, host: e.host, port: e.port, count: 0, sent: 0, received: 0,
                                     rule: e.rule, secrets: new Set(), last: e.time };
      g.count++;
      g.sent += (e.sent || 0);
      g.received += (e.received || e.bytes || 0);
      for (const x of e.secrets || []) g.secrets.add(x);
      g.last = e.time; g.rule = e.rule;
      groups.set(key, g);
    }
    const rows = [...groups.values()].sort((a, b) => (a.last < b.last ? 1 : -1));
    const allow = (g, sandbox) => act(async (event) => {
      const resource = g.port === 443 || g.port === 80 ? g.host : `${g.host}:${g.port}`;
      if (!(await confirmDialog(`Allow ${resource}?`, [sandbox ? `For ${sandboxLabel(s)} only.` : 'For all sandboxes.',
        'Anything the sandbox can reach, it can also send your code to.'], 'Allow', { anchor: event.currentTarget }))) return;
      await api('POST', '/api/policy/rules', { action: 'allow', resource, sandbox: sandbox ? s.name : null });
      loadNetwork();
    });
    pane.append(el('div', { class: 'note' }, `Default policy: ${ui.policy ? ui.policy.default : '?'}. `,
      'Sandboxes never reach this machine, your LAN or each other.'));
    if (!rows.length) { pane.append(el('div', { class: 'note' }, 'No connections yet.')); return pane; }
    pane.append(scrollTable('Network connections', 'list',
      el('tr', {}, ...['Decision', 'Host', 'Count', 'Sent', 'Received', 'Secret', 'Last', 'Rule', ''].map((h) => el('th', {}, h))),
      ...rows.map((g) => el('tr', {},
        el('td', { class: g.decision }, g.decision === 'deny' ? 'blocked' : 'allowed'),
        el('td', { class: 'mono' }, `${g.host}:${g.port}`), el('td', {}, String(g.count)),
        el('td', {}, bytes(g.sent)), el('td', {}, bytes(g.received)),
        el('td', {}, [...g.secrets].join(', ')), el('td', {}, when(g.last)), el('td', { class: 'note' }, g.rule || ''),
        el('td', {}, g.decision === 'deny' && /not allowed by policy/.test(g.rule || '')
          ? [el('button', { type: 'button', onclick: allow(g, true) }, 'Allow here'), ' ',
             el('button', { type: 'button', onclick: allow(g, false) }, 'Allow everywhere')] : null)))));
    return pane;
  }

  function activityPane(s) {
    const pane = el('div', { class: 'pane' });
    if (!ui.audit || ui.audit.name !== s.name) { pane.append(el('div', { class: 'note' }, 'Loading…')); return pane; }
    pane.append(activityTable(ui.audit.entries));
    return pane;
  }

  function scrollTable(label, className, ...rows) {
    return el('div', { class: 'table-scroll', tabIndex: 0, role: 'region', 'aria-label': label },
      el('table', { class: className }, ...rows));
  }

  function activityTable(entries) {
    if (!entries.length) return el('div', { class: 'note' }, 'No activity yet.');
    const describe = (e) => {
      const { time, event, sandbox, ...rest } = e;
      if (event === 'push') return (rest.changes || []).map((c) => `${c.branch}: ${c.from ? c.from.slice(0, 8) : 'new'} → ${c.to ? c.to.slice(0, 8) : 'deleted'}`).join(', ');
      return Object.entries(rest).map(([k, v]) => `${k}=${typeof v === 'string' ? v : JSON.stringify(v)}`).join(' ');
    };
    return scrollTable('Activity log', 'list activity-log', el('tr', {}, el('th', {}, 'When'), el('th', {}, 'Event'), el('th', {}, 'Details')),
      ...entries.slice().reverse().map((e) => el('tr', {},
        el('td', { title: e.time }, when(e.time)), el('td', {}, e.event), el('td', { class: 'mono' }, describe(e)))));
  }

  // Settings: credentials, network rules, activity, cleanup.

  function projectSettingsView(project) {
    const active = project.environment || 'automatic';
    const manifests = project.manifests || [];
    const choices = [
      { value: 'none', label: 'Standard packages', icon: '◫' },
      { value: 'automatic', label: 'Automatic', icon: '⟳',
        detail: 'Uses manifest.scm if present, then guix.scm, then standard packages.' },
      ...['manifest.scm', 'guix.scm'].filter((value) => manifests.includes(value) || active === value)
        .map((value) => ({ value, label: value, icon: '▤', available: manifests.includes(value) })),
    ];
    const save = async (value) => {
      if (value === active || updatingEnvironments.has(project.path)) return;
      updatingEnvironments.add(project.path);
      renderMain();
      try {
        const result = await api('POST', '/api/projects/environment', { path: project.path, environment: value });
        appliedLoadVersion = ++loadVersion;
        const item = ui.projects.find((p) => p.path === project.path);
        if (item) item.environment = result.environment;
        reload();
      } finally {
        updatingEnvironments.delete(project.path);
        if (ui.project === project.path && ui.view === 'project-settings') {
          renderMain();
          $(`environment-${value}`)?.focus({ preventScroll: true });
        }
      }
    };
    return el('div', {},
      el('div', { class: 'head settings-head' }, el('h2', {}, 'Project settings'),
        el('button', { type: 'button', class: 'close-settings', 'aria-label': 'Close project settings',
                       title: 'Close project settings', onclick: () => {
          selectProject(project.path);
          $('project-settings')?.focus({ preventScroll: true });
        } })),
      el('div', { class: 'pane' }, el('h3', { id: 'environment-heading' }, 'Environment'),
        el('div', { class: 'environment-options', role: 'group', 'aria-labelledby': 'environment-heading' },
          choices.map(({ value, label, icon, detail, available = true }) => el('button', {
            id: `environment-${value}`, type: 'button', class: 'environment-option',
            disabled: updatingEnvironments.has(project.path) || !available,
            'aria-pressed': String(value === active), onclick: act(() => save(value)),
          }, el('span', { class: 'environment-icon', 'aria-hidden': 'true' }, icon),
          el('span', { class: 'environment-label' }, label,
            detail || !available ? el('span', { class: 'note' }, detail || 'File missing') : null),
          value === active ? el('span', { class: 'environment-check', 'aria-hidden': 'true' }, '✓') : null)))),
      issuesSettings(project));
  }

  // What a new issue starts with in this project.
  function issuesSettings(project) {
    const picker = deliveryPicker(project.delivery);
    const agent = agentSelect(project.agent);
    const parallel = el('input', { type: 'number', min: 1, max: 8, value: project.parallel, 'aria-label': 'Agents at a time' });
    return el('div', { class: 'pane' }, el('h3', {}, 'Issues'),
      el('div', { class: 'note' }, 'Each issue can choose its own review. These are what a new issue starts with.'),
      picker.buttons, picker.hint,
      el('label', { class: 'field' }, 'Agent', agent),
      el('label', { class: 'field' }, 'Agents at a time', parallel),
      el('div', { class: 'reply' }, el('button', { type: 'button', class: 'primary', onclick: act(async () => {
        await api('POST', '/api/projects/settings', { path: project.path, delivery: picker.value(), agent: agent.value,
                                                      parallel: parallel.value, paused: project.paused });
        await load();
      }) }, 'Save')));
  }

  function closeSettings() {
    ui.view = settingsReturnView === 'project-settings' ? 'project-settings'
      : current() || selectedLaunchId ? 'sandbox' : 'project';
    settingsReturnView = null;
    remember();
    render();
    $('settings').focus({ preventScroll: true });
  }

  function settingsView() {
    const title = SETTINGS_SECTIONS.find(([key]) => key === ui.settingsTab)?.[1];
    const pane = { appearance: appearancePane, credentials: credentialsPane, network: policyPane, activity: globalActivityPane,
                   cleanup: cleanupPane }[ui.settingsTab]();
    return el('div', {}, el('div', { class: 'head settings-head' }, el('h2', {}, title),
      el('button', { type: 'button', class: 'close-settings', 'aria-label': 'Close settings', title: 'Close settings',
                     onclick: closeSettings })), pane);
  }

  function appearancePane() {
    return el('div', { class: 'pane' }, el('div', { class: 'theme-options', role: 'group', 'aria-label': 'Theme' },
      THEMES.map(([value, label]) => el('button', {
        type: 'button', 'aria-pressed': String(ui.theme === value), onclick: (event) => {
          ui.theme = value;
          remember();
          applyTheme();
          for (const button of event.currentTarget.parentElement.children) {
            button.setAttribute('aria-pressed', String(button === event.currentTarget));
          }
        },
      }, label))));
  }

  function startLogin(service) {
    return act(async () => {
      closeTerminal();
      const r = await api('POST', '/api/login', { service, cols: 200, rows: 24 });
      ui.login = { service, id: r.id, result: null };
      ui.view = 'settings'; ui.settingsTab = 'credentials';
      renderMain();
    });
  }

  function setSecret(service, env, anchor) {
    const input = el('input', { type: 'password', autocomplete: 'off', required: true, placeholder: 'paste the key' });
    const error = el('div', { class: 'error' });
    localPanel(anchor, (close) => [el('form', { onsubmit: async (e) => {
      e.preventDefault();
      try { await api('POST', '/api/secrets', { service, value: input.value }); close(); load(); } catch (err) { error.textContent = err.message; }
    } },
      el('h3', {}, `Key for ${service}`),
      el('p', { class: 'note' }, `Sandboxes see ${env.join(', ')} set to a placeholder; the proxy puts the real key in requests to ${service}'s hosts.`),
      input, error,
      el('div', { class: 'buttons' }, el('button', { type: 'button', onclick: close }, 'Cancel'),
        el('button', { type: 'submit', class: 'primary' }, 'Store')))]);
    input.focus();
  }

  function credentialsPane() {
    const pane = el('div', { class: 'pane' });
    const lg = ui.login;
    if (lg) {
      const label = ui.info && ui.info.logins[lg.service] ? ui.info.logins[lg.service].label : lg.service;
      const hint = ui.info && ui.info.logins[lg.service] && ui.info.logins[lg.service].hint;
      pane.append(el('h3', {}, `Signing in to ${label}`),
        el('div', { class: 'note' }, 'In a throwaway sandbox, so the agent never runs on your machine.', hint ? ` ${hint[0].toUpperCase()}${hint.slice(1)}.` : ''));
      if (!lg.result) {
        const t = openTerminal(lg.id, { cols: (ui.info && ui.info.logins[lg.service] || {}).cols || 200, rows: 24 });
        pane.append(t.box, el('div', { class: 'reply' }, el('button', { type: 'button', onclick: endSession(lg.id) }, 'End')));
      } else {
        pane.append(el('div', { class: lg.result === 'stored' ? 'note' : 'error' }, lg.result === 'stored'
          ? `Logged in; stored the credential as secret '${lg.service}'.`
          : 'Not logged in. You can paste a key below instead.'),
        el('div', { class: 'reply' }, el('button', { type: 'button', onclick: () => { ui.login = null; renderMain(); } }, 'Done')));
      }
    }
    pane.append(el('div', { class: 'note' }, 'Keys stay on this machine. Sandboxes only see placeholders; the proxy adds the real key to requests to the service\'s hosts.'));
    pane.append(scrollTable('Service credentials', 'list',
      el('tr', {}, ...['Service', 'Status', 'Variables', 'Hosts', ''].map((h) => el('th', {}, h))),
      ...ui.secrets.map((x) => el('tr', {},
        el('td', {}, x.service), el('td', { class: x.set ? 'allow' : '' }, x.set ? 'set' : '-'),
        el('td', { class: 'mono' }, x.env.join(', ')), el('td', { class: 'mono' }, x.hosts.join(', ')),
        el('td', {},
          x.login ? [el('button', { type: 'button', disabled: !!(ui.login && !ui.login.result), onclick: startLogin(x.service) }, x.set ? 'Log in again' : 'Log in'), ' '] : null,
          x.structured ? null : [el('button', { type: 'button', onclick: (event) => setSecret(x.service, x.env, event.currentTarget) }, 'Set key'), ' '],
          x.set ? el('button', { type: 'button', class: 'danger', onclick: act(async (event) => {
            if (!(await confirmDialog(`Remove the ${x.service} secret?`, ['Sandboxes lose access to the service.'], 'Remove',
              { danger: true, anchor: event.currentTarget }))) return;
            await api('POST', '/api/secrets/remove', { service: x.service }); load();
          }) }, 'Remove') : null)))));
    return pane;
  }

  function policyPane() {
    const pane = el('div', { class: 'pane' });
    if (!ui.policy) return pane;
    const preset = el('select', { onchange: act(async (e) => {
      const selected = e.target.value;
      e.target.value = ui.policy.default;
      if (!(await confirmDialog(`Default network policy: ${selected}?`, [
        selected === 'allow-all' ? 'Sandboxes will reach any public host, and can send your code to any of them.'
          : 'Applies to all sandboxes, at their next connection.'], 'Change', { anchor: e.currentTarget }))) return;
      await api('POST', '/api/policy/default', { preset: selected });
      load();
    }) }, ...ui.policy.presets.map((p) => el('option', { value: p }, p)));
    preset.value = ui.policy.default;
    const resource = el('input', { 'aria-label': 'Hosts or addresses', placeholder: 'example.com, *.example.org, 10.0.0.5:11434', required: true, size: 36 });
    const action = el('select', { 'aria-label': 'Rule action' }, el('option', { value: 'allow' }, 'allow'), el('option', { value: 'deny' }, 'deny'));
    const scope = el('select', { 'aria-label': 'Rule scope' }, el('option', { value: '' }, 'all sandboxes'),
      ...ui.sandboxes.map((x) => el('option', { value: x.name },
        `${ui.projects.find((project) => project.path === x.project)?.name || x.project} / ${sandboxLabel(x)}`)));
    const error = el('div', { class: 'error' });
    pane.append(el('label', { class: 'reply' }, 'Default network policy', preset),
      el('div', { class: 'note' }, PRESET_TEXT[ui.policy.default]),
      el('div', { class: 'note' }, 'Private and local addresses are blocked unless a rule names the IP.'),
      el('form', { class: 'reply', onsubmit: async (e) => {
        e.preventDefault(); error.textContent = '';
        try {
          await api('POST', '/api/policy/rules', { action: action.value, resources: resource.value.split(',').map((x) => x.trim()).filter(Boolean),
                                                   sandbox: scope.value || null });
          resource.value = ''; load();
        } catch (err) { error.textContent = err.message; }
      } }, action, resource, 'for', scope, el('button', { type: 'submit', class: 'primary' }, 'Add rule')),
      error);
    pane.append(ui.policy.rules.length ? scrollTable('Network rules', 'list',
      el('tr', {}, ...['Action', 'Resource', 'Sandbox', ''].map((h) => el('th', {}, h))),
      ...ui.policy.rules.map((r) => el('tr', {}, el('td', { class: r.action }, r.action), el('td', { class: 'mono' }, r.resource),
        el('td', {}, r.sandbox || 'all'),
        el('td', {}, el('button', { type: 'button', onclick: act(async () => { await api('POST', '/api/policy/remove-rule', { id: r.id }); load(); }) }, 'Remove')))))
      : el('div', { class: 'note' }, 'No rules.'));
    pane.append(el('div', { class: 'reply' }, el('button', { type: 'button', class: 'danger', onclick: act(async (event) => {
      if (!(await confirmDialog('Reset the policy?', ['Removes all rules and goes back to the balanced default.'], 'Reset',
        { danger: true, anchor: event.currentTarget }))) return;
      await api('POST', '/api/policy/reset'); load();
    }) }, 'Reset policy')));
    return pane;
  }

  function globalActivityPane() {
    if (!ui.globalAudit) { loadGlobalAudit(); return el('div', { class: 'pane' }, el('div', { class: 'note' }, 'Loading…')); }
    return el('div', { class: 'pane' }, activityTable(ui.globalAudit));
  }

  function cleanupPane() {
    const stopped = ui.sandboxes.filter((x) => x.status === 'stopped' || x.status === 'failed');
    const removeAll = (list, title) => act(async (event) => {
      if (!(await confirmDialog(title, [list.map(sandboxLabel).join(', '), 'Pushed branches stay in your repositories.'],
        'Remove', { danger: true, anchor: event.currentTarget }))) return;
      for (const x of list) await api('DELETE', `/api/sandboxes/${encodeURIComponent(x.name)}`);
      ui.selected = null; load();
    });
    return el('div', { class: 'pane' },
      el('div', { class: 'note' }, 'Removing a sandbox deletes its clone; what it pushed stays in your repository as gbx/NAME/* branches.'),
      el('div', { class: 'reply' },
        el('button', { type: 'button', disabled: !stopped.length, onclick: removeAll(stopped, `Remove ${stopped.length} stopped sandbox(es)?`) }, `Remove stopped sandboxes (${stopped.length})`),
        el('button', { type: 'button', class: 'danger', disabled: !ui.sandboxes.length,
                       onclick: removeAll(ui.sandboxes, `Stop and remove all ${ui.sandboxes.length} sandboxes?`) }, 'Remove all sandboxes')),
      el('div', { class: 'note' }, `gbx ${ui.info ? ui.info.version : ''}, state in ${ui.info ? ui.info.state : ''}`));
  }

  // Project switching and repository discovery.

  const repositorySources = ['/api/repositories', '/api/repositories?scope=outside'].map((url) =>
    ({ url, entries: [], request: null, error: '' }));
  let inlineProjectSearch = null;
  let popupProjectSearch = null;

  function updateRepositoryOptions() {
    inlineProjectSearch?.refresh();
    if ($('dialog').open) popupProjectSearch?.refresh();
  }

  function discoverRepositories() {
    for (const source of repositorySources) {
      if (source.request) continue;
      source.error = '';
      source.request = api('GET', source.url).then((entries) => {
        source.entries = entries;
      }).catch((err) => {
        source.error = err.message;
      }).finally(() => {
        source.request = null;
        updateRepositoryOptions();
      });
    }
  }

  function projectSearch(id, { close } = {}) {
    let matches = [];
    let signature = '';
    let active = 0;
    let navigated = false;
    let adding = false;
    let error = '';
    const search = el('input', {
      id, class: 'project-query', type: 'text', placeholder: 'Find projects…', autocomplete: 'off',
      spellcheck: false, title: 'Find projects (Ctrl+P)', role: 'combobox',
      'aria-label': 'Switch or add a project', 'aria-controls': id + '-matches',
      'aria-autocomplete': 'list', 'aria-expanded': 'false',
      'aria-keyshortcuts': close ? null : 'Control+P',
      onfocus: open, oninput: () => {
        error = '';
        navigated = false;
        open();
        active = 0;
        results.scrollTop = 0;
        activeResult();
      }, onkeydown: navigate,
    });
    const results = el('div', { id: id + '-matches', class: 'project-matches', role: 'listbox',
      'aria-label': 'Project matches' });
    const status = el('div', { class: 'note project-match-status', role: 'status' });
    const dropdown = el('div', { class: 'project-dropdown', hidden: true }, results, status);
    const element = el('div', { class: 'project-search' },
      el('div', { class: 'project-query-field' }, search,
        close ? null : el('kbd', { class: 'project-shortcut', 'aria-hidden': 'true' }, 'Ctrl+P')),
      dropdown);

    function activeResult(scroll = false) {
      for (const [index, option] of Array.from(results.children).entries()) {
        option.setAttribute('aria-selected', String(index === active));
      }
      const option = results.children[active];
      if (option) {
        search.setAttribute('aria-activedescendant', option.id);
        if (scroll) {
          const viewport = results.getBoundingClientRect();
          const row = option.getBoundingClientRect();
          const offset = Math.min(0, row.top - viewport.top) || Math.max(0, row.bottom - viewport.bottom);
          results.scrollTop += offset;
        }
      } else search.removeAttribute('aria-activedescendant');
    }

    function refresh() {
      if (dropdown.hidden || !element.isConnected) return;
      const words = search.value.trim().toLowerCase().split(/\s+/);
      const matchesQuery = ({ path, name }) => words.every((word) =>
        name.toLowerCase().includes(word) || path.toLowerCase().includes(word));
      const existing = ordered(ui.projects, (project) => project.path, ui.projectOrder);
      const added = new Set(existing.map((project) => project.path));
      const home = ui.info?.home;
      const homePrefix = home?.endsWith('/') ? home : home + '/';
      const inHome = (project) => !!home && (project.path === home || project.path.startsWith(homePrefix));
      const preferredPath = (a, b) => Number(inHome(b)) - Number(inHome(a)) || a.path.length - b.path.length;
      const projects = existing.filter(matchesQuery).sort(preferredPath);
      const available = repositorySources.flatMap((source) => source.entries)
        .filter((repo) => !added.has(repo.path) && matchesQuery(repo)).sort(preferredPath);
      const nextSignature = JSON.stringify([projects.map((project) => project.path), available.map((repo) => repo.path)]);
      if (signature !== nextSignature) {
        signature = nextSignature;
        const previous = navigated ? matches[active]?.path : null;
        matches = [...projects, ...available];
        active = Math.max(0, matches.findIndex((project) => project.path === previous));
        results.replaceChildren(...matches.map((project, index) => {
          const discovered = index >= projects.length;
          return el('button', {
            id: results.id + '-' + index, type: 'button', role: 'option', tabIndex: -1,
            class: discovered ? 'project-match discovered' : 'project-match', title: project.path,
            'aria-label': (discovered ? 'Add ' : 'Switch to ') + project.name + ', ' + project.path,
            onmousedown: (event) => event.preventDefault(),
            onclick: () => choose(project, discovered),
          }, el('span', { class: 'project-match-icon', 'aria-hidden': 'true' }, projectIcon(project.path),
            discovered ? el('span', { class: 'repository-mark' }, '+') : null),
          el('span', { class: 'project-match-label' },
            el('span', {}, project.name), el('small', { class: 'note' }, project.path)));
        }));
      }
      activeResult();
      status.textContent = error || repositorySources.find((source) => source.error)?.error ||
        (repositorySources.some((source) => source.request) ? 'Finding repositories…' :
        matches.length ? '' : 'No matching projects or repositories.');
      status.hidden = !status.textContent;
      results.hidden = !matches.length;
    }

    function open() {
      if (dropdown.hidden) {
        dropdown.hidden = false;
        search.setAttribute('aria-expanded', 'true');
        discoverRepositories();
      }
      refresh();
    }

    function hide() {
      dropdown.hidden = true;
      search.setAttribute('aria-expanded', 'false');
      search.removeAttribute('aria-activedescendant');
    }

    async function choose(project, discovered) {
      if (adding) return;
      let path = project.path;
      if (discovered) {
        adding = true;
        try {
          const added = await api('POST', '/api/projects', { path });
          path = added.path;
          await load();
        } catch (err) {
          error = err.message;
          refresh();
          return;
        } finally {
          adding = false;
        }
      }
      error = '';
      search.value = '';
      hide();
      close?.();
      selectProject(path);
      $('project-' + encodeURIComponent(path))?.focus();
    }

    function navigate(event) {
      if (event.isComposing) return;
      if (event.key === 'Escape' && !dropdown.hidden) {
        hide();
        close?.();
      } else if (event.key === 'Enter') {
        if (dropdown.hidden) open();
        else results.children[active]?.click();
      } else if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
        if (dropdown.hidden) open();
        else if (matches.length) {
          const step = event.key === 'ArrowDown' ? 1 : -1;
          active = (active + step + matches.length) % matches.length;
          navigated = true;
          activeResult(true);
        }
      } else return;
      event.preventDefault();
    }

    function focus() {
      search.focus();
      search.select();
      open();
    }

    return { element, focus, refresh, hide };
  }

  function inlineRepositoryPicker() {
    inlineProjectSearch = projectSearch('add-project');
    return inlineProjectSearch.element;
  }

  function dismissRepositoryOptions(event) {
    if (!inlineProjectSearch?.element.contains(event.target)) inlineProjectSearch?.hide();
  }

  function openProjectSwitcher(event) {
    if (event.key.toLowerCase() !== 'p' || !event.ctrlKey || event.altKey || event.metaKey || event.shiftKey) return;
    const modal = $('dialog');
    if (modal.open && !modal.contains(popupProjectSearch?.element)) return;
    event.preventDefault();
    event.stopPropagation();
    if (!modal.open) dialog((close) => {
      popupProjectSearch = projectSearch('project-switch-query', { close });
      return [el('div', { class: 'project-switcher' },
        el('h3', { class: 'visually-hidden' }, 'Switch or add a project'), popupProjectSearch.element)];
    });
    popupProjectSearch.focus();
  }

  function resizeColumn(dividerId, panelId, property, min, maximum) {
    const divider = $(dividerId);
    const panel = $(panelId);
    const storageKey = `gbx${property}`;
    const sync = () => {
      divider.setAttribute('aria-valuemin', min);
      divider.setAttribute('aria-valuemax', maximum());
      divider.setAttribute('aria-valuenow', panel.offsetWidth);
    };
    const resize = (width) => {
      layout.style.setProperty(property, `${Math.max(min, Math.min(maximum(), width))}px`);
      sync();
    };
    const save = () => {
      try { localStorage.setItem(storageKey, String(panel.offsetWidth)); } catch { /* unavailable */ }
    };
    try {
      const saved = Number(localStorage.getItem(storageKey));
      if (saved > 0) layout.style.setProperty(property, `${saved}px`);
    } catch { /* unavailable */ }
    let drag;
    divider.addEventListener('pointerdown', (event) => {
      if (event.button !== 0 || drag) return;
      divider.setPointerCapture(event.pointerId);
      divider.focus({ preventScroll: true });
      drag = { id: event.pointerId, x: event.clientX, width: panel.offsetWidth };
      divider.classList.add('dragging');
    });
    divider.addEventListener('pointermove', (event) => {
      if (drag?.id === event.pointerId) resize(drag.width + event.clientX - drag.x);
    });
    divider.addEventListener('lostpointercapture', (event) => {
      if (drag?.id !== event.pointerId) return;
      drag = null;
      divider.classList.remove('dragging');
      save();
    });
    divider.addEventListener('keydown', (event) => {
      const step = { ArrowLeft: -12, ArrowRight: 12 }[event.key];
      if (!step) return;
      event.preventDefault();
      resize(panel.offsetWidth + step);
      save();
    });
    new ResizeObserver(sync).observe(panel);
  }

  document.addEventListener('pointerdown', dismissRepositoryOptions);
  document.addEventListener('focusin', dismissRepositoryOptions);
  document.addEventListener('dragover', (event) => {
    if (reorderPreview && !reorderPreview.list.contains(event.target)) clearReorderPreview();
  });
  document.addEventListener('keydown', openProjectSwitcher, true);

  $('settings').addEventListener('click', () => {
    if (ui.view === 'settings') return closeSettings();
    settingsReturnView = ui.view;
    ui.view = 'settings';
    remember();
    render();
    if (ui.settingsTab === 'activity') loadGlobalAudit().catch(alertError);
  });
  resizeColumn('project-divider', 'project-bar', '--project-width', 96, () => Math.min(300, Math.floor(window.innerWidth * .4)));
  resizeColumn('sandbox-divider', 'sandboxes', '--sandbox-width', 152, () => Math.min(480, Math.floor(window.innerWidth * .42)));

  api('GET', '/api/info').then((info) => { ui.info = info; render(); }).catch(() => {});
  const events = new EventSource('/api/events');
  events.addEventListener('change', reload);
  setInterval(load, 15000);
  systemDark.addEventListener('change', applyTheme);
  applyTheme();
  load();
})();
