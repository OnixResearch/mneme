// Contract-vector, transport, and live `mnemed` tests for the TypeScript SDK (Node 22+).

import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import crypto from 'node:crypto';
import { accessSync, constants as fsConstants, statSync } from 'node:fs';
import { mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import readline from 'node:readline';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

import {
  CapabilityError,
  CapabilityToken,
  MnemeApiError,
  MnemeAuthError,
  MnemeClient,
  MnemeTransportError,
  PreservesError,
  capabilitiesCommand,
  checkpointRecord,
  decodeDocument,
  decodeDocumentValue,
  encodeDocument,
  episodeRecord,
  explainCommand,
  forgetCommand,
  getSymbolField,
  localRefValue,
  mcpBranchAbortArguments,
  mcpBranchCreateArguments,
  mcpBranchDiffArguments,
  mcpBranchListArguments,
  mcpBranchMergeArguments,
  mcpCompileContextArguments,
  mcpPlaybookCreateArguments,
  mcpPlaybookInspectArguments,
  mcpPlaybookListArguments,
  mcpPlaybookReverifyArguments,
  mcpRecallArguments,
  mcpWatchPollArguments,
  recallCommand,
  recordCommand,
  resumeCommand,
  reviseCommand,
} from '../src/index.mts';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(__dirname, '..', '..', '..');
const VECTORS_PATH = path.join(REPO_ROOT, 'sdks', 'contract-vectors', 'v1', 'vectors.json');

function findBin(name: string): string | null {
  const envPath = process.env[`${name.toUpperCase()}_BIN`];
  if (envPath) {
    try {
      accessSync(envPath, fsConstants.X_OK);
      return envPath;
    } catch {
      // fall through
    }
  }
  const envTarget = process.env['CARGO_TARGET_DIR'];
  if (envTarget) {
    for (const profile of ['debug', 'release']) {
      const candidate = path.join(envTarget, profile, name);
      try {
        accessSync(candidate, fsConstants.X_OK);
        return candidate;
      } catch {
        // continue
      }
    }
  }
  let best: { path: string; mtimeMs: number } | null = null;
  for (const base of [path.join(REPO_ROOT, 'target'), path.join(os.homedir(), '.cargo-target')]) {
    for (const profile of ['debug', 'release']) {
      const candidate = path.join(base, profile, name);
      try {
        accessSync(candidate, fsConstants.X_OK);
        const mtimeMs = statSync(candidate).mtimeMs;
        if (!best || mtimeMs > best.mtimeMs) {
          best = { path: candidate, mtimeMs };
        }
      } catch {
        // continue
      }
    }
  }
  return best ? best.path : null;
}

test('Preserves tagged JSON all-tags vector round-trips losslessly', async () => {
  const { readFile } = await import('node:fs/promises');
  const vectors = JSON.parse(await readFile(VECTORS_PATH, 'utf8')) as Record<string, unknown>;
  const preserves = vectors['preserves'] as {
    allTags: Record<string, unknown>;
    invalidDocuments: { name: string; text: string }[];
  };

  const decoded = decodeDocumentValue(preserves.allTags);
  assert.deepEqual(encodeDocument(decoded), preserves.allTags);

  const negZero = getSymbolField(decoded, 'double-neg-zero');
  assert.deepEqual(negZero, { kind: 'double', bitsHex: '8000000000000000' });
  const big = getSymbolField(decoded, 'int-big');
  assert.deepEqual(big, { kind: 'int', value: 1234567890123456789012345678901234567890n });
  assert.deepEqual(getSymbolField(decoded, 'string'), { kind: 'string', value: 'hello mneme' });
  assert.deepEqual(getSymbolField(decoded, 'symbol'), { kind: 'symbol', value: 'hello mneme' });

  for (const invalid of preserves.invalidDocuments) {
    assert.throws(
      () => decodeDocument(invalid.text),
      PreservesError,
      `expected PreservesError for ${invalid.name}`,
    );
  }
});

test('Command and MCP tool builders match Rust canonical contract vectors exactly', async () => {
  const { readFile } = await import('node:fs/promises');
  const vectors = JSON.parse(await readFile(VECTORS_PATH, 'utf8')) as {
    commands: Record<string, unknown>;
    mcpTools: Record<string, unknown>;
  };

  const scope = 'project:alpha';
  const base = 'aa'.repeat(16);
  const epId = '11'.repeat(16);
  const epRev = '12'.repeat(16);
  const cpId = '21'.repeat(16);
  const cpRev = '22'.repeat(16);
  const assertId = '31'.repeat(16);
  const decId = '41'.repeat(16);
  const decRev = '42'.repeat(16);
  const revRev = '43'.repeat(16);
  const srcId = '51'.repeat(16);
  const at = '2026-01-01T00:00:00Z';
  const fixedNanos = 1_767_225_600_000_000_000n;

  assert.deepEqual(capabilitiesCommand('vec-cap-1'), vectors.commands['capabilities']);
  assert.deepEqual(
    recallCommand({
      requestId: 'vec-recall-1',
      scope,
      query: 'wave 4 sdks',
      at,
      temporal: 'current',
      modes: ['lexical'],
      maxItems: 8,
      maxContextBytes: 4096,
      maxQuoteBytes: 1024,
      maxTimeMs: 500,
    }),
    vectors.commands['recall'],
  );

  const ep = episodeRecord({
    recordId: epId,
    revisionId: epRev,
    scope,
    actor: 'hook:claude-code',
    episodeType: 'verification',
    occurredNanos: fixedNanos,
    summary: 'cargo test passed (42/42)',
  });
  const epRef = localRefValue(epId, 'episode');
  const cp = checkpointRecord({
    recordId: cpId,
    revisionId: cpRev,
    scope,
    goal: 'ship wave 4 sdks',
    state: 'completed',
    recordedNanos: fixedNanos,
    episodes: [epRef],
    verifiedOutcomes: [epRef],
    note: 'all gates green',
  });
  assert.deepEqual(
    recordCommand({
      requestId: 'vec-record-1',
      scope,
      baseRevision: base,
      idempotencyKey: 'vec-idem-record',
      records: [ep, cp],
    }),
    vectors.commands['record'],
  );
  assert.deepEqual(
    explainCommand({
      requestId: 'vec-explain-1',
      scope,
      assertion: assertId,
      maxNodes: 32,
      maxExcerptBytes: 2048,
    }),
    vectors.commands['explain'],
  );
  assert.deepEqual(
    reviseCommand({
      requestId: 'vec-revise-1',
      scope,
      baseRevision: base,
      idempotencyKey: 'vec-idem-revise',
      assertion: assertId,
      action: 'dispute',
      rationale: 'contradicted by benchmark',
      decision: decId,
      decisionRevision: decRev,
      revisedRevision: revRev,
    }),
    vectors.commands['revise'],
  );
  assert.deepEqual(
    resumeCommand({ requestId: 'vec-resume-1', scope, checkpoint: cpId }),
    vectors.commands['resume'],
  );
  assert.deepEqual(
    forgetCommand({
      requestId: 'vec-forget-1',
      scope,
      baseRevision: base,
      idempotencyKey: 'vec-idem-forget',
      selectorKind: 'source',
      target: srcId,
    }),
    vectors.commands['forget'],
  );

  assert.deepEqual(
    mcpRecallArguments({
      requestId: 'vec-mcp-recall-1',
      scope,
      query: 'wave 4 sdks',
      at,
      temporal: 'current',
      modes: ['lexical'],
      maxItems: 8,
      maxContextBytes: 4096,
      maxQuoteBytes: 1024,
      maxTimeMs: 500,
    }),
    vectors.mcpTools['mneme_recall'],
  );
  assert.deepEqual(
    mcpCompileContextArguments({
      requestId: 'vec-mcp-ctx-1',
      scope,
      task: 'verify wave 4 sdks',
      asOf: at,
      tokenBudget: 1024,
      maxBytes: 4096,
    }),
    vectors.mcpTools['mneme_compile_context'],
  );
});

test('Wave 6/7/8 MCP tool builders match Rust MCP schemas exactly', () => {
  assert.deepEqual(
    mcpBranchCreateArguments({
      requestId: 'ts-bc-1',
      scope: 'project:alpha',
      name: 'exp-branch',
      baseRevision: 'aa'.repeat(16),
      actor: 'tester',
      purpose: 'evaluate hypothesis',
    }),
    {
      contract_version: 1,
      request_id: 'ts-bc-1',
      scope: 'project:alpha',
      name: 'exp-branch',
      base_revision: 'aa'.repeat(16),
      actor: 'tester',
      purpose: 'evaluate hypothesis',
    },
  );
  assert.deepEqual(
    mcpBranchListArguments({ requestId: 'ts-bl-1', scope: 'project:alpha', includeClosed: true, limit: 10 }),
    {
      contract_version: 1,
      request_id: 'ts-bl-1',
      scope: 'project:alpha',
      include_closed: true,
      limit: 10,
    },
  );
  assert.deepEqual(
    mcpBranchDiffArguments({ requestId: 'ts-bd-1', scope: 'project:alpha', branch: 'exp-branch', maxEntries: 25 }),
    {
      contract_version: 1,
      request_id: 'ts-bd-1',
      scope: 'project:alpha',
      branch: 'exp-branch',
      max_entries: 25,
    },
  );
  assert.deepEqual(
    mcpBranchMergeArguments({
      requestId: 'ts-bm-1',
      scope: 'project:alpha',
      branch: 'exp-branch',
      actor: 'tester',
      idempotencyKey: 'merge-1',
      resolutions: { c1: 'take-branch' },
    }),
    {
      contract_version: 1,
      request_id: 'ts-bm-1',
      scope: 'project:alpha',
      branch: 'exp-branch',
      actor: 'tester',
      idempotency_key: 'merge-1',
      resolutions: { c1: 'take-branch' },
    },
  );
  assert.deepEqual(
    mcpBranchAbortArguments({
      requestId: 'ts-ba-1',
      scope: 'project:alpha',
      branch: 'exp-branch',
      actor: 'tester',
      reason: 'not needed',
    }),
    {
      contract_version: 1,
      request_id: 'ts-ba-1',
      scope: 'project:alpha',
      branch: 'exp-branch',
      actor: 'tester',
      reason: 'not needed',
    },
  );
  assert.deepEqual(
    mcpPlaybookCreateArguments({
      requestId: 'ts-pc-1',
      scope: 'project:alpha',
      title: 'Deploy checklist',
      steps: ['run unit tests', { instruction: 'check health', verification: 'HTTP 200' }],
      triggerTags: ['deploy.yaml'],
      preconditions: ['tests green'],
      pinDependencies: ['11'.repeat(16)],
      outcomeEvidence: ['22'.repeat(16)],
      actor: 'tester',
      idempotencyKey: 'pb-create-1',
    }),
    {
      contract_version: 1,
      request_id: 'ts-pc-1',
      scope: 'project:alpha',
      title: 'Deploy checklist',
      steps: ['run unit tests', { instruction: 'check health', verification: 'HTTP 200' }],
      trigger_tags: ['deploy.yaml'],
      preconditions: ['tests green'],
      pin_dependencies: ['11'.repeat(16)],
      outcome_evidence: ['22'.repeat(16)],
      actor: 'tester',
      idempotency_key: 'pb-create-1',
    },
  );
  assert.deepEqual(
    mcpPlaybookListArguments({ requestId: 'ts-pl-1', scope: 'project:alpha', includeInactive: true, limit: 20 }),
    {
      contract_version: 1,
      request_id: 'ts-pl-1',
      scope: 'project:alpha',
      include_inactive: true,
      limit: 20,
    },
  );
  assert.deepEqual(
    mcpPlaybookInspectArguments({
      requestId: 'ts-pi-1',
      scope: 'project:alpha',
      playbookId: '33'.repeat(16),
      history: true,
    }),
    {
      contract_version: 1,
      request_id: 'ts-pi-1',
      scope: 'project:alpha',
      playbook_id: '33'.repeat(16),
      history: true,
    },
  );
  assert.deepEqual(
    mcpPlaybookReverifyArguments({
      requestId: 'ts-pr-1',
      scope: 'project:alpha',
      playbookId: '33'.repeat(16),
      pinDependencies: ['11'.repeat(16)],
      outcomeEvidence: ['22'.repeat(16)],
      actor: 'tester',
    }),
    {
      contract_version: 1,
      request_id: 'ts-pr-1',
      scope: 'project:alpha',
      playbook_id: '33'.repeat(16),
      pin_dependencies: ['11'.repeat(16)],
      outcome_evidence: ['22'.repeat(16)],
      actor: 'tester',
    },
  );
  assert.deepEqual(
    mcpWatchPollArguments({
      requestId: 'ts-wp-1',
      scope: 'project:alpha',
      kind: 'entity-touch',
      sinceRevision: 'aa'.repeat(16),
      entityId: 'service',
      maxRows: 50,
      maxFuel: 1000,
      maxDeltaTuples: 10,
    }),
    {
      contract_version: 1,
      request_id: 'ts-wp-1',
      scope: 'project:alpha',
      kind: 'entity-touch',
      since_revision: 'aa'.repeat(16),
      entity_id: 'service',
      max_rows: 50,
      max_fuel: 1000,
      max_delta_tuples: 10,
    },
  );
  assert.deepEqual(
    mcpRecallArguments({
      requestId: 'ts-rec-w6',
      scope: 'project:alpha',
      query: 'deployment notes',
      at: '2026-12-09T00:00:00Z',
      lexicalVersion: 'bm25f-v3',
      languageHint: 'en',
      temporalConstraint: {
        validBetween: ['2026-01-01T00:00:00Z', '2026-12-31T23:59:59Z'],
      },
      relativeTemporalPolicy: 'hard-filter',
      queryBudgetBytes: 4096,
    }),
    {
      contract_version: 1,
      request_id: 'ts-rec-w6',
      scope: 'project:alpha',
      query: 'deployment notes',
      at: '2026-12-09T00:00:00Z',
      lexical_version: 'bm25f-v3',
      language_hint: 'en',
      temporal_constraint: {
        valid_between: ['2026-01-01T00:00:00Z', '2026-12-31T23:59:59Z'],
      },
      relative_temporal_policy: 'hard-filter',
      query_budget_bytes: 4096,
    },
  );
});

test('CapabilityToken encodes/decodes base64url and rejects invalid envelopes', () => {
  const sample = {
    schema: 'mneme.sync-capability.v1',
    links: [
      {
        tokenId: '01'.repeat(16),
        vaultId: 'sdk-vault',
        issuer: 'a'.repeat(64),
        subject: 'b'.repeat(64),
        scope: { mode: 'scopes', scopes: ['project:alpha'] },
        authority: 'read-only',
        issuedAtSecs: 1700000000,
        expiresAtSecs: 1700003600,
        remainingDepth: 1,
        signature: 'c'.repeat(128),
      },
    ],
  };
  const tok = new CapabilityToken(sample);
  const b64 = tok.toBase64Url();
  assert.deepEqual(CapabilityToken.fromBase64Url(b64).raw, sample);
  assert.equal(tok.vaultId, 'sdk-vault');
  assert.equal(tok.authority, 'read-only');
  assert.throws(() => new CapabilityToken({ schema: 'wrong', links: [] }), CapabilityError);
});

test('Unix client enforces strict wall-clock timeout against a stalling socket', async (t) => {
  const tmp = await mkdtemp(path.join(os.tmpdir(), 'mneme-ts-to-'));
  t.after(() => rm(tmp, { recursive: true, force: true }));
  const sockPath = path.join(tmp, 'stall.sock');
  const server = net.createServer((_socket) => {
    // Deliberately stall without writing a reply.
  });
  await new Promise<void>((resolve) => server.listen(sockPath, resolve));
  t.after(() => server.close());

  const client = MnemeClient.unix({ socketPath: sockPath, scope: 'project:alpha', timeoutMs: 120 });
  const start = Date.now();
  await assert.rejects(() => client.status(), MnemeTransportError);
  assert.ok(Date.now() - start < 1000);
});

test('End-to-end TypeScript SDK over Unix socket and HTTP against live mnemed', async (t) => {
  const mnemeBin = findBin('mneme');
  const mnemedBin = findBin('mnemed');
  if (!mnemeBin || !mnemedBin) {
    t.skip('mneme/mnemed binaries not built');
    return;
  }

  const tmp = await mkdtemp(path.join(os.tmpdir(), 'mneme-ts-live-'));
  t.after(() => rm(tmp, { recursive: true, force: true }));

  const wsDir = path.join(tmp, 'ws');
  const initRes = spawnSync(mnemeBin, ['workspace', 'init', wsDir], { encoding: 'utf8' });
  assert.equal(initRes.status, 0, initRes.stderr);

  const sessionPath = path.join(tmp, 'session.json');
  await writeFile(
    sessionPath,
    JSON.stringify({ principal: 'ts-sdk-tester', workspace_root: wsDir, scopes: ['project:alpha'] }),
  );
  const runDir = path.join(tmp, 'run');
  await mkdir(runDir, { mode: 0o700 });
  const sockPath = path.join(runDir, 'mnemed.sock');

  const proc = spawn(
    mnemedBin,
    [
      'serve',
      '--session',
      sessionPath,
      '--socket',
      sockPath,
      '--http',
      '127.0.0.1:0',
      '--http-scope',
      'project:alpha',
    ],
    { stdio: ['ignore', 'pipe', 'pipe'] },
  );
  t.after(() => {
    proc.kill('SIGTERM');
  });

  const rl = readline.createInterface({ input: proc.stdout });
  const readyLine = await new Promise<string>((resolve, reject) => {
    rl.once('line', resolve);
    proc.once('exit', (code) => reject(new Error(`mnemed exited early (${code})`)));
  });
  rl.close();
  const ready = JSON.parse(readyLine) as { ready: boolean; http: string; tokenFile: string };
  assert.equal(ready.ready, true);

  const unixClient = MnemeClient.unix({ socketPath: sockPath, scope: 'project:alpha', timeoutMs: 5000 });
  const httpClient = await MnemeClient.httpFromTokenFile(`http://${ready.http}`, ready.tokenFile, {
    scope: 'project:alpha',
    timeoutMs: 5000,
  });

  assert.equal((await httpClient.health())['status'], 'ok');
  const st = await unixClient.status();
  const baseRev = (st['state'] as Record<string, unknown>)['revision'] as string;
  assert.equal(baseRev.length, 32);

  const tools = new Set((await httpClient.listTools()).map((item) => item['name']));
  assert.ok(tools.has('mneme_recall'));
  assert.ok(tools.has('mneme_compile_context'));
  assert.ok(tools.has('mneme_command'));

  const capResult = await httpClient.capabilities();
  assert.equal(capResult.kind, 'dictionary');

  const nowNanos = BigInt(Date.now()) * 1_000_000n;
  const epId = crypto.randomBytes(16).toString('hex');
  const epRev = crypto.randomBytes(16).toString('hex');
  const cpId = crypto.randomBytes(16).toString('hex');
  const cpRev = crypto.randomBytes(16).toString('hex');

  const ep = episodeRecord({
    recordId: epId,
    revisionId: epRev,
    scope: 'project:alpha',
    actor: 'ts-sdk-tester',
    episodeType: 'outcome',
    occurredNanos: nowNanos,
    summary: 'typescript sdk live verification passed',
  });
  const epRef = localRefValue(epId, 'episode');
  const cp = checkpointRecord({
    recordId: cpId,
    revisionId: cpRev,
    scope: 'project:alpha',
    goal: 'verify typescript sdk',
    state: 'completed',
    recordedNanos: nowNanos,
    workspaceRevision: baseRev,
    episodes: [epRef],
    verifiedOutcomes: [epRef],
    note: 'checkpoint recorded via ts sdk',
  });

  const recOut = await httpClient.record({
    scope: 'project:alpha',
    baseRevision: baseRev,
    idempotencyKey: 'ts-live-record-1',
    records: [ep, cp],
  });
  assert.equal(recOut.kind, 'dictionary');

  const resumed = await unixClient.resume({ scope: 'project:alpha', checkpoint: cpId });
  assert.equal(resumed.kind, 'dictionary');

  const recalled = await unixClient.recall({
    query: 'typescript sdk live verification',
    at: '2026-12-09T00:00:00Z',
    scope: 'project:alpha',
  });
  assert.equal(recalled.kind, 'dictionary');

  const packet = await httpClient.compileContext({
    task: 'typescript sdk live verification',
    scope: 'project:alpha',
    asOf: '2026-12-09T00:00:00Z',
    tokenBudget: 1024,
    maxBytes: 4096,
  });
  assert.equal(packet.format, 'mneme.context-packet');
  assert.equal(packet.scope, 'project:alpha');
  assert.equal(packet.boundary.data_only, true);

  await assert.rejects(
    () => httpClient.compileContext({ task: 'forbidden', scope: 'project:beta', asOf: '2026-12-09T00:00:00Z' }),
    MnemeAuthError,
  );
  await assert.rejects(
    () => httpClient.explain({ scope: 'project:alpha', assertion: '99'.repeat(16) }),
    MnemeApiError,
  );
});

test('Live capability scoping and revocation enforcement from TypeScript SDK', async (t) => {
  const mnemeBin = findBin('mneme');
  const mnemedBin = findBin('mnemed');
  if (!mnemeBin || !mnemedBin) {
    t.skip('mneme/mnemed binaries not built');
    return;
  }

  const tmp = await mkdtemp(path.join(os.tmpdir(), 'mneme-ts-cap-'));
  t.after(() => rm(tmp, { recursive: true, force: true }));

  const wsDir = path.join(tmp, 'ws');
  assert.equal(spawnSync(mnemeBin, ['workspace', 'init', wsDir], { encoding: 'utf8' }).status, 0);

  const idRes = spawnSync(mnemeBin, ['sync', 'identity', wsDir], { encoding: 'utf8' });
  assert.equal(idRes.status, 0, idRes.stderr);
  const rootId = (JSON.parse(idRes.stdout) as { nodeId: string }).nodeId;

  const leasePath = path.join(tmp, 'lease.json');
  const grantRes = spawnSync(
    mnemeBin,
    [
      'sync',
      'cap',
      'grant',
      wsDir,
      '--peer',
      rootId,
      '--scope',
      'project:alpha',
      '--authority',
      'read-only',
      '--ttl-secs',
      '900',
      '--out',
      leasePath,
    ],
    { encoding: 'utf8' },
  );
  assert.equal(grantRes.status, 0, grantRes.stderr);

  const token = await CapabilityToken.fromFile(leasePath);
  const revPath = path.join(wsDir, 'sync', 'revocations.json');
  await mkdir(path.dirname(revPath), { recursive: true });
  await writeFile(revPath, JSON.stringify({ schema: 'mneme.sync-revocations.v1', tombstones: [] }));

  const sessionPath = path.join(tmp, 'session.json');
  await writeFile(
    sessionPath,
    JSON.stringify({ principal: 'ts-cap-tester', workspace_root: wsDir, scopes: ['project:alpha', 'project:beta'] }),
  );
  const runDir = path.join(tmp, 'run');
  await mkdir(runDir, { mode: 0o700 });
  const sockPath = path.join(runDir, 'mnemed.sock');

  const proc = spawn(
    mnemedBin,
    [
      'serve',
      '--session',
      sessionPath,
      '--socket',
      sockPath,
      '--http',
      '127.0.0.1:0',
      '--http-scope',
      'project:alpha',
      '--http-scope',
      'project:beta',
      '--capability-root',
      rootId,
      '--capability-vault',
      token.vaultId,
      '--revocations',
      revPath,
      '--require-capability',
    ],
    { stdio: ['ignore', 'pipe', 'pipe'] },
  );
  t.after(() => {
    proc.kill('SIGTERM');
  });

  const rl = readline.createInterface({ input: proc.stdout });
  const readyLine = await new Promise<string>((resolve, reject) => {
    rl.once('line', resolve);
    proc.once('exit', (code) => reject(new Error(`mnemed exited early (${code})`)));
  });
  rl.close();
  const ready = JSON.parse(readyLine) as { ready: boolean; http: string; tokenFile: string };

  const noCap = await MnemeClient.httpFromTokenFile(`http://${ready.http}`, ready.tokenFile, {
    scope: 'project:alpha',
    timeoutMs: 5000,
  });

  await assert.rejects(
    () => noCap.compileContext({ task: 'missing cap', scope: 'project:alpha', asOf: '2026-12-09T00:00:00Z' }),
    MnemeAuthError,
  );

  const authed = noCap.withCapability(token);
  const pkt = await authed.compileContext({ task: 'allowed', scope: 'project:alpha', asOf: '2026-12-09T00:00:00Z' });
  assert.equal(pkt.scope, 'project:alpha');

  // ReadOnly capability permits read-only branch/playbook/watch tools and refuses write tools
  assert.equal((await authed.branchList({ scope: 'project:alpha' }))['scope'], 'project:alpha');
  assert.equal((await authed.playbookList({ scope: 'project:alpha' }))['scope'], 'project:alpha');
  assert.equal(
    (await authed.watchPoll({ scope: 'project:alpha', kind: 'playbook-invalidation' }))['scope'],
    'project:alpha',
  );
  await assert.rejects(
    () => authed.branchCreate({ scope: 'project:alpha', name: 'denied-branch', purpose: 'read-only cap must fail' }),
    MnemeAuthError,
  );
  await assert.rejects(
    () => authed.playbookCreate({ scope: 'project:alpha', title: 'denied-playbook', steps: ['should fail'] }),
    MnemeAuthError,
  );

  await assert.rejects(
    () => authed.compileContext({ task: 'overscoped', scope: 'project:beta', asOf: '2026-12-09T00:00:00Z' }),
    MnemeAuthError,
  );

  const tamperedDoc = JSON.parse(token.toJson()) as { links: { expiresAtSecs: number }[] };
  tamperedDoc.links[0]!.expiresAtSecs += 60;
  const tampered = new CapabilityToken(tamperedDoc);
  await assert.rejects(
    () => noCap.withCapability(tampered).compileContext({ task: 'tampered', scope: 'project:alpha', asOf: '2026-12-09T00:00:00Z' }),
    MnemeAuthError,
  );

  const revokeRes = spawnSync(
    mnemeBin,
    [
      'sync',
      'cap',
      'revoke',
      wsDir,
      '--token-id',
      token.rootId,
      '--reason',
      'ts-test-revoke',
      '--out',
      revPath,
    ],
    { encoding: 'utf8' },
  );
  assert.equal(revokeRes.status, 0, revokeRes.stderr);

  await assert.rejects(
    () => authed.compileContext({ task: 'revoked', scope: 'project:alpha', asOf: '2026-12-09T00:00:00Z' }),
    MnemeAuthError,
  );
});

test('Wave 6/7/8 branches, playbooks, watches, and planned recall against live mnemed', async (t) => {
  const mnemeBin = findBin('mneme');
  const mnemedBin = findBin('mnemed');
  if (!mnemeBin || !mnemedBin) {
    t.skip('mneme/mnemed binaries not built');
    return;
  }

  const tmp = await mkdtemp(path.join(os.tmpdir(), 'mneme-ts-wave7-'));
  t.after(() => rm(tmp, { recursive: true, force: true }));

  const wsDir = path.join(tmp, 'ws');
  const initRes = spawnSync(mnemeBin, ['workspace', 'init', wsDir], { encoding: 'utf8' });
  assert.equal(initRes.status, 0, initRes.stderr);

  const sessionPath = path.join(tmp, 'session.json');
  await writeFile(
    sessionPath,
    JSON.stringify({ principal: 'ts-wave7-tester', workspace_root: wsDir, scopes: ['project:alpha'] }),
  );
  const runDir = path.join(tmp, 'run');
  await mkdir(runDir, { mode: 0o700 });
  const sockPath = path.join(runDir, 'mnemed.sock');

  const proc = spawn(
    mnemedBin,
    [
      'serve',
      '--session',
      sessionPath,
      '--socket',
      sockPath,
      '--http',
      '127.0.0.1:0',
      '--http-scope',
      'project:alpha',
    ],
    { stdio: ['ignore', 'pipe', 'pipe'] },
  );
  t.after(() => {
    proc.kill('SIGTERM');
  });

  const rl = readline.createInterface({ input: proc.stdout });
  const readyLine = await new Promise<string>((resolve, reject) => {
    rl.once('line', resolve);
    proc.once('exit', (code) => reject(new Error(`mnemed exited early (${code})`)));
  });
  rl.close();
  const ready = JSON.parse(readyLine) as { ready: boolean; http: string; tokenFile: string };
  assert.equal(ready.ready, true);

  const unixClient = MnemeClient.unix({ socketPath: sockPath, scope: 'project:alpha', timeoutMs: 5000 });
  const httpClient = await MnemeClient.httpFromTokenFile(`http://${ready.http}`, ready.tokenFile, {
    scope: 'project:alpha',
    timeoutMs: 5000,
  });

  const tools = new Set((await httpClient.listTools()).map((item) => item['name']));
  for (const expectedTool of [
    'mneme_branch_create',
    'mneme_branch_list',
    'mneme_branch_diff',
    'mneme_branch_merge',
    'mneme_branch_abort',
    'mneme_playbook_create',
    'mneme_playbook_list',
    'mneme_playbook_inspect',
    'mneme_playbook_reverify',
    'mneme_watch_poll',
  ]) {
    assert.ok(tools.has(expectedTool), `missing expected MCP tool ${expectedTool}`);
  }

  // Seed one episode for playbook dependency pinning & Wave 6/7 recall
  const st = await unixClient.status();
  const baseRev = (st['state'] as Record<string, unknown>)['revision'] as string;
  const epId = crypto.randomBytes(16).toString('hex');
  const epRev = crypto.randomBytes(16).toString('hex');
  const ep = episodeRecord({
    recordId: epId,
    revisionId: epRev,
    scope: 'project:alpha',
    actor: 'ts-wave7-tester',
    episodeType: 'verification',
    occurredNanos: 1_767_225_600_000_000_000n,
    summary: 'wave7 typescript bm25f release verification succeeded',
  });
  await httpClient.record({
    scope: 'project:alpha',
    baseRevision: baseRev,
    idempotencyKey: 'ts-wave7-seed-ep',
    records: [ep],
  });

  // 1. CoW Branches: create -> list -> diff -> abort, plus create -> merge
  const createdBranch = await httpClient.branchCreate({
    scope: 'project:alpha',
    name: 'exp-abort',
    purpose: 'test branch lifecycle',
  });
  assert.equal((createdBranch['branch'] as Record<string, unknown>)['name'], 'exp-abort');
  assert.equal((createdBranch['branch'] as Record<string, unknown>)['state'], 'open');

  const listedOpen = await unixClient.branchList({ scope: 'project:alpha' });
  assert.equal(listedOpen['scope'], 'project:alpha');
  const openBranches = listedOpen['branches'] as Record<string, unknown>[];
  assert.ok(openBranches.some((b) => b['name'] === 'exp-abort'));

  const diffed = await httpClient.branchDiff({ scope: 'project:alpha', branch: 'exp-abort' });
  assert.equal((diffed['branch'] as Record<string, unknown>)['name'], 'exp-abort');
  assert.equal(diffed['changedCount'], 0);
  assert.equal(diffed['hasConflicts'], false);
  assert.ok(Array.isArray(diffed['added']));
  assert.ok(Array.isArray(diffed['blastRadius']));

  const aborted = await httpClient.branchAbort({
    scope: 'project:alpha',
    branch: 'exp-abort',
    reason: 'completed test',
  });
  assert.equal(aborted['aborted'], true);
  assert.equal(aborted['name'], 'exp-abort');
  assert.equal(aborted['reason'], 'completed test');

  const listedAfterAbort = await unixClient.branchList({ scope: 'project:alpha', includeClosed: false });
  assert.ok(!(listedAfterAbort['branches'] as Record<string, unknown>[]).some((b) => b['name'] === 'exp-abort'));

  await httpClient.branchCreate({ scope: 'project:alpha', name: 'exp-merge', purpose: 'clean merge check' });
  const merged = await httpClient.branchMerge({
    scope: 'project:alpha',
    branch: 'exp-merge',
    idempotencyKey: 'ts-merge-1',
  });
  assert.equal(merged['status'], 'merged');

  const listedOpenAfterMerge = await unixClient.branchList({ scope: 'project:alpha', includeClosed: false });
  assert.ok(!(listedOpenAfterMerge['branches'] as Record<string, unknown>[]).some((b) => b['name'] === 'exp-merge'));
  const listedWithClosed = await unixClient.branchList({ scope: 'project:alpha', includeClosed: true });
  assert.ok(
    (listedWithClosed['branches'] as Record<string, unknown>[]).some(
      (b) => b['name'] === 'exp-merge' && b['state'] === 'merged',
    ),
  );

  // 2. Procedural Playbooks: create -> list -> inspect -> reverify
  const createdPb = await httpClient.playbookCreate({
    scope: 'project:alpha',
    title: 'Release verification runbook',
    triggerTags: ['scripts/release.sh'],
    preconditions: ['workspace clean'],
    steps: [
      'Run test suite',
      { instruction: 'Check health endpoint', verification: 'HTTP 200 ok' },
    ],
    pinDependencies: [epId],
    outcomeEvidence: [epId],
  });
  const pbObj = createdPb['playbook'] as Record<string, unknown>;
  const pbId = pbObj['playbookId'] as string;
  assert.equal(pbObj['version'], 1);
  assert.equal((pbObj['eligibility'] as Record<string, unknown>)['status'], 'active');

  const pbList = await unixClient.playbookList({ scope: 'project:alpha' });
  assert.equal(pbList['scope'], 'project:alpha');
  assert.ok((pbList['playbooks'] as Record<string, unknown>[]).some((p) => p['playbookId'] === pbId));

  const pbInspected = await httpClient.playbookInspect({ scope: 'project:alpha', playbookId: pbId, history: true });
  assert.equal((pbInspected['playbook'] as Record<string, unknown>)['playbookId'], pbId);
  assert.equal(pbInspected['historyCount'], 1);

  const pbReverified = await httpClient.playbookReverify({
    scope: 'project:alpha',
    playbookId: pbId,
    pinDependencies: [epId],
    outcomeEvidence: [epId],
  });
  assert.equal(pbReverified['previousVersion'], 1);
  assert.equal((pbReverified['playbook'] as Record<string, unknown>)['version'], 2);

  const pbInspectedV2 = await unixClient.playbookInspect({ scope: 'project:alpha', playbookId: pbId, history: true });
  assert.equal(pbInspectedV2['historyCount'], 2);

  // 3. Prospective Memory Watches: playbook-invalidation & entity-touch
  const watchPb = await httpClient.watchPoll({ scope: 'project:alpha', kind: 'playbook-invalidation' });
  assert.equal(watchPb['scope'], 'project:alpha');
  assert.equal(watchPb['kind'], 'playbook-invalidation');
  const cursorRev = watchPb['cursorRevision'] as string;
  assert.equal(cursorRev.length, 32);
  assert.ok(Array.isArray(watchPb['notifications']));

  const watchEt = await unixClient.watchPoll({
    scope: 'project:alpha',
    kind: 'entity-touch',
    sinceRevision: cursorRev,
  });
  assert.equal(watchEt['kind'], 'entity-touch');
  assert.equal(watchEt['sinceRevision'], cursorRev);
  assert.equal((watchEt['cursorRevision'] as string).length, 32);
  assert.ok(Array.isArray(watchEt['notifications']));

  // 4. Wave 6/7 Recall with lexicalVersion='bm25f-v3' and temporalConstraint
  const planned = await unixClient.recall({
    query: 'wave7 typescript bm25f release verification',
    at: '2026-12-09T00:00:00Z',
    scope: 'project:alpha',
    lexicalVersion: 'bm25f-v3',
    languageHint: 'en',
    temporalConstraint: {
      validBetween: ['2025-01-01T00:00:00Z', '2027-01-01T00:00:00Z'],
    },
    relativeTemporalPolicy: 'soft-proximity',
    queryBudgetBytes: 4096,
  });
  assert.equal(planned.kind, 'dictionary');
  const data = getSymbolField(planned, 'data');
  assert.ok(data && data.kind === 'dictionary');
  assert.deepEqual(getSymbolField(data, 'lexical-version'), { kind: 'string', value: 'bm25f-v3' });
  assert.deepEqual(getSymbolField(data, 'language-hint'), { kind: 'string', value: 'en' });
  assert.equal(getSymbolField(data, 'query-budget')?.kind, 'dictionary');
  assert.equal(getSymbolField(data, 'temporal-plan')?.kind, 'dictionary');
});

test('TypeScript SDK refuses non-loopback HTTP URLs and excessively nested JSON', () => {
  assert.throws(
    () => MnemeClient.http({ url: 'http://example.com:8080', bearerToken: 'tok' }),
    /loopback/,
  );
  assert.throws(
    () => MnemeClient.http({ url: 'http://10.0.0.5:8080', bearerToken: 'tok' }),
    /loopback/,
  );
  assert.doesNotThrow(() =>
    MnemeClient.http({ url: 'http://127.0.0.1:8080', bearerToken: 'tok' }),
  );
  assert.doesNotThrow(() =>
    MnemeClient.http({ url: 'http://[::1]:8080', bearerToken: 'tok' }),
  );
  const deep = '['.repeat(140) + ']'.repeat(140);
  assert.throws(() => decodeDocument(deep), PreservesError);
});
