import { readdir, readFile, stat } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const errors = [];
const relative = (file) => path.relative(root, file).split(path.sep).join('/');
const fail = (message) => errors.push(message);
const read = (file) => readFile(path.join(root, file), 'utf8');
const exists = async (file) => {
  try { return await stat(file); }
  catch (error) {
    if (error.code === 'ENOENT' || error.code === 'ENOTDIR') return null;
    throw error;
  }
};

async function walk(dir) {
  const result = [];
  for (const entry of await readdir(dir, { withFileTypes: true })) {
    if (['.git', 'node_modules', '.runtime', '.local', '.mneme-loop', 'target', '.direnv', 'coverage', 'result'].includes(entry.name)
      || entry.name.startsWith('result-')) continue;
    const file = path.join(dir, entry.name);
    if (entry.isDirectory()) result.push(...await walk(file));
    else if (entry.isFile()) result.push(file);
  }
  return result;
}

function withoutFences(text) {
  const lines = text.split(/\r?\n/);
  let fence = null;
  return lines.map((line) => {
    const match = line.match(/^\s*(`{3,}|~{3,})/);
    if (match) {
      if (!fence) fence = match[1];
      else if (match[1][0] === fence[0] && match[1].length >= fence.length) fence = null;
      return '';
    }
    return fence ? '' : line;
  }).join('\n');
}

function headingIds(markdown) {
  const ids = new Set();
  const counts = new Map();
  for (const match of withoutFences(markdown).matchAll(/^#{1,6}\s+(.+?)\s*#*\s*$/gm)) {
    const base = match[1].toLowerCase().replace(/[`*_~]/g, '')
      .replace(/[^\p{L}\p{N}\s_-]/gu, '').replace(/\s/g, '-');
    const count = counts.get(base) ?? 0;
    counts.set(base, count + 1);
    ids.add(count ? `${base}-${count}` : base);
  }
  return ids;
}

const files = await walk(root);
const markdownFiles = files.filter((file) => file.endsWith('.md'));
const texts = new Map(await Promise.all(markdownFiles.map(async (file) => [file, await readFile(file, 'utf8')])));
let links = 0;

for (const [file, markdown] of texts) {
  const prose = withoutFences(markdown);
  const inline = [...prose.matchAll(/!?\[[^\]\n]*\]\(\s*(<[^>]+>|[^\s)]+)(?:\s+["'][^\n]*?["'])?\s*\)/g)].map((match) => match[1]);
  const definitions = [...prose.matchAll(/^\s*\[[^\]]+\]:\s*(<[^>]+>|\S+)/gm)].map((match) => match[1]);
  for (let target of [...inline, ...definitions]) {
    target = target.replace(/^<|>$/g, '');
    if (/^(?:[a-z][a-z0-9+.-]*:|\/\/)/i.test(target)) continue;
    const hashIndex = target.indexOf('#');
    const encodedPath = hashIndex < 0 ? target : target.slice(0, hashIndex);
    const encodedAnchor = hashIndex < 0 ? '' : target.slice(hashIndex + 1);
    let localPath;
    let anchor;
    try {
      localPath = decodeURIComponent(encodedPath.split('?')[0]);
      anchor = decodeURIComponent(encodedAnchor);
    } catch {
      fail(`${relative(file)}: invalid encoded link ${target}`);
      continue;
    }
    const destination = localPath
      ? path.resolve(localPath.startsWith('/') ? root : path.dirname(file), localPath.replace(/^\//, ''))
      : file;
    const rel = path.relative(root, destination);
    if (rel === '..' || rel.startsWith(`..${path.sep}`) || path.isAbsolute(rel)) {
      fail(`${relative(file)}: link escapes repository: ${target}`);
      continue;
    }
    links++;
    if (!await exists(destination)) {
      fail(`${relative(file)}: missing local link ${target}`);
    } else if (anchor && texts.has(destination) && !headingIds(texts.get(destination)).has(anchor)) {
      fail(`${relative(file)}: missing Markdown anchor ${target}`);
    }
  }
}

const plan = JSON.parse(await read('docs/plan.json'));
if (plan.formatVersion !== 1) fail('docs/plan.json: unsupported formatVersion');
if (!['proposal-only', 'active', 'complete'].includes(plan.state)) fail('docs/plan.json: unsupported state');
const changes = new Map();
const capabilities = new Set();
for (const change of plan.changes) {
  if (changes.has(change.id)) fail(`Duplicate change ID: ${change.id}`);
  if (capabilities.has(change.capability)) fail(`Duplicate capability owner: ${change.capability}`);
  if (!/^[a-z][a-z0-9-]*$/.test(change.id) || !/^[a-z][a-z0-9-]*$/.test(change.capability)) {
    fail(`Invalid change or capability name: ${change.id}`);
  }
  if (!Array.isArray(change.dependencies)) fail(`${change.id}: dependencies must be an array`);
  const status = change.status === undefined ? 'planned' : change.status;
  if (!['planned', 'in_progress', 'implemented'].includes(status)) fail(`${change.id}: unsupported status ${status}`);
  if (plan.state === 'proposal-only' && status !== 'planned') {
    fail(`${change.id}: proposal-only plan requires planned status`);
  }
  if (plan.state === 'complete' && status !== 'implemented') {
    fail(`${change.id}: complete plan requires implemented status`);
  }
  changes.set(change.id, change);
  capabilities.add(change.capability);
}

const visiting = new Set();
const visited = new Set();
function visit(id, chain = []) {
  if (!changes.has(id)) { fail(`Unknown dependency: ${[...chain, id].join(' -> ')}`); return; }
  if (visiting.has(id)) { fail(`Dependency cycle: ${[...chain, id].join(' -> ')}`); return; }
  if (visited.has(id)) return;
  visiting.add(id);
  for (const dependency of changes.get(id).dependencies ?? []) visit(dependency, [...chain, id]);
  visiting.delete(id);
  visited.add(id);
}
for (const id of changes.keys()) visit(id);

const changeRoot = path.join(root, 'openspec/changes');
for (const entry of await readdir(changeRoot, { withFileTypes: true })) {
  if (entry.isDirectory() && entry.name !== 'archive' && !changes.has(entry.name)) {
    fail(`Unlisted active change: ${entry.name}`);
  }
}
const archiveRoot = path.join(changeRoot, 'archive');
const archiveEntries = (await exists(archiveRoot))?.isDirectory()
  ? await readdir(archiveRoot, { withFileTypes: true }) : [];

let requirements = 0;
let scenarios = 0;
let tasks = 0;
let completedTasks = 0;
for (const change of changes.values()) {
  const status = change.status === undefined ? 'planned' : change.status;
  const activePath = `openspec/changes/${change.id}`;
  const matchingArchives = archiveEntries.filter((entry) => entry.isDirectory()
    && /^\d{4}-\d{2}-\d{2}-/.test(entry.name) && entry.name.slice(11) === change.id);
  let base = activePath;
  if (status === 'implemented') {
    const archivePrefix = 'openspec/changes/archive/';
    if (typeof change.archivePath !== 'string'
      || !change.archivePath.startsWith(archivePrefix)
      || !/^\d{4}-\d{2}-\d{2}-[a-z][a-z0-9-]*$/.test(change.archivePath.slice(archivePrefix.length))
      || change.archivePath.slice(archivePrefix.length + 11) !== change.id) {
      fail(`${change.id}: implemented change requires archivePath openspec/changes/archive/YYYY-MM-DD-${change.id}`);
      continue;
    }
    base = change.archivePath;
    if (await exists(path.join(root, activePath))) fail(`${change.id}: implemented change still has an active directory`);
    if (matchingArchives.length > 1) fail(`${change.id}: multiple archive directories claim this change`);
  } else if (Object.hasOwn(change, 'archivePath')) {
    fail(`${change.id}: only implemented changes may have archivePath`);
  }
  if (status !== 'implemented' && matchingArchives.length) {
    fail(`${change.id}: active change already has an archive directory`);
  }
  const expected = ['.openspec.yaml', 'proposal.md', 'design.md', 'tasks.md', `specs/${change.capability}/spec.md`];
  let complete = true;
  for (const artifact of expected) {
    if (!(await exists(path.join(root, base, artifact)))?.isFile()) {
      fail(`${base}: missing ${artifact}`);
      complete = false;
    }
  }
  if (!complete) continue;
  const [metadata, proposal, taskText, spec] = await Promise.all([
    read(`${base}/.openspec.yaml`), read(`${base}/proposal.md`),
    read(`${base}/tasks.md`), read(`${base}/specs/${change.capability}/spec.md`),
  ]);
  if (!/^schema:\s*spec-driven\s*$/m.test(metadata)) fail(`${base}: expected spec-driven schema`);
  if (!/^created:\s*\d{4}-\d{2}-\d{2}\s*$/m.test(metadata)) fail(`${base}: missing creation date`);
  if (!proposal.includes(`\`${change.capability}\``)) fail(`${base}: proposal does not declare its capability`);
  for (const dependency of change.dependencies) {
    if (!proposal.includes(dependency)) fail(`${base}: proposal omits prerequisite ${dependency}`);
  }
  const ownedSpecs = files.filter((file) => relative(file).startsWith(`${base}/specs/`) && file.endsWith('/spec.md'));
  if (ownedSpecs.length !== 1) fail(`${base}: expected exactly one declared capability spec`);
  const taskMatches = [...taskText.matchAll(/^- \[([ xX])\]\s+(\d+\.\d+)\s+(.+)$/gm)];
  if (taskMatches.length === 0) fail(`${base}: no numbered implementation tasks`);
  const taskIds = new Set();
  for (const match of taskMatches) {
    if (taskIds.has(match[2])) fail(`${base}: duplicate task ${match[2]}`);
    taskIds.add(match[2]);
    tasks++;
    if (match[1] !== ' ') completedTasks++;
    else if (status === 'implemented') fail(`${base}: implemented change has unfinished task ${match[2]}`);
  }
  if (status === 'implemented') {
    const baselinePath = `openspec/specs/${change.capability}/spec.md`;
    if (!(await exists(path.join(root, baselinePath)))?.isFile()) {
      fail(`${change.id}: implemented change has no baseline ${baselinePath}`);
    } else {
      const baseline = await read(baselinePath);
      if (!/^### Requirement:/m.test(baseline) || !/^#### Scenario:/m.test(baseline)) {
        fail(`${baselinePath}: implemented baseline must contain requirements and scenarios`);
      }
      const baselineRequirements = new Set([...baseline.matchAll(/^### Requirement:\s*(.+)$/gm)].map((match) => match[1]));
      for (const match of spec.matchAll(/^### Requirement:\s*(.+)$/gm)) {
        if (!baselineRequirements.has(match[1])) {
          fail(`${baselinePath}: missing archived requirement ${match[1]}`);
        }
      }
    }
  }
  requirements += [...spec.matchAll(/^### Requirement:/gm)].length;
  scenarios += [...spec.matchAll(/^#### Scenario:/gm)].length;
}

if (plan.state === 'proposal-only') {
  if (completedTasks) fail(`Proposal-only plan contains ${completedTasks} completed implementation tasks`);
  const baselines = files.filter((file) => /^openspec\/specs\/.+\/spec\.md$/.test(relative(file)));
  if (baselines.length) fail('Proposal-only plan unexpectedly contains implemented baseline specs');
}

if (errors.length) {
  for (const error of errors) console.error(`ERROR: ${error}`);
  process.exitCode = 1;
} else {
  console.log(`Documentation checks passed: ${markdownFiles.length} Markdown files, ${links} local links.`);
  console.log(`Plan: ${changes.size} changes, ${capabilities.size} capabilities, acyclic dependencies.`);
  console.log(`Specifications: ${requirements} requirements, ${scenarios} scenarios, ${tasks} tasks (${completedTasks} completed).`);
}
