;; guix shell -f guix.scm   /   guix package -f guix.scm
(add-to-load-path (string-append (dirname (current-filename)) "/.guix/modules"))
(use-modules (gbx-package))
gbx
