#!/usr/bin/env node
// Atomically pin OnixResearch/mneme-core to one exact commit revision across all 5 pin files
// plus the content-bound kernel traceability pilot receipt:
//   1. Cargo.toml (all 12 workspace engine crates)
//   2. Cargo.lock
//   3. crates/mneme-android/Cargo.lock
//   4. flake.nix (mnemeCore.url and coreCargoSource)
//   5. flake.lock (mnemeCore input)
//   6. .cairn/traceability/pilot-receipt.json (regenerated when pilot manifest exists)
import { spawnSync } from 'node:child_process';
import { access, readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  CORE_CRATES,
  CORE_REPO_URL,
  readPin,
} from './verify-core-dependency.mjs';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const PIN_FILES = [
  'Cargo.toml',
  'Cargo.lock',
  'crates/mneme-android/Cargo.lock',
  'flake.nix',
  'flake.lock',
];
const TRACEABILITY_MANIFEST_REL = '.cairn/traceability/pilot-manifest.json';
const TRACEABILITY_RECEIPT_REL = '.cairn/traceability/pilot-receipt.json';
const TRACEABILITY_SCRIPT_REL = 'scripts/verify-traceability-pilot.mjs';
const ARCHITECTURE_CONTRACT_REL = 'docs/architecture.mneme';

function run(label, command, args, cwd = root) {
  const result = spawnSync(command, args, {
    cwd,
    encoding: 'utf8',
    maxBuffer: 256 * 1024 * 1024,
  });
  if (result.error) {
    throw new Error(`${label}: failed to execute ${command}: ${result.error.message}`);
  }
  if (result.status !== 0) {
    const output = `${result.stdout}\n${result.stderr}`.trim();
    throw new Error(`${label}: exit ${result.status ?? result.signal}\n${output}`);
  }
  return result.stdout;
}

function resolveFullRevision(input) {
  if (!input || typeof input !== 'string') {
    throw new Error('Usage: node scripts/pin-core.mjs <40-char-sha | ref>');
  }
  const trimmed = input.trim();
  if (/^[0-9a-f]{40}$/.test(trimmed)) return trimmed;
  if (/^[0-9a-f]{7,39}$/i.test(trimmed)) {
    throw new Error(
      `Expected a full 40-character lowercase commit SHA (got short SHA ${JSON.stringify(trimmed)}); `
      + `resolve with \`git rev-parse ${trimmed}\` in mneme-core first.`,
    );
  }
  // Allow symbolic refs such as `main` by resolving against upstream HTTPS.
  const out = run(`resolve ${trimmed} from ${CORE_REPO_URL}`, 'git', [
    'ls-remote', CORE_REPO_URL, trimmed, `refs/heads/${trimmed}`, `refs/tags/${trimmed}`,
  ]).trim();
  const firstSha = out.split(/\r?\n/)[0]?.split(/\s+/)[0] ?? '';
  if (!/^[0-9a-f]{40}$/.test(firstSha)) {
    throw new Error(`Could not resolve ${JSON.stringify(trimmed)} from ${CORE_REPO_URL}`);
  }
  return firstSha;
}

function updateCargoManifest(text, revision) {
  let updated = text;
  for (const crate of CORE_CRATES) {
    const pattern = new RegExp(
      `^(${crate}\\s*=\\s*\\{\\s*git\\s*=\\s*)"[^"]+"(,\\s*rev\\s*=\\s*)"[^"]+"(\\s*\\})\\s*$`,
      'm',
    );
    if (!pattern.test(updated)) {
      throw new Error(`Cargo.toml is missing git/rev workspace dependency entry for ${crate}`);
    }
    updated = updated.replace(pattern, `$1"${CORE_REPO_URL}"$2"${revision}"$3`);
  }
  return updated;
}

function updateFlakeNix(text, revision) {
  let updated = text;
  const mnemeCoreUrlPattern = /(\bmnemeCore\s*=\s*\{[\s\S]*?\burl\s*=\s*)"[^"]+"(\s*;)/m;
  if (!mnemeCoreUrlPattern.test(updated)) {
    throw new Error('flake.nix is missing inputs.mnemeCore.url');
  }
  updated = updated.replace(mnemeCoreUrlPattern, `$1"git+${CORE_REPO_URL}?rev=${revision}"$2`);

  const coreCargoSourcePattern = /(\bcoreCargoSource\s*=\s*)"[^"]+"(\s*;)/m;
  if (!coreCargoSourcePattern.test(updated)) {
    throw new Error('flake.nix is missing coreCargoSource');
  }
  updated = updated.replace(
    coreCargoSourcePattern,
    `$1"git+${CORE_REPO_URL}?rev=\${mnemeCore.rev}#\${mnemeCore.rev}"$2`,
  );
  return updated;
}

async function exists(relPath) {
  try {
    await access(path.join(root, relPath));
    return true;
  } catch {
    return false;
  }
}

async function main() {
  const targetRev = resolveFullRevision(process.argv[2]);
  console.log(`Pinning OnixResearch/mneme-core to ${targetRev} (${CORE_REPO_URL}) across 5 files...`);

  const backups = new Map();
  for (const rel of PIN_FILES) {
    backups.set(rel, await readFile(path.join(root, rel), 'utf8'));
  }
  const hasTraceabilityPilot = (await exists(TRACEABILITY_MANIFEST_REL)) && (await exists(TRACEABILITY_SCRIPT_REL));
  const hadTraceabilityReceipt = hasTraceabilityPilot && (await exists(TRACEABILITY_RECEIPT_REL));
  if (hadTraceabilityReceipt) {
    backups.set(TRACEABILITY_RECEIPT_REL, await readFile(path.join(root, TRACEABILITY_RECEIPT_REL), 'utf8'));
  }
  const hasArchContract = await exists(ARCHITECTURE_CONTRACT_REL);
  if (hasArchContract) {
    backups.set(ARCHITECTURE_CONTRACT_REL, await readFile(path.join(root, ARCHITECTURE_CONTRACT_REL), 'utf8'));
  }

  try {
    // 1. Update Cargo.toml
    const nextCargoToml = updateCargoManifest(backups.get('Cargo.toml'), targetRev);
    await writeFile(path.join(root, 'Cargo.toml'), nextCargoToml, 'utf8');
    console.log('  [1/5] Updated Cargo.toml (12 engine crates)');

    // 2. Update flake.nix
    const nextFlakeNix = updateFlakeNix(backups.get('flake.nix'), targetRev);
    await writeFile(path.join(root, 'flake.nix'), nextFlakeNix, 'utf8');
    console.log('  [2/5] Updated flake.nix (mnemeCore.url + coreCargoSource)');

    // 3. Refresh root Cargo.lock (resolving only the changed git source/rev without bumping crates.io deps)
    run('refresh Cargo.lock', 'cargo', ['metadata', '--format-version', '1']);
    console.log('  [3/5] Updated Cargo.lock');

    // 4. Refresh crates/mneme-android/Cargo.lock
    run('refresh crates/mneme-android/Cargo.lock', 'cargo', [
      'metadata', '--manifest-path', 'crates/mneme-android/Cargo.toml', '--format-version', '1',
    ]);
    console.log('  [4/5] Updated crates/mneme-android/Cargo.lock');

    // 5. Refresh flake.lock mnemeCore input
    run('refresh flake.lock', 'nix', ['flake', 'lock', '--update-input', 'mnemeCore']);
    console.log('  [5/5] Updated flake.lock');

    // Verify all 5 files agree on the exact target revision and HTTPS URL.
    const verified = await readPin(root);
    if (verified.revision !== targetRev) {
      throw new Error(`Pinned revision mismatch: expected ${targetRev}, verified ${verified.revision}`);
    }
    console.log(`Verified all 5 core pin files match ${verified.revision} (narHash: ${verified.narHash}).`);

    // 6. Regenerate the committed kernel traceability pilot receipt so it stays in lockstep.
    if (hasTraceabilityPilot) {
      const receiptOut = run(
        'regenerate kernel traceability pilot receipt',
        process.execPath,
        [TRACEABILITY_SCRIPT_REL, 'generate', '--format', 'human'],
      ).trim();
      console.log(`  [traceability] ${receiptOut}`);
    }

    // 7. Keep declarative architecture contract engine_pin in lockstep.
    if (hasArchContract) {
      const archText = backups.get(ARCHITECTURE_CONTRACT_REL);
      const nextArch = archText.replace(
        /^(propose\s+c_engine_pin:\s+mneme-core\s+engine_pin\s+)[0-9a-f]{40}(\b.*)$/m,
        `$1${targetRev}$2`,
      );
      if (nextArch !== archText) {
        await writeFile(path.join(root, ARCHITECTURE_CONTRACT_REL), nextArch, 'utf8');
        console.log(`  [architecture] Updated ${ARCHITECTURE_CONTRACT_REL} engine_pin`);
      }
    }
  } catch (error) {
    console.error(`Pinning failed; restoring backed-up pin files to prior state: ${error.message}`);
    for (const [rel, content] of backups) {
      await writeFile(path.join(root, rel), content, 'utf8');
    }
    process.exitCode = 1;
  }
}

main();
