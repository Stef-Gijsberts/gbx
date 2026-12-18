;; guix build -f guix.scm          (the complete package)
;; guix shell -m manifest.scm     (the workspace development environment)
(add-to-load-path
 (string-append (dirname (canonicalize-path (current-filename))) "/.guix/modules"))
(use-modules (gbx-package))
gbx
