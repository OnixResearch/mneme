import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtemp, rm } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { compareSelfBenchResults, readStaticDebtSnapshot } from './self-bench.mjs';
import { kilnUnitForFile, selectSelfImprovementTarget } from './propose-self-improve.mjs';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

test('compareSelfBenchResults catches latency regressions and suppression ceiling increases', () => {
  const baseline = {
    arms: [
      { name: 'workspace-status', outcome: 'verified', elapsed_ms: 200, slo_ms: 1500 },
      { name: 'playbook-list', outcome: 'verified', elapsed_ms: 20, slo_ms: 500 },
    ],
    debt: { bug_class_suppression_ceiling: 0 },
  };
  const ok = compareSelfBenchResults(baseline, {
    arms: [
      { name: 'workspace-status', outcome: 'verified', elapsed_ms: 210, slo_ms: 1500 },
      { name: 'playbook-list', outcome: 'verified', elapsed_ms: 18, slo_ms: 500 },
    ],
    debt: { bug_class_suppression_ceiling: 0 },
  });
  assert.equal(ok.passed, true);

  const regressed = compareSelfBenchResults(baseline, {
    arms: [
      { name: 'workspace-status', outcome: 'verified', elapsed_ms: 600, slo_ms: 1500 },
      { name: 'playbook-list', outcome: 'falsified', elapsed_ms: 900, slo_ms: 500, reason: 'exceeded SLO' },
    ],
    debt: { bug_class_suppression_ceiling: 1 },
  });
  assert.equal(regressed.passed, false);
  assert.equal(regressed.regressions.length, 3);
});

test('selectSelfImprovementTarget prioritizes SLO regressions, skips active no-go blockers, and stays non-promoting', () => {
  const debt = {
    low_count_lints: [
      { lint: 'module_file_count', count: 3, disabled: true, files: ['crates/mneme-cli/src/branches.rs'] },
      { lint: 'underscore_in_module_filename', count: 12, disabled: false, files: ['crates/mneme-desktop/src/shell/desktop/views/graph_pane.rs'] },
    ],
    top_monoliths: [
      { file: 'crates/mneme-cli/src/implementationcmd/verify.rs', ceiling: 3356 },
    ],
  };

  const sloFirst = selectSelfImprovementTarget({
    benchResults: {
      arms: [{ name: 'workspace-status', outcome: 'falsified', elapsed_ms: 2500, slo_ms: 1500, reason: 'latency exceeded' }],
    },
    debt,
  });
  assert.equal(sloFirst.status, 'proposed');
  assert.equal(sloFirst.epistemic_layer, 'proposed');
  assert.equal(sloFirst.grants_acceptance, false);
  assert.equal(sloFirst.selected.id, 'slo-regression:workspace-status');

  const blockedFirst = selectSelfImprovementTarget({
    debt,
    blockedTargetIds: ['octet-burndown:module_file_count'],
  });
  assert.equal(blockedFirst.selected.id, 'octet-burndown:underscore_in_module_filename');
  assert.deepEqual(blockedFirst.blocked_target_ids, ['octet-burndown:module_file_count']);

  assert.equal(kilnUnitForFile('crates/mneme-cli/src/implementationcmd/verify.rs'), 'crates/mneme-cli/src/implementationcmd*');
  assert.equal(kilnUnitForFile('crates/mneme-notes/src/lib.rs'), 'crates/mneme-notes');
});

test('readStaticDebtSnapshot reads live repository debt cleanly', () => {
  const debt = readStaticDebtSnapshot(ROOT);
  assert.ok(debt.deny_lint_count >= 52, `expected >= 52 deny lints, got ${debt.deny_lint_count}`);
  assert.equal(debt.bug_class_suppression_ceiling, 0);
  assert.ok(debt.low_count_lints.length > 0);
  assert.ok(debt.top_monoliths.length > 0);
});

test('workflows/mneme-self-improve.ncl imports and validates cleanly with real lattice', async (t) => {
  const probe = spawnSync('lattice', ['--version'], { encoding: 'utf8' });
  if (probe.error || probe.status !== 0) {
    t.skip('lattice binary not available on PATH');
    return;
  }
  const tmp = await mkdtemp(path.join(os.tmpdir(), 'mneme-self-improve-'));
  t.after(() => rm(tmp, { recursive: true, force: true }));
  const dataDir = path.join(tmp, 'data');

  const imported = spawnSync('lattice', ['import', '--data-dir', dataDir, 'workflows/mneme-self-improve.ncl'], {
    cwd: ROOT,
    encoding: 'utf8',
  });
  assert.equal(imported.status, 0, `${imported.stdout}\n${imported.stderr}`);

  const shown = spawnSync('lattice', ['workflow', 'show', '--data-dir', dataDir, 'mneme-self-improve'], {
    cwd: ROOT,
    encoding: 'utf8',
  });
  assert.equal(shown.status, 0, `${shown.stdout}\n${shown.stderr}`);
  assert.match(shown.stdout, /self_observe/);
  assert.match(shown.stdout, /ratify_and_ratchet/);
  assert.match(shown.stdout, /record_no_go_blocker/);
});
