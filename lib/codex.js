// lib/codex.js -- Codex's ChatGPT login.  Unlike the other services it is not one
// token: ~/.codex/auth.json holds an id, an access and a refresh token, and
// Codex refreshes them itself.  The host keeps the real ones as the secret
// 'codex'; a sandbox only gets an auth.json of placeholders, and the proxy
// swaps in the real access token in request headers, and the real refresh token
// in the refresh request, whose answer it stores and replaces by placeholders.
// SPDX-License-Identifier: MIT
'use strict';
const fs = require('node:fs');
const path = require('node:path');

const SUFFIX = 'gbx-placeholder-codex';
const REFRESH_PLACEHOLDER = `${SUFFIX}-refresh`;
// A placeholder token: the real token's header and claims (not a credential,
// Codex reads them) with a signature that is none.
const PLACEHOLDER_RE =
  /(?:[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\.gbx-placeholder-codex|gbx-placeholder-codex-token)(?![\w-])/g;
const TOKEN_KEYS = ['id_token', 'access_token', 'refresh_token'];

function isCodex(secret) {
  return !!secret && typeof secret === 'object' && typeof secret.access_token === 'string' &&
    typeof secret.refresh_token === 'string';
}

function placeholderToken(real) {
  const parts = typeof real === 'string' ? real.split('.') : [];
  return parts.length === 3 ? `${parts[0]}.${parts[1]}.${SUFFIX}` : `${SUFFIX}-token`;
}

function placeholders(real) {
  const out = {};
  for (const key of TOKEN_KEYS) {
    if (real[key] === undefined) continue;
    out[key] = key === 'refresh_token' ? REFRESH_PLACEHOLDER : placeholderToken(real[key]);
  }
  return out;
}

// The credential in the real auth.json that a login leaves, or null.
function fromAuthFile(file) {
  let auth;
  try { auth = JSON.parse(fs.readFileSync(file, 'utf8')); } catch { return null; }
  const t = auth && auth.tokens;
  if (!t || typeof t.access_token !== 'string' || typeof t.refresh_token !== 'string') return null;
  return { id_token: t.id_token, access_token: t.access_token, refresh_token: t.refresh_token,
           account_id: t.account_id, last_refresh: auth.last_refresh || new Date().toISOString() };
}

function authJson(real) {
  return JSON.stringify({
    auth_mode: 'chatgpt', OPENAI_API_KEY: null,
    tokens: { ...placeholders(real), account_id: real.account_id },
    last_refresh: real.last_refresh,
  }, null, 2) + '\n';
}

// Write the placeholder auth.json into a sandbox's home.
function seed(secret, home) {
  if (!isCodex(secret)) return false;
  const dir = path.join(home, '.codex');
  fs.mkdirSync(dir, { recursive: true, mode: 0o700 });
  const file = path.join(dir, 'auth.json');
  fs.writeFileSync(file, authJson(secret), { mode: 0o600 });
  fs.chmodSync(file, 0o600);
  return true;
}

// Replace placeholders in a header value.
function substitute(value, secret) {
  return isCodex(secret) ? value.replace(PLACEHOLDER_RE, () => secret.access_token) : value;
}

// The refresh request: the real refresh token goes in.
function refreshRequest(body, secret) {
  return body.split(REFRESH_PLACEHOLDER).join(secret.refresh_token);
}

// The answer to a refresh: what to store, and what the sandbox gets.  Null if
// it is not a successful refresh.
function refreshResponse(text, secret) {
  let answer;
  try { answer = JSON.parse(text); } catch { return null; }
  if (!answer || typeof answer.access_token !== 'string') return null;
  const next = { ...secret, last_refresh: new Date().toISOString() };
  for (const key of TOKEN_KEYS) if (typeof answer[key] === 'string') next[key] = answer[key];
  return { secret: next, body: JSON.stringify({ ...answer, ...placeholders(next) }) };
}

module.exports = { isCodex, fromAuthFile, seed, substitute, refreshRequest, refreshResponse,
                   placeholders, REFRESH_PLACEHOLDER };
