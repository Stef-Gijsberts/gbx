;;; SPDX-License-Identifier: MIT
(define-module (gbx-package)
  #:use-module (guix packages)
  #:use-module (guix gexp)
  #:use-module (guix utils)
  #:use-module (guix git-download)
  #:use-module (guix build-system cargo)
  #:use-module (guix build-system trivial)
  #:use-module (srfi srfi-1)
  #:use-module (gnu packages base)
  #:use-module (gnu packages bash)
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

(define %gbx-version "0.3.0")
(define %gbx-home-page "https://github.com/Stef-Gijsberts/gbx")
(define-public %gbx-window-libraries
  (list glib gtk+ libsoup webkitgtk-for-gtk3))

(define (component-files? . paths)
  (let* ((checkout (canonicalize-path
                    (string-append (current-source-directory) "/../..")))
         (tracked? (or (git-predicate checkout) (const #t)))
         (roots (map (lambda (name) (string-append checkout "/" name))
                     (append '("Cargo.toml" "Cargo.lock" "LICENSE") paths))))
    (lambda (file stat)
      (and (tracked? file stat)
           (any (lambda (root)
                  (or (string=? file root)
                      (string-prefix? (string-append root "/") file)
                      (string-prefix? (string-append file "/") root)))
                roots)))))

(define (component-phases directory)
  #~(modify-phases %standard-phases
      ;; Cargo reads every workspace manifest when resolving dependencies.
      ;; The source input contains just this component and any shared files.
      (add-after 'unpack 'select-workspace-member
        (lambda _
          (substitute* "Cargo.toml"
            (("^members = .*")
             (string-append "members = [\"" #$directory "\"]\n")))))
      (add-before 'build 'set-cargo-profile
        (lambda _
          (setenv "CARGO_PROFILE_RELEASE_LTO" "false")
          (setenv "CARGO_PROFILE_RELEASE_CODEGEN_UNITS" "16")))))

(define-public gbx-sandbox
  (package
    (name "gbx-sandbox")
    (version %gbx-version)
    (source (local-file "../.." "gbx-sandbox-checkout"
                        #:recursive? #t
                        #:select? (component-files? "sandbox" "shared/util.rs")))
    (build-system cargo-build-system)
    (arguments
     (list
      #:install-source? #f
      ;; The core package's integration tests run this installed binary.
      #:tests? #f
      #:phases
      #~(modify-phases #$(component-phases "sandbox")
          ;; The helper runs in containers that lack the host's store items.
          ;; Give the static glibc archives only to the final link.
          (replace 'build
            (lambda* (#:key parallel-build? #:allow-other-keys)
              (invoke "cargo" "rustc" "--offline" "--release"
                      "--package" "gbx-sandbox"
                      "-j" (number->string (if parallel-build?
                                               (parallel-job-count)
                                               1))
                      "--target" #$(cargo-triplet)
                      "--" "-C" "target-feature=+crt-static"
                      "-C" "relocation-model=static"
                      "-L" (string-append "native=" #$glibc:static "/lib"))))
          (replace 'install
            (lambda _
              (install-file (string-append "target/" #$(cargo-triplet)
                                           "/release/gbx-sandbox")
                            (string-append #$output "/bin")))))))
    (inputs (cargo-inputs 'gbx-sandbox #:module '(gbx-crates)))
    (home-page %gbx-home-page)
    (synopsis "Static helper for gbx sandboxes")
    (description "This helper provides the in-sandbox commands used by gbx.")
    (license license:expat)))

(define-public gbx-window
  (package
    (name "gbx-window")
    (version %gbx-version)
    (source (local-file "../.." "gbx-window-checkout"
                        #:recursive? #t
                        #:select? (component-files? "window" "shared/sidebar.rs")))
    (build-system cargo-build-system)
    (arguments
     (list
      #:install-source? #f
      #:cargo-test-flags ''("--release")
      #:phases
      #~(modify-phases #$(component-phases "window")
          (replace 'install
            (lambda _
              (install-file "target/release/gbx-window"
                            (string-append #$output "/bin")))))))
    (native-inputs (list pkg-config))
    (inputs (append %gbx-window-libraries
                    (cargo-inputs 'gbx-window #:module '(gbx-crates))))
    (home-page %gbx-home-page)
    (synopsis "Desktop window for gbx")
    (description "This package opens the gbx web interface in a desktop window.")
    (license license:expat)))

(define-public gbx-core
  (package
    (name "gbx-core")
    (version %gbx-version)
    (source (local-file "../.." "gbx-core-checkout"
                        #:recursive? #t
                        #:select? (component-files? "core" "shared/util.rs"
                                                    "shared/sidebar.rs")))
    (build-system cargo-build-system)
    (arguments
     (list
      #:install-source? #f
      #:cargo-test-flags ''("--release")
      #:phases
      #~(modify-phases #$(component-phases "core")
          (add-before 'build 'set-file-names
            (lambda _
              (setenv "GBX_GIT" #$(file-append git-minimal "/bin/git"))
              (setenv "GBX_NSENTER" #$(file-append util-linux "/bin/nsenter"))
              (setenv "GBX_TERMINAL" #$(file-append alacritty "/bin/alacritty"))
              (setenv "GBX_AGENTS_MODULE"
                      (string-append #$output "/share/gbx/gbx-agents.scm"))
              (setenv "GBX_SANDBOX_HELPER"
                      #$(file-append gbx-sandbox "/bin/gbx-sandbox"))))
          (replace 'install
            (lambda _
              (let ((share (string-append #$output "/share/gbx"))
                    (completions (string-append #$output "/share/bash-completion/completions")))
                (install-file "target/release/gbx" (string-append #$output "/bin"))
                (mkdir-p share)
                (copy-file #$(local-file "gbx-agents.scm")
                           (string-append share "/gbx-agents.scm"))
                (mkdir-p completions)
                (copy-file "core/completions/gbx.bash"
                           (string-append completions "/gbx"))))))))
    (inputs (cons* git-minimal util-linux alacritty gbx-sandbox
                   (cargo-inputs 'gbx #:module '(gbx-crates))))
    (home-page %gbx-home-page)
    (synopsis "CLI and browser interface for gbx sandboxes")
    (description "This package provides the gbx daemon and the @command{gbx}
command.  Run @command{gbx ui} to open the interface in your browser.")
    (license license:expat)))

(define-public gbx
  (package
    (name "gbx")
    (version %gbx-version)
    (source #f)
    (build-system trivial-build-system)
    (arguments
     (list
      #:modules '((guix build utils))
      #:builder
      #~(begin
          (use-modules (guix build utils))
          (let* ((bin (string-append #$output "/bin"))
                 (launcher (string-append bin "/gbx"))
                 (libexec (string-append #$output "/libexec/gbx"))
                 (share (string-append #$output "/share"))
                 (applications (string-append share "/applications"))
                 (window #$(file-append gbx-window "/bin/gbx-window")))
            (mkdir-p bin)
            (call-with-output-file launcher
              (lambda (port)
                (format port "#!~a~%export GBX_WINDOW=\"${GBX_WINDOW:-~a}\"~%exec \"~a\" \"$@\"~%"
                        #$(file-append bash-minimal "/bin/sh")
                        window
                        #$(file-append gbx-core "/bin/gbx"))))
            (chmod launcher #o755)
            (mkdir-p libexec)
            (symlink window (string-append libexec "/gbx-window"))
            (symlink #$(file-append gbx-sandbox "/bin/gbx-sandbox")
                     (string-append libexec "/gbx-sandbox"))
            (mkdir-p applications)
            (symlink #$(file-append gbx-core "/share/gbx")
                     (string-append share "/gbx"))
            (symlink #$(file-append gbx-core "/share/bash-completion")
                     (string-append share "/bash-completion"))
            (call-with-output-file
                (string-append applications "/io.github.StefGijsberts.gbx.desktop")
              (lambda (port)
                (format port "[Desktop Entry]~%Type=Application~%Name=gbx~%Exec=~a app~%Icon=utilities-terminal~%Terminal=false~%Categories=Development;~%"
                        launcher)))))))
    (inputs (list bash-minimal gbx-core gbx-window gbx-sandbox))
    (home-page %gbx-home-page)
    (synopsis "Sandboxes for coding agents using Guix containers")
    (description
     "gbx runs coding agents in Guix containers, each working on its own
clone of your Git repository.  Commits come back as branches for you to
review and merge.  This package includes the command-line tools, sandbox
helper, and desktop window.")
    (license license:expat)))

gbx
