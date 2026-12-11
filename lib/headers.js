// lib/headers.js -- request headers: secret injection and hop-by-hop filtering.
// SPDX-License-Identifier: MIT
'use strict';
const { placeholder, SERVICES } = require('./services');
const codex = require('./codex');

// The headers that carry credentials.  Placeholders anywhere else are left
// alone, so that a host that echoes a request's headers back cannot reveal a
// secret.
const AUTH_HEADERS = new Set(['authorization', 'x-api-key', 'x-goog-api-key']);

// Replace placeholders in the credential headers of raw request headers; also
// inside Basic credentials.
function injectSecrets(rawHeaders, secrets, services) {
  const replace = (value) => services.reduce(
    (v, s) => SERVICES[s].structured ? codex.substitute(v, secrets[s])
                                     : v.split(placeholder(s)).join(secrets[s]), value);
  const out = rawHeaders.slice();
  for (let i = 1; i < out.length; i += 2) {
    if (!AUTH_HEADERS.has(out[i - 1].toLowerCase())) continue;
    let value = replace(out[i]);
    const basic = /^(basic\s+)(\S+)$/i.exec(value);
    if (basic && out[i - 1].toLowerCase() === 'authorization') {
      const decoded = Buffer.from(basic[2], 'base64').toString('utf8');
      const replaced = replace(decoded);
      if (replaced !== decoded) value = basic[1] + Buffer.from(replaced).toString('base64');
    }
    out[i] = value;
  }
  return out;
}

const HOP = new Set(['connection', 'keep-alive', 'proxy-connection', 'proxy-authorization',
                     'proxy-authenticate', 'te', 'trailer', 'upgrade']);

function endToEnd(rawHeaders, keepUpgrade) {
  const drop = new Set(HOP);
  for (let i = 0; i < rawHeaders.length; i += 2) {
    if (rawHeaders[i].toLowerCase() === 'connection') {
      for (const t of rawHeaders[i + 1].split(',')) drop.add(t.trim().toLowerCase());
    }
  }
  if (keepUpgrade) { drop.delete('connection'); drop.delete('upgrade'); }
  const out = [];
  for (let i = 0; i < rawHeaders.length; i += 2) {
    if (!drop.has(rawHeaders[i].toLowerCase())) out.push(rawHeaders[i], rawHeaders[i + 1]);
  }
  return out;
}

function rawHead(method, target, rawHeaders) {
  let head = `${method} ${target} HTTP/1.1\r\n`;
  for (let i = 0; i < rawHeaders.length; i += 2) head += `${rawHeaders[i]}: ${rawHeaders[i + 1]}\r\n`;
  return head + '\r\n';
}

module.exports = { AUTH_HEADERS, injectSecrets, endToEnd, rawHead };
