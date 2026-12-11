// lib/services.js -- the services whose secrets gbx injects, the network presets, and
// which agent may use which service.
// SPDX-License-Identifier: MIT
'use strict';
const fs = require('node:fs');
const codex = require('./codex');

const PROXY_URL = 'http://127.0.0.1:3128';

const ANTHROPIC_HOSTS = ['api.anthropic.com', 'console.anthropic.com', 'claude.ai',
                         'platform.claude.com', 'mcp-proxy.anthropic.com'];

// Logins.  A service with a 'login' entry can be logged in from the UI:
// 'hosts' are allowed, on top of the policy, while the agent signs in, and
// 'extract({ file, home })' returns the credential the login left behind, or
// null.  FILE is the session's typescript, HOME the sandbox's home directory.
function tokenFromTypescript(pattern) {
  return ({ file }) => {
    const matches = stripAnsi(fs.readFileSync(file, 'utf8')).match(pattern);
    return matches && matches[matches.length - 1];
  };
}

function keyFromFile(relative) {
  return ({ home }) => {
    try { return fs.readFileSync(`${home}/${relative}`, 'utf8').trim() || null; } catch { return null; }
  };
}

// Secrets the proxy can inject, like 'sbx secret'.
const SERVICES = {
  claude: { env: ['CLAUDE_CODE_OAUTH_TOKEN'], prefix: 'sk-ant-oat01-', hosts: ANTHROPIC_HOSTS,
            login: { hosts: ANTHROPIC_HOSTS, extract: tokenFromTypescript(/sk-ant-oat01-[A-Za-z0-9_-]{40,}/g) } },
  anthropic: { env: ['ANTHROPIC_API_KEY'], prefix: 'sk-ant-api03-', hosts: ANTHROPIC_HOSTS },
  // Codex with a ChatGPT account: the secret is an object (see codex.js), not
  // a string, so it has no variable and cannot be set by hand.
  codex: { env: [], prefix: '', structured: true,
           hosts: ['api.openai.com', 'chatgpt.com', 'auth.openai.com'],
           login: { hosts: ['auth.openai.com', 'chatgpt.com'],
                    extract: ({ home }) => codex.fromAuthFile(`${home}/.codex/auth.json`) } },
  openai: { env: ['OPENAI_API_KEY'], prefix: 'sk-',
            hosts: ['api.openai.com', 'openai.com', 'chatgpt.com'], also: ['auth.openai.com'] },
  google: { env: ['GEMINI_API_KEY', 'GOOGLE_API_KEY'], prefix: 'AIza',
            hosts: ['generativelanguage.googleapis.com', 'oauth2.googleapis.com',
                    'aiplatform.googleapis.com'], also: ['cloudcode-pa.googleapis.com'] },
  github: { env: ['GH_TOKEN', 'GITHUB_TOKEN'], prefix: 'ghp_',
            hosts: ['api.github.com', 'github.com', 'raw.githubusercontent.com'] },
  groq: { env: ['GROQ_API_KEY'], prefix: 'gsk_', hosts: ['api.groq.com'] },
  mistral: { env: ['MISTRAL_API_KEY'], prefix: '', hosts: ['api.mistral.ai'],
             // signin.js, in the login sandbox, writes the key it gets to ~/.gbx/login-key.
             login: { hosts: ['console.mistral.ai'], extract: keyFromFile('.gbx/login-key') } },
  openrouter: { env: ['OPENROUTER_API_KEY'], prefix: 'sk-or-v1-', hosts: ['openrouter.ai'] },
  xai: { env: ['XAI_API_KEY'], prefix: 'xai-', hosts: ['api.x.ai'] },
};

function placeholder(service) {
  return `${SERVICES[service].prefix}gbx-placeholder-${service}`;
}

// Telemetry (statsig, sentry) is deliberately left out.
const BALANCED = [
  ...new Set(Object.values(SERVICES).flatMap((s) => s.hosts)),
  'auth.openai.com', 'cloudcode-pa.googleapis.com', 'opencode.ai', 'models.dev',
  'downloads.claude.ai',
  'registry.npmjs.org', '*.npmjs.org', 'registry.yarnpkg.com', 'pypi.org',
  'files.pythonhosted.org', 'crates.io', 'static.crates.io', 'index.crates.io',
  'proxy.golang.org', 'sum.golang.org', 'rubygems.org',
  'github.com', '*.github.com', '*.githubusercontent.com', 'gitlab.com', 'codeberg.org',
  'git.sr.ht', 'github.com:22', 'gitlab.com:22', 'codeberg.org:22', 'git.sr.ht:22',
];

// Only the model APIs (and the hosts logins to them use): no registries, no
// git forges.  Agents must come with the sandbox's packages.
const LLM_ONLY = [
  ...ANTHROPIC_HOSTS,
  'api.openai.com', 'chatgpt.com', 'auth.openai.com',
  'generativelanguage.googleapis.com', 'oauth2.googleapis.com',
  'cloudcode-pa.googleapis.com', 'aiplatform.googleapis.com',
  'api.groq.com', 'api.mistral.ai', 'openrouter.ai', 'api.x.ai',
];

const PRESETS = { 'allow-all': ['**:*'], balanced: BALANCED, 'llm-only': LLM_ONLY, 'deny-all': [] };

// Hosts allowed while logging in to SERVICE.  A login session is only for
// that: it gets these hosts and nothing else (not the policy), and no secrets.
function loginHosts(service) {
  return (SERVICES[service] && SERVICES[service].login && SERVICES[service].login.hosts) || [];
}

// What an agent's sessions may use.  An agent only gets the secrets and the
// hosts of its own services, plus the shared ones; the hosts of every other
// service, and the ones only its own login uses, are denied whatever the
// policy says.  A shell gets no secrets, but the hosts the policy allows.
// Agents not listed (opencode) are not restricted.
const SHARED_SERVICES = ['github'];
const AGENT_SERVICES = {
  claude: ['claude', 'anthropic'],
  codex: ['openai', 'codex'],
  gemini: ['google'],
  'mistral-vibe': ['mistral'],
};

function scopeFor(agent) {
  if (agent === 'shell') return { services: new Set(), deny: [] };
  const own = AGENT_SERVICES[agent];
  if (!own) return { services: null, deny: [] };
  const services = new Set([...own, ...SHARED_SERVICES]);
  const used = (s) => [...SERVICES[s].hosts, ...(SERVICES[s].also || [])];
  const keep = new Set([...services].flatMap(used));
  const deny = new Set();
  for (const s of Object.keys(SERVICES)) {
    for (const host of [...used(s), ...loginHosts(s)]) if (!keep.has(host)) deny.add(host);
  }
  return { services, deny: [...deny] };
}

// Services whose secrets may be sent to HOST.
function servicesFor(secrets, host, scope) {
  return Object.keys(SERVICES).filter((s) => secrets[s] && SERVICES[s].hosts.includes(host) &&
                                             (!scope.services || scope.services.has(s)));
}

function stripAnsi(text) {
  return text.replace(/\x1b\[[0-?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)|\x1b[@-_]/g, '');
}

module.exports = { PROXY_URL, SERVICES, PRESETS, placeholder, loginHosts, scopeFor, servicesFor, stripAnsi };
