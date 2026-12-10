import assert from 'node:assert/strict';
import { createHash, generateKeyPairSync, sign as cryptoSign } from 'node:crypto';
import { cp, mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { gzipSync } from 'node:zlib';

import {
  KERNEL_PROOF_RECEIPT_V2_FORMAT,
  MANIFEST_SCHEMA_V1,
  RECEIPT_SCHEMA_V1,
  RUST_CONFIG_SCHEMA_V1,
  blake3Hex,
  buildDecisionWorkspaceView,
  computeKernelSourceTreeBlake3,
  encodeKernelProofReceiptV2Preserves,
  generatePilotReceipt,
  parseNativeOpenSpecObligations,
  parseRustPublicFn,
  probeProducers,
  queryObligation,
  resolvePinnedCoreRoot,
  sha256Hex,
  verifyPilotReceipt,
} from './verify-traceability-pilot.mjs';
import { CORE_CRATES, CORE_REPO_URL, ANDROID_CORE_CRATES } from './verify-core-dependency.mjs';

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const FIXTURE_REV = '921ec40a67ec509ccc0414698b3b7be54f30716a';
const FIXTURE_NAR = 'sha256-Q8CyvVgEcYeTGscgCmd8pfFPoVZLE5U7g5c8hoPDblQ=';

function makeSignedProofReceipt({
  translationSha256,
  sourceTreeBlake3,
  theorems,
  kernelFunctions,
  lean = 'Lean (version 4.35.0, x86_64-unknown-linux-gnu, commit deadbeef)',
  axioms = ['Classical.choice', 'Quot.sound', 'propext'],
  verdict = 'passed',
  candidatePin = { revision: FIXTURE_REV, narHash: FIXTURE_NAR },
  keyPair = generateKeyPairSync('ed25519'),
}) {
  const theoremNames = Array.from({ length: theorems }, (_, i) => `THEOREM t_${i}`);
  const exportText = `CONSTANTS 128\n${theoremNames.join('\n')}\n`;
  const exportBytes = Buffer.from(exportText, 'utf8');
  const proofArtifact = {
    checker: 'lean-kernel-replay',
    constants: 128,
    replayedTheorems: theorems,
    artifactDigestBlake3: blake3Hex(exportBytes),
    compressedExportBase64: gzipSync(exportBytes, { level: 9 }).toString('base64'),
  };
  const receipt = {
    format: KERNEL_PROOF_RECEIPT_V2_FORMAT,
    version: 2,
    verdict,
    lean,
    translationSha256,
    sourceTreeBlake3,
    theorems,
    kernelFunctions,
    axioms,
    candidatePin,
    proofArtifact,
  };
  const canonicalPayload = encodeKernelProofReceiptV2Preserves(receipt);
  const signatureBytes = cryptoSign(null, canonicalPayload, keyPair.privateKey);
  const pubRaw = keyPair.publicKey.export({ format: 'der', type: 'spki' }).subarray(-32);
  receipt.canonicalPayloadBase64 = canonicalPayload.toString('base64');
  receipt.signature = {
    algorithm: 'ed25519',
    publicKeyHex: pubRaw.toString('hex'),
    signatureHex: signatureBytes.toString('hex'),
    keySource: 'test-ephemeral',
  };
  return { receipt, publicKeyHex: pubRaw.toString('hex'), keyPair };
}

async function createSyntheticWorkspace() {
  const tmp = await mkdtemp(path.join(os.tmpdir(), 'mneme-trace-pilot-'));
  const repoRoot = path.join(tmp, 'mneme');
  const coreRoot = path.join(tmp, 'mneme-core');

  await mkdir(path.join(repoRoot, 'openspec/specs/verified-decision-kernel'), { recursive: true });
  await mkdir(path.join(repoRoot, '.cairn/traceability'), { recursive: true });
  await mkdir(path.join(repoRoot, 'crates/mneme-android'), { recursive: true });
  await mkdir(path.join(repoRoot, 'scripts'), { recursive: true });

  await mkdir(path.join(coreRoot, 'crates/mneme-kernel/src'), { recursive: true });
  await mkdir(path.join(coreRoot, 'proofs/kernel/MnemeKernelProofs'), { recursive: true });
  await mkdir(path.join(coreRoot, 'scripts'), { recursive: true });

  // Write valid 5-file core pin matching verify-core-dependency.mjs
  const expectedSource = `git+${CORE_REPO_URL}?rev=${FIXTURE_REV}#${FIXTURE_REV}`;
  const cargoToml = [
    '[workspace.dependencies]',
    ...CORE_CRATES.map((c) => `${c} = { git = "${CORE_REPO_URL}", rev = "${FIXTURE_REV}" }`),
    '',
  ].join('\n');
  const cargoLock = CORE_CRATES.map((c) => `[[package]]\nname = "${c}"\nversion = "0.1.0"\nsource = "${expectedSource}"\n`).join('\n');
  const androidLock = ANDROID_CORE_CRATES.map((c) => `[[package]]\nname = "${c}"\nversion = "0.1.0"\nsource = "${expectedSource}"\n`).join('\n');
  const flakeNix = `{\n  inputs.mnemeCore = {\n    url = "git+${CORE_REPO_URL}?rev=${FIXTURE_REV}";\n  };\n  outputs = _: { coreCargoSource = "git+${CORE_REPO_URL}?rev=\${mnemeCore.rev}#\${mnemeCore.rev}"; };\n}\n`;
  const flakeLock = JSON.stringify({
    root: 'root',
    nodes: {
      root: { inputs: { mnemeCore: 'mnemeCore' } },
      mnemeCore: {
        locked: { type: 'git', url: CORE_REPO_URL, rev: FIXTURE_REV, narHash: FIXTURE_NAR },
        original: { type: 'git', url: CORE_REPO_URL, rev: FIXTURE_REV },
      },
    },
  }, null, 2);

  await Promise.all([
    writeFile(path.join(repoRoot, 'Cargo.toml'), cargoToml),
    writeFile(path.join(repoRoot, 'Cargo.lock'), cargoLock),
    writeFile(path.join(repoRoot, 'crates/mneme-android/Cargo.lock'), androidLock),
    writeFile(path.join(repoRoot, 'flake.nix'), flakeNix),
    writeFile(path.join(repoRoot, 'flake.lock'), flakeLock),
    writeFile(path.join(repoRoot, 'scripts/verify-core-dependency.mjs'), '// synthetic gate enforcer\n'),
    writeFile(path.join(coreRoot, 'scripts/verify-kernel-proofs.mjs'), '// synthetic engine proof gate\n'),
  ]);

  // Copy real spec, rust-config, and a 3-obligation pilot manifest (2 complete + 1 partial)
  await cp(
    path.join(REPO_ROOT, 'openspec/specs/verified-decision-kernel/spec.md'),
    path.join(repoRoot, 'openspec/specs/verified-decision-kernel/spec.md'),
  );
  await cp(
    path.join(REPO_ROOT, '.cairn/traceability/rust-config.json'),
    path.join(repoRoot, '.cairn/traceability/rust-config.json'),
  );

  const realManifest = JSON.parse(await readFile(path.join(REPO_ROOT, '.cairn/traceability/pilot-manifest.json'), 'utf8'));
  const subsetManifest = {
    ...realManifest,
    obligations: realManifest.obligations.filter((o) => [
      'mneme.kernel.admission.idempotent_replay',
      'mneme.kernel.claim.retraction_terminal',
      'mneme.kernel.inventory.unlisted_theorem_rejected',
    ].includes(o.pilot_id)),
  };
  await writeFile(path.join(repoRoot, '.cairn/traceability/pilot-manifest.json'), `${JSON.stringify(subsetManifest, null, 2)}\n`);

  // Minimal Rust kernel files for the 2 complete obligations + helpers
  await writeFile(
    path.join(coreRoot, 'crates/mneme-kernel/src/hashing.rs'),
    `pub struct Digest { pub hi: u128, pub lo: u128 }\n\npub fn digest_eq(left: &Digest, right: &Digest) -> bool {\n    left.hi == right.hi && left.lo == right.lo\n}\n`,
  );
  await writeFile(
    path.join(coreRoot, 'crates/mneme-kernel/src/admission.rs'),
    `pub fn same_request(a: &crate::hashing::Digest, b: &crate::hashing::Digest) -> bool {\n    crate::hashing::digest_eq(a, b)\n}\n\npub fn decide_commit(same: bool) -> u8 {\n    if same { 1 } else { 2 }\n}\n`,
  );
  await writeFile(
    path.join(coreRoot, 'crates/mneme-kernel/src/claim.rs'),
    `pub fn transition_allowed(retracted: bool) -> bool {\n    !retracted\n}\n\npub fn revision_admissible(retracted: bool) -> bool {\n    transition_allowed(retracted)\n}\n`,
  );

  // Minimal Lean proof files + MnemeKernel.lean + inventory.json
  const leanTranslation = '-- synthetic MnemeKernel.lean translation\ndef kernelMarker : Nat := 1\n';
  await writeFile(path.join(coreRoot, 'proofs/kernel/MnemeKernel.lean'), leanTranslation);

  await writeFile(
    path.join(coreRoot, 'proofs/kernel/MnemeKernelProofs/Admission.lean'),
    [
      'namespace mneme_kernel.admission',
      'theorem decide_commit_stored (x : Bool) : True := by trivial',
      'theorem decide_commit_replay (x : Bool) : True := by trivial',
      'theorem decide_commit_conflict_of_distinct_fingerprints (x : Bool) : True := by trivial',
      'theorem decide_commit_total (x : Bool) : True := by trivial',
      'end mneme_kernel.admission',
      '',
    ].join('\n'),
  );
  await writeFile(
    path.join(coreRoot, 'proofs/kernel/MnemeKernelProofs/Claim.lean'),
    [
      'namespace mneme_kernel.claim',
      'theorem retracted_is_terminal (x : Bool) : True := by trivial',
      'theorem transition_allowed_total (x : Bool) : True := by trivial',
      'end mneme_kernel.claim',
      '',
    ].join('\n'),
  );

  const inventory = {
    format: 'mneme-kernel-proof-inventory',
    version: 1,
    theorems: [
      {
        name: 'mneme_kernel.admission.decide_commit_stored',
        file: 'MnemeKernelProofs/Admission.lean',
        subjects: ['admission::decide_commit'],
        statement: '(x : Bool) : True',
      },
      {
        name: 'mneme_kernel.admission.decide_commit_replay',
        file: 'MnemeKernelProofs/Admission.lean',
        subjects: ['admission::decide_commit', 'admission::same_request'],
        statement: '(x : Bool) : True',
      },
      {
        name: 'mneme_kernel.admission.decide_commit_conflict_of_distinct_fingerprints',
        file: 'MnemeKernelProofs/Admission.lean',
        subjects: ['admission::decide_commit', 'admission::same_request'],
        statement: '(x : Bool) : True',
      },
      {
        name: 'mneme_kernel.admission.decide_commit_total',
        file: 'MnemeKernelProofs/Admission.lean',
        subjects: ['admission::decide_commit'],
        statement: '(x : Bool) : True',
      },
      {
        name: 'mneme_kernel.claim.retracted_is_terminal',
        file: 'MnemeKernelProofs/Claim.lean',
        subjects: ['claim::transition_allowed'],
        statement: '(x : Bool) : True',
      },
      {
        name: 'mneme_kernel.claim.transition_allowed_total',
        file: 'MnemeKernelProofs/Claim.lean',
        subjects: ['claim::transition_allowed'],
        statement: '(x : Bool) : True',
      },
    ],
  };
  await writeFile(path.join(coreRoot, 'proofs/kernel/inventory.json'), `${JSON.stringify(inventory, null, 2)}\n`);

  const sourceTreeBlake3 = await computeKernelSourceTreeBlake3(coreRoot);
  const translationSha256 = sha256Hex(Buffer.from(leanTranslation, 'utf8'));
  const signed = makeSignedProofReceipt({
    translationSha256,
    sourceTreeBlake3,
    theorems: inventory.theorems.length,
    kernelFunctions: 5, // digest_eq, same_request, decide_commit, transition_allowed, revision_admissible
  });
  const proofReceiptPath = path.join(tmp, 'proof-receipt.json');
  await writeFile(proofReceiptPath, `${JSON.stringify(signed.receipt, null, 2)}\n`);

  const receipt = await generatePilotReceipt({ repoRoot, coreRoot, proofReceiptPath });
  const receiptPath = path.join(repoRoot, '.cairn/traceability/pilot-receipt.json');
  await writeFile(receiptPath, `${JSON.stringify(receipt, null, 2)}\n`);

  return {
    tmp,
    repoRoot,
    coreRoot,
    receiptPath,
    proofReceiptPath,
    signed,
    cleanup: () => rm(tmp, { recursive: true, force: true }),
  };
}

test('native OpenSpec obligation ID and SHA-256 identity/version match Mneme #1 projection.rs', async () => {
  const specPath = 'openspec/specs/verified-decision-kernel/spec.md';
  const specBytes = await readFile(path.join(REPO_ROOT, specPath));
  const parsed = parseNativeOpenSpecObligations(specBytes, specPath, 'verified-decision-kernel');
  const expectedId = 'baseline:verified-decision-kernel#requirement:Every kernel decision has proved properties/scenario:Retraction is final';
  const ob = parsed.obligations.get(expectedId);
  assert.ok(ob, 'expected scenario obligation to be parsed');

  const heading = '#### Scenario: Retraction is final';
  const expectedIdentity = createHash('sha256').update(`${expectedId}\0${heading}`).digest('hex');
  const expectedVersion = createHash('sha256')
    .update(`mneme-openspec-obligation-version-v1\0${expectedIdentity}\0${parsed.sourceSha256}`)
    .digest('hex');

  assert.equal(ob.identity_sha256, expectedIdentity);
  assert.equal(ob.version_sha256, expectedVersion);
  assert.equal(ob.parent_requirement_id, 'baseline:verified-decision-kernel#requirement:Every kernel decision has proved properties');
});

test('clean positive execution with signed proof receipt resolves complete chains to current and keeps partial chains incomplete', async () => {
  const fx = await createSyntheticWorkspace();
  try {
    // Deterministic replay check
    const replay = await generatePilotReceipt({
      repoRoot: fx.repoRoot,
      coreRoot: fx.coreRoot,
      proofReceiptPath: fx.proofReceiptPath,
    });
    const savedText = await readFile(fx.receiptPath, 'utf8');
    assert.equal(`${JSON.stringify(replay, null, 2)}\n`, savedText);

    const report = await verifyPilotReceipt({
      repoRoot: fx.repoRoot,
      coreRoot: fx.coreRoot,
      receiptPath: fx.receiptPath,
      requireProofReceipt: true,
      expectedPublicKeyHex: fx.signed.publicKeyHex,
    });
    assert.equal(report.valid, true);
    assert.equal(report.structural_valid, true);
    assert.equal(report.proof_valid, true);
    assert.equal(report.proof_status, 'current');
    assert.equal(report.status, 'incomplete', 'overall status reflects explicitly partial chain');

    const replayOb = report.obligations.find((o) => o.pilot_id === 'mneme.kernel.admission.idempotent_replay');
    const partialOb = report.obligations.find((o) => o.pilot_id === 'mneme.kernel.inventory.unlisted_theorem_rejected');
    assert.equal(replayOb.status, 'current');
    assert.equal(replayOb.implies_parent_coverage, false);
    assert.equal(partialOb.status, 'incomplete');
    assert.equal(partialOb.chain_kind, 'partial');

    const queried = await queryObligation('mneme.kernel.admission.idempotent_replay', {
      repoRoot: fx.repoRoot,
      coreRoot: fx.coreRoot,
      receiptPath: fx.receiptPath,
    });
    const decisionView = await buildDecisionWorkspaceView({
      repoRoot: fx.repoRoot,
      coreRoot: fx.coreRoot,
      receiptPath: fx.receiptPath,
    });
    const dwEntry = decisionView.obligations.find((o) => o.pilot_id === 'mneme.kernel.admission.idempotent_replay');
    assert.deepEqual(queried.decision_workspace_entry, dwEntry);
    assert.equal(dwEntry.outcome, 'current');
    assert.equal(dwEntry.claims_structural_proof_coverage, true);
    assert.equal(decisionView.counts.current, 2);
    assert.equal(decisionView.counts.incomplete, 1);
  } finally {
    await fx.cleanup();
  }
});

test('mutating OpenSpec scenario text invalidates receipt and agrees across verify, query, and decision-view', async () => {
  const fx = await createSyntheticWorkspace();
  try {
    const specFile = path.join(fx.repoRoot, 'openspec/specs/verified-decision-kernel/spec.md');
    const original = await readFile(specFile, 'utf8');
    await writeFile(
      specFile,
      original.replace('every transition is proved refused', 'transitions are refused unless overridden'),
    );

    const report = await verifyPilotReceipt({
      repoRoot: fx.repoRoot,
      coreRoot: fx.coreRoot,
      receiptPath: fx.receiptPath,
    });
    assert.equal(report.valid, false);
    assert.equal(report.status, 'stale');
    assert.ok(report.changed_roles.includes('requirement_spec'));

    const queried = await queryObligation('mneme.kernel.claim.retraction_terminal', {
      repoRoot: fx.repoRoot,
      coreRoot: fx.coreRoot,
      receiptPath: fx.receiptPath,
    });
    const dw = await buildDecisionWorkspaceView({
      repoRoot: fx.repoRoot,
      coreRoot: fx.coreRoot,
      receiptPath: fx.receiptPath,
    });
    const dwEntry = dw.obligations.find((o) => o.pilot_id === 'mneme.kernel.claim.retraction_terminal');
    assert.equal(queried.obligation.status, 'stale');
    assert.ok(queried.obligation.changed_roles.includes('requirement_spec'));
    assert.deepEqual(queried.decision_workspace_entry, dwEntry);
    assert.equal(dwEntry.claims_structural_proof_coverage, false);
  } finally {
    await fx.cleanup();
  }
});

test('mutating Rust item body invalidates receipt as item_body_changed', async () => {
  const fx = await createSyntheticWorkspace();
  try {
    const admPath = path.join(fx.coreRoot, 'crates/mneme-kernel/src/admission.rs');
    const original = await readFile(admPath, 'utf8');
    await writeFile(admPath, original.replace('if same { 1 } else { 2 }', 'if same { 1 } else { 3 }'));

    const report = await verifyPilotReceipt({
      repoRoot: fx.repoRoot,
      coreRoot: fx.coreRoot,
      receiptPath: fx.receiptPath,
    });
    assert.equal(report.valid, false);
    const ob = report.obligations.find((o) => o.pilot_id === 'mneme.kernel.admission.idempotent_replay');
    assert.equal(ob.status, 'stale');
    assert.equal(ob.source_match, 'item_body_changed');
    assert.ok(ob.changed_roles.includes('rust_item'));
    assert.ok(ob.changed_roles.includes('kernel_source_tree'));
    assert.equal(report.proof_status, 'stale');
  } finally {
    await fx.cleanup();
  }
});

test('formatting-only Rust edit preserves normalized_item_blake3 while invalidating exact-source receipt and preserving history', async () => {
  const fx = await createSyntheticWorkspace();
  try {
    const admPath = path.join(fx.coreRoot, 'crates/mneme-kernel/src/admission.rs');
    const original = await readFile(admPath, 'utf8');
    const saved = JSON.parse(await readFile(fx.receiptPath, 'utf8'));
    const oldOb = saved.obligations.find((o) => o.pilot_id === 'mneme.kernel.admission.idempotent_replay');

    // Formatting + comment edit only — identical Rust token stream
    const reformatted = original.replace(
      'if same { 1 } else { 2 }',
      '/* comment only */ if same {\n        1\n    } else {\n        2\n    }',
    );
    await writeFile(admPath, reformatted);

    const reparsed = parseRustPublicFn(Buffer.from(reformatted, 'utf8'), 'decide_commit', 'crates/mneme-kernel/src/admission.rs');
    assert.equal(reparsed.status, 'found');
    assert.equal(reparsed.item.normalized_item_blake3, oldOb.rust_item.normalized_item_blake3);
    assert.notEqual(reparsed.item.source_file_blake3, oldOb.rust_item.source_file_blake3);

    const report = await verifyPilotReceipt({
      repoRoot: fx.repoRoot,
      coreRoot: fx.coreRoot,
      receiptPath: fx.receiptPath,
    });
    assert.equal(report.valid, false);
    const ob = report.obligations.find((o) => o.pilot_id === 'mneme.kernel.admission.idempotent_replay');
    assert.equal(ob.status, 'stale');
    assert.equal(ob.source_match, 'formatting_only');
    assert.ok(ob.mismatch_reasons.some((r) => r.includes('preserved normalized_item_blake3') && r.includes('exact-source receipt is invalidated')));

    // Re-generate with --previous-receipt and verify history retains immutable old binding
    const nextReceipt = await generatePilotReceipt({
      repoRoot: fx.repoRoot,
      coreRoot: fx.coreRoot,
      previousReceiptPath: fx.receiptPath,
    });
    assert.ok(nextReceipt.history.length >= 3);
    const histEntry = nextReceipt.history.find((h) => h.pilot_id === 'mneme.kernel.admission.idempotent_replay');
    assert.equal(histEntry.historical_only, true);
    assert.equal(histEntry.binding_blake3, oldOb.binding_blake3);
    assert.equal(histEntry.normalized_item_blake3, oldOb.rust_item.normalized_item_blake3);
  } finally {
    await fx.cleanup();
  }
});

test('mutating a declared helper/dependency invalidates caller obligation even with unchanged caller tokens', async () => {
  const fx = await createSyntheticWorkspace();
  try {
    const hashPath = path.join(fx.coreRoot, 'crates/mneme-kernel/src/hashing.rs');
    const original = await readFile(hashPath, 'utf8');
    await writeFile(hashPath, original.replace('left.hi == right.hi && left.lo == right.lo', 'left.hi == right.hi'));

    const report = await verifyPilotReceipt({
      repoRoot: fx.repoRoot,
      coreRoot: fx.coreRoot,
      receiptPath: fx.receiptPath,
    });
    assert.equal(report.valid, false);
    const ob = report.obligations.find((o) => o.pilot_id === 'mneme.kernel.admission.idempotent_replay');
    assert.equal(ob.status, 'stale');
    assert.equal(ob.source_match, 'current', 'caller tokens stayed unchanged');
    assert.ok(ob.changed_roles.includes('declared_dependency'), 'helper change must invalidate caller obligation');
    assert.ok(ob.mismatch_reasons.some((r) => r.includes('hashing/fn:digest_eq#0') && r.includes('caller tokens alone cannot preserve freshness')));
  } finally {
    await fx.cleanup();
  }
});

test('mutating proof inventory, Lean proof source, or Lean translation invalidates receipt', async () => {
  const fx = await createSyntheticWorkspace();
  try {
    // 1. Mutate proof inventory statement
    const invPath = path.join(fx.coreRoot, 'proofs/kernel/inventory.json');
    const invOrig = await readFile(invPath, 'utf8');
    await writeFile(invPath, invOrig.replace('"(x : Bool) : True"', '"(x : Bool) : True ∧ True"'));
    let report = await verifyPilotReceipt({ repoRoot: fx.repoRoot, coreRoot: fx.coreRoot, receiptPath: fx.receiptPath });
    assert.equal(report.valid, false);
    assert.ok(report.changed_roles.includes('proof_inventory'));
    await writeFile(invPath, invOrig);

    // 2. Mutate Lean proof source (including forbidden `sorry`)
    const leanPath = path.join(fx.coreRoot, 'proofs/kernel/MnemeKernelProofs/Admission.lean');
    const leanOrig = await readFile(leanPath, 'utf8');
    await writeFile(leanPath, leanOrig.replace('by trivial', 'by sorry'));
    report = await verifyPilotReceipt({ repoRoot: fx.repoRoot, coreRoot: fx.coreRoot, receiptPath: fx.receiptPath });
    assert.equal(report.valid, false);
    assert.ok(report.changed_roles.includes('lean_proof_source'));
    assert.ok(report.mismatch_reasons.some((r) => r.includes('forbidden Lean construct "sorry"')));
    await writeFile(leanPath, leanOrig);

    // 3. Mutate generated MnemeKernel.lean translation
    const transPath = path.join(fx.coreRoot, 'proofs/kernel/MnemeKernel.lean');
    const transOrig = await readFile(transPath, 'utf8');
    await writeFile(transPath, `${transOrig}-- drift\n`);
    report = await verifyPilotReceipt({ repoRoot: fx.repoRoot, coreRoot: fx.coreRoot, receiptPath: fx.receiptPath });
    assert.equal(report.valid, false);
    assert.ok(report.changed_roles.includes('lean_translation'));
    assert.ok(report.changed_roles.includes('proof_receipt'));
  } finally {
    await fx.cleanup();
  }
});

test('mutating rust-config.json or gate enforcer invalidates receipt', async () => {
  const fx = await createSyntheticWorkspace();
  try {
    const cfgPath = path.join(fx.repoRoot, '.cairn/traceability/rust-config.json');
    const cfgOrig = await readFile(cfgPath, 'utf8');
    await writeFile(cfgPath, cfgOrig.replace('x86_64-unknown-linux-gnu', 'aarch64-unknown-linux-gnu'));
    let report = await verifyPilotReceipt({ repoRoot: fx.repoRoot, coreRoot: fx.coreRoot, receiptPath: fx.receiptPath });
    assert.equal(report.valid, false);
    assert.ok(report.changed_roles.includes('rust_configuration'));
    await writeFile(cfgPath, cfgOrig);

    // Partial chain gate enforcer mutation
    const gatePath = path.join(fx.coreRoot, 'scripts/verify-kernel-proofs.mjs');
    await writeFile(gatePath, '// mutated gate\n');
    report = await verifyPilotReceipt({ repoRoot: fx.repoRoot, coreRoot: fx.coreRoot, receiptPath: fx.receiptPath });
    assert.equal(report.valid, false);
    const partialOb = report.obligations.find((o) => o.pilot_id === 'mneme.kernel.inventory.unlisted_theorem_rejected');
    assert.equal(partialOb.status, 'stale');
    assert.ok(partialOb.changed_roles.includes('gate_enforcer'));
  } finally {
    await fx.cleanup();
  }
});

test('wrong-candidate, substituted, tampered-signature, and disallowed-axiom proof receipts fail closed', async () => {
  const fx = await createSyntheticWorkspace();
  try {
    const savedProof = JSON.parse(await readFile(fx.proofReceiptPath, 'utf8'));

    // 1. Substituted receipt: valid Ed25519 signature, same theorem/function counts, wrong sourceTreeBlake3
    const substituted = makeSignedProofReceipt({
      translationSha256: savedProof.translationSha256,
      sourceTreeBlake3: '0'.repeat(64),
      theorems: savedProof.theorems,
      kernelFunctions: savedProof.kernelFunctions,
    });
    const subPath = path.join(fx.tmp, 'sub-proof.json');
    await writeFile(subPath, JSON.stringify(substituted.receipt));
    let report = await verifyPilotReceipt({
      repoRoot: fx.repoRoot,
      coreRoot: fx.coreRoot,
      receiptPath: fx.receiptPath,
      proofReceiptPath: subPath,
    });
    assert.equal(report.valid, false);
    assert.equal(report.proof_status, 'stale');
    assert.ok(report.changed_roles.includes('kernel_source_tree'));

    // 2. Wrong candidate revision even with matching hashes/counts
    const wrongCandidate = makeSignedProofReceipt({
      translationSha256: savedProof.translationSha256,
      sourceTreeBlake3: savedProof.sourceTreeBlake3,
      theorems: savedProof.theorems,
      kernelFunctions: savedProof.kernelFunctions,
      candidatePin: { revision: '1'.repeat(40), narHash: FIXTURE_NAR },
    });
    const wrongCandPath = path.join(fx.tmp, 'wrong-cand.json');
    await writeFile(wrongCandPath, JSON.stringify(wrongCandidate.receipt));
    report = await verifyPilotReceipt({
      repoRoot: fx.repoRoot,
      coreRoot: fx.coreRoot,
      receiptPath: fx.receiptPath,
      proofReceiptPath: wrongCandPath,
    });
    assert.equal(report.valid, false);
    assert.equal(report.proof_status, 'stale');
    assert.ok(report.changed_roles.includes('candidate_pin'));

    // 3. Disallowed axiom (`sorryAx`)
    const badAxiom = makeSignedProofReceipt({
      translationSha256: savedProof.translationSha256,
      sourceTreeBlake3: savedProof.sourceTreeBlake3,
      theorems: savedProof.theorems,
      kernelFunctions: savedProof.kernelFunctions,
      axioms: ['Classical.choice', 'Quot.sound', 'propext', 'sorryAx'],
    });
    const badAxiomPath = path.join(fx.tmp, 'bad-axiom.json');
    await writeFile(badAxiomPath, JSON.stringify(badAxiom.receipt));
    report = await verifyPilotReceipt({
      repoRoot: fx.repoRoot,
      coreRoot: fx.coreRoot,
      receiptPath: fx.receiptPath,
      proofReceiptPath: badAxiomPath,
    });
    assert.equal(report.valid, false);
    assert.equal(report.proof_status, 'stale');
    assert.ok(report.mismatch_reasons.some((r) => r.includes('sorryAx')));

    // 4. Tampered signature
    const badSig = structuredClone(savedProof);
    badSig.signature.signatureHex = `${badSig.signature.signatureHex.slice(0, -2)}${badSig.signature.signatureHex.endsWith('00') ? 'ff' : '00'}`;
    const badSigPath = path.join(fx.tmp, 'bad-sig.json');
    await writeFile(badSigPath, JSON.stringify(badSig));
    report = await verifyPilotReceipt({
      repoRoot: fx.repoRoot,
      coreRoot: fx.coreRoot,
      receiptPath: fx.receiptPath,
      proofReceiptPath: badSigPath,
    });
    assert.equal(report.valid, false);
    assert.equal(report.proof_status, 'stale');
    assert.ok(report.mismatch_reasons.some((r) => r.includes('Ed25519 signature verification failed')));
  } finally {
    await fx.cleanup();
  }
});

test('missing, historical-only, unsupported, and tampered records cannot become current proof evidence', async () => {
  const fx = await createSyntheticWorkspace();
  try {
    // 1. Missing receipt file
    let report = await verifyPilotReceipt({
      repoRoot: fx.repoRoot,
      coreRoot: fx.coreRoot,
      receiptPath: path.join(fx.tmp, 'does-not-exist.json'),
    });
    assert.equal(report.valid, false);
    assert.equal(report.status, 'missing');

    // 2. Unsupported schema version
    const saved = JSON.parse(await readFile(fx.receiptPath, 'utf8'));
    const badSchemaPath = path.join(fx.tmp, 'bad-schema.json');
    await writeFile(badSchemaPath, JSON.stringify({ ...saved, schema_version: 'mneme.kernel-traceability-pilot-receipt.v99' }));
    report = await verifyPilotReceipt({ repoRoot: fx.repoRoot, coreRoot: fx.coreRoot, receiptPath: badSchemaPath });
    assert.equal(report.valid, false);
    assert.equal(report.status, 'unsupported');

    // 3. Attempted formal_proof tier promotion in octet_profile
    const promotedPath = path.join(fx.tmp, 'promoted.json');
    await writeFile(promotedPath, JSON.stringify({
      ...saved,
      octet_profile: { ...saved.octet_profile, evidence_tier: 'formal_proof' },
    }));
    report = await verifyPilotReceipt({ repoRoot: fx.repoRoot, coreRoot: fx.coreRoot, receiptPath: promotedPath });
    assert.equal(report.valid, false);
    assert.equal(report.status, 'unsupported');

    // 4. Historical-only binding cannot satisfy active obligation
    const movedOb = saved.obligations.find((o) => o.pilot_id === 'mneme.kernel.claim.retraction_terminal');
    const histOnly = {
      ...saved,
      obligations: saved.obligations.filter((o) => o.pilot_id !== 'mneme.kernel.claim.retraction_terminal'),
      history: [{
        pilot_id: movedOb.pilot_id,
        native_obligation_id: movedOb.native_obligation.id,
        binding_blake3: movedOb.binding_blake3,
        normalized_item_blake3: movedOb.rust_item.normalized_item_blake3,
        source_file_blake3: movedOb.rust_item.source_file_blake3,
        historical_only: true,
        note: 'historical only',
      }],
    };
    const histPath = path.join(fx.tmp, 'hist-only.json');
    await writeFile(histPath, JSON.stringify(histOnly));
    report = await verifyPilotReceipt({ repoRoot: fx.repoRoot, coreRoot: fx.coreRoot, receiptPath: histPath });
    assert.equal(report.valid, false);
    const missingOb = report.obligations.find((o) => o.pilot_id === 'mneme.kernel.claim.retraction_terminal');
    assert.equal(missingOb.status, 'missing');
    assert.ok(missingOb.changed_roles.includes('historical_only_record'));

    // 5. Tampered receipt_blake3 and binding_blake3 fail closed
    const tamperedReceiptPath = path.join(fx.tmp, 'tampered-receipt.json');
    await writeFile(tamperedReceiptPath, JSON.stringify({ ...saved, receipt_blake3: 'a'.repeat(64) }));
    report = await verifyPilotReceipt({ repoRoot: fx.repoRoot, coreRoot: fx.coreRoot, receiptPath: tamperedReceiptPath });
    assert.equal(report.valid, false);
    assert.ok(report.changed_roles.includes('receipt_integrity'));

    const tamperedBinding = structuredClone(saved);
    tamperedBinding.obligations[0].binding_blake3 = 'b'.repeat(64);
    const tamperedBindingPath = path.join(fx.tmp, 'tampered-binding.json');
    await writeFile(tamperedBindingPath, JSON.stringify(tamperedBinding));
    report = await verifyPilotReceipt({ repoRoot: fx.repoRoot, coreRoot: fx.coreRoot, receiptPath: tamperedBindingPath });
    assert.equal(report.valid, false);
    assert.ok(report.changed_roles.includes('receipt_integrity'));

    // 6. Missing proof receipt never promotes structural linkage to proof coverage
    const noProofReceipt = await generatePilotReceipt({ repoRoot: fx.repoRoot, coreRoot: fx.coreRoot });
    const noProofPath = path.join(fx.tmp, 'no-proof.json');
    await writeFile(noProofPath, JSON.stringify(noProofReceipt));
    const strictNoProof = await verifyPilotReceipt({
      repoRoot: fx.repoRoot,
      coreRoot: fx.coreRoot,
      receiptPath: noProofPath,
      requireProofReceipt: true,
    });
    assert.equal(strictNoProof.valid, false);
    assert.equal(strictNoProof.structural_valid, true);
    assert.equal(strictNoProof.proof_status, 'missing');
    assert.equal(strictNoProof.status, 'incomplete');
  } finally {
    await fx.cleanup();
  }
});

test('unavailable upstream producers are reported explicitly as unavailable', () => {
  const probed = probeProducers({
    cairnPath: '/nonexistent/cairn',
    octetPath: '/nonexistent/cargo-octet',
    charonPath: '/nonexistent/charon',
    aeneasPath: '/nonexistent/aeneas',
    leanPath: '/nonexistent/lean',
  });
  assert.equal(probed.cairn.status, 'unavailable');
  assert.equal(probed.octet.status, 'unavailable');
  assert.equal(probed.proof_gate.status, 'unavailable');
});

test('live committed pilot receipt verifies structurally against pinned mneme-core and matches core Merkle root', async (t) => {
  let resolved;
  try {
    resolved = await resolvePinnedCoreRoot(REPO_ROOT);
  } catch (error) {
    // Sandboxed environments without Nix cannot evaluate .#lib.mnemeCoreSource.
    t.skip(`pinned mneme-core source unavailable in this environment: ${error.message}`);
    return;
  }

  const report = await verifyPilotReceipt({ repoRoot: REPO_ROOT, coreRoot: resolved.coreRoot });
  assert.equal(report.structural_valid, true, `unexpected mismatches: ${report.mismatch_reasons.join('; ')}`);
  assert.equal(report.obligations.length, 8);
  assert.equal(report.obligations.filter((o) => o.chain_kind === 'complete').length, 6);
  assert.equal(report.obligations.filter((o) => o.chain_kind === 'partial').length, 2);
  assert.equal(report.proof_status, 'missing');
  assert.equal(report.status, 'incomplete');

  // Strict proof-receipt requirement fails closed when no live proof receipt is retained
  const strict = await verifyPilotReceipt({
    repoRoot: REPO_ROOT,
    coreRoot: resolved.coreRoot,
    requireProofReceipt: true,
  });
  assert.equal(strict.valid, false);
  assert.equal(strict.proof_status, 'missing');

  // Cross-check our RFC 6962 kernel source-tree BLAKE3 Merkle root against mneme-core's verifier
  const coreVerifier = await import(path.join(resolved.coreRoot, 'scripts/verify-kernel-proofs.mjs'));
  const expectedRoot = await coreVerifier.computeKernelSourceTreeBlake3(resolved.coreRoot);
  assert.equal(report.last_checked_inputs.kernel_source_tree_blake3, expectedRoot);

  // Confirm query and decision-view agree on live committed receipt
  const queried = await queryObligation('mneme.kernel.verdict.refuse_empty_evidence', {
    repoRoot: REPO_ROOT,
    coreRoot: resolved.coreRoot,
  });
  const dw = await buildDecisionWorkspaceView({ repoRoot: REPO_ROOT, coreRoot: resolved.coreRoot });
  const dwEntry = dw.obligations.find((o) => o.pilot_id === 'mneme.kernel.verdict.refuse_empty_evidence');
  assert.deepEqual(queried.decision_workspace_entry, dwEntry);
  assert.equal(dwEntry.claims_structural_proof_coverage, false);
});
