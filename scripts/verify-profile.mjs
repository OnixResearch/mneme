#!/usr/bin/env node
// Independent Rust, Nix, and Rats candidate verification profiles emitting
// schema-versioned, fail-closed receipts (schema: "mneme.verification-profile.v1").
//
// Usage:
//   node scripts/verify-profile.mjs --profile <rust|nix|rats|all> [--dry-run] [--output FILE] [--root DIR] [--timeout-ms MS] [--no-fail-exit]
//   node scripts/verify-profile.mjs --aggregate-merged [--required rust,nix,rats] [--allow-dry-run] [--strict-exit]
import { createHash } from 'node:crypto';
import { mkdir, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { runCommand, unavailableExitCode } from './gate-process.mjs';
import { canonicalize, canonicalJson } from './openspec-slice.mjs';
import { readPin } from './verify-core-dependency.mjs';

export const PROFILE_SCHEMA = 'mneme.verification-profile.v1';
export const SUPPORTED_PROFILES = ['rust', 'nix', 'rats', 'all'];
export const REQUIRED_CAMPAIGN_PROFILES = ['rust', 'nix', 'rats'];

const defaultRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

const WORKSPACE_PACKAGES = [
  'mneme-notes',
  'mneme-build-info',
  'mneme-app',
  'mneme-desktop',
  'mneme-eval',
  'mneme-cli',
  'mneme-tablet',
];
const FORMAT_SCOPE = WORKSPACE_PACKAGES.flatMap((name) => ['-p', name]);

export const PROFILE_DEFINITIONS = Object.freeze({
  rust: Object.freeze([
    Object.freeze({
      id: 'core-pin',
      argv: Object.freeze(['node', 'scripts/verify-core-dependency.mjs', 'verify']),
      required: true,
    }),
    Object.freeze({
      id: 'rust-fmt',
      argv: Object.freeze(['cargo', 'fmt', ...FORMAT_SCOPE, '--', '--check']),
      required: true,
    }),
    Object.freeze({
      id: 'rust-clippy',
      argv: Object.freeze([
        'cargo', 'clippy', '--locked', '--workspace', '--all-targets', '--all-features', '--', '-D', 'warnings',
      ]),
      required: true,
    }),
    Object.freeze({
      id: 'rust-test',
      argv: Object.freeze(['cargo', 'test', '--locked', '--workspace', '--all-targets', '--all-features']),
      required: true,
    }),
    Object.freeze({
      id: 'rust-doctest',
      argv: Object.freeze(['cargo', 'test', '--locked', '--workspace', '--doc', '--all-features']),
      required: true,
    }),
    Object.freeze({
      id: 'octet-gate',
      argv: Object.freeze([
        'cargo-octet', 'check', '--workspace', '--cache', '--baseline', 'octet-baseline.json',
        '--', '--all-targets', '--all-features',
      ]),
      required: true,
    }),
  ]),
  nix: Object.freeze([
    Object.freeze({
      id: 'nix-package',
      argv: Object.freeze(['nix', 'build', '--no-link', '.#default']),
      required: true,
    }),
    Object.freeze({
      id: 'nix-checks',
      argv: Object.freeze(['nix', 'flake', 'check', '--no-write-lock-file']),
      required: true,
    }),
    Object.freeze({
      id: 'core-nix-checks',
      argv: Object.freeze(['node', 'scripts/verify-core-dependency.mjs', 'checks']),
      required: true,
    }),
    Object.freeze({
      id: 'installed-package',
      argv: Object.freeze(['node', 'scripts/verify-installed-package.mjs']),
      required: true,
    }),
  ]),
  rats: Object.freeze([
    Object.freeze({
      id: 'rats-desktop-test',
      argv: Object.freeze(['cargo', 'test', '--locked', '-p', 'mneme-desktop', '--all-targets', '--all-features']),
      required: true,
    }),
    Object.freeze({
      id: 'rats-native-ui',
      argv: Object.freeze(['node', 'scripts/verify-native-ui.mjs']),
      required: true,
    }),
  ]),
});

function fail(message) {
  throw new Error(`verify-profile: ${message}`);
}

function sha256Hex(text) {
  return createHash('sha256').update(text).digest('hex');
}

/** Return the ordered list of checks for a named profile. */
export function checksForProfile(profile, customDefinitions = PROFILE_DEFINITIONS) {
  if (!SUPPORTED_PROFILES.includes(profile)) {
    fail(`unknown profile ${JSON.stringify(profile)} (expected one of: ${SUPPORTED_PROFILES.join(', ')})`);
  }
  const source = profile === 'all'
    ? REQUIRED_CAMPAIGN_PROFILES.flatMap((name) => customDefinitions[name] ?? [])
    : (customDefinitions[profile] ?? []);
  if (!Array.isArray(source) || source.length === 0) {
    fail(`profile "${profile}" defines no required checks`);
  }
  return source.map((check) => ({
    argv: [...check.argv],
    id: check.id,
    required: check.required !== false,
  }));
}

/** Compute the content-addressed profile identity over profile checks and core pin. */
export function computeProfileIdentity(profile, checks, corePinRev) {
  const payload = canonicalJson({
    checks: checks.map((check) => ({
      argv: check.argv,
      id: check.id,
      required: check.required,
    })),
    core_pin_rev: corePinRev,
    profile,
    schema: PROFILE_SCHEMA,
  }, { compact: true });
  return `sha256:${sha256Hex(payload)}`;
}

async function executeCheck(check, { cwd, env, timeoutMs }) {
  const [program, ...args] = check.argv;
  const started = Date.now();
  try {
    const result = await runCommand(program, args, { cwd, env, timeoutMs });
    return {
      argv: check.argv,
      elapsed_ms: Math.max(0, Date.now() - started),
      error: null,
      exit_status: result.code ?? 0,
      id: check.id,
      required: check.required,
      signal: result.signal ?? null,
      status: 'pass',
    };
  } catch (error) {
    const elapsedMs = Math.max(0, Date.now() - started);
    const result = error?.result;
    const code = result?.code ?? (error?.code === 'ENOENT' ? 127 : 1);
    const signal = result?.signal ?? null;
    const status = code === unavailableExitCode ? 'unavailable' : 'fail';
    const message = error instanceof Error ? error.message.split('\n')[0] : String(error);
    return {
      argv: check.argv,
      elapsed_ms: elapsedMs,
      error: message,
      exit_status: code,
      id: check.id,
      required: check.required,
      signal,
      status,
    };
  }
}

/**
 * Run (or dry-run) an independent verification profile and return a
 * canonical `mneme.verification-profile.v1` receipt.
 */
export async function runVerificationProfile(
  profile,
  {
    root = defaultRoot,
    dryRun = false,
    timeoutMs = null,
    env = process.env,
    customDefinitions = PROFILE_DEFINITIONS,
    corePinRev = null,
  } = {},
) {
  const checks = checksForProfile(profile, customDefinitions);
  const resolvedCorePin = corePinRev ?? (await readPin(root)).revision;
  const profileIdentity = computeProfileIdentity(profile, checks, resolvedCorePin);

  if (dryRun) {
    return canonicalize({
      accepted: false,
      authority: 'local-observation-only',
      checks: checks.map((check) => ({
        argv: check.argv,
        elapsed_ms: 0,
        error: null,
        exit_status: null,
        id: check.id,
        required: check.required,
        signal: null,
        status: 'planned',
      })),
      core_pin_rev: resolvedCorePin,
      dry_run: true,
      elapsed_ms: 0,
      exit_status: 0,
      failed_checks: [],
      profile,
      profile_identity: profileIdentity,
      schema: PROFILE_SCHEMA,
      verdict: 'dry_run',
    });
  }

  const started = Date.now();
  const results = [];
  const failedChecks = [];
  let firstFailureExit = 0;

  for (const check of checks) {
    const outcome = await executeCheck(check, { cwd: root, env, timeoutMs });
    results.push(outcome);
    if (outcome.status !== 'pass') {
      failedChecks.push(outcome.id);
      if (firstFailureExit === 0) {
        firstFailureExit = typeof outcome.exit_status === 'number' && outcome.exit_status !== 0
          ? outcome.exit_status
          : 1;
      }
    }
  }

  const elapsedMs = Math.max(0, Date.now() - started);
  const passed = failedChecks.length === 0 && results.length === checks.length;

  return canonicalize({
    accepted: false,
    authority: 'local-observation-only',
    checks: results,
    core_pin_rev: resolvedCorePin,
    dry_run: false,
    elapsed_ms: elapsedMs,
    exit_status: passed ? 0 : firstFailureExit,
    failed_checks: failedChecks,
    profile,
    profile_identity: profileIdentity,
    schema: PROFILE_SCHEMA,
    verdict: passed ? 'pass' : 'fail',
  });
}

function parseMaybeJson(value) {
  if (typeof value === 'string') {
    try {
      return JSON.parse(value);
    } catch {
      return null;
    }
  }
  return value && typeof value === 'object' ? value : null;
}

/**
 * Strictly evaluate a merged array of profile receipts (as emitted by a
 * Lattice `Merge(policy = "all")` node) against `requiredProfiles`.
 * Fail-closed: any missing, malformed, wrong-schema, drifted-pin, or non-pass
 * receipt yields `{ passed: false, token: "FAIL", reasons: [...] }`.
 */
export function aggregateMergedReceipts(
  rawInput,
  { requiredProfiles = REQUIRED_CAMPAIGN_PROFILES, allowDryRun = false } = {},
) {
  const reasons = [];
  const parsed = parseMaybeJson(rawInput);
  if (!Array.isArray(parsed)) {
    return { passed: false, reasons: ['merged payload is not a JSON array'], token: 'FAIL' };
  }

  const byProfile = new Map();
  let observedPin = null;

  for (const [index, entry] of parsed.entries()) {
    const candidate = entry && typeof entry === 'object' && 'value' in entry
      ? parseMaybeJson(entry.value)
      : parseMaybeJson(entry);
    if (!candidate || typeof candidate !== 'object') {
      reasons.push(`entry[${index}] is not a valid JSON receipt`);
      continue;
    }
    if (candidate.schema !== PROFILE_SCHEMA) {
      reasons.push(`entry[${index}] has unexpected schema ${JSON.stringify(candidate.schema)}`);
      continue;
    }
    if (typeof candidate.profile !== 'string' || !REQUIRED_CAMPAIGN_PROFILES.includes(candidate.profile)) {
      reasons.push(`entry[${index}] has invalid profile ${JSON.stringify(candidate.profile)}`);
      continue;
    }
    if (byProfile.has(candidate.profile)) {
      reasons.push(`duplicate receipt for profile "${candidate.profile}"`);
      continue;
    }
    if (typeof candidate.core_pin_rev !== 'string' || !/^[a-f0-9]{40}$/.test(candidate.core_pin_rev)) {
      reasons.push(`profile "${candidate.profile}" has invalid core_pin_rev`);
      continue;
    }
    if (observedPin === null) {
      observedPin = candidate.core_pin_rev;
    } else if (candidate.core_pin_rev !== observedPin) {
      reasons.push(`profile "${candidate.profile}" core_pin_rev drifted from ${observedPin}`);
      continue;
    }
    if (!Array.isArray(candidate.checks) || candidate.checks.length === 0) {
      reasons.push(`profile "${candidate.profile}" has empty checks list`);
      continue;
    }
    if (!Array.isArray(candidate.failed_checks) || candidate.failed_checks.length > 0) {
      reasons.push(`profile "${candidate.profile}" reported failed checks: ${(candidate.failed_checks ?? []).join(', ')}`);
      continue;
    }
    const validDryRun = allowDryRun && candidate.dry_run === true && candidate.verdict === 'dry_run';
    const validPass = candidate.dry_run === false
      && candidate.verdict === 'pass'
      && candidate.exit_status === 0
      && candidate.checks.every((check) => check.status === 'pass' && check.exit_status === 0);
    if (!validPass && !validDryRun) {
      reasons.push(`profile "${candidate.profile}" verdict is ${JSON.stringify(candidate.verdict)} (dry_run=${Boolean(candidate.dry_run)})`);
      continue;
    }
    byProfile.set(candidate.profile, candidate);
  }

  for (const required of requiredProfiles) {
    if (!byProfile.has(required)) {
      reasons.push(`missing passing receipt for required profile "${required}"`);
    }
  }

  const passed = reasons.length === 0 && requiredProfiles.length > 0;
  return {
    passed,
    reasons,
    token: passed ? 'PASS' : 'FAIL',
  };
}

async function readStdin() {
  const chunks = [];
  for await (const chunk of process.stdin) {
    chunks.push(typeof chunk === 'string' ? Buffer.from(chunk) : chunk);
  }
  return Buffer.concat(chunks).toString('utf8');
}

function parseArgs(argv) {
  const options = {
    aggregateMerged: false,
    allowDryRun: false,
    dryRun: false,
    help: false,
    noFailExit: false,
    output: null,
    profile: null,
    required: [...REQUIRED_CAMPAIGN_PROFILES],
    root: defaultRoot,
    strictExit: false,
    timeoutMs: null,
  };
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === '--profile') {
      const next = argv[++i];
      if (!next) fail('--profile requires a value (rust | nix | rats | all)');
      options.profile = next;
    } else if (arg === '--dry-run') {
      options.dryRun = true;
    } else if (arg === '--no-fail-exit') {
      options.noFailExit = true;
    } else if (arg === '--aggregate-merged') {
      options.aggregateMerged = true;
    } else if (arg === '--allow-dry-run') {
      options.allowDryRun = true;
    } else if (arg === '--strict-exit') {
      options.strictExit = true;
    } else if (arg === '--required') {
      const next = argv[++i];
      if (!next) fail('--required requires a comma-separated list of profile names');
      options.required = next.split(',').map((item) => item.trim()).filter(Boolean);
    } else if (arg === '--output') {
      const next = argv[++i];
      if (!next) fail('--output requires a file path');
      options.output = path.resolve(next);
    } else if (arg === '--root') {
      const next = argv[++i];
      if (!next) fail('--root requires a directory path');
      options.root = path.resolve(next);
    } else if (arg === '--timeout-ms') {
      const next = Number(argv[++i]);
      if (!Number.isInteger(next) || next <= 0) fail('--timeout-ms must be a positive integer');
      options.timeoutMs = next;
    } else if (arg === '--help' || arg === '-h') {
      options.help = true;
    } else {
      fail(`unknown argument "${arg}"`);
    }
  }
  return options;
}

async function main(argv) {
  const options = parseArgs(argv);
  if (options.help) {
    process.stdout.write(
      'Usage: node scripts/verify-profile.mjs --profile <rust|nix|rats|all> [--dry-run] [--output FILE] [--root DIR] [--timeout-ms MS] [--no-fail-exit]\n'
      + '       node scripts/verify-profile.mjs --aggregate-merged [--required rust,nix,rats] [--allow-dry-run] [--strict-exit]\n',
    );
    return 0;
  }

  if (options.aggregateMerged) {
    const raw = await readStdin();
    const summary = aggregateMergedReceipts(raw, {
      allowDryRun: options.allowDryRun,
      requiredProfiles: options.required,
    });
    if (!summary.passed && summary.reasons.length > 0) {
      process.stderr.write(`${summary.reasons.join('\n')}\n`);
    }
    process.stdout.write(summary.token);
    return options.strictExit && !summary.passed ? 1 : 0;
  }

  if (!options.profile) {
    fail('--profile is required (rust | nix | rats | all)');
  }

  const receipt = await runVerificationProfile(options.profile, {
    dryRun: options.dryRun,
    root: options.root,
    timeoutMs: options.timeoutMs,
  });
  const serialized = canonicalJson(receipt);
  if (options.output) {
    await mkdir(path.dirname(options.output), { recursive: true });
    await writeFile(options.output, serialized, 'utf8');
  }
  process.stdout.write(serialized);
  if (options.dryRun || receipt.verdict === 'pass' || options.noFailExit) {
    return 0;
  }
  return receipt.exit_status || 1;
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
