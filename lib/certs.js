// lib/certs.js -- a CA per state directory and leaf certificates per host, built as
// DER by hand so that no OpenSSL command is needed.
// SPDX-License-Identifier: MIT
'use strict';
const crypto = require('node:crypto');
const fs = require('node:fs');
const net = require('node:net');
const path = require('node:path');
const tls = require('node:tls');
const { ipBytes } = require('./policy');

function der(tag, ...parts) {
  const body = Buffer.concat(parts);
  let len;
  if (body.length < 128) len = Buffer.from([body.length]);
  else {
    const bytes = [];
    for (let n = body.length; n > 0; n >>= 8) bytes.unshift(n & 0xff);
    len = Buffer.from([0x80 | bytes.length, ...bytes]);
  }
  return Buffer.concat([Buffer.from([tag]), len, body]);
}
const seq = (...p) => der(0x30, ...p);
const set = (...p) => der(0x31, ...p);
const octets = (b) => der(0x04, b);
const bool = (v) => der(0x01, Buffer.from([v ? 0xff : 0]));
const explicit = (n, ...p) => der(0xa0 | n, ...p);
const utf8 = (s) => der(0x0c, Buffer.from(s, 'utf8'));
function oid(text) {
  const [a, b, ...rest] = text.split('.').map(Number);
  const out = [40 * a + b];
  for (const v of rest) {
    const tmp = [v & 0x7f];
    for (let x = v >>> 7; x > 0; x >>>= 7) tmp.unshift((x & 0x7f) | 0x80);
    out.push(...tmp);
  }
  return der(0x06, Buffer.from(out));
}
function integer(bytes) {
  let i = 0;
  while (i < bytes.length - 1 && bytes[i] === 0 && !(bytes[i + 1] & 0x80)) i++;
  bytes = bytes.subarray(i);
  return der(0x02, bytes[0] & 0x80 ? Buffer.concat([Buffer.from([0]), bytes]) : bytes);
}
function time(date) {
  const s = date.toISOString().replace(/[-:T]/g, '').slice(0, 14) + 'Z';
  return date.getUTCFullYear() < 2050 ? der(0x17, Buffer.from(s.slice(2))) : der(0x18, Buffer.from(s));
}
const name = (cn) => seq(set(seq(oid('2.5.4.10'), utf8('gbx'))),
                         ...(cn ? [set(seq(oid('2.5.4.3'), utf8(cn)))] : []));
const extension = (id, critical, value) =>
  seq(oid(id), ...(critical ? [bool(true)] : []), octets(value));
const ECDSA_SHA256 = seq(oid('1.2.840.10045.4.3.2'));

function keyId(publicKey) {
  const jwk = publicKey.export({ format: 'jwk' });
  const point = Buffer.concat([Buffer.from([4]), Buffer.from(jwk.x, 'base64url'),
                               Buffer.from(jwk.y, 'base64url')]);
  return crypto.createHash('sha1').update(point).digest();
}

function certificate({ subject, issuer, publicKey, signingKey, issuerKeyId, days, ca, host }) {
  const serial = crypto.randomBytes(16);
  serial[0] = (serial[0] & 0x7f) | 0x40;
  const now = Date.now();
  const ski = keyId(publicKey);
  const extensions = ca
    ? [extension('2.5.29.19', true, seq(bool(true))),
       extension('2.5.29.15', true, der(0x03, Buffer.from([0x01, 0x06]))),
       extension('2.5.29.14', false, octets(ski)),
       extension('2.5.29.35', false, seq(der(0x80, ski)))]
    : [extension('2.5.29.19', true, seq()),
       extension('2.5.29.15', true, der(0x03, Buffer.from([0x07, 0x80]))),
       extension('2.5.29.37', false, seq(oid('1.3.6.1.5.5.7.3.1'))),
       extension('2.5.29.17', false, seq(net.isIP(host) ? der(0x87, ipBytes(host))
                                                         : der(0x82, Buffer.from(host)))),
       extension('2.5.29.14', false, octets(ski)),
       extension('2.5.29.35', false, seq(der(0x80, issuerKeyId)))];
  const tbs = seq(explicit(0, integer(Buffer.from([2]))), integer(serial), ECDSA_SHA256,
                  issuer, seq(time(new Date(now - 3600e3)), time(new Date(now + days * 86400e3))),
                  subject, publicKey.export({ type: 'spki', format: 'der' }),
                  explicit(3, seq(...extensions)));
  const signature = crypto.sign('sha256', tbs, signingKey);
  const cert = seq(tbs, ECDSA_SHA256, der(0x03, Buffer.concat([Buffer.from([0]), signature])));
  const b64 = cert.toString('base64').replace(/.{64}/g, '$&\n').replace(/\n$/, '');
  return `-----BEGIN CERTIFICATE-----\n${b64}\n-----END CERTIFICATE-----\n`;
}

// STATE/.proxy/ca.pem holds the CA's key and certificate; created atomically.
function loadCA(state) {
  const dir = path.join(state, '.proxy');
  const file = path.join(dir, 'ca.pem');
  fs.mkdirSync(dir, { recursive: true, mode: 0o700 });
  if (!fs.existsSync(file)) {
    const { privateKey, publicKey } = crypto.generateKeyPairSync('ec', { namedCurve: 'P-256' });
    const subject = name('gbx sandbox proxy CA');
    const pem = privateKey.export({ type: 'pkcs8', format: 'pem' }) +
      certificate({ subject, issuer: subject, publicKey, signingKey: privateKey,
                    days: 3650, ca: true });
    const tmp = `${file}.${process.pid}`;
    fs.writeFileSync(tmp, pem, { mode: 0o600 });
    try { fs.linkSync(tmp, file); } catch (err) { if (err.code !== 'EEXIST') throw err; }
    fs.unlinkSync(tmp);
  }
  const pem = fs.readFileSync(file, 'utf8');
  const certPem = pem.slice(pem.indexOf('-----BEGIN CERTIFICATE-----'));
  const key = crypto.createPrivateKey(pem);
  const cert = new crypto.X509Certificate(certPem);
  return { key, certPem, subject: name('gbx sandbox proxy CA'),
           keyId: keyId(cert.publicKey) };
}

function leafContexts(ca) {
  const { privateKey, publicKey } = crypto.generateKeyPairSync('ec', { namedCurve: 'P-256' });
  const keyPem = privateKey.export({ type: 'pkcs8', format: 'pem' });
  const cache = new Map();
  return (host) => {
    const hit = cache.get(host);
    if (hit && hit.expires > Date.now()) return hit.context;
    const cert = certificate({ subject: name(host.length <= 64 ? host : null), issuer: ca.subject,
                               publicKey, signingKey: ca.key, issuerKeyId: ca.keyId,
                               days: 30, host });
    const context = tls.createSecureContext({ key: keyPem, cert: cert + ca.certPem });
    cache.set(host, { context, expires: Date.now() + 7 * 86400e3 });
    return context;
  };
}

module.exports = { loadCA, leafContexts };
