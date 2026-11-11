import { readdir, readFile, stat } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { auditChangeArtifacts, directoryEntries, loadPlanning } from './experiments.mjs';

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
const planning = await loadPlanning(root, plan);
errors.push(...planning.errors);
const { changes, capabilities } = planning;
for (const entry of await directoryEntries(root, 'openspec/changes')) {
  if ((entry.isDirectory() || entry.isSymbolicLink()) && entry.name !== 'archive' && !changes.has(entry.name)) {
    fail(`Unlisted active change: ${entry.name}`);
  }
}
const archiveEntries = await directoryEntries(root, 'openspec/changes/archive');
for (const entry of archiveEntries) {
  const archive = `openspec/changes/archive/${entry.name}`;
  if ((entry.isDirectory() || entry.isSymbolicLink())
    && ![...changes.values()].some((change) => change.status === 'implemented' && change.archivePath === archive)) {
    fail(`Unlisted archive: ${archive}`);
  }
}

let requirements = 0;
let scenarios = 0;
let tasks = 0;
let completedTasks = 0;
for (const change of changes.values()) {
  const audit = await auditChangeArtifacts(root, change, archiveEntries);
  errors.push(...audit.errors);
  requirements += audit.requirements;
  scenarios += audit.scenarios;
  tasks += audit.tasks;
  completedTasks += audit.completedTasks;
}
for (const file of files) {
  const name = relative(file);
  const match = name.match(/^openspec\/specs\/([^/]+)\/spec\.md$/);
  if (/^openspec\/specs\/.+\/spec\.md$/.test(name) && !match) fail(`Unexpected baseline spec path: ${name}`);
  if (match && !capabilities.has(match[1])) fail(`Unlisted baseline capability: ${match[1]}`);
}

if (errors.length) {
  for (const error of errors) console.error(`ERROR: ${error}`);
  process.exitCode = 1;
} else {
  console.log(`Documentation checks passed: ${markdownFiles.length} Markdown files, ${links} local links.`);
  console.log(`Plan: ${planning.required.size} required changes, ${planning.optional.size} optional changes, ${capabilities.size} capabilities, acyclic dependencies.`);
  console.log(`Specifications: ${requirements} requirements, ${scenarios} scenarios, ${tasks} tasks (${completedTasks} completed).`);
}
