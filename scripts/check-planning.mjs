#!/usr/bin/env node
// Canonical zero-dependency planning, specification, documentation, policy, and
// tooling verification gate (`specifications`). Runs on Node 22+ stdlib alone
// with zero npm dependencies.
import { spawn } from 'node:child_process';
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
      'scripts/test-self-improve.mjs',
      'scripts/test-traceability-pilot.mjs',
    ],
  ],
];

function runStep(label, args) {
  return new Promise((resolve) => {
    const child = spawn(process.execPath, args, {
      cwd: root,
      stdio: ['ignore', 'pipe', 'pipe'],
    });
    const stdoutChunks = [];
    const stderrChunks = [];
    let settled = false;
    child.stdout.on('data', (chunk) => stdoutChunks.push(chunk));
    child.stderr.on('data', (chunk) => stderrChunks.push(chunk));
    child.on('error', (error) => {
      if (!settled) {
        settled = true;
        resolve({ label, status: 1, error, stdout: Buffer.alloc(0), stderr: Buffer.alloc(0) });
      }
    });
    child.on('close', (status) => {
      if (!settled) {
        settled = true;
        resolve({
          label,
          status: status ?? 1,
          error: null,
          stdout: Buffer.concat(stdoutChunks),
          stderr: Buffer.concat(stderrChunks),
        });
      }
    });
  });
}

// All five steps are strictly read-only against the repository, so run them in
// parallel and replay buffered output in canonical step order.
const results = await Promise.all(steps.map(([label, args]) => runStep(label, args)));
let failureCode = 0;
for (const result of results) {
  if (result.stdout.length > 0) process.stdout.write(result.stdout);
  if (result.stderr.length > 0) process.stderr.write(result.stderr);
  if (result.error) {
    console.error(`[${result.label}] ${result.error.message}`);
    if (failureCode === 0) failureCode = 1;
  } else if (result.status !== 0 && failureCode === 0) {
    failureCode = result.status;
  }
}
if (failureCode !== 0) {
  process.exit(failureCode);
}
