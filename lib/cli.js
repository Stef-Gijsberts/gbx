// lib/cli.js -- the gbx command: starts gbxd if needed and opens the UI, where
// everything else happens.  Only what must work without the UI is here.
// SPDX-License-Identifier: MIT
'use strict';
const fs = require('node:fs');
const path = require('node:path');
const { spawn, spawnSync } = require('node:child_process');
const config = require('./config');
const client = require('./client');

const USAGE = `Usage: gbx [DIRECTORY] [--no-open]
       gbx COMMAND

gbx opens its desktop window, starting gbxd (the daemon) if needed.  Start
agents in sandboxes, log in, set keys and network rules, and review and merge
what the agents commit (branches gbx/NAME/*), all from there.

  app [DIRECTORY] add the repository and open the desktop window
  ui [DIRECTORY]  add the repository and open the default browser
  --no-open       print the web link
  daemon status | stop | run
  diagnose      check that what gbx needs is installed
  version
`;

const state = config.stateRoot();

function die(message) {
  process.stderr.write(`gbx: error: ${message}\n`);
  process.exit(1);
}
const msg = (message) => process.stderr.write(`gbx: ${message}\n`);
const api = (method, url, body) => client.request(state, method, url, body);

function openBrowser(url) {
  for (const opener of ['xdg-open', 'open']) {
    const r = spawnSync(opener, [url], { stdio: 'ignore', timeout: 5000 });
    if (r.status === 0) return true;
  }
  return false;
}

function openWindow(link) {
  return new Promise((resolve, reject) => {
    const child = spawn(config.NATIVE_WINDOW, [link], { detached: true, stdio: 'ignore' });
    child.once('error', () => reject(new Error('desktop window unavailable; install the Guix package or use gbx ui')));
    child.once('spawn', () => { child.unref(); resolve(); });
  });
}

async function cmdUi(args, browser = false) {
  let project;
  let noOpen = false;
  let positionalOnly = false;
  for (const arg of args) {
    if (!positionalOnly && arg === '--') positionalOnly = true;
    else if (!positionalOnly && arg === '--no-open') noOpen = true;
    else if (!positionalOnly && arg.startsWith('-')) die(`unknown option: ${arg}`);
    else if (project !== undefined) die('expected one project directory');
    else project = arg;
  }

  const info = await client.ensureDaemon(state);
  if (info.revision !== config.DAEMON_REVISION) msg('opening the previous version while sessions are active. Run gbx again when they finish to upgrade.');
  const url = new URL(info.ui);
  try {
    const added = await api('POST', '/api/projects', { path: path.resolve(project ?? process.cwd()) });
    url.searchParams.set('project', added.path);
  } catch (err) {
    if (project !== undefined || err.status !== 400) throw err;
  }
  const link = url.href;
  if (noOpen || browser) console.log(link);
  if (noOpen) return 0;
  if (browser) {
    if (!openBrowser(link)) msg('open the link above in your browser');
  } else {
    await openWindow(link);
  }
  return 0;
}

async function cmdDiagnose() {
  let failed = false;
  const check = (label, ok, hint) => {
    if (!ok) failed = true;
    console.log(`${ok ? 'ok  ' : 'FAIL'} ${label}${ok ? '' : `  (${hint})`}`);
  };
  const runs = (cmd, args) => spawnSync(cmd, args, { stdio: 'ignore' }).status === 0;
  const sysctl = (f) => { try { return Number(fs.readFileSync(f, 'utf8').trim()); } catch { return null; } };
  console.log(`gbx ${config.VERSION}, node ${process.version}`);
  check('guix', runs(config.TOOLS.guix, ['--version']), "install Guix; gbx uses the 'guix' in PATH");
  for (const [t, pkg] of Object.entries({ git: 'git', nsenter: 'util-linux',
                                        script: 'util-linux', stty: 'coreutils', flock: 'util-linux' })) {
    check(t, runs(config.TOOLS[t], ['--version']), `install ${pkg}`);
  }
  const max = sysctl('/proc/sys/user/max_user_namespaces');
  check('user namespaces', max === null || max > 0, 'set user.max_user_namespaces > 0');
  const clone = sysctl('/proc/sys/kernel/unprivileged_userns_clone');
  check('unprivileged user namespaces', clone === null || clone === 1, 'sysctl kernel.unprivileged_userns_clone=1');
  const aa = sysctl('/proc/sys/kernel/apparmor_restrict_unprivileged_userns');
  check('AppArmor allows user namespaces', aa === null || aa === 0,
        'sysctl kernel.apparmor_restrict_unprivileged_userns=0');
  check('UI terminal (xterm.js)', fs.existsSync(path.join(config.UI_DIR, 'xterm', 'xterm.js')),
        'build ui/xterm/ with tools/build-xterm');
  let daemonUp = false;
  try { await api('GET', '/api/info'); daemonUp = true; } catch { /* not running */ }
  console.log(`${daemonUp ? 'ok  ' : '-   '} gbxd ${daemonUp ? 'running' : 'not running (starts with gbx)'}`);
  return failed ? 1 : 0;
}

async function cmdDaemon(args) {
  switch (args[0]) {
    case 'run': {
      const { Daemon } = require('./daemon');
      const d = new Daemon({ state });
      await d.listen();
      for (const sig of ['SIGTERM', 'SIGINT']) process.on(sig, () => d.close().then(() => process.exit(0)));
      msg(`gbxd running; UI on 127.0.0.1:${d.ui.port}`);
      return new Promise(() => {});
    }
    case 'stop':
      try { await api('POST', '/api/shutdown'); msg('gbxd stopped'); } catch { msg('gbxd is not running'); }
      return 0;
    case 'status': case undefined:
      try {
        const info = await api('GET', '/api/info');
        console.log(`gbxd ${info.version}, pid ${info.pid}, state ${info.state}`);
      } catch { console.log('gbxd is not running'); }
      return 0;
    default:
      die('usage: gbx daemon status | stop | run');
  }
  return 1;
}

async function main(argv) {
  const [command, ...args] = argv;
  switch (command) {
    case undefined: return cmdUi([]);
    case 'app': return cmdUi(args);
    case 'ui': return cmdUi(args, true);
    case 'help': case '-h': case '--help': process.stdout.write(USAGE); return 0;
    case 'version': case '--version': console.log(`gbx ${config.VERSION}`); return 0;
    case 'daemon': return cmdDaemon(args);
    case 'diagnose': return cmdDiagnose();
    default: return cmdUi(argv);
  }
  return 1;
}

module.exports = {
  main: (argv) => main(argv).then((code) => process.exit(typeof code === 'number' ? code : 0),
                                  (err) => die(err.message)),
  USAGE,
};
