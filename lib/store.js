// lib/store.js -- the secrets and the policy, as files in the state directory.
// SPDX-License-Identifier: MIT
'use strict';
const crypto = require('node:crypto');
const fs = require('node:fs');
const path = require('node:path');

function readJSON(file, fallback) {
  let text;
  try { text = fs.readFileSync(file, 'utf8'); } catch (err) {
    if (err.code === 'ENOENT') return fallback;
    throw err;
  }
  return JSON.parse(text);
}

function writeAtomic(file, data, mode) {
  const tmp = `${file}.${process.pid}.${crypto.randomBytes(4).toString('hex')}`;
  fs.writeFileSync(tmp, data, { mode, flag: 'wx' });
  fs.chmodSync(tmp, mode);
  fs.renameSync(tmp, file);
}

const secretsFile = (state) => path.join(state, '.secrets.json');
const policyFile = (state) => path.join(state, '.policy.json');

function loadSecrets(state) {
  try { return readJSON(secretsFile(state), {}); } catch { return {}; }
}

function saveSecrets(state, secrets) {
  fs.mkdirSync(state, { recursive: true });
  writeAtomic(secretsFile(state), JSON.stringify(secrets, null, 2) + '\n', 0o600);
}

function loadPolicy(state) {
  return readJSON(policyFile(state), { default: 'balanced', rules: [] });
}

function savePolicy(state, policy) {
  fs.mkdirSync(state, { recursive: true });
  writeAtomic(policyFile(state), JSON.stringify(policy, null, 2) + '\n', 0o600);
}

const projectEnvironmentsFile = (state) => path.join(state, 'project-environments.json');
const loadProjectEnvironments = (state) => readJSON(projectEnvironmentsFile(state), {});

function saveProjectEnvironments(state, environments) {
  fs.mkdirSync(state, { recursive: true });
  writeAtomic(projectEnvironmentsFile(state), JSON.stringify(environments, null, 2) + '\n', 0o600);
}

// Per project: how its issues are reviewed by default, which agent takes them, and how many at once.
const projectSettingsFile = (state) => path.join(state, 'project-settings.json');
const loadProjectSettings = (state) => readJSON(projectSettingsFile(state), {});

function saveProjectSettings(state, settings) {
  fs.mkdirSync(state, { recursive: true });
  writeAtomic(projectSettingsFile(state), JSON.stringify(settings, null, 2) + '\n', 0o600);
}

// Issues waiting for an agent.
const backlogFile = (state) => path.join(state, 'backlog.json');
const loadBacklog = (state) => { const l = readJSON(backlogFile(state), []); return Array.isArray(l) ? l : []; };

function saveBacklog(state, items) {
  fs.mkdirSync(state, { recursive: true });
  writeAtomic(backlogFile(state), JSON.stringify(items, null, 2) + '\n', 0o600);
}

module.exports = { loadBacklog, saveBacklog, loadProjectSettings, saveProjectSettings, policyFile, loadSecrets, saveSecrets, loadPolicy, savePolicy, writeAtomic,
                   loadProjectEnvironments, saveProjectEnvironments };
