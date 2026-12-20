# Architecture decision records

gbx uses an architecture decision record (ADR) to capture one significant
decision, why it was made, and what follows from it. The records use a compact
Markdown format based on [Markdown Architectural Decision Records](https://adr.github.io/madr/).

Follow the [repository instructions](../../AGENTS.md) when making architectural
changes. Copy the [template](template.md) to the next available four-digit
number followed by a short kebab-case title, such as
`0002-describe-the-decision.md`. Add it to the index and update its status
here when it changes.

| ADR | Status |
| --- | --- |
| [0001. Record architectural decisions](0001-record-architectural-decisions.md) | Accepted |
| [0002. Reuse build work in the Guix package](0002-reuse-build-work-in-the-guix-package.md) | Superseded by [0003](0003-package-gbx-components-separately.md) |
| [0003. Package gbx components separately](0003-package-gbx-components-separately.md) | Accepted |
| [0004. Review sandbox branches directly](0004-review-sandbox-branches-directly.md) | Accepted |
