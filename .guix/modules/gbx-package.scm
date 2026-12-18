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
  #:use-module (gnu packages terminals)
  #:use-module (gnu packages web)
  #:use-module (gnu packages webkit)
  #:use-module ((guix licenses) #:prefix license:))

(define source-file?
  (let* ((checkout (canonicalize-path
                    (string-append (current-source-directory) "/../..")))
         (vcs-file? (or (git-predicate checkout) (const #t)))
         ;; Keep documentation-only edits from invalidating the package source.
         (documentation (map (lambda (name) (string-append checkout "/" name))
                             '("docs" "README.md" "SECURITY.md" "screenshot.png"
                               "AGENTS.md" "CLAUDE.md" "GEMINI.md"))))
    (lambda (file stat)
      (and (not (member file documentation))
           (vcs-file? file stat)))))

(define-public gbx
  (package
    (name "gbx")
    (version "0.3.0")
    (source (local-file "../.." "gbx-checkout"
                        #:recursive? #t
                        #:select? source-file?))
    (build-system cargo-build-system)
    (arguments
     (list
      #:install-source? #f
      #:cargo-build-flags ''("--release" "--workspace")
      #:cargo-test-flags ''("--release" "--workspace")
      #:phases
      #~(modify-phases %standard-phases
          ;; Reuse the release dependencies for tests. Keep optimization while
          ;; allowing more parallel code generation and avoiding cross-crate LTO.
          (add-before 'build 'set-cargo-profile
            (lambda _
              (setenv "CARGO_PROFILE_RELEASE_LTO" "false")
              (setenv "CARGO_PROFILE_RELEASE_CODEGEN_UNITS" "16")))
          ;; File names gbx uses at run time (see src/config.rs).
          (add-before 'build 'set-file-names
            (lambda _
              (let ((share (string-append #$output "/share/gbx"))
                    (libexec (string-append #$output "/libexec/gbx")))
                (setenv "GBX_GIT" #$(file-append git-minimal "/bin/git"))
                (setenv "GBX_NSENTER" #$(file-append util-linux "/bin/nsenter"))
                (setenv "GBX_TERMINAL" #$(file-append alacritty "/bin/alacritty"))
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
                ;; Taken from disk, next to this file, not from the git source.
                (mkdir-p share)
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
    (native-inputs (list git-minimal pkg-config))
    (inputs (cons* git-minimal glib gtk+ libsoup util-linux webkitgtk-for-gtk3 alacritty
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
