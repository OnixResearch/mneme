#!/usr/bin/env node
// Synchronize Mneme's local dogfood vault (`.runtime/dogfood-vault`) using zero
// external dependencies (Node 22+ stdlib only):
//   1. Initialize `.runtime/dogfood-vault` if absent (`mneme workspace init`).
//   2. Check `docs/architecture.mneme` strictly zero-write.
//   3. Run incremental `mneme code index` for `OnixResearch/mneme`.
//   4. Capture and ingest `cargo-octet guard` + `cargo-octet seams` verdicts if
//      `cargo-octet` is available (`OCTET_BIN` or on `PATH`).
//   5. Idempotently seed 4 core operational playbooks into `project:mneme-ops`.
//   6. Print `mneme explore platonic` highlights for `project:mneme`.

import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const VAULT_DIR = process.env.MNEME_DOGFOOD_VAULT
  ? path.resolve(ROOT, process.env.MNEME_DOGFOOD_VAULT)
  : path.join(ROOT, '.runtime', 'dogfood-vault');
const CODE_SCOPE = 'project:mneme';
const OPS_SCOPE = 'project:mneme-ops';
const REPO_NAME = 'OnixResearch/mneme';
const MAX_BUFFER = 64 * 1024 * 1024;

const OPS_PLAYBOOKS = [
  {
    idempotencyKey: 'dogfood-playbook-pin-core-v1',
    title: 'pin-core: Atomically advance OnixResearch/mneme-core pin',
    triggerTags: ['file:Cargo.toml', 'file:flake.nix', 'predicate:engine_pin'],
    preconditions: [
      'Target OnixResearch/mneme-core commit is pushed to origin/main and verified green',
    ],
    steps: [
      'Run `just pin-core <rev>` to atomically update Cargo.toml, Cargo.lock, crates/mneme-android/Cargo.lock, flake.nix, flake.lock, and the traceability receipt',
      'Update the engine_pin contract in docs/architecture.mneme and verify with `just check-arch`',
      'Run `just verify-core-pin && just check && just test-fast` before merging',
    ],
  },
  {
    idempotencyKey: 'dogfood-playbook-headless-ci-v1',
    title: 'headless-ci: Run deterministic headless CI and planning gates',
    triggerTags: ['file:justfile', 'file:docs/architecture.mneme', 'predicate:crate_layer'],
    preconditions: [
      'Running in `nix develop` with CARGO_TARGET_DIR and CARGO_PROFILE_DEV_DEBUG=line-tables-only exported',
    ],
    steps: [
      'Run `node scripts/check-planning.mjs` to validate OpenSpec, docs, status sync, repo policy, and stdlib tooling tests',
      'Run `just check-arch` to verify `docs/architecture.mneme` strictly with zero vault writes',
      'Run `cargo fmt --check`, `cargo clippy --locked --workspace --all-targets -- -D warnings`, and `just test-fast`',
    ],
  },
  {
    idempotencyKey: 'dogfood-playbook-octet-ratchet-v1',
    title: 'octet-ratchet: Enforce zero bug-class suppressions and Tier-0 guard hygiene',
    triggerTags: [
      'file:dylint.toml',
      'file:scripts/suppression-ceilings.json',
      'predicate:octet_pin',
    ],
    preconditions: [
      'scripts/suppression-ceilings.json stays empty ({}) and production Rust files remain within scripts/loc-ceilings.json',
    ],
    steps: [
      'Run `just guard` (`cargo-octet guard --changed-only --fail-on-errors`) on all touched Rust files',
      'Run `just seams` to inspect structural clone seams in changed Rust files',
      'Run `node scripts/check-repo-policy.mjs` to confirm zero bug-class suppressions and LoC ceiling compliance',
    ],
  },
  {
    idempotencyKey: 'dogfood-playbook-sdk-contracts-v1',
    title: 'sdk-contracts: Verify Python and TypeScript zero-dependency SDK contracts',
    triggerTags: ['file:sdks/python', 'file:sdks/typescript', 'predicate:npm_policy'],
    preconditions: [
      'Zero npm manifests or JavaScript package dependencies exist anywhere in the repository',
    ],
    steps: [
      'Build fresh `mneme` and `mnemed` binaries via `cargo build --locked -p mneme-cli --bin mneme --bin mnemed`',
      'Run `just test-sdks` to execute the Python unittest and Node `--test` SDK contract suites',
      'Run `node scripts/check-repo-policy.mjs` to confirm language-boundary and zero-npm invariants',
    ],
  },
];

function isExecutable(filePath) {
  try {
    fs.accessSync(filePath, fs.constants.X_OK);
    return fs.statSync(filePath).isFile();
  } catch {
    return false;
  }
}

function findOnPath(commandName) {
  const pathEnv = process.env.PATH ?? '';
  for (const dir of pathEnv.split(path.delimiter)) {
    if (!dir) continue;
    const candidate = path.join(dir, commandName);
    if (isExecutable(candidate)) return candidate;
  }
  return null;
}

function resolveExecutable(explicitEnv, fallbackName) {
  const explicit = process.env[explicitEnv]?.trim();
  if (explicit) {
    if (isExecutable(explicit)) return explicit;
    const onPath = findOnPath(explicit);
    if (onPath) return onPath;
    throw new Error(`${explicitEnv} is set to '${explicit}', which is not executable`);
  }
  return findOnPath(fallbackName);
}

function resolveMnemeCommand() {
  const explicit = process.env.MNEME_BIN?.trim();
  if (explicit) {
    const resolved = isExecutable(explicit) ? explicit : findOnPath(explicit);
    if (!resolved) {
      throw new Error(`MNEME_BIN is set to '${explicit}', which is not executable`);
    }
    return { cmd: resolved, prefixArgs: [] };
  }

  const targetDir = process.env.CARGO_TARGET_DIR
    ? path.resolve(ROOT, process.env.CARGO_TARGET_DIR)
    : path.join(ROOT, 'target');
  const candidates = [
    path.join(targetDir, 'debug', 'mneme'),
    path.join(ROOT, 'target', 'debug', 'mneme'),
  ];
  for (const candidate of candidates) {
    if (isExecutable(candidate)) {
      return { cmd: candidate, prefixArgs: [] };
    }
  }

  console.log('[dogfood] Building `mneme` binary once for dogfood sync...');
  const build = spawnSync('cargo', ['build', '--locked', '-p', 'mneme-cli', '--bin', 'mneme'], {
    cwd: ROOT,
    stdio: 'inherit',
  });
  if (build.status === 0) {
    for (const candidate of candidates) {
      if (isExecutable(candidate)) {
        return { cmd: candidate, prefixArgs: [] };
      }
    }
  }
  return { cmd: 'cargo', prefixArgs: ['run', '--locked', '-q', '-p', 'mneme-cli', '--'] };
}

function runCommand(cmd, args, options = {}) {
  const result = spawnSync(cmd, args, {
    cwd: ROOT,
    encoding: 'utf8',
    maxBuffer: MAX_BUFFER,
    input: options.input,
    stdio: options.inherit ? 'inherit' : ['pipe', 'pipe', 'pipe'],
  });
  if (result.error) {
    throw new Error(`failed to execute ${cmd}: ${result.error.message}`);
  }
  if (!options.allowNonZero && result.status !== 0) {
    const stderr = (result.stderr ?? '').trim();
    const stdout = (result.stdout ?? '').trim();
    const detail = stderr || stdout || `exit code ${result.status}`;
    throw new Error(`${cmd} ${args.join(' ')} failed (${result.status}): ${detail}`);
  }
  return result;
}

function runMneme(mneme, args, options = {}) {
  return runCommand(mneme.cmd, [...mneme.prefixArgs, ...args], options);
}

function gitHeadRevision() {
  const res = runCommand('git', ['rev-parse', 'HEAD']);
  return res.stdout.trim();
}

function ensureVaultInitialized(mneme) {
  if (fs.existsSync(path.join(VAULT_DIR, 'ledger.sqlite3'))) {
    console.log(`[dogfood] Using existing vault at ${path.relative(ROOT, VAULT_DIR)}`);
    return;
  }
  fs.mkdirSync(path.dirname(VAULT_DIR), { recursive: true });
  console.log(`[dogfood] Initializing vault at ${path.relative(ROOT, VAULT_DIR)}...`);
  runMneme(mneme, ['workspace', 'init', VAULT_DIR]);
}

function checkArchitecture(mneme) {
  console.log('[dogfood] Checking docs/architecture.mneme (--strict --json)...');
  const res = runMneme(mneme, ['check', 'docs/architecture.mneme', '--strict', '--json']);
  const report = JSON.parse(res.stdout);
  if (!report.consistent) {
    throw new Error(`docs/architecture.mneme is inconsistent: ${res.stdout}`);
  }
  console.log(
    `[dogfood] architecture.mneme ok (scope=${report.scope}, statements=${report.statements}, assertions=${report.assertions}, fluents=${report.inertial_fluents}, rules=${report.rules})`,
  );
}

function indexRepository(mneme) {
  console.log(`[dogfood] Running incremental code index into ${CODE_SCOPE}...`);
  const res = runMneme(mneme, [
    'code',
    'index',
    VAULT_DIR,
    '.',
    '--scope',
    CODE_SCOPE,
    '--repo',
    REPO_NAME,
  ]);
  const summary = res.stdout.trim();
  if (summary) console.log(summary);
}

function ingestOctetOracles(mneme, headRev) {
  const octetBin = resolveExecutable('OCTET_BIN', 'cargo-octet');
  if (!octetBin) {
    console.log(
      '[dogfood] cargo-octet not found on PATH (and OCTET_BIN not set); skipping oracle ingestion.',
    );
    return;
  }

  console.log(`[dogfood] Capturing cargo-octet guard JSON via ${octetBin}...`);
  const guardRun = runCommand(octetBin, ['guard', 'crates', '--output-format', 'json']);
  const guardIngest = runMneme(
    mneme,
    [
      'code',
      'ingest-oracle',
      VAULT_DIR,
      '-',
      '--kind',
      'auto',
      '--scope',
      CODE_SCOPE,
      '--repo',
      REPO_NAME,
      '--git-rev',
      headRev,
      '--idempotency-key',
      `dogfood-octet-guard-${headRev}`,
    ],
    { input: guardRun.stdout },
  );
  if (guardIngest.stdout.trim()) console.log(guardIngest.stdout.trim());

  console.log('[dogfood] Capturing cargo-octet seams JSON for crates/mneme-notes/src...');
  const seamsRun = runCommand(octetBin, [
    'seams',
    'crates/mneme-notes/src',
    '--output-format',
    'json',
  ]);
  const seamsIngest = runMneme(
    mneme,
    [
      'code',
      'ingest-oracle',
      VAULT_DIR,
      '-',
      '--kind',
      'auto',
      '--scope',
      CODE_SCOPE,
      '--repo',
      REPO_NAME,
      '--git-rev',
      headRev,
      '--idempotency-key',
      `dogfood-octet-seams-${headRev}`,
    ],
    { input: seamsRun.stdout },
  );
  if (seamsIngest.stdout.trim()) console.log(seamsIngest.stdout.trim());
}

function seedOperationalPlaybooks(mneme) {
  console.log(`[dogfood] Seeding ${OPS_PLAYBOOKS.length} operational playbooks into ${OPS_SCOPE}...`);
  for (const pb of OPS_PLAYBOOKS) {
    const args = [
      'playbook',
      'create',
      '--workspace',
      VAULT_DIR,
      '--scope',
      OPS_SCOPE,
      '--title',
      pb.title,
      '--actor',
      'dogfood-sync',
      '--idempotency-key',
      pb.idempotencyKey,
      '--json',
    ];
    for (const tag of pb.triggerTags) {
      args.push('--trigger-tag', tag);
    }
    for (const pre of pb.preconditions) {
      args.push('--precondition', pre);
    }
    for (const step of pb.steps) {
      args.push('--step', step);
    }
    const res = runMneme(mneme, args);
    const out = JSON.parse(res.stdout);
    console.log(
      `[dogfood] playbook ${pb.idempotencyKey}: id=${out.playbook.playbookId} status=${out.playbook.eligibility.status}`,
    );
  }
}

function printPlatonicReport(mneme) {
  console.log(`[dogfood] Exploring platonic forms in ${CODE_SCOPE} (limit 5)...`);
  runMneme(
    mneme,
    ['explore', 'platonic', VAULT_DIR, '--scope', CODE_SCOPE, '--limit', '5'],
    { inherit: true },
  );
}

function main() {
  const mneme = resolveMnemeCommand();
  const headRev = gitHeadRevision();
  ensureVaultInitialized(mneme);
  checkArchitecture(mneme);
  indexRepository(mneme);
  ingestOctetOracles(mneme, headRev);
  seedOperationalPlaybooks(mneme);
  printPlatonicReport(mneme);
}

try {
  main();
} catch (error) {
  console.error(`[dogfood] ERROR: ${error.message}`);
  process.exit(1);
}
