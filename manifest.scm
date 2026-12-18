;;; SPDX-License-Identifier: MIT
(add-to-load-path
 (string-append (dirname (canonicalize-path (current-filename))) "/.guix/modules"))
(use-modules (gbx-package)
             (guix profiles)
             (gnu packages commencement)
             (gnu packages pkg-config)
             (gnu packages rust)
             (gnu packages version-control))

(packages->manifest
 (cons* rust (list rust "cargo") gcc-toolchain pkg-config git-minimal
        %gbx-window-libraries))
