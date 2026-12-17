;;; SPDX-License-Identifier: MIT
(define-module (gbx-package)
  #:use-module (guix packages)
  #:use-module (guix gexp)
  #:use-module (guix utils)
  #:use-module (guix git-download)
  #:use-module (guix build-system cargo)
  #:use-module (gnu packages base)
  #:use-module (gnu packages glib)
  #:use-module (gnu packages gnome)
  #:use-module (gnu packages gtk)
  #:use-module (gnu packages linux)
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
    (version "0.3.0")
    (source (local-file "../.." "gbx-checkout"
                        #:recursive? #t
                        #:select? vcs-file?))
    (build-system cargo-build-system)
    (arguments
     (list
      #:install-source? #f
      #:cargo-build-flags ''("--release" "--workspace")
      #:cargo-test-flags ''("--workspace")
      #:phases
      #~(modify-phases %standard-phases
          (add-after 'unpack 'build-xterm
            (lambda _
              (invoke "sh" "tools/build-xterm" #$xterm-js-source "ui/xterm")))
          ;; File names gbx uses at run time (see src/config.rs).
          (add-before 'build 'set-file-names
            (lambda _
              (let ((share (string-append #$output "/share/gbx"))
                    (libexec (string-append #$output "/libexec/gbx")))
                (setenv "GBX_GIT" #$(file-append git-minimal "/bin/git"))
                (setenv "GBX_NSENTER" #$(file-append util-linux "/bin/nsenter"))
                (setenv "GBX_UI_DIR" (string-append share "/ui"))
                (setenv "GBX_AGENTS_MODULE" (string-append share "/gbx-agents.scm"))
                (setenv "GBX_SANDBOX_HELPER" (string-append libexec "/gbx-sandbox"))
                (setenv "GBX_WINDOW" (string-append libexec "/gbx-window")))))
          ;; The helper runs inside sandboxes, without the store items of
          ;; the host.  Adding the static glibc output to the package inputs
          ;; would put its archives on LIBRARY_PATH for every Cargo build
          ;; script.  Give only the helper's final link access to them.
          (add-after 'build 'build-helper
            (lambda _
              (invoke "cargo" "rustc" "--offline" "--release"
                      "--package" "gbx" "--bin" "gbx-sandbox"
                      "--target" #$(cargo-triplet)
                      "--" "-C" "target-feature=+crt-static"
                      "-C" "relocation-model=static"
                      "-L" (string-append "native=" #$glibc:static "/lib"))))
          ;; The tests run what was just built, not the installed files.
          (add-before 'check 'use-the-checkout
            (lambda _
              (setenv "GBX_UI_DIR" (string-append (getcwd) "/ui"))
              (unsetenv "GBX_WINDOW")))
          (replace 'install
            (lambda _
              (let ((bin (string-append #$output "/bin"))
                    (libexec (string-append #$output "/libexec/gbx"))
                    (share (string-append #$output "/share/gbx"))
                    (applications (string-append #$output "/share/applications"))
                    (completions (string-append #$output "/share/bash-completion/completions")))
                (install-file "target/release/gbx" bin)
                (install-file "target/release/gbx-window" libexec)
                (install-file (string-append "target/" #$(cargo-triplet)
                                             "/release/gbx-sandbox")
                              libexec)
                (copy-recursively "ui" (string-append share "/ui"))
                ;; Taken from disk, next to this file, not from the git source.
                (copy-file #$(local-file "gbx-agents.scm" "gbx-agents.scm")
                           (string-append share "/gbx-agents.scm"))
                (mkdir-p applications)
                (call-with-output-file
                    (string-append applications "/io.github.StefGijsberts.gbx.desktop")
                  (lambda (port)
                    (format port "[Desktop Entry]~%Type=Application~%Name=gbx~%Exec=~a/gbx app~%Icon=utilities-terminal~%Terminal=false~%Categories=Development;~%" bin)))
                (mkdir-p completions)
                (copy-file "completions/gbx.bash"
                           (string-append completions "/gbx"))))))))
    (native-inputs (list esbuild git-minimal pkg-config))
    (inputs (cons* git-minimal glib gtk+ libsoup util-linux webkitgtk-for-gtk3
                   (cargo-inputs 'gbx #:module '(gbx-crates))))
    (home-page "https://github.com/Stef-Gijsberts/gbx")
    (synopsis "Sandboxes for coding agents using Guix containers")
    (description
     "gbx runs coding agents such as Claude Code, Codex and Gemini CLI in
@command{guix shell --container} sandboxes, each working on its own clone of
your git repository.  What an agent commits comes back as branches for you to
review and merge.  Sandboxes reach the network only through a proxy on the
host, which applies a per-host policy and adds credentials to requests, so
that the agent never sees them.  @command{gbx} opens a desktop window, and
@command{gbx ui} opens the same controls in the default browser.")
    (license license:expat)))

gbx
