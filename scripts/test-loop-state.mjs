#!/usr/bin/env node
import assert from 'node:assert/strict';
import { chmod, copyFile, mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { spawn } from 'node:child_process';
import { describe, test } from 'node:test';
import { fileURLToPath } from 'node:url';

const project = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const originalPlan = JSON.parse(await readFile(path.join(project, 'docs/plan.json'), 'utf8'));

function spawnAsync(command, args, options = {}) {
  return new Promise((resolve, reject) => {
    const child = spawn(command, args, {
      cwd: options.cwd,
      env: options.env,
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
        reject(error);
      }
    });
    child.on('close', (status, signal) => {
      if (!settled) {
        settled = true;
        resolve({
          status,
          signal,
          stdout: Buffer.concat(stdoutChunks).toString('utf8'),
          stderr: Buffer.concat(stderrChunks).toString('utf8'),
        });
      }
    });
  });
}

async function fixture(t, { implemented = true } = {}) {
  const temporary = await mkdtemp(path.join(os.tmpdir(), 'mneme-loop-test-'));
  t.after(() => rm(temporary, { recursive: true, force: true }));
  const root = path.join(temporary, 'repo');
  const bin = path.join(temporary, 'bin');
  const calls = path.join(temporary, 'commands.jsonl');
  const put = async (file, data) => {
    const destination = path.join(root, file);
    await mkdir(path.dirname(destination), { recursive: true });
    await writeFile(destination, data);
  };
  await mkdir(path.join(root, 'scripts'), { recursive: true });
  await mkdir(bin);
  for (const file of ['loop-state.mjs', 'loop-stop.sh', 'experiments.mjs', 'required-capabilities.mjs']) {
    await copyFile(path.join(project, 'scripts', file), path.join(root, 'scripts', file));
  }
  const state = {
    schemaVersion: 1, status: 'in_progress', updatedAt: new Date().toISOString(),
    blocker: null, verification: null, lastAttempt: null,
  };
  await put('docs/implementation-state.json', JSON.stringify(state));
  const plan = structuredClone(originalPlan);
  plan.state = implemented ? 'complete' : 'active';
  for (const change of plan.changes) {
    change.status = implemented ? 'implemented' : 'planned';
    const base = implemented ? `openspec/changes/archive/2026-11-10-${change.id}` : `openspec/changes/${change.id}`;
    if (implemented) change.archivePath = base;
    else delete change.archivePath;
    const spec = `# ${change.capability}\n\n### Requirement: Fixture behavior\nThe fixture SHALL exist.\n\n#### Scenario: Fixture is available\n- **WHEN** checked\n- **THEN** it exists\n`;
    await put(`${base}/.openspec.yaml`, 'schema: spec-driven\ncreated: 2026-11-10\n');
    await put(`${base}/proposal.md`, `Fixture for ${change.capability}\n`);
    await put(`${base}/design.md`, 'Synthetic control-flow fixture, not application verification.\n');
    await put(`${base}/tasks.md`, `# Tasks\n- [${implemented ? 'x' : ' '}] 1.1 Implement behavior\n`);
    await put(`${base}/specs/${change.capability}/spec.md`, spec);
    if (implemented) await put(`openspec/specs/${change.capability}/spec.md`, spec);
  }
  await put('docs/plan.json', JSON.stringify(plan));
  await put('docs/experiments.json', JSON.stringify({
    formatVersion: 1, state: 'proposal-only', completionScope: 'optional', changes: [],
  }));
  // The acceptance manifest the controller pins: every product capability with
  // at least one required suite and the cases that suite must hold. Entries
  // marked `kind: "tooling"` carry none.
  const productChanges = plan.changes.filter((change) => change.kind !== 'tooling');
  await put('acceptance/required-capabilities.json', JSON.stringify({
    format: 'mneme.required-capabilities',
    version: 1,
    capabilities: productChanges.map((change) => {
      const suite = `${change.capability}-suite`;
      return {
        capability: change.capability, change: change.id, suites: [suite], cases: { [suite]: ['fixture-case'] },
      };
    }),
  }));
  await put('.gitignore', 'ignored-source.rs\n');
  await put('src/lib.rs', 'pub fn answer() -> u32 { 42 }\n');
  await put('Cargo.toml', '[package]\nname = "loop-fixture"\nversion = "0.1.0"\nedition = "2024"\n');
  if (implemented) {
    await put('Cargo.lock', 'version = 4\n\n[[package]]\nname = "loop-fixture"\nversion = "0.1.0"\n');
    await put('flake.nix', '{ outputs = _: {}; }\n');
    await put('flake.lock', '{"version":7,"root":"root","nodes":{"root":{}}}\n');
    await put('justfile', 'acceptance:\n    @echo fixture\n');
  }
  await put('scripts/check-planning.mjs', 'process.exit(0);\n');
  // Test doubles replace external executables through PATH, not a production
  // controller bypass. Their logs prove command order, failures and mutation
  // handling; they make no claim that Mneme itself has been implemented.
  const fakeTool = `#!${process.execPath}
const fs = require('node:fs');
const path = require('node:path');
const argv = [path.basename(process.argv[1]), ...process.argv.slice(2)];
const command = argv.join(' ');
fs.appendFileSync(process.env.MNEME_TEST_LOG, JSON.stringify(argv) + '\\n');
console.log('Synthetic gate: ' + command);
if (command === process.env.MNEME_TEST_MUTATE) fs.writeFileSync(path.join(process.cwd(), 'source-added-during-verification.rs'), '// new source\\n');
if (command === process.env.MNEME_TEST_FAIL) process.exit(Number(process.env.MNEME_TEST_EXIT || 101));
`;
  for (const name of ['cargo', 'just', 'nix', 'node']) {
    await writeFile(path.join(bin, name), fakeTool, { mode: 0o755 });
  }
  const env = { ...process.env, PATH: `${bin}${path.delimiter}${process.env.PATH}`, MNEME_TEST_LOG: calls };
  const run = (args, extraEnv = {}) => spawnAsync(process.execPath, [path.join(root, 'scripts/loop-state.mjs'), ...args], {
    cwd: root, env: { ...env, ...extraEnv },
  });
  const getState = async () => JSON.parse(await readFile(path.join(root, 'docs/implementation-state.json'), 'utf8'));
  return { root, put, run, getState, env, calls };
}

function expectExit(result, code) {
  assert.equal(result.status, code, `stdout:\n${result.stdout}\nstderr:\n${result.stderr}`);
}

async function registerOptional(f) {
  const experiment = {
    id: 'add-optional-inet-compute', capability: 'inet-compute',
    dependencies: [
      'add-hybrid-recall', 'add-retention-and-retraction',
      'add-agent-memory-api', 'add-memory-evaluation',
    ], status: 'planned',
  };
  const inventory = {
    formatVersion: 1, state: 'proposal-only', completionScope: 'optional', changes: [experiment],
  };
  const base = `openspec/changes/${experiment.id}`;
  const spec = '# Optional fixture\n\n### Requirement: Keep scope optional\n\nThe experiment SHALL remain optional.\n\n#### Scenario: Baseline remains independent\n\n- **WHEN** baseline completion is checked\n- **THEN** unfinished optional tasks do not become required.\n';
  await f.put('docs/experiments.json', JSON.stringify(inventory));
  await f.put(`${base}/.openspec.yaml`, 'schema: spec-driven\ncreated: 2026-11-13\n');
  await f.put(`${base}/proposal.md`, `Optional capability: \`${experiment.capability}\`. Prerequisites: ${experiment.dependencies.join(', ')}.\n`);
  await f.put(`${base}/design.md`, 'No runtime is included in this fixture.\n');
  await f.put(`${base}/tasks.md`, '# Tasks\n- [ ] 1.1 Implement the blocked experiment\n');
  await f.put(`${base}/specs/${experiment.capability}/spec.md`, spec);
  return { experiment, inventory, base };
}

describe('loop-state', { concurrency: true }, () => {
test('an unfinished repository cannot verify or stop as complete', async (t) => {
  const f = await fixture(t, { implemented: false });
  expectExit(await f.run(['stop']), 1);
  const result = await f.run(['verify']);
  expectExit(result, 1);
  assert.match(result.stderr, /Cargo.lock/);
  assert.match(result.stderr, /implemented status/);
  const state = await f.getState();
  assert.equal(state.status, 'in_progress');
  assert.equal(state.verification, null);
  assert.equal(state.lastAttempt.outcome, 'incomplete');
  await assert.rejects(readFile(f.calls), { code: 'ENOENT' });
  expectExit(await f.run(['stop']), 1);
});

test('blocking is explicit, detailed and distinct from completion', async (t) => {
  const f = await fixture(t, { implemented: false });
  expectExit(await f.run(['block', 'Too little detail']), 2);
  expectExit(await f.run(['block', 'Required fixture service is unavailable', 'Connection refused on the documented local port', 'Start the fixture service and resume']), 0);
  const blocked = await f.getState();
  assert.equal(blocked.status, 'blocked');
  assert.equal(blocked.verification, null);
  assert.ok(blocked.blocker.evidence);
  const stop = await f.run(['stop']);
  expectExit(stop, 0);
  assert.match(stop.stdout, /^BLOCKED:/);
  assert.doesNotMatch(stop.stdout, /COMPLETE/);
  expectExit(await f.run(['resume']), 0);
  expectExit(await f.run(['stop']), 1);
});

test('all gates run in order, and source changes invalidate successful evidence', async (t) => {
  const f = await fixture(t);
  const gitInit = await spawnAsync('git', ['init', '--quiet'], { cwd: f.root });
  assert.equal(gitInit.status, 0, gitInit.stderr);
  const gitAdd = await spawnAsync('git', ['add', '.'], { cwd: f.root });
  assert.equal(gitAdd.status, 0, gitAdd.stderr);
  expectExit(await f.run(['verify']), 0);
  expectExit(await f.run(['stop']), 0);
  const state = await f.getState();
  assert.equal(state.status, 'complete');
  assert.equal(state.verification.gates.length, 10);
  assert.deepEqual(state.verification.gates.map((gate) => gate.id), [
    'specifications', 'format', 'clippy', 'tests', 'doctests', 'headless-engine-checks', 'kernel-proofs',
    'acceptance', 'nix-package', 'nix-checks',
  ]);
  const calls = (await readFile(f.calls, 'utf8')).trim().split('\n').map((line) => JSON.parse(line));
  assert.deepEqual(calls, state.verification.gates.map((gate) => gate.argv));
  await f.put('target/debug/build-output', 'generated\n');
  await f.put('node_modules/package/generated', 'generated\n');
  await f.put('proofs/kernel/.lake/build/lib/generated.olean', 'generated\n');
  await f.put('.runtime/acceptance/report.json', '{"generated":true}\n');
  await f.put('.local/acceptance/screenshot.png', 'generated image bytes\n');
  await f.put('.octet/cache/lint-cache.json', '{"cache":true}\n');
  await f.put('docs/implementation-progress.md', 'New handoff notes\n');
  expectExit(await f.run(['stop']), 0);
  await f.put('src/lib.rs', 'pub fn answer() -> u32 { 43 }\n');
  expectExit(await f.run(['stop']), 1);
  const status = await f.run(['status']);
  expectExit(status, 0);
  assert.equal(JSON.parse(status.stdout).effectiveStatus, 'in_progress');
  await f.put('src/lib.rs', 'pub fn answer() -> u32 { 42 }\n');
  expectExit(await f.run(['stop']), 0);
  await f.put('new-untracked-source.rs', '// not in the Git index\n');
  expectExit(await f.run(['stop']), 1);
  await rm(path.join(f.root, 'new-untracked-source.rs'));
  await f.put('ignored-source.rs', '// ignored by Git, still source\n');
  expectExit(await f.run(['stop']), 1);
  await rm(path.join(f.root, 'ignored-source.rs'));
  await chmod(path.join(f.root, 'src/lib.rs'), 0o755);
  expectExit(await f.run(['stop']), 1);
  await chmod(path.join(f.root, 'src/lib.rs'), 0o644);
  expectExit(await f.run(['stop']), 0);
  const wrapper = await spawnAsync('bash', [path.join(f.root, 'scripts/loop-stop.sh')], { cwd: os.tmpdir(), env: f.env });
  expectExit(wrapper, 0);
});

for (const command of [
  'cargo clippy --locked --workspace --all-targets --all-features -- -D warnings',
  'node scripts/verify-core-dependency.mjs checks',
  'node scripts/verify-core-dependency.mjs proofs',
  'nix build --no-link .#default',
]) {
  test(`failed gate is pending, preserving its original exit code: ${command}`, async (t) => {
    const f = await fixture(t);
    const result = await f.run(['verify'], { MNEME_TEST_FAIL: command, MNEME_TEST_EXIT: '101' });
    expectExit(result, 1);
    const state = await f.getState();
    assert.equal(state.status, 'in_progress');
    assert.equal(state.verification, null);
    assert.equal(state.lastAttempt.gates.at(-1).exitCode, 101);
    assert.equal(state.lastAttempt.gates.at(-1).argv.join(' '), command);
    expectExit(await f.run(['stop']), 1);
    const calls = (await readFile(f.calls, 'utf8')).trim().split('\n').map((line) => JSON.parse(line));
    assert.equal(calls.at(-1).join(' '), command);
  });
}

test('a source mutation during a successful gate prevents completion', async (t) => {
  const f = await fixture(t);
  const result = await f.run(['verify'], { MNEME_TEST_MUTATE: 'just acceptance' });
  expectExit(result, 1);
  assert.match(result.stderr, /Source changed during verification/);
  assert.equal((await f.getState()).verification, null);
  expectExit(await f.run(['stop']), 1);
});

test('missing gate logs invalidate evidence; a bare complete marker is broken control', async (t) => {
  const f = await fixture(t);
  expectExit(await f.run(['verify']), 0);
  const state = await f.getState();
  await rm(path.join(f.root, state.verification.gates[0].log));
  const missing = await f.run(['stop']);
  expectExit(missing, 1);
  assert.match(missing.stdout, /missing or changed verification log/);
  state.verification = null;
  await f.put('docs/implementation-state.json', JSON.stringify(state));
  expectExit(await f.run(['stop']), 2);
  expectExit(await f.run(['resume']), 0);
  expectExit(await f.run(['stop']), 1);
});

test('dropping planned scope or leaving unchecked archived tasks cannot complete', async (t) => {
  const f = await fixture(t);
  const plan = JSON.parse(await readFile(path.join(f.root, 'docs/plan.json'), 'utf8'));
  const removed = plan.changes.pop();
  await f.put('docs/plan.json', JSON.stringify(plan));
  const missing = await f.run(['verify']);
  expectExit(missing, 1);
  assert.match(missing.stderr, /Required scope missing/);
  plan.changes.push(removed);
  await f.put('docs/plan.json', JSON.stringify(plan));
  await f.put(`${removed.archivePath}/tasks.md`, '# Tasks\n- [x] 1.1 Done\n- [ ] 1.2 Not done\n');
  const unchecked = await f.run(['verify']);
  expectExit(unchecked, 1);
  assert.match(unchecked.stderr, /no unchecked tasks/);
});

test('a registered unfinished experiment is excluded but its source remains fingerprinted', async (t) => {
  const f = await fixture(t);
  const optional = await registerOptional(f);
  expectExit(await f.run(['verify']), 0);
  expectExit(await f.run(['stop']), 0);

  const originalInventory = await readFile(path.join(f.root, 'docs/experiments.json'), 'utf8');
  optional.experiment.dependencies = ['add-image-attachments'];
  await f.put('docs/experiments.json', JSON.stringify(optional.inventory));
  const changedInventory = await f.run(['stop']);
  expectExit(changedInventory, 1);
  assert.match(changedInventory.stdout, /source changed/);
  await f.put('docs/experiments.json', originalInventory);
  expectExit(await f.run(['stop']), 0);

  await f.put(`${optional.base}/design.md`, 'Optional source changed after verification.\n');
  const changedOptionalSource = await f.run(['stop']);
  expectExit(changedOptionalSource, 1);
  assert.match(changedOptionalSource.stdout, /source changed/);
});

test('optional registration cannot replace an omitted required owner', async (t) => {
  const f = await fixture(t);
  const optional = await registerOptional(f);
  const plan = JSON.parse(await readFile(path.join(f.root, 'docs/plan.json'), 'utf8'));
  const owner = plan.changes.find((change) => change.id === 'add-preserves-record-model');
  plan.changes = plan.changes.filter((change) => change.id !== owner.id);
  optional.experiment.id = owner.id;
  optional.experiment.capability = owner.capability;
  await f.put('docs/plan.json', JSON.stringify(plan));
  await f.put('docs/experiments.json', JSON.stringify(optional.inventory));
  const result = await f.run(['verify']);
  expectExit(result, 1);
  assert.match(result.stderr, /Required scope missing/);
  assert.match(result.stderr, /collides with reserved required scope|collides with required ownership/);
  await assert.rejects(readFile(f.calls), { code: 'ENOENT' });
});

test('an optional archive suffix does not duplicate a required archive', async (t) => {
  const f = await fixture(t);
  const id = 'try-add-hybrid-recall';
  const capability = 'hybrid-trial';
  const archivePath = `openspec/changes/archive/2026-11-13-${id}`;
  const spec = '# Trial\n\n### Requirement: Bound the trial\nThe trial SHALL be bounded.\n\n#### Scenario: Trial completes\n- **WHEN** it completes\n- **THEN** required ownership is unchanged.\n';
  await f.put('docs/experiments.json', JSON.stringify({
    formatVersion: 1, state: 'complete', completionScope: 'optional',
    changes: [{ id, capability, dependencies: ['add-hybrid-recall'], status: 'implemented', archivePath }],
  }));
  await f.put(`${archivePath}/.openspec.yaml`, 'schema: spec-driven\ncreated: 2026-11-13\n');
  await f.put(`${archivePath}/proposal.md`, 'Capability: `hybrid-trial`; prerequisite add-hybrid-recall.\n');
  await f.put(`${archivePath}/design.md`, 'Synthetic independent optional archive.\n');
  await f.put(`${archivePath}/tasks.md`, '# Tasks\n- [x] 1.1 Complete the trial\n');
  await f.put(`${archivePath}/specs/${capability}/spec.md`, spec);
  await f.put(`openspec/specs/${capability}/spec.md`, spec);
  expectExit(await f.run(['verify']), 0);
  assert.equal((await f.getState()).status, 'complete');
  expectExit(await f.run(['stop']), 0);
});

test('unknown archive paths remain outside the optional allowlist', async (t) => {
  const f = await fixture(t);
  await registerOptional(f);
  await f.put('openspec/changes/archive/2026-11-13-add-unknown/tasks.md', '# Unknown\n');
  await f.put('openspec/changes/archive/2026-11-13-stray', 'not an owned archive directory\n');
  const result = await f.run(['verify']);
  expectExit(result, 1);
  assert.match(result.stderr, /Unlisted archive: openspec\/changes\/archive\/2026-11-13-add-unknown/);
  await assert.rejects(readFile(f.calls), { code: 'ENOENT' });
});

test('the acceptance manifest must require every product capability with suites', async (t) => {
  const f = await fixture(t);
  const manifestPath = 'acceptance/required-capabilities.json';
  const original = JSON.parse(await readFile(path.join(f.root, manifestPath), 'utf8'));
  const save = (value) => f.put(manifestPath, JSON.stringify(value));
  const removed = structuredClone(original);
  const dropped = removed.capabilities.pop();
  await save(removed);
  const missing = await f.run(['verify']);
  expectExit(missing, 1);
  assert.match(missing.stderr, new RegExp(`Acceptance manifest is missing required capability: ${dropped.capability}`));
  const empty = structuredClone(original);
  empty.capabilities[0].suites = [];
  await save(empty);
  const vacuous = await f.run(['verify']);
  expectExit(vacuous, 1);
  assert.match(vacuous.stderr, /must require at least one suite/);
  const unowned = structuredClone(original);
  unowned.capabilities.push({
    capability: 'not-planned', change: 'add-not-planned', suites: ['synthetic'], cases: { synthetic: ['synthetic-case'] },
  });
  await save(unowned);
  const extra = await f.run(['verify']);
  expectExit(extra, 1);
  assert.match(extra.stderr, /Acceptance manifest lists a capability outside the plan: not-planned/);
  await rm(path.join(f.root, manifestPath));
  const absent = await f.run(['verify']);
  expectExit(absent, 1);
  assert.match(absent.stderr, /Cannot read acceptance\/required-capabilities\.json/);
  await save(original);
  expectExit(await f.run(['verify']), 0);
});

test('the acceptance manifest must declare the cases of every required suite', async (t) => {
  const f = await fixture(t);
  const manifestPath = 'acceptance/required-capabilities.json';
  const original = JSON.parse(await readFile(path.join(f.root, manifestPath), 'utf8'));
  const save = (value) => f.put(manifestPath, JSON.stringify(value));
  const capability = original.capabilities[0].capability;
  const suite = original.capabilities[0].suites[0];
  const withoutMember = structuredClone(original);
  delete withoutMember.capabilities[0].cases;
  await save(withoutMember);
  const undeclared = await f.run(['verify']);
  expectExit(undeclared, 1);
  assert.match(undeclared.stderr, new RegExp(`${capability} must declare the cases of every required suite`));
  const missingSuite = structuredClone(original);
  delete missingSuite.capabilities[0].cases[suite];
  await save(missingSuite);
  const incomplete = await f.run(['verify']);
  expectExit(incomplete, 1);
  assert.match(incomplete.stderr, new RegExp(`${capability} must declare the cases of suite ${suite}`));
  const extraSuite = structuredClone(original);
  extraSuite.capabilities[0].cases['unlisted-suite'] = ['some-case'];
  await save(extraSuite);
  const unlisted = await f.run(['verify']);
  expectExit(unlisted, 1);
  assert.match(unlisted.stderr, new RegExp(`${capability} declares cases for unlisted suite unlisted-suite`));
  const emptyList = structuredClone(original);
  emptyList.capabilities[0].cases[suite] = [];
  await save(emptyList);
  const vacuous = await f.run(['verify']);
  expectExit(vacuous, 1);
  assert.match(vacuous.stderr, new RegExp(`${capability} suite ${suite} must declare at least one non-empty case identifier`));
  const repeated = structuredClone(original);
  repeated.capabilities[0].cases[suite] = ['case-identifier', 'case-identifier'];
  await save(repeated);
  const duplicated = await f.run(['verify']);
  expectExit(duplicated, 1);
  assert.match(duplicated.stderr, new RegExp(`${capability} suite ${suite} repeats a case identifier`));
  await save(original);
  expectExit(await f.run(['verify']), 0);
});

test('vendored Rats must match the pinned revision and stay clean', async (t) => {
  const f = await fixture(t);
  const rats = path.join(f.root, 'vendor/rats');
  await mkdir(path.join(rats, 'ratcore/src'), { recursive: true });
  await writeFile(path.join(rats, 'ratcore/Cargo.toml'), '[package]\nname = "ratcore"\nversion = "0.1.0"\nedition = "2024"\n');
  await writeFile(path.join(rats, 'ratcore/src/lib.rs'), 'pub fn answer() -> u32 { 1 }\n');
  const git = async (...args) => {
    const result = await spawnAsync('git', ['-c', 'user.name=Fixture', '-c', 'user.email=fixture@example.invalid', ...args], {
      cwd: rats,
    });
    assert.equal(result.status, 0, result.stderr);
    return result.stdout.trim();
  };
  await git('init', '--quiet');
  await git('add', '.');
  await git('commit', '--quiet', '-m', 'pinned');
  const revision = await git('rev-parse', 'HEAD');
  await f.put('crates/mneme-desktop/Cargo.toml', '[package]\nname = "mneme-desktop"\nversion = "0.1.0"\nedition = "2024"\n\n[dependencies]\nratcore = { path = "../../vendor/rats/ratcore" }\n');
  await f.put('flake.nix', `{ outputs = _: { ratsSrc = builtins.fetchTree { type = "git"; rev = "${revision}"; }; }; }\n`);
  expectExit(await f.run(['verify']), 0);
  await writeFile(path.join(rats, 'ratcore/src/lib.rs'), 'pub fn answer() -> u32 { 2 }\n');
  const dirty = await f.run(['stop']);
  expectExit(dirty, 1);
  assert.match(dirty.stdout, /uncommitted changes in the crates Mneme consumes/);
  await git('commit', '--quiet', '-a', '-m', 'unpinned');
  const drifted = await f.run(['stop']);
  expectExit(drifted, 1);
  assert.match(drifted.stdout, /differs from the pinned Rats revision/);
  expectExit(await f.run(['verify']), 1);
});
});
