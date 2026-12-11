// lib/policy.js -- network policy: addresses, resources, rules and the decision.
// SPDX-License-Identifier: MIT
'use strict';
const dns = require('node:dns');
const net = require('node:net');
const { PRESETS, loginHosts } = require('./services');

// IP address -> 4 or 16 bytes; IPv4-mapped IPv6 becomes IPv4.  null if not an IP.
function ipBytes(text) {
  const kind = net.isIP(text);
  if (kind === 4) return Buffer.from(text.split('.').map(Number));
  if (kind !== 6) return null;
  let s = text.toLowerCase().replace(/%.*$/, '');
  const v4 = /(\d+\.\d+\.\d+\.\d+)$/.exec(s);
  if (v4) {
    const b = v4[1].split('.').map(Number);
    s = s.slice(0, -v4[1].length) +
      `${((b[0] << 8) | b[1]).toString(16)}:${((b[2] << 8) | b[3]).toString(16)}`;
  }
  const halves = s.split('::');
  const left = halves[0] ? halves[0].split(':') : [];
  const right = halves.length > 1 && halves[1] ? halves[1].split(':') : [];
  const groups = halves.length > 1
    ? [...left, ...Array(8 - left.length - right.length).fill('0'), ...right]
    : left;
  const bytes = Buffer.alloc(16);
  groups.forEach((g, i) => bytes.writeUInt16BE(parseInt(g, 16), i * 2));
  if (bytes.subarray(0, 10).every((b) => b === 0) && bytes[10] === 0xff && bytes[11] === 0xff) {
    return Buffer.from(bytes.subarray(12));
  }
  return bytes;
}

function parseCidr(text) {
  const [ip, bits] = text.split('/');
  const bytes = ipBytes(ip);
  if (!bytes) return null;
  // An IPv4-mapped prefix is an IPv4 one.
  const offset = bytes.length === 4 && net.isIP(ip) === 6 ? 96 : 0;
  const prefix = bits === undefined ? bytes.length * 8 : Number(bits) - offset;
  if (!Number.isInteger(prefix) || prefix < 0 || prefix > bytes.length * 8) return null;
  return { bytes, prefix };
}

function inCidr(cidr, bytes) {
  if (!bytes || bytes.length !== cidr.bytes.length) return false;
  for (let bit = 0; bit < cidr.prefix; bit += 8) {
    const n = Math.min(8, cidr.prefix - bit);
    const mask = (0xff << (8 - n)) & 0xff;
    if ((bytes[bit / 8] & mask) !== (cidr.bytes[bit / 8] & mask)) return false;
  }
  return true;
}

// Never reachable through '**' or a host name: only a rule naming the IP.
const PRIVATE = ['0.0.0.0/8', '10.0.0.0/8', '100.64.0.0/10', '127.0.0.0/8', '169.254.0.0/16',
                 '172.16.0.0/12', '192.0.0.0/24', '192.168.0.0/16', '198.18.0.0/15',
                 '224.0.0.0/4', '240.0.0.0/4', '::/128', '::1/128', '64:ff9b::/96',
                 '2002::/16', 'fc00::/7', 'fe80::/10', 'ff00::/8'].map(parseCidr);

const isPrivate = (bytes) => PRIVATE.some((c) => inCidr(c, bytes));

// Policy.

// host, *.host, **, IP or CIDR, with an optional :PORT or :*.
function parseResource(text) {
  let s = String(text).trim().toLowerCase().replace(/\.$/, '');
  let host, port = null, m;
  if ((m = /^\[([^\]]+)\](?::(\d+|\*))?$/.exec(s))) [, host, port] = m;
  else if ((m = /^([^/]+\/\d+)(?::(\d+|\*))?$/.exec(s))) [, host, port] = m;
  else if (net.isIP(s)) host = s;
  else if ((m = /^(.*):(\d+|\*)$/.exec(s))) [, host, port] = m;
  else host = s;
  const r = { text: String(text).trim(), ports: port === undefined || port === null ? [80, 443]
              : port === '*' ? null : [Number(port)] };
  if (r.ports && r.ports.some((p) => p < 1 || p > 65535)) return null;
  if (host === '**') return { ...r, kind: 'any' };
  if (host.includes('/') || net.isIP(host)) {
    const cidr = parseCidr(host);
    return cidr && { ...r, kind: 'ip', cidr };
  }
  const wildcard = host.startsWith('*.');
  const name = wildcard ? host.slice(2) : host;
  if (!/^[a-z0-9_]([a-z0-9_-]*[a-z0-9_])?(\.[a-z0-9_]([a-z0-9_-]*[a-z0-9_])?)*$/.test(name)) {
    return null;
  }
  return { ...r, kind: wildcard ? 'wildcard' : 'host', name };
}

const portMatches = (r, port) => r.ports === null || r.ports.includes(port);

// Whether R matches the host name HOST (not an IP literal).
function nameMatches(r, host, port) {
  if (!portMatches(r, port)) return false;
  switch (r.kind) {
    case 'any': return true;
    case 'host': return host === r.name;
    case 'wildcard': return host.endsWith('.' + r.name);
    default: return false;
  }
}

// Whether R matches the address BYTES.  '**' only covers public addresses.
function addressMatches(r, bytes, port) {
  if (!portMatches(r, port)) return false;
  if (r.kind === 'ip') return inCidr(r.cidr, bytes);
  return r.kind === 'any' && !isPrivate(bytes);
}

function compileRules(policy, sandbox, extra = [], deny = []) {
  const preset = PRESETS[policy.default];
  if (!preset) throw new Error(`unknown default policy: ${policy.default}`);
  const rules = deny.map((text) => ({ action: 'deny', id: 'scope', r: parseResource(text) }));
  for (const text of [...preset, ...extra]) {
    rules.push({ action: 'allow', id: `preset:${policy.default}`, r: parseResource(text) });
  }
  for (const rule of policy.rules || []) {
    if (rule.sandbox && rule.sandbox !== sandbox) continue;
    const r = parseResource(rule.resource);
    if (r) rules.push({ action: rule.action, id: rule.id, r });
  }
  return rules;
}

function lookupAll(host) {
  return new Promise((resolve) => {
    dns.lookup(host, { all: true, verbatim: true }, (err, addresses) =>
      resolve(err ? [] : addresses.map((a) => a.address)));
  });
}

// Decide on a connection to HOST:PORT.  Names are checked before they are
// resolved, so denied names never reach DNS; the address is then checked
// again, and is the one the proxy connects to (no DNS rebinding).
async function decide(rules, host, port) {
  host = host.toLowerCase().replace(/\.$/, '');
  const literal = net.isIP(host) !== 0;
  if (!literal) {
    const deny = rules.find((x) => x.action === 'deny' && nameMatches(x.r, host, port));
    if (deny) return { allow: false, reason: `denied by ${deny.id}` };
    if (!rules.some((x) => x.action === 'allow' && nameMatches(x.r, host, port))) {
      return { allow: false, reason: 'not allowed by policy' };
    }
  }
  const addresses = literal ? [host] : await lookupAll(host);
  if (addresses.length === 0) return { allow: false, reason: 'cannot resolve' };
  let reason = 'not allowed by policy';
  for (const address of addresses) {
    const bytes = ipBytes(address);
    const deny = rules.find((x) => x.action === 'deny' && addressMatches(x.r, bytes, port));
    if (deny) return { allow: false, reason: `denied by ${deny.id}` };
    const explicit = rules.find((x) => x.action === 'allow' && x.r.kind === 'ip' &&
                                addressMatches(x.r, bytes, port));
    if (isPrivate(bytes) && !explicit) { reason = `private address ${address}`; continue; }
    const allow = explicit || (literal
      ? rules.find((x) => x.action === 'allow' && addressMatches(x.r, bytes, port))
      : rules.find((x) => x.action === 'allow' && nameMatches(x.r, host, port)));
    if (allow) return { allow: true, reason: allow.id, address, family: net.isIP(address) };
  }
  return { allow: false, reason };
}

// Rules for a login session: its service's login hosts, nothing else.
function loginRules(service) {
  return loginHosts(service).map((text) => (
    { action: 'allow', id: `login:${service}`, r: parseResource(text) }));
}

module.exports = { ipBytes, isPrivate, parseResource, compileRules, loginRules, decide };
