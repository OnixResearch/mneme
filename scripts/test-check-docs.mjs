import assert from 'node:assert/strict';
import { mkdtemp, mkdir, readFile, rename, rm, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { spawn } from 'node:child_process';
import { describe, test } from 'node:test';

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
    let timer = null;
    let timedOut = false;
    if (options.timeout > 0) {
      timer = setTimeout(() => {
        timedOut = true;
        child.kill('SIGTERM');
      }, options.timeout);
    }
    child.stdout.on('data', (chunk) => stdoutChunks.push(chunk));
    child.stderr.on('data', (chunk) => stderrChunks.push(chunk));
    child.on('error', (error) => {
      if (timer) clearTimeout(timer);
      if (!settled) {
        settled = true;
        reject(error);
      }
    });
    child.on('close', (status, signal) => {
      if (timer) clearTimeout(timer);
      if (!settled) {
        settled = true;
        resolve({
          status,
          signal: timedOut ? (signal ?? 'SIGTERM') : signal,
          stdout: Buffer.concat(stdoutChunks).toString('utf8'),
          stderr: Buffer.concat(stderrChunks).toString('utf8'),
        });
      }
    });
  });
}

const checker = await readFile(new URL('./check-docs.mjs', import.meta.url), 'utf8');
const experimentsHelper = await readFile(new URL('./experiments.mjs', import.meta.url), 'utf8');
const coreDependency = await readFile(new URL('./verify-core-dependency.mjs', import.meta.url), 'utf8');
const id = 'add-example';
const capability = 'example';
const suite = 'example/basic';
const fixtureManifestPath = 'fixtures/evaluation/manifest.json';
const requiredCapsPath = 'acceptance/required-capabilities.json';
const binding = { capability, change: id, suites: [suite], cases: { [suite]: ['basic'] } };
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
  const saveBinding = (entry = binding) => write(requiredCapsPath, JSON.stringify({
    format: 'mneme.required-capabilities', version: 1, capabilities: [entry],
  }));
  const saveRequiredOwners = () => write(
    'scripts/required-capabilities.mjs',
    `export const expectedCapabilities = ${JSON.stringify(Object.fromEntries(plan.changes.map((change) => [change.id, change.capability])))};\n`,
  );
  await write('scripts/check-docs.mjs', checker);
  await write('scripts/experiments.mjs', experimentsHelper);
  await write('scripts/verify-core-dependency.mjs', coreDependency);
  await write('docs/experiments.json', JSON.stringify({
    formatVersion: 1, state: 'proposal-only', completionScope: 'optional', changes: [],
  }));
  await write('fixtures/evaluation/example.json', JSON.stringify({
    format: 'mneme.fixture-file', version: 1, suite, cases: [{ id: 'basic', expect: 'basic' }],
  }));
  await write(fixtureManifestPath, JSON.stringify({
    format: 'mneme.evaluation-fixtures',
    version: 1,
    fixtures: [{ id: capability, suite, path: 'example.json', capabilities: [capability] }],
  }));
  await saveRequiredOwners();
  await write(`${activePath}/.openspec.yaml`, 'schema: spec-driven\ncreated: 2026-11-10\n');
  await write(`${activePath}/proposal.md`, '# Proposal\n\nCapability: `example`.\n');
  await write(`${activePath}/design.md`, '# Design\n\nPreserve exact source.\n');
  await write(`${activePath}/tasks.md`, '# Tasks\n\n- [ ] 1.1 Preserve source\n');
  await write(`${activePath}/specs/${capability}/spec.md`, spec);
  await savePlan();
  const run = async (options = {}) => {
    const result = await spawnAsync(process.execPath, [path.join(root, 'scripts/check-docs.mjs')], options);
    return { status: result.status, signal: result.signal, output: `${result.stdout}${result.stderr}` };
  };
  const archive = async () => {
    await mkdir(path.dirname(path.join(root, archivePath)), { recursive: true });
    await rename(path.join(root, activePath), path.join(root, archivePath));
    await write(`${archivePath}/tasks.md`, '# Tasks\n\n- [x] 1.1 Preserve source\n');
    await write(baselinePath, spec);
    plan.state = 'complete';
    Object.assign(plan.changes[0], { status: 'implemented', archivePath });
    await savePlan();
    await saveBinding();
  };
  return { root, plan, write, savePlan, saveBinding, saveRequiredOwners, run, archive };
}

function succeeds(result) {
  assert.equal(result.status, 0, result.output);
}

function fails(result, message) {
  assert.equal(result.status, 1, result.output);
  assert.match(result.output, message);
}

describe('check-docs', { concurrency: true }, () => {
test('proposal-only plans remain valid without explicit change statuses', async (t) => {
  const f = await fixture(t);
  succeeds(await f.run());
});

test('active plans allow an in-progress change with partial checked tasks', async (t) => {
  const f = await fixture(t);
  f.plan.state = 'active';
  f.plan.changes[0].status = 'in_progress';
  await f.savePlan();
  await f.write(`${activePath}/tasks.md`, '# Tasks\n\n- [x] 1.1 Preserve source\n- [ ] 1.2 Archive after verification\n');
  succeeds(await f.run());
});

test('in-progress changes with 100% tasks checked fail until archived', async (t) => {
  const f = await fixture(t);
  f.plan.state = 'active';
  f.plan.changes[0].status = 'in_progress';
  await f.savePlan();
  await f.write(`${activePath}/tasks.md`, '# Tasks\n\n- [x] 1.1 Preserve source\n');
  fails(await f.run(), /in_progress change has 100% tasks checked \[x\] without archival/);

  await f.archive();
  const optional = await optionalFixture(f);
  optional.inventory.state = 'active';
  optional.experiment.status = 'in_progress';
  await optional.save();
  await f.write(`${optional.base}/tasks.md`, '# Tasks\n\n- [x] 1.1 Finish optional work\n');
  fails(await f.run(), /in_progress optional change has 100% tasks checked \[x\] without archival/);
});

test('implemented archive with completed tasks and baseline permits a complete plan', async (t) => {
  const f = await fixture(t);
  await f.archive();
  succeeds(await f.run());
});

test('archive does not make unfinished implementation tasks complete', async (t) => {
  const f = await fixture(t);
  await f.archive();
  await f.write(`${archivePath}/tasks.md`, '# Tasks\n\n- [ ] 1.1 Preserve source\n');
  fails(await f.run(), /implemented change has unfinished task 1\.1/);
});

test('implemented changes require a populated baseline', async (t) => {
  const f = await fixture(t);
  await f.archive();
  await rm(path.join(f.root, baselinePath));
  fails(await f.run(), /implemented change has no baseline/);
  await f.write(baselinePath, '# Empty baseline\n');
  fails(await f.run(), /baseline must contain requirements and scenarios/);
});

test('baseline cannot silently omit an archived requirement', async (t) => {
  const f = await fixture(t);
  await f.archive();
  await f.write(baselinePath, spec.replace('Requirement: Preserve source', 'Requirement: Different behavior'));
  fails(await f.run(), /missing archived requirement Preserve source/);
});

test('implemented change cannot retain an active directory', async (t) => {
  const f = await fixture(t);
  await f.archive();
  await f.write(`${activePath}/leftover.txt`, 'unfinished move');
  fails(await f.run(), /implemented change still has an active directory/);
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
    fails(await f.run(), /implemented change requires archivePath/);
  }
});

test('active changes cannot claim or retain an archive', async (t) => {
  const f = await fixture(t);
  f.plan.state = 'active';
  f.plan.changes[0].archivePath = archivePath;
  await f.savePlan();
  fails(await f.run(), /only implemented changes may have archivePath/);
  delete f.plan.changes[0].archivePath;
  await f.savePlan();
  await f.write(`${archivePath}/leftover.txt`, 'stale archive');
  fails(await f.run(), /active change already has an archive directory/);
});

test('the same change cannot have two archive directories', async (t) => {
  const f = await fixture(t);
  await f.archive();
  await f.write(`openspec/changes/archive/2026-11-11-${id}/leftover.txt`, 'duplicate');
  fails(await f.run(), /multiple archive directories claim this change/);
});

test('complete plans reject pending changes', async (t) => {
  const f = await fixture(t);
  f.plan.state = 'complete';
  await f.savePlan();
  fails(await f.run(), /complete plan requires implemented status/);
});

test('stated totals must equal their source', async (t) => {
  const f = await fixture(t);
  await f.write('docs/architecture.md', '# Architecture\n\nThe plan has twenty-six product capabilities.\n');
  fails(await f.run(), /docs\/architecture\.md:3: states "twenty-six product capabilities" but there are 1 product capabilities in docs\/plan\.json/);
  await f.write('docs/architecture.md', '# Architecture\n\nThe engine owns eleven headless backend libraries.\n');
  fails(await f.run(), /states "eleven headless backend libraries" but there are 12 pinned engine crates/);
  await f.write('docs/architecture.md', '# Architecture\n\nOne product capability; twelve backend libraries; the product capabilities are in plan.json.\n\n```text\n3 tooling capabilities\n```\n');
  succeeds(await f.run());
});

test('only a complete plan may be described as complete', async (t) => {
  const f = await fixture(t);
  await f.write('prompts/implement-mneme.md', '# Prompt\n\nThe current plan is complete.\n');
  fails(await f.run(), /prompts\/implement-mneme\.md:3: "current plan is complete" contradicts docs\/plan\.json \(state proposal-only\)/);
  await f.archive();
  succeeds(await f.run());
});

test('proposal-only plans reject lifecycle progress and checked tasks', async (t) => {
  const f = await fixture(t);
  f.plan.changes[0].status = 'in_progress';
  await f.savePlan();
  fails(await f.run(), /proposal-only plan requires planned status/);
  delete f.plan.changes[0].status;
  await f.savePlan();
  await f.write(`${activePath}/tasks.md`, '# Tasks\n\n- [x] 1.1 Preserve source\n');
  fails(await f.run(), /Proposal-only plan contains 1 completed implementation tasks/);
});

test('unrecognized and null statuses do not default to planned', async (t) => {
  const f = await fixture(t);
  for (const status of ['done', null]) {
    f.plan.changes[0].status = status;
    await f.savePlan();
    fails(await f.run(), /unsupported status/);
  }
});

test('archiving still requires repairing relative document links', async (t) => {
  const f = await fixture(t);
  await f.write('README.md', `[Proposal](${activePath}/proposal.md)\n`);
  await f.archive();
  fails(await f.run(), /missing local link openspec\/changes\/add-example\/proposal\.md/);
  await f.write('README.md', `[Proposal](${archivePath}/proposal.md)\n`);
  succeeds(await f.run());
});

test('generated build directories are excluded without ignoring source links', async (t) => {
  const f = await fixture(t);
  for (const dir of ['target', '.direnv', 'coverage', 'result', 'result-checks']) {
    await f.write(`${dir}/generated.md`, '[Generated link](missing-file.md)\n');
  }
  succeeds(await f.run());
  await f.write('docs/source.md', '[Source link](missing-file.md)\n');
  fails(await f.run(), /docs\/source\.md: missing local link missing-file\.md/);
});

test('heading anchors follow GitHub rendering of inline Markdown', async (t) => {
  const f = await fixture(t);
  await f.write('docs/headings.md', [
    '## `max_rows` limit',
    '## snake_case and _emphasis_',
    '## See [the docs](a.md) here',
    '## Library API (`mneme_cli::globalworkspace`)',
    '## Bounded Why-Not provenance (`explain_missing`)',
    '## Look ![alt text](img.png)',
    '## ``a ` b`` and **strong** ~~struck~~ \\_escaped\\_',
    '## Repeated',
    '## Repeated',
    '## Repeated',
  ].join('\n\n'));
  await f.write('docs/benchmarks.md', '# Benchmarks\n\n## LongMemEval_S\n');
  await f.write('docs/a.md', '# A\n');
  await f.write('docs/img.png', '');
  const anchors = [
    'max_rows-limit', 'snake_case-and-emphasis', 'see-the-docs-here',
    'library-api-mneme_cliglobalworkspace', 'bounded-why-not-provenance-explain_missing',
    'look-alt-text', 'a--b-and-strong-struck-_escaped_', 'repeated', 'repeated-1', 'repeated-2',
  ];
  await f.write('README.md', [
    ...anchors.map((anchor) => `[${anchor}](docs/headings.md#${anchor})`),
    '[LongMemEval_S](docs/benchmarks.md#longmemeval_s)',
  ].join('\n'));
  succeeds(await f.run());

  // Anchors from deleting every `_`, backtick, `*` and `~` before slugging.
  const stale = ['maxrows-limit', 'snakecase-and-emphasis', 'library-api-mnemecliglobalworkspace',
    'bounded-why-not-provenance-explainmissing', 'see-the-docsamd-here', 'repeated-3'];
  await f.write('README.md', [
    ...stale.map((anchor) => `[${anchor}](docs/headings.md#${anchor})`),
    '[LongMemEvalS](docs/benchmarks.md#longmemevals)',
  ].join('\n'));
  const result = await f.run();
  for (const anchor of stale) fails(result, new RegExp(`missing Markdown anchor docs/headings\\.md#${anchor}$`, 'm'));
  fails(result, /missing Markdown anchor docs\/benchmarks\.md#longmemevals$/m);
});

const escapeRegExp = (text) => text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
const anchorLinks = (file, anchors) => anchors.map((anchor) => `[${anchor}](${file}#${anchor})`).join('\n');
function missingAnchors(result, file, anchors) {
  for (const anchor of anchors) {
    fails(result, new RegExp(`missing Markdown anchor ${escapeRegExp(`${file}#${anchor}`)}$`, 'm'));
  }
}

test('heading anchors render links, references, character references and inline HTML as GFM does', async (t) => {
  const f = await fixture(t);
  await f.write('docs/a.md', '# A\n');
  await f.write('docs/i.png', '');
  await f.write('docs/foo(bar).md', '# Foo\n');
  await f.write('docs/headings.md', [
    '# [Read](a.md "Part (I")',
    '## [Balanced](foo(bar).md)',
    '## [Angle](<a.md> "t")',
    '## [a [b] c](a.md)',
    // The inner link deactivates the outer `[`, so `(b.md)` is text, not a link.
    '## [outer [inner](a.md) text](b.md)',
    '## [![logo](i.png) Home](a.md)',
    '## See [guide][ref]',
    '## [Ref]',
    '## A &amp; B &#x41;',
    '## <em>Hi</em> <a href="a.md">there</a>',
    '## `&amp; <em>` code',
    '[ref]: a.md',
  ].join('\n\n'));
  await f.write('README.md', `${anchorLinks('docs/headings.md', [
    'read', 'balanced', 'angle', 'a-b-c', 'outer-inner-textbmd', 'logo-home', 'see-guide', 'ref', 'a--b-a',
    'hi-there', 'amp-em-code',
  ])}\n[Balanced file](docs/foo(bar).md)\n`);
  succeeds(await f.run());

  // Anchors from counting title parentheses as link syntax, rendering
  // references, character references and HTML tags as source text.
  const stale = ['reada-part-i', 'see-guideref', 'a-amp-b-x41', 'emhiem-a-hrefamdtherea', 'amp-code'];
  await f.write('README.md', `${anchorLinks('docs/headings.md', stale)}\n[Missing](docs/foo(baz).md)\n`);
  const result = await f.run();
  missingAnchors(result, 'docs/headings.md', stale);
  fails(result, /missing local link docs\/foo\(baz\)\.md$/m);
  assert.doesNotMatch(result.output, /b\.md/);
});

test('heading anchors come from parsed headings, never from code', async (t) => {
  const f = await fixture(t);
  await f.write('docs/a.md', '# A\n');
  await f.write('docs/blocks.md', [
    // `~~~info` cannot close a `~~~` fence: only spaces and tabs may follow a closer.
    '~~~', '~~~info', '## Inside code', '~~~', '',
    '## After code', '',
    'Setext One', '===', '',
    'Setext Two', '---', '',
    '> ## Quoted', '',
    '    ## Indented code', '',
    '- ## In list', '',
    '```', '[nope]: a.md', '```', '',
    '## X [y][nope]', '',
  ].join('\n'));
  const anchors = ['after-code', 'setext-one', 'setext-two', 'quoted', 'in-list', 'x-ynope'];
  await f.write('README.md', anchorLinks('docs/blocks.md', anchors));
  succeeds(await f.run());

  const code = ['inside-code', 'indented-code', 'x-y'];
  await f.write('README.md', anchorLinks('docs/blocks.md', code));
  missingAnchors(await f.run(), 'docs/blocks.md', code);
});

test('repeated heading anchors skip every ID already issued, as github-slugger does', async (t) => {
  const f = await fixture(t);
  await f.write('docs/slugs.md', ['# A', '# A-1', '# A', '# A‿B', '# x²'].join('\n\n'));
  await f.write('README.md', anchorLinks('docs/slugs.md', ['a', 'a-1', 'a-2', 'a‿b', 'x']));
  succeeds(await f.run());

  // U+203F is connector punctuation, which github-slugger keeps; superscript
  // two is an other number, which it removes.
  const stale = ['a-3', 'ab', 'x²', 'x2'];
  await f.write('README.md', anchorLinks('docs/slugs.md', stale));
  missingAnchors(await f.run(), 'docs/slugs.md', stale);
});

test('leading YAML front matter is not Markdown, so its closing line never underlines a heading', async (t) => {
  const f = await fixture(t);
  // The shape of skills/mneme/SKILL.md: GitHub renders the front matter as a
  // metadata table, and the first heading is `#demo-skill`.
  await f.write('skills/demo/SKILL.md', [
    '---', 'name: demo', 'description: Author `.mneme` [notes](missing.md).', '---', '', '# Demo Skill', '',
  ].join('\n'));
  await f.write('docs/dots.md', ['---', 'title: [Dots](gone.md)', '...', '', '# Dots', ''].join('\n'));
  await f.write('README.md', `${anchorLinks('skills/demo/SKILL.md', ['demo-skill'])}\n${anchorLinks('docs/dots.md', ['dots'])}\n`);
  succeeds(await f.run());

  // The ID the closing `---` would issue as a Setext underline.
  const setext = ['name-demodescription-author-mneme-notes'];
  await f.write('README.md', anchorLinks('skills/demo/SKILL.md', setext));
  const result = await f.run();
  missingAnchors(result, 'skills/demo/SKILL.md', setext);
  assert.doesNotMatch(result.output, /missing\.md|gone\.md/);
});

test('GFM table cells are parsed one by one, so a backtick never pairs across cells or rows', async (t) => {
  const f = await fixture(t);
  await f.write('docs/a.md', '# A\n');
  const table = (link) => [
    'Intro [ok](a.md)',
    '| Name | Link |',
    '| ---- | :--: |',
    `\`open | [read](${link})`,
    'close` | rest',
    // `\|` is a pipe inside the cell; a third cell is beyond the header and never rendered.
    '| `a\\|b` | [pipe](a.md) | [extra](gone.md) |',
    '',
  ].join('\n');
  await f.write('docs/table.md', table('a.md'));
  succeeds(await f.run());

  await f.write('docs/table.md', table('missing.md'));
  const result = await f.run();
  fails(result, /docs\/table\.md: missing local link missing\.md$/m);
  assert.doesNotMatch(result.output, /gone\.md/);
});

test('every HTML5 named character reference decodes, and an unknown name renders literally', async (t) => {
  const f = await fixture(t);
  await f.write('docs/entities.md', [
    '# Fancy &hookleftarrow; arrow',
    '# Fancy hookleftarrow arrow',
    '# Long &CounterClockwiseContourIntegral; &Agrave; &fjlig;',
    '# Unknown &zzzz; name',
  ].join('\n\n'));
  // `↩` and `∳` are symbols the slugger deletes; `À` and the `fj` of `&fjlig;` are letters.
  const anchors = ['fancy--arrow', 'fancy-hookleftarrow-arrow', 'long--à-fj', 'unknown-zzzz-name'];
  await f.write('README.md', anchorLinks('docs/entities.md', anchors));
  succeeds(await f.run());

  // An undecoded first heading would take `fancy-hookleftarrow-arrow` and push
  // the second heading to a `-1` suffix GitHub never issues.
  const stale = ['fancy-hookleftarrow-arrow-1', 'long--agrave-fjlig', 'unknown--name'];
  await f.write('README.md', anchorLinks('docs/entities.md', stale));
  missingAnchors(await f.run(), 'docs/entities.md', stale);
});

test('a link deactivates each earlier link opener once, so nested labels parse in linear time', async (t) => {
  const f = await fixture(t);
  // Linear parsing takes well under a second; rewalking every opener below
  // each link (2 × 10^10 steps) takes tens of seconds.
  const openers = 100_000;
  await f.write('docs/brackets.md', `${'[ '.repeat(openers)}${'![ '.repeat(openers)}${'[x](https://example.com) '.repeat(openers)}\n`);
  const result = await f.run({ timeout: 10_000 });
  assert.equal(result.signal, null, 'the checker rewalked every opener below each link');
  succeeds(result);
});

test('closing a link that adds no emphasis delimiter skips the outstanding ones, so it parses in linear time', async (t) => {
  const f = await fixture(t);
  // Each plain link closes above every unmatched `*` opener. Linear parsing
  // takes well under a second; walking the openers once per link
  // (2.25 × 10^10 steps) takes tens of seconds.
  const count = 150_000;
  await f.write('docs/emphasis.md', `${'*a '.repeat(count)}${'[x](https://example.com) '.repeat(count)}\n`);
  const result = await f.run({ timeout: 10_000 });
  assert.equal(result.signal, null, 'the checker walked every outstanding delimiter on each link');
  succeeds(result);
});

test('a footnote paragraph indented four spaces is footnote text whose links are checked, not indented code', async (t) => {
  const f = await fixture(t);
  await f.write('docs/a.md', '# A\n');
  const notes = (link) => [
    'Text with a note.[^1]',
    '',
    '[^1]: First paragraph.',
    '',
    `    Second paragraph with [read](${link}).`,
    '',
    'Plain paragraph.',
    '',
    '    [code](gone.md)',
    '',
  ].join('\n');
  await f.write('docs/notes.md', notes('a.md'));
  succeeds(await f.run());

  await f.write('docs/notes.md', notes('missing-footnote.md'));
  const result = await f.run();
  fails(result, /docs\/notes\.md: missing local link missing-footnote\.md$/m);
  // Indented code outside a footnote still renders no link.
  assert.doesNotMatch(result.output, /gone\.md/);
});

test('only referenced footnote definitions render headings and links, after the body', async (t) => {
  const f = await fixture(t);
  await f.write('docs/a.md', '# A\n');
  // GitHub omits a footnote definition nothing refers to, with its headings
  // and links. `[^b]` is referred to only from inside `[^a]`, and rendered
  // definitions follow the body, so the body's `Shared` keeps `shared`.
  await f.write('docs/notes.md', [
    'Body.[^a]',
    '',
    '[^a]: See[^b] and [a](a.md).',
    '',
    '    ## Shared',
    '',
    '[^b]: Second.',
    '',
    '    ## Kept',
    '',
    '[^unused]: Never referenced, [gone](gone.md).',
    '',
    '    ## Phantom',
    '',
    '## Shared',
    '',
  ].join('\n'));
  await f.write('README.md', anchorLinks('docs/notes.md', ['shared', 'shared-1', 'kept']));
  succeeds(await f.run());

  await f.write('README.md', `${anchorLinks('docs/notes.md', ['phantom'])}\n\n[Broken](docs/notes.md#shared-2)\n`);
  missingAnchors(await f.run(), 'docs/notes.md', ['phantom', 'shared-2']);
});

test('a footnote label holds no whitespace, so `[^not a note]:` is an ordinary link reference definition', async (t) => {
  const f = await fixture(t);
  await f.write('docs/a.md', '# A\n');
  const notes = (target) => `See [ref][^not a note].\n\n[^not a note]: ${target}\n`;
  await f.write('docs/notes.md', notes('a.md'));
  succeeds(await f.run());

  await f.write('docs/notes.md', notes('missing.md'));
  fails(await f.run(), /docs\/notes\.md: missing local link missing\.md$/m);
});

test('a document of many sibling blocks never overflows the call stack', async (t) => {
  const f = await fixture(t);
  await f.write('docs/flat.md', 'a\n\n'.repeat(150_000));
  succeeds(await f.run());
});

test('a `!` that opens no image stays text before a footnote reference, whose definition is checked', async (t) => {
  const f = await fixture(t);
  await f.write('docs/a.md', '# A\n');
  const notes = (target) => `Important![^source]\n\n[^source]: [Citation](${target})\n`;
  await f.write('docs/notes.md', notes('a.md'));
  succeeds(await f.run());

  await f.write('docs/notes.md', notes('missing-citation.md'));
  fails(await f.run(), /docs\/notes\.md: missing local link missing-citation\.md$/m);
});

test('a heading renders a defined footnote reference as its first-reference number', async (t) => {
  const f = await fixture(t);
  // `[^later]` is defined first but referenced second, so it is number 2;
  // `[^missing]` has no definition and stays literal.
  await f.write('docs/notes.md', [
    '[^later]: Later.',
    '',
    '## Overview[^source]',
    '',
    '## Details[^later] and[^source]',
    '',
    '## Gap[^missing]',
    '',
    '[^source]: Source.',
    '',
  ].join('\n'));
  await f.write('README.md', anchorLinks('docs/notes.md', ['overview1', 'details2-and1', 'gapmissing']));
  succeeds(await f.run());

  await f.write('README.md', anchorLinks('docs/notes.md', ['overviewsource', 'detailslater-andsource', 'gap']));
  missingAnchors(await f.run(), 'docs/notes.md', ['overviewsource', 'detailslater-andsource', 'gap']);
});

test('a footnote reference label decodes entities and escapes before matching, and renders decoded when undefined', async (t) => {
  const f = await fixture(t);
  await f.write('docs/a.md', '# A\n');
  // A reference's label is decoded; a definition's label stays raw source, so
  // `[^Q&amp;A]` never matches `[^Q&amp;A]:`.
  const notes = (target) => [
    '## Results[^R&amp;D]',
    '',
    '## Starred[^a\\*b]',
    '',
    '## Keep[^see &amp; copy] here',
    '',
    '## Raw[^Q&amp;A]',
    '',
    `[^R&D]: [Citation](${target})`,
    '',
    '[^a*b]: Starred.',
    '',
    '[^Q&amp;A]: Raw.',
    '',
  ].join('\n');
  await f.write('docs/notes.md', notes('a.md'));
  await f.write('README.md', anchorLinks('docs/notes.md', ['results1', 'starred2', 'keepsee--copy-here', 'rawqa']));
  succeeds(await f.run());

  await f.write('README.md', anchorLinks('docs/notes.md', ['resultsrampd', 'starredab', 'keepsee-amp-copy-here', 'rawqampa']));
  missingAnchors(await f.run(), 'docs/notes.md', ['resultsrampd', 'starredab', 'keepsee-amp-copy-here', 'rawqampa']);

  await f.write('README.md', '# Mneme\n');
  await f.write('docs/notes.md', notes('missing-citation.md'));
  fails(await f.run(), /docs\/notes\.md: missing local link missing-citation\.md$/m);
});

test('a defined footnote reference renders nothing in image alt text but keeps its number', async (t) => {
  const f = await fixture(t);
  await f.write('docs/a.md', '# A\n');
  // GitHub renders `alt="plot"` and numbers `[^next]` 2, after `[^fig]`;
  // an undefined reference stays `[^label]` text in the alt text.
  await f.write('docs/notes.md', [
    '## Diagram ![plot[^fig]](a.md)',
    '',
    '## Next[^next]',
    '',
    '## Undefined ![plot[^nope]](a.md)',
    '',
    '[^fig]: Credit.',
    '',
    '[^next]: Next.',
    '',
  ].join('\n'));
  await f.write('README.md', anchorLinks('docs/notes.md', ['diagram-plot', 'next2', 'undefined-plotnope']));
  succeeds(await f.run());

  await f.write('README.md', anchorLinks('docs/notes.md', ['diagram-plot1', 'next1', 'undefined-plot']));
  missingAnchors(await f.run(), 'docs/notes.md', ['diagram-plot1', 'next1', 'undefined-plot']);
});

test('an encoded or escaped caret opens a footnote reference; a lone one stays text', async (t) => {
  const f = await fixture(t);
  await f.write('docs/a.md', '# A\n');
  // GitHub reads the decoded text after `[`: `&#94;` and `\^` are carets,
  // and `[&#94;]` has nothing after its caret, so it stays `[^]`.
  const notes = (target) => [
    '## Encoded[&#94;R&amp;D]',
    '',
    '## Escaped[\\^esc]',
    '',
    '## Lone[&#94;]',
    '',
    `[^R&D]: [Credit](${target})`,
    '',
    '[^esc]: Escaped.',
    '',
  ].join('\n');
  await f.write('docs/notes.md', notes('a.md'));
  await f.write('README.md', anchorLinks('docs/notes.md', ['encoded1', 'escaped2', 'lone']));
  succeeds(await f.run());

  await f.write('README.md', anchorLinks('docs/notes.md', ['encoded94rampd', 'encodedrd', 'escapedesc']));
  missingAnchors(await f.run(), 'docs/notes.md', ['encoded94rampd', 'encodedrd', 'escapedesc']);

  await f.write('README.md', '# Mneme\n');
  await f.write('docs/notes.md', notes('missing-citation.md'));
  fails(await f.run(), /docs\/notes\.md: missing local link missing-citation\.md$/m);
});

test('a footnote reference label stops at a nested reference or image, which it discards', async (t) => {
  const f = await fixture(t);
  await f.write('docs/a.md', '# A\n');
  // GitHub resolves `[^outer[^inner]]` to `outer`, so `[^inner]` takes no
  // number and its definition is not rendered; `[^foo![plot](diagram.md)]`
  // resolves to `foo` and drops the image with its destination.
  const notes = (target) => [
    '## Nested[^outer[^inner]]',
    '',
    '## Next[^next]',
    '',
    '## Alt[^foo![plot](diagram.md)]',
    '',
    '[^outer]: Outer.',
    '',
    '[^inner]: [Inner](inner-missing.md)',
    '',
    '[^next]: Next.',
    '',
    `[^foo]: [Credit](${target})`,
    '',
  ].join('\n');
  await f.write('docs/notes.md', notes('a.md'));
  await f.write('README.md', anchorLinks('docs/notes.md', ['nested1', 'next2', 'alt3']));
  succeeds(await f.run());

  await f.write('README.md', anchorLinks('docs/notes.md', ['nested2', 'next3', 'alt4', 'alt1', 'altplot']));
  missingAnchors(await f.run(), 'docs/notes.md', ['nested2', 'next3', 'alt4', 'alt1', 'altplot']);

  await f.write('README.md', '# Mneme\n');
  await f.write('docs/notes.md', notes('missing-citation.md'));
  const result = await f.run();
  fails(result, /docs\/notes\.md: missing local link missing-citation\.md$/m);
  assert.doesNotMatch(result.output, /diagram\.md|inner-missing\.md/);
});

test('a bare URL is an opaque autolink, so underscores inside it are never emphasis', async (t) => {
  const f = await fixture(t);
  await f.write('docs/a.md', '# A\n');
  // GitHub links `https://example.com/_one` and leaves the trailing `_` as
  // text; it keeps balanced parentheses and accepts a host without a dot
  // after a scheme. It links nothing inside brackets, after a letter
  // (`xhttps:`), or with `_` in the last two domain segments.
  await f.write('docs/notes.md', [
    '## Visit https://example.com/_one_',
    '',
    '## W www.example.com/_two_ x',
    '',
    '## Paren (https://example.com/_a_(b)) end',
    '',
    '## Short http://localhost/_five_',
    '',
    '## X xhttps://example.com/_three_',
    '',
    '## In [link https://example.com/_four_](a.md)',
    '',
    '## Under www.a_b.com/_six_',
    '',
  ].join('\n'));
  await f.write('README.md', anchorLinks('docs/notes.md', [
    'visit-httpsexamplecom_one_', 'w-wwwexamplecom_two_-x', 'paren-httpsexamplecom_a_b-end', 'short-httplocalhost_five_',
    'x-xhttpsexamplecomthree', 'in-link-httpsexamplecomfour', 'under-wwwa_bcomsix',
  ]));
  succeeds(await f.run());

  await f.write('README.md', anchorLinks('docs/notes.md', [
    'visit-httpsexamplecomone', 'w-wwwexamplecomtwo-x', 'short-httplocalhostfive', 'in-link-httpsexamplecom_four_',
  ]));
  missingAnchors(await f.run(), 'docs/notes.md', [
    'visit-httpsexamplecomone', 'w-wwwexamplecomtwo-x', 'short-httplocalhostfive', 'in-link-httpsexamplecom_four_',
  ]);
});

test('a bare URL host may start with any non-ASCII letter, digit or symbol, but not punctuation', async (t) => {
  const f = await fixture(t);
  await f.write('docs/a.md', '# A\n');
  // GitHub links all but `http://«x`: its host test is cmark-gfm's
  // is_valid_hostchar, which rejects only whitespace and punctuation, and a
  // non-ASCII first character ends its byte-wise domain check at once, so the
  // `_` in `é_x.y` never rejects the link.
  await f.write('docs/notes.md', [
    '## Visit http://école.fr/_one_',
    '',
    '## W www.école.fr/_two_',
    '',
    '## Under http://é_x.y/_three_',
    '',
    '## Euro http://€x/_four_',
    '',
    '## Quote http://«x/_five_',
    '',
  ].join('\n'));
  const rendered = ['visit-httpécolefr_one_', 'w-wwwécolefr_two_', 'under-httpé_xy_three_', 'euro-httpx_four_', 'quote-httpxfive'];
  await f.write('README.md', anchorLinks('docs/notes.md', rendered));
  succeeds(await f.run());

  const misread = ['visit-httpécolefrone', 'w-wwwécolefrtwo', 'under-httpé_xythree', 'euro-httpxfour', 'quote-httpx_five_'];
  await f.write('README.md', anchorLinks('docs/notes.md', misread));
  missingAnchors(await f.run(), 'docs/notes.md', misread);
});

test('an encoded newline is label text, not a line break, so its footnote reference stays literal', async (t) => {
  const f = await fixture(t);
  await f.write('docs/a.md', '# A\n');
  // GitHub reads `[^R&NewLine;D]` as the label `R\nD`, which matches no
  // definition: it stays text, `[^R]` is never referenced, and `[^first]`
  // takes number 1. A decoded trailing space is trimmed, as any label's is.
  await f.write('docs/notes.md', [
    '## Note[^R&NewLine;D]',
    '',
    '## First[^first]',
    '',
    '## Space[^first&#32;]',
    '',
    '[^R]: [Credit](missing-citation.md)',
    '',
    '[^first]: First.',
    '',
  ].join('\n'));
  await f.write('README.md', anchorLinks('docs/notes.md', ['noterd', 'first1', 'space1']));
  succeeds(await f.run());

  await f.write('README.md', anchorLinks('docs/notes.md', ['note1', 'first2', 'space2']));
  missingAnchors(await f.run(), 'docs/notes.md', ['note1', 'first2', 'space2']);
});

test('links and images inside image alt text are not checked as destinations', async (t) => {
  const f = await fixture(t);
  await f.write('docs/a.md', '# A\n');
  // GitHub renders the alt text `source` with no link to `unused.md` and no
  // image for `unused.png`; only the outer image's source is rendered.
  const notes = (target) => `![[source](unused.md)](${target})\n\n![![inner](unused.png)](${target})\n`;
  await f.write('docs/notes.md', notes('a.md'));
  succeeds(await f.run());

  await f.write('docs/notes.md', notes('missing.md'));
  const result = await f.run();
  fails(result, /docs\/notes\.md: missing local link missing\.md$/m);
  assert.doesNotMatch(result.output, /unused\.(?:md|png)/);
});

test('a leading byte-order mark never hides the first heading', async (t) => {
  const f = await fixture(t);
  await f.write('docs/bom.md', '\uFEFF# Getting started\n\nText.\n\n# Getting started\n');
  await f.write('README.md', anchorLinks('docs/bom.md', ['getting-started', 'getting-started-1']));
  succeeds(await f.run());

  await f.write('README.md', anchorLinks('docs/bom.md', ['getting-started-2']));
  missingAnchors(await f.run(), 'docs/bom.md', ['getting-started-2']);
});

test('link labels match under Unicode case folding, which keeps dotless ı apart from i', async (t) => {
  const f = await fixture(t);
  await f.write('docs/a.md', '# A\n');
  await f.write('docs/fold.md', [
    '# [guide][ı]', '# [sharp][ẞ]', '# [final][ς]', '[i]: a.md', '[SS]: a.md', '[Σ]: a.md',
  ].join('\n\n'));
  // `ı` folds to itself, so `[guide][ı]` stays literal text; `ẞ` folds to `ss`
  // and `ς` to `σ`, so those references resolve.
  await f.write('README.md', anchorLinks('docs/fold.md', ['guideı', 'sharp', 'final']));
  succeeds(await f.run());

  const stale = ['guide', 'sharpß', 'finalς'];
  await f.write('README.md', anchorLinks('docs/fold.md', stale));
  missingAnchors(await f.run(), 'docs/fold.md', stale);
});

test('heading slugs delete what github-slugger@2.0.0 deletes, by its Unicode 13 table', async (t) => {
  const f = await fixture(t);
  // U+1E4D0 is a letter since Unicode 15; github-slugger's Unicode 13 table
  // has it unassigned and deletes it.
  await f.write('docs/slugs.md', ['# A\u{1E4D0}B', '# A‿B', '# x²'].join('\n\n'));
  await f.write('README.md', anchorLinks('docs/slugs.md', ['ab', 'a‿b', 'x']));
  succeeds(await f.run());

  const stale = ['a\u{1E4D0}b', 'ab-1', 'x²'];
  await f.write('README.md', anchorLinks('docs/slugs.md', stale));
  missingAnchors(await f.run(), 'docs/slugs.md', stale);
});

test('a change may archive deltas for several capabilities', async (t) => {
  const f = await fixture(t);
  const second = 'second';
  const secondSpec = '# Second\n\n### Requirement: Second behavior\n\nThe system SHALL behave.\n\n#### Scenario: Behavior holds\n\n- **WHEN** checked\n- **THEN** it holds\n';
  await f.write(`${activePath}/specs/${second}/spec.md`, secondSpec);
  await f.archive();
  await f.write(`openspec/specs/${second}/spec.md`, secondSpec);
  succeeds(await f.run());
  await f.write(`openspec/specs/${second}/spec.md`, '# Second\n\n### Requirement: Different behavior\n\n#### Scenario: Different\n');
  fails(await f.run(), /openspec\/specs\/second\/spec\.md: missing archived requirement Second behavior/);
  await f.write(`openspec/specs/${second}/spec.md`, secondSpec);
  await rm(path.join(f.root, `${archivePath}/specs/${capability}/spec.md`));
  fails(await f.run(), new RegExp(`missing specs/${capability}/spec\\.md`));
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
  fails(await f.run(), /openspec\/specs\/second\/spec\.md: missing archived requirement Second behavior/);
  // An archived delta that removes it makes the baseline consistent again.
  await f.write(
    `openspec/changes/archive/2026-01-02-retire-second/specs/${second}/spec.md`,
    '# Second\n\n## REMOVED Requirements\n\n### Requirement: Second behavior\n\n**Reason**: superseded.\n\n**Migration**: use Later behavior.\n',
  );
  succeeds(await f.run());
});

test('status prose must agree with the plan state', async (t) => {
  const f = await fixture(t);
  await f.archive();
  await f.write('README.md', 'Status: the other capabilities remain open.\n');
  fails(await f.run(), /README\.md: status prose contradicts docs\/plan\.json \(state complete\)/);
  await f.write('README.md', 'Status: all 1 planned capabilities are complete.\n');
  succeeds(await f.run());
  await f.write('README.md', 'Status: all one planned capabilities are complete.\n');
  succeeds(await f.run());
  await f.write('README.md', 'Status: all two planned capabilities are complete.\n');
  fails(await f.run(), /claims two planned capabilities but docs\/plan\.json has 1 product capability/);
  await f.write('README.md', 'Status: implemented.\n');
  await f.write('openspec/specs/README.md', 'The other seven capabilities are active proposals.\n');
  fails(await f.run(), /openspec\/specs\/README\.md: status prose contradicts docs\/plan\.json/);
  await f.write('openspec/specs/README.md', 'Every implemented capability has a baseline.\n');
  await f.write('openspec/config.yaml', 'context: |\n  UI capabilities remain active and unimplemented.\n');
  fails(await f.run(), /openspec\/config\.yaml: status prose contradicts docs\/plan\.json/);
  await f.write('openspec/config.yaml', 'context: |\n  All behavior is specified.\n');
  succeeds(await f.run());
});

test('pending plans reject status prose that claims completion', async (t) => {
  const f = await fixture(t);
  await f.write('AGENTS.md', 'All 1 planned capabilities are complete.\n');
  fails(await f.run(), /AGENTS\.md: status prose claims every capability is implemented while docs\/plan\.json is proposal-only/);
  await f.write('AGENTS.md', 'The remaining capabilities remain open.\n');
  succeeds(await f.run());
});

test('in-progress changes with an active directory and no archive are valid', async (t) => {
  const f = await fixture(t);
  f.plan.state = 'active';
  f.plan.changes[0].status = 'in_progress';
  await f.savePlan();
  await f.write(`${activePath}/tasks.md`, '# Tasks\n\n- [x] 1.1 Preserve source\n- [ ] 1.2 Second step\n');
  succeeds(await f.run());
  await f.write(`${archivePath}/leftover.txt`, 'premature archive');
  fails(await f.run(), /active change already has an archive directory/);
  await rm(path.join(f.root, archivePath), { recursive: true, force: true });
  f.plan.changes[0].archivePath = archivePath;
  await f.savePlan();
  fails(await f.run(), /only implemented changes may have archivePath/);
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
  succeeds(await f.run());
  await f.write('README.md', 'Status: all two planned capabilities are complete.\n');
  fails(await f.run(), /claims two planned capabilities but docs\/plan\.json has 1 product capabilit/);
  await f.write('README.md', 'Status: implemented.\n');
  f.plan.changes[0].kind = 'product';
  await f.savePlan();
  fails(await f.run(), /add-example: unsupported kind "product"/);
});

test('fetched Lake packages and vendored sources are not scanned for links', async (t) => {
  const f = await fixture(t);
  await f.write('proofs/kernel/.lake/packages/aeneas/README.md', '[Docs](./doc.html)\n');
  await f.write('vendor/rats/README.md', '[Docs](./doc.html)\n');
  succeeds(await f.run());
  await f.write('proofs/kernel/README.md', '[Docs](./doc.html)\n');
  fails(await f.run(), /proofs\/kernel\/README\.md: missing local link \.\/doc\.html/);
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
  succeeds(await f.run());
  optional.inventory.state = 'active';
  optional.experiment.status = 'in_progress';
  await optional.save();
  await f.write(`${optional.base}/tasks.md`, '# Tasks\n- [x] 1.1 Start experiment\n- [ ] 1.2 Finish experiment\n');
  succeeds(await f.run());
});

test('optional lifecycle artifacts are checked and implemented archives are complete', async (t) => {
  const f = await fixture(t);
  const optional = await optionalFixture(f);
  await f.write(`${optional.base}/.openspec.yaml`, 'schema: unknown\n');
  fails(await f.run(), /expected spec-driven schema/);
  await f.write(`${optional.base}/.openspec.yaml`, 'schema: spec-driven\ncreated: 2026-11-11\n');
  await f.write(`${optional.base}/design.md`, '[Missing](missing.md)\n');
  fails(await f.run(), /missing local link missing.md/);
  await f.write(`${optional.base}/design.md`, '# Optional design\n');
  await f.write(`${optional.base}/tasks.md`, '# Tasks\n- [x] 1.1 Claimed progress\n');
  fails(await f.run(), /Proposal-only optional inventory contains 1 completed/);
  await f.write(`${optional.base}/tasks.md`, '# Tasks\n- [ ] 1.1 Try it\n');
  await f.write(`${optional.base}/nested/tasks.md`, '# Nested tasks\n- [ ] 9.1 Hidden task\n');
  fails(await f.run(), /exactly one tasks\.md at its root/);
  await rm(path.join(f.root, `${optional.base}/nested`), { recursive: true });
  await f.write(`${optional.base}/specs/undeclared/spec.md`, spec);
  fails(await f.run(), /must have exactly its declared capability spec/);
  await rm(path.join(f.root, `${optional.base}/specs/undeclared`), { recursive: true });

  const archived = `openspec/changes/archive/2026-11-11-${optional.experiment.id}`;
  await mkdir(path.dirname(path.join(f.root, archived)), { recursive: true });
  await rename(path.join(f.root, optional.base), path.join(f.root, archived));
  await f.write(`${archived}/tasks.md`, '# Tasks\n- [x] 1.1 Finish experiment\n');
  await f.write(`openspec/specs/${optional.experiment.capability}/spec.md`, spec);
  Object.assign(optional.experiment, { status: 'implemented', archivePath: archived });
  optional.inventory.state = 'complete';
  await optional.save();
  succeeds(await f.run());
  await f.write('openspec/specs/unknown/spec.md', spec);
  assert.equal((await f.run()).status, 1);
  await rm(path.join(f.root, 'openspec/specs/unknown'), { recursive: true });
  await f.write(`${archived}/tasks.md`, '# Tasks\n- [ ] 1.1 Still unfinished\n');
  fails(await f.run(), /implemented optional change has unfinished task/);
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
    assert.equal((await f.run()).status, 1, JSON.stringify(invalid));
  }
  await f.write('docs/experiments.json', '{broken');
  fails(await f.run(), /docs\/experiments\.json:/);
  await f.write('docs/experiments.json', JSON.stringify(optional.inventory));
  await rm(path.join(f.root, 'docs/experiments.json'));
  fails(await f.run(), /required optional inventory is missing/);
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
    fails(await f.run(), /collides with required ownership|Duplicate change ID|Duplicate capability owner/);
  }
  optional.inventory.changes = [optional.experiment];
  f.plan.changes[0].dependencies = [optional.experiment.id];
  await optional.save();
  await f.savePlan();
  fails(await f.run(), /required change cannot depend on optional experiment/);
  f.plan.changes[0].dependencies = [];
  await f.savePlan();
  optional.experiment.dependencies = ['add-missing'];
  await optional.save();
  fails(await f.run(), /Unknown dependency/);
  optional.experiment.dependencies = [optional.experiment.id];
  await optional.save();
  fails(await f.run(), /Dependency cycle/);
});

test('optional inventory rejects duplicate IDs and capability owners', async (t) => {
  const f = await fixture(t);
  const optional = await optionalFixture(f);
  optional.inventory.changes = [
    optional.experiment,
    { ...optional.experiment, capability: 'another-optional-capability' },
  ];
  await optional.save();
  fails(await f.run(), /Duplicate optional change ID/);
  optional.inventory.changes = [
    optional.experiment,
    { ...optional.experiment, id: 'add-another-optional-example' },
  ];
  await optional.save();
  fails(await f.run(), /Duplicate optional capability owner/);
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
  fails(await f.run(), /Required scope missing or ambiguous|collides with reserved required scope/);
});

test('only validated optional paths are excluded; unknown active paths still fail', async (t) => {
  const f = await fixture(t);
  const optional = await optionalFixture(f);
  await f.write('openspec/changes/add-unknown/tasks.md', '- [ ] 1.1 Unknown\n');
  fails(await f.run(), /Unlisted active change: add-unknown/);
  await rm(path.join(f.root, 'openspec/changes/add-unknown'), { recursive: true });
  await f.write(`${optional.base}/specs/${optional.experiment.capability}/spec.md`, '');
  const invalidOptional = await f.run();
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
      fails(await f.run(), /reserved planning path name/);
    }
  }
});

test('implemented product capabilities in an active plan require explicit acceptance suite and case bindings', async (t) => {
  const f = await fixture(t);
  await f.archive();
  f.plan.state = 'active';
  await f.savePlan();
  succeeds(await f.run());

  // The fixture still names this capability, but no explicit binding remains.
  await rm(path.join(f.root, requiredCapsPath));
  fails(await f.run(), /capability example requires an explicit suite\/case binding for its owning change/);
  await f.saveBinding({ ...binding, change: 'add-other-example' });
  fails(await f.run(), /capability example requires an explicit suite\/case binding for its owning change/);

  await f.saveBinding({ ...binding, cases: { [suite]: [] } });
  fails(await f.run(), /suite example\/basic must declare at least one case ID/);
  await f.saveBinding({ ...binding, cases: { [suite]: ['not-a-case'] } });
  fails(await f.run(), /suite example\/basic references missing fixture case not-a-case/);

  await f.saveBinding();
  await rm(path.join(f.root, 'fixtures/evaluation/example.json'));
  const missingFixture = await f.run();
  fails(missingFixture, /missing fixture file fixtures\/evaluation\/example\.json/);
  assert.match(missingFixture.output, /capability example references unregistered suite example\/basic/);
});

test('planned changes explicitly graduated from experiments require acceptance bindings', async (t) => {
  const f = await fixture(t);
  f.plan.changes[0].graduatedFrom = 'experiments';
  await f.savePlan();
  fails(await f.run(), /capability example requires an explicit suite\/case binding for its owning change/);
  await f.saveBinding();
  succeeds(await f.run());
});
});
