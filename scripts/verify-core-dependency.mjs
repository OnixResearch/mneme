#!/usr/bin/env node
// Verify the exact public engine revision consumed across all five pin files
// (Cargo.toml, Cargo.lock, crates/mneme-android/Cargo.lock, flake.nix, flake.lock),
// then run either its source-bound flake checks or its proof gate outside a Nix sandbox.
import { chmod, cp, lstat, mkdtemp, readFile, readdir, rm } from 'node:fs/promises';
import { spawnSync } from 'node:child_process';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
export const CORE_REPO_URL = 'https://github.com/OnixResearch/mneme-core.git';
export const CORE_CRATES = [
  'mneme-kernel', 'mneme-core', 'mneme-store', 'mneme-memory', 'mneme-consolidation',
  'mneme-prolog', 'mneme-retention', 'mneme-doc', 'mneme-datalog', 'mneme-recall', 'mneme-api',
  'mneme-sync',
];
export const ANDROID_CORE_CRATES = [
  'mneme-kernel', 'mneme-core', 'mneme-store', 'mneme-memory', 'mneme-consolidation',
  'mneme-retention', 'mneme-doc', 'mneme-datalog', 'mneme-recall',
];

function fail(message) {
  throw new Error(`core dependency verification failed: ${message}`);
}

function workspaceDependencies(manifest) {
  const dependencies = new Map();
  let section = '';
  for (const line of manifest.split(/\r?\n/)) {
    const heading = /^\s*\[([^\]]+)\]\s*$/.exec(line);
    if (heading) {
      section = heading[1];
      continue;
    }
    if (section !== 'workspace.dependencies') continue;
    const entry = /^\s*([A-Za-z0-9_-]+)\s*=\s*\{([^}]*)\}\s*$/.exec(line);
    if (!entry) continue;
    const fields = new Map([...entry[2].matchAll(/([A-Za-z0-9_-]+)\s*=\s*"([^"]*)"/g)]
      .map((match) => [match[1], match[2]]));
    dependencies.set(entry[1], fields);
  }
  return dependencies;
}

function lockPackages(lockfile) {
  return lockfile.split(/^\[\[package\]\]\s*$/m).slice(1).map((block) => {
    const name = /^name\s*=\s*"([^"]+)"\s*$/m.exec(block)?.[1];
    const version = /^version\s*=\s*"([^"]+)"\s*$/m.exec(block)?.[1];
    const source = /^source\s*=\s*"([^"]+)"\s*$/m.exec(block)?.[1];
    return { name, version, source };
  });
}

function validateFlakeNix(flakeNix, revision) {
  if (typeof flakeNix !== 'string' || !flakeNix.trim()) {
    fail('flake.nix is missing or empty');
  }
  const expectedFlakeUrl = `git+${CORE_REPO_URL}?rev=${revision}`;
  const mnemeCoreBlock = /\bmnemeCore\s*=\s*\{([\s\S]*?)\};/m.exec(flakeNix);
  const actualFlakeUrl = mnemeCoreBlock
    ? /\burl\s*=\s*"([^"]+)"\s*;/m.exec(mnemeCoreBlock[1])?.[1]
    : null;
  if (actualFlakeUrl !== expectedFlakeUrl) {
    fail(`flake.nix mnemeCore.url must be "${expectedFlakeUrl}" (found ${JSON.stringify(actualFlakeUrl)})`);
  }
  const expectedCargoSource = `git+${CORE_REPO_URL}?rev=\${mnemeCore.rev}#\${mnemeCore.rev}`;
  const actualCargoSource = /\bcoreCargoSource\s*=\s*"([^"]+)"\s*;/m.exec(flakeNix)?.[1] ?? null;
  if (actualCargoSource !== expectedCargoSource) {
    fail(`flake.nix coreCargoSource must be "${expectedCargoSource}" (found ${JSON.stringify(actualCargoSource)})`);
  }
}

/** Validate that all 5 core pin files share one immutable Git revision and HTTPS URL. */
export function pinnedCoreRevision({ cargoManifest, cargoLock, androidCargoLock, flakeNix, flakeLock }) {
  const rootNode = flakeLock.nodes?.[flakeLock.root ?? 'root'];
  const inputNodeName = rootNode?.inputs?.mnemeCore;
  const inputNode = typeof inputNodeName === 'string' ? flakeLock.nodes?.[inputNodeName] : null;
  const locked = inputNode?.locked;
  const original = inputNode?.original;
  const revision = locked?.rev;
  if (locked?.type !== 'git' || locked.url !== CORE_REPO_URL
    || original?.type !== 'git' || original.url !== CORE_REPO_URL || original.rev !== revision
    || typeof revision !== 'string' || !/^[a-f0-9]{40}$/.test(revision)
    || typeof locked.narHash !== 'string' || !/^sha256-[A-Za-z0-9+/]{43}=$/.test(locked.narHash)) {
    fail(`flake.lock must pin the mnemeCore input to ${CORE_REPO_URL} with a full revision and NAR hash`);
  }

  validateFlakeNix(flakeNix, revision);

  const dependencies = workspaceDependencies(cargoManifest);
  for (const crate of CORE_CRATES) {
    const fields = dependencies.get(crate);
    if (!fields || fields.get('git') !== CORE_REPO_URL || fields.get('rev') !== revision || fields.has('path')) {
      fail(`Cargo.toml workspace dependency ${crate} must use ${CORE_REPO_URL} at ${revision}`);
    }
  }

  const expectedSource = `git+${CORE_REPO_URL}?rev=${revision}#${revision}`;
  const packages = lockPackages(cargoLock);
  for (const crate of CORE_CRATES) {
    const matches = packages.filter((packageRecord) => packageRecord.name === crate);
    if (matches.length !== 1 || matches[0].source !== expectedSource) {
      fail(`Cargo.lock must contain exactly one ${crate} package from ${expectedSource}`);
    }
  }

  if (typeof androidCargoLock !== 'string' || !androidCargoLock.trim()) {
    fail('crates/mneme-android/Cargo.lock is missing or empty');
  }
  const androidPackages = lockPackages(androidCargoLock);
  for (const crate of ANDROID_CORE_CRATES) {
    const matches = androidPackages.filter((packageRecord) => packageRecord.name === crate);
    if (matches.length !== 1 || matches[0].source !== expectedSource) {
      fail(`crates/mneme-android/Cargo.lock must contain exactly one ${crate} package from ${expectedSource}`);
    }
  }
  for (const crate of CORE_CRATES) {
    const matches = androidPackages.filter((packageRecord) => packageRecord.name === crate);
    if (matches.length > 0 && (matches.length !== 1 || matches[0].source !== expectedSource)) {
      fail(`crates/mneme-android/Cargo.lock has drifted ${crate} package (expected ${expectedSource})`);
    }
  }

  return { revision, narHash: locked.narHash, source: expectedSource };
}

function run(label, command, args, cwd = root) {
  const result = spawnSync(command, args, {
    cwd,
    encoding: 'utf8',
    maxBuffer: 256 * 1024 * 1024,
  });
  if (result.error) fail(`${label}: cannot run ${command}: ${result.error.message}`);
  if (result.status !== 0) {
    const tail = `${result.stdout}\n${result.stderr}`.trim().split('\n').slice(-50).join('\n');
    fail(`${label}: exit ${result.status ?? result.signal}\n${tail}`);
  }
  process.stderr.write(result.stderr);
  return result.stdout;
}

export async function readPin(repoRoot = root) {
  const [cargoManifest, cargoLock, androidCargoLock, flakeNix, flakeLockText] = await Promise.all([
    readFile(path.join(repoRoot, 'Cargo.toml'), 'utf8'),
    readFile(path.join(repoRoot, 'Cargo.lock'), 'utf8'),
    readFile(path.join(repoRoot, 'crates/mneme-android/Cargo.lock'), 'utf8'),
    readFile(path.join(repoRoot, 'flake.nix'), 'utf8'),
    readFile(path.join(repoRoot, 'flake.lock'), 'utf8'),
  ]);
  let flakeLock;
  try { flakeLock = JSON.parse(flakeLockText); }
  catch (error) { fail(`cannot parse flake.lock: ${error.message}`); }
  return pinnedCoreRevision({ cargoManifest, cargoLock, androidCargoLock, flakeNix, flakeLock });
}

async function resolveCoreSource(expectedNarHash) {
  const output = run('resolve locked Nix source', 'nix', [
    'eval', '--raw', '--no-write-lock-file', '.#lib.mnemeCoreSource',
  ]).trim();
  if (!path.isAbsolute(output)) fail(`Nix returned a non-absolute engine source path: ${JSON.stringify(output)}`);
  const metadata = await lstat(output).catch((error) => fail(`locked engine source is unavailable: ${error.message}`));
  if (!metadata.isDirectory()) fail(`locked engine source is not a directory: ${output}`);
  const actualNarHash = run('hash locked Nix source', 'nix', ['hash', 'path', '--sri', output]).trim();
  if (actualNarHash !== expectedNarHash) {
    fail(`Nix engine source hash ${actualNarHash} differs from flake.lock ${expectedNarHash}`);
  }
  return output;
}

async function makeWritable(directory) {
  await chmod(directory, 0o700);
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    const absolute = path.join(directory, entry.name);
    if (entry.isDirectory()) {
      await makeWritable(absolute);
    } else if (entry.isFile()) {
      const metadata = await lstat(absolute);
      await chmod(absolute, metadata.mode | 0o200);
    }
  }
}

function localProofCheckout(revision) {
  // Optional writable checkout for a cached .lake tree. The default remains
  // the locked Nix source below, so this is never a sibling-repository input.
  const configured = process.env.MNEME_CORE_PROOF_CHECKOUT;
  if (!configured) return null;
  const checkout = path.resolve(root, configured);
  const head = run('check optional proof checkout revision', 'git', ['-C', checkout, 'rev-parse', 'HEAD']).trim();
  if (head !== revision) fail(`MNEME_CORE_PROOF_CHECKOUT is at ${head}, expected ${revision}`);
  const status = spawnSync('git', ['-C', checkout, 'status', '--porcelain', '--untracked-files=all'], {
    encoding: 'utf8',
    maxBuffer: 16 * 1024 * 1024,
  });
  if (status.error || status.status !== 0) fail('cannot inspect MNEME_CORE_PROOF_CHECKOUT');
  if (status.stdout.trim()) fail('MNEME_CORE_PROOF_CHECKOUT has tracked or untracked changes');
  return checkout;
}

async function proofCheckout(source, revision) {
  const local = localProofCheckout(revision);
  if (local) return { directory: local, cleanup: async () => {} };

  const temporaryRoot = await mkdtemp(path.join(os.tmpdir(), 'mneme-core-locked-proof-'));
  const directory = path.join(temporaryRoot, 'source');
  try {
    await cp(source, directory, { recursive: true, errorOnExist: true });
    await makeWritable(directory);
  } catch (error) {
    await rm(temporaryRoot, { recursive: true, force: true });
    fail(`cannot prepare a writable copy of the locked engine source: ${error.message}`);
  }
  return { directory, cleanup: () => rm(temporaryRoot, { recursive: true, force: true }) };
}

async function main(mode) {
  if (!['verify', 'checks', 'proofs'].includes(mode)) {
    fail('usage: node scripts/verify-core-dependency.mjs <verify|checks|proofs>');
  }
  const pin = await readPin();
  if (mode === 'verify') {
    console.log(`Core dependency pins verified across all 5 files: ${pin.revision} (${pin.source})`);
    return;
  }
  const source = await resolveCoreSource(pin.narHash);
  if (mode === 'checks') {
    process.stdout.write(run(`pinned engine flake checks at ${pin.revision}`, 'nix', [
      'flake', 'check', '--no-write-lock-file', source,
    ]));
    return;
  }

  const checkout = await proofCheckout(source, pin.revision);
  try {
    process.stdout.write(run(`pinned engine kernel proofs at ${pin.revision}`, 'nix', [
      'develop', '--no-write-lock-file', checkout.directory, '-c', 'just', 'proofs',
    ], checkout.directory));
  } finally {
    await checkout.cleanup();
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv[2]).catch((error) => {
    console.error(error.message);
    process.exitCode = 1;
  });
}
