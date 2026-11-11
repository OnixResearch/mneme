import assert from 'node:assert/strict';
import { mkdtemp, mkdir, readFile, rename, rm, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import test from 'node:test';

const checker = await readFile(new URL('./check-docs.mjs', import.meta.url), 'utf8');
const experimentsHelper = await readFile(new URL('./experiments.mjs', import.meta.url), 'utf8');
const id = 'add-example';
const capability = 'example';
const activePath = `openspec/changes/${id}`;
const archivePath = `openspec/changes/archive/2026-11-10-${id}`;
const baselinePath = `openspec/specs/${capability}/spec.md`;
const spec = '# Example\n\n### Requirement: Preserve source\n\nThe system SHALL preserve source.\n\n#### Scenario: Exact source\n\n- **WHEN** source is imported\n- **THEN** it is preserved\n';

async function fixture(t) {
  const root = await mkdtemp(path.join(os.tmpdir(), 'mneme-check-docs-'));
  t.after(() => rm(root, { recursive: true, force: true }));
  const write = async (file, text) => {
    await mkdir(path.dirname(path.join(root, file)), { recursive: true });
    await writeFile(path.join(root, file), text);
  };
  const plan = {
    formatVersion: 1,
    state: 'proposal-only',
    changes: [{ id, capability, phase: 0, dependencies: [] }],
  };
  const savePlan = () => write('docs/plan.json', JSON.stringify(plan));
  await write('scripts/check-docs.mjs', checker);
  await write('scripts/experiments.mjs', experimentsHelper);
  await write(`${activePath}/.openspec.yaml`, 'schema: spec-driven\ncreated: 2026-11-10\n');
  await write(`${activePath}/proposal.md`, '# Proposal\n\nCapability: `example`.\n');
  await write(`${activePath}/design.md`, '# Design\n\nPreserve exact source.\n');
  await write(`${activePath}/tasks.md`, '# Tasks\n\n- [ ] 1.1 Preserve source\n');
  await write(`${activePath}/specs/${capability}/spec.md`, spec);
  await savePlan();
  const run = () => {
    const result = spawnSync(process.execPath, [path.join(root, 'scripts/check-docs.mjs')], { encoding: 'utf8' });
    if (result.error) throw result.error;
    return { status: result.status, output: `${result.stdout}${result.stderr}` };
  };
  const archive = async () => {
    await mkdir(path.dirname(path.join(root, archivePath)), { recursive: true });
    await rename(path.join(root, activePath), path.join(root, archivePath));
    await write(`${archivePath}/tasks.md`, '# Tasks\n\n- [x] 1.1 Preserve source\n');
    await write(baselinePath, spec);
    plan.state = 'complete';
    Object.assign(plan.changes[0], { status: 'implemented', archivePath });
    await savePlan();
  };
  return { root, plan, write, savePlan, run, archive };
}

function succeeds(result) {
  assert.equal(result.status, 0, result.output);
}

function fails(result, message) {
  assert.equal(result.status, 1, result.output);
  assert.match(result.output, message);
}

test('proposal-only plans remain valid without explicit change statuses', async (t) => {
  const f = await fixture(t);
  succeeds(f.run());
});

test('active plans allow an in-progress change and checked tasks', async (t) => {
  const f = await fixture(t);
  f.plan.state = 'active';
  f.plan.changes[0].status = 'in_progress';
  await f.savePlan();
  await f.write(`${activePath}/tasks.md`, '# Tasks\n\n- [x] 1.1 Preserve source\n');
  succeeds(f.run());
});

test('implemented archive with completed tasks and baseline permits a complete plan', async (t) => {
  const f = await fixture(t);
  await f.archive();
  succeeds(f.run());
});

test('archive does not make unfinished implementation tasks complete', async (t) => {
  const f = await fixture(t);
  await f.archive();
  await f.write(`${archivePath}/tasks.md`, '# Tasks\n\n- [ ] 1.1 Preserve source\n');
  fails(f.run(), /implemented change has unfinished task 1\.1/);
});

test('implemented changes require a populated baseline', async (t) => {
  const f = await fixture(t);
  await f.archive();
  await rm(path.join(f.root, baselinePath));
  fails(f.run(), /implemented change has no baseline/);
  await f.write(baselinePath, '# Empty baseline\n');
  fails(f.run(), /baseline must contain requirements and scenarios/);
});

test('baseline cannot silently omit an archived requirement', async (t) => {
  const f = await fixture(t);
  await f.archive();
  await f.write(baselinePath, spec.replace('Requirement: Preserve source', 'Requirement: Different behavior'));
  fails(f.run(), /missing archived requirement Preserve source/);
});

test('implemented change cannot retain an active directory', async (t) => {
  const f = await fixture(t);
  await f.archive();
  await f.write(`${activePath}/leftover.txt`, 'unfinished move');
  fails(f.run(), /implemented change still has an active directory/);
});

test('archive paths must identify the same change without traversal', async (t) => {
  const f = await fixture(t);
  await f.archive();
  for (const invalid of [
    'openspec/changes/archive/2026-11-10-add-another',
    `openspec/changes/archive/../2026-11-10-${id}`,
    `/openspec/changes/archive/2026-11-10-${id}`,
  ]) {
    f.plan.changes[0].archivePath = invalid;
    await f.savePlan();
    fails(f.run(), /implemented change requires archivePath/);
  }
});

test('active changes cannot claim or retain an archive', async (t) => {
  const f = await fixture(t);
  f.plan.state = 'active';
  f.plan.changes[0].archivePath = archivePath;
  await f.savePlan();
  fails(f.run(), /only implemented changes may have archivePath/);
  delete f.plan.changes[0].archivePath;
  await f.savePlan();
  await f.write(`${archivePath}/leftover.txt`, 'stale archive');
  fails(f.run(), /active change already has an archive directory/);
});

test('the same change cannot have two archive directories', async (t) => {
  const f = await fixture(t);
  await f.archive();
  await f.write(`openspec/changes/archive/2026-11-11-${id}/leftover.txt`, 'duplicate');
  fails(f.run(), /multiple archive directories claim this change/);
});

test('complete plans reject pending changes', async (t) => {
  const f = await fixture(t);
  f.plan.state = 'complete';
  await f.savePlan();
  fails(f.run(), /complete plan requires implemented status/);
});

test('proposal-only plans reject lifecycle progress and checked tasks', async (t) => {
  const f = await fixture(t);
  f.plan.changes[0].status = 'in_progress';
  await f.savePlan();
  fails(f.run(), /proposal-only plan requires planned status/);
  delete f.plan.changes[0].status;
  await f.savePlan();
  await f.write(`${activePath}/tasks.md`, '# Tasks\n\n- [x] 1.1 Preserve source\n');
  fails(f.run(), /Proposal-only plan contains 1 completed implementation tasks/);
});

test('unrecognized and null statuses do not default to planned', async (t) => {
  const f = await fixture(t);
  for (const status of ['done', null]) {
    f.plan.changes[0].status = status;
    await f.savePlan();
    fails(f.run(), /unsupported status/);
  }
});

test('archiving still requires repairing relative document links', async (t) => {
  const f = await fixture(t);
  await f.write('README.md', `[Proposal](${activePath}/proposal.md)\n`);
  await f.archive();
  fails(f.run(), /missing local link openspec\/changes\/add-example\/proposal\.md/);
  await f.write('README.md', `[Proposal](${archivePath}/proposal.md)\n`);
  succeeds(f.run());
});

test('generated build directories are excluded without ignoring source links', async (t) => {
  const f = await fixture(t);
  for (const dir of ['target', '.direnv', 'coverage', 'result', 'result-checks']) {
    await f.write(`${dir}/generated.md`, '[Generated link](missing-file.md)\n');
  }
  succeeds(f.run());
  await f.write('docs/source.md', '[Source link](missing-file.md)\n');
  fails(f.run(), /docs\/source\.md: missing local link missing-file\.md/);
});

async function optionalFixture(f) {
  const experiment = { id: 'add-optional-example', capability: 'optional-example', dependencies: [id], status: 'planned' };
  const inventory = { formatVersion: 1, state: 'proposal-only', completionScope: 'optional', changes: [experiment] };
  const base = `openspec/changes/${experiment.id}`;
  const save = () => f.write('docs/experiments.json', JSON.stringify(inventory));
  await f.write(`${base}/.openspec.yaml`, 'schema: spec-driven\ncreated: 2026-11-11\n');
  await f.write(`${base}/proposal.md`, `# Optional proposal\n\nCapability: \`${experiment.capability}\`. Depends on ${id}.\n`);
  await f.write(`${base}/design.md`, '# Optional design\n');
  await f.write(`${base}/tasks.md`, '# Optional tasks\n\n- [ ] 1.1 Try the experiment\n');
  await f.write(`${base}/specs/${experiment.capability}/spec.md`, spec);
  await save();
  return { experiment, inventory, base, save };
}

test('a complete required plan accepts a registered unfinished optional experiment', async (t) => {
  const f = await fixture(t);
  const optional = await optionalFixture(f);
  await f.archive();
  succeeds(f.run());
  assert.match(f.run().output, /1 required changes, 1 optional changes/);
  optional.inventory.state = 'active';
  optional.experiment.status = 'in_progress';
  await optional.save();
  await f.write(`${optional.base}/tasks.md`, '# Tasks\n- [x] 1.1 Start experiment\n- [ ] 1.2 Finish experiment\n');
  succeeds(f.run());
});

test('optional lifecycle state is independent of a proposal-only required plan', async (t) => {
  const f = await fixture(t);
  const optional = await optionalFixture(f);
  const archived = `openspec/changes/archive/2026-11-11-${optional.experiment.id}`;
  await mkdir(path.dirname(path.join(f.root, archived)), { recursive: true });
  await rename(path.join(f.root, optional.base), path.join(f.root, archived));
  await f.write(`${archived}/tasks.md`, '# Tasks\n- [x] 1.1 Finish experiment\n');
  await f.write(`openspec/specs/${optional.experiment.capability}/spec.md`, spec);
  Object.assign(optional.experiment, { status: 'implemented', archivePath: archived });
  optional.inventory.state = 'complete';
  await optional.save();
  succeeds(f.run());
  await f.write(`${archived}/tasks.md`, '# Tasks\n- [ ] 1.1 Still unfinished\n');
  fails(f.run(), /implemented change has unfinished task/);
});

test('optional artifacts receive the same metadata, task, spec and link checks', async (t) => {
  const f = await fixture(t);
  const optional = await optionalFixture(f);
  await f.write(`${optional.base}/.openspec.yaml`, 'schema: unknown\n');
  fails(f.run(), /expected spec-driven schema/);
  await f.write(`${optional.base}/.openspec.yaml`, 'schema: spec-driven\ncreated: 2026-11-11\n');
  await f.write(`${optional.base}/design.md`, '[Missing](missing.md)\n');
  fails(f.run(), /missing local link missing.md/);
  await f.write(`${optional.base}/design.md`, '# Design\n');
  await f.write(`${optional.base}/tasks.md`, '# Tasks\n- [x] 1.1 Claimed progress\n');
  fails(f.run(), /Proposal-only optional inventory contains 1 completed/);
  await f.write(`${optional.base}/tasks.md`, '# Tasks\n- [ ] 1.1 Try it\n');
  await f.write(`${optional.base}/specs/undeclared/spec.md`, spec);
  fails(f.run(), /expected exactly one declared capability spec/);
});

test('optional inventory rejects malformed schema and lifecycle metadata', async (t) => {
  const f = await fixture(t);
  const optional = await optionalFixture(f);
  for (const invalid of [
    null, [], {},
    { ...optional.inventory, formatVersion: 2 },
    { ...optional.inventory, completionScope: 'required' },
    { ...optional.inventory, state: 'finished' },
    { ...optional.inventory, changes: {} },
    { ...optional.inventory, changes: [null] },
    { ...optional.inventory, changes: [{ ...optional.experiment, status: null }] },
    { ...optional.inventory, changes: [{ ...optional.experiment, status: undefined }] },
    { ...optional.inventory, changes: [{ ...optional.experiment, dependencies: 'add-example' }] },
    { ...optional.inventory, changes: [{ ...optional.experiment, dependencies: [null] }] },
    { ...optional.inventory, changes: [{ ...optional.experiment, id: '../add-example' }] },
    { ...optional.inventory, changes: [{ ...optional.experiment, completionScope: 'required' }] },
    { ...optional.inventory, ignoreTasks: true },
  ]) {
    await f.write('docs/experiments.json', JSON.stringify(invalid));
    assert.equal(f.run().status, 1, JSON.stringify(invalid));
  }
  await f.write('docs/experiments.json', '{broken');
  fails(f.run(), /docs\/experiments.json:/);
});

test('optional registration cannot steal present or omitted required ownership', async (t) => {
  const f = await fixture(t);
  const optional = await optionalFixture(f);
  for (const change of [
    { ...optional.experiment, id },
    { ...optional.experiment, capability },
    { ...optional.experiment, id: 'add-agent-memory-api' },
    { ...optional.experiment, capability: 'agent-memory-api' },
  ]) {
    optional.inventory.changes = [change];
    await optional.save();
    fails(f.run(), /Duplicate change ID|Duplicate capability owner|collides with reserved required scope/);
  }
  optional.inventory.changes = [optional.experiment];
  await optional.save();
  f.plan.changes[0].completionScope = 'optional';
  await f.savePlan();
  fails(f.run(), /required scope cannot be downgraded/);
});

test('the union rejects required-to-optional dependencies, unknown dependencies and cycles', async (t) => {
  const f = await fixture(t);
  const optional = await optionalFixture(f);
  f.plan.changes[0].dependencies = [optional.experiment.id];
  await f.savePlan();
  fails(f.run(), /required change cannot depend on optional experiment/);
  f.plan.changes[0].dependencies = [];
  await f.savePlan();
  optional.experiment.dependencies = ['add-missing'];
  await optional.save();
  fails(f.run(), /Unknown dependency/);
  optional.experiment.dependencies = [optional.experiment.id];
  await optional.save();
  fails(f.run(), /Dependency cycle/);
});

test('optional registration does not permit unrelated active or archived directories', async (t) => {
  const f = await fixture(t);
  await optionalFixture(f);
  await f.write('openspec/changes/add-unknown/tasks.md', '- [ ] 1.1 Unknown\n');
  fails(f.run(), /Unlisted active change: add-unknown/);
  await rm(path.join(f.root, 'openspec/changes/add-unknown'), { recursive: true });
  await f.write('openspec/changes/archive/2026-11-11-add-unknown/tasks.md', '- [x] 1.1 Unknown\n');
  fails(f.run(), /Unlisted archive:/);
});

test('optional names cannot select an archive container or an excluded source directory', async (t) => {
  const f = await fixture(t);
  const optional = await optionalFixture(f);
  for (const name of ['archive', 'target', 'coverage', 'result', 'result-checks']) {
    for (const field of ['id', 'capability']) {
      optional.inventory.changes = [{ ...optional.experiment, [field]: name }];
      await optional.save();
      fails(f.run(), /reserved planning path name/);
    }
  }
});

test('nested orphan baselines cannot escape the registered capability inventory', async (t) => {
  const f = await fixture(t);
  await optionalFixture(f);
  await f.write('openspec/specs/orphan/nested/spec.md', spec);
  fails(f.run(), /Unexpected baseline spec path: openspec\/specs\/orphan\/nested\/spec.md/);
});
