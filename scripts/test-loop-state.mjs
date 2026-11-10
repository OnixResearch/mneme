#!/usr/bin/env node
import assert from 'node:assert/strict';
import { chmod, copyFile, mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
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
  for (const file of ['loop-state.mjs', 'loop-stop.sh']) {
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
