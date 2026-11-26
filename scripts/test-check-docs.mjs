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
  const saveRequiredOwners = () => write(
    'scripts/required-capabilities.mjs',
    `export const expectedCapabilities = ${JSON.stringify(Object.fromEntries(plan.changes.map((change) => [change.id, change.capability])))};\n`,
  );
  await write('scripts/check-docs.mjs', checker);
  await write('scripts/experiments.mjs', experimentsHelper);
  await write('docs/experiments.json', JSON.stringify({
    formatVersion: 1, state: 'proposal-only', completionScope: 'optional', changes: [],
  }));
  await write('fixtures/evaluation/example.json', JSON.stringify({
    format: 'mneme.fixture-file', version: 1, suite: 'example/basic', cases: [{ id: 'basic', expect: 'basic' }],
  }));
  await write('fixtures/evaluation/manifest.json', JSON.stringify({
    format: 'mneme.evaluation-fixtures',
    version: 1,
    fixtures: [{ id: 'example', suite: 'example/basic', path: 'example.json', capabilities: [capability] }],
  }));
  await saveRequiredOwners();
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
  return { root, plan, write, savePlan, saveRequiredOwners, run, archive };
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

test('active plans allow an in-progress change with partial checked tasks', async (t) => {
  const f = await fixture(t);
  f.plan.state = 'active';
  f.plan.changes[0].status = 'in_progress';
  await f.savePlan();
  await f.write(`${activePath}/tasks.md`, '# Tasks\n\n- [x] 1.1 Preserve source\n- [ ] 1.2 Archive after verification\n');
  succeeds(f.run());
});

test('in-progress changes with 100% tasks checked fail until archived', async (t) => {
  const f = await fixture(t);
  f.plan.state = 'active';
  f.plan.changes[0].status = 'in_progress';
  await f.savePlan();
  await f.write(`${activePath}/tasks.md`, '# Tasks\n\n- [x] 1.1 Preserve source\n');
  fails(f.run(), /in_progress change has 100% tasks checked \[x\] without archival/);

  await f.archive();
  const optional = await optionalFixture(f);
  optional.inventory.state = 'active';
  optional.experiment.status = 'in_progress';
  await optional.save();
  await f.write(`${optional.base}/tasks.md`, '# Tasks\n\n- [x] 1.1 Finish optional work\n');
  fails(f.run(), /in_progress optional change has 100% tasks checked \[x\] without archival/);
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

test('a change may archive deltas for several capabilities', async (t) => {
  const f = await fixture(t);
  const second = 'second';
  const secondSpec = '# Second\n\n### Requirement: Second behavior\n\nThe system SHALL behave.\n\n#### Scenario: Behavior holds\n\n- **WHEN** checked\n- **THEN** it holds\n';
  await f.write(`${activePath}/specs/${second}/spec.md`, secondSpec);
  await f.archive();
  await f.write(`openspec/specs/${second}/spec.md`, secondSpec);
  succeeds(f.run());
  await f.write(`openspec/specs/${second}/spec.md`, '# Second\n\n### Requirement: Different behavior\n\n#### Scenario: Different\n');
  fails(f.run(), /openspec\/specs\/second\/spec\.md: missing archived requirement Second behavior/);
  await f.write(`openspec/specs/${second}/spec.md`, secondSpec);
  await rm(path.join(f.root, `${archivePath}/specs/${capability}/spec.md`));
  fails(f.run(), new RegExp(`missing specs/${capability}/spec\\.md`));
});

test('an archived REMOVED section retires an earlier archived requirement', async (t) => {
  const f = await fixture(t);
  const second = 'second';
  const secondSpec = '# Second\n\n### Requirement: Second behavior\n\nThe system SHALL behave.\n\n#### Scenario: Behavior holds\n\n- **WHEN** checked\n- **THEN** it holds\n';
  const successor = '# Second\n\n### Requirement: Later behavior\n\nThe system SHALL behave later.\n\n#### Scenario: Later holds\n\n- **WHEN** checked\n- **THEN** it holds\n';
  await f.write(`${activePath}/specs/${second}/spec.md`, secondSpec);
  await f.archive();
  // The baseline dropped the requirement without any archived delta retiring it.
  await f.write(`openspec/specs/${second}/spec.md`, successor);
  fails(f.run(), /openspec\/specs\/second\/spec\.md: missing archived requirement Second behavior/);
  // An archived delta that removes it makes the baseline consistent again.
  await f.write(
    `openspec/changes/archive/2026-01-02-retire-second/specs/${second}/spec.md`,
    '# Second\n\n## REMOVED Requirements\n\n### Requirement: Second behavior\n\n**Reason**: superseded.\n\n**Migration**: use Later behavior.\n',
  );
  succeeds(f.run());
});

test('status prose must agree with the plan state', async (t) => {
  const f = await fixture(t);
  await f.archive();
  await f.write('README.md', 'Status: the other capabilities remain open.\n');
  fails(f.run(), /README\.md: status prose contradicts docs\/plan\.json \(state complete\)/);
  await f.write('README.md', 'Status: all 1 planned capabilities are complete.\n');
  succeeds(f.run());
  await f.write('README.md', 'Status: all one planned capabilities are complete.\n');
  succeeds(f.run());
  await f.write('README.md', 'Status: all two planned capabilities are complete.\n');
  fails(f.run(), /claims two planned capabilities but docs\/plan\.json has 1 product capability/);
  await f.write('README.md', 'Status: implemented.\n');
  await f.write('openspec/specs/README.md', 'The other seven capabilities are active proposals.\n');
  fails(f.run(), /openspec\/specs\/README\.md: status prose contradicts docs\/plan\.json/);
  await f.write('openspec/specs/README.md', 'Every implemented capability has a baseline.\n');
  await f.write('openspec/config.yaml', 'context: |\n  UI capabilities remain active and unimplemented.\n');
  fails(f.run(), /openspec\/config\.yaml: status prose contradicts docs\/plan\.json/);
  await f.write('openspec/config.yaml', 'context: |\n  All behavior is specified.\n');
  succeeds(f.run());
});

test('pending plans reject status prose that claims completion', async (t) => {
  const f = await fixture(t);
  await f.write('AGENTS.md', 'All 1 planned capabilities are complete.\n');
  fails(f.run(), /AGENTS\.md: status prose claims every capability is implemented while docs\/plan\.json is proposal-only/);
  await f.write('AGENTS.md', 'The remaining capabilities remain open.\n');
  succeeds(f.run());
});

test('in-progress changes with an active directory and no archive are valid', async (t) => {
  const f = await fixture(t);
  f.plan.state = 'active';
  f.plan.changes[0].status = 'in_progress';
  await f.savePlan();
  await f.write(`${activePath}/tasks.md`, '# Tasks\n\n- [x] 1.1 Preserve source\n- [ ] 1.2 Second step\n');
  succeeds(f.run());
  await f.write(`${archivePath}/leftover.txt`, 'premature archive');
  fails(f.run(), /active change already has an archive directory/);
  await rm(path.join(f.root, archivePath), { recursive: true, force: true });
  f.plan.changes[0].archivePath = archivePath;
  await f.savePlan();
  fails(f.run(), /only implemented changes may have archivePath/);
});

test('tooling capabilities do not count as planned product capabilities', async (t) => {
  const f = await fixture(t);
  const toolingId = 'add-tooling';
  const toolingCapability = 'tooling-gate';
  const toolingArchive = `openspec/changes/archive/2026-11-10-${toolingId}`;
  const toolingSpec = '# Tooling\n\n### Requirement: Tooling gate\n\nThe gate SHALL run.\n\n#### Scenario: Gate runs\n\n- **WHEN** checked\n- **THEN** it runs\n';
  await f.write(`${toolingArchive}/.openspec.yaml`, 'schema: spec-driven\ncreated: 2026-11-10\n');
  await f.write(`${toolingArchive}/proposal.md`, '# Proposal\n\nCapability: `tooling-gate`.\n');
  await f.write(`${toolingArchive}/design.md`, '# Design\n\nAssurance tooling.\n');
  await f.write(`${toolingArchive}/tasks.md`, '# Tasks\n\n- [x] 1.1 Add the gate\n');
  await f.write(`${toolingArchive}/specs/${toolingCapability}/spec.md`, toolingSpec);
  await f.write(`openspec/specs/${toolingCapability}/spec.md`, toolingSpec);
  f.plan.changes.push({
    id: toolingId, capability: toolingCapability, kind: 'tooling', phase: 1, dependencies: [],
    status: 'implemented', archivePath: toolingArchive,
  });
  await f.saveRequiredOwners();
  await f.archive();
  await f.write('README.md', 'Status: all 1 planned capabilities are complete.\n');
  succeeds(f.run());
  await f.write('README.md', 'Status: all two planned capabilities are complete.\n');
  fails(f.run(), /claims two planned capabilities but docs\/plan\.json has 1 product capabilit/);
  await f.write('README.md', 'Status: implemented.\n');
  f.plan.changes[0].kind = 'product';
  await f.savePlan();
  fails(f.run(), /add-example: unsupported kind "product"/);
});

test('fetched Lake packages and vendored sources are not scanned for links', async (t) => {
  const f = await fixture(t);
  await f.write('proofs/kernel/.lake/packages/aeneas/README.md', '[Docs](./doc.html)\n');
  await f.write('vendor/rats/README.md', '[Docs](./doc.html)\n');
  succeeds(f.run());
  await f.write('proofs/kernel/README.md', '[Docs](./doc.html)\n');
  fails(f.run(), /proofs\/kernel\/README\.md: missing local link \.\/doc\.html/);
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

test('a valid optional change is checked without becoming required work', async (t) => {
  const f = await fixture(t);
  const optional = await optionalFixture(f);
  await f.archive();
  succeeds(f.run());
  optional.inventory.state = 'active';
  optional.experiment.status = 'in_progress';
  await optional.save();
  await f.write(`${optional.base}/tasks.md`, '# Tasks\n- [x] 1.1 Start experiment\n- [ ] 1.2 Finish experiment\n');
  succeeds(f.run());
});

test('optional lifecycle artifacts are checked and implemented archives are complete', async (t) => {
  const f = await fixture(t);
  const optional = await optionalFixture(f);
  await f.write(`${optional.base}/.openspec.yaml`, 'schema: unknown\n');
  fails(f.run(), /expected spec-driven schema/);
  await f.write(`${optional.base}/.openspec.yaml`, 'schema: spec-driven\ncreated: 2026-11-11\n');
  await f.write(`${optional.base}/design.md`, '[Missing](missing.md)\n');
  fails(f.run(), /missing local link missing.md/);
  await f.write(`${optional.base}/design.md`, '# Optional design\n');
  await f.write(`${optional.base}/tasks.md`, '# Tasks\n- [x] 1.1 Claimed progress\n');
  fails(f.run(), /Proposal-only optional inventory contains 1 completed/);
  await f.write(`${optional.base}/tasks.md`, '# Tasks\n- [ ] 1.1 Try it\n');
  await f.write(`${optional.base}/nested/tasks.md`, '# Nested tasks\n- [ ] 9.1 Hidden task\n');
  fails(f.run(), /exactly one tasks\.md at its root/);
  await rm(path.join(f.root, `${optional.base}/nested`), { recursive: true });
  await f.write(`${optional.base}/specs/undeclared/spec.md`, spec);
  fails(f.run(), /must have exactly its declared capability spec/);
  await rm(path.join(f.root, `${optional.base}/specs/undeclared`), { recursive: true });

  const archived = `openspec/changes/archive/2026-11-11-${optional.experiment.id}`;
  await mkdir(path.dirname(path.join(f.root, archived)), { recursive: true });
  await rename(path.join(f.root, optional.base), path.join(f.root, archived));
  await f.write(`${archived}/tasks.md`, '# Tasks\n- [x] 1.1 Finish experiment\n');
  await f.write(`openspec/specs/${optional.experiment.capability}/spec.md`, spec);
  Object.assign(optional.experiment, { status: 'implemented', archivePath: archived });
  optional.inventory.state = 'complete';
  await optional.save();
  succeeds(f.run());
  await f.write('openspec/specs/unknown/spec.md', spec);
  assert.equal(f.run().status, 1);
  await rm(path.join(f.root, 'openspec/specs/unknown'), { recursive: true });
  await f.write(`${archived}/tasks.md`, '# Tasks\n- [ ] 1.1 Still unfinished\n');
  fails(f.run(), /implemented optional change has unfinished task/);
});

test('malformed optional inventories fail closed', async (t) => {
  const f = await fixture(t);
  const optional = await optionalFixture(f);
  const invalidInventories = [
    null, [], {},
    { ...optional.inventory, formatVersion: 2 },
    { ...optional.inventory, completionScope: 'required' },
    { ...optional.inventory, state: 'finished' },
    {
      ...optional.inventory,
      state: 'complete',
      changes: [{ ...optional.experiment, status: 'implemented', archivePath: 'openspec/changes/archive/../add-example' }],
    },
    { ...optional.inventory, changes: {} },
    { ...optional.inventory, changes: [null] },
    { ...optional.inventory, changes: [{ ...optional.experiment, status: null }] },
    { ...optional.inventory, changes: [{ ...optional.experiment, status: undefined }] },
    { ...optional.inventory, changes: [{ ...optional.experiment, dependencies: 'add-example' }] },
    { ...optional.inventory, changes: [{ ...optional.experiment, dependencies: [null] }] },
    { ...optional.inventory, changes: [{ ...optional.experiment, id: '../add-example' }] },
    { ...optional.inventory, changes: [{ ...optional.experiment, completionScope: 'required' }] },
    { ...optional.inventory, ignoreTasks: true },
  ];
  for (const invalid of invalidInventories) {
    await f.write('docs/experiments.json', JSON.stringify(invalid));
    assert.equal(f.run().status, 1, JSON.stringify(invalid));
  }
  await f.write('docs/experiments.json', '{broken');
  fails(f.run(), /docs\/experiments\.json:/);
  await f.write('docs/experiments.json', JSON.stringify(optional.inventory));
  await rm(path.join(f.root, 'docs/experiments.json'));
  fails(f.run(), /required optional inventory is missing/);
});

test('optional ownership and dependency ambiguity cannot weaken the required plan', async (t) => {
  const f = await fixture(t);
  const optional = await optionalFixture(f);
  for (const change of [
    { ...optional.experiment, id },
    { ...optional.experiment, capability },
  ]) {
    optional.inventory.changes = [change];
    await optional.save();
    fails(f.run(), /collides with required ownership|Duplicate change ID|Duplicate capability owner/);
  }
  optional.inventory.changes = [optional.experiment];
  f.plan.changes[0].dependencies = [optional.experiment.id];
  await optional.save();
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

test('optional inventory rejects duplicate IDs and capability owners', async (t) => {
  const f = await fixture(t);
  const optional = await optionalFixture(f);
  optional.inventory.changes = [
    optional.experiment,
    { ...optional.experiment, capability: 'another-optional-capability' },
  ];
  await optional.save();
  fails(f.run(), /Duplicate optional change ID/);
  optional.inventory.changes = [
    optional.experiment,
    { ...optional.experiment, id: 'add-another-optional-example' },
  ];
  await optional.save();
  fails(f.run(), /Duplicate optional capability owner/);
});

test('a required owner cannot disappear and be re-registered as optional', async (t) => {
  const f = await fixture(t);
  const optional = await optionalFixture(f);
  const required = f.plan.changes[0];
  f.plan.changes = [];
  optional.experiment.id = required.id;
  optional.experiment.capability = required.capability;
  await f.savePlan();
  await optional.save();
  fails(f.run(), /Required scope missing or ambiguous|collides with reserved required scope/);
});

test('only validated optional paths are excluded; unknown active paths still fail', async (t) => {
  const f = await fixture(t);
  const optional = await optionalFixture(f);
  await f.write('openspec/changes/add-unknown/tasks.md', '- [ ] 1.1 Unknown\n');
  fails(f.run(), /Unlisted active change: add-unknown/);
  await rm(path.join(f.root, 'openspec/changes/add-unknown'), { recursive: true });
  await f.write(`${optional.base}/specs/${optional.experiment.capability}/spec.md`, '');
  const invalidOptional = f.run();
  fails(invalidOptional, /specification must contain requirements and scenarios/);
  assert.match(invalidOptional.output, /Unlisted active change: add-optional-example/);
});

test('optional names cannot claim reserved or generated paths', async (t) => {
  const f = await fixture(t);
  const optional = await optionalFixture(f);
  for (const name of ['archive', 'target', 'coverage', 'result', 'result-checks', 'vendor']) {
    for (const field of ['id', 'capability']) {
      optional.inventory.changes = [{ ...optional.experiment, [field]: name }];
      await optional.save();
      fails(f.run(), /reserved planning path name/);
    }
  }
});

test('eval-graduation requires at least one registered mneme-eval suite when promoted to plan.json', async (t) => {
  const f = await fixture(t);
  await f.archive();

  const gradId = 'add-graduated-feature';
  const gradCap = 'graduated-feature';
  const gradArchive = `openspec/changes/archive/2026-11-26-${gradId}`;
  const gradSpec = '# Graduated\n\n### Requirement: Graduated behavior\n\nThe system SHALL behave.\n\n#### Scenario: Works\n\n- **WHEN** invoked\n- **THEN** it works\n';
  await f.write(`${gradArchive}/.openspec.yaml`, 'schema: spec-driven\ncreated: 2026-11-26\n');
  await f.write(`${gradArchive}/proposal.md`, `# Proposal\n\nCapability: \`${gradCap}\`.\n`);
  await f.write(`${gradArchive}/design.md`, '# Design\n\nGraduated from experiments.\n');
  await f.write(`${gradArchive}/tasks.md`, '# Tasks\n\n- [x] 1.1 Implement graduated feature\n');
  await f.write(`${gradArchive}/specs/${gradCap}/spec.md`, gradSpec);
  await f.write(`openspec/specs/${gradCap}/spec.md`, gradSpec);

  f.plan.changes.push({
    id: gradId,
    capability: gradCap,
    phase: 21,
    dependencies: [],
    status: 'implemented',
    graduatedFrom: 'experiments',
    archivePath: gradArchive,
  });
  await f.savePlan();
  await f.saveRequiredOwners();

  // Without any registered mneme-eval suite for graduated-feature, graduation fails closed.
  fails(f.run(), /capability graduated-feature in docs\/plan\.json requires at least one registered mneme-eval suite/);

  // Registering a suite whose fixture file is missing also fails closed.
  await f.write('fixtures/evaluation/manifest.json', JSON.stringify({
    format: 'mneme.evaluation-fixtures',
    version: 1,
    fixtures: [
      { id: 'example', suite: 'example/basic', path: 'example.json', capabilities: [capability] },
      { id: 'graduated-feature', suite: 'graduated/basic', path: 'missing-graduated.json', capabilities: [gradCap] },
    ],
  }));
  fails(f.run(), /missing fixture file fixtures\/evaluation\/missing-graduated\.json/);

  // Adding the real fixture file satisfies the eval-graduation gate.
  await f.write('fixtures/evaluation/graduated.json', JSON.stringify({
    format: 'mneme.fixture-file',
    version: 1,
    suite: 'graduated/basic',
    cases: [{ id: 'graduated-case', expect: 'graduated-case' }],
  }));
  await f.write('fixtures/evaluation/manifest.json', JSON.stringify({
    format: 'mneme.evaluation-fixtures',
    version: 1,
    fixtures: [
      { id: 'example', suite: 'example/basic', path: 'example.json', capabilities: [capability] },
      { id: 'graduated-feature', suite: 'graduated/basic', path: 'graduated.json', capabilities: [gradCap] },
    ],
  }));
  succeeds(f.run());
});

test('eval-graduation gate also blocks planned changes explicitly graduated from experiments without a suite', async (t) => {
  const f = await fixture(t);
  f.plan.changes[0].graduatedFrom = 'experiments';
  await f.savePlan();
  // Remove the suite covering `example`.
  await f.write('fixtures/evaluation/manifest.json', JSON.stringify({
    format: 'mneme.evaluation-fixtures',
    version: 1,
    fixtures: [],
  }));
  fails(f.run(), /capability example in docs\/plan\.json requires at least one registered mneme-eval suite/);

  // Restoring via acceptance/required-capabilities.json + manifest.json passes.
  await f.write('fixtures/evaluation/manifest.json', JSON.stringify({
    format: 'mneme.evaluation-fixtures',
    version: 1,
    fixtures: [{ id: 'ex-suite', suite: 'custom/suite', path: 'example.json' }],
  }));
  await f.write('acceptance/required-capabilities.json', JSON.stringify({
    format: 'mneme.required-capabilities',
    version: 1,
    capabilities: [{
      capability,
      change: id,
      suites: ['custom/suite'],
      cases: { 'custom/suite': ['basic'] },
    }],
  }));
  succeeds(f.run());
});
