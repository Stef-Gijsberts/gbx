#!/usr/bin/env node
// Regenerates .guix/modules/gbx-agents.scm: Guix packages for the agents,
// at their latest versions, with the hashes Guix needs.
//
//   node tools/update-agents.js [--check]
//
// Downloads each tarball (several hundred MB in all), verifies it against the
// checksum its registry publishes, and writes the module.  With --check, only
// prints the versions the module would have.
//
// The packages unpack the vendors' prebuilt binaries (and, for Mistral Vibe,
// its pinned Python dependencies as wheels): nothing is built from source.
// They are meant for gbx sandboxes, whose --emulate-fhs container provides the
// loader and libraries those binaries expect.  x86_64-linux only.
'use strict';
const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');

const OUT = path.join(__dirname, '..', '.guix', 'modules', 'gbx-agents.scm');

// Guix's base32 (Nix's alphabet and bit order).
const B32 = '0123456789abcdfghijklmnpqrsvwxyz';
function base32(buf) {
  const len = Math.floor((buf.length * 8 - 1) / 5) + 1;
  let out = '';
  for (let n = len - 1; n >= 0; n--) {
    const b = n * 5, i = Math.floor(b / 8), j = b % 8;
    const c = (buf[i] >> j) | (i + 1 < buf.length ? buf[i + 1] << (8 - j) : 0);
    out += B32[c & 0x1f];
  }
  return out;
}

async function json(url) {
  const r = await fetch(url);
  if (!r.ok) throw new Error(`${url}: ${r.status}`);
  return r.json();
}

// A registry tarball: {url, file, sha256 (guix base32)}.
async function npmTarball(name, version, file) {
  const meta = await json(`https://registry.npmjs.org/${name.replace('/', '%2F')}/${version}`);
  const url = meta.dist.tarball;
  process.stderr.write(`fetching ${url}\n`);
  const r = await fetch(url);
  if (!r.ok) throw new Error(`${url}: ${r.status}`);
  const data = Buffer.from(await r.arrayBuffer());
  const [algorithm, expected] = meta.dist.integrity.split('-');
  const actual = crypto.createHash(algorithm).update(data).digest('base64');
  if (actual !== expected) throw new Error(`${url}: checksum mismatch`);
  return { url, file: file || path.basename(url),
           sha256: base32(crypto.createHash('sha256').update(data).digest()) };
}

const origin = (o) => `(origin
         (method url-fetch)
         (uri "${o.url}")
         (file-name "${o.file}")
         (sha256 (base32 "${o.sha256}")))`;

async function latest(name) {
  return (await json(`https://registry.npmjs.org/${name.replace('/', '%2F')}/latest`));
}

// Wheels for the pinned dependencies of Mistral Vibe on CPython 3.12, Linux.
function applies(requirement) {
  const marker = requirement.split(';')[1];
  if (!marker) return true;
  const m = marker.trim();
  if (/sys_platform == "linux"/.test(m)) return true;
  if (/sys_platform == "(win32|emscripten|darwin)"|platform_python_implementation != "CPython"/.test(m)) {
    return false;
  }
  if (/sys_platform != "emscripten"|platform_python_implementation == "CPython"|implementation_name != "PyPy"/.test(m)) {
    return true;
  }
  throw new Error(`unknown marker: ${requirement}`);
}

function pickWheel(files) {
  const wheels = files.filter((f) => f.packagetype === 'bdist_wheel')
    .map((f) => ({ f, tag: f.filename.replace(/\.whl$/, '').split('-').slice(-3).join('-') }));
  const pure = wheels.find((w) => /^(py2\.)?py3-none-any$/.test(w.tag));
  if (pure) return pure.f;
  const native = wheels.find((w) => /^(cp312-cp312|cp3\d+-abi3)-.*manylinux.*x86_64/.test(w.tag));
  return native && native.f;
}

async function vibe() {
  const top = await json('https://pypi.org/pypi/mistral-vibe/json');
  const wheels = [];
  const main = pickWheel(top.urls);
  if (!main) throw new Error('no wheel for mistral-vibe');
  wheels.push(main);
  for (const requirement of top.info.requires_dist.filter(applies)) {
    const [name, version] = requirement.split(';')[0].trim().split('==');
    if (!version) throw new Error(`not pinned: ${requirement}`);
    const meta = await json(`https://pypi.org/pypi/${name}/${version}/json`);
    const wheel = pickWheel(meta.urls);
    if (!wheel) throw new Error(`no usable wheel for ${name} ${version}`);
    wheels.push(wheel);
  }
  return {
    version: top.info.version,
    wheels: wheels.map((w) => ({ url: w.url, file: w.filename,
                                 sha256: base32(Buffer.from(w.digests.sha256, 'hex')) })),
  };
}

async function main() {
  const check = process.argv.includes('--check');
  const claude = await latest('@anthropic-ai/claude-code');
  const codex = await latest('@openai/codex');
  const gemini = await latest('@google/gemini-cli');
  const opencode = await latest('opencode-ai');
  const v = await vibe();
  const ptyVersion = gemini.optionalDependencies['@lydell/node-pty-linux-x64'];
  console.log(`claude-code ${claude.version}\ncodex ${codex.version}\n` +
              `gemini-cli ${gemini.version}\nopencode ${opencode.version}\n` +
              `mistral-vibe ${v.version} (${v.wheels.length} wheels)`);
  if (check) return;

  const src = {
    claude: await npmTarball('@anthropic-ai/claude-code-linux-x64', claude.version),
    codex: await npmTarball('@openai/codex', `${codex.version}-linux-x64`),
    gemini: await npmTarball('@google/gemini-cli', gemini.version),
    pty: await npmTarball('@lydell/node-pty', ptyVersion),
    ptyLinux: await npmTarball('@lydell/node-pty-linux-x64', ptyVersion),
    opencode: await npmTarball('opencode-linux-x64', opencode.version),
  };
  const rev = (v) => v.replace(/-linux-x64$/, '');

  const text = `;;; SPDX-License-Identifier: MIT
;;;
;;; Generated by tools/update-agents.js; do not edit.
;;;
;;; Coding agents as Guix packages, so that gbx sandboxes need no network
;;; access to install them.  They unpack the vendors' prebuilt binaries, which
;;; Guix cannot check or build from source, and run in the FHS-emulating
;;; containers of gbx (they expect a conventional loader and libraries).
;;; x86_64-linux only.  Claude Code is nonfree.
(define-module (gbx-agents)
  #:use-module (guix packages)
  #:use-module (guix gexp)
  #:use-module (guix download)
  #:use-module (guix build-system trivial)
  #:use-module (gnu packages base)
  #:use-module (gnu packages bash)
  #:use-module (gnu packages compression)
  #:use-module (gnu packages node)
  #:use-module (gnu packages python)
  #:use-module ((guix licenses) #:prefix license:))

;; Shared by the builders: unpack an npm tarball into DIR, write a wrapper
;; script that sets variables and runs COMMAND.
(define prelude
  #~(begin
      (use-modules (guix build utils))
      (define (unpack tarball dir)
        (setenv "PATH" (string-append #+tar "/bin:" #+gzip "/bin"))
        (mkdir-p dir)
        (invoke "tar" "-xzf" tarball "-C" dir "--strip-components=1"))
      (define (write-wrapper file command . environment)
        (mkdir-p (dirname file))
        (call-with-output-file file
          (lambda (port)
            (format port "#!~a/bin/sh~%" #+bash-minimal)
            (for-each (lambda (line) (format port "export ~a~%" line)) environment)
            (format port "exec ~a \\"$@\\"~%" command)))
        (chmod file #o555))))

(define claude-code-source
  ${origin(src.claude)})

(define codex-source
  ${origin(src.codex)})

(define opencode-source
  ${origin(src.opencode)})

(define gemini-cli-source
  ${origin(src.gemini)})

(define node-pty-source
  ${origin(src.pty)})

(define node-pty-linux-x64-source
  ${origin(src.ptyLinux)})

(define-public claude-code
  (package
    (name "claude-code")
    (version "${claude.version}")
    (source claude-code-source)
    (build-system trivial-build-system)
    (supported-systems '("x86_64-linux"))
    (arguments
     (list
      #:modules '((guix build utils))
      #:builder
      #~(begin
          #$prelude
          (let ((libexec (string-append #$output "/libexec/claude-code")))
            (unpack #$source "src")
            (install-file "src/claude" libexec)
            (write-wrapper (string-append #$output "/bin/claude")
                           (string-append libexec "/claude")
                           "DISABLE_AUTOUPDATER=1")))))
    (home-page "https://claude.com/product/claude-code")
    (synopsis "Anthropic's coding agent")
    (description "Claude Code is Anthropic's agentic coding tool for the
terminal.  This package unpacks the vendor's prebuilt binary.  It is nonfree
and talks to Anthropic's online service.")
    (license (license:license "Proprietary"
                              "https://www.anthropic.com/legal/commercial-terms"
                              "Nonfree: not under a free software license."))))

(define-public codex
  (package
    (name "codex")
    (version "${rev(codex.version)}")
    (source codex-source)
    (build-system trivial-build-system)
    (supported-systems '("x86_64-linux"))
    (arguments
     (list
      #:modules '((guix build utils))
      #:builder
      #~(begin
          #$prelude
          (let ((libexec (string-append #$output "/libexec/codex")))
            (unpack #$source "src")
            (copy-recursively "src/vendor/x86_64-unknown-linux-musl" libexec)
            (write-wrapper (string-append #$output "/bin/codex")
                           (string-append libexec "/bin/codex")
                           (string-append "PATH=\\"$PATH:" libexec "/codex-path\\""))))))
    (home-page "https://github.com/openai/codex")
    (synopsis "OpenAI's coding agent")
    (description "Codex CLI is OpenAI's coding agent for the terminal.  This
package unpacks the vendor's prebuilt binaries.")
    (license license:asl2.0)))

(define-public opencode
  (package
    (name "opencode")
    (version "${opencode.version}")
    (source opencode-source)
    (build-system trivial-build-system)
    (supported-systems '("x86_64-linux"))
    (arguments
     (list
      #:modules '((guix build utils))
      #:builder
      #~(begin
          #$prelude
          (let ((libexec (string-append #$output "/libexec/opencode")))
            (unpack #$source "src")
            (install-file "src/bin/opencode" libexec)
            (write-wrapper (string-append #$output "/bin/opencode")
                           (string-append libexec "/opencode")
                           "OPENCODE_DISABLE_AUTOUPDATE=true")))))
    (home-page "https://opencode.ai")
    (synopsis "Open source coding agent")
    (description "opencode is a coding agent for the terminal that works with
many model providers.  This package unpacks the project's prebuilt binary.")
    (license license:expat)))

(define-public gemini-cli
  (package
    (name "gemini-cli")
    (version "${gemini.version}")
    (source gemini-cli-source)
    (build-system trivial-build-system)
    (supported-systems '("x86_64-linux"))
    (arguments
     (list
      #:modules '((guix build utils))
      #:builder
      #~(begin
          #$prelude
          (let* ((lib (string-append #$output "/lib/node_modules/@google/gemini-cli"))
                 (modules (string-append lib "/node_modules/@lydell")))
            (unpack #$source "src")
            (mkdir-p (dirname lib))
            (copy-recursively "src" lib)
            (unpack #$node-pty-source (string-append modules "/node-pty"))
            (unpack #$node-pty-linux-x64-source
                    (string-append modules "/node-pty-linux-x64"))
            (write-wrapper (string-append #$output "/bin/gemini")
                           (string-append #$node-lts "/bin/node " lib "/bundle/gemini.js"))))))
    (home-page "https://github.com/google-gemini/gemini-cli")
    (synopsis "Google's coding agent")
    (description "Gemini CLI is Google's agent for the terminal.  This package
unpacks the project's JavaScript bundle, which is not built from source.")
    (license license:asl2.0)))

(define mistral-vibe-wheels
  (list
${v.wheels.map((w) => '   ' + origin(w).replace(/\n {9}/g, '\n          ')).join('\n')}))

(define-public mistral-vibe
  (package
    (name "mistral-vibe")
    (version "${v.version}")
    (source #f)
    (build-system trivial-build-system)
    (supported-systems '("x86_64-linux"))
    (arguments
     (list
      #:modules '((guix build utils))
      #:builder
      #~(begin
          (use-modules (guix build utils))
          (let* ((python #$(file-append python-3.12 "/bin/python3.12"))
                 (site (string-append #$output "/lib/vibe/site-packages"))
                 (bin (string-append #$output "/bin")))
            (mkdir-p site)
            ;; A wheel is a zip file of the files to install.
            (for-each (lambda (wheel) (invoke python "-m" "zipfile" "-e" wheel site))
                      '(#$@mistral-vibe-wheels))
            ;; zipfile drops the executable bit, which the bundled native
            ;; binaries (vibe/_bin/vibe-rs) need.
            (for-each (lambda (file) (chmod file #o555))
                      (find-files site (lambda (file stat)
                                         (string-contains file "/_bin/"))))
            (system* python "-m" "compileall" "-q" site)
            (mkdir-p bin)
            ;; The wheel's console scripts.  The TUI (vibe-rs) spawns
            ;; vibe-app-server from the directory of vibe, so all must exist.
            (for-each
             (lambda (entry)
               (let ((script (string-append bin "/" (car entry))))
                 (call-with-output-file script
                   (lambda (port)
                     (format port "#!~a~%import sys~%sys.path.insert(0, ~s)~%\\
from ~a import main~%sys.exit(main())~%" python site (cdr entry))))
                 (chmod script #o555)))
             '(("vibe" . "vibe.cli.launcher")
               ("vibe-acp" . "vibe.acp.entrypoint")
               ("vibe-app-server" . "vibe.app_server.stdio")))))))
    (home-page "https://github.com/mistralai/mistral-vibe")
    (synopsis "Mistral's coding agent")
    (description "Mistral Vibe is Mistral AI's coding agent for the terminal.
This package unpacks the project's wheels and those of its pinned dependencies,
which are not built from source.")
    (license license:asl2.0)))
`;
  fs.mkdirSync(path.dirname(OUT), { recursive: true });
  fs.writeFileSync(OUT, text);
  console.error(`wrote ${OUT}`);
}

main().catch((err) => { console.error(err.stack || err.message); process.exit(1); });
