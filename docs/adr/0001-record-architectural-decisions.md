# Record architectural decisions

## Status

Accepted

## Context and Problem Statement

gbx changes are developed in separate Git branches, often by different coding
agents. Code and commit messages show what changed, but the rationale and
trade-offs behind significant choices can be hard to find when a later change
revisits them. Agents and reviewers need a decision history available in each
checkout.

## Considered Options

- Keep rationale in commit messages and review discussions. This keeps it
  close to individual changes but makes decisions hard to find across branches
  and over time.
- Keep Markdown ADRs in the repository. This gives each decision a stable,
  searchable record that can be reviewed alongside the work it informs.

## Decision Outcome

Keep numbered ADRs in `docs/adr/` using a compact MADR template. Maintain an
index and use the repository's agent instruction files to direct agents to the
log before making changes.

### Consequences

- Agents and reviewers can read the decisions that apply to their checkout
  without relying on a separate service.
- Significant changes require a record and an index update. When a later
  decision supersedes an earlier one, both remain visible in the log.
