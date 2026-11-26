// Optional experiment registration is separate from the required plan. This
// module validates the boundary before any caller excludes optional paths.
import { lstat, readFile, readdir } from 'node:fs/promises';
import path from 'node:path';

const namePattern = /^[a-z][a-z0-9-]*$/;
const record = (value) => value !== null && typeof value === 'object' && !Array.isArray(value);
const statusNames = new Set(['planned', 'in_progress', 'implemented']);
const inventoryFields = new Set(['formatVersion', 'state', 'completionScope', 'changes']);
const changeFields = new Set(['id', 'capability', 'dependencies', 'status', 'archivePath']);
const reservedPathName = (value) => [
  '.git', 'archive', 'node_modules', '.runtime', '.local', '.mneme-loop',
  'target', '.direnv', 'coverage', 'result', '.lake', 'vendor',
].includes(value) || value.startsWith('result-');
const statusOf = (change) => change.status === undefined ? 'planned' : change.status;

async function metadata(file) {
  try { return await lstat(file); }
  catch (error) {
    if (error.code === 'ENOENT' || error.code === 'ENOTDIR') return null;
    throw error;
  }
}

export async function directoryEntries(root, relative) {
  const file = path.join(root, relative);
  return (await metadata(file))?.isDirectory() ? readdir(file, { withFileTypes: true }) : [];
}

function archivePathValid(value, id) {
  return typeof value === 'string'
    && new RegExp(`^openspec/changes/archive/\\d{4}-\\d{2}-\\d{2}-${id}$`).test(value);
}

// The completion controller passes its authoritative required owner map. The
// documentation checker can omit it and still validates both inventories and
// their dependency graph without maintaining a second copy of required scope.
export async function loadOptionalPlanning(root, plan, expectedCapabilities) {
  const errors = [];
  const optional = new Map();
  const inventoryPath = 'docs/experiments.json';
  const inventoryFile = path.join(root, inventoryPath);
  const inventoryMetadata = await metadata(inventoryFile);
  let inventory;
  if (!inventoryMetadata) {
    errors.push(`${inventoryPath}: required optional inventory is missing`);
    return { errors, optional, trusted: false };
  }
  if (!inventoryMetadata.isFile()) {
    errors.push(`${inventoryPath}: expected a regular file`);
    return { errors, optional, trusted: false };
  }
  try { inventory = JSON.parse(await readFile(inventoryFile, 'utf8')); }
  catch (error) {
    errors.push(`${inventoryPath}: ${error.message}`);
    return { errors, optional, trusted: false };
  }
  if (!record(inventory)) {
    errors.push(`${inventoryPath}: inventory must be an object`);
    return { errors, optional, trusted: false };
  }
  if (inventory.formatVersion !== 1) errors.push(`${inventoryPath}: unsupported formatVersion`);
  if (inventory.completionScope !== 'optional') errors.push(`${inventoryPath}: completionScope must be optional`);
  if (!['proposal-only', 'active', 'complete'].includes(inventory.state)) {
    errors.push(`${inventoryPath}: unsupported state`);
  }
  for (const key of Object.keys(inventory)) {
    if (!inventoryFields.has(key)) errors.push(`${inventoryPath}: unknown field ${key}`);
  }
  if (!Array.isArray(inventory.changes)) {
    errors.push(`${inventoryPath}: changes must be an array`);
    return { errors, optional, trusted: false };
  }

  const requiredIds = new Map();
  const requiredCapabilities = new Map();
  const requiredChanges = Array.isArray(plan?.changes) ? plan.changes : [];
  for (const change of requiredChanges) {
    if (!record(change) || typeof change.id !== 'string' || typeof change.capability !== 'string') continue;
    if (requiredIds.has(change.id)) errors.push(`Duplicate required change ID: ${change.id}`);
    else requiredIds.set(change.id, change);
    if (requiredCapabilities.has(change.capability)) errors.push(`Duplicate required capability owner: ${change.capability}`);
    else requiredCapabilities.set(change.capability, change);
    if (expectedCapabilities && record(expectedCapabilities)
      && expectedCapabilities[change.id] !== change.capability) {
      errors.push(`${change.id}: required plan owner is not present in the authoritative owner map`);
    }
  }
  if (expectedCapabilities && record(expectedCapabilities)) {
    for (const [id, capability] of Object.entries(expectedCapabilities)) {
      const matches = requiredChanges.filter((change) => change?.id === id && change?.capability === capability);
      if (matches.length !== 1) errors.push(`Required scope missing or ambiguous: ${id} / ${capability}`);
    }
  }

  for (const change of inventory.changes) {
    if (!record(change)) {
      errors.push(`${inventoryPath}: change must be an object`);
      continue;
    }
    for (const key of Object.keys(change)) {
      if (!changeFields.has(key)) errors.push(`${inventoryPath}: unknown optional change field ${key}`);
    }
    if (!namePattern.test(change.id ?? '') || !namePattern.test(change.capability ?? '')) {
      errors.push(`${inventoryPath}: invalid change ID or capability`);
      continue;
    }
    if (reservedPathName(change.id) || reservedPathName(change.capability)) {
      errors.push(`${inventoryPath}: reserved planning path name: ${change.id} / ${change.capability}`);
      continue;
    }
    if (optional.has(change.id)) errors.push(`Duplicate optional change ID: ${change.id}`);
    if ([...optional.values()].some((other) => other.capability === change.capability)) {
      errors.push(`Duplicate optional capability owner: ${change.capability}`);
    }
    if (requiredIds.has(change.id) || requiredCapabilities.has(change.capability)) {
      errors.push(`${change.id}: optional registration collides with required ownership`);
    }
    if (expectedCapabilities && record(expectedCapabilities)
      && (Object.hasOwn(expectedCapabilities, change.id)
        || Object.values(expectedCapabilities).includes(change.capability))) {
      errors.push(`${change.id}: optional registration collides with reserved required scope`);
    }
    if (!Array.isArray(change.dependencies)
      || !change.dependencies.every((dependency) => typeof dependency === 'string' && namePattern.test(dependency))) {
      errors.push(`${change.id}: dependencies must be an array of change IDs`);
      continue;
    }
    if (new Set(change.dependencies).size !== change.dependencies.length) {
      errors.push(`${change.id}: duplicate dependency`);
    }
    if (!statusNames.has(change.status)) errors.push(`${change.id}: optional experiment requires a supported explicit status`);
    if (inventory.state === 'proposal-only' && change.status !== 'planned') {
      errors.push(`${change.id}: proposal-only optional inventory requires planned status`);
    }
    if (inventory.state === 'complete' && change.status !== 'implemented') {
      errors.push(`${change.id}: complete optional inventory requires implemented status`);
    }
    if (change.status === 'implemented' && !archivePathValid(change.archivePath, change.id)) {
      errors.push(`${change.id}: implemented optional change requires archivePath openspec/changes/archive/YYYY-MM-DD-${change.id}`);
    } else if (change.status !== 'implemented' && Object.hasOwn(change, 'archivePath')) {
      errors.push(`${change.id}: only implemented optional changes may have archivePath`);
    }
    if (!optional.has(change.id)) optional.set(change.id, {
      ...change,
      dependencies: [...change.dependencies],
      status: statusOf(change),
      inventoryState: inventory.state,
      optional: true,
    });
  }

  const byId = new Map(requiredIds);
  for (const [id, change] of optional) if (!byId.has(id)) byId.set(id, change);
  for (const change of requiredChanges) {
    if (!record(change) || !Array.isArray(change.dependencies)) continue;
    for (const dependency of change.dependencies) {
      if (optional.has(dependency)) errors.push(`${change.id}: required change cannot depend on optional experiment ${dependency}`);
    }
  }
  const visiting = new Set();
  const visited = new Set();
  function visit(id, chain = []) {
    if (!byId.has(id)) {
      errors.push(`Unknown dependency: ${[...chain, id].join(' -> ')}`);
      return;
    }
    if (visiting.has(id)) {
      errors.push(`Dependency cycle: ${[...chain, id].join(' -> ')}`);
      return;
    }
    if (visited.has(id)) return;
    visiting.add(id);
    const change = byId.get(id);
    for (const dependency of Array.isArray(change.dependencies) ? change.dependencies : []) {
      visit(dependency, [...chain, id]);
    }
    visiting.delete(id);
    visited.add(id);
  }
  for (const id of byId.keys()) visit(id);
  return { errors, optional, trusted: errors.length === 0 };
}

// Shared by the documentation checker and completion controller. Only a clean
// result from this audit authorizes the caller to exclude an optional path.
export async function auditOptionalChange(root, change, archiveEntries) {
  const errors = [];
  const { id, capability, status } = change;
  const activePath = `openspec/changes/${id}`;
  const changesRoot = await metadata(path.join(root, 'openspec/changes'));
  if (!changesRoot?.isDirectory()) errors.push('openspec/changes: expected a regular directory');
  const archiveRoot = await metadata(path.join(root, 'openspec/changes/archive'));
  if (archiveRoot && !archiveRoot.isDirectory()) errors.push('openspec/changes/archive: expected a regular directory');
  const archiveMatches = archiveEntries.filter((entry) => /^\d{4}-\d{2}-\d{2}-/.test(entry.name)
    && entry.name.slice(11) === id);
  const implemented = status === 'implemented';
  const base = implemented ? change.archivePath : activePath;
  const result = { errors, base, requirements: 0, scenarios: 0, tasks: 0, completedTasks: 0 };

  if (implemented && !archivePathValid(base, id)) {
    errors.push(`${id}: implemented optional change has an invalid archive path`);
    return { ...result, base: null };
  }
  if (implemented) {
    if (await metadata(path.join(root, activePath))) errors.push(`${id}: implemented optional change still has an active directory`);
    if (archiveMatches.length !== 1) errors.push(`${id}: optional change requires exactly one archive`);
  } else if (archiveMatches.length) {
    errors.push(`${id}: active optional change already has an archive directory`);
  }

  const baseMetadata = await metadata(path.join(root, base));
  if (!baseMetadata?.isDirectory()) errors.push(`${base}: expected a regular change directory`);
  const expected = ['.openspec.yaml', 'proposal.md', 'design.md', 'tasks.md', `specs/${capability}/spec.md`];
  for (const artifact of expected) {
    if (!(await metadata(path.join(root, base, artifact)))?.isFile()) errors.push(`${base}: missing regular file ${artifact}`);
  }
  const specDirectory = await metadata(path.join(root, base, 'specs'));
  const capabilityDirectory = await metadata(path.join(root, base, 'specs', capability));
  if (!specDirectory?.isDirectory()) errors.push(`${base}/specs: expected a regular directory`);
  if (!capabilityDirectory?.isDirectory()) errors.push(`${base}/specs/${capability}: expected a regular directory`);
  if (errors.some((error) => error.startsWith(`${base}:`) || error.startsWith(`${base}/specs`))) return result;

  const read = (file) => readFile(path.join(root, file), 'utf8');
  const [metadataText, proposal, taskText, spec] = await Promise.all([
    read(`${base}/.openspec.yaml`), read(`${base}/proposal.md`), read(`${base}/tasks.md`), read(`${base}/specs/${capability}/spec.md`),
  ]);
  if (!/^schema:\s*spec-driven\s*$/m.test(metadataText)) errors.push(`${base}: expected spec-driven schema`);
  if (!/^created:\s*\d{4}-\d{2}-\d{2}\s*$/m.test(metadataText)) errors.push(`${base}: missing creation date`);
  if (!proposal.includes(`\`${capability}\``)) errors.push(`${base}: proposal does not declare its capability`);
  for (const dependency of change.dependencies) {
    if (!proposal.includes(dependency)) errors.push(`${base}: proposal omits prerequisite ${dependency}`);
  }

  const specFiles = [];
  const taskFiles = [];
  async function walkArtifacts(directory) {
    for (const entry of await readdir(path.join(root, directory), { withFileTypes: true })) {
      const child = `${directory}/${entry.name}`;
      if (entry.isSymbolicLink()) errors.push(`${child}: capability artifacts must not be symbolic links`);
      else if (entry.isDirectory()) await walkArtifacts(child);
      else if (entry.isFile()) {
        if (child.startsWith(`${base}/specs/`) && entry.name === 'spec.md') specFiles.push(child);
        if (entry.name === 'tasks.md') taskFiles.push(child);
      }
    }
  }
  await walkArtifacts(base);
  if (specFiles.length !== 1 || specFiles[0] !== `${base}/specs/${capability}/spec.md`) {
    errors.push(`${base}: optional change must have exactly its declared capability spec`);
  }
  if (taskFiles.length !== 1 || taskFiles[0] !== `${base}/tasks.md`) {
    errors.push(`${base}: optional change must have exactly one tasks.md at its root`);
  }
  result.requirements = [...spec.matchAll(/^### Requirement:/gm)].length;
  result.scenarios = [...spec.matchAll(/^#### Scenario:/gm)].length;
  if (!result.requirements || !result.scenarios) errors.push(`${base}: specification must contain requirements and scenarios`);

  const taskMatches = [...taskText.matchAll(/^- \[([ xX])\]\s+(\d+\.\d+)\s+(.+)$/gm)];
  if (!taskMatches.length) errors.push(`${base}: no numbered implementation tasks`);
  const taskIds = new Set();
  for (const match of taskMatches) {
    if (taskIds.has(match[2])) errors.push(`${base}: duplicate task ${match[2]}`);
    taskIds.add(match[2]);
    result.tasks++;
    if (match[1] !== ' ') result.completedTasks++;
    else if (implemented) errors.push(`${base}: implemented optional change has unfinished task ${match[2]}`);
  }
  if (implemented && /^\s*[-*+] \[ \]\s+/m.test(taskText)) errors.push(`${base}: implemented optional change has unchecked tasks`);
  if (status === 'in_progress' && taskMatches.length > 0
    && result.completedTasks === taskMatches.length
    && !/^\s*[-*+] \[ \]\s+/m.test(taskText)) {
    errors.push(`${base}: in_progress optional change has 100% tasks checked [x] without archival; archive the change and populate its baseline`);
  }
  if (change.inventoryState === 'proposal-only' && result.completedTasks) {
    errors.push(`Proposal-only optional inventory contains ${result.completedTasks} completed implementation tasks (${id})`);
  }

  const baselinePath = `openspec/specs/${capability}/spec.md`;
  const baselineMetadata = await metadata(path.join(root, baselinePath));
  if (implemented) {
    const baselineRoot = await metadata(path.join(root, 'openspec/specs'));
    const baselineDirectory = await metadata(path.join(root, 'openspec/specs', capability));
    if (!baselineRoot?.isDirectory() || !baselineDirectory?.isDirectory()) {
      errors.push(`${id}: implemented optional change has no regular baseline directory ${baselinePath}`);
    } else if (!baselineMetadata?.isFile()) errors.push(`${id}: implemented optional change has no baseline ${baselinePath}`);
    else {
      const baseline = await read(baselinePath);
      if (!/^### Requirement:/m.test(baseline) || !/^#### Scenario:/m.test(baseline)) {
        errors.push(`${baselinePath}: implemented baseline must contain requirements and scenarios`);
      }
      const baselineRequirements = new Set([...baseline.matchAll(/^### Requirement:\s*(.+)$/gm)].map((match) => match[1]));
      for (const match of spec.matchAll(/^### Requirement:\s*(.+)$/gm)) {
        if (!baselineRequirements.has(match[1])) errors.push(`${baselinePath}: missing archived requirement ${match[1]}`);
      }
    }
  } else if (baselineMetadata) {
    errors.push(`${baselinePath}: unimplemented optional change unexpectedly contains an implemented baseline spec`);
  }
  return result;
}
