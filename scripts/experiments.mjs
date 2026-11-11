// Planning inventories describe scope; they do not establish implementation.
import { lstat, readFile, readdir } from 'node:fs/promises';
import path from 'node:path';

// Reserve the completion controller's original owners even when a malformed
// plan omits one. Optional registration must never provide a scope downgrade.
const requiredOwners = {
  'add-preserves-record-model': 'typed-records',
  'add-canonical-workspace': 'workspace-transactions',
  'add-evidence-memory': 'evidence-memory',
  'add-retention-and-retraction': 'memory-retention',
  'add-datalog-views': 'datalog-views',
  'add-hybrid-recall': 'memory-retrieval',
  'add-memory-consolidation': 'memory-consolidation',
  'add-prolog-reasoning': 'prolog-reasoning',
  'add-asciidoc-documents': 'document-authoring',
  'add-agent-memory-api': 'agent-memory-api',
  'add-workspace-ui': 'workspace-interface',
  'add-memory-evaluation': 'memory-evaluation',
};
const namePattern = /^[a-z][a-z0-9-]*$/;
const record = (value) => value !== null && typeof value === 'object' && !Array.isArray(value);
const named = (value) => typeof value === 'string' && namePattern.test(value);
// These names denote the archive container or directories skipped by the
// existing document/source walkers. They cannot name an owned change/spec.
const reservedPathName = (value) => ['archive', 'target', 'coverage', 'result'].includes(value)
  || value.startsWith('result-');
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

export async function loadPlanning(root, plan, expected = requiredOwners) {
  const errors = [];
  const changes = new Map();
  const required = new Map();
  const optional = new Map();
  const capabilities = new Set();
  const expectedCapabilities = new Set(Object.values(expected));
  let experiments = null;
  const inventoryPath = 'docs/experiments.json';
  const inventoryFile = path.join(root, inventoryPath);
  if (await metadata(inventoryFile)) {
    try {
      if (!(await metadata(inventoryFile)).isFile()) throw new Error('expected a regular file');
      experiments = JSON.parse(await readFile(inventoryFile, 'utf8'));
    } catch (error) { errors.push(`${inventoryPath}: ${error.message}`); }
  }

  function register(inventory, file, isOptional) {
    if (!record(inventory)) { errors.push(`${file}: inventory must be an object`); return; }
    if (inventory.formatVersion !== 1) errors.push(`${file}: unsupported formatVersion`);
    if (!['proposal-only', 'active', 'complete'].includes(inventory.state)) errors.push(`${file}: unsupported state`);
    if (isOptional) {
      if (inventory.completionScope !== 'optional') errors.push(`${file}: completionScope must be optional`);
      for (const key of Object.keys(inventory)) {
        if (!['formatVersion', 'state', 'completionScope', 'changes'].includes(key)) errors.push(`${file}: unknown field ${key}`);
      }
    } else if (Object.hasOwn(inventory, 'completionScope') && inventory.completionScope !== 'required') {
      errors.push(`${file}: required scope cannot be downgraded`);
    }
    if (!Array.isArray(inventory.changes)) { errors.push(`${file}: changes must be an array`); return; }
    for (const change of inventory.changes) {
      if (!record(change)) { errors.push(`${file}: change must be an object`); continue; }
      if (!named(change.id) || !named(change.capability)) {
        errors.push(`${file}: invalid change ID or capability`);
        continue;
      }
      if (reservedPathName(change.id) || reservedPathName(change.capability)) {
        errors.push(`${file}: reserved planning path name: ${change.id} / ${change.capability}`);
        continue;
      }
      if (isOptional) {
        for (const key of Object.keys(change)) {
          if (!['id', 'capability', 'dependencies', 'status', 'archivePath'].includes(key)) {
            errors.push(`${change.id}: unknown optional change field ${key}`);
          }
        }
        if (Object.hasOwn(expected, change.id) || expectedCapabilities.has(change.capability)) {
          errors.push(`${change.id}: optional experiment collides with reserved required scope`);
        }
        if (change.status === undefined) errors.push(`${change.id}: optional experiment requires an explicit status`);
      } else {
        if (Object.hasOwn(change, 'completionScope') && change.completionScope !== 'required') {
          errors.push(`${change.id}: required scope cannot be downgraded`);
        }
        if ((Object.hasOwn(expected, change.id) && expected[change.id] !== change.capability)
          || (expectedCapabilities.has(change.capability) && expected[change.id] !== change.capability)) {
          errors.push(`${change.id}: required capability owner cannot be changed`);
        }
      }
      if (changes.has(change.id)) errors.push(`Duplicate change ID: ${change.id}`);
      if (capabilities.has(change.capability)) errors.push(`Duplicate capability owner: ${change.capability}`);
      const dependencies = Array.isArray(change.dependencies) ? change.dependencies : [];
      if (!Array.isArray(change.dependencies) || !dependencies.every(named)) errors.push(`${change.id}: dependencies must be an array of change IDs`);
      if (new Set(dependencies).size !== dependencies.length) errors.push(`${change.id}: duplicate dependency`);
      const status = statusOf(change);
      if (!['planned', 'in_progress', 'implemented'].includes(status)) errors.push(`${change.id}: unsupported status ${status}`);
      if (inventory.state === 'proposal-only' && status !== 'planned') errors.push(`${change.id}: proposal-only plan requires planned status`);
      if (inventory.state === 'complete' && status !== 'implemented') errors.push(`${change.id}: complete plan requires implemented status`);
      const archivePattern = new RegExp(`^openspec/changes/archive/\\d{4}-\\d{2}-\\d{2}-${change.id}$`);
      if (status === 'implemented' && (typeof change.archivePath !== 'string' || !archivePattern.test(change.archivePath))) {
        errors.push(`${change.id}: implemented change requires archivePath openspec/changes/archive/YYYY-MM-DD-${change.id}`);
      } else if (status !== 'implemented' && Object.hasOwn(change, 'archivePath')) {
        errors.push(`${change.id}: only implemented changes may have archivePath`);
      }
      if (!changes.has(change.id)) {
        const entry = { ...change, dependencies: dependencies.filter(named), status, inventory: file, inventoryState: inventory.state, optional: isOptional };
        changes.set(change.id, entry);
        (isOptional ? optional : required).set(change.id, entry);
      }
      capabilities.add(change.capability);
    }
  }
  register(plan, 'docs/plan.json', false);
  // A present JSON null is malformed, not the backwards-compatible absence.
  if (await metadata(inventoryFile)) register(experiments, inventoryPath, true);
  const visiting = new Set();
  const visited = new Set();
  function visit(id, chain = []) {
    if (!changes.has(id)) { errors.push(`Unknown dependency: ${[...chain, id].join(' -> ')}`); return; }
    if (visiting.has(id)) { errors.push(`Dependency cycle: ${[...chain, id].join(' -> ')}`); return; }
    if (visited.has(id)) return;
    visiting.add(id);
    const change = changes.get(id);
    for (const dependency of change.dependencies) {
      if (!change.optional && optional.has(dependency)) errors.push(`${id}: required change cannot depend on optional experiment ${dependency}`);
      visit(dependency, [...chain, id]);
    }
    visiting.delete(id);
    visited.add(id);
  }
  for (const id of changes.keys()) visit(id);
  return { errors, changes, required, optional, capabilities };
}

// Used both by documentation checks and by the completion controller before it
// excludes an optional path. Registration alone never hides malformed files.
export async function auditChangeArtifacts(root, change, archives) {
  const errors = [];
  const { id, capability, status } = change;
  const activePath = `openspec/changes/${id}`;
  const matchingArchives = archives.filter((entry) => entry.isDirectory()
    && /^\d{4}-\d{2}-\d{2}-/.test(entry.name) && entry.name.slice(11) === id);
  const implemented = status === 'implemented';
  const base = implemented ? change.archivePath : activePath;
  const result = { errors, base, requirements: 0, scenarios: 0, tasks: 0, completedTasks: 0 };
  if (implemented && (typeof base !== 'string' || !new RegExp(`^openspec/changes/archive/\\d{4}-\\d{2}-\\d{2}-${id}$`).test(base))) return { ...result, base: null };
  if (implemented) {
    if (await metadata(path.join(root, activePath))) errors.push(`${id}: implemented change still has an active directory`);
    if (matchingArchives.length > 1) errors.push(`${id}: multiple archive directories claim this change`);
  } else if (matchingArchives.length) errors.push(`${id}: active change already has an archive directory`);
  if (!(await metadata(path.join(root, base)))?.isDirectory()) errors.push(`${base}: expected a regular change directory`);
  const expected = ['.openspec.yaml', 'proposal.md', 'design.md', 'tasks.md', `specs/${capability}/spec.md`];
  for (const artifact of expected) {
    if (!(await metadata(path.join(root, base, artifact)))?.isFile()) errors.push(`${base}: missing ${artifact}`);
  }
  if (errors.some((message) => message.startsWith(`${base}:`))) return result;
  const read = (file) => readFile(path.join(root, file), 'utf8');
  const [yaml, proposal, taskText, spec] = await Promise.all([
    read(`${base}/.openspec.yaml`), read(`${base}/proposal.md`), read(`${base}/tasks.md`), read(`${base}/specs/${capability}/spec.md`),
  ]);
  if (!/^schema:\s*spec-driven\s*$/m.test(yaml)) errors.push(`${base}: expected spec-driven schema`);
  if (!/^created:\s*\d{4}-\d{2}-\d{2}\s*$/m.test(yaml)) errors.push(`${base}: missing creation date`);
  if (!proposal.includes(`\`${capability}\``)) errors.push(`${base}: proposal does not declare its capability`);
  for (const dependency of change.dependencies) {
    if (!proposal.includes(dependency)) errors.push(`${base}: proposal omits prerequisite ${dependency}`);
  }
  async function specFiles(directory) {
    const files = [];
    for (const entry of await directoryEntries(root, directory)) {
      const file = `${directory}/${entry.name}`;
      if (entry.isDirectory()) files.push(...await specFiles(file));
      else if (entry.isSymbolicLink()) errors.push(`${file}: capability artifacts must not be symbolic links`);
      else if (entry.isFile() && entry.name === 'spec.md') files.push(file);
    }
    return files;
  }
  if ((await specFiles(`${base}/specs`)).length !== 1) errors.push(`${base}: expected exactly one declared capability spec`);
  const taskMatches = [...taskText.matchAll(/^- \[([ xX])\]\s+(\d+\.\d+)\s+(.+)$/gm)];
  if (!taskMatches.length) errors.push(`${base}: no numbered implementation tasks`);
  const taskIds = new Set();
  for (const match of taskMatches) {
    if (taskIds.has(match[2])) errors.push(`${base}: duplicate task ${match[2]}`);
    taskIds.add(match[2]);
    result.tasks++;
    if (match[1] !== ' ') result.completedTasks++;
    else if (implemented) errors.push(`${base}: implemented change has unfinished task ${match[2]}`);
  }
  if (implemented && /^\s*[-*+] \[ \]\s+/m.test(taskText)) errors.push(`${base}: implemented change has unchecked tasks`);
  const baselinePath = `openspec/specs/${capability}/spec.md`;
  if (implemented) {
    if (!(await metadata(path.join(root, baselinePath)))?.isFile()) errors.push(`${id}: implemented change has no baseline ${baselinePath}`);
    else {
      const baseline = await read(baselinePath);
      if (!/^### Requirement:/m.test(baseline) || !/^#### Scenario:/m.test(baseline)) errors.push(`${baselinePath}: implemented baseline must contain requirements and scenarios`);
      const baselineRequirements = new Set([...baseline.matchAll(/^### Requirement:\s*(.+)$/gm)].map((match) => match[1]));
      for (const match of spec.matchAll(/^### Requirement:\s*(.+)$/gm)) {
        if (!baselineRequirements.has(match[1])) errors.push(`${baselinePath}: missing archived requirement ${match[1]}`);
      }
    }
  } else if (await metadata(path.join(root, baselinePath))) {
    errors.push(`${baselinePath}: unimplemented change unexpectedly contains an implemented baseline spec`);
  }
  result.requirements = [...spec.matchAll(/^### Requirement:/gm)].length;
  result.scenarios = [...spec.matchAll(/^#### Scenario:/gm)].length;
  if (!result.requirements || !result.scenarios) errors.push(`${base}: specification must contain requirements and scenarios`);
  if (change.inventoryState === 'proposal-only' && result.completedTasks) {
    const label = change.optional ? 'Proposal-only optional inventory' : 'Proposal-only plan';
    errors.push(`${label} contains ${result.completedTasks} completed implementation tasks (${id})`);
  }
  return result;
}
