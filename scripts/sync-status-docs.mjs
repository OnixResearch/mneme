#!/usr/bin/env node
// Generate or verify the fenced `<!-- BEGIN GENERATED:STATUS -->` summary block
// in `README.md` against canonical `docs/plan.json`, `docs/experiments.json`,
// pinned `mneme-core` revision, and the Wave 18 scaling measurements in
// `docs/benchmarks.md`.
//
// Usage:
//   node scripts/sync-status-docs.mjs --check [--root DIR]
//   node scripts/sync-status-docs.mjs --write [--root DIR]
import { readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { readPin } from './verify-core-dependency.mjs';

export const BEGIN_MARKER = '<!-- BEGIN GENERATED:STATUS -->';
export const END_MARKER = '<!-- END GENERATED:STATUS -->';

const defaultRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

const STALE_SCALING_PATTERNS = [
  {
    label: 'stale 10k note-switch ~0.5 s / half-a-second claim',
    pattern: /10,000 notes[^.\n]*(?:half a second|0\.5\s*s\b)/i,
  },
  {
    label: 'stale 10k save ~1.4 s claim',
    pattern: /10,000 notes[^.\n]*1\.4\s*seconds?/i,
  },
];

function fail(message) {
  throw new Error(`sync-status-docs: ${message}`);
}

function mustMatch(text, regex, description) {
  const match = regex.exec(text);
  if (!match) {
    fail(`could not extract ${description} from docs/benchmarks.md`);
  }
  return match;
}

/** Extract canonical Wave 18 scaling numbers and gate status from docs/benchmarks.md. */
export function parseWave18Benchmarks(benchmarksText) {
  const headingMatch = mustMatch(
    benchmarksText,
    /^### Wave 18 Three-Tier 100k Scaling Verification \(`mneme@([0-9a-f]+)`, `mneme-core@([0-9a-f]+)`, (\d{4}-\d{2}-\d{2})\)/m,
    'Wave 18 section heading',
  );
  const startIndex = headingMatch.index;
  const rest = benchmarksText.slice(startIndex + headingMatch[0].length);
  const nextWaveIndex = rest.search(/^### Wave \d+/m);
  const section = nextWaveIndex >= 0 ? benchmarksText.slice(startIndex, startIndex + headingMatch[0].length + nextWaveIndex) : benchmarksText.slice(startIndex);

  const loadRangeMatch = mustMatch(
    section,
    /one-minute host load to `([^`]+)` during `#169` \(`([^`]+)` during `#17`\)/,
    'Wave 18 host load range',
  );
  const ledger100kMatch = mustMatch(
    section,
    /^\|\s*100,000\s*\|[^|]+\|[^|]+\|[^|]+\|\s*\*\*`([^`]+)`\*\*/m,
    'Wave 18 100k ledger size',
  );
  const openNoteMatch = mustMatch(
    section,
    /^\|\s*`open_note`\s*\|\s*([^|]+?)\s*\|\s*([^|]+?)\s*\|\s*\*\*([^|*]+?)\*\*\s*\|/m,
    'Wave 18 open_note latencies',
  );
  const saveMatch = mustMatch(
    section,
    /^\|\s*`save`\s*\|\s*([^|]+?)\s*\|\s*\*\*([^|*]+?)\*\*\s*\|\s*([^|]+?)\s*\|/m,
    'Wave 18 save latencies',
  );
  const isolatedSaveMatch = mustMatch(
    section,
    /100k `save\(shared\)` measured `([^`]+)`/,
    'Wave 18 isolated 100k save(shared)',
  );
  const gateMatch = mustMatch(
    section,
    /\*\*Combined `gate\.json` verdict:\*\* `passed: (true|false)` \(\*\*([^*]+)\*\*/,
    'Wave 18 gate.json verdict',
  );
  const sustainedCommitMatch = mustMatch(
    section,
    /^\|\s*`single-record-commit \(warm-private\)`\s*\|\s*\*\*([^*]+)\*\*\s*\(`([^`]+)` vs `([^`]+)`\)\s*\|\s*\*\*([^*]+)\*\*/m,
    'Wave 18 sustained single-record-commit latencies',
  );

  return {
    mnemeRev: headingMatch[1],
    coreRev: headingMatch[2],
    date: headingMatch[3],
    load169: loadRangeMatch[1],
    load17: loadRangeMatch[2],
    ledger100k: ledger100kMatch[1],
    openNote10k: openNoteMatch[2].trim(),
    openNote100k: openNoteMatch[3].trim(),
    save10k: saveMatch[2].trim(),
    save100k: saveMatch[3].trim(),
    isolatedSave100k: isolatedSaveMatch[1].trim(),
    gatePassed: gateMatch[1] === 'true',
    gateSummary: gateMatch[2].trim(),
    sustainedTmpfs: sustainedCommitMatch[1].trim(),
    sustainedTmpfsDelta: sustainedCommitMatch[2].trim(),
    sustainedTmpfsBaseline: sustainedCommitMatch[3].trim(),
    sustainedZfs: sustainedCommitMatch[4].trim(),
  };
}

/** Build the deterministic Markdown block inserted between BEGIN_MARKER and END_MARKER. */
export async function renderStatusBlock(root = defaultRoot) {
  const [planRaw, benchmarksText, pin] = await Promise.all([
    readFile(path.join(root, 'docs/plan.json'), 'utf8'),
    readFile(path.join(root, 'docs/benchmarks.md'), 'utf8'),
    readPin(root),
  ]);

  let plan;
  try {
    plan = JSON.parse(planRaw);
  } catch (error) {
    fail(`malformed docs/plan.json: ${error.message}`);
  }
  if (!plan || typeof plan !== 'object' || !Array.isArray(plan.changes)) {
    fail('docs/plan.json must contain a changes array');
  }

  const totalChanges = plan.changes.length;
  const productCapabilities = plan.changes.filter((c) => c.kind !== 'tooling').length;
  const toolingCapabilities = plan.changes.filter((c) => c.kind === 'tooling').length;
  const implementedChanges = plan.changes.filter((c) => c.status === 'implemented').length;
  const activeChanges = totalChanges - implementedChanges;

  const coreShort = pin.revision.slice(0, 8);
  const w18 = parseWave18Benchmarks(benchmarksText);
  const pinMatchesBench = pin.revision.startsWith(w18.coreRev);
  const benchCoreNote = pinMatchesBench
    ? `\`mneme-core@${w18.coreRev}\``
    : `measured on \`mneme-core@${w18.coreRev}\`; current engine pin is \`mneme-core@${coreShort}\``;

  const statusHeading = plan.state === 'complete'
    ? '**Status: plan complete.**'
    : '**Status: capture qualification in progress.**';

  const gateStatusLine = w18.gatePassed
    ? `Admitted quiet-host \`#169\` gate: \`passed: true\` (${w18.gateSummary}).`
    : `Wave 18 loaded-host \`#169\` gate (\`load1 = ${w18.load169}\`, dirty \`vendor/rats\`): \`passed: false\` (${w18.gateSummary}); \`#169\`, \`#17\`, \`#173\`, \`#172\`, and \`#182\` remain open pending a clean-\`vendor/rats\`, quiet-host (\`load1 < 4.00\`) qualification run.`;

  return [
    BEGIN_MARKER,
    `${statusHeading} [\`docs/plan.json\`](docs/plan.json) tracks ${totalChanges} changes (${productCapabilities} product capabilities and ${toolingCapabilities} tooling capabilities), keeping the ${implementedChanges} implemented and archived changes separate from the ${activeChanges} active capture changes. Engine pin: [\`OnixResearch/mneme-core@${coreShort}\`](https://github.com/OnixResearch/mneme-core) (updated via \`just pin-core <rev>\`).`,
    '',
    `Latest Wave 18 scaling measurements (${w18.date}, ${benchCoreNote}, [details](docs/benchmarks.md)):`,
    '',
    '| Metric | Wave 18 Observed | Qualification Caveat |',
    '| --- | --- | --- |',
    `| 10k / 100k \`open_note\` (ZFS p50 / p95) | \`${w18.openNote10k} ms\` / \`${w18.openNote100k} ms\` | \`replayed_snapshot_reads = 0\`; passes \`p50_ratio <= 2×\` (\`load1 = ${w18.load169}\`) |`,
    `| 10k / 100k \`save\` (ZFS p50 / p95) | \`${w18.save10k} ms\` / \`${w18.save100k} ms\` | 10k passes \`p95 <= 50 ms\`; isolated 100k \`save(shared)\` \`${w18.isolatedSave100k}\`; loaded ZFS fsync failed 100k gate |`,
    `| 100k ZFS \`ledger.sqlite3\` footprint | \`${w18.ledger100k}\` | ~2× smaller than Wave 17 via \`MMZ2\` zstd Merkle-map nodes |`,
    `| 4k warm single-record commit (\`#17\`) | tmpfs \`${w18.sustainedTmpfs} ms\` (${w18.sustainedTmpfsDelta} vs ${w18.sustainedTmpfsBaseline}); ZFS \`${w18.sustainedZfs} ms\` | Single-arm loaded-host run (\`load1 = ${w18.load17}\`); paired quiet-host A/B still required |`,
    '',
    gateStatusLine,
    END_MARKER,
  ].join('\n');
}

/** Check README.md freshness against canonical docs/plan.json and Wave 18 metrics. */
export async function checkStatusDocs({ root = defaultRoot } = {}) {
  const readmePath = path.join(root, 'README.md');
  const readme = await readFile(readmePath, 'utf8');
  const expectedBlock = await renderStatusBlock(root);

  const errors = [];
  const beginIndex = readme.indexOf(BEGIN_MARKER);
  const endIndex = readme.indexOf(END_MARKER);
  if (beginIndex < 0 || endIndex < 0 || endIndex < beginIndex) {
    errors.push(`README.md: missing ${BEGIN_MARKER} ... ${END_MARKER} block; run \`node scripts/sync-status-docs.mjs --write\``);
  } else {
    const actualBlock = readme.slice(beginIndex, endIndex + END_MARKER.length);
    if (actualBlock !== expectedBlock) {
      errors.push('README.md: generated status block drifted from docs/plan.json and docs/benchmarks.md; run `node scripts/sync-status-docs.mjs --write`');
    }
  }

  for (const { label, pattern } of STALE_SCALING_PATTERNS) {
    if (pattern.test(readme)) {
      errors.push(`README.md: contains ${label}; replace with Wave 18 metrics and quiet-host gate caveat`);
    }
  }

  return { ok: errors.length === 0, errors, expectedBlock };
}

/** Rewrite the fenced status block in README.md in place. */
export async function writeStatusDocs({ root = defaultRoot } = {}) {
  const readmePath = path.join(root, 'README.md');
  const readme = await readFile(readmePath, 'utf8');
  const expectedBlock = await renderStatusBlock(root);
  const beginIndex = readme.indexOf(BEGIN_MARKER);
  const endIndex = readme.indexOf(END_MARKER);
  if (beginIndex < 0 || endIndex < 0 || endIndex < beginIndex) {
    fail(`README.md does not contain ${BEGIN_MARKER} ... ${END_MARKER} markers`);
  }
  const updated = `${readme.slice(0, beginIndex)}${expectedBlock}${readme.slice(endIndex + END_MARKER.length)}`;
  await writeFile(readmePath, updated, 'utf8');
  return updated;
}

function parseArgs(argv) {
  const options = { check: false, write: false, root: defaultRoot };
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === '--check') options.check = true;
    else if (arg === '--write') options.write = true;
    else if (arg === '--root') {
      const next = argv[++i];
      if (!next) fail('--root requires a directory path');
      options.root = path.resolve(next);
    } else if (arg === '--help' || arg === '-h') {
      options.help = true;
    } else {
      fail(`unknown option "${arg}"`);
    }
  }
  if (!options.check && !options.write) options.check = true;
  if (options.check && options.write) fail('specify only one of --check or --write');
  return options;
}

async function main(argv) {
  const options = parseArgs(argv);
  if (options.help) {
    process.stdout.write('Usage: node scripts/sync-status-docs.mjs (--check | --write) [--root DIR]\n');
    return 0;
  }
  if (options.write) {
    await writeStatusDocs({ root: options.root });
    console.log('Updated README.md generated status block.');
    return 0;
  }
  const result = await checkStatusDocs({ root: options.root });
  if (!result.ok) {
    for (const error of result.errors) console.error(`ERROR: ${error}`);
    return 1;
  }
  console.log('Status doc check passed: README.md matches docs/plan.json, core pin, and Wave 18 benchmarks.');
  return 0;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2)).then(
    (code) => { process.exitCode = code; },
    (error) => {
      console.error(error.message);
      process.exitCode = 1;
    },
  );
}
