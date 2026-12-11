// lib/commands.js -- session environment, policy rules, login tokens.
// SPDX-License-Identifier: MIT
'use strict';
const crypto = require('node:crypto');
const { audit } = require('./audit');
const codex = require('./codex');
const { parseResource } = require('./policy');
const { PROXY_URL, SERVICES, placeholder, scopeFor } = require('./services');
const { loadPolicy, loadSecrets, savePolicy, saveSecrets } = require('./store');
const { die } = require('./util');

function sessionEnv(state, login, agent) {
  const lines = [];
  for (const v of ['HTTP_PROXY', 'HTTPS_PROXY', 'ALL_PROXY', 'http_proxy', 'https_proxy',
                   'all_proxy']) {
    lines.push(`${v}=${PROXY_URL}`);
  }
  lines.push('NO_PROXY=localhost,127.0.0.1,::1', 'no_proxy=localhost,127.0.0.1,::1',
             'NODE_USE_ENV_PROXY=1',
             "GIT_SSH_COMMAND=ssh -o ProxyCommand='node /run/gbx/relay.js connect %h %p'");
  if (!login) {
    const scope = scopeFor(agent);
    const secrets = loadSecrets(state);
    for (const [service, info] of Object.entries(SERVICES)) {
      if (scope.services && !scope.services.has(service)) continue;
      if (secrets[service]) for (const v of info.env) lines.push(`${v}=${placeholder(service)}`);
    }
  }
  return lines;
}

// Add rules: ACTION ('allow' or 'deny') RESOURCES, for SANDBOX or all (null).
// Returns the new rules.
function addRules(state, action, resources, sandbox = null) {
  if (!['allow', 'deny'].includes(action)) throw new Error(`bad action: ${action}`);
  for (const r of resources) {
    if (!parseResource(r)) throw new Error(`bad resource: ${r} (host, *.host, **, IP or CIDR, optional :PORT)`);
  }
  const policy = loadPolicy(state);
  policy.rules = policy.rules || [];
  const added = resources.map((resource) => ({ id: crypto.randomBytes(4).toString('hex'), action, resource,
                                               sandbox }));
  policy.rules.push(...added);
  savePolicy(state, policy);
  audit(state, `policy-${action}`, { resources, ...(sandbox ? { sandbox } : {}) });
  return added;
}

function loginToken(state, service, file, home) {
  const login = SERVICES[service] && SERVICES[service].login;
  if (!login) die(`no login for ${service}`);
  const token = login.extract({ file, home });
  if (!token) return 1;
  saveSecrets(state, { ...loadSecrets(state), [service]: token });
  audit(state, 'login', { service });
  return 0;
}

// Put the placeholder credentials of a structured service in a sandbox's home.
// Exit 1 when there is no such secret.
function seed(state, service, home) {
  if (service !== 'codex') die(`nothing to seed for ${service}`);
  return codex.seed(loadSecrets(state).codex, home) ? 0 : 1;
}

module.exports = { sessionEnv, addRules, loginToken, seed };
