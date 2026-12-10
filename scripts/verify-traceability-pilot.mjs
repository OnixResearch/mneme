#!/usr/bin/env node
// Content-bound requirement-to-kernel-to-proof traceability pilot verifier,
// query tool, and decision-workspace (#20) projection for OnixResearch/mneme#18.
//
// Consumes:
//   - Mneme #1 native OpenSpec obligation identity/version mapping
//   - Pinned OnixResearch/mneme-core Rust kernel sources, Lean translation,
//     proof inventory, and mneme-kernel-proof-receipt/v2 proof-gate receipts
//   - Cairn #2 (`cairn.content-bound-trace-index.v2` / `rust_item_v1`) and
//     Octet #30 (`octet-structural-linkage-profiles/v1` / `structural_linkage`)
//     schema contracts and non-claim boundaries.
//
// Usage:
//   node scripts/verify-traceability-pilot.mjs generate [--out PATH] [--core-root DIR] [--proof-receipt PATH] [--previous-receipt PATH] [--format json|human]
//   node scripts/verify-traceability-pilot.mjs verify [--receipt PATH] [--core-root DIR] [--proof-receipt PATH] [--require-proof-receipt] [--format json|human]
//   node scripts/verify-traceability-pilot.mjs query <OBLIGATION_ID> [--receipt PATH] [--core-root DIR] [--proof-receipt PATH] [--format json|human]
//   node scripts/verify-traceability-pilot.mjs decision-view [--receipt PATH] [--core-root DIR] [--proof-receipt PATH] [--format json|human]

import { createHash, createPublicKey, verify as cryptoVerify } from 'node:crypto';
import { accessSync, constants as fsConstants } from 'node:fs';
import { lstat, mkdir, readFile, readdir, writeFile } from 'node:fs/promises';
import { spawnSync } from 'node:child_process';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { gunzipSync } from 'node:zlib';

import { readPin } from './verify-core-dependency.mjs';

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

export const MANIFEST_SCHEMA_V1 = 'mneme.kernel-traceability-pilot-manifest.v1';
export const RECEIPT_SCHEMA_V1 = 'mneme.kernel-traceability-pilot-receipt.v1';
export const RUST_CONFIG_SCHEMA_V1 = 'cairn.rust-item-configuration.v1';
export const KERNEL_PROOF_RECEIPT_V2_FORMAT = 'mneme-kernel-proof-receipt/v2';

export const BINDING_DOMAIN_V1 = 'mneme.traceability-pilot.obligation-binding.v1';
export const RECEIPT_DOMAIN_V1 = 'mneme.traceability-pilot.receipt.v1';
export const ITEM_NORMALIZED_DOMAIN_V1 = 'mneme.traceability-pilot.rust-item-tokens.v1';

export const MAX_RUST_SOURCE_BYTES = 1024 * 1024; // 1 MiB cap matching Cairn #2
const DEFAULT_MANIFEST_REL = '.cairn/traceability/pilot-manifest.json';
const DEFAULT_RECEIPT_REL = '.cairn/traceability/pilot-receipt.json';
const EXPECTED_ANCHOR_KIND = 'rust_item_v1';
const EXPECTED_EVIDENCE_CLASS = 'structural_linkage';
const EXPECTED_EVIDENCE_TIER = 'structural_linkage';
const EXPECTED_LEAN_VERSION = '4.35.0';
const ALLOWED_AXIOMS = new Set(['propext', 'Classical.choice', 'Quot.sound']);
const FORBIDDEN_LEAN = /(?<![.\w'])(sorry|admit|axiom|native_decide|unsafe|opaque|implemented_by|extern)(?![\w'])/;
const ED25519_SPKI_PREFIX = Buffer.from('302a300506032b6570032100', 'hex');

// ---------------------------------------------------------------------------
// Hashing & canonical JSON (Cairn/Octet BLAKE3 + SHA-256 + RFC 6962 Merkle)
// ---------------------------------------------------------------------------

export function sha256Hex(input) {
  return createHash('sha256').update(input).digest('hex');
}

const BLAKE3_IV = new Uint32Array([
  0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
  0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
]);
const BLAKE3_MSG_PERM = [2, 6, 3, 10, 7, 0, 4, 13, 1, 11, 12, 5, 9, 14, 15, 8];
const BLAKE3_CHUNK_START = 1;
const BLAKE3_CHUNK_END = 2;
const BLAKE3_PARENT = 4;
const BLAKE3_ROOT = 8;
const BLAKE3_BLOCK_LEN = 64;
const BLAKE3_CHUNK_LEN = 1024;

function rotr32(x, n) {
  return (x >>> n) | (x << (32 - n));
}

function blake3G(s, a, b, c, d, mx, my) {
  s[a] = (s[a] + s[b] + mx) | 0;
  s[d] = rotr32(s[d] ^ s[a], 16);
  s[c] = (s[c] + s[d]) | 0;
  s[b] = rotr32(s[b] ^ s[c], 12);
  s[a] = (s[a] + s[b] + my) | 0;
  s[d] = rotr32(s[d] ^ s[a], 8);
  s[c] = (s[c] + s[d]) | 0;
  s[b] = rotr32(s[b] ^ s[c], 7);
}

function blake3Round(s, m) {
  blake3G(s, 0, 4, 8, 12, m[0], m[1]);
  blake3G(s, 1, 5, 9, 13, m[2], m[3]);
  blake3G(s, 2, 6, 10, 14, m[4], m[5]);
  blake3G(s, 3, 7, 11, 15, m[6], m[7]);
  blake3G(s, 0, 5, 10, 15, m[8], m[9]);
  blake3G(s, 1, 6, 11, 12, m[10], m[11]);
  blake3G(s, 2, 7, 8, 13, m[12], m[13]);
  blake3G(s, 3, 4, 9, 14, m[14], m[15]);
}

function blake3Compress(cv, blockWords, counter, blockLen, flags) {
  const s = new Uint32Array(16);
  s.set(cv, 0);
  s[8] = BLAKE3_IV[0];
  s[9] = BLAKE3_IV[1];
  s[10] = BLAKE3_IV[2];
  s[11] = BLAKE3_IV[3];
  s[12] = Number(counter & 0xffffffffn);
  s[13] = Number((counter >> 32n) & 0xffffffffn);
  s[14] = blockLen >>> 0;
  s[15] = flags >>> 0;

  let m = Uint32Array.from(blockWords);
  for (let round = 0; round < 7; round += 1) {
    blake3Round(s, m);
    if (round < 6) {
      const next = new Uint32Array(16);
      for (let i = 0; i < 16; i += 1) next[i] = m[BLAKE3_MSG_PERM[i]];
      m = next;
    }
  }
  for (let i = 0; i < 8; i += 1) {
    s[i] ^= s[i + 8];
    s[i + 8] ^= cv[i];
  }
  return s;
}

function bytesToWords16(bytes) {
  const words = new Uint32Array(16);
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  for (let i = 0; i < 16; i += 1) {
    words[i] = view.getUint32(i * 4, true);
  }
  return words;
}

function words8ToBytes(words) {
  const out = Buffer.allocUnsafe(32);
  for (let i = 0; i < 8; i += 1) {
    out.writeUInt32LE(words[i] >>> 0, i * 4);
  }
  return out;
}

function blake3Output(cv, blockWords, counter, blockLen, flags) {
  return {
    chainingValue() {
      return blake3Compress(cv, blockWords, counter, blockLen, flags).subarray(0, 8);
    },
    rootBytes() {
      return words8ToBytes(blake3Compress(cv, blockWords, 0n, blockLen, flags | BLAKE3_ROOT));
    },
  };
}

function blake3ParentOutput(leftCv, rightCv) {
  const blockWords = new Uint32Array(16);
  blockWords.set(leftCv, 0);
  blockWords.set(rightCv, 8);
  return blake3Output(BLAKE3_IV, blockWords, 0n, BLAKE3_BLOCK_LEN, BLAKE3_PARENT);
}

/** Compute the 32-byte BLAKE3 digest of `input` (Buffer, Uint8Array, or UTF-8 string). */
export function blake3(input) {
  const data = Buffer.isBuffer(input)
    ? input
    : typeof input === 'string'
      ? Buffer.from(input, 'utf8')
      : Buffer.from(input);
  const cvStack = [];
  let chunkCv = Uint32Array.from(BLAKE3_IV);
  let chunkCounter = 0n;
  let block = Buffer.alloc(BLAKE3_BLOCK_LEN);
  let blockLen = 0;
  let blocksCompressed = 0;

  const chunkOutput = () => {
    const padded = Buffer.alloc(BLAKE3_BLOCK_LEN);
    block.copy(padded, 0, 0, blockLen);
    let flags = BLAKE3_CHUNK_END;
    if (blocksCompressed === 0) flags |= BLAKE3_CHUNK_START;
    return blake3Output(chunkCv, bytesToWords16(padded), chunkCounter, blockLen, flags);
  };

  let offset = 0;
  while (offset < data.length) {
    if (blocksCompressed * BLAKE3_BLOCK_LEN + blockLen === BLAKE3_CHUNK_LEN) {
      let finishedCv = chunkOutput().chainingValue();
      let totalChunks = chunkCounter + 1n;
      while ((totalChunks & 1n) === 0n) {
        finishedCv = blake3ParentOutput(cvStack.pop(), finishedCv).chainingValue();
        totalChunks >>= 1n;
      }
      cvStack.push(finishedCv);
      chunkCv = Uint32Array.from(BLAKE3_IV);
      chunkCounter += 1n;
      block = Buffer.alloc(BLAKE3_BLOCK_LEN);
      blockLen = 0;
      blocksCompressed = 0;
    }

    if (blockLen === BLAKE3_BLOCK_LEN) {
      const flags = blocksCompressed === 0 ? BLAKE3_CHUNK_START : 0;
      chunkCv = blake3Compress(chunkCv, bytesToWords16(block), chunkCounter, BLAKE3_BLOCK_LEN, flags).subarray(0, 8);
      blocksCompressed += 1;
      block = Buffer.alloc(BLAKE3_BLOCK_LEN);
      blockLen = 0;
    }

    const want = Math.min(BLAKE3_BLOCK_LEN - blockLen, data.length - offset);
    data.copy(block, blockLen, offset, offset + want);
    blockLen += want;
    offset += want;
  }

  let output = chunkOutput();
  while (cvStack.length > 0) {
    output = blake3ParentOutput(cvStack.pop(), output.chainingValue());
  }
  return output.rootBytes();
}

export function blake3Hex(input) {
  return blake3(input).toString('hex');
}

export function isBlake3Hex(value) {
  return typeof value === 'string' && /^[0-9a-f]{64}$/.test(value);
}

/** Deterministic sorted-key JSON serialization matching Octet's canonical_json. */
export function canonicalJson(value) {
  if (value === null || typeof value !== 'object') {
    return JSON.stringify(value);
  }
  if (Array.isArray(value)) {
    return `[${value.map((item) => canonicalJson(item)).join(',')}]`;
  }
  const keys = Object.keys(value).sort();
  return `{${keys
    .filter((key) => value[key] !== undefined)
    .map((key) => `${JSON.stringify(key)}:${canonicalJson(value[key])}`)
    .join(',')}}`;
}

/** Domain-separated BLAKE3 digest (`domain \0 bytes`). */
export function domainHashBytes(domain, bytes) {
  const payload = Buffer.isBuffer(bytes) ? bytes : Buffer.from(bytes);
  return blake3Hex(Buffer.concat([Buffer.from(domain, 'utf8'), Buffer.from([0]), payload]));
}

/** Domain-separated BLAKE3 digest over canonical JSON. */
export function domainHashJson(domain, value) {
  return domainHashBytes(domain, Buffer.from(canonicalJson(value), 'utf8'));
}

/**
 * Deterministic RFC 6962 / Crosby-Wallach BLAKE3 Merkle root matching
 * `mneme-core/scripts/verify-kernel-proofs.mjs` byte-for-byte.
 */
export function computeSourceTreeMerkleRoot(entries) {
  if (entries.length === 0) return blake3(Buffer.alloc(0));
  const sorted = [...entries].sort((a, b) => (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0));
  const peaks = [];
  for (const [relPath, bytes] of sorted) {
    const pathBuf = Buffer.from(relPath, 'utf8');
    const contentBuf = Buffer.isBuffer(bytes) ? bytes : Buffer.from(bytes);
    const leafInput = Buffer.concat([Buffer.from([0x00]), pathBuf, Buffer.from([0x00]), contentBuf]);
    let cur = blake3(leafInput);
    let size = 1n;
    while (peaks.length > 0 && peaks[peaks.length - 1].size === size) {
      const left = peaks.pop().digest;
      cur = blake3(Buffer.concat([Buffer.from([0x01]), left, cur]));
      size *= 2n;
    }
    peaks.push({ size, digest: cur });
  }
  let acc = peaks.pop().digest;
  while (peaks.length > 0) {
    const left = peaks.pop().digest;
    acc = blake3(Buffer.concat([Buffer.from([0x01]), left, acc]));
  }
  return acc;
}

export async function computeKernelSourceTreeBlake3(coreRoot) {
  const kernelSrc = path.join(coreRoot, 'crates', 'mneme-kernel', 'src');
  const rsFiles = (await readdir(kernelSrc)).filter((name) => name.endsWith('.rs')).sort();
  const entries = [];
  for (const file of rsFiles) {
    const rel = `crates/mneme-kernel/src/${file}`;
    entries.push([rel, await readFile(path.join(kernelSrc, file))]);
  }
  for (const rel of ['proofs/kernel/MnemeKernel.lean', 'proofs/kernel/inventory.json']) {
    entries.push([rel, await readFile(path.join(coreRoot, rel))]);
  }
  return computeSourceTreeMerkleRoot(entries).toString('hex');
}

// ---------------------------------------------------------------------------
// Preserves binary encoding & Ed25519 verification for proof receipts (v2)
// ---------------------------------------------------------------------------

const TAG_FALSE = 0x80;
const TAG_TRUE = 0x81;
const TAG_END = 0x84;
const TAG_INTEGER = 0xb0;
const TAG_STRING = 0xb1;
const TAG_BYTESTRING = 0xb2;
const TAG_SYMBOL = 0xb3;
const TAG_RECORD = 0xb4;
const TAG_SEQUENCE = 0xb5;
const TAG_DICTIONARY = 0xb7;

function encodeVarint(value) {
  let v = BigInt(value);
  const out = [];
  while (true) {
    let byte = Number(v & 0x7fn);
    v >>= 7n;
    if (v !== 0n) byte |= 0x80;
    out.push(byte);
    if (v === 0n) break;
  }
  return Buffer.from(out);
}

function encodeSignedIntBytes(value) {
  let v = BigInt(value);
  if (v === 0n) return Buffer.alloc(0);
  const bytes = [];
  if (v > 0n) {
    while (v > 0n) {
      bytes.push(Number(v & 0xffn));
      v >>= 8n;
    }
    if ((bytes[bytes.length - 1] & 0x80) !== 0) bytes.push(0x00);
  } else {
    while (v < -1n) {
      bytes.push(Number(v & 0xffn));
      v >>= 8n;
    }
    bytes.push(Number(v & 0xffn));
    if ((bytes[bytes.length - 1] & 0x80) === 0) bytes.push(0xff);
  }
  bytes.reverse();
  return Buffer.from(bytes);
}

const pSym = (text) => ({ kind: 'symbol', value: text });
const pStr = (text) => ({ kind: 'string', value: text });
const pInt = (num) => ({ kind: 'integer', value: num });
const pSeq = (items) => ({ kind: 'sequence', value: items });
const pDict = (entries) => ({ kind: 'dictionary', value: entries });
const pRec = (label, fields) => ({ kind: 'record', label, fields });

export function encodePreserves(val) {
  switch (val.kind) {
    case 'bool':
      return Buffer.from([val.value ? TAG_TRUE : TAG_FALSE]);
    case 'integer': {
      const payload = encodeSignedIntBytes(val.value);
      return Buffer.concat([Buffer.from([TAG_INTEGER]), encodeVarint(payload.length), payload]);
    }
    case 'string': {
      const payload = Buffer.from(val.value, 'utf8');
      return Buffer.concat([Buffer.from([TAG_STRING]), encodeVarint(payload.length), payload]);
    }
    case 'bytes': {
      const payload = Buffer.isBuffer(val.value) ? val.value : Buffer.from(val.value);
      return Buffer.concat([Buffer.from([TAG_BYTESTRING]), encodeVarint(payload.length), payload]);
    }
    case 'symbol': {
      const payload = Buffer.from(val.value, 'utf8');
      return Buffer.concat([Buffer.from([TAG_SYMBOL]), encodeVarint(payload.length), payload]);
    }
    case 'sequence':
      return Buffer.concat([Buffer.from([TAG_SEQUENCE]), ...val.value.map(encodePreserves), Buffer.from([TAG_END])]);
    case 'record':
      return Buffer.concat([
        Buffer.from([TAG_RECORD]),
        encodePreserves(val.label),
        ...val.fields.map(encodePreserves),
        Buffer.from([TAG_END]),
      ]);
    case 'dictionary': {
      const encoded = val.value.map(([k, v]) => [encodePreserves(k), encodePreserves(v)]);
      encoded.sort((a, b) => Buffer.compare(a[0], b[0]));
      const parts = [Buffer.from([TAG_DICTIONARY])];
      for (const [kb, vb] of encoded) parts.push(kb, vb);
      parts.push(Buffer.from([TAG_END]));
      return Buffer.concat(parts);
    }
    default:
      throw new Error(`unsupported Preserves kind: ${val.kind}`);
  }
}

export function encodeKernelProofReceiptV2Preserves(receipt) {
  const artifact = receipt.proofArtifact ?? {};
  const axioms = [...(receipt.axioms ?? [])].sort();
  return encodePreserves(
    pRec(pSym('mneme-kernel-proof-receipt-v2'), [
      pDict([
        [pSym('artifact-digest-blake3'), pStr(String(artifact.artifactDigestBlake3 ?? ''))],
        [pSym('axioms'), pSeq(axioms.map(pStr))],
        [pSym('checker'), pStr(String(artifact.checker ?? ''))],
        [pSym('format'), pStr(String(receipt.format ?? ''))],
        [pSym('kernel-functions'), pInt(receipt.kernelFunctions ?? 0)],
        [pSym('lean'), pStr(String(receipt.lean ?? ''))],
        [pSym('replayed-constants'), pInt(artifact.constants ?? 0)],
        [pSym('replayed-theorems'), pInt(artifact.replayedTheorems ?? 0)],
        [pSym('source-tree-blake3'), pStr(String(receipt.sourceTreeBlake3 ?? ''))],
        [pSym('theorems'), pInt(receipt.theorems ?? 0)],
        [pSym('translation-sha256'), pStr(String(receipt.translationSha256 ?? ''))],
        [pSym('verdict'), pSym(String(receipt.verdict ?? ''))],
        [pSym('version'), pInt(receipt.version ?? 0)],
      ]),
    ]),
  );
}

export function verifyEd25519Signature(payload, publicKeyHex, signatureHex) {
  if (!/^[0-9a-f]{64}$/i.test(publicKeyHex) || !/^[0-9a-f]{128}$/i.test(signatureHex)) {
    return false;
  }
  const spki = Buffer.concat([ED25519_SPKI_PREFIX, Buffer.from(publicKeyHex, 'hex')]);
  const publicKey = createPublicKey({ key: spki, format: 'der', type: 'spki' });
  return cryptoVerify(null, payload, publicKey, Buffer.from(signatureHex, 'hex'));
}

// ---------------------------------------------------------------------------
// Path safety
// ---------------------------------------------------------------------------

function assertSafeRelativePath(relPath, label) {
  if (typeof relPath !== 'string' || relPath.length === 0 || relPath.length > 4096) {
    throw new Error(`${label}: invalid relative path`);
  }
  if (relPath.startsWith('/') || relPath.includes('\0') || relPath.includes('\\')) {
    throw new Error(`${label}: unsafe path "${relPath}"`);
  }
  const segments = relPath.split('/');
  if (segments.some((seg) => seg === '' || seg === '.' || seg === '..')) {
    throw new Error(`${label}: non-canonical or traversal path "${relPath}"`);
  }
}

// ---------------------------------------------------------------------------
// Native OpenSpec obligation parser (matching Mneme #1 projection.rs exactly)
// ---------------------------------------------------------------------------

export function parseNativeOpenSpecObligations(specBytes, specPath, specName) {
  const bytes = Buffer.isBuffer(specBytes) ? specBytes : Buffer.from(specBytes, 'utf8');
  const text = bytes.toString('utf8');
  const sourceSha256 = sha256Hex(bytes);
  const sourceBlake3 = blake3Hex(bytes);
  const lines = text.split('\n');

  const lineByteOffsets = [];
  let offset = 0;
  for (let i = 0; i < lines.length; i += 1) {
    lineByteOffsets.push(offset);
    offset += Buffer.byteLength(lines[i], 'utf8') + (i + 1 < lines.length ? 1 : 0);
  }

  const rawEntries = [];
  let currentRequirement = null;
  let currentRequirementId = null;

  for (let i = 0; i < lines.length; i += 1) {
    const rawLine = lines[i].endsWith('\r') ? lines[i].slice(0, -1) : lines[i];
    if (rawLine.startsWith('### Requirement: ')) {
      const title = rawLine.slice('### Requirement: '.length).trim();
      const id = `baseline:${specName}#requirement:${title}`;
      currentRequirement = title;
      currentRequirementId = id;
      rawEntries.push({
        id,
        kind: 'requirement',
        title,
        parent_requirement: null,
        parent_requirement_id: null,
        heading: rawLine,
        lineIndex: i,
        level: 3,
      });
    } else if (rawLine.startsWith('#### Scenario: ')) {
      const title = rawLine.slice('#### Scenario: '.length).trim();
      if (!currentRequirement) {
        throw new Error(`${specPath}:${i + 1}: scenario before requirement`);
      }
      const id = `baseline:${specName}#requirement:${currentRequirement}/scenario:${title}`;
      rawEntries.push({
        id,
        kind: 'scenario',
        title,
        parent_requirement: currentRequirement,
        parent_requirement_id: currentRequirementId,
        heading: rawLine,
        lineIndex: i,
        level: 4,
      });
    }
  }

  const byId = new Map();
  for (let idx = 0; idx < rawEntries.length; idx += 1) {
    const entry = rawEntries[idx];
    const startByte = lineByteOffsets[entry.lineIndex];
    let endByte = bytes.length;
    for (let nextLine = entry.lineIndex + 1; nextLine < lines.length; nextLine += 1) {
      const candidate = lines[nextLine].endsWith('\r') ? lines[nextLine].slice(0, -1) : lines[nextLine];
      if (/^#{2,4}\s+/.test(candidate)) {
        endByte = lineByteOffsets[nextLine];
        break;
      }
    }
    const sectionBytes = bytes.subarray(startByte, endByte);
    const identitySha256 = sha256Hex(Buffer.from(`${entry.id}\0${entry.heading}`, 'utf8'));
    const versionSha256 = sha256Hex(
      Buffer.from(`mneme-openspec-obligation-version-v1\0${identitySha256}\0${sourceSha256}`, 'utf8'),
    );
    if (byId.has(entry.id)) {
      throw new Error(`${specPath}: duplicate native obligation "${entry.id}"`);
    }
    byId.set(entry.id, {
      id: entry.id,
      kind: entry.kind,
      title: entry.title,
      parent_requirement: entry.parent_requirement,
      parent_requirement_id: entry.parent_requirement_id,
      source_path: specPath,
      source_sha256: sourceSha256,
      source_blake3: sourceBlake3,
      identity_sha256: identitySha256,
      version_sha256: versionSha256,
      section_start_byte: startByte,
      section_end_byte: endByte,
      section_blake3: blake3Hex(sectionBytes),
      start_line: entry.lineIndex + 1,
    });
  }
  return { sourceSha256, sourceBlake3, obligations: byId };
}

// ---------------------------------------------------------------------------
// Saved-byte Rust item parser & comment/whitespace-invariant token normalizer
// ---------------------------------------------------------------------------

/**
 * Lex Rust source into tokens with UTF-8 byte spans while skipping comments
 * and whitespace (preserving exact string, raw-string, and char literals).
 */
export function lexRustTokens(sourceText) {
  const bytes = Buffer.from(sourceText, 'utf8');
  const tokens = [];
  let charIdx = 0;
  let byteOffset = 0;
  const len = sourceText.length;

  const advance = (count) => {
    const slice = sourceText.slice(charIdx, charIdx + count);
    charIdx += count;
    byteOffset += Buffer.byteLength(slice, 'utf8');
  };

  while (charIdx < len) {
    const ch = sourceText[charIdx];

    // Whitespace
    if (/\s/.test(ch)) {
      advance(1);
      continue;
    }

    // Line comment
    if (ch === '/' && sourceText[charIdx + 1] === '/') {
      const nl = sourceText.indexOf('\n', charIdx + 2);
      advance(nl < 0 ? len - charIdx : nl - charIdx);
      continue;
    }

    // Nested block comment
    if (ch === '/' && sourceText[charIdx + 1] === '*') {
      let depth = 1;
      let cursor = charIdx + 2;
      while (cursor < len && depth > 0) {
        if (sourceText[cursor] === '/' && sourceText[cursor + 1] === '*') {
          depth += 1;
          cursor += 2;
        } else if (sourceText[cursor] === '*' && sourceText[cursor + 1] === '/') {
          depth -= 1;
          cursor += 2;
        } else {
          cursor += 1;
        }
      }
      if (depth !== 0) throw new Error('unterminated Rust block comment');
      advance(cursor - charIdx);
      continue;
    }

    const startByte = byteOffset;
    const startChar = charIdx;

    // Raw string literal: r"...", r#"..."#, br#"..."#
    const rawMatch = /^[bc]?r(#*)"/.exec(sourceText.slice(charIdx));
    if (rawMatch && (charIdx === 0 || !/[A-Za-z0-9_]/.test(sourceText[charIdx - 1]))) {
      const closing = `"${rawMatch[1]}`;
      const endPos = sourceText.indexOf(closing, charIdx + rawMatch[0].length);
      if (endPos < 0) throw new Error('unterminated Rust raw string literal');
      const endChar = endPos + closing.length;
      advance(endChar - charIdx);
      tokens.push({ kind: 'lit', text: sourceText.slice(startChar, endChar), startByte, endByte: byteOffset });
      continue;
    }

    // Plain/byte string literal
    if (ch === '"' || ((ch === 'b' || ch === 'c') && sourceText[charIdx + 1] === '"' && (charIdx === 0 || !/[A-Za-z0-9_]/.test(sourceText[charIdx - 1])))) {
      let cursor = ch === '"' ? charIdx + 1 : charIdx + 2;
      while (cursor < len && sourceText[cursor] !== '"') {
        cursor += sourceText[cursor] === '\\' ? 2 : 1;
      }
      if (cursor >= len) throw new Error('unterminated Rust string literal');
      const endChar = cursor + 1;
      advance(endChar - charIdx);
      tokens.push({ kind: 'lit', text: sourceText.slice(startChar, endChar), startByte, endByte: byteOffset });
      continue;
    }

    // Char or byte-char literal (distinguished from lifetimes `'a`)
    const charLitMatch = /^b?'(?:\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F]{1,6}\}|[^\n])|[^\\'\n])'/.exec(
      sourceText.slice(charIdx),
    );
    if (charLitMatch) {
      advance(charLitMatch[0].length);
      tokens.push({ kind: 'lit', text: charLitMatch[0], startByte, endByte: byteOffset });
      continue;
    }

    // Lifetime `'ident`
    if (ch === '\'' && /[A-Za-z_]/.test(sourceText[charIdx + 1] ?? '')) {
      let cursor = charIdx + 1;
      while (cursor < len && /[A-Za-z0-9_]/.test(sourceText[cursor])) cursor += 1;
      advance(cursor - charIdx);
      tokens.push({ kind: 'lifetime', text: sourceText.slice(startChar, cursor), startByte, endByte: byteOffset });
      continue;
    }

    // Identifier / keyword
    if (/[A-Za-z_]/.test(ch)) {
      let cursor = charIdx + 1;
      while (cursor < len && /[A-Za-z0-9_]/.test(sourceText[cursor])) cursor += 1;
      advance(cursor - charIdx);
      tokens.push({ kind: 'ident', text: sourceText.slice(startChar, cursor), startByte, endByte: byteOffset });
      continue;
    }

    // Numeric literal
    if (/[0-9]/.test(ch)) {
      let cursor = charIdx + 1;
      while (cursor < len && /[A-Za-z0-9_.]/.test(sourceText[cursor])) cursor += 1;
      advance(cursor - charIdx);
      tokens.push({ kind: 'num', text: sourceText.slice(startChar, cursor), startByte, endByte: byteOffset });
      continue;
    }

    // Multi-char punctuation
    const two = sourceText.slice(charIdx, charIdx + 2);
    const three = sourceText.slice(charIdx, charIdx + 3);
    if (['..=', '<<=', '>>='].includes(three)) {
      advance(3);
      tokens.push({ kind: 'punct', text: three, startByte, endByte: byteOffset });
      continue;
    }
    if (['::', '->', '=>', '==', '!=', '<=', '>=', '&&', '||', '+=', '-=', '*=', '/=', '%=', '&=', '|=', '^=', '<<', '>>', '..'].includes(two)) {
      advance(2);
      tokens.push({ kind: 'punct', text: two, startByte, endByte: byteOffset });
      continue;
    }

    // Single-char punctuation
    advance(1);
    tokens.push({ kind: 'punct', text: ch, startByte, endByte: byteOffset });
  }

  return { bytes, tokens };
}

/**
 * Parse a bounded Rust source file and locate a unique top-level `pub fn <name>`.
 * Separates raw source bytes (`source_file_blake3`, `raw_item_blake3`) from
 * comment/whitespace-invariant token identity (`normalized_item_blake3`).
 */
export function parseRustPublicFn(sourceBytes, itemName, sourcePath) {
  const bytes = Buffer.isBuffer(sourceBytes) ? sourceBytes : Buffer.from(sourceBytes, 'utf8');
  if (bytes.length > MAX_RUST_SOURCE_BYTES) {
    throw new Error(`${sourcePath}: exceeds ${MAX_RUST_SOURCE_BYTES}-byte saved-source cap`);
  }
  const sourceText = bytes.toString('utf8');
  const { tokens } = lexRustTokens(sourceText);
  const matches = [];

  let braceDepth = 0;
  let i = 0;
  while (i < tokens.length) {
    const tok = tokens[i];
    if (braceDepth === 0) {
      // Track any contiguous outer attributes (`#[...]`) immediately preceding an item
      let attrStartIdx = i;
      let cursor = i;
      while (
        cursor + 1 < tokens.length
        && tokens[cursor].text === '#'
        && tokens[cursor + 1].text === '['
      ) {
        cursor += 2;
        let bracketDepth = 1;
        while (cursor < tokens.length && bracketDepth > 0) {
          if (tokens[cursor].text === '[') bracketDepth += 1;
          else if (tokens[cursor].text === ']') bracketDepth -= 1;
          cursor += 1;
        }
      }

      // Check for `pub` [optional `( ... )`] [optional `const`/`unsafe`/`async`] `fn` `<itemName>`
      if (cursor < tokens.length && tokens[cursor].kind === 'ident' && tokens[cursor].text === 'pub') {
        let scan = cursor + 1;
        if (scan < tokens.length && tokens[scan].text === '(') {
          let pDepth = 1;
          scan += 1;
          while (scan < tokens.length && pDepth > 0) {
            if (tokens[scan].text === '(') pDepth += 1;
            else if (tokens[scan].text === ')') pDepth -= 1;
            scan += 1;
          }
        }
        while (scan < tokens.length && ['const', 'async', 'unsafe'].includes(tokens[scan].text)) {
          scan += 1;
        }
        if (
          scan + 1 < tokens.length
          && tokens[scan].kind === 'ident'
          && tokens[scan].text === 'fn'
          && tokens[scan + 1].kind === 'ident'
        ) {
          const foundName = tokens[scan + 1].text;
          // Advance to body `{ ... }`
          let bodyCursor = scan + 2;
          while (bodyCursor < tokens.length && tokens[bodyCursor].text !== '{' && tokens[bodyCursor].text !== ';') {
            bodyCursor += 1;
          }
          if (bodyCursor < tokens.length && tokens[bodyCursor].text === '{') {
            let fnDepth = 1;
            bodyCursor += 1;
            while (bodyCursor < tokens.length && fnDepth > 0) {
              if (tokens[bodyCursor].text === '{') fnDepth += 1;
              else if (tokens[bodyCursor].text === '}') fnDepth -= 1;
              bodyCursor += 1;
            }
            if (fnDepth !== 0) {
              throw new Error(`${sourcePath}: unbalanced braces in pub fn ${foundName}`);
            }
            const endIdx = bodyCursor - 1;
            if (foundName === itemName) {
              const itemTokens = tokens.slice(attrStartIdx, endIdx + 1);
              const startByte = itemTokens[0].startByte;
              const endByte = itemTokens[itemTokens.length - 1].endByte;
              const rawSlice = bytes.subarray(startByte, endByte);
              const normalizedStream = itemTokens.map((t) => t.text).join(' ');
              matches.push({
                source_path: sourcePath,
                source_file_blake3: blake3Hex(bytes),
                item_kind: 'fn',
                item_name: itemName,
                start_byte: startByte,
                end_byte: endByte,
                raw_item_blake3: blake3Hex(rawSlice),
                normalized_item_blake3: domainHashBytes(
                  ITEM_NORMALIZED_DOMAIN_V1,
                  Buffer.from(normalizedStream, 'utf8'),
                ),
                token_count: itemTokens.length,
              });
            }
            i = endIdx + 1;
            continue;
          }
        }
      }
    }

    if (tok.text === '{') braceDepth += 1;
    else if (tok.text === '}') braceDepth = Math.max(0, braceDepth - 1);
    i += 1;
  }

  if (matches.length === 0) {
    return { status: 'missing', reason: `${sourcePath}: pub fn \`${itemName}\` not found` };
  }
  if (matches.length > 1) {
    return {
      status: 'ambiguous',
      reason: `${sourcePath}: pub fn \`${itemName}\` matched ${matches.length} declarations`,
    };
  }
  return { status: 'found', item: matches[0] };
}

// ---------------------------------------------------------------------------
// Lean theorem parser (matching mneme-core/scripts/verify-kernel-proofs.mjs)
// ---------------------------------------------------------------------------

export function stripLean(text) {
  let out = '';
  let index = 0;
  let depth = 0;
  while (index < text.length) {
    const two = text.slice(index, index + 2);
    if (depth > 0) {
      if (two === '/-') { depth += 1; index += 2; }
      else if (two === '-/') { depth -= 1; index += 2; }
      else { if (text[index] === '\n') out += '\n'; index += 1; }
    } else if (two === '/-') { depth = 1; index += 2; }
    else if (two === '--') {
      while (index < text.length && text[index] !== '\n') index += 1;
    } else if (text[index] === '"') {
      index += 1;
      while (index < text.length && text[index] !== '"') {
        index += text[index] === '\\' ? 2 : 1;
      }
      index += 1;
      out += '""';
    } else { out += text[index]; index += 1; }
  }
  return out;
}

export function theoremStatements(text) {
  const statements = new Map();
  const namespaces = [];
  const lines = stripLean(text).split('\n');
  for (let index = 0; index < lines.length; index += 1) {
    const line = lines[index];
    const opened = /^namespace\s+(\S+)/.exec(line);
    if (opened) { namespaces.push(opened[1]); continue; }
    const closed = /^end\s+(\S+)/.exec(line);
    if (closed && namespaces.at(-1) === closed[1]) { namespaces.pop(); continue; }
    const declared = /^(?:@\[[^\]]*\]\s*)*(private\s+|protected\s+)?(?:theorem|lemma)\s+([^\s:({\[]+)/.exec(line);
    if (!declared || declared[1]) continue;
    let body = line.slice(declared.index + declared[0].length);
    let cursor = index;
    while (!/:=/.test(body) && cursor + 1 < lines.length) {
      cursor += 1;
      body += `\n${lines[cursor]}`;
    }
    const proofStart = body.search(/:=\s*(by\b|$)/m);
    const statement = (proofStart >= 0 ? body.slice(0, proofStart) : body.split(':=')[0]).replace(/\s+/g, ' ').trim();
    statements.set([...namespaces, declared[2]].join('.'), statement);
  }
  return statements;
}

async function countKernelPublicFunctions(coreRoot) {
  const source = path.join(coreRoot, 'crates', 'mneme-kernel', 'src');
  const functions = [];
  for (const file of (await readdir(source)).sort()) {
    if (!file.endsWith('.rs') || file === 'lib.rs') continue;
    const text = await readFile(path.join(source, file), 'utf8');
    for (const match of text.matchAll(/^pub fn ([a-z0-9_]+)/gm)) {
      functions.push(`${file.slice(0, -3)}::${match[1]}`);
    }
  }
  return functions;
}

// ---------------------------------------------------------------------------
// Upstream producer availability probes (never fake missing tools)
// ---------------------------------------------------------------------------

function resolveExecutable(name, explicitPath) {
  if (explicitPath !== undefined) {
    if (!explicitPath) return null;
    try {
      accessSync(explicitPath, fsConstants.X_OK);
      return explicitPath;
    } catch {
      return null;
    }
  }
  const which = spawnSync('which', [name], { encoding: 'utf8' });
  if (which.status === 0 && which.stdout.trim()) return which.stdout.trim().split('\n')[0];
  return null;
}

export function probeProducers(options = {}) {
  // 1. Cairn #2 (`cairn.content-bound-trace-index.v2` / `rust_item_v1`)
  const cairnBin = resolveExecutable('cairn', options.cairnPath);
  let cairn;
  if (!cairnBin) {
    cairn = {
      name: 'cairn',
      required_capability: 'cairn.content-bound-trace-index.v2 (rust_item_v1)',
      status: 'unavailable',
      executable: null,
      reason: 'cairn executable not found on PATH',
    };
  } else {
    const help = spawnSync(cairnBin, ['--help'], { encoding: 'utf8', maxBuffer: 4 * 1024 * 1024 });
    const text = `${help.stdout ?? ''}\n${help.stderr ?? ''}`;
    const hasPreviousIndex = text.includes('--previous-index');
    if (hasPreviousIndex) {
      cairn = {
        name: 'cairn',
        required_capability: 'cairn.content-bound-trace-index.v2 (rust_item_v1)',
        status: 'available',
        executable: cairnBin,
        reason: 'cairn CLI exposes structural trace-index v2 flags (--previous-index)',
      };
    } else {
      cairn = {
        name: 'cairn',
        required_capability: 'cairn.content-bound-trace-index.v2 (rust_item_v1)',
        status: 'unavailable',
        executable: cairnBin,
        reason: 'installed cairn binary predates OnixResearch/cairn#2 (lacks rust_item_v1 / --previous-index v2 trace-index support)',
      };
    }
  }

  // 2. Octet #30 (`cargo-octet octet requirements check/verify` with `structural_linkage`)
  const octetBin = resolveExecutable('cargo-octet', options.octetPath);
  let octet;
  if (!octetBin) {
    octet = {
      name: 'cargo-octet',
      required_capability: 'octet-structural-linkage-profiles/v1 (requirements check/verify)',
      status: 'unavailable',
      executable: null,
      reason: 'cargo-octet executable not found on PATH',
    };
  } else {
    const help = spawnSync(octetBin, ['--help'], { encoding: 'utf8', maxBuffer: 4 * 1024 * 1024 });
    const text = `${help.stdout ?? ''}\n${help.stderr ?? ''}`;
    if (text.includes('requirements check') || text.includes('structural_linkage')) {
      octet = {
        name: 'cargo-octet',
        required_capability: 'octet-structural-linkage-profiles/v1 (requirements check/verify)',
        status: 'available',
        executable: octetBin,
        reason: 'cargo-octet exposes requirements check/verify structural-linkage intake',
      };
    } else {
      octet = {
        name: 'cargo-octet',
        required_capability: 'octet-structural-linkage-profiles/v1 (requirements check/verify)',
        status: 'unavailable',
        executable: octetBin,
        reason: 'pinned cargo-octet in flake.nix (2bdd5819) predates OnixResearch/octet#30 / PR #46 (lacks requirements check/verify structural_linkage intake)',
      };
    }
  }

  // 3. Engine kernel proof gate (`charon`, `aeneas`, `lean 4.35.0` on x86_64-linux)
  const charonBin = resolveExecutable('charon', options.charonPath);
  const aeneasBin = resolveExecutable('aeneas', options.aeneasPath);
  const leanBin = resolveExecutable('lean', options.leanPath);
  const missingProofTools = [];
  if (!charonBin) missingProofTools.push('charon');
  if (!aeneasBin) missingProofTools.push('aeneas');
  if (!leanBin) missingProofTools.push('lean');
  const proofGate = missingProofTools.length === 0
    ? {
      name: 'mneme-core-proof-gate',
      required_capability: `just proofs (${EXPECTED_LEAN_VERSION} on x86_64-linux)`,
      status: 'available',
      executable: leanBin,
      reason: 'charon, aeneas, and lean are present on PATH',
    }
    : {
      name: 'mneme-core-proof-gate',
      required_capability: `just proofs (${EXPECTED_LEAN_VERSION} on x86_64-linux)`,
      status: 'unavailable',
      executable: null,
      reason: `missing proof-gate tool(s) on PATH: ${missingProofTools.join(', ')} (must run explicitly via just proofs on x86_64-linux; nix flake check does not substitute)`,
    };

  return { cairn, octet, proof_gate: proofGate };
}

// ---------------------------------------------------------------------------
// Core source resolution (strictly pinned unless test supplies coreRoot)
// ---------------------------------------------------------------------------

export async function resolvePinnedCoreRoot(repoRoot, options = {}) {
  const pin = await readPin(repoRoot);
  if (options.coreRoot) {
    const resolved = path.resolve(options.coreRoot);
    const stat = await lstat(resolved).catch(() => null);
    if (!stat || !stat.isDirectory()) {
      throw new Error(`core root does not exist or is not a directory: ${resolved}`);
    }
    return { pin, coreRoot: resolved, resolution: 'explicit-core-root' };
  }

  const nixEval = spawnSync('nix', ['eval', '--raw', '--no-write-lock-file', '.#lib.mnemeCoreSource'], {
    cwd: repoRoot,
    encoding: 'utf8',
    maxBuffer: 16 * 1024 * 1024,
  });
  if (nixEval.error || nixEval.status !== 0) {
    throw new Error(
      `cannot resolve pinned mneme-core source via nix eval .#lib.mnemeCoreSource: ${
        nixEval.error?.message ?? nixEval.stderr?.trim() ?? 'unknown error'
      }`,
    );
  }
  const nixPath = nixEval.stdout.trim();
  const nixHash = spawnSync('nix', ['hash', 'path', '--sri', nixPath], {
    cwd: repoRoot,
    encoding: 'utf8',
  });
  if (nixHash.error || nixHash.status !== 0) {
    throw new Error(`cannot hash pinned mneme-core source ${nixPath}`);
  }
  const actualNarHash = nixHash.stdout.trim();
  if (actualNarHash !== pin.narHash) {
    throw new Error(`pinned mneme-core NAR hash mismatch: expected ${pin.narHash}, actual ${actualNarHash}`);
  }
  return { pin, coreRoot: nixPath, resolution: 'nix-pinned-source' };
}

// ---------------------------------------------------------------------------
// Proof-gate receipt (`mneme-kernel-proof-receipt/v2`) verification
// ---------------------------------------------------------------------------

export async function verifyBoundProofReceipt(proofReceipt, context) {
  if (proofReceipt === null || proofReceipt === undefined) {
    return {
      status: 'missing',
      reasons: ['no retained mneme-kernel-proof-receipt/v2 supplied; structural linkage cannot substitute for proof execution'],
      changed_roles: [],
      summary: null,
    };
  }
  if (typeof proofReceipt !== 'object' || Array.isArray(proofReceipt)) {
    return {
      status: 'unsupported',
      reasons: ['proof receipt must be a JSON object'],
      changed_roles: ['proof_receipt'],
      summary: null,
    };
  }
  if (proofReceipt.format !== KERNEL_PROOF_RECEIPT_V2_FORMAT || proofReceipt.version !== 2) {
    return {
      status: 'unsupported',
      reasons: [`unsupported proof receipt format/version: ${proofReceipt.format ?? 'missing'} v${proofReceipt.version ?? '?'}`],
      changed_roles: ['proof_receipt'],
      summary: null,
    };
  }

  const reasons = [];
  const changedRoles = new Set();

  if (proofReceipt.verdict !== 'passed') {
    reasons.push(`proof receipt verdict is not passed: ${proofReceipt.verdict ?? 'missing'}`);
    changedRoles.add('proof_receipt');
  }
  if (typeof proofReceipt.lean !== 'string' || !proofReceipt.lean.includes(`version ${EXPECTED_LEAN_VERSION}`)) {
    reasons.push(`proof receipt Lean version "${proofReceipt.lean ?? 'missing'}" does not match required ${EXPECTED_LEAN_VERSION}`);
    changedRoles.add('proof_receipt');
  }

  const axioms = Array.isArray(proofReceipt.axioms) ? proofReceipt.axioms : null;
  if (!axioms || axioms.length === 0) {
    reasons.push('proof receipt is missing allowed axioms list');
    changedRoles.add('proof_receipt');
  } else {
    const disallowed = axioms.filter((a) => !ALLOWED_AXIOMS.has(a));
    if (disallowed.length > 0) {
      reasons.push(`proof receipt names disallowed Lean axioms: ${disallowed.join(', ')}`);
      changedRoles.add('proof_receipt');
    }
  }

  // Optional candidate envelope check (when packaged with candidatePin)
  if (proofReceipt.candidatePin) {
    if (proofReceipt.candidatePin.revision !== context.pin.revision) {
      reasons.push(
        `proof receipt candidate engine revision ${proofReceipt.candidatePin.revision} differs from pinned ${context.pin.revision}`,
      );
      changedRoles.add('candidate_pin');
      changedRoles.add('proof_receipt');
    }
    if (proofReceipt.candidatePin.narHash && proofReceipt.candidatePin.narHash !== context.pin.narHash) {
      reasons.push(
        `proof receipt candidate engine narHash ${proofReceipt.candidatePin.narHash} differs from pinned ${context.pin.narHash}`,
      );
      changedRoles.add('candidate_pin');
      changedRoles.add('proof_receipt');
    }
  }

  // Signature & canonical Preserves payload verification
  const sig = proofReceipt.signature;
  if (!sig || sig.algorithm !== 'ed25519' || typeof sig.publicKeyHex !== 'string' || typeof sig.signatureHex !== 'string') {
    reasons.push('proof receipt is missing a valid ed25519 signature block');
    changedRoles.add('proof_receipt');
  } else if (typeof proofReceipt.canonicalPayloadBase64 !== 'string' || proofReceipt.canonicalPayloadBase64.length === 0) {
    reasons.push('proof receipt is missing canonicalPayloadBase64');
    changedRoles.add('proof_receipt');
  } else {
    if (context.expectedPublicKeyHex && sig.publicKeyHex !== context.expectedPublicKeyHex) {
      reasons.push(`proof receipt signer ${sig.publicKeyHex} does not match expected key ${context.expectedPublicKeyHex}`);
      changedRoles.add('proof_receipt');
    }
    const declaredPayload = Buffer.from(proofReceipt.canonicalPayloadBase64, 'base64');
    const expectedPayload = encodeKernelProofReceiptV2Preserves(proofReceipt);
    if (!declaredPayload.equals(expectedPayload)) {
      reasons.push('proof receipt canonical Preserves payload does not match receipt fields');
      changedRoles.add('proof_receipt');
    } else if (!verifyEd25519Signature(declaredPayload, sig.publicKeyHex, sig.signatureHex)) {
      reasons.push('proof receipt Ed25519 signature verification failed');
      changedRoles.add('proof_receipt');
    }
  }

  // Proof artifact export verification
  const artifact = proofReceipt.proofArtifact;
  if (!artifact || typeof artifact.compressedExportBase64 !== 'string' || typeof artifact.artifactDigestBlake3 !== 'string') {
    reasons.push('proof receipt is missing proofArtifact export or digest');
    changedRoles.add('proof_receipt');
  } else {
    try {
      const exportBytes = gunzipSync(Buffer.from(artifact.compressedExportBase64, 'base64'));
      const actualDigest = blake3Hex(exportBytes);
      if (actualDigest !== artifact.artifactDigestBlake3) {
        reasons.push(`proofArtifact digest mismatch: declared ${artifact.artifactDigestBlake3}, actual ${actualDigest}`);
        changedRoles.add('proof_receipt');
      } else {
        const exportLines = exportBytes.toString('utf8').split('\n').filter((line) => line.length > 0);
        const theoremLines = exportLines.filter((line) => line.startsWith('THEOREM '));
        if (theoremLines.length !== proofReceipt.theorems || theoremLines.length !== artifact.replayedTheorems) {
          reasons.push(
            `proofArtifact theorem count mismatch: export has ${theoremLines.length}, receipt claims ${proofReceipt.theorems}`,
          );
          changedRoles.add('proof_receipt');
        }
        const constantsLine = exportLines.find((line) => line.startsWith('CONSTANTS '));
        if (!constantsLine || Number(constantsLine.slice('CONSTANTS '.length)) !== artifact.constants) {
          reasons.push('proofArtifact constant count mismatch');
          changedRoles.add('proof_receipt');
        }
      }
    } catch (error) {
      reasons.push(`proofArtifact gunzip failed: ${error.message}`);
      changedRoles.add('proof_receipt');
    }
  }

  // Live source-tree & translation binding checks (prevents substituted receipts even with matching counts!)
  if (proofReceipt.translationSha256 !== context.translationSha256) {
    reasons.push(
      `proof receipt translationSha256 ${proofReceipt.translationSha256} does not match live MnemeKernel.lean ${context.translationSha256}`,
    );
    changedRoles.add('lean_translation');
    changedRoles.add('proof_receipt');
  }
  if (proofReceipt.sourceTreeBlake3 !== context.kernelSourceTreeBlake3) {
    reasons.push(
      `proof receipt sourceTreeBlake3 ${proofReceipt.sourceTreeBlake3} does not match live kernel source tree ${context.kernelSourceTreeBlake3}`,
    );
    changedRoles.add('kernel_source_tree');
    changedRoles.add('proof_receipt');
  }
  if (proofReceipt.theorems !== context.inventoryTheoremCount) {
    reasons.push(
      `proof receipt theorem count ${proofReceipt.theorems} does not match inventory count ${context.inventoryTheoremCount}`,
    );
    changedRoles.add('proof_inventory');
    changedRoles.add('proof_receipt');
  }
  if (proofReceipt.kernelFunctions !== context.kernelFunctionCount) {
    reasons.push(
      `proof receipt kernel function count ${proofReceipt.kernelFunctions} does not match crate count ${context.kernelFunctionCount}`,
    );
    changedRoles.add('kernel_source_tree');
    changedRoles.add('proof_receipt');
  }

  return {
    status: reasons.length === 0 ? 'current' : 'stale',
    reasons,
    changed_roles: [...changedRoles].sort(),
    summary: {
      format: proofReceipt.format,
      version: proofReceipt.version,
      verdict: proofReceipt.verdict,
      lean: proofReceipt.lean,
      translation_sha256: proofReceipt.translationSha256,
      source_tree_blake3: proofReceipt.sourceTreeBlake3,
      theorems: proofReceipt.theorems,
      kernel_functions: proofReceipt.kernelFunctions,
      axioms: Array.isArray(proofReceipt.axioms) ? [...proofReceipt.axioms].sort() : [],
      signer_public_key_hex: sig?.publicKeyHex ?? null,
      receipt_blake3: blake3Hex(Buffer.from(canonicalJson(proofReceipt), 'utf8')),
    },
  };
}

// ---------------------------------------------------------------------------
// Load live inputs from repo + pinned mneme-core
// ---------------------------------------------------------------------------

async function loadLiveSnapshot(repoRoot, coreRoot, pin, manifestRel) {
  assertSafeRelativePath(manifestRel, 'manifest');
  const manifestBytes = await readFile(path.join(repoRoot, manifestRel));
  const manifest = JSON.parse(manifestBytes.toString('utf8'));
  if (manifest.schema_version !== MANIFEST_SCHEMA_V1) {
    throw new Error(`unsupported manifest schema_version: ${manifest.schema_version}`);
  }
  if (manifest.cairn_profile?.anchor_kind !== EXPECTED_ANCHOR_KIND) {
    throw new Error(`unsupported anchor_kind: ${manifest.cairn_profile?.anchor_kind}`);
  }
  if (
    manifest.octet_profile?.evidence_class !== EXPECTED_EVIDENCE_CLASS
    || manifest.octet_profile?.evidence_tier !== EXPECTED_EVIDENCE_TIER
    || manifest.octet_profile?.command_execution_allowed !== false
  ) {
    throw new Error('octet_profile must stay scoped to non-executing structural_linkage');
  }

  assertSafeRelativePath(manifest.spec_path, 'spec_path');
  assertSafeRelativePath(manifest.rust_configuration_path, 'rust_configuration_path');

  const specBytes = await readFile(path.join(repoRoot, manifest.spec_path));
  const parsedSpec = parseNativeOpenSpecObligations(specBytes, manifest.spec_path, manifest.spec_name);

  const rustConfigBytes = await readFile(path.join(repoRoot, manifest.rust_configuration_path));
  const rustConfig = JSON.parse(rustConfigBytes.toString('utf8'));
  if (rustConfig.schema_version !== RUST_CONFIG_SCHEMA_V1) {
    throw new Error(`unsupported rust configuration schema: ${rustConfig.schema_version}`);
  }
  const rustConfiguration = {
    source_path: manifest.rust_configuration_path,
    file_blake3: blake3Hex(rustConfigBytes),
    schema_version: rustConfig.schema_version,
    target: rustConfig.target,
    features: [...(rustConfig.features ?? [])].sort(),
    declared_features: [...(rustConfig.declared_features ?? [])].sort(),
    cfg: [...(rustConfig.cfg ?? [])].sort(),
  };

  // Load pinned mneme-core proof artifacts
  const inventoryPath = manifest.proof_gate_profile.inventory_path;
  const translationPath = manifest.proof_gate_profile.translation_path;
  assertSafeRelativePath(inventoryPath, 'inventory_path');
  assertSafeRelativePath(translationPath, 'translation_path');

  const inventoryBytes = await readFile(path.join(coreRoot, inventoryPath));
  const inventory = JSON.parse(inventoryBytes.toString('utf8'));
  if (inventory.format !== 'mneme-kernel-proof-inventory' || inventory.version !== 1) {
    throw new Error(`unsupported kernel proof inventory format: ${inventory.format} v${inventory.version}`);
  }
  const inventoryByName = new Map();
  for (const row of inventory.theorems) {
    inventoryByName.set(row.name, row);
  }

  const translationBytes = await readFile(path.join(coreRoot, translationPath));
  const translationSha256 = sha256Hex(translationBytes);
  const translationBlake3 = blake3Hex(translationBytes);
  const kernelSourceTreeBlake3 = await computeKernelSourceTreeBlake3(coreRoot);
  const kernelFunctions = await countKernelPublicFunctions(coreRoot);

  // Cache Lean proof files & parsed theorem statements
  const leanFileCache = new Map();
  const readLeanFile = async (relLeanFile) => {
    const fullRel = `proofs/kernel/${relLeanFile}`;
    assertSafeRelativePath(fullRel, 'lean_proof_file');
    if (leanFileCache.has(fullRel)) return leanFileCache.get(fullRel);
    const bytes = await readFile(path.join(coreRoot, fullRel));
    const text = bytes.toString('utf8');
    const stripped = stripLean(text);
    const forbiddenHit = FORBIDDEN_LEAN.exec(stripped);
    const statements = theoremStatements(text);
    const entry = {
      relPath: fullRel,
      blake3: blake3Hex(bytes),
      forbidden: forbiddenHit ? forbiddenHit[1] : null,
      statements,
    };
    leanFileCache.set(fullRel, entry);
    return entry;
  };

  // Cache Rust source files
  const rustFileCache = new Map();
  const readRustFile = async (relRustPath) => {
    assertSafeRelativePath(relRustPath, 'rust_source_path');
    if (rustFileCache.has(relRustPath)) return rustFileCache.get(relRustPath);
    const bytes = await readFile(path.join(coreRoot, relRustPath));
    rustFileCache.set(relRustPath, bytes);
    return bytes;
  };

  return {
    manifest,
    manifestRel,
    manifestBlake3: blake3Hex(manifestBytes),
    pin,
    spec: parsedSpec,
    rustConfiguration,
    inventory,
    inventoryPath,
    inventoryBlake3: blake3Hex(inventoryBytes),
    inventoryByName,
    translationPath,
    translationSha256,
    translationBlake3,
    kernelSourceTreeBlake3,
    kernelFunctions,
    readLeanFile,
    readRustFile,
  };
}

// ---------------------------------------------------------------------------
// Generate deterministic content-bound receipt
// ---------------------------------------------------------------------------

export async function generatePilotReceipt(options = {}) {
  const repoRoot = path.resolve(options.repoRoot ?? REPO_ROOT);
  const manifestRel = options.manifestPath ?? DEFAULT_MANIFEST_REL;
  const { pin, coreRoot } = await resolvePinnedCoreRoot(repoRoot, options);
  const live = await loadLiveSnapshot(repoRoot, coreRoot, pin, manifestRel);

  let retainedProofReceipt = null;
  if (options.proofReceiptPath) {
    retainedProofReceipt = JSON.parse(await readFile(path.resolve(options.proofReceiptPath), 'utf8'));
  }

  const proofEval = await verifyBoundProofReceipt(retainedProofReceipt, {
    pin,
    translationSha256: live.translationSha256,
    kernelSourceTreeBlake3: live.kernelSourceTreeBlake3,
    inventoryTheoremCount: live.inventory.theorems.length,
    kernelFunctionCount: live.kernelFunctions.length,
    expectedPublicKeyHex: options.expectedPublicKeyHex ?? null,
  });

  if (retainedProofReceipt !== null && proofEval.status !== 'current') {
    throw new Error(`supplied proof receipt failed verification: ${proofEval.reasons.join('; ')}`);
  }

  let history = [];
  if (options.previousReceiptPath) {
    const prev = JSON.parse(await readFile(path.resolve(options.previousReceiptPath), 'utf8'));
    if (prev.schema_version !== RECEIPT_SCHEMA_V1) {
      throw new Error(`previous receipt has unsupported schema: ${prev.schema_version}`);
    }
    const prevEntries = (prev.obligations ?? []).map((ob) => ({
      pilot_id: ob.pilot_id,
      native_obligation_id: ob.native_obligation.id,
      binding_blake3: ob.binding_blake3,
      normalized_item_blake3: ob.rust_item?.normalized_item_blake3 ?? null,
      source_file_blake3: ob.rust_item?.source_file_blake3 ?? null,
      historical_only: true,
      note: 'historical pilot binding retained for audit only; never admitted as current evidence',
    }));
    const existingHistory = Array.isArray(prev.history) ? prev.history : [];
    const seen = new Set();
    history = [...existingHistory, ...prevEntries]
      .filter((entry) => {
        const key = `${entry.pilot_id}:${entry.binding_blake3}`;
        if (seen.has(key)) return false;
        seen.add(key);
        return true;
      })
      .sort((a, b) => (a.pilot_id < b.pilot_id ? -1 : a.pilot_id > b.pilot_id ? 1 : a.binding_blake3.localeCompare(b.binding_blake3)));
  }

  const obligations = [];
  for (const spec of live.manifest.obligations) {
    const nativeOb = live.spec.obligations.get(spec.native_obligation_id);
    if (!nativeOb) {
      throw new Error(`pilot obligation "${spec.pilot_id}" references unknown native OpenSpec ID: ${spec.native_obligation_id}`);
    }
    if (nativeOb.parent_requirement_id !== spec.parent_requirement_id) {
      throw new Error(
        `pilot obligation "${spec.pilot_id}" parent requirement mismatch: expected ${spec.parent_requirement_id}, found ${nativeOb.parent_requirement_id}`,
      );
    }

    let rustItem = null;
    const declaredDependencies = [];
    const proofBindings = [];
    let gateEnforcerBlake3 = null;

    if (spec.chain_kind === 'partial' && spec.gate_enforcer) {
      assertSafeRelativePath(spec.gate_enforcer, 'gate_enforcer');
      const enforcerBase = spec.gate_enforcer === 'scripts/verify-kernel-proofs.mjs' ? coreRoot : repoRoot;
      const enforcerBytes = await readFile(path.join(enforcerBase, spec.gate_enforcer));
      gateEnforcerBlake3 = blake3Hex(enforcerBytes);
    }

    if (spec.chain_kind === 'complete') {
      const rustBytes = await live.readRustFile(spec.rust_item.source_path);
      const parsed = parseRustPublicFn(rustBytes, spec.rust_item.item_name, spec.rust_item.source_path);
      if (parsed.status !== 'found') {
        throw new Error(`pilot obligation "${spec.pilot_id}": ${parsed.reason}`);
      }
      rustItem = {
        ...parsed.item,
        scoped_locator: spec.rust_item.scoped_locator,
        kernel_subject: spec.kernel_subject,
      };

      for (const dep of spec.declared_dependencies ?? []) {
        const depBytes = await live.readRustFile(dep.source_path);
        const parsedDep = parseRustPublicFn(depBytes, dep.item_name, dep.source_path);
        if (parsedDep.status !== 'found') {
          throw new Error(`pilot obligation "${spec.pilot_id}" dependency: ${parsedDep.reason}`);
        }
        declaredDependencies.push({
          ...parsedDep.item,
          scoped_locator: dep.scoped_locator,
          kernel_subject: dep.kernel_subject,
        });
      }

      for (const theoremName of spec.theorems ?? []) {
        const invRow = live.inventoryByName.get(theoremName);
        if (!invRow) {
          throw new Error(`pilot obligation "${spec.pilot_id}": theorem "${theoremName}" missing from inventory.json`);
        }
        const relevantSubjects = new Set([
          spec.kernel_subject,
          ...(spec.declared_dependencies ?? []).map((d) => d.kernel_subject),
        ]);
        const covered = (invRow.subjects ?? []).some((s) => relevantSubjects.has(s));
        if (!covered) {
          throw new Error(
            `pilot obligation "${spec.pilot_id}": theorem "${theoremName}" subjects [${(invRow.subjects ?? []).join(', ')}] do not cover ${spec.kernel_subject}`,
          );
        }
        const leanFile = await live.readLeanFile(invRow.file);
        if (leanFile.forbidden) {
          throw new Error(`${leanFile.relPath}: forbidden Lean construct "${leanFile.forbidden}"`);
        }
        const actualStatement = leanFile.statements.get(theoremName);
        if (!actualStatement) {
          throw new Error(`${leanFile.relPath}: theorem "${theoremName}" not declared`);
        }
        if (actualStatement !== invRow.statement) {
          throw new Error(`${leanFile.relPath}: theorem "${theoremName}" statement differs from inventory.json`);
        }
        proofBindings.push({
          name: theoremName,
          file: leanFile.relPath,
          file_blake3: leanFile.blake3,
          subjects: [...invRow.subjects].sort(),
          statement: invRow.statement,
          statement_blake3: blake3Hex(Buffer.from(invRow.statement, 'utf8')),
          verified_in_lean_source: true,
        });
      }
    }

    const unsignedBinding = {
      pilot_id: spec.pilot_id,
      chain_kind: spec.chain_kind,
      implies_parent_coverage: false,
      native_obligation: nativeOb,
      kernel_subject: spec.kernel_subject ?? null,
      rust_item: rustItem,
      declared_dependencies: declaredDependencies,
      proof_bindings: proofBindings,
      gate_enforcer: spec.gate_enforcer ?? null,
      gate_enforcer_blake3: gateEnforcerBlake3,
      partial_reason: spec.partial_reason ?? null,
      scope_note: spec.scope_note,
    };
    obligations.push({
      ...unsignedBinding,
      binding_blake3: domainHashJson(BINDING_DOMAIN_V1, unsignedBinding),
    });
  }

  obligations.sort((a, b) => a.pilot_id.localeCompare(b.pilot_id));

  const unsignedReceipt = {
    schema_version: RECEIPT_SCHEMA_V1,
    pilot_id: live.manifest.pilot_id,
    issue: live.manifest.issue,
    manifest_path: manifestRel,
    manifest_blake3: live.manifestBlake3,
    candidate: {
      repository: 'OnixResearch/mneme',
      engine_repository: 'OnixResearch/mneme-core',
      engine_pin: {
        revision: pin.revision,
        nar_hash: pin.narHash,
        source: pin.source,
      },
      spec_path: live.manifest.spec_path,
      spec_sha256: live.spec.sourceSha256,
      spec_blake3: live.spec.sourceBlake3,
    },
    cairn_profile: live.manifest.cairn_profile,
    octet_profile: live.manifest.octet_profile,
    rust_configuration: live.rustConfiguration,
    proof_artifacts: {
      inventory_path: live.inventoryPath,
      inventory_blake3: live.inventoryBlake3,
      theorem_count: live.inventory.theorems.length,
      kernel_function_count: live.kernelFunctions.length,
      translation_path: live.translationPath,
      translation_sha256: live.translationSha256,
      translation_blake3: live.translationBlake3,
      kernel_source_tree_blake3: live.kernelSourceTreeBlake3,
      proof_gate_profile: live.manifest.proof_gate_profile,
      retained_proof_receipt: retainedProofReceipt,
      proof_gate_status: proofEval.status,
    },
    non_claims: live.manifest.non_claims,
    obligations,
    history,
  };

  return {
    ...unsignedReceipt,
    receipt_blake3: domainHashJson(RECEIPT_DOMAIN_V1, unsignedReceipt),
  };
}

// ---------------------------------------------------------------------------
// Verify saved receipt against live repository + pinned mneme-core
// ---------------------------------------------------------------------------

function combineStatuses(statuses) {
  // Precedence: unsupported > stale > missing > incomplete > current
  if (statuses.includes('unsupported')) return 'unsupported';
  if (statuses.includes('stale')) return 'stale';
  if (statuses.includes('missing')) return 'missing';
  if (statuses.includes('incomplete')) return 'incomplete';
  return 'current';
}

export async function verifyPilotReceipt(options = {}) {
  const startedNs = process.hrtime.bigint();
  const repoRoot = path.resolve(options.repoRoot ?? REPO_ROOT);
  const receiptPath = path.resolve(repoRoot, options.receiptPath ?? DEFAULT_RECEIPT_REL);
  const manifestRel = options.manifestPath ?? DEFAULT_MANIFEST_REL;

  let receiptBytes;
  try {
    receiptBytes = await readFile(receiptPath);
  } catch (error) {
    return buildFailureReport('missing', ['receipt_file'], [`traceability pilot receipt missing: ${error.message}`], startedNs);
  }

  let receipt;
  try {
    receipt = JSON.parse(receiptBytes.toString('utf8'));
  } catch (error) {
    return buildFailureReport('unsupported', ['receipt_integrity'], [`malformed receipt JSON: ${error.message}`], startedNs);
  }

  if (receipt.schema_version !== RECEIPT_SCHEMA_V1) {
    return buildFailureReport(
      'unsupported',
      ['receipt_schema'],
      [`unsupported receipt schema_version "${receipt.schema_version ?? 'missing'}"; expected "${RECEIPT_SCHEMA_V1}"`],
      startedNs,
    );
  }
  if (receipt.cairn_profile?.anchor_kind !== EXPECTED_ANCHOR_KIND) {
    return buildFailureReport(
      'unsupported',
      ['anchor_kind'],
      [`unsupported anchor_kind "${receipt.cairn_profile?.anchor_kind ?? 'missing'}"; expected "${EXPECTED_ANCHOR_KIND}"`],
      startedNs,
    );
  }
  if (
    receipt.octet_profile?.evidence_class !== EXPECTED_EVIDENCE_CLASS
    || receipt.octet_profile?.evidence_tier !== EXPECTED_EVIDENCE_TIER
    || receipt.octet_profile?.command_execution_allowed !== false
  ) {
    return buildFailureReport(
      'unsupported',
      ['octet_profile'],
      ['octet_profile attempts unsupported tier/class or command execution'],
      startedNs,
    );
  }

  const globalReasons = [];
  const globalChangedRoles = new Set();

  // Verify receipt self-binding digest
  const { receipt_blake3: declaredReceiptHash, ...unsignedReceipt } = receipt;
  if (!isBlake3Hex(declaredReceiptHash)) {
    globalReasons.push('receipt_blake3 is missing or not a lowercase BLAKE3 hex digest');
    globalChangedRoles.add('receipt_integrity');
  } else {
    const recomputedReceiptHash = domainHashJson(RECEIPT_DOMAIN_V1, unsignedReceipt);
    if (recomputedReceiptHash !== declaredReceiptHash) {
      globalReasons.push(`receipt_blake3 mismatch: declared ${declaredReceiptHash}, computed ${recomputedReceiptHash}`);
      globalChangedRoles.add('receipt_integrity');
    }
  }

  // Non-claims are mandatory
  if (!Array.isArray(receipt.non_claims) || receipt.non_claims.length === 0) {
    globalReasons.push('receipt is missing required non_claims');
    globalChangedRoles.add('receipt_integrity');
  }

  // Validate historical records stay strictly historical
  if (Array.isArray(receipt.history)) {
    for (const h of receipt.history) {
      if (h.historical_only !== true) {
        globalReasons.push(`history entry "${h.pilot_id ?? 'unknown'}" is missing historical_only: true`);
        globalChangedRoles.add('receipt_integrity');
      }
    }
  }

  const { pin, coreRoot } = await resolvePinnedCoreRoot(repoRoot, options);
  const live = await loadLiveSnapshot(repoRoot, coreRoot, pin, manifestRel);
  const producers = probeProducers(options);

  // Check candidate engine pin
  if (
    receipt.candidate?.engine_pin?.revision !== pin.revision
    || receipt.candidate?.engine_pin?.nar_hash !== pin.narHash
  ) {
    globalReasons.push(
      `candidate engine pin mismatch: receipt binds ${receipt.candidate?.engine_pin?.revision ?? 'missing'} (${receipt.candidate?.engine_pin?.nar_hash ?? 'missing'}), workspace pins ${pin.revision} (${pin.narHash})`,
    );
    globalChangedRoles.add('candidate_pin');
  }

  // Check manifest & rust configuration freshness
  if (receipt.manifest_blake3 !== live.manifestBlake3) {
    globalReasons.push(`pilot manifest changed: receipt ${receipt.manifest_blake3}, live ${live.manifestBlake3}`);
    globalChangedRoles.add('pilot_manifest');
  }
  if (
    receipt.rust_configuration?.file_blake3 !== live.rustConfiguration.file_blake3
    || canonicalJson(receipt.rust_configuration) !== canonicalJson(live.rustConfiguration)
  ) {
    globalReasons.push(
      `rust configuration changed: receipt ${receipt.rust_configuration?.file_blake3 ?? 'missing'}, live ${live.rustConfiguration.file_blake3}`,
    );
    globalChangedRoles.add('rust_configuration');
  }

  // Check spec file freshness
  if (
    receipt.candidate?.spec_sha256 !== live.spec.sourceSha256
    || receipt.candidate?.spec_blake3 !== live.spec.sourceBlake3
  ) {
    globalReasons.push(
      `requirement specification changed: receipt sha256=${receipt.candidate?.spec_sha256 ?? 'missing'}, live sha256=${live.spec.sourceSha256}`,
    );
    globalChangedRoles.add('requirement_spec');
  }

  // Check proof inventory, translation, and kernel source-tree Merkle root
  if (receipt.proof_artifacts?.inventory_blake3 !== live.inventoryBlake3) {
    globalReasons.push(
      `proof inventory changed: receipt ${receipt.proof_artifacts?.inventory_blake3 ?? 'missing'}, live ${live.inventoryBlake3}`,
    );
    globalChangedRoles.add('proof_inventory');
  }
  if (
    receipt.proof_artifacts?.translation_sha256 !== live.translationSha256
    || receipt.proof_artifacts?.translation_blake3 !== live.translationBlake3
  ) {
    globalReasons.push(
      `generated Lean translation changed: receipt sha256=${receipt.proof_artifacts?.translation_sha256 ?? 'missing'}, live sha256=${live.translationSha256}`,
    );
    globalChangedRoles.add('lean_translation');
  }
  if (receipt.proof_artifacts?.kernel_source_tree_blake3 !== live.kernelSourceTreeBlake3) {
    globalReasons.push(
      `kernel source tree Merkle root changed: receipt ${receipt.proof_artifacts?.kernel_source_tree_blake3 ?? 'missing'}, live ${live.kernelSourceTreeBlake3}`,
    );
    globalChangedRoles.add('kernel_source_tree');
  }

  // Proof-gate receipt evaluation (either external override or embedded in trace receipt)
  let proofReceiptToCheck = receipt.proof_artifacts?.retained_proof_receipt ?? null;
  if (options.proofReceiptPath) {
    proofReceiptToCheck = JSON.parse(await readFile(path.resolve(options.proofReceiptPath), 'utf8'));
  }
  const proofEval = await verifyBoundProofReceipt(proofReceiptToCheck, {
    pin,
    translationSha256: live.translationSha256,
    kernelSourceTreeBlake3: live.kernelSourceTreeBlake3,
    inventoryTheoremCount: live.inventory.theorems.length,
    kernelFunctionCount: live.kernelFunctions.length,
    expectedPublicKeyHex: options.expectedPublicKeyHex ?? null,
  });

  // Per-obligation evaluation
  const receiptObById = new Map();
  for (const ob of receipt.obligations ?? []) {
    if (ob.historical_only === true) {
      globalReasons.push(`obligation "${ob.pilot_id}" is marked historical_only and cannot be admitted as current evidence`);
      globalChangedRoles.add('historical_only_record');
      continue;
    }
    receiptObById.set(ob.pilot_id, ob);
  }

  const obligationResults = [];
  for (const spec of live.manifest.obligations) {
    const ob = receiptObById.get(spec.pilot_id);
    const reasons = [];
    const changedRoles = new Set();
    let sourceMatch = spec.chain_kind === 'partial' ? 'partial_gate_only' : 'current';

    if (!ob) {
      const inHistory = (receipt.history ?? []).some((h) => h.pilot_id === spec.pilot_id);
      reasons.push(
        inHistory
          ? `obligation "${spec.pilot_id}" exists only in immutable history; historical records cannot become current evidence`
          : `obligation "${spec.pilot_id}" is missing from active receipt bindings`,
      );
      changedRoles.add(inHistory ? 'historical_only_record' : 'missing_binding');
      obligationResults.push({
        pilot_id: spec.pilot_id,
        native_obligation_id: spec.native_obligation_id,
        parent_requirement_id: spec.parent_requirement_id,
        implies_parent_coverage: false,
        chain_kind: spec.chain_kind,
        status: 'missing',
        structural_status: 'missing',
        proof_status: proofEval.status,
        source_match: 'missing',
        rust_item: null,
        declared_dependencies: [],
        theorems: spec.theorems ?? [],
        changed_roles: [...changedRoles].sort(),
        mismatch_reasons: reasons,
        scope_note: spec.scope_note,
      });
      continue;
    }

    // Verify per-obligation binding_blake3
    const { binding_blake3: declaredBindingHash, ...unsignedBinding } = ob;
    const recomputedBindingHash = domainHashJson(BINDING_DOMAIN_V1, unsignedBinding);
    if (!isBlake3Hex(declaredBindingHash) || recomputedBindingHash !== declaredBindingHash) {
      reasons.push(`binding_blake3 mismatch for ${spec.pilot_id}: declared ${declaredBindingHash}, computed ${recomputedBindingHash}`);
      changedRoles.add('receipt_integrity');
    }
    if (ob.implies_parent_coverage !== false) {
      reasons.push(`scenario link "${spec.pilot_id}" must set implies_parent_coverage=false`);
      changedRoles.add('receipt_integrity');
    }

    // 1. Check native OpenSpec obligation identity, version, and section bytes
    const liveOb = live.spec.obligations.get(spec.native_obligation_id);
    if (!liveOb) {
      reasons.push(`native OpenSpec obligation "${spec.native_obligation_id}" is missing from ${live.manifest.spec_path}`);
      changedRoles.add('requirement_spec');
    } else {
      if (ob.native_obligation.identity_sha256 !== liveOb.identity_sha256) {
        reasons.push(`native obligation identity_sha256 drifted for ${spec.pilot_id}`);
        changedRoles.add('requirement_spec');
      }
      if (ob.native_obligation.version_sha256 !== liveOb.version_sha256) {
        reasons.push(`native obligation version_sha256 drifted (spec source changed) for ${spec.pilot_id}`);
        changedRoles.add('requirement_spec');
      }
      if (ob.native_obligation.section_blake3 !== liveOb.section_blake3) {
        reasons.push(
          `scenario text changed for ${spec.pilot_id}: expected section_blake3 ${ob.native_obligation.section_blake3}, live ${liveOb.section_blake3}`,
        );
        changedRoles.add('requirement_spec');
      }
    }

    // 2. Check Rust item (separating formatting-only vs item-body edits) + declared dependencies
    if (spec.chain_kind === 'partial' && ob.gate_enforcer) {
      try {
        assertSafeRelativePath(ob.gate_enforcer, 'gate_enforcer');
        const enforcerBase = ob.gate_enforcer === 'scripts/verify-kernel-proofs.mjs' ? coreRoot : repoRoot;
        const actualEnforcerBlake3 = blake3Hex(await readFile(path.join(enforcerBase, ob.gate_enforcer)));
        if (actualEnforcerBlake3 !== ob.gate_enforcer_blake3) {
          reasons.push(
            `gate enforcer "${ob.gate_enforcer}" changed: receipt ${ob.gate_enforcer_blake3}, live ${actualEnforcerBlake3}`,
          );
          changedRoles.add('gate_enforcer');
        }
      } catch (error) {
        reasons.push(`gate enforcer "${ob.gate_enforcer}" missing/unreadable: ${error.message}`);
        changedRoles.add('gate_enforcer');
      }
    }

    if (spec.chain_kind === 'complete') {
      if (!ob.rust_item) {
        reasons.push(`complete chain "${spec.pilot_id}" is missing rust_item binding`);
        changedRoles.add('rust_item');
        sourceMatch = 'missing';
      } else {
        let rustBytes;
        try {
          rustBytes = await live.readRustFile(ob.rust_item.source_path);
        } catch (error) {
          reasons.push(`kernel source file missing/unreadable: ${ob.rust_item.source_path} (${error.message})`);
          changedRoles.add('rust_item');
          sourceMatch = 'missing';
          rustBytes = null;
        }
        if (rustBytes) {
          const actualFileBlake3 = blake3Hex(rustBytes);
          const parsed = parseRustPublicFn(rustBytes, ob.rust_item.item_name, ob.rust_item.source_path);
          if (parsed.status !== 'found') {
            reasons.push(parsed.reason);
            changedRoles.add('rust_item');
            sourceMatch = parsed.status === 'ambiguous' ? 'ambiguous' : 'item_body_changed';
          } else {
            const fileSame = actualFileBlake3 === ob.rust_item.source_file_blake3;
            const normSame = parsed.item.normalized_item_blake3 === ob.rust_item.normalized_item_blake3;
            const spanSame = parsed.item.start_byte === ob.rust_item.start_byte && parsed.item.end_byte === ob.rust_item.end_byte;
            if (!fileSame && normSame) {
              sourceMatch = 'formatting_only';
              reasons.push(
                `formatting-only edit on ${ob.rust_item.scoped_locator} (${ob.rust_item.source_path}) preserved normalized_item_blake3 ${normSame ? parsed.item.normalized_item_blake3 : ''}, but source_file_blake3 changed from ${ob.rust_item.source_file_blake3} to ${actualFileBlake3}; exact-source receipt is invalidated`,
              );
              changedRoles.add('rust_item');
            } else if (!normSame) {
              sourceMatch = 'item_body_changed';
              reasons.push(
                `item body changed for ${ob.rust_item.scoped_locator}: expected normalized_item_blake3 ${ob.rust_item.normalized_item_blake3}, actual ${parsed.item.normalized_item_blake3}`,
              );
              changedRoles.add('rust_item');
            } else if (!spanSame || parsed.item.raw_item_blake3 !== ob.rust_item.raw_item_blake3) {
              sourceMatch = 'formatting_only';
              reasons.push(`byte span or raw item digest changed for ${ob.rust_item.scoped_locator}`);
              changedRoles.add('rust_item');
            }
          }
        }
      }

      // Check every declared helper/dependency (unchanged caller tokens must NEVER hide dependency drift!)
      for (const dep of ob.declared_dependencies ?? []) {
        let depBytes;
        try {
          depBytes = await live.readRustFile(dep.source_path);
        } catch (error) {
          reasons.push(`declared dependency file missing: ${dep.source_path} (${error.message})`);
          changedRoles.add('declared_dependency');
          continue;
        }
        const actualDepFileBlake3 = blake3Hex(depBytes);
        const parsedDep = parseRustPublicFn(depBytes, dep.item_name, dep.source_path);
        if (parsedDep.status !== 'found') {
          reasons.push(`declared dependency ${dep.scoped_locator}: ${parsedDep.reason}`);
          changedRoles.add('declared_dependency');
        } else {
          const depFileSame = actualDepFileBlake3 === dep.source_file_blake3;
          const depNormSame = parsedDep.item.normalized_item_blake3 === dep.normalized_item_blake3;
          if (!depNormSame) {
            reasons.push(
              `declared dependency ${dep.scoped_locator} body changed (expected normalized_item_blake3 ${dep.normalized_item_blake3}, actual ${parsedDep.item.normalized_item_blake3}); caller tokens alone cannot preserve freshness`,
            );
            changedRoles.add('declared_dependency');
          } else if (!depFileSame || parsedDep.item.raw_item_blake3 !== dep.raw_item_blake3) {
            reasons.push(
              `declared dependency ${dep.scoped_locator} source snapshot changed (file_blake3 ${dep.source_file_blake3} -> ${actualDepFileBlake3}) while normalized_item_blake3 remained unchanged`,
            );
            changedRoles.add('declared_dependency');
          }
        }
      }

      // 3. Check proof inventory & Lean proof sources
      for (const pb of ob.proof_bindings ?? []) {
        const invRow = live.inventoryByName.get(pb.name);
        if (!invRow) {
          reasons.push(`inventoried theorem "${pb.name}" is missing from proofs/kernel/inventory.json`);
          changedRoles.add('proof_inventory');
          continue;
        }
        const actualStmtBlake3 = blake3Hex(Buffer.from(invRow.statement, 'utf8'));
        if (invRow.statement !== pb.statement || actualStmtBlake3 !== pb.statement_blake3) {
          reasons.push(
            `theorem "${pb.name}" statement drifted in inventory.json: expected ${pb.statement_blake3}, live ${actualStmtBlake3}`,
          );
          changedRoles.add('proof_inventory');
        }
        const relInsideKernel = pb.file.replace(/^proofs\/kernel\//, '');
        let leanFile;
        try {
          leanFile = await live.readLeanFile(relInsideKernel);
        } catch (error) {
          reasons.push(`Lean proof file "${pb.file}" unreadable: ${error.message}`);
          changedRoles.add('lean_proof_source');
          continue;
        }
        if (leanFile.forbidden) {
          reasons.push(`${pb.file}: forbidden Lean construct "${leanFile.forbidden}"`);
          changedRoles.add('lean_proof_source');
        }
        if (leanFile.blake3 !== pb.file_blake3) {
          reasons.push(`Lean proof file "${pb.file}" changed: receipt ${pb.file_blake3}, live ${leanFile.blake3}`);
          changedRoles.add('lean_proof_source');
        }
        const liveDeclStmt = leanFile.statements.get(pb.name);
        if (!liveDeclStmt || liveDeclStmt !== pb.statement) {
          reasons.push(`Lean proof source "${pb.file}" theorem "${pb.name}" statement differs from bound statement`);
          changedRoles.add('lean_proof_source');
        }
      }
    }

    // Propagate global role mismatches (candidate pin, rust config, translation, receipt integrity, etc.)
    for (const role of globalChangedRoles) {
      if (role === 'requirement_spec' && !changedRoles.has('requirement_spec')) {
        // Spec file changed outside this obligation's section still invalidates version_sha256
        changedRoles.add('requirement_spec');
      } else if (role !== 'requirement_spec') {
        changedRoles.add(role);
      }
    }

    const structuralStatus = reasons.length > 0 || globalReasons.length > 0
      ? 'stale'
      : spec.chain_kind === 'partial'
        ? 'incomplete'
        : 'current';

    const combinedReasons = [...reasons];
    for (const gr of globalReasons) {
      if (!combinedReasons.includes(gr)) combinedReasons.push(gr);
    }
    if (proofEval.status !== 'current') {
      for (const pr of proofEval.reasons) {
        if (!combinedReasons.includes(pr)) combinedReasons.push(pr);
      }
      for (const role of proofEval.changed_roles) changedRoles.add(role);
    }

    let overallStatus;
    if (structuralStatus === 'stale' || proofEval.status === 'stale') {
      overallStatus = 'stale';
    } else if (proofEval.status === 'unsupported') {
      overallStatus = 'unsupported';
    } else if (spec.chain_kind === 'partial' || proofEval.status === 'missing') {
      overallStatus = 'incomplete';
    } else {
      overallStatus = 'current';
    }

    obligationResults.push({
      pilot_id: ob.pilot_id,
      native_obligation_id: ob.native_obligation.id,
      parent_requirement_id: ob.native_obligation.parent_requirement_id,
      implies_parent_coverage: false,
      chain_kind: ob.chain_kind,
      status: overallStatus,
      structural_status: structuralStatus,
      proof_status: proofEval.status,
      source_match: sourceMatch,
      rust_item: ob.rust_item,
      declared_dependencies: ob.declared_dependencies,
      theorems: (ob.proof_bindings ?? []).map((p) => ({
        name: p.name,
        file: p.file,
        statement_blake3: p.statement_blake3,
      })),
      gate_enforcer: ob.gate_enforcer ?? null,
      partial_reason: ob.partial_reason ?? null,
      changed_roles: [...changedRoles].sort(),
      mismatch_reasons: combinedReasons,
      scope_note: ob.scope_note,
    });
  }

  const allStructuralStatuses = obligationResults.map((r) => r.structural_status);
  const overallStructuralStatus = globalReasons.length > 0
    ? 'stale'
    : allStructuralStatuses.includes('missing')
      ? 'missing'
      : allStructuralStatuses.includes('stale')
        ? 'stale'
        : 'current';

  const overallStatus = combineStatuses([
    overallStructuralStatus === 'current' && obligationResults.some((r) => r.chain_kind === 'partial')
      ? 'incomplete'
      : overallStructuralStatus,
    proofEval.status === 'missing' ? 'incomplete' : proofEval.status,
  ]);

  const structuralValid = globalReasons.length === 0
    && obligationResults.every((r) => r.structural_status === 'current' || (r.chain_kind === 'partial' && r.structural_status === 'incomplete'));
  const proofValid = proofEval.status === 'current';
  const valid = options.requireProofReceipt ? structuralValid && proofValid : structuralValid && (proofEval.status === 'current' || proofEval.status === 'missing');

  const elapsedMs = Number(process.hrtime.bigint() - startedNs) / 1e6;

  return {
    schema_version: 'mneme.kernel-traceability-pilot-verification.v1',
    valid,
    structural_valid: structuralValid,
    proof_valid: proofValid,
    status: overallStatus,
    structural_status: overallStructuralStatus,
    proof_status: proofEval.status,
    elapsed_ms: Number(elapsedMs.toFixed(2)),
    receipt_bytes: receiptBytes.length,
    last_checked_inputs: {
      manifest_path: manifestRel,
      manifest_blake3: live.manifestBlake3,
      spec_path: live.manifest.spec_path,
      spec_sha256: live.spec.sourceSha256,
      spec_blake3: live.spec.sourceBlake3,
      engine_pin: {
        revision: pin.revision,
        nar_hash: pin.narHash,
      },
      rust_configuration_path: live.rustConfiguration.source_path,
      rust_configuration_blake3: live.rustConfiguration.file_blake3,
      inventory_path: live.inventoryPath,
      inventory_blake3: live.inventoryBlake3,
      theorem_count: live.inventory.theorems.length,
      kernel_function_count: live.kernelFunctions.length,
      translation_path: live.translationPath,
      translation_sha256: live.translationSha256,
      kernel_source_tree_blake3: live.kernelSourceTreeBlake3,
      proof_receipt: proofEval.summary,
    },
    producers,
    changed_roles: [...new Set([...globalChangedRoles, ...proofEval.changed_roles, ...obligationResults.flatMap((r) => r.changed_roles)])].sort(),
    mismatch_reasons: [...new Set([...globalReasons, ...proofEval.reasons, ...obligationResults.flatMap((r) => r.mismatch_reasons)])],
    obligations: obligationResults,
    history_count: Array.isArray(receipt.history) ? receipt.history.length : 0,
    non_claims: receipt.non_claims,
  };
}

function buildFailureReport(status, changedRoles, reasons, startedNs) {
  const elapsedMs = Number(process.hrtime.bigint() - startedNs) / 1e6;
  return {
    schema_version: 'mneme.kernel-traceability-pilot-verification.v1',
    valid: false,
    structural_valid: false,
    proof_valid: false,
    status,
    structural_status: status,
    proof_status: 'missing',
    elapsed_ms: Number(elapsedMs.toFixed(2)),
    receipt_bytes: 0,
    last_checked_inputs: null,
    producers: probeProducers(),
    changed_roles: changedRoles,
    mismatch_reasons: reasons,
    obligations: [],
    history_count: 0,
    non_claims: [
      'structural linkage records content-bound requirement-to-item-to-theorem references only',
      'structural linkage never satisfies formal_proof clauses or substitutes for executing just proofs',
    ],
  };
}

// ---------------------------------------------------------------------------
// Query & Decision-Workspace (#20) Projection (single source of truth)
// ---------------------------------------------------------------------------

export async function queryObligation(obligationQuery, options = {}) {
  const report = await verifyPilotReceipt(options);
  const match = report.obligations.find(
    (ob) => ob.pilot_id === obligationQuery || ob.native_obligation_id === obligationQuery,
  );
  if (!match) {
    return {
      schema_version: 'mneme.kernel-traceability-pilot-query.v1',
      found: false,
      query: obligationQuery,
      status: 'missing',
      mismatch_reasons: [`unknown obligation "${obligationQuery}"`],
      available_ids: report.obligations.map((ob) => ob.pilot_id),
      non_claims: report.non_claims,
    };
  }
  return {
    schema_version: 'mneme.kernel-traceability-pilot-query.v1',
    found: true,
    query: obligationQuery,
    obligation: match,
    last_checked_inputs: report.last_checked_inputs,
    producers: report.producers,
    decision_workspace_entry: toDecisionWorkspaceEntry(match),
    non_claims: report.non_claims,
  };
}

function toDecisionWorkspaceEntry(ob) {
  return {
    pilot_id: ob.pilot_id,
    native_obligation_id: ob.native_obligation_id,
    parent_requirement_id: ob.parent_requirement_id,
    implies_parent_coverage: false,
    chain_kind: ob.chain_kind,
    outcome: ob.status,
    structural_status: ob.structural_status,
    proof_status: ob.proof_status,
    source_match: ob.source_match,
    rust_locator: ob.rust_item?.scoped_locator ?? null,
    theorems: ob.theorems.map((t) => t.name),
    changed_roles: ob.changed_roles,
    reasons: ob.mismatch_reasons,
    claims_structural_proof_coverage: ob.status === 'current',
  };
}

export async function buildDecisionWorkspaceView(options = {}) {
  const report = await verifyPilotReceipt(options);
  const entries = report.obligations.map(toDecisionWorkspaceEntry);
  const counts = {
    total: entries.length,
    current: entries.filter((e) => e.outcome === 'current').length,
    stale: entries.filter((e) => e.outcome === 'stale').length,
    missing: entries.filter((e) => e.outcome === 'missing').length,
    unsupported: entries.filter((e) => e.outcome === 'unsupported').length,
    incomplete: entries.filter((e) => e.outcome === 'incomplete').length,
  };
  return {
    schema_version: 'mneme.decision-workspace-traceability-view.v1',
    consumer: 'OnixResearch/mneme#20',
    read_only: true,
    overall_outcome: report.status,
    structural_status: report.structural_status,
    proof_status: report.proof_status,
    counts,
    last_checked_inputs: report.last_checked_inputs,
    producers: report.producers,
    obligations: entries,
    non_claims: report.non_claims,
  };
}

// ---------------------------------------------------------------------------
// Human-readable formatters & CLI
// ---------------------------------------------------------------------------

function formatHumanVerify(report) {
  const lines = [
    `Traceability Pilot Verification: ${report.valid ? 'PASS' : 'FAIL'} (status=${report.status}, structural=${report.structural_status}, proof=${report.proof_status}, ${report.elapsed_ms}ms, ${report.receipt_bytes} bytes)`,
    `Producers: cairn=${report.producers.cairn.status}, cargo-octet=${report.producers.octet.status}, proof-gate=${report.producers.proof_gate.status}`,
  ];
  if (report.last_checked_inputs) {
    lines.push(
      `Pinned engine: ${report.last_checked_inputs.engine_pin.revision} (${report.last_checked_inputs.theorem_count} theorems / ${report.last_checked_inputs.kernel_function_count} kernel functions)`,
    );
  }
  for (const ob of report.obligations) {
    const loc = ob.rust_item ? ob.rust_item.scoped_locator : `(partial: ${ob.gate_enforcer})`;
    lines.push(`  - ${ob.pilot_id}: status=${ob.status} [structural=${ob.structural_status}, proof=${ob.proof_status}, match=${ob.source_match}] -> ${loc}`);
    for (const reason of ob.mismatch_reasons) {
      lines.push(`      reason: ${reason}`);
    }
  }
  return `${lines.join('\n')}\n`;
}

function formatHumanQuery(result) {
  if (!result.found) {
    return `Traceability Query: NOT FOUND (${result.query})\nAvailable: ${result.available_ids.join(', ')}\n`;
  }
  const ob = result.obligation;
  const lines = [
    `Obligation: ${ob.pilot_id}`,
    `  Native ID: ${ob.native_obligation_id}`,
    `  Parent Requirement: ${ob.parent_requirement_id} (implies_parent_coverage=${ob.implies_parent_coverage})`,
    `  Chain Kind: ${ob.chain_kind}`,
    `  Outcome: ${ob.status} (structural=${ob.structural_status}, proof=${ob.proof_status}, source_match=${ob.source_match})`,
    `  Rust Item: ${ob.rust_item ? `${ob.rust_item.scoped_locator} @ ${ob.rust_item.source_path} [${ob.rust_item.start_byte}..${ob.rust_item.end_byte}) norm=${ob.rust_item.normalized_item_blake3.slice(0, 16)}...` : `none (${ob.partial_reason})`}`,
    `  Dependencies: ${ob.declared_dependencies.length ? ob.declared_dependencies.map((d) => d.scoped_locator).join(', ') : 'none'}`,
    `  Theorems: ${ob.theorems.length ? ob.theorems.map((t) => t.name).join(', ') : 'none'}`,
    `  Changed Roles: ${ob.changed_roles.length ? ob.changed_roles.join(', ') : 'none'}`,
  ];
  for (const reason of ob.mismatch_reasons) {
    lines.push(`  Reason: ${reason}`);
  }
  return `${lines.join('\n')}\n`;
}

function parseCliArgs(argv) {
  const positionals = [];
  const flags = {};
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg.startsWith('--')) {
      const key = arg.slice(2);
      if (['require-proof-receipt'].includes(key)) {
        flags[key] = true;
      } else {
        flags[key] = argv[++i];
      }
    } else {
      positionals.push(arg);
    }
  }
  return { command: positionals[0], target: positionals[1], flags };
}

async function main(argv) {
  const { command, target, flags } = parseCliArgs(argv);
  const format = flags.format ?? 'json';
  const common = {
    repoRoot: flags.root ?? REPO_ROOT,
    coreRoot: flags['core-root'],
    manifestPath: flags.manifest,
    receiptPath: flags.receipt,
    proofReceiptPath: flags['proof-receipt'],
    previousReceiptPath: flags['previous-receipt'],
    requireProofReceipt: Boolean(flags['require-proof-receipt']),
    expectedPublicKeyHex: flags['expected-public-key'],
  };

  if (command === 'generate') {
    const receipt = await generatePilotReceipt(common);
    const outPath = path.resolve(common.repoRoot, flags.out ?? DEFAULT_RECEIPT_REL);
    await mkdir(path.dirname(outPath), { recursive: true });
    await writeFile(outPath, `${JSON.stringify(receipt, null, 2)}\n`, 'utf8');
    if (format === 'human') {
      process.stdout.write(
        `Generated ${path.relative(common.repoRoot, outPath)} (${receipt.obligations.length} obligations, receipt_blake3=${receipt.receipt_blake3})\n`,
      );
    } else {
      process.stdout.write(`${JSON.stringify({ generated: outPath, obligations: receipt.obligations.length, receipt_blake3: receipt.receipt_blake3 }, null, 2)}\n`);
    }
    return 0;
  }

  if (command === 'verify') {
    const report = await verifyPilotReceipt(common);
    process.stdout.write(format === 'human' ? formatHumanVerify(report) : `${JSON.stringify(report, null, 2)}\n`);
    return report.valid ? 0 : 1;
  }

  if (command === 'query') {
    if (!target) throw new Error('usage: verify-traceability-pilot.mjs query <OBLIGATION_ID>');
    const result = await queryObligation(target, common);
    process.stdout.write(format === 'human' ? formatHumanQuery(result) : `${JSON.stringify(result, null, 2)}\n`);
    return result.found ? 0 : 1;
  }

  if (command === 'decision-view') {
    const view = await buildDecisionWorkspaceView(common);
    if (format === 'human') {
      const lines = [
        `Decision Workspace Traceability View (#20): outcome=${view.overall_outcome} (structural=${view.structural_status}, proof=${view.proof_status})`,
        `Counts: total=${view.counts.total}, current=${view.counts.current}, incomplete=${view.counts.incomplete}, stale=${view.counts.stale}, missing=${view.counts.missing}, unsupported=${view.counts.unsupported}`,
      ];
      for (const ob of view.obligations) {
        lines.push(`  - ${ob.pilot_id}: outcome=${ob.outcome} [structural=${ob.structural_status}, proof=${ob.proof_status}] claims_proof=${ob.claims_structural_proof_coverage}`);
      }
      process.stdout.write(`${lines.join('\n')}\n`);
    } else {
      process.stdout.write(`${JSON.stringify(view, null, 2)}\n`);
    }
    return 0;
  }

  throw new Error('usage: node scripts/verify-traceability-pilot.mjs <generate|verify|query|decision-view> [options]');
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2)).then(
    (code) => { process.exitCode = code; },
    (error) => {
      console.error(error.message);
      process.exitCode = 1;
    },
  );
}
