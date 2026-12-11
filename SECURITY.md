# Security

gbx exists to contain coding agents, so a way out of a sandbox is a serious bug.

**Reporting.** Please report vulnerabilities privately, through GitHub's
["Report a vulnerability"](https://github.com/Stef-Gijsberts/gbx/security/advisories/new)
on this repository, not in a public issue. Include what you did and what the
agent could reach that it shouldn't have.

**In scope:** an agent reaching the host, the LAN, other sandboxes or the UI;
reading a stored secret, or one reaching a host it doesn't belong to; writing
outside its clone and home; changing anything in your repository but its own
`gbx/NAME/*` branches, or seeing other sandboxes' branches; typing into your
terminal; making the host run code (through git, manifests, the proxy or the
UI); another website or local page driving the UI; and gbx actions missing from
the UI's Activity tabs.

**Out of scope:** kernel and container-runtime bugs, and code you run after
merging an agent's branch.

gbx is maintained by one person; expect a reply within a few days, not hours.
