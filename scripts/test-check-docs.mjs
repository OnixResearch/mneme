import assert from 'node:assert/strict';
import { mkdtemp, mkdir, readFile, rename, rm, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import test from 'node:test';

const checker = await readFile(new URL('./check-docs.mjs', import.meta.url), 'utf8');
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
