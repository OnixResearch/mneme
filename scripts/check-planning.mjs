#!/usr/bin/env node
// Canonical zero-dependency planning, specification, documentation, policy, and
// tooling verification gate (`specifications`). Runs on Node 22+ stdlib alone
// with zero npm dependencies.
import { spawnSync } from 'node:child_process';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

const steps = [
  ['spec:validate', ['scripts/openspec.mjs', 'validate', '--all', '--strict', '--no-interactive']],
  ['check:docs', ['scripts/check-docs.mjs']],
  ['check:status-docs', ['scripts/sync-status-docs.mjs', '--check']],
  ['check:policy', ['scripts/check-repo-policy.mjs']],
  [
    'check:tooling',
    [
      '--test',
      'scripts/test-openspec.mjs',
      'scripts/test-check-docs.mjs',
      'scripts/test-repo-policy.mjs',
      'scripts/test-loop-state.mjs',
      'scripts/test-core-dependency.mjs',
      'scripts/test-candidate-gates.mjs',
      'scripts/test-campaign-workflow.mjs',
    ],
  ],
];

for (const [label, args] of steps) {
  const result = spawnSync(process.execPath, args, {
    cwd: root,
    stdio: 'inherit',
  });
  if (result.error) {
    console.error(`[${label}] ${result.error.message}`);
    process.exit(1);
  }
  if (result.status !== 0) {
    process.exit(result.status ?? 1);
  }
}
