// Tests for the proxy's parts.  Run: node --test test/
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const crypto = require('node:crypto');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const policy = require('../lib/policy');
const services = require('../lib/services');
const headers = require('../lib/headers');
const certs = require('../lib/certs');
const { sessionEnv } = require('../lib/commands');
const p = { ...policy, ...services, ...headers, ...certs, sessionEnv };

const tmp = () => fs.mkdtempSync(path.join(os.tmpdir(), 'gbx-test-'));
const rules = (extra = [], deny = [], policy = { default: 'deny-all', rules: [] }) =>
  p.compileRules(policy, 'sb', extra, deny);

test('ipBytes handles v4, v6 and v4-mapped addresses', () => {
  assert.deepEqual([...p.ipBytes('10.1.2.3')], [10, 1, 2, 3]);
  assert.deepEqual([...p.ipBytes('::ffff:10.1.2.3')], [10, 1, 2, 3]);
  assert.equal(p.ipBytes('::1').length, 16);
  assert.equal(p.ipBytes('example.com'), null);
});

test('isPrivate covers loopback, LAN, link-local, Tailscale and ULA', () => {
  for (const a of ['127.0.0.1', '10.0.0.1', '192.168.1.1', '169.254.1.1', '100.64.0.1',
                   '::1', 'fe80::1', 'fd00::1', '::ffff:127.0.0.1']) {
    assert.ok(p.isPrivate(p.ipBytes(a)), a);
  }
  for (const a of ['1.1.1.1', '8.8.8.8', '2606:4700::1111']) assert.ok(!p.isPrivate(p.ipBytes(a)), a);
});

test('parseResource', () => {
  assert.deepEqual(p.parseResource('example.com').ports, [80, 443]);
  assert.equal(p.parseResource('example.com:*').ports, null);
  assert.deepEqual(p.parseResource('example.com:22').ports, [22]);
  assert.equal(p.parseResource('*.example.com').kind, 'wildcard');
  assert.equal(p.parseResource('**').kind, 'any');
  assert.equal(p.parseResource('10.0.0.0/8').kind, 'ip');
  assert.equal(p.parseResource('[::1]:8080').kind, 'ip');
  assert.equal(p.parseResource('bad host'), null);
  assert.equal(p.parseResource('example.com:99999'), null);
  assert.equal(p.parseResource('10.0.0.0/99'), null);
});

test('decide: names, wildcards, ports and defaults', async () => {
  const r = rules(['*.example.org', 'api.test:8443'], [], { default: 'deny-all', rules: [] });
  const ok = await p.decide(r, '127.0.0.1', 80).catch(() => null);
  assert.equal(ok.allow, false);
  assert.equal((await p.decide(r, 'nope.invalid', 443)).reason, 'not allowed by policy');
  assert.equal((await p.decide(r, 'x.example.org', 22)).reason, 'not allowed by policy');
});

test('decide: IP literals need a rule; ** never covers private addresses', async () => {
  const all = rules([], [], { default: 'allow-all', rules: [] });
  assert.equal((await p.decide(all, '1.1.1.1', 443)).allow, true);
  const lan = await p.decide(all, '192.168.1.5', 80);
  assert.equal(lan.allow, false);
  assert.match(lan.reason, /private address/);
  const named = rules([], [], { default: 'allow-all',
    rules: [{ id: 'a1', action: 'allow', resource: '192.168.1.0/24', sandbox: null }] });
  assert.equal((await p.decide(named, '192.168.1.5', 80)).allow, true);
  assert.equal((await p.decide(named, '192.168.2.5', 80)).allow, false);
});

test('decide: deny rules win, and sandbox-scoped rules apply only to their sandbox', async () => {
  const policy = { default: 'deny-all', rules: [
    { id: 'd', action: 'deny', resource: '1.2.3.4', sandbox: null },
    { id: 'a', action: 'allow', resource: '1.2.3.0/24', sandbox: null },
    { id: 's', action: 'allow', resource: '8.8.8.8', sandbox: 'other' }] };
  const r = p.compileRules(policy, 'sb', [], []);
  assert.equal((await p.decide(r, '1.2.3.4', 80)).reason, 'denied by d');
  assert.equal((await p.decide(r, '1.2.3.9', 80)).allow, true);
  assert.equal((await p.decide(r, '8.8.8.8', 80)).allow, false);
});

test('compileRules rejects an unknown preset', () => {
  assert.throws(() => p.compileRules({ default: 'nope' }, 'sb'), /unknown default policy/);
});

test('scopeFor keeps agents apart', () => {
  const claude = p.scopeFor('claude');
  assert.ok(claude.services.has('anthropic') && claude.services.has('github'));
  assert.ok(!claude.services.has('openai'));
  assert.ok(claude.deny.includes('api.openai.com'));
  assert.ok(!claude.deny.includes('api.anthropic.com'));
  assert.ok(p.scopeFor('mistral-vibe').deny.includes('console.anthropic.com'));
  // A shell gets no secrets, and reaches what the policy allows.
  assert.deepEqual(p.scopeFor('shell'), { services: new Set(), deny: [] });
  assert.deepEqual(p.servicesFor({ anthropic: 'x' }, 'api.anthropic.com', p.scopeFor('shell')), []);
  assert.deepEqual(p.scopeFor('opencode'), { services: null, deny: [] });
});

test('login rules allow only the service login hosts', () => {
  assert.deepEqual(p.loginRules('mistral').map((x) => x.r.name), ['console.mistral.ai']);
  assert.deepEqual(p.loginRules('openai'), []);
});

test('injectSecrets replaces placeholders, also inside Basic credentials', () => {
  const secrets = { github: 'ghp_real', openai: 'sk-real' };
  const ph = p.placeholder('github');
  const headers = ['Authorization', `Bearer ${ph}`, 'X-Other', 'keep',
                   'Authorization', 'Basic ' + Buffer.from(`user:${ph}`).toString('base64')];
  const out = p.injectSecrets(headers, secrets, ['github']);
  assert.equal(out[1], 'Bearer ghp_real');
  assert.equal(out[3], 'keep');
  assert.equal(Buffer.from(out[5].slice(6), 'base64').toString(), 'user:ghp_real');
  // Only credential headers: a host echoing headers back cannot reveal it.
  assert.deepEqual(p.injectSecrets(['X-Echo', ph, 'x-api-key', ph, 'X-Goog-Api-Key', ph],
                                   secrets, ['github']),
                   ['X-Echo', ph, 'x-api-key', 'ghp_real', 'X-Goog-Api-Key', 'ghp_real']);
  // A service not in the list is left alone.
  assert.equal(p.injectSecrets(['Authorization', p.placeholder('openai')], secrets, ['github'])[1],
               p.placeholder('openai'));
});

test('servicesFor honors host and scope', () => {
  const secrets = { anthropic: 'x', openai: 'y' };
  assert.deepEqual(p.servicesFor(secrets, 'api.anthropic.com', { services: null }), ['anthropic']);
  assert.deepEqual(p.servicesFor(secrets, 'api.openai.com', p.scopeFor('claude')), []);
  assert.deepEqual(p.servicesFor(secrets, 'evil.example', { services: null }), []);
});

test('endToEnd drops hop-by-hop headers, and those named by Connection', () => {
  const out = p.endToEnd(['Host', 'a', 'Connection', 'x-foo, close', 'X-Foo', '1', 'Keep-Alive', '5', 'A', 'b'], false);
  assert.deepEqual(out, ['Host', 'a', 'A', 'b']);
  const up = p.endToEnd(['Connection', 'Upgrade', 'Upgrade', 'websocket'], true);
  assert.deepEqual(up, ['Connection', 'Upgrade', 'Upgrade', 'websocket']);
});

test('stripAnsi', () => {
  assert.equal(p.stripAnsi('\x1b[31mred\x1b[0m \x1b]8;;http://x\x07link'), 'red link');
});

test('sessionEnv: proxy variables, placeholders only for stored and in-scope secrets', () => {
  const state = tmp();
  fs.writeFileSync(path.join(state, '.secrets.json'),
                   JSON.stringify({ anthropic: 'real-a', openai: 'real-o' }));
  const env = p.sessionEnv(state, '', 'claude');
  assert.ok(env.includes('HTTPS_PROXY=http://127.0.0.1:3128'));
  assert.ok(env.includes(`ANTHROPIC_API_KEY=${p.placeholder('anthropic')}`));
  assert.ok(!env.some((l) => l.startsWith('OPENAI_API_KEY')));
  assert.ok(!env.some((l) => l.includes('real-')));
  assert.ok(!p.sessionEnv(state, '', 'shell').some((l) => l.includes('API_KEY')));
  const login = p.sessionEnv(state, 'claude', 'claude');
  assert.ok(!login.some((l) => l.includes('API_KEY')));
});

const jwt = (claims, sig = 'realsig') =>
  [Buffer.from('{"alg":"RS256"}').toString('base64url'),
   Buffer.from(JSON.stringify(claims)).toString('base64url'), sig].join('.');

test('codex: login credential, placeholder auth.json and header substitution', () => {
  const codex = require('../lib/codex');
  const home = tmp();
  fs.mkdirSync(`${home}/.codex`);
  const real = { id_token: jwt({ email: 'a@b.c' }), access_token: jwt({ exp: 1 }),
                 refresh_token: 'rt_real', account_id: 'acc' };
  fs.writeFileSync(`${home}/.codex/auth.json`, JSON.stringify({ tokens: real, last_refresh: 'T' }));
  const secret = services.SERVICES.codex.login.extract({ home });
  assert.equal(secret.refresh_token, 'rt_real');
  assert.equal(codex.fromAuthFile(`${home}/nothing`), null);

  const target = tmp();
  assert.ok(codex.seed(secret, target));
  const text = fs.readFileSync(`${target}/.codex/auth.json`, 'utf8');
  assert.ok(!text.includes('realsig') && !text.includes('rt_real'));
  const seeded = JSON.parse(text);
  assert.equal(seeded.tokens.account_id, 'acc');
  assert.equal(seeded.last_refresh, 'T');
  assert.equal(seeded.tokens.access_token.split('.')[1], secret.access_token.split('.')[1]);
  assert.equal(codex.seed(undefined, tmp()), false);

  const out = p.injectSecrets(['Authorization', `Bearer ${seeded.tokens.access_token}`],
                              { codex: secret }, ['codex']);
  assert.equal(out[1], `Bearer ${secret.access_token}`);
  // Without the service in the list, nothing is replaced.
  assert.equal(p.injectSecrets(['A', seeded.tokens.access_token], { codex: secret }, [])[1],
               seeded.tokens.access_token);
});

test('codex: a refresh sends the real token and gives the sandbox placeholders', () => {
  const codex = require('../lib/codex');
  const secret = { id_token: jwt({ a: 1 }), access_token: jwt({ b: 1 }), refresh_token: 'rt_old',
                   account_id: 'acc', last_refresh: 'T' };
  const body = JSON.stringify({ refresh_token: codex.REFRESH_PLACEHOLDER });
  assert.equal(JSON.parse(codex.refreshRequest(body, secret)).refresh_token, 'rt_old');
  const answer = { id_token: jwt({ a: 2 }), access_token: jwt({ b: 2 }), refresh_token: 'rt_new',
                   token_type: 'Bearer' };
  const r = codex.refreshResponse(JSON.stringify(answer), secret);
  assert.equal(r.secret.refresh_token, 'rt_new');
  assert.equal(r.secret.access_token, answer.access_token);
  assert.equal(r.secret.account_id, 'acc');
  const given = JSON.parse(r.body);
  assert.equal(given.refresh_token, codex.REFRESH_PLACEHOLDER);
  assert.equal(given.token_type, 'Bearer');
  assert.ok(!r.body.includes('rt_new') && !r.body.includes(answer.access_token));
  assert.equal(codex.refreshResponse('not json', secret), null);
  assert.equal(codex.refreshResponse('{"error":"x"}', secret), null);
});

test('codex: scope, hosts and secrets that cannot be set by hand', () => {
  const secrets = { codex: { access_token: 'a', refresh_token: 'r' } };
  assert.deepEqual(p.servicesFor(secrets, 'auth.openai.com', p.scopeFor('codex')), ['codex']);
  assert.deepEqual(p.servicesFor(secrets, 'auth.openai.com', p.scopeFor('claude')), []);
  assert.ok(p.scopeFor('claude').deny.includes('auth.openai.com'));
  assert.deepEqual(p.loginRules('codex').map((x) => x.r.name).sort(),
                   ['auth.openai.com', 'chatgpt.com']);
  const state = tmp();
  assert.ok(!p.sessionEnv(state, '', 'codex').some((l) => l.includes('codex')));
});

test('CA and leaf certificates verify', () => {
  const state = tmp();
  const ca = p.loadCA(state);
  assert.equal(fs.statSync(path.join(state, '.proxy', 'ca.pem')).mode & 0o777, 0o600);
  assert.equal(p.loadCA(state).certPem, ca.certPem, 'CA is persistent');
  const caCert = new crypto.X509Certificate(ca.certPem);
  assert.ok(caCert.ca);
  const context = p.leafContexts(ca)('api.example.com');
  assert.ok(context);
});
