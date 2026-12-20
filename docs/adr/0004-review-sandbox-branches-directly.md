# Review sandbox branches directly

## Status

Accepted

## Context and Problem Statement

Users can already launch a sandbox, work in a terminal and review published
branches. The issue queue adds a second way to start agents and can merge
work and stop sandboxes without a review action.

## Considered Options

- Hide the queue controls. This preserves API compatibility but leaves saved
  jobs and automatic merges active in the background.
- Remove scheduling and issue delivery. Clients must launch sandboxes and
  explicitly select branches to merge.

## Decision Outcome

Use a single workflow for all sandboxes, including those created by older
versions. Launch agents directly and review published branches and optional
artifacts in the sandbox. Serialize explicit branch merges in the daemon to
avoid concurrent writes to the project worktree.

### Consequences

- Publishing never requests a merge. Merging leaves running sessions open.
- The backlog, issue defaults, accept and send-back endpoints are removed.
  Project environment preferences remain available.
- Existing backlog and queue settings files stay on disk and are ignored.
  Legacy sandbox metadata can round-trip as extra fields without triggering
  any action.
