#!/usr/bin/env node
import assert from 'node:assert/strict';
import { chmod, copyFile, mkdir, mkdtemp, readFile, rename, rm, symlink, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

const project = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const originalPlan = JSON.parse(await readFile(path.join(project, 'docs/plan.json'), 'utf8'));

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
  for (const file of ['loop-state.mjs', 'loop-stop.sh', 'experiments.mjs']) {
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
  await put('.gitignore', 'ignored-source.rs\n');
  await put('src/lib.rs', 'pub fn answer() -> u32 { 42 }\n');
  await put('Cargo.toml', '[package]\nname = "loop-fixture"\nversion = "0.1.0"\nedition = "2024"\n');
  if (implemented) {
    await put('Cargo.lock', 'version = 4\n\n[[package]]\nname = "loop-fixture"\nversion = "0.1.0"\n');
    await put('flake.nix', '{ outputs = _: {}; }\n');
    await put('flake.lock', '{"version":7,"root":"root","nodes":{"root":{}}}\n');
    await put('justfile', 'acceptance:\n    @echo fixture\n');
  }
  await put('package.json', '{"name":"loop-fixture","private":true}\n');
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
  for (const name of ['npm', 'cargo', 'just', 'nix']) {
    await writeFile(path.join(bin, name), fakeTool, { mode: 0o755 });
  }
  const env = { ...process.env, PATH: `${bin}${path.delimiter}${process.env.PATH}`, MNEME_TEST_LOG: calls };
  const run = (args, extraEnv = {}) => spawnSync(process.execPath, [path.join(root, 'scripts/loop-state.mjs'), ...args], {
    cwd: root, env: { ...env, ...extraEnv }, encoding: 'utf8', maxBuffer: 4 * 1024 * 1024,
  });
  const getState = async () => JSON.parse(await readFile(path.join(root, 'docs/implementation-state.json'), 'utf8'));
  return { root, put, run, getState, env, calls };
}

function expectExit(result, code) {
  assert.equal(result.status, code, `stdout:\n${result.stdout}\nstderr:\n${result.stderr}`);
}

test('an unfinished repository cannot verify or stop as complete', async (t) => {
  const f = await fixture(t, { implemented: false });
  expectExit(f.run(['stop']), 1);
  const result = f.run(['verify']);
  expectExit(result, 1);
  assert.match(result.stderr, /Cargo.lock/);
  assert.match(result.stderr, /implemented status/);
  const state = await f.getState();
  assert.equal(state.status, 'in_progress');
  assert.equal(state.verification, null);
  assert.equal(state.lastAttempt.outcome, 'incomplete');
  await assert.rejects(readFile(f.calls), { code: 'ENOENT' });
  expectExit(f.run(['stop']), 1);
});

test('blocking is explicit, detailed and distinct from completion', async (t) => {
  const f = await fixture(t, { implemented: false });
  expectExit(f.run(['block', 'Too little detail']), 2);
  expectExit(f.run(['block', 'Required fixture service is unavailable', 'Connection refused on the documented local port', 'Start the fixture service and resume']), 0);
  const blocked = await f.getState();
  assert.equal(blocked.status, 'blocked');
  assert.equal(blocked.verification, null);
  assert.ok(blocked.blocker.evidence);
  const stop = f.run(['stop']);
  expectExit(stop, 0);
  assert.match(stop.stdout, /^BLOCKED:/);
  assert.doesNotMatch(stop.stdout, /COMPLETE/);
  expectExit(f.run(['resume']), 0);
  expectExit(f.run(['stop']), 1);
});

test('all gates run in order, and source changes invalidate successful evidence', async (t) => {
  const f = await fixture(t);
  const gitInit = spawnSync('git', ['init', '--quiet'], { cwd: f.root, encoding: 'utf8' });
  assert.equal(gitInit.status, 0, gitInit.stderr);
  const gitAdd = spawnSync('git', ['add', '.'], { cwd: f.root, encoding: 'utf8' });
  assert.equal(gitAdd.status, 0, gitAdd.stderr);
  expectExit(f.run(['verify']), 0);
  expectExit(f.run(['stop']), 0);
  const state = await f.getState();
  assert.equal(state.status, 'complete');
  assert.equal(state.verification.gates.length, 8);
  assert.deepEqual(state.verification.gates.map((gate) => gate.id), [
    'specifications', 'format', 'clippy', 'tests', 'doctests', 'acceptance', 'nix-package', 'nix-checks',
  ]);
  const calls = (await readFile(f.calls, 'utf8')).trim().split('\n').map((line) => JSON.parse(line));
  assert.deepEqual(calls, state.verification.gates.map((gate) => gate.argv));
  await f.put('target/debug/build-output', 'generated\n');
  await f.put('node_modules/package/generated', 'generated\n');
  await f.put('.runtime/acceptance/report.json', '{"generated":true}\n');
  await f.put('.local/acceptance/screenshot.png', 'generated image bytes\n');
  await f.put('docs/implementation-progress.md', 'New handoff notes\n');
  expectExit(f.run(['stop']), 0);
  await f.put('src/lib.rs', 'pub fn answer() -> u32 { 43 }\n');
  expectExit(f.run(['stop']), 1);
  const status = f.run(['status']);
  expectExit(status, 0);
  assert.equal(JSON.parse(status.stdout).effectiveStatus, 'in_progress');
  await f.put('src/lib.rs', 'pub fn answer() -> u32 { 42 }\n');
  expectExit(f.run(['stop']), 0);
  await f.put('new-untracked-source.rs', '// not in the Git index\n');
  expectExit(f.run(['stop']), 1);
  await rm(path.join(f.root, 'new-untracked-source.rs'));
  await f.put('ignored-source.rs', '// ignored by Git, still source\n');
  expectExit(f.run(['stop']), 1);
  await rm(path.join(f.root, 'ignored-source.rs'));
  await chmod(path.join(f.root, 'src/lib.rs'), 0o755);
  expectExit(f.run(['stop']), 1);
  await chmod(path.join(f.root, 'src/lib.rs'), 0o644);
  expectExit(f.run(['stop']), 0);
  const wrapper = spawnSync('bash', [path.join(f.root, 'scripts/loop-stop.sh')], { cwd: os.tmpdir(), env: f.env, encoding: 'utf8' });
  expectExit(wrapper, 0);
});

for (const command of [
  'cargo clippy --locked --workspace --all-targets --all-features -- -D warnings',
  'nix build --no-link .#default',
]) {
  test(`failed gate is pending, preserving its original exit code: ${command}`, async (t) => {
    const f = await fixture(t);
    const result = f.run(['verify'], { MNEME_TEST_FAIL: command, MNEME_TEST_EXIT: '101' });
    expectExit(result, 1);
    const state = await f.getState();
    assert.equal(state.status, 'in_progress');
    assert.equal(state.verification, null);
    assert.equal(state.lastAttempt.gates.at(-1).exitCode, 101);
    assert.equal(state.lastAttempt.gates.at(-1).argv.join(' '), command);
    expectExit(f.run(['stop']), 1);
    const calls = (await readFile(f.calls, 'utf8')).trim().split('\n').map((line) => JSON.parse(line));
    assert.equal(calls.at(-1).join(' '), command);
  });
}

test('a source mutation during a successful gate prevents completion', async (t) => {
  const f = await fixture(t);
  const result = f.run(['verify'], { MNEME_TEST_MUTATE: 'just acceptance' });
  expectExit(result, 1);
  assert.match(result.stderr, /Source changed during verification/);
  assert.equal((await f.getState()).verification, null);
  expectExit(f.run(['stop']), 1);
});

test('missing gate logs invalidate evidence; a bare complete marker is broken control', async (t) => {
  const f = await fixture(t);
  expectExit(f.run(['verify']), 0);
  const state = await f.getState();
  await rm(path.join(f.root, state.verification.gates[0].log));
  const missing = f.run(['stop']);
  expectExit(missing, 1);
  assert.match(missing.stdout, /missing or changed verification log/);
  state.verification = null;
  await f.put('docs/implementation-state.json', JSON.stringify(state));
  expectExit(f.run(['stop']), 2);
  expectExit(f.run(['resume']), 0);
  expectExit(f.run(['stop']), 1);
});

test('dropping planned scope or leaving unchecked archived tasks cannot complete', async (t) => {
  const f = await fixture(t);
  const plan = JSON.parse(await readFile(path.join(f.root, 'docs/plan.json'), 'utf8'));
  const removed = plan.changes.pop();
  await f.put('docs/plan.json', JSON.stringify(plan));
  const missing = f.run(['verify']);
  expectExit(missing, 1);
  assert.match(missing.stderr, /Required scope missing/);
  plan.changes.push(removed);
  await f.put('docs/plan.json', JSON.stringify(plan));
  await f.put(`${removed.archivePath}/tasks.md`, '# Tasks\n- [x] 1.1 Done\n- [ ] 1.2 Not done\n');
  const unchecked = f.run(['verify']);
  expectExit(unchecked, 1);
  assert.match(unchecked.stderr, /no unchecked tasks/);
});

async function optionalFixture(f) {
  const change = {
    id: 'add-optional-example', capability: 'optional-example',
    dependencies: [originalPlan.changes[0].id], status: 'planned',
  };
  const inventory = { formatVersion: 1, state: 'proposal-only', completionScope: 'optional', changes: [change] };
  const base = `openspec/changes/${change.id}`;
  const spec = '# Optional example\n\n### Requirement: Optional behavior\nThe experiment SHALL be optional.\n\n#### Scenario: Explicit selection\n- **WHEN** selected\n- **THEN** it is qualified separately\n';
  const save = () => f.put('docs/experiments.json', JSON.stringify(inventory));
  await f.put(`${base}/.openspec.yaml`, 'schema: spec-driven\ncreated: 2026-11-11\n');
  await f.put(`${base}/proposal.md`, `Capability \`${change.capability}\`; depends on ${change.dependencies.join(', ')}.\n`);
  await f.put(`${base}/design.md`, '# Optional experiment\n');
  await f.put(`${base}/tasks.md`, '# Tasks\n- [ ] 1.1 Implement optional behavior\n');
  await f.put(`${base}/specs/${change.capability}/spec.md`, spec);
  await save();
  return { change, inventory, base, spec, save };
}

test('unfinished registered optional work leaves all twelve required capabilities and eight gates intact', async (t) => {
  const f = await fixture(t);
  await optionalFixture(f);
  expectExit(f.run(['verify']), 0);
  expectExit(f.run(['stop']), 0);
  const verification = (await f.getState()).verification;
  assert.equal(verification.capabilities.length, 12);
  assert.deepEqual(verification.capabilities.map(({ id }) => id).sort(), originalPlan.changes.map(({ id }) => id).sort());
  assert.equal(verification.gates.length, 8);
  assert.deepEqual(verification.gates.map(({ id }) => id), [
    'specifications', 'format', 'clippy', 'tests', 'doctests', 'acceptance', 'nix-package', 'nix-checks',
  ]);
});

test('registered optional archives require their own complete lifecycle and artifacts', async (t) => {
  const f = await fixture(t);
  const optional = await optionalFixture(f);
  const archive = `openspec/changes/archive/2026-11-11-${optional.change.id}`;
  await rename(path.join(f.root, optional.base), path.join(f.root, archive));
  Object.assign(optional.change, { status: 'implemented', archivePath: archive });
  optional.inventory.state = 'complete';
  await optional.save();
  expectExit(f.run(['verify']), 1);
  await f.put(`${archive}/tasks.md`, '# Tasks\n- [x] 1.1 Implemented\n');
  await f.put(`openspec/specs/${optional.change.capability}/spec.md`, optional.spec);
  expectExit(f.run(['verify']), 0);
  expectExit(f.run(['stop']), 0);
  await f.put(`${archive}/tasks.md`, '# Tasks\n- [ ] 1.1 Not actually done\n');
  expectExit(f.run(['verify']), 1);
});

test('a required capability cannot be moved into the optional inventory', async (t) => {
  const f = await fixture(t);
  const optional = await optionalFixture(f);
  const plan = JSON.parse(await readFile(path.join(f.root, 'docs/plan.json'), 'utf8'));
  const required = plan.changes.pop();
  optional.inventory.changes.push({
    id: required.id, capability: required.capability, dependencies: required.dependencies,
    status: 'planned',
  });
  await f.put('docs/plan.json', JSON.stringify(plan));
  await optional.save();
  const result = f.run(['verify']);
  expectExit(result, 1);
  assert.match(result.stderr, /Required scope missing/);
  assert.match(result.stderr, /collides with reserved required scope/);
  await assert.rejects(readFile(f.calls), { code: 'ENOENT' });
});

test('unknown active and archive paths remain blockers alongside optional work', async (t) => {
  const f = await fixture(t);
  await optionalFixture(f);
  await f.put('openspec/changes/add-unregistered/tasks.md', '- [ ] 1.1 Unknown\n');
  const active = f.run(['verify']);
  expectExit(active, 1);
  assert.match(active.stderr, /Active change remains: add-unregistered/);
  await rm(path.join(f.root, 'openspec/changes/add-unregistered'), { recursive: true });
  await f.put('openspec/changes/archive/2026-11-11-add-unregistered/tasks.md', '- [x] 1.1 Unknown\n');
  const archive = f.run(['verify']);
  expectExit(archive, 1);
  assert.match(archive.stderr, /Unlisted archive:/);
  const unknownArchive = path.join(f.root, 'openspec/changes/archive/2026-11-11-add-unregistered');
  await rm(unknownArchive, { recursive: true });
  await symlink(path.join(f.root, `openspec/changes/archive/2026-11-10-${originalPlan.changes[0].id}`), unknownArchive, 'dir');
  const linkedArchive = f.run(['verify']);
  expectExit(linkedArchive, 1);
  assert.match(linkedArchive.stderr, /Unlisted archive:/);
});

test('malformed optional inventory or artifacts cannot grant task exclusions', async (t) => {
  const f = await fixture(t);
  const optional = await optionalFixture(f);
  optional.inventory.completionScope = 'required';
  await optional.save();
  const scope = f.run(['verify']);
  expectExit(scope, 1);
  assert.match(scope.stderr, /completionScope must be optional/);
  assert.match(scope.stderr, /Active change remains: add-optional-example/);
  optional.inventory.completionScope = 'optional';
  await optional.save();
  await f.put(`${optional.base}/.openspec.yaml`, 'schema: bogus\n');
  const metadata = f.run(['verify']);
  expectExit(metadata, 1);
  assert.match(metadata.stderr, /expected spec-driven schema/);
  assert.match(metadata.stderr, /Unchecked tasks remain/);
  await assert.rejects(readFile(f.calls), { code: 'ENOENT' });
});

test('required scope cannot depend on an optional experiment', async (t) => {
  const f = await fixture(t);
  const optional = await optionalFixture(f);
  const plan = JSON.parse(await readFile(path.join(f.root, 'docs/plan.json'), 'utf8'));
  plan.changes.at(-1).dependencies.push(optional.change.id);
  await f.put('docs/plan.json', JSON.stringify(plan));
  const result = f.run(['verify']);
  expectExit(result, 1);
  assert.match(result.stderr, /required change cannot depend on optional experiment/);
});

test('optional manifest and source edits invalidate previously successful evidence', async (t) => {
  const f = await fixture(t);
  const optional = await optionalFixture(f);
  expectExit(f.run(['verify']), 0);
  const original = await readFile(path.join(f.root, 'docs/experiments.json'), 'utf8');
  optional.inventory.state = 'active';
  optional.change.status = 'in_progress';
  await optional.save();
  const stale = f.run(['stop']);
  expectExit(stale, 1);
  assert.match(stale.stdout, /completion evidence is stale because source changed/);
  await f.put('docs/experiments.json', original);
  expectExit(f.run(['stop']), 0);
  await f.put(`${optional.base}/design.md`, '# Changed optional design\n');
  expectExit(f.run(['stop']), 1);
});

test('optional registration cannot exclude the archive container or fingerprint-skipped names', async (t) => {
  const f = await fixture(t);
  const optional = await optionalFixture(f);
  for (const name of ['archive', 'target']) {
    optional.inventory.changes = [{ ...optional.change, id: name }];
    await optional.save();
    const result = f.run(['verify']);
    expectExit(result, 1);
    assert.match(result.stderr, /reserved planning path name/);
  }
  await assert.rejects(readFile(f.calls), { code: 'ENOENT' });
});
