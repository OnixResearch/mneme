#!/usr/bin/env node
// Local loop control, not an authorization boundary. Completion is recorded only
// by `verify`; the prompt must never manufacture or weaken its evidence.
import { createHash, randomUUID } from 'node:crypto';
import { createWriteStream } from 'node:fs';
import { lstat, mkdir, readFile, readdir, readlink, realpath, rename, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { spawn, spawnSync } from 'node:child_process';
import { finished } from 'node:stream/promises';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const statePath = 'docs/implementation-state.json';
const progressPath = 'docs/implementation-progress.md';
const acceptancePath = 'acceptance/required-capabilities.json';
const ratsVendorPath = 'vendor/rats';
const fingerprintAlgorithm = 'sha256-source-v1';
const expectedCapabilities = {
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
  'add-notes-vault': 'notes-vault',
  'add-note-management': 'note-management',
  'add-desktop-visual-system': 'desktop-visual-system',
  'add-desktop-launcher': 'desktop-launcher',
  'add-octet-lint-gate': 'octet-lint-gate',
  'expand-octet-full-workspace': 'octet-workspace-gate',
  'add-octet-all-lint-ratchet': 'octet-all-lint-ratchet',
  'add-verified-decision-kernel': 'verified-decision-kernel',
  'add-external-retrieval-benchmarks': 'external-retrieval-benchmarks',
  'add-weighted-lexical-ranking': 'lexical-relevance',
  'add-beir-retrieval-benchmarks': 'beir-retrieval-benchmarks',
  'add-weighted-rank-fusion': 'auxiliary-rank-fusion',
  'add-image-attachments': 'image-attachments',
};

// A plan entry marked `"kind": "tooling"` is repository assurance or lint
// tooling, not a product capability, so it carries no acceptance suites.
const toolingChange = (change) => change?.kind === 'tooling';

// Every workspace member, named explicitly. `--all` would follow the `vendor/rats`
// symlink and format the external Rats checkout, which Nix never sees.
const workspacePackages = [
  'mneme-kernel', 'mneme-core', 'mneme-store', 'mneme-memory', 'mneme-consolidation',
  'mneme-prolog', 'mneme-retention', 'mneme-doc', 'mneme-datalog', 'mneme-recall',
  'mneme-api', 'mneme-desktop', 'mneme-eval', 'mneme-cli',
];
const formatScope = workspacePackages.flatMap((name) => ['-p', name]);

const gates = [
  ['specifications', ['npm', 'run', 'check']],
  ['format', ['cargo', 'fmt', ...formatScope, '--', '--check']],
  ['clippy', ['cargo', 'clippy', '--locked', '--workspace', '--all-targets', '--all-features', '--', '-D', 'warnings']],
  ['tests', ['cargo', 'test', '--locked', '--workspace', '--all-targets', '--all-features']],
  ['doctests', ['cargo', 'test', '--locked', '--workspace', '--doc', '--all-features']],
  ['kernel-proofs', ['node', 'scripts/verify-kernel-proofs.mjs']],
  ['acceptance', ['just', 'acceptance']],
  ['nix-package', ['nix', 'build', '--no-link', '.#default']],
  ['nix-checks', ['nix', 'flake', 'check', '--no-write-lock-file']],
].map(([id, argv]) => ({ id, argv }));

const now = () => new Date().toISOString();
const sha256 = (data) => createHash('sha256').update(data).digest('hex');
const read = (relative) => readFile(path.join(root, relative), 'utf8');
const nonempty = (value) => typeof value === 'string' && value.trim().length > 0;
const validDigest = (value) => typeof value === 'string' && /^[a-f0-9]{64}$/.test(value);
const validTime = (value) => typeof value === 'string' && Number.isFinite(Date.parse(value));
const same = (left, right) => JSON.stringify(left) === JSON.stringify(right);

async function exists(relative) {
  try { await lstat(path.join(root, relative)); return true; }
  catch (error) {
    if (error.code === 'ENOENT' || error.code === 'ENOTDIR') return false;
    throw error;
  }
}

async function readState({ resetting = false } = {}) {
  const state = JSON.parse(await read(statePath));
  if (state.schemaVersion !== 1 || !['in_progress', 'blocked', 'complete'].includes(state.status)) {
    throw new Error(`${statePath}: unsupported schemaVersion or status`);
  }
  if (!validTime(state.updatedAt)) throw new Error(`${statePath}: updatedAt must be an ISO timestamp`);
  if (!resetting && state.status === 'blocked') {
    const blocker = state.blocker;
    if (!blocker || !['reason', 'evidence', 'nextAction'].every((key) => nonempty(blocker[key]))
      || !validTime(blocker.recordedAt)) {
      throw new Error(`${statePath}: blocked requires reason, evidence, nextAction and recordedAt`);
    }
  } else if (!resetting && state.blocker != null) {
    throw new Error(`${statePath}: only blocked state may contain a blocker`);
  }
  if (!resetting && state.status === 'complete') validateVerification(state.verification);
  else if (!resetting && state.verification != null) {
    throw new Error(`${statePath}: only complete state may contain verification`);
  }
  return state;
}

function validateVerification(verification) {
  if (!verification || verification.recordedBy !== 'scripts/loop-state.mjs verify'
    || verification.fingerprintAlgorithm !== fingerprintAlgorithm
    || !validDigest(verification.sourceFingerprint)
    || !/^[a-zA-Z0-9-]+$/.test(verification.runId ?? '')
    || !validTime(verification.startedAt) || !validTime(verification.completedAt)
    || !Array.isArray(verification.capabilities)
    || !Array.isArray(verification.gates) || verification.gates.length !== gates.length) {
    throw new Error(`${statePath}: complete requires evidence recorded by the verify command`);
  }
  for (const [index, expected] of gates.entries()) {
    const actual = verification.gates[index];
    const log = `.mneme-loop/verification/${verification.runId}/${expected.id}.log`;
    if (!actual || actual.id !== expected.id || !same(actual.argv, expected.argv)
      || actual.exitCode !== 0 || actual.signal != null || actual.error != null
      || actual.log !== log || !validDigest(actual.logSha256)
      || !validTime(actual.startedAt) || !validTime(actual.completedAt)) {
      throw new Error(`${statePath}: missing successful evidence for ${expected.id}`);
    }
  }
}

async function writeState(state) {
  state.updatedAt = now();
  const temporary = path.join(root, `${statePath}.tmp-${process.pid}`);
  await writeFile(temporary, `${JSON.stringify(state, null, 2)}\n`, { mode: 0o600 });
  await rename(temporary, path.join(root, statePath));
}

// Do not honor .gitignore: an ignored but otherwise ordinary source file still
// invalidates verification. Only explicit generated outputs and mutable control
// records are excluded. Git metadata is not application source.
function excluded(relative, entry) {
  const parts = relative.split('/');
  // `.lake` holds fetched Lake packages and Lean build output, like `target`.
  if (parts.some((part) => ['.git', 'node_modules', 'target', '.direnv', '.lake'].includes(part))) return true;
  // Nix supplies the pinned Rats source; the local vendor link is environment.
  if (parts[0] === 'vendor' && parts[1] === 'rats') return true;
  if (['.mneme-loop', '.runtime', '.local', 'coverage', 'playwright-report', 'test-results', 'dist'].includes(parts[0])) return true;
  if (relative === statePath || relative === progressPath || relative.startsWith(`${statePath}.tmp-`)) return true;
  return parts.length === 1 && /^result(?:-[\w.-]+)?$/.test(relative) && entry.isSymbolicLink();
}

async function sourceFingerprint() {
  const hash = createHash('sha256').update(`${fingerprintAlgorithm}\0`);
  async function walk(relative = '') {
    const directory = path.join(root, relative);
    const entries = (await readdir(directory, { withFileTypes: true }))
      .sort((left, right) => left.name < right.name ? -1 : left.name > right.name ? 1 : 0);
    for (const entry of entries) {
      const child = relative ? `${relative}/${entry.name}` : entry.name;
      if (excluded(child, entry)) continue;
      const absolute = path.join(root, child);
      if (entry.isDirectory()) {
        await walk(child);
      } else if (entry.isFile()) {
        const metadata = await lstat(absolute);
        const bytes = await readFile(absolute);
        hash.update(`file\0${child}\0${metadata.mode & 0o111}\0${bytes.length}\0`).update(bytes).update('\0');
      } else if (entry.isSymbolicLink()) {
        const target = await realpath(absolute);
        const targetRelative = path.relative(root, target).split(path.sep).join('/');
        if (targetRelative === '..' || targetRelative.startsWith('../') || path.isAbsolute(targetRelative)
          || excluded(targetRelative, await lstat(target))) {
          throw new Error(`Source symlink ${child} points outside fingerprinted source`);
        }
        hash.update(`symlink\0${child}\0${await readlink(absolute)}\0`);
      } else {
        throw new Error(`Unsupported source entry: ${child}`);
      }
    }
  }
  await walk();
  return hash.digest('hex');
}

function git(cwd, args) {
  return spawnSync('git', ['-C', cwd, ...args], { cwd: root, encoding: 'utf8', maxBuffer: 16 * 1024 * 1024 });
}

// The Rats revision the Nix gates build. A `rats` flake input wins when present;
// this repository currently pins it with `builtins.fetchTree` in flake.nix.
async function pinnedRatsRevision() {
  if (await exists('flake.lock')) {
    let lock;
    try { lock = JSON.parse(await read('flake.lock')); }
    catch (error) { return { error: `Cannot read flake.lock: ${error.message}` }; }
    const inputs = lock.nodes?.[lock.root ?? 'root']?.inputs ?? {};
    for (const [name, node] of Object.entries(inputs)) {
      if (!/rats/i.test(name)) continue;
      const revision = lock.nodes?.[node]?.locked?.rev;
      if (typeof revision === 'string' && /^[0-9a-f]{40}$/.test(revision)) return { revision };
    }
  }
  if (!await exists('flake.nix')) return { error: 'flake.nix is missing' };
  const match = (await read('flake.nix')).match(/ratsSrc\s*=\s*builtins\.fetchTree\s*\{[^}]*?\brev\s*=\s*"([0-9a-f]{40})"/s);
  if (match) return { revision: match[1] };
  return { error: 'no Rats revision is pinned in flake.lock or flake.nix' };
}

// The top-level Rats directories Mneme compiles through path dependencies.
async function ratsConsumedPaths() {
  const names = new Set();
  if (!await exists('crates')) return [];
  for (const entry of await readdir(path.join(root, 'crates'), { withFileTypes: true })) {
    if (!entry.isDirectory()) continue;
    const manifest = `crates/${entry.name}/Cargo.toml`;
    if (!await exists(manifest)) continue;
    for (const match of (await read(manifest)).matchAll(/path\s*=\s*"[^"]*vendor\/rats\/([^/"]+)/g)) names.add(match[1]);
  }
  return [...names].sort();
}

// A local vendor/rats checkout is what the local gates compile and format, so
// completion evidence is only bound to the pinned source when that checkout is
// the pinned revision and has no local edits in the consumed crates.
async function vendoredRatsProblem() {
  if (!await exists(ratsVendorPath)) return null;
  const pin = await pinnedRatsRevision();
  if (pin.error) return `${ratsVendorPath} exists but ${pin.error}`;
  const head = git(ratsVendorPath, ['rev-parse', 'HEAD']);
  if (head.error || head.status !== 0) return `${ratsVendorPath} is not a readable Git checkout`;
  const revision = head.stdout.trim();
  if (revision !== pin.revision) {
    return `${ratsVendorPath} HEAD ${revision} differs from the pinned Rats revision ${pin.revision}`;
  }
  const consumed = await ratsConsumedPaths();
  if (!consumed.length) return null;
  const status = git(ratsVendorPath, ['status', '--porcelain', '--untracked-files=all', '--', ...consumed]);
  if (status.error || status.status !== 0) return `Cannot inspect ${ratsVendorPath} for local changes`;
  const changes = status.stdout.trim();
  if (changes) {
    return `${ratsVendorPath} has uncommitted changes in the crates Mneme consumes: ${changes.split('\n').length} path(s)`;
  }
  return null;
}

async function completionAudit() {
  const errors = [];
  let plan;
  try { plan = JSON.parse(await read('docs/plan.json')); }
  catch (error) { return { errors: [`Cannot read docs/plan.json: ${error.message}`], capabilities: [] }; }
  if (plan.formatVersion !== 1 || plan.state !== 'complete' || !Array.isArray(plan.changes)) {
    errors.push('docs/plan.json must have formatVersion 1, state complete and a changes array');
  }
  const changes = Array.isArray(plan.changes) ? plan.changes : [];
  const ids = changes.map((change) => change.id);
  if (new Set(ids).size !== ids.length) errors.push('Plan contains duplicate change IDs');
  const capabilities = [];
  for (const [id, capability] of Object.entries(expectedCapabilities)) {
    if (!changes.some((change) => change.id === id && change.capability === capability)) {
      errors.push(`Required scope missing: ${id} / ${capability}`);
    }
  }
  let archiveEntries = [];
  if (await exists('openspec/changes/archive')) archiveEntries = await readdir(path.join(root, 'openspec/changes/archive'));
  for (const entry of archiveEntries) {
    const archive = `openspec/changes/archive/${entry}`;
    if ((await lstat(path.join(root, archive))).isDirectory()
      && !changes.some((change) => change.archivePath === archive)) {
      errors.push(`Unlisted archive: ${archive}`);
    }
  }
  for (const change of changes) {
    const { id, capability, archivePath } = change;
    if (!/^[a-z][a-z0-9-]*$/.test(id ?? '') || !/^[a-z][a-z0-9-]*$/.test(capability ?? '')) {
      errors.push('Plan contains an invalid change ID or capability');
      continue;
    }
    if (change.kind !== undefined && change.kind !== 'tooling') {
      errors.push(`${id}: unsupported kind ${JSON.stringify(change.kind)}`);
    }
    const validArchive = typeof archivePath === 'string'
      && new RegExp(`^openspec/changes/archive/\\d{4}-\\d{2}-\\d{2}-${id}$`).test(archivePath);
    if (change.status !== 'implemented' || !validArchive) {
      errors.push(`${id}: requires implemented status and a dated archivePath`);
      continue;
    }
    if (await exists(`openspec/changes/${id}`)) errors.push(`${id}: active directory still exists`);
    if (archiveEntries.filter((entry) => entry.endsWith(`-${id}`)).length !== 1) {
      errors.push(`${id}: requires exactly one archive`);
    }
    for (const artifact of ['.openspec.yaml', 'proposal.md', 'design.md', 'tasks.md', `specs/${capability}/spec.md`]) {
      if (!await exists(`${archivePath}/${artifact}`)) errors.push(`${archivePath}: missing ${artifact}`);
    }
    if (await exists(`${archivePath}/tasks.md`)) {
      const tasks = await read(`${archivePath}/tasks.md`);
      if (!/^\s*- \[[xX]\]\s+/m.test(tasks) || /^\s*[-*+] \[ \]\s+/m.test(tasks)) {
        errors.push(`${id}: archive must contain completed tasks and no unchecked tasks`);
      }
    }
    const baseline = `openspec/specs/${capability}/spec.md`;
    if (!await exists(baseline)) errors.push(`${id}: missing implemented baseline ${baseline}`);
    else {
      const spec = await read(baseline);
      if (!/^### Requirement:/m.test(spec) || !/^#### Scenario:/m.test(spec)) {
        errors.push(`${baseline}: no implemented requirements or scenarios`);
      }
    }
    capabilities.push({ id, capability, archivePath });
  }
  // `just acceptance` decides completion from this manifest, so the controller
  // pins it to the plan's product capabilities: dropping a capability or
  // emptying its suites must not look complete.
  const productCapabilities = changes
    .filter((change) => nonempty(change?.id) && nonempty(change?.capability)
      && !toolingChange(change))
    .map((change) => [change.id, change.capability]);
  let required = null;
  try { required = JSON.parse(await read(acceptancePath)); }
  catch (error) { errors.push(`Cannot read ${acceptancePath}: ${error.message}`); }
  if (required != null) {
    if (required.format !== 'mneme.required-capabilities' || required.version !== 1
      || !Array.isArray(required.capabilities)) {
      errors.push(`${acceptancePath} must have format mneme.required-capabilities, version 1 and a capabilities array`);
    } else {
      const declared = new Map();
      for (const entry of required.capabilities) {
        const capability = entry?.capability;
        if (typeof capability !== 'string' || !/^[a-z][a-z0-9-]*$/.test(capability)) {
          errors.push(`${acceptancePath}: invalid capability name`);
          continue;
        }
        if (declared.has(capability)) errors.push(`${acceptancePath}: duplicate capability ${capability}`);
        declared.set(capability, entry);
        if (!nonempty(entry.change)) errors.push(`${acceptancePath}: ${capability} must name its change`);
        const suites = entry.suites;
        if (!Array.isArray(suites) || suites.length === 0
          || !suites.every((suite) => typeof suite === 'string' && suite.trim().length > 0)) {
          errors.push(`${acceptancePath}: ${capability} must require at least one suite`);
        }
        // A required suite whose fixture loses a case must fail, so the manifest
        // has to say which cases each listed suite holds.
        const declaredCases = entry.cases;
        if (declaredCases === null || typeof declaredCases !== 'object' || Array.isArray(declaredCases)) {
          errors.push(`${acceptancePath}: ${capability} must declare the cases of every required suite`);
        } else {
          for (const [suite, ids] of Object.entries(declaredCases)) {
            if (Array.isArray(suites) && !suites.includes(suite)) {
              errors.push(`${acceptancePath}: ${capability} declares cases for unlisted suite ${suite}`);
            }
            if (!Array.isArray(ids) || ids.length === 0
              || !ids.every((id) => typeof id === 'string' && id.trim().length > 0)) {
              errors.push(`${acceptancePath}: ${capability} suite ${suite} must declare at least one non-empty case identifier`);
            } else if (new Set(ids).size !== ids.length) {
              errors.push(`${acceptancePath}: ${capability} suite ${suite} repeats a case identifier`);
            }
          }
          if (Array.isArray(suites)) {
            for (const suite of suites) {
              if (!Object.hasOwn(declaredCases, suite)) {
                errors.push(`${acceptancePath}: ${capability} must declare the cases of suite ${suite}`);
              }
            }
          }
        }
      }
      for (const [id, capability] of productCapabilities) {
        const entry = declared.get(capability);
        if (!entry) errors.push(`Acceptance manifest is missing required capability: ${capability} (${id})`);
        else if (entry.change !== id) errors.push(`${acceptancePath}: ${capability} must name change ${id}`);
      }
      for (const capability of declared.keys()) {
        if (!productCapabilities.some(([, name]) => name === capability)) {
          errors.push(`Acceptance manifest lists a capability outside the plan: ${capability}`);
        }
      }
    }
  }
  const ratsProblem = await vendoredRatsProblem();
  if (ratsProblem) errors.push(ratsProblem);
  if (await exists('openspec/changes')) {
    const entries = await readdir(path.join(root, 'openspec/changes'), { withFileTypes: true });
    for (const entry of entries) {
      if (entry.isDirectory() && entry.name !== 'archive') errors.push(`Active change remains: ${entry.name}`);
    }
    async function checkRemainingTasks(directory) {
      for (const entry of await readdir(path.join(root, directory), { withFileTypes: true })) {
        const child = `${directory}/${entry.name}`;
        if (entry.isDirectory()) await checkRemainingTasks(child);
        else if (entry.name === 'tasks.md' && /^\s*[-*+] \[ \]\s+/m.test(await read(child))) {
          errors.push(`Unchecked tasks remain in ${child}`);
        }
      }
    }
    await checkRemainingTasks('openspec/changes');
  }
  for (const file of ['Cargo.toml', 'Cargo.lock', 'flake.nix', 'flake.lock', 'justfile']) {
    if (!await exists(file) || !(await read(file)).trim()) errors.push(`Missing nonempty ${file}`);
  }
  if (await exists('Cargo.lock')) {
    const lock = await read('Cargo.lock');
    if (!/^version\s*=\s*\d+\s*$/m.test(lock) || !/^\[\[package\]\]\s*$/m.test(lock)
      || !/^name\s*=\s*"[^"\n]+"\s*$/m.test(lock) || !/^version\s*=\s*"[^"\n]+"\s*$/m.test(lock)) {
      errors.push('Cargo.lock must be a real Cargo lockfile; --locked build gates validate it further');
    }
  }
  return { errors, capabilities: capabilities.sort((left, right) => left.id.localeCompare(right.id)) };
}

async function completionStatus(state) {
  if (state.status === 'blocked') return { code: 0, message: `BLOCKED: ${state.blocker.reason}` };
  if (state.status !== 'complete') return { code: 1, message: 'IN_PROGRESS: implementation is not verified complete' };
  const verification = state.verification;
  if (await sourceFingerprint() !== verification.sourceFingerprint) {
    return { code: 1, message: 'IN_PROGRESS: completion evidence is stale because source changed; run verify again' };
  }
  const audit = await completionAudit();
  if (audit.errors.length || !same(audit.capabilities, verification.capabilities)) {
    return { code: 1, message: `IN_PROGRESS: completion prerequisites are not satisfied: ${audit.errors.join('; ')}` };
  }
  for (const gate of verification.gates) {
    if (!await exists(gate.log) || sha256(await readFile(path.join(root, gate.log))) !== gate.logSha256) {
      return { code: 1, message: `IN_PROGRESS: missing or changed verification log for ${gate.id}; run verify again` };
    }
  }
  return { code: 0, message: 'COMPLETE: all required gates passed for the current source state' };
}

async function runGate(gate, runId) {
  const startedAt = now();
  const log = `.mneme-loop/verification/${runId}/${gate.id}.log`;
  await mkdir(path.dirname(path.join(root, log)), { recursive: true });
  const output = createWriteStream(path.join(root, log), { flags: 'wx', mode: 0o600 });
  const outputFinished = finished(output);
  // Attach immediately so an asynchronous disk error is reported as broken
  // control, rather than becoming an unhandled stream error.
  outputFinished.catch(() => {});
  const digest = createHash('sha256');
  const append = (data) => { digest.update(data); output.write(data); };
  append(`${JSON.stringify({ argv: gate.argv, startedAt })}\n`);
  console.log(`\nVerifying ${gate.id}: ${gate.argv.join(' ')}`);
  const result = await new Promise((resolve) => {
    const child = spawn(gate.argv[0], gate.argv.slice(1), { cwd: root, stdio: ['ignore', 'pipe', 'pipe'] });
    let error = null;
    child.stdout.on('data', (data) => { append(data); process.stdout.write(data); });
    child.stderr.on('data', (data) => { append(data); process.stderr.write(data); });
    child.once('error', (cause) => { error = cause.message; append(`${cause.message}\n`); });
    child.once('close', (exitCode, signal) => resolve({ exitCode, signal, error }));
  });
  const completedAt = now();
  append(`\n${JSON.stringify({ ...result, completedAt })}\n`);
  output.end();
  await outputFinished;
  return { id: gate.id, argv: gate.argv, ...result, startedAt, completedAt, log, logSha256: digest.digest('hex') };
}

async function verify() {
  const state = await readState();
  const startedAt = now();
  const runId = `${startedAt.replace(/[^a-zA-Z0-9]/g, '-')}-${randomUUID().slice(0, 8)}`;
  state.status = 'in_progress';
  state.blocker = null;
  state.verification = null;
  state.lastAttempt = { runId, startedAt, outcome: 'running', gates: [] };
  await writeState(state);
  const fail = async (message, extra = {}) => {
    const current = await readState();
    if (current.lastAttempt?.runId === runId && current.status === 'in_progress') {
      current.lastAttempt = { ...state.lastAttempt, ...extra, outcome: 'incomplete', completedAt: now(), message };
      await writeState(current);
    }
    console.error(message);
    return 1; // Build failures, including Cargo's 101, mean unfinished work.
  };
  const audit = await completionAudit();
  if (audit.errors.length) return fail(`Completion prerequisites failed:\n- ${audit.errors.join('\n- ')}`);
  const sourceBefore = await sourceFingerprint();
  for (const gate of gates) {
    const evidence = await runGate(gate, runId);
    state.lastAttempt.gates.push(evidence);
    if (evidence.exitCode !== 0 || evidence.signal || evidence.error) {
      return fail(`Gate ${gate.id} failed (exit ${evidence.exitCode ?? 'none'}${evidence.signal ? `, signal ${evidence.signal}` : ''}); see ${evidence.log}`);
    }
  }
  if (await sourceFingerprint() !== sourceBefore) {
    return fail('Source changed during verification; no completion recorded. Run verify again after all writers finish.');
  }
  const current = await readState();
  if (current.lastAttempt?.runId !== runId || current.status !== 'in_progress') {
    console.error('Loop state changed during verification; no completion recorded.');
    return 1;
  }
  const completedAt = now();
  state.status = 'complete';
  state.verification = {
    recordedBy: 'scripts/loop-state.mjs verify', runId, fingerprintAlgorithm,
    sourceFingerprint: sourceBefore, startedAt, completedAt,
    capabilities: audit.capabilities, gates: state.lastAttempt.gates,
  };
  state.lastAttempt = { runId, startedAt, completedAt, outcome: 'passed' };
  await writeState(state);
  console.log('COMPLETE: all required gates passed and evidence was bound to the current source state.');
  return 0;
}

async function main() {
  const [command, ...args] = process.argv.slice(2);
  if (command === 'verify' && args.length === 0) return verify();
  const state = await readState({ resetting: command === 'resume' && args.length === 0 });
  if (command === 'stop' && args.length === 0) {
    const result = await completionStatus(state);
    console.log(result.message);
    return result.code;
  }
  if (command === 'status' && args.length === 0) {
    const result = await completionStatus(state);
    console.log(JSON.stringify({ ...state, effectiveStatus: result.code === 1 ? 'in_progress' : state.status, message: result.message }, null, 2));
    return 0;
  }
  if (command === 'block' && args.length === 3 && args.every(nonempty)) {
    state.status = 'blocked';
    state.blocker = { reason: args[0].trim(), evidence: args[1].trim(), nextAction: args[2].trim(), recordedAt: now() };
    state.verification = null;
    state.lastAttempt = null;
    await writeState(state);
    console.log(`BLOCKED: ${state.blocker.reason}`);
    return 0;
  }
  if (command === 'resume' && args.length === 0) {
    state.status = 'in_progress';
    state.blocker = null;
    state.verification = null;
    state.lastAttempt = null;
    await writeState(state);
    console.log('IN_PROGRESS: loop state resumed; completion must be verified again');
    return 0;
  }
  console.error('Usage: node scripts/loop-state.mjs stop|status|verify|resume\n       node scripts/loop-state.mjs block "reason" "evidence" "next action"');
  return 2;
}

try { process.exitCode = await main(); }
catch (error) {
  console.error(`Loop control error: ${error.message}`);
  process.exitCode = 2;
}
