// lib/issues.js -- what an issue asks of its agent, by how you want to review it.
// SPDX-License-Identifier: MIT
//
// An issue is a backlog item you write once; an agent picks it up in a sandbox.
// Its delivery says how the result reaches you:
//   merge     gbx merges it on push
//   artifact  you look at an artifact the agent presents, then merge or send back
//   code      the artifact, and you read the code too
'use strict';

const DELIVERIES = ['merge', 'artifact', 'code'];
const normalize = (d) => (d === 'review' ? 'code' : DELIVERIES.includes(d) ? d : 'code');

const ARTIFACT = `When the work is done, present the result so I can judge it without reading the
diff: write a self-contained page to ~/artifact/index.html. Show what you made
(run it and include screenshots or output, or build a small demo page) rather
than describing it. Other files next to it are fine, with relative paths. It is
shown in a frame without network access, so inline or bundle everything. Replace
the artifact when you change your work.`;

// The prompt the agent gets for TEXT.
function prompt(text, delivery) {
  if (normalize(delivery) === 'merge') return text;
  return `${text}\n\n${ARTIFACT}`;
}

// Feedback to an agent that already worked on an issue.
function feedback(text, delivery) {
  return normalize(delivery) === 'merge' ? text : `${text}\n\nUpdate the artifact in ~/artifact when you are done.`;
}

module.exports = { DELIVERIES, normalize, prompt, feedback };
