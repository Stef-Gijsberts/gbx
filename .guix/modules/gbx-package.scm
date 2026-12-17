;;; SPDX-License-Identifier: MIT
(define-module (gbx-package)
  #:use-module (guix packages)
  #:use-module (guix gexp)
  #:use-module (guix utils)
  #:use-module (guix git-download)
  #:use-module (guix build-system gnu)
  #:use-module (gnu packages base)
  #:use-module (gnu packages gtk)
  #:use-module (gnu packages linux)
  #:use-module (gnu packages node)
  #:use-module (gnu packages pkg-config)
  #:use-module (gnu packages version-control)
  #:use-module (gnu packages web)
  #:use-module (gnu packages webkit)
  #:use-module ((guix licenses) #:prefix license:))

(define vcs-file?
  (or (git-predicate (dirname (dirname (current-source-directory))))
      (const #t)))

;; The terminal of the UI, built from its TypeScript sources by
;; tools/build-xterm.
(define xterm-js-source
  (let ((version "5.5.0"))
    (origin
      (method git-fetch)
      (uri (git-reference
            (url "https://github.com/xtermjs/xterm.js")
            (commit version)))
      (file-name (git-file-name "xterm.js" version))
      (sha256
       (base32 "14n38lqd337qf6msn04rlnk762fzm0fsrxcq2yvbnw4hlihxdgzz")))))

(define-public gbx
  (package
    (name "gbx")
    (version "0.2.0")
    (source (local-file "../.." "gbx-checkout"
                        #:recursive? #t
                        #:select? vcs-file?))
    (build-system gnu-build-system)
    (arguments
     (list
      #:tests? #f
      #:phases
      #~(modify-phases %standard-phases
          (delete 'configure)
          (replace 'build
            (lambda _
              (invoke "sh" "tools/build-xterm" #$xterm-js-source "ui/xterm")
              (invoke "sh" "-ec"
                      "flags=$(pkg-config --cflags --libs gio-2.0 gtk+-3.0 webkit2gtk-4.1)
                       \"$1\" -Wall -Wextra -o gbx-window \"$2\" $flags"
                      "build-gbx-window" #$(cc-for-target)
                      #$(local-file "../../native/gbx-window.c"))))
          (replace 'install
            (lambda _
          (let* ((source (getcwd))
                 (share (string-append #$output "/share/gbx"))
                 (bin (string-append #$output "/bin/gbx"))
                 (libexec (string-append #$output "/libexec"))
                 (applications (string-append #$output "/share/applications"))
                 (node #$(file-append node-lts "/bin/node"))
                 (completions (string-append #$output
                                             "/share/bash-completion/completions")))
            ;; The command, the daemon and the proxy (lib), the scripts copied
            ;; into sandboxes, the UI, and the agents' packages, which
            ;; sandboxes load from here.
            (for-each (lambda (dir)
                        (copy-recursively (string-append source "/" dir)
                                          (string-append share "/" dir)))
                      '("lib" "sandbox" "ui"))
            ;; Taken from disk, next to this file, not from the git source.
            (copy-file #$(local-file "gbx-agents.scm" "gbx-agents.scm")
                       (string-append share "/gbx-agents.scm"))
            (substitute* (string-append share "/lib/config.js")
              (("@VERSION@") #$(package-version this-package))
              (("@GIT@") #$(file-append git-minimal "/bin/git"))
              (("@NSENTER@") #$(file-append util-linux "/bin/nsenter"))
              (("@SCRIPT@") #$(file-append util-linux "/bin/script"))
              (("@STTY@") #$(file-append coreutils "/bin/stty"))
              (("@FLOCK@") #$(file-append util-linux "/bin/flock"))
              (("@WINDOW@") (string-append libexec "/gbx-window"))
              (("@AGENTS@") (string-append share "/gbx-agents.scm")))
            (mkdir-p (dirname bin))
            (call-with-output-file bin
              (lambda (port)
                (format port "#!~a~%'use strict';~%require('~a/lib/cli').main(process.argv.slice(2));~%"
                        node share)))
            (chmod bin #o555)
            (install-file "gbx-window" libexec)
            (mkdir-p applications)
            (call-with-output-file (string-append applications "/io.github.StefGijsberts.gbx.desktop")
              (lambda (port)
                (format port "[Desktop Entry]~%Type=Application~%Name=gbx~%Exec=~a app~%Icon=utilities-terminal~%Terminal=false~%Categories=Development;~%" bin)))
            (mkdir-p completions)
            (copy-file (string-append source "/completions/gbx.bash")
                       (string-append completions "/gbx"))))))))
    (native-inputs (list esbuild pkg-config))
    (inputs (list coreutils git-minimal gtk+ node-lts util-linux webkitgtk-for-gtk3))
    (home-page "https://github.com/Stef-Gijsberts/gbx")
    (synopsis "Sandboxes for coding agents using Guix containers")
    (description
     "gbx runs coding agents such as Claude Code, Codex and Gemini CLI in
@command{guix shell --container} sandboxes, each working on its own clone of
your git repository.  What an agent commits comes back as branches for you to
review and merge.  Sandboxes reach the network only through a proxy on the
host, which applies a per-host policy and adds credentials to requests, so
that the agent never sees them.  @command{gbx} opens a GTK desktop window,
and @command{gbx ui} opens the same controls in the default browser.")
    (license license:expat)))

gbx
