# Package gbx components separately

## Status

Accepted. Supersedes [0002. Reuse build work in the Guix package](0002-reuse-build-work-in-the-guix-package.md).

## Context and Problem Statement

The Guix package compiles the desktop window when a change only affects
the CLI, daemon, or browser UI. The statically linked sandbox helper
also imports the core Rust library for a few utilities, pulling in its
dependency graph for the static target.

## Considered Options

- Keep one package with several outputs. This allows separate
  installation, but one derivation still compiles all the components.
- Give each executable its own crate and Guix build. Guix can reuse a
  component's output when only another component's source changes.
- Maintain independent Rust workspaces and lockfiles. This gives
  dependency updates a narrower scope, at the cost of separately
  maintaining versions and lockfiles for each executable.

## Decision Outcome

Keep one development workspace with three crates and a common lockfile.
Build `gbx-core`, `gbx-window`, and `gbx-sandbox` in separate Guix
derivations, each with a filtered source tree and its own vendored
dependency set. The helper and core share a utilities file, and the
window and core share the sidebar action definitions. Each Guix Cargo
build uses the release settings from ADR 0002.

The core depends on the static helper at runtime and runs its
integration tests against that installed binary. The complete `gbx`
package assembles the three binaries and sets the default desktop
window path at launch, so the core build has no desktop dependency.

## Consequences

- Edits confined to the core crate or browser UI can reuse the previous
  window and helper outputs. Edits confined to the window crate can
  reuse the previous core and helper outputs.
- Helper changes can trigger a core rebuild so that the installed CLI
  and its tests use the updated helper. Changes to the shared lockfile
  can invalidate all three component builds.
- `guix package -f guix.scm` still installs the full application.
  `manifest.scm` supplies the tooling for building the Cargo workspace
  from a checkout.
