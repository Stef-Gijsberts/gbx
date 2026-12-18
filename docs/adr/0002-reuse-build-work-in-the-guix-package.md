# Reuse build work in the Guix package

## Status

Superseded by [0003. Package gbx components separately](0003-package-gbx-components-separately.md).

## Context and Problem Statement

Installing gbx as a system package can put a clean Cargo build on the path
of each Guix system update. The package source includes repository
documentation, so even documentation-only changes can invalidate a build.
Cargo also compiles dependencies in separate profiles for the package's
release binaries and tests.

## Considered Options

- Keep the release and test profiles separate. Tests would keep Cargo's dev
  diagnostics, but each build would compile dependencies in both profiles.
- Build and test with one release profile in Guix. Cargo can reuse compiled
  dependencies and still run the workspace test suite.
- Publish Guix substitutes. This can move builds off users' machines, but
  requires a builder, signing key, and hosting for the supported Guix inputs.

## Decision Outcome

Build and test with one release profile in Guix. Keep release optimization,
disable cross-crate LTO, and raise the code generation unit count from four
to sixteen so Rust can parallelize more of the work. Exclude repository
documentation from the Guix source input so a change confined to those files
can reuse the previous store output.

### Consequences

- The desktop window and statically linked sandbox helper still ship in the
  Guix package. The helper keeps its separate target build for static linking.
- Guix runs the workspace tests with release settings, so debug assertions
  and default integer overflow checks apply only in ordinary dev-profile runs.
- Binaries may be larger or lose some runtime optimization without
  cross-crate LTO. Cargo builds outside the Guix recipe keep their existing
  settings.
- Guix still rebuilds when package inputs change and no matching store
  output or substitute is available.
