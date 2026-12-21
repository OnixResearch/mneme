#!/usr/bin/env node
// Zero-dependency OpenSpec validator, lister, and status reporter for Mneme.
// Replaces the external `@fission-ai/openspec` npm CLI with Node stdlib only.
//
//   node scripts/openspec.mjs validate [--all | <name>] [--strict] [--no-interactive] [--root DIR]
//   node scripts/openspec.mjs list [--json] [--root DIR]
//   node scripts/openspec.mjs status [--all | <name>] [--root DIR]
import { readdir, readFile, stat } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const DEFAULT_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const DELTA_SECTIONS = new Map([
  ['added requirements', 'added'],
  ['modified requirements', 'modified'],
  ['removed requirements', 'removed'],
  ['renamed requirements', 'renamed'],
]);

function normalizeName(name) {
  return name.trim().replace(/\s+/g, ' ');
}

function foldName(name) {
  return normalizeName(name).toLowerCase();
}

function stripFencedCode(markdown) {
  const lines = markdown.replace(/\r\n/g, '\n').split('\n');
  let fence = null;
  return lines.map((line) => {
    const open = /^\s*(`{3,}|~{3,})/.exec(line);
    if (fence === null) {
      if (open) {
        fence = open[1][0].repeat(open[1].length);
        return '';
      }
      return line;
    }
    const close = new RegExp(`^\\s*${fence[0]}{${fence.length},}\\s*$`);
    if (close.test(line)) fence = null;
    return '';
  });
}

function parseH2Sections(markdown) {
  const lines = stripFencedCode(markdown);
  const sections = [];
  let current = { heading: null, line: 1, lines: [] };
  for (let index = 0; index < lines.length; index++) {
    const match = /^##\s+(.+?)\s*$/.exec(lines[index]);
    if (match) {
      sections.push(current);
      current = { heading: match[1].trim(), line: index + 1, lines: [] };
    } else {
      current.lines.push({ text: lines[index], line: index + 1 });
    }
  }
  sections.push(current);
  return sections;
}

function parseRequirementBlocks(sectionLines) {
  const blocks = [];
  const skippedHeaders = [];
  let current = null;
  for (const entry of sectionLines) {
    const h3 = /^###\s+(.+?)\s*$/.exec(entry.text);
    if (h3) {
      if (current) blocks.push(current);
      const reqMatch = /^Requirement:\s*(.+?)\s*$/i.exec(h3[1]);
      if (reqMatch && reqMatch[1].trim().length > 0) {
        current = { name: normalizeName(reqMatch[1]), line: entry.line, lines: [] };
      } else {
        skippedHeaders.push({ header: h3[1].trim(), line: entry.line });
        current = null;
      }
    } else if (current) {
      current.lines.push(entry);
    }
  }
  if (current) blocks.push(current);
  return { blocks, skippedHeaders };
}

function parseScenarios(requirementLines) {
  const scenarios = [];
  let bodyLines = [];
  let current = null;
  for (const entry of requirementLines) {
    const h4 = /^####\s+Scenario:\s*(.+?)\s*$/i.exec(entry.text);
    if (h4) {
      if (current) scenarios.push(current);
      current = { name: normalizeName(h4[1]), line: entry.line, lines: [] };
    } else if (current) {
      current.lines.push(entry);
    } else {
      bodyLines.push(entry.text);
    }
  }
  if (current) scenarios.push(current);
  return {
    requirementText: bodyLines.join('\n').trim(),
    scenarios,
  };
}

function validateRequirementBlock(block, label, filePath, strict) {
  const issues = [];
  const { requirementText, scenarios } = parseScenarios(block.lines);
  if (!requirementText) {
    issues.push({
      level: 'ERROR',
      path: filePath,
      line: block.line,
      message: `${label} "${block.name}" is missing requirement text`,
    });
  } else if (!/\b(?:SHALL|MUST)\b/.test(requirementText)) {
    issues.push({
      level: strict ? 'ERROR' : 'WARNING',
      path: filePath,
      line: block.line,
      message: `${label} "${block.name}" must contain SHALL or MUST`,
    });
  }
  if (scenarios.length === 0) {
    issues.push({
      level: 'ERROR',
      path: filePath,
      line: block.line,
      message: `${label} "${block.name}" must include at least one #### Scenario:`,
    });
    return issues;
  }
  for (const scenario of scenarios) {
    const body = scenario.lines.map((entry) => entry.text).join('\n').trim();
    if (!body) {
      issues.push({
        level: 'ERROR',
        path: filePath,
        line: scenario.line,
        message: `${label} "${block.name}" scenario "${scenario.name}" has an empty body`,
      });
      continue;
    }
    const hasCondition = /\*\*?(?:WHEN|GIVEN)\*\*?|\b(?:WHEN|GIVEN)\b/.test(body);
    const hasOutcome = /\*\*?THEN\*\*?|\bTHEN\b/.test(body);
    if (!hasCondition || !hasOutcome) {
      issues.push({
        level: strict ? 'ERROR' : 'WARNING',
        path: filePath,
        line: scenario.line,
        message: `${label} "${block.name}" scenario "${scenario.name}" must include WHEN/GIVEN and THEN steps`,
      });
    }
  }
  return issues;
}

export async function validateSpecFile(filePath, { strict = false, displayPath = filePath } = {}) {
  const issues = [];
  const content = await readFile(filePath, 'utf8');
  const sections = parseH2Sections(content);
  const purpose = sections.find((section) => section.heading?.toLowerCase() === 'purpose');
  const requirements = sections.find((section) => section.heading?.toLowerCase() === 'requirements');

  if (!purpose) {
    issues.push({ level: 'ERROR', path: displayPath, message: 'Spec is missing "## Purpose" section' });
  } else {
    const purposeText = purpose.lines.map((entry) => entry.text).join('\n').trim();
    if (purposeText.length < 10 || /^tbd\b/i.test(purposeText)) {
      issues.push({
        level: strict ? 'ERROR' : 'WARNING',
        path: displayPath,
        line: purpose.line,
        message: '"## Purpose" must provide a concrete non-placeholder purpose statement',
      });
    }
  }

  if (!requirements) {
    issues.push({ level: 'ERROR', path: displayPath, message: 'Spec is missing "## Requirements" section' });
    return { valid: false, issues };
  }

  const { blocks } = parseRequirementBlocks(requirements.lines);
  if (blocks.length === 0) {
    issues.push({
      level: 'ERROR',
      path: displayPath,
      line: requirements.line,
      message: '"## Requirements" must include at least one "### Requirement:" block',
    });
  }

  const seen = new Set();
  for (const block of blocks) {
    const key = foldName(block.name);
    if (seen.has(key)) {
      issues.push({
        level: 'ERROR',
        path: displayPath,
        line: block.line,
        message: `Duplicate requirement "${block.name}"`,
      });
    } else {
      seen.add(key);
    }
    issues.push(...validateRequirementBlock(block, 'Requirement', displayPath, strict));
  }

  const valid = !issues.some((issue) => issue.level === 'ERROR' || (strict && issue.level === 'WARNING'));
  return { valid, issues };
}

function parseDeltaSpec(content) {
  const sections = parseH2Sections(content);
  const plan = {
    sectionPresence: { added: false, modified: false, removed: false, renamed: false },
    added: [],
    modified: [],
    removed: [],
    renamed: [],
    unpairedRenames: [],
    orphanedRequirements: [],
    unrecognizedDeltaSections: [],
  };

  for (const section of sections) {
    const heading = section.heading;
    const kind = heading ? DELTA_SECTIONS.get(heading.toLowerCase()) : null;
    if (!kind) {
      if (heading && /\brequirements\b/i.test(heading)) {
        plan.unrecognizedDeltaSections.push({ heading, line: section.line });
      }
      const { blocks } = parseRequirementBlocks(section.lines);
      for (const block of blocks) {
        plan.orphanedRequirements.push({ name: block.name, section: heading, line: block.line });
      }
      continue;
    }

    plan.sectionPresence[kind] = true;
    if (kind === 'added' || kind === 'modified') {
      const { blocks } = parseRequirementBlocks(section.lines);
      plan[kind].push(...blocks);
    } else if (kind === 'removed') {
      const { blocks } = parseRequirementBlocks(section.lines);
      for (const block of blocks) plan.removed.push({ name: block.name, line: block.line });
      for (const entry of section.lines) {
        const bullet = /^\s*[-*]\s+(?:Requirement:\s*)?(.+?)\s*$/i.exec(entry.text);
        if (bullet && !/^#{1,6}\s/.test(entry.text)) {
          const cleaned = bullet[1].replace(/^`(.+)`$/, '$1').trim();
          if (cleaned) plan.removed.push({ name: normalizeName(cleaned), line: entry.line });
        }
      }
    } else if (kind === 'renamed') {
      let pendingFrom = null;
      for (const entry of section.lines) {
        const from = /^\s*(?:[-*]\s+)?FROM:\s*(?:###\s+Requirement:\s*)?`?(.+?)`?\s*$/i.exec(entry.text);
        const to = /^\s*(?:[-*]\s+)?TO:\s*(?:###\s+Requirement:\s*)?`?(.+?)`?\s*$/i.exec(entry.text);
        if (from) {
          if (pendingFrom) plan.unpairedRenames.push({ side: 'FROM', ...pendingFrom });
          pendingFrom = { name: normalizeName(from[1]), line: entry.line };
        } else if (to) {
          if (!pendingFrom) {
            plan.unpairedRenames.push({ side: 'TO', name: normalizeName(to[1]), line: entry.line });
          } else {
            plan.renamed.push({ from: pendingFrom.name, to: normalizeName(to[1]), line: pendingFrom.line });
            pendingFrom = null;
          }
        }
      }
      if (pendingFrom) plan.unpairedRenames.push({ side: 'FROM', ...pendingFrom });
    }
  }
  return plan;
}

async function discoverDeltaSpecs(specsDir) {
  const discovered = [];
  const unreadFiles = [];
  let hasRootSpec = false;

  async function walk(dir, relPrefix = '') {
    let entries;
    try {
      entries = await readdir(dir, { withFileTypes: true });
    } catch (error) {
      if (error.code === 'ENOENT' || error.code === 'ENOTDIR') return;
      throw error;
    }
    entries.sort((a, b) => a.name.localeCompare(b.name));
    for (const entry of entries) {
      const fullPath = path.join(dir, entry.name);
      const relPath = relPrefix ? `${relPrefix}/${entry.name}` : entry.name;
      if (entry.isDirectory()) {
        await walk(fullPath, relPath);
      } else if (entry.isFile()) {
        if (relPath === 'spec.md') {
          hasRootSpec = true;
        } else if (entry.name === 'spec.md' && relPrefix.length > 0) {
          discovered.push({ id: relPrefix, specFile: fullPath, relPath });
        } else if (entry.name.endsWith('.md')) {
          unreadFiles.push(relPath);
        }
      }
    }
  }

  await walk(specsDir);
  return { discovered, unreadFiles, hasRootSpec };
}

async function fileExists(targetPath) {
  try {
    const info = await stat(targetPath);
    return info.isFile();
  } catch (error) {
    if (error.code === 'ENOENT' || error.code === 'ENOTDIR') return false;
    throw error;
  }
}

async function mainSpecScenarioMap(mainSpecsDir, capabilityId) {
  const mainFile = path.join(mainSpecsDir, ...capabilityId.split('/'), 'spec.md');
  if (!(await fileExists(mainFile))) return null;
  const content = await readFile(mainFile, 'utf8');
  const sections = parseH2Sections(content);
  const requirements = sections.find((section) => section.heading?.toLowerCase() === 'requirements');
  if (!requirements) return new Map();
  const { blocks } = parseRequirementBlocks(requirements.lines);
  const map = new Map();
  for (const block of blocks) {
    const { scenarios } = parseScenarios(block.lines);
    map.set(foldName(block.name), scenarios.map((scenario) => scenario.name));
  }
  return map;
}

export async function validateChangeDir(changeDir, { root = DEFAULT_ROOT, strict = false } = {}) {
  const issues = [];
  const changeName = path.basename(changeDir);
  const mainSpecsDir = path.join(root, 'openspec', 'specs');

  const metaPath = path.join(changeDir, '.openspec.yaml');
  if (!(await fileExists(metaPath))) {
    issues.push({ level: 'ERROR', path: `${changeName}/.openspec.yaml`, message: 'Missing .openspec.yaml metadata' });
  } else {
    const meta = await readFile(metaPath, 'utf8');
    if (!/^\s*schema:\s*\S+/m.test(meta)) {
      issues.push({ level: 'ERROR', path: `${changeName}/.openspec.yaml`, message: '.openspec.yaml must declare schema' });
    }
  }

  for (const artifact of ['proposal.md', 'design.md', 'tasks.md']) {
    if (!(await fileExists(path.join(changeDir, artifact)))) {
      issues.push({ level: 'ERROR', path: `${changeName}/${artifact}`, message: `Missing required artifact ${artifact}` });
    }
  }

  const tasksPath = path.join(changeDir, 'tasks.md');
  if (await fileExists(tasksPath)) {
    const tasksText = await readFile(tasksPath, 'utf8');
    if (!/^\s*[-*]\s+\[[ xX]\]\s+/m.test(tasksText)) {
      issues.push({
        level: strict ? 'ERROR' : 'WARNING',
        path: `${changeName}/tasks.md`,
        message: 'tasks.md must contain at least one markdown task checkbox (- [ ] or - [x])',
      });
    }
  }

  const specsDir = path.join(changeDir, 'specs');
  const { discovered, unreadFiles, hasRootSpec } = await discoverDeltaSpecs(specsDir);
  if (hasRootSpec) {
    issues.push({
      level: 'ERROR',
      path: `${changeName}/specs/spec.md`,
      message: 'Delta spec found at specs/spec.md; must live under specs/<capability>/spec.md',
    });
  }
  for (const unread of unreadFiles) {
    issues.push({
      level: 'ERROR',
      path: `${changeName}/specs/${unread}`,
      message: `Unread delta markdown file specs/${unread}; delta specs must be specs/<capability>/spec.md`,
    });
  }

  let totalDeltas = 0;
  for (const { id: specId, specFile, relPath } of discovered) {
    const entryPath = `${changeName}/specs/${relPath}`;
    const content = await readFile(specFile, 'utf8');
    const plan = parseDeltaSpec(content);

    for (const bad of plan.unrecognizedDeltaSections) {
      issues.push({
        level: 'ERROR',
        path: entryPath,
        line: bad.line,
        message: `Unrecognized delta section "## ${bad.heading}"`,
      });
    }
    for (const orphan of plan.orphanedRequirements) {
      issues.push({
        level: strict ? 'ERROR' : 'WARNING',
        path: entryPath,
        line: orphan.line,
        message: `Orphaned requirement "${orphan.name}" outside ADDED/MODIFIED/REMOVED/RENAMED delta sections`,
      });
    }
    for (const unpaired of plan.unpairedRenames) {
      issues.push({
        level: 'ERROR',
        path: entryPath,
        line: unpaired.line,
        message: `Unpaired RENAMED ${unpaired.side}: "${unpaired.name}"`,
      });
    }

    const sectionCount = Object.values(plan.sectionPresence).filter(Boolean).length;
    const entryCount = plan.added.length + plan.modified.length + plan.removed.length + plan.renamed.length;
    if (sectionCount === 0) {
      issues.push({
        level: 'ERROR',
        path: entryPath,
        message: 'No delta sections found (expected ## ADDED/MODIFIED/REMOVED/RENAMED Requirements)',
      });
      continue;
    }
    if (entryCount === 0) {
      issues.push({
        level: 'ERROR',
        path: entryPath,
        message: 'Delta sections found, but no requirement entries were parsed',
      });
      continue;
    }

    const addedNames = new Set();
    const modifiedNames = new Set();
    const removedNames = new Set();
    const renamedFrom = new Set();
    const renamedTo = new Set();

    for (const block of plan.added) {
      totalDeltas++;
      const key = foldName(block.name);
      if (addedNames.has(key)) {
        issues.push({ level: 'ERROR', path: entryPath, line: block.line, message: `Duplicate requirement in ADDED: "${block.name}"` });
      } else {
        addedNames.add(key);
      }
      issues.push(...validateRequirementBlock(block, 'ADDED', entryPath, strict));
    }

    for (const block of plan.modified) {
      totalDeltas++;
      const key = foldName(block.name);
      if (modifiedNames.has(key)) {
        issues.push({ level: 'ERROR', path: entryPath, line: block.line, message: `Duplicate requirement in MODIFIED: "${block.name}"` });
      } else {
        modifiedNames.add(key);
      }
      issues.push(...validateRequirementBlock(block, 'MODIFIED', entryPath, strict));
    }

    for (const entry of plan.removed) {
      totalDeltas++;
      const key = foldName(entry.name);
      if (removedNames.has(key)) {
        issues.push({ level: 'ERROR', path: entryPath, line: entry.line, message: `Duplicate requirement in REMOVED: "${entry.name}"` });
      } else {
        removedNames.add(key);
      }
    }

    for (const entry of plan.renamed) {
      totalDeltas++;
      const fromKey = foldName(entry.from);
      const toKey = foldName(entry.to);
      if (renamedFrom.has(fromKey)) {
        issues.push({ level: 'ERROR', path: entryPath, line: entry.line, message: `Duplicate FROM in RENAMED: "${entry.from}"` });
      } else {
        renamedFrom.add(fromKey);
      }
      if (renamedTo.has(toKey)) {
        issues.push({ level: 'ERROR', path: entryPath, line: entry.line, message: `Duplicate TO in RENAMED: "${entry.to}"` });
      } else {
        renamedTo.add(toKey);
      }
    }

    for (const key of modifiedNames) {
      if (removedNames.has(key)) {
        issues.push({ level: 'ERROR', path: entryPath, message: `Requirement present in both MODIFIED and REMOVED: "${key}"` });
      }
      if (addedNames.has(key)) {
        issues.push({ level: 'ERROR', path: entryPath, message: `Requirement present in both MODIFIED and ADDED: "${key}"` });
      }
    }
    for (const key of addedNames) {
      if (removedNames.has(key)) {
        issues.push({ level: 'ERROR', path: entryPath, message: `Requirement present in both ADDED and REMOVED: "${key}"` });
      }
    }
    for (const entry of plan.renamed) {
      const fromKey = foldName(entry.from);
      const toKey = foldName(entry.to);
      if (modifiedNames.has(fromKey)) {
        issues.push({ level: 'ERROR', path: entryPath, message: `MODIFIED references old RENAMED header "${entry.from}"; use "${entry.to}"` });
      }
      if (addedNames.has(toKey)) {
        issues.push({ level: 'ERROR', path: entryPath, message: `RENAMED TO collides with ADDED for "${entry.to}"` });
      }
      if (removedNames.has(fromKey)) {
        issues.push({ level: 'ERROR', path: entryPath, message: `Requirement present in both RENAMED and REMOVED: "${entry.from}"` });
      }
    }

    if (plan.modified.length > 0) {
      const mainMap = await mainSpecScenarioMap(mainSpecsDir, specId);
      if (mainMap) {
        const renamedLookup = new Map(plan.renamed.map((entry) => [foldName(entry.to), foldName(entry.from)]));
        for (const block of plan.modified) {
          const targetKey = foldName(block.name);
          const lookupKey = renamedLookup.get(targetKey) ?? targetKey;
          const baseScenarios = mainMap.get(lookupKey);
          if (!baseScenarios) continue;
          const updated = new Set(parseScenarios(block.lines).scenarios.map((scenario) => foldName(scenario.name)));
          for (const scenarioName of baseScenarios) {
            if (!updated.has(foldName(scenarioName))) {
              issues.push({
                level: 'ERROR',
                path: entryPath,
                line: block.line,
                message: `MODIFIED "${block.name}" drops baseline scenario "${scenarioName}"`,
              });
            }
          }
        }
      }
    }
  }

  if (totalDeltas === 0 && !hasRootSpec && unreadFiles.length === 0) {
    issues.push({ level: 'ERROR', path: changeName, message: 'Change contains no delta requirements under specs/' });
  }

  const valid = !issues.some((issue) => issue.level === 'ERROR' || (strict && issue.level === 'WARNING'));
  return { valid, issues };
}

async function activeChangeNames(root) {
  const changesDir = path.join(root, 'openspec', 'changes');
  let entries;
  try {
    entries = await readdir(changesDir, { withFileTypes: true });
  } catch (error) {
    if (error.code === 'ENOENT') return [];
    throw error;
  }
  return entries
    .filter((entry) => entry.isDirectory() && entry.name !== 'archive' && !entry.name.startsWith('.'))
    .map((entry) => entry.name)
    .sort((a, b) => a.localeCompare(b));
}

async function baselineSpecNames(root) {
  const specsDir = path.join(root, 'openspec', 'specs');
  let entries;
  try {
    entries = await readdir(specsDir, { withFileTypes: true });
  } catch (error) {
    if (error.code === 'ENOENT') return [];
    throw error;
  }
  const names = [];
  for (const entry of entries) {
    if (!entry.isDirectory() || entry.name.startsWith('.')) continue;
    if (await fileExists(path.join(specsDir, entry.name, 'spec.md'))) names.push(entry.name);
  }
  return names.sort((a, b) => a.localeCompare(b));
}

export async function validateAll({ root = DEFAULT_ROOT, strict = false, target = null } = {}) {
  const results = [];
  const changes = await activeChangeNames(root);
  const specs = await baselineSpecNames(root);

  if (target) {
    if (changes.includes(target)) {
      const report = await validateChangeDir(path.join(root, 'openspec', 'changes', target), { root, strict });
      results.push({ kind: 'change', name: target, ...report });
    } else if (specs.includes(target)) {
      const specFile = path.join(root, 'openspec', 'specs', target, 'spec.md');
      const report = await validateSpecFile(specFile, { strict, displayPath: `openspec/specs/${target}/spec.md` });
      results.push({ kind: 'spec', name: target, ...report });
    } else {
      return {
        results: [{
          kind: 'unknown',
          name: target,
          valid: false,
          issues: [{ level: 'ERROR', path: target, message: `Unknown OpenSpec change or spec "${target}"` }],
        }],
        passed: 0,
        failed: 1,
      };
    }
  } else {
    for (const name of changes) {
      const report = await validateChangeDir(path.join(root, 'openspec', 'changes', name), { root, strict });
      results.push({ kind: 'change', name, ...report });
    }
    for (const name of specs) {
      const specFile = path.join(root, 'openspec', 'specs', name, 'spec.md');
      const report = await validateSpecFile(specFile, { strict, displayPath: `openspec/specs/${name}/spec.md` });
      results.push({ kind: 'spec', name, ...report });
    }
  }

  const passed = results.filter((entry) => entry.valid).length;
  const failed = results.length - passed;
  return { results, passed, failed };
}

export async function listChanges({ root = DEFAULT_ROOT } = {}) {
  const names = await activeChangeNames(root);
  const changes = [];
  for (const name of names) {
    const tasksPath = path.join(root, 'openspec', 'changes', name, 'tasks.md');
    let completedTasks = 0;
    let totalTasks = 0;
    let lastModified = null;
    if (await fileExists(tasksPath)) {
      const [content, info] = await Promise.all([readFile(tasksPath, 'utf8'), stat(tasksPath)]);
      lastModified = info.mtime.toISOString();
      for (const line of content.split('\n')) {
        if (/^\s*[-*]\s+\[[xX]\]\s+/.test(line)) {
          completedTasks++;
          totalTasks++;
        } else if (/^\s*[-*]\s+\[ \]\s+/.test(line)) {
          totalTasks++;
        }
      }
    }
    const status = totalTasks > 0 && completedTasks === totalTasks ? 'complete' : 'in-progress';
    changes.push({ name, completedTasks, totalTasks, lastModified, status });
  }
  return { changes, root: { path: root } };
}

export async function statusChanges({ root = DEFAULT_ROOT, target = null } = {}) {
  const names = target ? [target] : await activeChangeNames(root);
  const entries = [];
  for (const name of names) {
    const changeDir = path.join(root, 'openspec', 'changes', name);
    const proposal = await fileExists(path.join(changeDir, 'proposal.md'));
    const design = await fileExists(path.join(changeDir, 'design.md'));
    const tasks = await fileExists(path.join(changeDir, 'tasks.md'));
    const { discovered } = await discoverDeltaSpecs(path.join(changeDir, 'specs'));
    const specs = discovered.length > 0;
    const artifacts = { proposal, specs, design, tasks };
    const completed = Object.values(artifacts).filter(Boolean).length;
    entries.push({ name, changeDir, artifacts, completed, total: 4 });
  }
  return entries;
}

function parseRootArg(args) {
  const idx = args.indexOf('--root');
  if (idx >= 0 && args[idx + 1]) return path.resolve(args[idx + 1]);
  return DEFAULT_ROOT;
}

async function main(argv) {
  const [command, ...rest] = argv;
  const root = parseRootArg(rest);
  const positional = [];
  for (let i = 0; i < rest.length; i++) {
    if (rest[i] === '--root') {
      i++;
      continue;
    }
    if (!rest[i].startsWith('-')) positional.push(rest[i]);
  }

  if (command === 'validate') {
    const strict = rest.includes('--strict');
    const target = rest.includes('--all') ? null : (positional[0] ?? null);
    const { results, passed, failed } = await validateAll({ root, strict, target });
    for (const entry of results) {
      const icon = entry.valid ? '✓' : '✗';
      console.log(`${icon} ${entry.kind}/${entry.name}`);
      if (!entry.valid) {
        for (const issue of entry.issues) {
          const loc = issue.line ? `${issue.path}:${issue.line}` : issue.path;
          console.error(`  [${issue.level}] ${loc}: ${issue.message}`);
        }
      }
    }
    console.log(`Totals: ${passed} passed, ${failed} failed (${results.length} items)`);
    return failed === 0 ? 0 : 1;
  }

  if (command === 'list') {
    const data = await listChanges({ root });
    if (rest.includes('--json')) {
      console.log(JSON.stringify(data, null, 2));
    } else {
      for (const change of data.changes) {
        console.log(`${change.name}: ${change.completedTasks}/${change.totalTasks} tasks (${change.status})`);
      }
    }
    return 0;
  }

  if (command === 'status') {
    const target = rest.includes('--all') ? null : (positional[0] ?? null);
    const entries = await statusChanges({ root, target });
    for (const entry of entries) {
      console.log(`Change: ${entry.name}`);
      console.log(`Change root: ${entry.changeDir}`);
      console.log(`Progress: ${entry.completed}/${entry.total} artifacts complete`);
      for (const [artifact, done] of Object.entries(entry.artifacts)) {
        console.log(`[${done ? 'x' : ' '}] ${artifact}`);
      }
      console.log('');
    }
    return 0;
  }

  console.error('Usage: node scripts/openspec.mjs <validate|list|status> [options]');
  return 2;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  process.exitCode = await main(process.argv.slice(2));
}
