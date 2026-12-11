// signin.js -- runs inside a gbx login sandbox: a browser sign-in in plain text.
// SPDX-License-Identifier: MIT
//
//   node signin.js SERVICE
//
// Starts the sign-in, prints the URL for you to open in any browser, waits for
// you to finish there, and writes the key to $HOME/.gbx/login-key, where the
// host picks it up.  No browser, clipboard or full-screen UI is needed, so it
// works anywhere a terminal does.  The steps are those of Mistral Vibe's own
// sign-in: start, poll, exchange.  Everything goes through the sandbox's proxy,
// which passes it on untouched.
'use strict';
const crypto = require('node:crypto');
const fs = require('node:fs');
const path = require('node:path');

const SERVICES = {
  mistral: { name: 'Mistral', start: '/api/vibe/sign-in',
             console: process.env.GBX_MISTRAL_CONSOLE_URL || 'https://console.mistral.ai' },
};

const INTERVAL = Number(process.env.GBX_SIGNIN_INTERVAL_MS || 5000);   // between polls
const MAX_WAIT = 15 * 60e3;
const say = (text) => process.stdout.write(`${text}\n`);
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const b64url = (buf) => buf.toString('base64').replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');

function sameOrigin(a, b) {
  try { return new URL(a).origin === new URL(b).origin; } catch { return false; }
}

// One request: { status, json, text, retry } or { error }.
async function call(url, options = {}) {
  try {
    const res = await fetch(url, {
      redirect: 'error', signal: AbortSignal.timeout(20000), ...options,
      headers: { accept: 'application/json', ...(options.body ? { 'content-type': 'application/json' } : {}) },
    });
    const text = await res.text();
    let json = null;
    try { json = JSON.parse(text); } catch { /* not JSON */ }
    const retry = Number(res.headers.get('retry-after')) * 1000 || 0;
    return { status: res.status, ok: res.ok, json, text, retry, server: res.headers.get('server') };
  } catch (err) {
    return { error: (err.cause && err.cause.message) || err.message };
  }
}

function describe(r) {
  if (r.error) return r.error;
  const body = r.text.replace(/\s+/g, ' ').slice(0, 200);
  return `HTTP ${r.status}${r.server ? ` (${r.server})` : ''}${body ? `: ${body}` : ''}`;
}

// Wait before the next try after trouble: what the server asks, else twice the
// poll interval, doubling, up to a minute.
const backoff = (r, failures) => Math.max(r.retry || 0, Math.min(60000, INTERVAL * 2 ** failures));

async function signIn(service) {
  const base = service.console.replace(/\/+$/, '');
  const verifier = b64url(crypto.randomBytes(64));
  const challenge = b64url(crypto.createHash('sha256').update(verifier).digest());

  const started = await call(`${base}${service.start}`, {
    method: 'POST', body: JSON.stringify({ code_challenge: challenge, code_challenge_method: 'S256' }),
  });
  if (!started.ok) {
    say(`Could not start the sign-in: ${describe(started)}`);
    if (started.status === 429) say('The server is rate limiting you; wait a while and try again.');
    return null;
  }
  const { process_id: id, sign_in_url: signInUrl, poll_url: pollUrl, expires_at: expires } = started.json || {};
  // Only the console we started with: its page for you, its endpoint for us.
  if (!id || !signInUrl || !pollUrl || !sameOrigin(signInUrl, base) || !sameOrigin(pollUrl, base)) {
    say('The sign-in reply was not what was expected (or named another host); stopping.');
    return null;
  }

  say(`\nSign in to ${service.name}: open this URL in your browser\n\n  ${signInUrl}\n`);
  say('Waiting for you to sign in (Ctrl+C to cancel).');
  const began = Date.now();
  const deadline = Math.min(Date.parse(expires) || Infinity, began + MAX_WAIT);
  let token = null, failures = 0, lastNote = began;
  while (!token) {
    if (Date.now() >= deadline) { say('The sign-in timed out.'); return null; }
    const r = await call(pollUrl);
    let wait = INTERVAL;
    if (r.error || (!r.ok && r.status !== 410)) {
      // Rate limits and hiccups are waited out, not fatal.
      failures++;
      wait = backoff(r, failures);
      say(`Trouble checking the sign-in (${describe(r)}); trying again in ${Math.round(wait / 1000)} s.`);
    } else {
      failures = 0;
      const status = r.status === 410 ? 'expired' : r.json && r.json.status;
      if (status === 'completed' && r.json.exchange_token) token = r.json.exchange_token;
      else if (status !== 'pending') {
        say(`The sign-in ${status || 'failed'}${r.json && r.json.message ? `: ${r.json.message}` : ''}.`);
        return null;
      } else if (Date.now() - lastNote >= 30000) {
        say(`Still waiting (${Math.round((Date.now() - began) / 1000)} s).`);
        lastNote = Date.now();
      }
    }
    if (!token) await sleep(wait);
  }

  say('Signed in; fetching the key.');
  for (let attempt = 1; attempt <= 3; attempt++) {
    const r = await call(`${base}/api/vibe/sign-in/${encodeURIComponent(id)}/exchange`, {
      method: 'POST', body: JSON.stringify({ exchange_token: token, code_verifier: verifier }),
    });
    if (r.ok) return (r.json && r.json.api_key) || null;
    say(`Could not fetch the key: ${describe(r)}`);
    if (!(r.error || r.status === 429 || r.status >= 500)) return null;
    await sleep(backoff(r, attempt));
  }
  return null;
}

async function main() {
  const service = SERVICES[process.argv[2]];
  if (!service) { say(`usage: node signin.js ${Object.keys(SERVICES).join('|')}`); return 2; }
  const key = await signIn(service);
  if (!key) return 1;
  const dir = path.join(process.env.HOME || '.', '.gbx');
  fs.mkdirSync(dir, { recursive: true, mode: 0o700 });
  fs.writeFileSync(path.join(dir, 'login-key'), key, { mode: 0o600 });
  say('Done.');
  return 0;
}

main().then((code) => { process.exitCode = code; }, (err) => { say(`Error: ${err.message}`); process.exitCode = 1; });
