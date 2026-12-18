# gbx agent instructions

## Architecture decision records

These instructions apply to every agent working on the gbx repository.

- Before planning a change, check the [decision log](docs/adr/README.md) and
  read the accepted records relevant to the work.
- Add an ADR for each new or changed architectural decision. Examples include
  changes to sandbox isolation, trust boundaries, persistent data formats,
  component responsibilities, public interfaces, or build and distribution
  strategy. Routine fixes and documentation edits need an ADR only if they
  change an architectural decision.
- Use the [ADR template](docs/adr/template.md) and add the record to the index.
  Capture the context, viable options, rationale, and consequences. Mark open
  decisions as Proposed and settled decisions as Accepted. Include the ADR and
  index update in the same branch as any implementation.
- When replacing an accepted decision, add a new ADR and mark the earlier
  record as Superseded, linking the two records and updating the index. Keep
  the earlier rationale for historical reference.
- Link any added or superseded ADRs in the change summary for review.
