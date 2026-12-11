// lib/config.js -- what gbx knows without asking anyone: tools, agents, logins,
// packages and the state directory.
// SPDX-License-Identifier: MIT
'use strict';
const os = require('node:os');
const fs = require('node:fs');
const path = require('node:path');
const { createHash } = require('node:crypto');

const VERSION = (() => { const v = '@VERSION@'; return v.startsWith('@') ? 'git' : v; })();

// Absolute file names when installed from the Guix package; PATH lookup otherwise.
const tool = (substituted, name) => (substituted.startsWith('/') ? substituted : name);
const TOOLS = {
  flock: tool('@FLOCK@', 'flock'),
  git: tool('@GIT@', 'git'),
  nsenter: tool('@NSENTER@', 'nsenter'),
  script: tool('@SCRIPT@', 'script'),
  stty: tool('@STTY@', 'stty'),
  // Always the user's own guix, so that sandboxes use what they pulled.
  guix: 'guix',
};

const ROOT = path.join(__dirname, '..');
const NATIVE_WINDOW = tool('@WINDOW@', 'gbx-window');
const DAEMON_REVISION = (() => {
  const hash = createHash('sha256').update(ROOT);
  for (const dir of ['lib', 'sandbox']) {
    const files = fs.readdirSync(path.join(ROOT, dir), { withFileTypes: true }).filter((entry) => entry.isFile());
    for (const name of files.map((entry) => entry.name).sort()) {
      hash.update(`\0${dir}/${name}\0`).update(fs.readFileSync(path.join(ROOT, dir, name)));
    }
  }
  return hash.digest('hex');
})();
const AGENTS_MODULE = (() => {
  const m = '@AGENTS@';
  return m.startsWith('/') ? m : path.join(ROOT, '.guix', 'modules', 'gbx-agents.scm');
})();
const SANDBOX_SCRIPTS = path.join(ROOT, 'sandbox');
const UI_DIR = path.join(ROOT, 'ui');

function stateRoot(env = process.env) {
  if (env.GBX_HOME) return env.GBX_HOME;
  const data = env.XDG_DATA_HOME || path.join(env.HOME || os.homedir(), '.local', 'share');
  return path.join(data, 'gbx');
}

// command: what runs; package: variable in gbx-agents.scm (null: none);
// args: default arguments; issue: the arguments that start it, interactively,
// on an issue (agents without one can't be given an issue when started).  The
// sandbox is the boundary, so agents run without their own permission prompts.
const AGENTS = {
  claude: { command: 'claude', package: 'claude-code', args: ['--dangerously-skip-permissions'],
            issue: (t) => [t] },
  // xterm sends one mouse report per wheel event. Scroll several transcript
  // rows per report in Codex's fullscreen view.
  codex: { command: 'codex', package: 'codex',
           args: ['--dangerously-bypass-approvals-and-sandbox', '-c', 'tui.mouse_scroll_speed=3.0'],
           issue: (t) => [t] },
  gemini: { command: 'gemini', package: 'gemini-cli', args: ['--yolo'], issue: (t) => ['-i', t] },
  opencode: { command: 'opencode', package: 'opencode', args: [] },
  'mistral-vibe': { command: 'vibe', package: 'mistral-vibe', args: ['--agent', 'auto-approve'] },
  shell: { command: 'bash', package: null, args: ['-l'] },
};

// The command line of AGENT with the user's arguments FORWARDED: options are
// added to the defaults, anything else replaces them.
function agentCommand(agent, forwarded = []) {
  const a = AGENTS[agent];
  if (!a) throw new Error(`unknown agent: ${agent}`);
  if (forwarded.length === 0) return [a.command, ...a.args];
  return forwarded[0].startsWith('-') ? [a.command, ...a.args, ...forwarded] : [a.command, ...forwarded];
}

// AGENT with its default arguments, started on ISSUE.
function issueCommand(agent, issue) {
  const a = AGENTS[agent];
  if (!a || !a.issue) throw new Error(`${agent} can't be started on an issue; type it in its session`);
  return [a.command, ...a.args, ...a.issue(issue)];
}

const DEFAULT_PACKAGES = ['bash', 'coreutils', 'grep', 'sed', 'gawk', 'findutils', 'diffutils',
  'patch', 'tar', 'gzip', 'xz', 'which', 'less', 'procps', 'git', 'openssh', 'nss-certs',
  'curl', 'ripgrep', 'node', 'python'];
// Always added on top of a project's manifest.  procps: codex's app-server
// runs 'ps'.  git: the sandbox's clone.
const REQUIRED_PACKAGES = ['bash', 'coreutils', 'nss-certs', 'node', 'procps', 'git'];

// Sign-ins that run in a throwaway sandbox and leave a credential behind, which
// becomes the secret of the service (the key).  'wide': a very wide terminal,
// so that a printed token is not wrapped.  'script': a script run
// instead of the agent.  'secrets'/'env': what counts as logged in.
const LOGINS = {
  claude: { agent: 'claude', label: 'Claude', wide: true, args: ['setup-token'],
            secrets: ['claude', 'anthropic'], env: ['CLAUDE_CODE_OAUTH_TOKEN', 'ANTHROPIC_API_KEY'] },
  codex: { agent: 'codex', label: 'Codex', wide: true, args: ['login', '--device-auth'],
           hint: 'open the URL it prints in any browser and enter the code',
           secrets: ['codex', 'openai'], env: ['OPENAI_API_KEY', 'CODEX_API_KEY'] },
  mistral: { agent: 'mistral-vibe', label: 'Mistral', script: 'signin.js', args: [],
             secrets: ['mistral'], env: ['MISTRAL_API_KEY'] },
};

// The git remote sandboxes push to: a name only the proxy answers.
const REMOTE_HOST = 'git.gbx';

module.exports = { VERSION, DAEMON_REVISION, NATIVE_WINDOW, TOOLS, ROOT, AGENTS_MODULE, SANDBOX_SCRIPTS, UI_DIR, stateRoot,
                   AGENTS, agentCommand, issueCommand, DEFAULT_PACKAGES, REQUIRED_PACKAGES, LOGINS,
                   REMOTE_HOST };
