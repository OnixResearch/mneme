#!/usr/bin/env node
// Export deterministic, content-addressed OpenSpec and Cairn work slices with
// dependency readiness diagnostics (schema: "mneme.openspec-slice.v1").
//
// Usage:
//   node scripts/openspec-slice.mjs --change <change-id> [--root DIR] [--output FILE]
//   node scripts/openspec-slice.mjs --all-ready [--root DIR] [--output FILE]
//   node scripts/openspec-slice.mjs --list [--root DIR] [--output FILE]
import { createHash } from 'node:crypto';
import { lstat, mkdir, readdir, readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { readPin } from './verify-core-dependency.mjs';

export const SLICE_SCHEMA = 'mneme.openspec-slice.v1';

const VALID_CHANGE_ID = /^[a-z][a-z0-9-]*$/;
const VALID_PLAN_STATUSES = new Set(['planned', 'in_progress', 'implemented']);
const DATED_ARCHIVE_PREFIX = /^(\d{4}-\d{2}-\d{2})-([a-z][a-z0-9-]*)$/;
const defaultRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

function cmp(left, right) {
  return left < right ? -1 : left > right ? 1 : 0;
}

/** Recursively sort all object keys for canonical deterministic JSON. */
export function canonicalize(value) {
  if (Array.isArray(value)) return value.map(canonicalize);
  if (value !== null && typeof value === 'object') {
    const out = {};
    for (const key of Object.keys(value).sort(cmp)) {
      if (value[key] !== undefined) out[key] = canonicalize(value[key]);
    }
    return out;
  }
  return value;
}

export function canonicalJson(value, { compact = false } = {}) {
  const sorted = canonicalize(value);
  return compact ? `${JSON.stringify(sorted)}\n` : `${JSON.stringify(sorted, null, 2)}\n`;
}

function sha256Hex(data) {
  return createHash('sha256').update(data).digest('hex');
}

async function pathStat(absolutePath) {
  try {
    return await lstat(absolutePath);
  } catch (error) {
    if (error.code === 'ENOENT' || error.code === 'ENOTDIR') return null;
    throw error;
  }
}

async function collectFilesRecursive(root, relativeDir) {
  const absoluteDir = path.join(root, relativeDir);
  const stat = await pathStat(absoluteDir);
  if (!stat || !stat.isDirectory()) return [];
  const entries = (await readdir(absoluteDir, { withFileTypes: true })).sort((a, b) => cmp(a.name, b.name));
  const files = [];
  for (const entry of entries) {
    const rel = `${relativeDir}/${entry.name}`;
    if (entry.isDirectory()) {
      files.push(...await collectFilesRecursive(root, rel));
    } else if (entry.isFile()) {
      files.push(rel);
    }
  }
  return files.sort(cmp);
}

function fail(message) {
  throw new Error(`openspec-slice: ${message}`);
}

function validateChangeList(changes, sourceLabel) {
  if (!Array.isArray(changes)) fail(`${sourceLabel}: "changes" must be an array`);
  const seen = new Set();
  for (const change of changes) {
    if (!change || typeof change !== 'object') fail(`${sourceLabel}: change entry must be an object`);
    if (typeof change.id !== 'string' || !VALID_CHANGE_ID.test(change.id)) {
      fail(`${sourceLabel}: invalid change id ${JSON.stringify(change.id)}`);
    }
    if (seen.has(change.id)) fail(`${sourceLabel}: duplicate change id "${change.id}"`);
    seen.add(change.id);
    if (typeof change.capability !== 'string' || !VALID_CHANGE_ID.test(change.capability)) {
      fail(`${sourceLabel}: change "${change.id}" has invalid capability ${JSON.stringify(change.capability)}`);
    }
    if (change.status !== undefined && !VALID_PLAN_STATUSES.has(change.status)) {
      fail(`${sourceLabel}: change "${change.id}" has invalid status ${JSON.stringify(change.status)}`);
    }
    if (!Array.isArray(change.dependencies) || !change.dependencies.every((d) => typeof d === 'string' && VALID_CHANGE_ID.test(d))) {
      fail(`${sourceLabel}: change "${change.id}" has malformed dependencies`);
    }
    if (change.archivePath !== undefined) {
      if (typeof change.archivePath !== 'string' || change.archivePath.includes('..') || path.isAbsolute(change.archivePath)) {
        fail(`${sourceLabel}: change "${change.id}" has invalid archivePath ${JSON.stringify(change.archivePath)}`);
      }
    }
  }
}

function assertAcyclic(changeMap) {
  const state = new Map(); // 0/undefined = unvisited, 1 = visiting, 2 = visited
  const visit = (id, stack) => {
    const current = state.get(id) ?? 0;
    if (current === 2) return;
    if (current === 1) {
      fail(`dependency cycle detected involving "${id}" (${[...stack, id].join(' -> ')})`);
    }
    state.set(id, 1);
    const entry = changeMap.get(id);
    for (const dep of entry.dependencies) {
      if (!changeMap.has(dep)) {
        fail(`change "${id}" depends on unknown change "${dep}"`);
      }
      visit(dep, [...stack, id]);
    }
    state.set(id, 2);
  };
  for (const id of [...changeMap.keys()].sort(cmp)) {
    visit(id, []);
  }
}

async function loadCairnDependencies(repoRoot, cairnDir, changeId) {
  const metadataPath = path.join(repoRoot, cairnDir, 'metadata.json');
  const stat = await pathStat(metadataPath);
  if (!stat) return [];
  if (!stat.isFile()) {
    fail(`${cairnDir}/metadata.json: expected a regular file`);
  }
  let metadata;
  try {
    metadata = JSON.parse(await readFile(metadataPath, 'utf8'));
  } catch (error) {
    fail(`malformed ${cairnDir}/metadata.json: ${error.message}`);
  }
  if (!metadata || typeof metadata !== 'object' || Array.isArray(metadata)) {
    fail(`${cairnDir}/metadata.json: expected a JSON object`);
  }
  if (metadata.depends_on === undefined) return [];
  if (
    !Array.isArray(metadata.depends_on)
    || !metadata.depends_on.every((dep) => typeof dep === 'string' && VALID_CHANGE_ID.test(dep))
  ) {
    fail(`${cairnDir}/metadata.json: change "${changeId}" has malformed depends_on`);
  }
  return [...new Set(metadata.depends_on)].sort(cmp);
}

async function loadChangeInventory(repoRoot) {
  const planPath = path.join(repoRoot, 'docs/plan.json');
  let planRaw;
  try {
    planRaw = await readFile(planPath, 'utf8');
  } catch (error) {
    fail(`cannot read docs/plan.json: ${error.message}`);
  }
  let plan;
  try {
    plan = JSON.parse(planRaw);
  } catch (error) {
    fail(`malformed docs/plan.json: ${error.message}`);
  }
  if (!plan || typeof plan !== 'object' || plan.formatVersion !== 1 || !['proposal-only', 'active', 'complete'].includes(plan.state)) {
    fail('docs/plan.json must declare formatVersion 1 and state in {proposal-only, active, complete}');
  }
  validateChangeList(plan.changes, 'docs/plan.json');

  const changeMap = new Map();
  for (const change of plan.changes) {
    changeMap.set(change.id, {
      id: change.id,
      source_kind: 'openspec',
      scope: 'required',
      capability: change.capability,
      phase: typeof change.phase === 'number' ? change.phase : null,
      status: change.status ?? 'planned',
      dependencies: [...new Set(change.dependencies)].sort(cmp),
      archivePath: change.archivePath ?? null,
    });
  }

  // Optional experiments plan (if present).
  const expPath = path.join(repoRoot, 'docs/experiments.json');
  if (await pathStat(expPath)) {
    let exp;
    try {
      exp = JSON.parse(await readFile(expPath, 'utf8'));
    } catch (error) {
      fail(`malformed docs/experiments.json: ${error.message}`);
    }
    if (!exp || typeof exp !== 'object' || exp.formatVersion !== 1) {
      fail('docs/experiments.json must declare formatVersion 1');
    }
    validateChangeList(exp.changes, 'docs/experiments.json');
    for (const change of exp.changes) {
      if (changeMap.has(change.id)) {
        fail(`duplicate change id "${change.id}" across docs/plan.json and docs/experiments.json`);
      }
      changeMap.set(change.id, {
        id: change.id,
        source_kind: 'openspec',
        scope: 'optional',
        capability: change.capability,
        phase: typeof change.phase === 'number' ? change.phase : null,
        status: change.status ?? 'planned',
        dependencies: [...new Set(change.dependencies)].sort(cmp),
        archivePath: change.archivePath ?? null,
      });
    }
  }

  // Discover active Cairn changes under .cairn/changes/<id>.
  const cairnActiveDir = path.join(repoRoot, '.cairn/changes');
  const cairnActiveStat = await pathStat(cairnActiveDir);
  if (cairnActiveStat?.isDirectory()) {
    const entries = (await readdir(cairnActiveDir, { withFileTypes: true })).sort((a, b) => cmp(a.name, b.name));
    for (const entry of entries) {
      if (!entry.isDirectory() || !VALID_CHANGE_ID.test(entry.name)) continue;
      if (changeMap.has(entry.name)) continue;
      const cairnDir = `.cairn/changes/${entry.name}`;
      const dependencies = await loadCairnDependencies(repoRoot, cairnDir, entry.name);
      changeMap.set(entry.name, {
        id: entry.name,
        source_kind: 'cairn',
        scope: 'cairn',
        capability: null,
        phase: null,
        status: 'in_progress',
        dependencies,
        archivePath: null,
        cairnDir,
      });
    }
  }

  // Discover archived Cairn changes under .cairn/archive/<YYYY-MM-DD>-<id>.
  const cairnArchiveDir = path.join(repoRoot, '.cairn/archive');
  const cairnArchiveStat = await pathStat(cairnArchiveDir);
  if (cairnArchiveStat?.isDirectory()) {
    const entries = (await readdir(cairnArchiveDir, { withFileTypes: true })).sort((a, b) => cmp(a.name, b.name));
    for (const entry of entries) {
      if (!entry.isDirectory()) continue;
      const match = DATED_ARCHIVE_PREFIX.exec(entry.name);
      if (!match) continue;
      const id = match[2];
      if (changeMap.has(id)) continue;
      const cairnDir = `.cairn/archive/${entry.name}`;
      const dependencies = await loadCairnDependencies(repoRoot, cairnDir, id);
      changeMap.set(id, {
        id,
        source_kind: 'cairn',
        scope: 'cairn',
        capability: null,
        phase: null,
        status: 'implemented',
        dependencies,
        archivePath: cairnDir,
        cairnDir,
      });
    }
  }

  assertAcyclic(changeMap);

  return { plan, changeMap };
}

async function resolveArtifacts(repoRoot, entry) {
  const paths = new Set();
  if (entry.source_kind === 'cairn') {
    const dir = entry.archivePath ?? entry.cairnDir;
    for (const file of await collectFilesRecursive(repoRoot, dir)) {
      paths.add(file);
    }
  } else {
    if (entry.status === 'implemented') {
      if (!entry.archivePath) {
        fail(`implemented change "${entry.id}" is missing archivePath`);
      }
      const archivedFiles = await collectFilesRecursive(repoRoot, entry.archivePath);
      if (archivedFiles.length === 0) {
        fail(`implemented change "${entry.id}" archivePath "${entry.archivePath}" contains no files`);
      }
      for (const file of archivedFiles) paths.add(file);
      const baselineSpec = `openspec/specs/${entry.capability}/spec.md`;
      if ((await pathStat(path.join(repoRoot, baselineSpec)))?.isFile()) {
        paths.add(baselineSpec);
      }
    } else {
      const activeDir = `openspec/changes/${entry.id}`;
      const activeFiles = await collectFilesRecursive(repoRoot, activeDir);
      if (activeFiles.length === 0) {
        fail(`active/planned change "${entry.id}" has no artifacts under "${activeDir}"`);
      }
      for (const file of activeFiles) paths.add(file);
    }
  }

  const sortedPaths = [...paths].sort(cmp);
  const artifactDigests = [];
  for (const relPath of sortedPaths) {
    const bytes = await readFile(path.join(repoRoot, relPath));
    artifactDigests.push({
      path: relPath,
      sha256: sha256Hex(bytes),
      size: bytes.length,
    });
  }
  return { artifactPaths: sortedPaths, artifactDigests };
}

async function buildSlice(repoRoot, changeMap, entry, corePinRev) {
  let readiness;
  const blockingDependencies = [];
  if (entry.status === 'implemented') {
    for (const dep of entry.dependencies) {
      const depEntry = changeMap.get(dep);
      if (!depEntry || depEntry.status !== 'implemented') {
        fail(`implemented change "${entry.id}" depends on unimplemented change "${dep}"`);
      }
    }
    readiness = 'archived';
  } else {
    for (const dep of entry.dependencies) {
      const depEntry = changeMap.get(dep);
      if (!depEntry) fail(`change "${entry.id}" depends on unknown change "${dep}"`);
      if (depEntry.status !== 'implemented') {
        blockingDependencies.push(dep);
      }
    }
    blockingDependencies.sort(cmp);
    readiness = blockingDependencies.length === 0 ? 'ready' : 'blocked';
  }

  const { artifactPaths, artifactDigests } = await resolveArtifacts(repoRoot, entry);

  const digestInput = canonicalJson({
    artifacts: artifactDigests,
    blocking_dependencies: blockingDependencies,
    capability: entry.capability,
    change_id: entry.id,
    core_pin_rev: corePinRev,
    dependencies: entry.dependencies,
    phase: entry.phase,
    readiness,
    schema: SLICE_SCHEMA,
    source_kind: entry.source_kind,
    status: entry.status,
  }, { compact: true });

  const sliceDigest = sha256Hex(digestInput);

  return canonicalize({
    artifact_paths: artifactPaths,
    blocking_dependencies: blockingDependencies,
    capability: entry.capability,
    change_id: entry.id,
    core_pin_rev: corePinRev,
    dependencies: entry.dependencies,
    phase: entry.phase,
    readiness,
    schema: SLICE_SCHEMA,
    slice_digest: sliceDigest,
    source_kind: entry.source_kind,
    status: entry.status,
  });
}

/** Export one exact versioned slice for `changeId`. */
export async function exportSlice(changeId, { root = defaultRoot } = {}) {
  if (typeof changeId !== 'string' || !VALID_CHANGE_ID.test(changeId)) {
    fail(`invalid change_id ${JSON.stringify(changeId)}`);
  }
  const [{ changeMap }, pin] = await Promise.all([
    loadChangeInventory(root),
    readPin(root),
  ]);
  const entry = changeMap.get(changeId);
  if (!entry) {
    fail(`unknown change "${changeId}"`);
  }
  return buildSlice(root, changeMap, entry, pin.revision);
}

/** Export all dependency-ready slices in deterministic change_id order. */
export async function exportReadySlices({ root = defaultRoot } = {}) {
  const [{ changeMap }, pin] = await Promise.all([
    loadChangeInventory(root),
    readPin(root),
  ]);
  const slices = [];
  for (const id of [...changeMap.keys()].sort(cmp)) {
    const entry = changeMap.get(id);
    if (entry.status === 'implemented') continue;
    const slice = await buildSlice(root, changeMap, entry, pin.revision);
    if (slice.readiness === 'ready') {
      slices.push(slice);
    }
  }
  return canonicalize({
    core_pin_rev: pin.revision,
    readiness: slices.length > 0 ? 'ready' : 'blocked',
    ready_count: slices.length,
    schema: SLICE_SCHEMA,
    slices,
    total_changes: changeMap.size,
  });
}

/** Export a deterministic summary list of all discovered changes and readiness. */
export async function listSlices({ root = defaultRoot } = {}) {
  const [{ changeMap }, pin] = await Promise.all([
    loadChangeInventory(root),
    readPin(root),
  ]);
  const items = [];
  for (const id of [...changeMap.keys()].sort(cmp)) {
    const entry = changeMap.get(id);
    const slice = await buildSlice(root, changeMap, entry, pin.revision);
    items.push(slice);
  }
  return canonicalize({
    core_pin_rev: pin.revision,
    schema: SLICE_SCHEMA,
    slices: items,
    total_changes: items.length,
  });
}

function parseArgs(argv) {
  const options = {
    allReady: false,
    changeId: null,
    compact: false,
    list: false,
    output: null,
    root: defaultRoot,
  };
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === '--all-ready') {
      options.allReady = true;
    } else if (arg === '--list') {
      options.list = true;
    } else if (arg === '--compact') {
      options.compact = true;
    } else if (arg === '--change') {
      const next = argv[++i];
      if (!next) fail('--change requires a change id');
      options.changeId = next;
    } else if (arg === '--root') {
      const next = argv[++i];
      if (!next) fail('--root requires a directory path');
      options.root = path.resolve(next);
    } else if (arg === '--output') {
      const next = argv[++i];
      if (!next) fail('--output requires a file path');
      options.output = path.resolve(next);
    } else if (arg === '--help' || arg === '-h') {
      options.help = true;
    } else if (arg.startsWith('-')) {
      fail(`unknown option "${arg}"`);
    } else if (!options.changeId) {
      options.changeId = arg;
    } else {
      fail(`unexpected argument "${arg}"`);
    }
  }
  return options;
}

async function main(argv) {
  const options = parseArgs(argv);
  if (options.help) {
    process.stdout.write(
      'Usage: node scripts/openspec-slice.mjs (--change <id> | --all-ready | --list) [--root DIR] [--output FILE] [--compact]\n',
    );
    return 0;
  }
  const modes = [Boolean(options.changeId), options.allReady, options.list].filter(Boolean).length;
  if (modes !== 1) {
    fail('specify exactly one of --change <id>, --all-ready, or --list');
  }
  let payload;
  if (options.allReady) {
    payload = await exportReadySlices({ root: options.root });
  } else if (options.list) {
    payload = await listSlices({ root: options.root });
  } else {
    payload = await exportSlice(options.changeId, { root: options.root });
  }
  const serialized = canonicalJson(payload, { compact: options.compact });
  if (options.output) {
    await mkdir(path.dirname(options.output), { recursive: true });
    await writeFile(options.output, serialized, 'utf8');
  }
  process.stdout.write(serialized);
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
