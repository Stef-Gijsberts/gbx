// relay.js -- runs inside a gbx sandbox, which has only a loopback network.
// SPDX-License-Identifier: MIT
//
//   node relay.js [--ready]          listen on 127.0.0.1:3128 and forward
//                                    each connection to the host's proxy
//   node relay.js connect HOST PORT  tunnel stdin/stdout to HOST:PORT
//                                    through the proxy (ssh ProxyCommand)
//
// The proxy socket is on a read-only mount.  Killing this process only cuts
// the sandbox off from the network.
'use strict';
const net = require('node:net');

const SOCKET = process.env.GBX_PROXY_SOCKET || '/run/gbx/proxy.sock';
const PORT = Number(process.env.GBX_RELAY_PORT || 3128);
const args = process.argv.slice(2);

function listen(ready) {
  const server = net.createServer((client) => {
    const upstream = net.connect(SOCKET);
    client.on('error', () => upstream.destroy());
    upstream.on('error', () => client.destroy());
    client.pipe(upstream).pipe(client);
  });
  server.on('error', (err) => {
    process.stderr.write(`gbx relay: ${err.message}\n`);
    process.exit(1);
  });
  server.listen(PORT, '127.0.0.1', () => {
    if (ready) process.stdout.write('gbx-ready\n');
  });
}

function connect(host, port) {
  const target = host.includes(':') ? `[${host}]:${port}` : `${host}:${port}`;
  const socket = net.connect(SOCKET);
  let buffer = Buffer.alloc(0);
  socket.on('error', (err) => {
    process.stderr.write(`gbx relay: ${err.message}\n`);
    process.exit(1);
  });
  socket.write(`CONNECT ${target} HTTP/1.1\r\nHost: ${target}\r\n\r\n`);
  socket.on('data', function head(chunk) {
    buffer = Buffer.concat([buffer, chunk]);
    const end = buffer.indexOf('\r\n\r\n');
    if (end < 0) {
      if (buffer.length > 65536) process.exit(1);
      return;
    }
    socket.removeListener('data', head);
    const lines = buffer.subarray(0, end).toString('latin1').split('\r\n');
    if (lines[0].split(' ')[1] !== '200') {
      const reason = lines.find((l) => /^x-gbx-reason:/i.test(l));
      process.stderr.write(`gbx: ${target}: ${lines[0]}` +
                           (reason ? ` (${reason.slice(13).trim()})` : '') + '\n');
      process.exit(1);
    }
    const rest = buffer.subarray(end + 4);
    if (rest.length) process.stdout.write(rest);
    socket.pipe(process.stdout);
    process.stdin.pipe(socket);
    socket.on('end', () => process.exit(0));
  });
}

if (args[0] === 'connect' && args.length === 3) connect(args[1], args[2]);
else if (args.length === 0 || (args.length === 1 && args[0] === '--ready')) listen(args[0] === '--ready');
else {
  process.stderr.write('usage: relay.js [--ready] | relay.js connect HOST PORT\n');
  process.exit(2);
}
