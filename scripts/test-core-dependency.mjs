import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
  CORE_CRATES,
  CORE_REPO_URL,
  pinnedCoreRevision,
} from './verify-core-dependency.mjs';

const revision = '0123456789abcdef0123456789abcdef01234567';
const narHash = 'sha256-0123456789abcdef0123456789abcdef01234567890=';
const source = `git+${CORE_REPO_URL}?rev=${revision}#${revision}`;

function fixture() {
  const cargoManifest = [
    '[workspace.dependencies]',
    ...CORE_CRATES.map((name) => `${name} = { git = "${CORE_REPO_URL}", rev = "${revision}" }`),
    '',
  ].join('\n');
  const cargoLock = [
    'version = 4',
    ...CORE_CRATES.flatMap((name) => [
      '', '[[package]]', `name = "${name}"`, 'version = "0.1.0"', `source = "${source}"`,
    ]),
    '',
  ].join('\n');
  const flakeLock = {
    version: 7,
    root: 'root',
    nodes: {
      root: { inputs: { mnemeCore: 'mnemeCore' } },
      mnemeCore: {
        locked: { type: 'git', url: CORE_REPO_URL, rev: revision, narHash },
        original: { type: 'git', url: CORE_REPO_URL, rev: revision },
      },
    },
  };
  return { cargoManifest, cargoLock, flakeLock };
}

test('consumer core manifests and Nix lock bind every engine library to one revision', () => {
  const pin = pinnedCoreRevision(fixture());
  assert.deepEqual(pin, { revision, narHash, source });
});

test('consumer refuses a Cargo workspace dependency at a different Git revision', () => {
  const input = fixture();
  input.cargoManifest = input.cargoManifest.replace(
    `mneme-api = { git = "${CORE_REPO_URL}", rev = "${revision}" }`,
    `mneme-api = { git = "${CORE_REPO_URL}", rev = "${'f'.repeat(40)}" }`,
  );
  assert.throws(() => pinnedCoreRevision(input), /mneme-api must use/);
});

test('consumer refuses a Cargo lock package that drifts from the Nix-pinned source', () => {
  const input = fixture();
  input.cargoLock = input.cargoLock.replace(source, `git+${CORE_REPO_URL}?rev=${revision}#${'f'.repeat(40)}`);
  assert.throws(() => pinnedCoreRevision(input), /Cargo\.lock must contain exactly one/);
});

test('consumer refuses a missing engine package or a path-based workspace dependency', () => {
  const missing = fixture();
  missing.cargoLock = missing.cargoLock.replace(
    `\n[[package]]\nname = "${CORE_CRATES[0]}"\nversion = "0.1.0"\nsource = "${source}"\n`,
    '',
  );
  assert.throws(() => pinnedCoreRevision(missing), /Cargo\.lock must contain exactly one/);

  const pathDependency = fixture();
  pathDependency.cargoManifest = pathDependency.cargoManifest.replace(
    `mneme-kernel = { git = "${CORE_REPO_URL}", rev = "${revision}" }`,
    'mneme-kernel = { path = "../mneme-core/crates/mneme-kernel" }',
  );
  assert.throws(() => pinnedCoreRevision(pathDependency), /mneme-kernel must use/);
});

test('consumer refuses a Nix lock that does not identify the private upstream input', () => {
  const input = fixture();
  input.flakeLock.nodes.mnemeCore.locked.url = 'https://github.com/OnixResearch/mneme-core.git';
  assert.throws(() => pinnedCoreRevision(input), /flake\.lock must pin/);
});
