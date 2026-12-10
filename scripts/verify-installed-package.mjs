#!/usr/bin/env node
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { access, mkdir, mkdtemp, readFile, rm, stat, writeFile } from 'node:fs/promises';
import { constants as fsConstants } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { executableInPath, runCommand, unavailableExitCode } from './gate-process.mjs';

const project = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const requiredBinaries = ['mneme', 'mneme-desktop'];
const commandTimeoutMs = 60_000;
const scope = 'user:default';
const excerpt = 'Zirconium lanterns mark the north stair.';
const notes = [
  { name: 'stair.md', source: `# Équinox ledger\n\n${excerpt}\n` },
  { name: 'garden.md', source: '# Garden log\n\nMarigolds line the greenhouse path.\n' },
];

export async function missingPackageBinaries(packagePath) {
  const missing = [];
  for (const name of requiredBinaries) {
    const executable = path.join(packagePath, 'bin', name);
    try {
      const metadata = await stat(executable);
      await access(executable, fsConstants.X_OK);
      if (!metadata.isFile()) missing.push(name);
    } catch {
      missing.push(name);
    }
  }
  return missing;
}

export async function assertPackageBinaries(packagePath) {
  const missing = await missingPackageBinaries(packagePath);
  if (missing.length > 0) {
    throw new Error(`installed package is missing executable binaries: ${missing.join(', ')}`);
  }
}

function show(result) {
  process.stdout.write(result.stdout);
  process.stderr.write(result.stderr);
}

async function runScrubbed(executable, args, environment, workspace) {
  return runCommand(executable, args, { cwd: workspace, env: environment, timeoutMs: commandTimeoutMs });
}

// Inspect the shared tagged API result without flattening symbol keys or IDs.
function taggedFields(value) {
  assert.ok(value?.t === 'dictionary' && Array.isArray(value.entries), 'expected tagged dictionary');
  const fields = new Map();
  for (const { t, key, value: member } of value.entries) {
    assert.ok(t === 'entry' && key?.t === 'symbol' && typeof key.v === 'string', 'expected symbol entry');
    assert.ok(!fields.has(key.v), `duplicate tagged field ${key.v}`);
    fields.set(key.v, member);
  }
  return fields;
}

function taggedId(label, id) {
  return { t: 'record', label: { t: 'symbol', v: label }, fields: [{ t: 'string', v: id }] };
}

function recallCitation(result, revision, target) {
  assert.equal(result?.isError, false, 'mneme_recall did not return MCP success');
  assert.equal(result.content?.length, 1, 'expected one API result from mneme_recall');
  const [content] = result.content;
  assert.ok(content.type === 'text' && typeof content.text === 'string', 'expected tagged API result text');
  const document = JSON.parse(content.text);
  assert.equal(document.format, 'mneme.preserves-tagged-json');
  assert.equal(document.version, 1);
  const envelope = taggedFields(document.value);
  assert.deepEqual(envelope.get('format'), { t: 'string', v: 'mneme.agent-result' });
  assert.deepEqual(envelope.get('version'), { t: 'int', v: '1' });
  assert.deepEqual(envelope.get('operation'), { t: 'symbol', v: 'recall' });
  assert.deepEqual(envelope.get('request-id'), { t: 'string', v: 'installed-recall' });
  assert.deepEqual(envelope.get('status'), { t: 'symbol', v: 'ok' }, 'recall did not complete');
  const context = taggedFields(envelope.get('context'));
  assert.deepEqual(context.get('workspace-revision'), taggedId('workspace-revision', revision));
  const candidates = taggedFields(envelope.get('data')).get('candidates');
  assert.ok(candidates?.t === 'sequence' && Array.isArray(candidates.items) && candidates.items.length > 0,
    'mneme_recall returned no candidates');

  for (const item of candidates.items) {
    const candidate = taggedFields(item);
    const source = candidate.get('source');
    if (source?.fields?.[0]?.v !== target.source) continue;
    assert.deepEqual(source, taggedId('record-id', target.source));
    assert.deepEqual(candidate.get('source-revision'), taggedId('revision-id', target.sourceRevision),
      'citation names the wrong source revision');
    assert.deepEqual(candidate.get('quote'), { t: 'bool', v: true });
    const span = candidate.get('span');
    const text = candidate.get('text');
    assert.ok(span?.t === 'record' && span.label?.t === 'symbol' && span.label.v === 'span'
      && Array.isArray(span.fields) && span.fields.length === 2
      && span.fields.every(({ t, v }) => t === 'int' && typeof v === 'string' && /^(0|[1-9]\d*)$/.test(v)),
      'expected an inclusive byte span');
    const [start, end] = span.fields.map(({ v }) => Number(v));
    const bytes = Buffer.from(notes[0].source, 'utf8');
    assert.ok(0 <= start && start <= end && end < bytes.length, 'citation span lies outside the source');
    assert.deepEqual(text, { t: 'string', v: bytes.subarray(start, end + 1).toString('utf8') });
    assert.ok(text.v.includes(excerpt), 'citation does not contain the known excerpt');
    return { start, end, text: text.v };
  }
  throw new Error('mneme_recall did not cite the imported note');
}

async function recall(cli, environment, temporary, workspace, revision, target) {
  const session = `${workspace}.session.json`;
  await writeFile(session, JSON.stringify({
    principal: 'installed-package', workspace_root: workspace, scopes: [scope],
  }), { mode: 0o600, flag: 'wx' });
  const rpc = (method, params, id) => JSON.stringify({ jsonrpc: '2.0', method, params, id });
  const protocolVersion = '2024-11-05';
  const args = {
    contract_version: 1, request_id: 'installed-recall', scope, revision,
    query: 'Zirconium', at: '2026-01-01T00:00:00Z', modes: ['lexical'],
    max_quote_bytes: '128', max_context_bytes: '1024', max_time_ms: '5000',
  };
  const input = [
    rpc('initialize', { protocolVersion, capabilities: {}, clientInfo: { name: 'installed-package', version: '1' } }, 1),
    rpc('notifications/initialized', {}),
    rpc('tools/call', { name: 'mneme_recall', arguments: args }, 2),
    rpc('tools/call', {
      name: 'mneme_recall', arguments: { ...args, request_id: 'installed-foreign-recall', scope: 'user:other' },
    }, 3),
    '',
  ].join('\n');
  // The server reads newline-delimited stdin through EOF. Invoke the packaged
  // binary directly with the same allowlisted environment as the other calls.
  const child = spawnSync(cli, ['agent', 'mcp', '--full-catalog', '--session', session], {
    input, cwd: temporary, env: environment, encoding: 'utf8',
    timeout: commandTimeoutMs, killSignal: 'SIGKILL', maxBuffer: 3 * 1024 * 1024,
  });
  if (child.error) throw child.error;
  process.stderr.write(child.stderr);
  assert.equal(child.status, 0, `agent mcp did not exit cleanly (${child.signal ?? 'no signal'})`);
  const frames = child.stdout.trimEnd().split(/\r?\n/).map((line) => JSON.parse(line));
  assert.equal(frames.length, 3, 'expected exactly three JSON-RPC replies');
  for (const [index, frame] of frames.entries()) {
    assert.ok(frame?.jsonrpc === '2.0' && frame.id === index + 1 && !Object.hasOwn(frame, 'error'),
      `unexpected JSON-RPC response: ${JSON.stringify(frame)}`);
  }
  assert.equal(frames[0].result?.protocolVersion, protocolVersion);
  const citation = recallCitation(frames[1].result, revision, target);
  assert.equal(frames[2].result?.isError, true, 'session did not refuse recall outside its scope');
  const denial = JSON.parse(frames[2].result.content[0].text);
  assert.deepEqual(taggedFields(denial.value).get('status'), { t: 'symbol', v: 'denied' });
  return citation;
}

async function verifyRoundTrip(runJson, recallAt, workspace, temporary, genesis) {
  const working = path.join(workspace, 'working');
  await mkdir(working, { recursive: true });
  for (const { name, source } of notes) await writeFile(path.join(working, name), source);
  const imported = await runJson([
    'document', 'import-batch', workspace, '--scope', scope,
    '--actor', 'installed-package', '--idempotency-key', 'installed-notes', ...notes.map(({ name }) => name),
  ]);
  assert.equal(imported.count, notes.length);
  assert.match(imported.workspaceRevision, /^[0-9a-f]{32}$/);
  assert.deepEqual(imported.documents.map(({ path: name }) => name).sort(), notes.map(({ name }) => name).sort());
  const target = imported.documents.find(({ path: name }) => name === notes[0].name);
  for (const field of ['documentId', 'documentRevision', 'source', 'sourceRevision']) {
    assert.match(target[field], /^[0-9a-f]{32}$/, `invalid imported ${field}`);
  }
  assert.ok(typeof target.sourceDigest === 'string' && target.sourceDigest.length > 0, 'missing source digest');
  const statusAt = (root) => runJson(['workspace', 'status', root]);
  const before = await statusAt(workspace);
  assert.notEqual(before.revision, genesis);
  assert.equal(before.revision, imported.workspaceRevision, 'import did not commit the workspace head');
  const citation = await recallAt(workspace, before.revision, target);
  assert.equal((await statusAt(workspace)).revision, before.revision, 'recall changed the source workspace revision');

  // Deliberately diverge the working file. Restore must use the committed bytes.
  await writeFile(path.join(working, notes[0].name), '# Uncommitted edit\n');
  const archive = path.join(temporary, 'scoped.mneme-backup');
  const backup = await runJson(['workspace', 'backup', workspace, '--scope', scope, '--out', archive]);
  assert.equal(backup.scope, scope);
  assert.equal(backup.revision, before.revision);
  assert.deepEqual(backup.omissions, []);
  assert.equal((await statusAt(workspace)).revision, before.revision, 'backup changed the source workspace revision');

  const restored = path.join(temporary, 'restored');
  const report = await runJson(['workspace', 'restore-backup', restored, '--archive', archive]);
  assert.equal(report.scope, scope);
  assert.equal(report.rewrittenPredecessors, 0);
  assert.deepEqual(report.omissions, []);
  const restoredHead = (await statusAt(restored)).revision;
  assert.match(restoredHead, /^[0-9a-f]{32}$/);
  assert.equal(restoredHead, report.revision);
  const preview = await runJson(['document', 'preview', restored, target.documentId]);
  assert.equal(preview.document, target.documentId);
  assert.equal(preview.documentRevision, target.documentRevision);
  assert.equal(preview.path, target.path);
  assert.equal(preview.source, target.source);
  assert.equal(preview.sourceRevision, target.sourceRevision);
  assert.equal(preview.sourceDigest, target.sourceDigest);
  assert.equal(preview.sourceAvailable, true);
  for (const { name, source } of notes) {
    assert.deepEqual(await readFile(path.join(restored, 'working', name)), Buffer.from(source),
      `restored working file ${name} differs from its committed bytes`);
  }
  assert.deepEqual(await recallAt(restored, restoredHead, target), citation, 'restored citation changed');
  assert.equal((await statusAt(restored)).revision, restoredHead, 'reads changed the restored workspace revision');
  return { restoredRevision: restoredHead, source: target.source, sourceRevision: target.sourceRevision, ...citation };
}

// A Nix that cannot reach its store daemon is missing infrastructure, not a
// failed package.
const unreachableStore = /cannot connect to socket|cannot connect to daemon|Connection refused/;

/** Build the package; null when this host's Nix is unavailable. */
async function buildPackage() {
  try {
    // No own deadline: the verification runner times the gate and kills its group.
    return await runCommand('nix', [
      'build', '.#default', '--no-link', '--print-out-paths', '--no-write-lock-file',
    ], { cwd: project });
  } catch (error) {
    if (unreachableStore.test(error.result?.stderr ?? '')) return null;
    throw error;
  }
}

export async function verifyBinaries(cli, desktop) {
  const temporary = await mkdtemp(path.join(os.tmpdir(), 'mneme-installed-package-'));
  try {
    const home = path.join(temporary, 'home');
    const scratch = path.join(temporary, 'scratch');
    const emptyPath = path.join(temporary, 'empty-bin');
    const workspace = path.join(temporary, 'workspace');
    for (const directory of [home, scratch, emptyPath]) await mkdir(directory, { recursive: true });

    const environment = { PATH: emptyPath, HOME: home, TMPDIR: scratch };
    const initialized = await runScrubbed(cli, ['workspace', 'init', workspace], environment, temporary);
    show(initialized);
    const status = await runScrubbed(cli, ['workspace', 'status', workspace], environment, temporary);
    show(status);
    const help = await runScrubbed(desktop, ['--help'], environment, temporary);
    show(help);
    if (!help.stdout.includes('Usage: mneme-desktop')) {
      throw new Error('installed mneme-desktop --help did not print its usage');
    }
    const runJson = async (args) => {
      const result = await runScrubbed(cli, args, environment, temporary);
      show(result);
      return JSON.parse(result.stdout);
    };
    const recallAt = (root, revision, target) => recall(cli, environment, temporary, root, revision, target);
    const citation = await verifyRoundTrip(runJson, recallAt, workspace, temporary, JSON.parse(status.stdout).revision);
    return {
      scrubbedPath: environment.PATH,
      workspaceStatus: status.code,
      desktopHelp: 'passed',
      citation,
      backupRestore: 'passed',
    };
  } finally {
    await rm(temporary, { recursive: true, force: true });
  }
}

async function main() {
  if (!executableInPath('nix')) {
    console.error('unavailable: nix is not on PATH');
    process.exitCode = unavailableExitCode;
    return;
  }
  const build = await buildPackage();
  if (build === null) {
    console.error('unavailable: Nix cannot reach its store daemon');
    process.exitCode = unavailableExitCode;
    return;
  }
  show(build);
  const storePaths = build.stdout
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter((line) => /^\/nix\/store\/[a-z0-9]{32}-/.test(line));
  if (storePaths.length !== 1) {
    throw new Error(`expected one Nix store path, found ${storePaths.length}`);
  }
  const storePath = storePaths[0];
  console.log(JSON.stringify({ gate: 'installed-package', storePath }));
  await assertPackageBinaries(storePath);
  const result = await verifyBinaries(path.join(storePath, 'bin', 'mneme'), path.join(storePath, 'bin', 'mneme-desktop'));
  console.log(JSON.stringify({ gate: 'installed-package', disposition: 'passed', storePath, ...result }));
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main().catch((error) => {
    console.error(`installed-package gate failed: ${error.message}`);
    process.exitCode = 1;
  });
}
