// Install gbx's workflow in the agent's user-level instructions.
// SPDX-License-Identifier: MIT
'use strict';
const fs = require('node:fs');
const path = require('node:path');
const { randomUUID } = require('node:crypto');

const heading = '## gbx review workflow';
const previous = `${heading}

When you make changes for an issue, always commit them and run git push origin
before you report back. Stage only changes you intend to submit. gbx configures
origin to publish to your sandbox's branches, where gbx picks them up to
merge or review. Push even when the terminal session will stay open.
If the commit or push fails and you cannot fix it, report the failure.
`;

const instructions = `${heading}

When you make changes for an issue, finish the work and run your checks.
Stage only changes you intend to submit and commit them. Run git push origin
once, when your work is complete, before you report back. gbx configures origin
to publish to your sandbox's branches for merging or review.
If the commit or push fails and you cannot fix it, report the failure.
`;

function instructionFile(agent, env) {
  const { HOME: home } = env;
  switch (agent) {
    case 'claude': return path.join(env.CLAUDE_CONFIG_DIR || path.join(home, '.claude'), 'CLAUDE.md');
    case 'codex': {
      const dir = env.CODEX_HOME || path.join(home, '.codex');
      const override = path.join(dir, 'AGENTS.override.md');
      return fs.existsSync(override) ? override : path.join(dir, 'AGENTS.md');
    }
    case 'gemini': return path.join(env.GEMINI_CLI_HOME || home, '.gemini', 'GEMINI.md');
    case 'opencode': return path.join(env.XDG_CONFIG_HOME || path.join(home, '.config'), 'opencode', 'AGENTS.md');
    case 'mistral-vibe': return path.join(env.VIBE_HOME || path.join(home, '.vibe'), 'AGENTS.md');
    default: return null;
  }
}

function install(agent, env) {
  const file = instructionFile(agent, env);
  if (!file) return;
  let existing = '';
  try { existing = fs.readFileSync(file, 'utf8'); } catch (err) {
    if (err.code !== 'ENOENT') throw err;
  }
  let updated = existing;
  if (existing.includes(previous)) {
    updated = existing.replace(previous, instructions);
  } else if (!existing.split(/\r?\n/).includes(heading)) {
    updated = existing ? `${instructions}\n${existing}` : instructions;
  }
  if (updated === existing) return;
  fs.mkdirSync(path.dirname(file), { recursive: true });
  const tmp = `${file}.${randomUUID()}`;
  fs.writeFileSync(tmp, updated, { mode: 0o600, flag: 'wx' });
  try {
    fs.renameSync(tmp, file);
  } finally {
    fs.rmSync(tmp, { force: true });
  }
}

install(process.argv[2], process.env);
