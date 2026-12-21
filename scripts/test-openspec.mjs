import assert from 'node:assert/strict';
import { mkdtemp, mkdir, rm, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { listChanges, statusChanges, validateAll } from './openspec.mjs';

async function fixture(t, files) {
  const root = await mkdtemp(path.join(os.tmpdir(), 'mneme-openspec-'));
  t.after(() => rm(root, { recursive: true, force: true }));
  for (const [relative, content] of Object.entries(files)) {
    const fullPath = path.join(root, relative);
    await mkdir(path.dirname(fullPath), { recursive: true });
    await writeFile(fullPath, content);
  }
  return root;
}

const VALID_SPEC = [
  '# example Specification',
  '',
  '## Purpose',
  'Verify zero-dependency OpenSpec validation rules.',
  '',
  '## Requirements',
  '',
  '### Requirement: Deterministic validation',
  'The validator SHALL verify requirement text and scenarios.',
  '',
  '#### Scenario: Valid spec passes',
  '- **WHEN** validation runs on a well-formed spec',
  '- **THEN** it reports zero errors',
  '',
].join('\n');

const VALID_CHANGE_FILES = {
  'openspec/specs/example/spec.md': VALID_SPEC,
  'openspec/changes/add-feature/.openspec.yaml': 'schema: spec-driven\ncreated: 2026-12-21\n',
  'openspec/changes/add-feature/proposal.md': '# Proposal\n',
  'openspec/changes/add-feature/design.md': '# Design\n',
  'openspec/changes/add-feature/tasks.md': '# Tasks\n- [x] 1.1 First task\n- [ ] 1.2 Second task\n',
  'openspec/changes/add-feature/specs/example/spec.md': [
    '## ADDED Requirements',
    '',
    '### Requirement: New capability',
    'The system MUST support the new capability.',
    '',
    '#### Scenario: New capability works',
    '- **WHEN** a user invokes the capability',
    '- **THEN** it succeeds cleanly',
    '',
  ].join('\n'),
};

test('valid baseline spec and active change pass strict validation, list, and status', async (t) => {
  const root = await fixture(t, VALID_CHANGE_FILES);
  const report = await validateAll({ root, strict: true });
  assert.equal(report.failed, 0, JSON.stringify(report.results, null, 2));
  assert.equal(report.passed, 2);

  const listed = await listChanges({ root });
  assert.equal(listed.changes.length, 1);
  assert.equal(listed.changes[0].name, 'add-feature');
  assert.equal(listed.changes[0].completedTasks, 1);
  assert.equal(listed.changes[0].totalTasks, 2);
  assert.equal(listed.changes[0].status, 'in-progress');

  const status = await statusChanges({ root });
  assert.equal(status.length, 1);
  assert.equal(status[0].completed, 4);
});

test('strict validation rejects missing SHALL/MUST, missing scenarios, and cross-section conflicts', async (t) => {
  const root = await fixture(t, {
    ...VALID_CHANGE_FILES,
    'openspec/specs/bad/spec.md': [
      '# bad Specification',
      '',
      '## Purpose',
      'TBD',
      '',
      '## Requirements',
      '',
      '### Requirement: Weak wording',
      'The system might do something.',
      '',
    ].join('\n'),
    'openspec/changes/add-feature/specs/example/spec.md': [
      '## ADDED Requirements',
      '',
      '### Requirement: Conflict item',
      'The system SHALL add this item.',
      '',
      '#### Scenario: Added works',
      '- **WHEN** added',
      '- **THEN** present',
      '',
      '## REMOVED Requirements',
      '- Conflict item',
      '',
    ].join('\n'),
  });

  const report = await validateAll({ root, strict: true });
  assert.equal(report.failed, 2);
  const messages = report.results.flatMap((entry) => entry.issues.map((issue) => issue.message)).join('\n');
  assert.match(messages, /SHALL or MUST/);
  assert.match(messages, /at least one #### Scenario/);
  assert.match(messages, /both ADDED and REMOVED/);
});

test('strict validation rejects MODIFIED scenario loss against the baseline spec', async (t) => {
  const root = await fixture(t, {
    ...VALID_CHANGE_FILES,
    'openspec/changes/add-feature/specs/example/spec.md': [
      '## MODIFIED Requirements',
      '',
      '### Requirement: Deterministic validation',
      'The validator SHALL verify requirement text and scenarios.',
      '',
      '#### Scenario: Different scenario name',
      '- **WHEN** validation runs',
      '- **THEN** baseline scenario was dropped',
      '',
    ].join('\n'),
  });

  const report = await validateAll({ root, strict: true });
  assert.equal(report.failed, 1);
  const messages = report.results.flatMap((entry) => entry.issues.map((issue) => issue.message)).join('\n');
  assert.match(messages, /drops baseline scenario "Valid spec passes"/);
});
