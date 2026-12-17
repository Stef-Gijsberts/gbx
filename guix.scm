;; guix shell -D -f guix.scm   (a development environment: Rust, GTK,
;;                               WebKitGTK, esbuild, git; what gbx sandboxes
;;                               load for this project)
;; guix build -f guix.scm       (the package)
(add-to-load-path (string-append (dirname (current-filename)) "/.guix/modules"))
(use-modules (gbx-package))
gbx
