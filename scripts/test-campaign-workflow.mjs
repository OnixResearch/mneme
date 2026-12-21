import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { cp, mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { executableInPath } from './gate-process.mjs';
import { exportReadySlices, exportSlice, SLICE_SCHEMA } from './openspec-slice.mjs';
import { BEGIN_MARKER, checkStatusDocs, END_MARKER, writeStatusDocs } from './sync-status-docs.mjs';
import {
  aggregateMergedReceipts,
  PROFILE_SCHEMA,
  runVerificationProfile,
} from './verify-profile.mjs';

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const sliceScript = fileURLToPath(new URL('./openspec-slice.mjs', import.meta.url));
const verifyScript = fileURLToPath(new URL('./verify-profile.mjs', import.meta.url));

function findLatticeBinary() {
  if (executableInPath('lattice')) return 'lattice';
  const localBin = path.join(os.homedir(), '.local', 'bin', 'lattice');
  if (executableInPath('lattice', path.dirname(localBin))) return localBin;
  return null;
}

async function copyPinFixtures(targetRoot) {
  await mkdir(path.join(targetRoot, 'crates/mneme-android'), { recursive: true });
  for (const rel of [
    'Cargo.toml',
    'Cargo.lock',
    'crates/mneme-android/Cargo.lock',
    'flake.nix',
    'flake.lock',
  ]) {
    await cp(path.join(repoRoot, rel), path.join(targetRoot, rel));
  }
}

test('openspec-slice exports deterministic ready, blocked, archived, and cairn slices', async () => {
  const readyA = await exportSlice('add-handwriting-pages', { root: repoRoot });
  const readyB = await exportSlice('add-handwriting-pages', { root: repoRoot });
  assert.deepEqual(readyA, readyB);
  assert.equal(readyA.schema, SLICE_SCHEMA);
  assert.equal(readyA.change_id, 'add-handwriting-pages');
  assert.equal(readyA.status, 'in_progress');
  assert.equal(readyA.readiness, 'ready');
  assert.deepEqual(readyA.blocking_dependencies, []);
  assert.match(readyA.slice_digest, /^[a-f0-9]{64}$/);
  assert.match(readyA.core_pin_rev, /^[a-f0-9]{40}$/);
  assert.ok(readyA.artifact_paths.includes('openspec/changes/add-handwriting-pages/tasks.md'));
  assert.deepEqual(readyA.artifact_paths, [...readyA.artifact_paths].sort());

  const blocked = await exportSlice('add-native-ink', { root: repoRoot });
  assert.equal(blocked.readiness, 'blocked');
  assert.deepEqual(blocked.blocking_dependencies, ['add-handwriting-pages']);

  const archived = await exportSlice('add-preserves-record-model', { root: repoRoot });
  assert.equal(archived.readiness, 'archived');
  assert.equal(archived.status, 'implemented');
  assert.deepEqual(archived.blocking_dependencies, []);
  assert.ok(archived.artifact_paths.includes('openspec/specs/typed-records/spec.md'));

  const cairn = await exportSlice('add-aspen-distributed-backend', { root: repoRoot });
  assert.equal(cairn.source_kind, 'cairn');
  assert.equal(cairn.readiness, 'ready');
  assert.deepEqual(cairn.dependencies, []);
  assert.deepEqual(cairn.blocking_dependencies, []);
  assert.ok(cairn.artifact_paths.includes('.cairn/changes/add-aspen-distributed-backend/proposal.md'));

  // Active Cairn changes with unsatisfied `metadata.json` `depends_on` edges are blocked.
  const blockedCairn = await exportSlice('add-molten-system-extension-host', { root: repoRoot });
  assert.equal(blockedCairn.source_kind, 'cairn');
  assert.equal(blockedCairn.readiness, 'blocked');
  assert.deepEqual(blockedCairn.dependencies, [
    'add-aspen-distributed-backend',
    'add-columnar-interned-datalog',
    'add-persistent-hybrid-recall',
    'close-scaling-gate-and-fleet-dogfooding',
  ]);
  assert.deepEqual(blockedCairn.blocking_dependencies, blockedCairn.dependencies);

  const blockedExtraction = await exportSlice('add-constrained-model-extraction', { root: repoRoot });
  assert.equal(blockedExtraction.source_kind, 'cairn');
  assert.equal(blockedExtraction.readiness, 'blocked');
  assert.deepEqual(blockedExtraction.dependencies, ['add-persistent-hybrid-recall']);
  assert.deepEqual(blockedExtraction.blocking_dependencies, ['add-persistent-hybrid-recall']);

  const allReady = await exportReadySlices({ root: repoRoot });
  assert.equal(allReady.schema, SLICE_SCHEMA);
  assert.equal(allReady.readiness, 'ready');
  assert.equal(allReady.ready_count, allReady.slices.length);
  const readyIds = allReady.slices.map((s) => s.change_id);
  assert.ok(readyIds.includes('add-handwriting-pages'));
  assert.ok(readyIds.includes('add-live-dictation'));
  assert.ok(readyIds.includes('add-aspen-distributed-backend'));
  assert.ok(readyIds.includes('close-scaling-gate-and-fleet-dogfooding'));
  assert.ok(!readyIds.includes('add-native-ink'));
  assert.ok(!readyIds.includes('add-molten-system-extension-host'));
  assert.ok(!readyIds.includes('add-constrained-model-extraction'));
  assert.ok(!readyIds.includes('streamline-workspace-architecture-and-specs'));
  assert.deepEqual(readyIds, [...readyIds].sort());
});

test('openspec-slice parses Cairn metadata.json dependencies, archives, cycles, and malformed metadata', async () => {
  const temp = await mkdtemp(path.join(os.tmpdir(), 'mneme-cairn-slice-test-'));
  try {
    await copyPinFixtures(temp);
    await mkdir(path.join(temp, 'docs'), { recursive: true });
    await writeFile(path.join(temp, 'docs/plan.json'), JSON.stringify({
      formatVersion: 1,
      state: 'active',
      changes: [],
    }));
    await mkdir(path.join(temp, '.cairn/archive/2026-12-01-base-change'), { recursive: true });
    await writeFile(path.join(temp, '.cairn/archive/2026-12-01-base-change/proposal.md'), '# Base\n');
    await mkdir(path.join(temp, '.cairn/changes/mid-change'), { recursive: true });
    await writeFile(path.join(temp, '.cairn/changes/mid-change/proposal.md'), '# Mid\n');
    await writeFile(
      path.join(temp, '.cairn/changes/mid-change/metadata.json'),
      JSON.stringify({ depends_on: ['base-change'] }),
    );
    await mkdir(path.join(temp, '.cairn/changes/top-change'), { recursive: true });
    await writeFile(path.join(temp, '.cairn/changes/top-change/proposal.md'), '# Top\n');
    await writeFile(
      path.join(temp, '.cairn/changes/top-change/metadata.json'),
      JSON.stringify({ depends_on: ['mid-change', 'base-change'] }),
    );

    // Archived dependency satisfies readiness; active dependency blocks readiness.
    const mid = await exportSlice('mid-change', { root: temp });
    assert.equal(mid.readiness, 'ready');
    assert.deepEqual(mid.dependencies, ['base-change']);
    assert.deepEqual(mid.blocking_dependencies, []);

    const top = await exportSlice('top-change', { root: temp });
    assert.equal(top.readiness, 'blocked');
    assert.deepEqual(top.dependencies, ['base-change', 'mid-change']);
    assert.deepEqual(top.blocking_dependencies, ['mid-change']);

    const ready = await exportReadySlices({ root: temp });
    assert.deepEqual(ready.slices.map((s) => s.change_id), ['mid-change']);

    // Cyclic Cairn dependencies fail closed.
    await writeFile(
      path.join(temp, '.cairn/changes/mid-change/metadata.json'),
      JSON.stringify({ depends_on: ['top-change'] }),
    );
    const cyclic = spawnSync(process.execPath, [sliceScript, '--root', temp, '--all-ready'], {
      encoding: 'utf8',
    });
    assert.notEqual(cyclic.status, 0);
    assert.match(cyclic.stderr, /dependency cycle/);

    // Unknown Cairn dependency fails closed.
    await writeFile(
      path.join(temp, '.cairn/changes/mid-change/metadata.json'),
      JSON.stringify({ depends_on: ['nonexistent-change'] }),
    );
    const missingDep = spawnSync(process.execPath, [sliceScript, '--root', temp, '--all-ready'], {
      encoding: 'utf8',
    });
    assert.notEqual(missingDep.status, 0);
    assert.match(missingDep.stderr, /unknown change "nonexistent-change"/);

    // Malformed Cairn metadata.json fails closed.
    await writeFile(
      path.join(temp, '.cairn/changes/mid-change/metadata.json'),
      '{invalid-json',
    );
    const badMeta = spawnSync(process.execPath, [sliceScript, '--root', temp, '--all-ready'], {
      encoding: 'utf8',
    });
    assert.notEqual(badMeta.status, 0);
    assert.match(badMeta.stderr, /malformed \.cairn\/changes\/mid-change\/metadata\.json/);
  } finally {
    await rm(temp, { recursive: true, force: true });
  }
});

test('sync-status-docs validates README.md status block and rejects drift or stale 10k claims', async () => {
  const live = await checkStatusDocs({ root: repoRoot });
  assert.equal(live.ok, true, live.errors.join('\n'));

  const temp = await mkdtemp(path.join(os.tmpdir(), 'mneme-status-sync-test-'));
  try {
    await copyPinFixtures(temp);
    await mkdir(path.join(temp, 'docs'), { recursive: true });
    await cp(path.join(repoRoot, 'docs/plan.json'), path.join(temp, 'docs/plan.json'));
    await cp(path.join(repoRoot, 'docs/benchmarks.md'), path.join(temp, 'docs/benchmarks.md'));
    await cp(path.join(repoRoot, 'README.md'), path.join(temp, 'README.md'));

    assert.equal((await checkStatusDocs({ root: temp })).ok, true);

    // Drift inside generated block fails closed.
    const readmePath = path.join(temp, 'README.md');
    const original = await readFile(readmePath, 'utf8');
    await writeFile(readmePath, original.replace('1.5 GiB', '9.9 GiB'), 'utf8');
    const drifted = await checkStatusDocs({ root: temp });
    assert.equal(drifted.ok, false);
    assert.match(drifted.errors.join('\n'), /drifted/);

    // `--write` repairs drift.
    await writeStatusDocs({ root: temp });
    assert.equal((await checkStatusDocs({ root: temp })).ok, true);

    // Reintroducing stale pre-Wave-17 10k prose fails closed even if generated block matches.
    await writeFile(
      readmePath,
      `${original}\nAt 10,000 notes a note switch takes about half a second and a save about 1.4 seconds.\n`,
      'utf8',
    );
    const stale = await checkStatusDocs({ root: temp });
    assert.equal(stale.ok, false);
    assert.match(stale.errors.join('\n'), /stale 10k/);

    // Missing markers fail closed.
    await writeFile(readmePath, original.replace(BEGIN_MARKER, '').replace(END_MARKER, ''), 'utf8');
    const missingMarkers = await checkStatusDocs({ root: temp });
    assert.equal(missingMarkers.ok, false);
    assert.match(missingMarkers.errors.join('\n'), /missing/);
  } finally {
    await rm(temp, { recursive: true, force: true });
  }
});

test('openspec-slice digest changes when an artifact changes and fails closed on invalid plans', async () => {
  const temp = await mkdtemp(path.join(os.tmpdir(), 'mneme-slice-test-'));
  try {
    await copyPinFixtures(temp);
    await mkdir(path.join(temp, 'docs'), { recursive: true });
    await mkdir(path.join(temp, 'openspec/changes/alpha'), { recursive: true });
    await writeFile(path.join(temp, 'docs/plan.json'), JSON.stringify({
      formatVersion: 1,
      state: 'active',
      changes: [
        { id: 'alpha', capability: 'alpha-cap', phase: 1, dependencies: [], status: 'in_progress' },
      ],
    }));
    const taskFile = path.join(temp, 'openspec/changes/alpha/tasks.md');
    await writeFile(taskFile, '- [ ] 1.1 initial\n');

    const before = await exportSlice('alpha', { root: temp });
    await writeFile(taskFile, '- [x] 1.1 modified\n');
    const after = await exportSlice('alpha', { root: temp });
    assert.notEqual(before.slice_digest, after.slice_digest);

    // Unknown change fails closed via CLI.
    const unknown = spawnSync(process.execPath, [sliceScript, '--root', temp, '--change', 'does-not-exist'], {
      encoding: 'utf8',
    });
    assert.notEqual(unknown.status, 0);
    assert.match(unknown.stderr, /unknown change/);

    // Cyclic dependency plan fails closed.
    await writeFile(path.join(temp, 'docs/plan.json'), JSON.stringify({
      formatVersion: 1,
      state: 'active',
      changes: [
        { id: 'alpha', capability: 'alpha-cap', phase: 1, dependencies: ['beta'], status: 'in_progress' },
        { id: 'beta', capability: 'beta-cap', phase: 1, dependencies: ['alpha'], status: 'in_progress' },
      ],
    }));
    const cyclic = spawnSync(process.execPath, [sliceScript, '--root', temp, '--all-ready'], {
      encoding: 'utf8',
    });
    assert.notEqual(cyclic.status, 0);
    assert.match(cyclic.stderr, /dependency cycle/);

    // Malformed JSON plan fails closed.
    await writeFile(path.join(temp, 'docs/plan.json'), '{not-valid-json');
    const malformed = spawnSync(process.execPath, [sliceScript, '--root', temp, '--all-ready'], {
      encoding: 'utf8',
    });
    assert.notEqual(malformed.status, 0);
    assert.match(malformed.stderr, /malformed docs\/plan\.json/);
  } finally {
    await rm(temp, { recursive: true, force: true });
  }
});

test('verify-profile emits versioned dry-run receipts and writes --output files', async () => {
  const temp = await mkdtemp(path.join(os.tmpdir(), 'mneme-profile-dry-'));
  try {
    for (const profile of ['rust', 'nix', 'rats', 'all']) {
      const outputPath = path.join(temp, `${profile}.json`);
      const res = spawnSync(
        process.execPath,
        [verifyScript, '--profile', profile, '--dry-run', '--output', outputPath],
        { encoding: 'utf8', cwd: repoRoot },
      );
      assert.equal(res.status, 0, res.stderr);
      const receipt = JSON.parse(res.stdout);
      const written = JSON.parse(await readFile(outputPath, 'utf8'));
      assert.deepEqual(receipt, written);
      assert.equal(receipt.schema, PROFILE_SCHEMA);
      assert.equal(receipt.profile, profile);
      assert.equal(receipt.dry_run, true);
      assert.equal(receipt.verdict, 'dry_run');
      assert.equal(receipt.accepted, false);
      assert.equal(receipt.authority, 'local-observation-only');
      assert.match(receipt.core_pin_rev, /^[a-f0-9]{40}$/);
      assert.match(receipt.profile_identity, /^sha256:[a-f0-9]{64}$/);
      assert.ok(receipt.checks.length >= 2);
      for (const check of receipt.checks) {
        assert.ok(Array.isArray(check.argv) && check.argv.length > 0);
        assert.equal(check.required, true);
        assert.equal(check.status, 'planned');
      }
      if (profile === 'rust' || profile === 'all') {
        const octetGate = receipt.checks.find((check) => check.id === 'octet-gate');
        assert.ok(octetGate, 'expected octet-gate check in rust profile');
        assert.ok(octetGate.argv.includes('--cache'), 'octet-gate must enable --cache');
      }
    }

    const unknownProfile = spawnSync(process.execPath, [verifyScript, '--profile', 'bogus'], {
      encoding: 'utf8',
      cwd: repoRoot,
    });
    assert.notEqual(unknownProfile.status, 0);
    assert.match(unknownProfile.stderr, /unknown profile/);
  } finally {
    await rm(temp, { recursive: true, force: true });
  }
});

test('verify-profile enforces fail-closed execution and never skips required checks', async () => {
  const corePinRev = 'a'.repeat(40);
  const passing = await runVerificationProfile('rust', {
    root: repoRoot,
    corePinRev,
    customDefinitions: {
      rust: [
        { id: 'step-1', argv: [process.execPath, '-e', 'process.exit(0)'], required: true },
        { id: 'step-2', argv: [process.execPath, '-e', 'process.exit(0)'], required: true },
      ],
    },
  });
  assert.equal(passing.verdict, 'pass');
  assert.equal(passing.exit_status, 0);
  assert.deepEqual(passing.failed_checks, []);
  assert.equal(passing.checks.length, 2);
  assert.ok(passing.elapsed_ms >= 0);

  // First check fails with 101; second check MUST still run (no silent skip).
  const failing = await runVerificationProfile('rust', {
    root: repoRoot,
    corePinRev,
    customDefinitions: {
      rust: [
        { id: 'fail-step', argv: [process.execPath, '-e', 'process.exit(101)'], required: true },
        { id: 'unavailable-step', argv: [process.execPath, '-e', 'process.exit(77)'], required: true },
        { id: 'pass-step', argv: [process.execPath, '-e', 'process.exit(0)'], required: true },
      ],
    },
  });
  assert.equal(failing.verdict, 'fail');
  assert.equal(failing.exit_status, 101);
  assert.deepEqual(failing.failed_checks, ['fail-step', 'unavailable-step']);
  assert.equal(failing.checks.length, 3);
  assert.equal(failing.checks[0].status, 'fail');
  assert.equal(failing.checks[1].status, 'unavailable');
  assert.equal(failing.checks[2].status, 'pass');

  // Unavailable alone (exit 77) must fail closed, never silently pass.
  const unavailableOnly = await runVerificationProfile('rats', {
    root: repoRoot,
    corePinRev,
    customDefinitions: {
      rats: [
        { id: 'native-ui', argv: [process.execPath, '-e', 'process.exit(77)'], required: true },
      ],
    },
  });
  assert.equal(unavailableOnly.verdict, 'fail');
  assert.equal(unavailableOnly.exit_status, 77);
  assert.deepEqual(unavailableOnly.failed_checks, ['native-ui']);
});

test('verify-profile aggregateMergedReceipts is fail-closed across profiles, pins, and dry-runs', () => {
  const pin = 'b'.repeat(40);
  const makeReceipt = (profile, overrides = {}) => ({
    accepted: false,
    authority: 'local-observation-only',
    checks: [{ id: `${profile}-check`, argv: ['true'], exit_status: 0, elapsed_ms: 1, required: true, signal: null, status: 'pass', error: null }],
    core_pin_rev: pin,
    dry_run: false,
    elapsed_ms: 1,
    exit_status: 0,
    failed_checks: [],
    profile,
    profile_identity: `sha256:${'0'.repeat(64)}`,
    schema: PROFILE_SCHEMA,
    verdict: 'pass',
    ...overrides,
  });

  const mergedPass = [
    { label: 'rust', sequence: 0, value: JSON.stringify(makeReceipt('rust')) },
    { label: 'nix', sequence: 1, value: JSON.stringify(makeReceipt('nix')) },
    { label: 'rats', sequence: 2, value: JSON.stringify(makeReceipt('rats')) },
  ];
  assert.equal(aggregateMergedReceipts(mergedPass).token, 'PASS');

  // Missing rats profile fails closed.
  assert.equal(aggregateMergedReceipts(mergedPass.slice(0, 2)).token, 'FAIL');

  // Failing verdict fails closed.
  const mergedOneFail = [
    mergedPass[0],
    mergedPass[1],
    { label: 'rats', sequence: 2, value: JSON.stringify(makeReceipt('rats', { verdict: 'fail', exit_status: 1, failed_checks: ['rats-check'] })) },
  ];
  assert.equal(aggregateMergedReceipts(mergedOneFail).token, 'FAIL');

  // Core pin drift across profiles fails closed.
  const mergedDrifted = [
    mergedPass[0],
    mergedPass[1],
    { label: 'rats', sequence: 2, value: JSON.stringify(makeReceipt('rats', { core_pin_rev: 'c'.repeat(40) })) },
  ];
  assert.equal(aggregateMergedReceipts(mergedDrifted).token, 'FAIL');

  // Dry-run receipts are rejected unless allowDryRun is explicitly set.
  const mergedDry = ['rust', 'nix', 'rats'].map((profile, sequence) => ({
    label: profile,
    sequence,
    value: JSON.stringify(makeReceipt(profile, { dry_run: true, verdict: 'dry_run' })),
  }));
  assert.equal(aggregateMergedReceipts(mergedDry).token, 'FAIL');
  assert.equal(aggregateMergedReceipts(mergedDry, { allowDryRun: true }).token, 'PASS');

  // Malformed payload fails closed.
  assert.equal(aggregateMergedReceipts('not-json').token, 'FAIL');
});

test('workflows/campaign-policy.ncl and workflows/mneme-campaign.ncl validate with real lattice', async () => {
  const policyText = await readFile(path.join(repoRoot, 'workflows/campaign-policy.ncl'), 'utf8');
  const dagText = await readFile(path.join(repoRoot, 'workflows/mneme-campaign.ncl'), 'utf8');
  assert.match(policyText, /mneme\.campaign-policy\.v1/);
  assert.match(policyText, /required_profiles\s*=\s*\["rust",\s*"nix",\s*"rats"\]/);
  assert.match(policyText, /max_findings\s*=\s*0/);
  assert.match(dagText, /import\s+"campaign-policy\.ncl"/);
  assert.match(dagText, /label\s*=\s*"merge_profiles"/);
  assert.match(dagText, /label\s*=\s*"slice_ready_gate"/);
  assert.match(dagText, /label\s*=\s*"verdict_gate"/);

  const lattice = findLatticeBinary();
  if (!lattice) {
    // CI hosts without Lattice installed still verify structural policy/DAG presence above.
    return;
  }

  const temp = await mkdtemp(path.join(os.tmpdir(), 'mneme-lattice-validate-'));
  try {
    const dataDir = path.join(temp, 'data');
    const imp = spawnSync(
      lattice,
      ['import', '--data-dir', dataDir, path.join(repoRoot, 'workflows/mneme-campaign.ncl')],
      { encoding: 'utf8', cwd: repoRoot },
    );
    assert.equal(imp.status, 0, `lattice import failed: ${imp.stderr}\n${imp.stdout}`);
    assert.match(imp.stdout, /Imported 'mneme-campaign'/);

    const show = spawnSync(lattice, ['workflow', 'show', '--data-dir', dataDir, 'mneme-campaign'], {
      encoding: 'utf8',
      cwd: repoRoot,
    });
    assert.equal(show.status, 0, show.stderr);
    assert.match(show.stdout, /nodes: 13/);
    assert.match(show.stdout, /edges: 14/);
    assert.match(show.stdout, /condition \| slice_ready_gate/);
    assert.match(show.stdout, /merge \| merge_profiles/);
    assert.match(show.stdout, /condition \| verdict_gate/);

    const auth = spawnSync(lattice, ['authority', 'inspect', '--data-dir', dataDir, 'mneme-campaign'], {
      encoding: 'utf8',
      cwd: repoRoot,
    });
    assert.equal(auth.status, 0, auth.stderr);
    const authorityDoc = JSON.parse(auth.stdout);
    assert.equal(authorityDoc.schema, 'lattice.standalone-effect-authority.v1');
    assert.equal(authorityDoc.grants.length, 10);

    // End-to-end dry-run on ready slice completes all 10 active nodes including admit_verdict.
    const readyRun = spawnSync(
      lattice,
      [
        'run', '--data-dir', dataDir, '--allow-local-effects', '--output', 'json',
        '--env', 'MNEME_SLICE_CHANGE=add-handwriting-pages',
        '--env', 'MNEME_VERIFY_DRY_RUN=1',
        'mneme-campaign',
      ],
      { encoding: 'utf8', cwd: repoRoot },
    );
    assert.equal(readyRun.status, 0, readyRun.stderr);
    const readySummary = JSON.parse(readyRun.stdout);
    assert.equal(readySummary.status, 'succeeded');
    assert.equal(readySummary.completed, 10);
    assert.equal(readySummary.failures, 0);

    // End-to-end dry-run on blocked slice halts early at halt_blocked_slice (3 completed nodes).
    const blockedRun = spawnSync(
      lattice,
      [
        'run', '--data-dir', dataDir, '--allow-local-effects', '--output', 'json',
        '--env', 'MNEME_SLICE_CHANGE=add-native-ink',
        '--env', 'MNEME_VERIFY_DRY_RUN=1',
        'mneme-campaign',
      ],
      { encoding: 'utf8', cwd: repoRoot },
    );
    assert.equal(blockedRun.status, 0, blockedRun.stderr);
    const blockedSummary = JSON.parse(blockedRun.stdout);
    assert.equal(blockedSummary.status, 'succeeded');
    assert.equal(blockedSummary.completed, 3);
    assert.equal(blockedSummary.failures, 0);

    // End-to-end dry-run on archived slice halts early at halt_archived_slice (3 completed nodes).
    const archivedRun = spawnSync(
      lattice,
      [
        'run', '--data-dir', dataDir, '--allow-local-effects', '--output', 'json',
        '--env', 'MNEME_SLICE_CHANGE=add-preserves-record-model',
        '--env', 'MNEME_VERIFY_DRY_RUN=1',
        'mneme-campaign',
      ],
      { encoding: 'utf8', cwd: repoRoot },
    );
    assert.equal(archivedRun.status, 0, archivedRun.stderr);
    const archivedSummary = JSON.parse(archivedRun.stdout);
    assert.equal(archivedSummary.status, 'succeeded');
    assert.equal(archivedSummary.completed, 3);
    assert.equal(archivedSummary.failures, 0);

    // Policy contract enforcement: violating zero-finding Octet gate must fail Nickel evaluation!
    const badDir = path.join(temp, 'bad-policy');
    await mkdir(badDir, { recursive: true });
    await writeFile(
      path.join(badDir, 'campaign-policy.ncl'),
      policyText.replace('max_findings = 0', 'max_findings = 1'),
    );
    await writeFile(path.join(badDir, 'mneme-campaign.ncl'), dagText);
    const badImport = spawnSync(
      lattice,
      ['import', '--data-dir', path.join(temp, 'bad-data'), path.join(badDir, 'mneme-campaign.ncl')],
      { encoding: 'utf8', cwd: repoRoot },
    );
    assert.notEqual(badImport.status, 0, 'expected policy contract violation to be rejected by Lattice');
  } finally {
    await rm(temp, { recursive: true, force: true });
  }
});
