#!/usr/bin/env node
// Self-telemetry benchmark & static-debt observer for autonomous Mneme
// self-improvement (`mneme.lab-run.v1`). Runs zero-dep on Node 22+ stdlib.
//
//   node scripts/self-bench.mjs [--vault DIR] [--out-dir DIR] [--ingest]
//                               [--with-planning] [--compare BASELINE_RESULTS_JSON]
//                               [--json]
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { performance } from 'node:perf_hooks';
import { fileURLToPath } from 'node:url';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const DEFAULT_VAULT = path.join(ROOT, '.runtime', 'dogfood-vault');
const OPS_SCOPE = 'project:mneme-ops';
const CODE_SCOPE = 'project:mneme';
const REPO_NAME = 'OnixResearch/mneme';
const MAX_BUFFER = 64 * 1024 * 1024;

export const DEFAULT_SLOS_MS = {
  'check-arch': 500,
  'workspace-status': 1500,
  'playbook-list': 500,
  'code-index-noop': 1000,
  'check-planning': 15000,
};

function resolveMnemeBin(root = ROOT) {
  const targetDir = process.env.CARGO_TARGET_DIR || path.join(root, 'target');
  const candidates = [
    process.env.MNEME_BIN,
    path.join(targetDir, 'debug', 'mneme'),
    path.join(root, 'target', 'debug', 'mneme'),
  ].filter(Boolean);
  for (const candidate of candidates) {
    try {
      fs.accessSync(candidate, fs.constants.X_OK);
      return candidate;
    } catch {
      // keep searching
    }
  }
  return 'mneme';
}

function readGitHead(root = ROOT) {
  const res = spawnSync('git', ['rev-parse', 'HEAD'], { cwd: root, encoding: 'utf8' });
  if (res.status === 0 && /^[0-9a-f]{40}$/.test(res.stdout.trim())) {
    return res.stdout.trim();
  }
  return '0000000000000000000000000000000000000000';
}

function timeCommand(name, command, args, sloMs, cwd = ROOT) {
  const t0 = performance.now();
  const res = spawnSync(command, args, {
    cwd,
    encoding: 'utf8',
    maxBuffer: MAX_BUFFER,
  });
  const elapsedMs = Math.round((performance.now() - t0) * 10) / 10;
  const exitOk = !res.error && res.status === 0;
  const withinSlo = elapsedMs <= sloMs;
  const outcome = exitOk && withinSlo ? 'verified' : 'falsified';
  const reason = !exitOk
    ? `command failed (status=${res.status ?? 'error'}): ${(res.error?.message || res.stderr || '').trim().slice(0, 200)}`
    : !withinSlo
      ? `latency ${elapsedMs}ms exceeded SLO ${sloMs}ms`
      : null;
  return {
    name,
    outcome,
    elapsed_ms: elapsedMs,
    slo_ms: sloMs,
    exit_code: res.status ?? 1,
    reason,
  };
}

export function readStaticDebtSnapshot(root = ROOT) {
  const baselinePath = path.join(root, 'octet-baseline.json');
  const locPath = path.join(root, 'scripts', 'loc-ceilings.json');
  const suppPath = path.join(root, 'scripts', 'suppression-ceilings.json');
  const dylintPath = path.join(root, 'dylint.toml');

  const byLint = new Map();
  if (fs.existsSync(baselinePath)) {
    const baseline = JSON.parse(fs.readFileSync(baselinePath, 'utf8'));
    for (const finding of baseline.findings ?? []) {
      const lint = finding.lint ?? finding.rule ?? 'unknown';
      const entry = byLint.get(lint) ?? { count: 0, files: new Set() };
      entry.count += 1;
      if (finding.file) entry.files.add(finding.file);
      byLint.set(lint, entry);
    }
  }

  let denyLints = new Set();
  let disabledLints = new Set();
  if (fs.existsSync(dylintPath)) {
    const text = fs.readFileSync(dylintPath, 'utf8');
    const disabledMatch = text.match(/disabled_lints\s*=\s*\[([\s\S]*?)\]/);
    if (disabledMatch) {
      for (const match of disabledMatch[1].matchAll(/"([a-z0-9_]+)"/g)) {
        disabledLints.add(match[1]);
      }
    }
    for (const match of text.matchAll(/^([a-z0-9_]+)\s*=\s*"deny"/gm)) {
      denyLints.add(match[1]);
    }
  }

  const lowCountLints = [...byLint.entries()]
    .filter(([lint, info]) => !denyLints.has(lint) && info.count > 0 && info.count <= 30)
    .map(([lint, info]) => ({
      lint,
      count: info.count,
      disabled: disabledLints.has(lint),
      files: [...info.files].sort(),
    }))
    .sort((a, b) => a.count - b.count || a.lint.localeCompare(b.lint));

  const monoliths = [];
  if (fs.existsSync(locPath)) {
    const locData = JSON.parse(fs.readFileSync(locPath, 'utf8'));
    for (const [file, ceiling] of Object.entries(locData.ceilings ?? {})) {
      monoliths.push({ file, ceiling });
    }
    monoliths.sort((a, b) => b.ceiling - a.ceiling || a.file.localeCompare(b.file));
  }

  let suppressionCount = 0;
  if (fs.existsSync(suppPath)) {
    const suppData = JSON.parse(fs.readFileSync(suppPath, 'utf8'));
    for (const perFile of Object.values(suppData.ceilings ?? {})) {
      for (const n of Object.values(perFile ?? {})) suppressionCount += Number(n) || 0;
    }
  }

  return {
    deny_lint_count: denyLints.size,
    disabled_lint_count: disabledLints.size,
    bug_class_suppression_ceiling: suppressionCount,
    low_count_lints: lowCountLints,
    monolith_count: monoliths.length,
    top_monoliths: monoliths.slice(0, 10),
  };
}

export function compareSelfBenchResults(baseline, candidate, { maxRegressionRatio = 0.25, noiseFloorMs = 50 } = {}) {
  const regressions = [];
  const improvements = [];
  const baseByName = new Map((baseline.arms ?? []).map((arm) => [arm.name, arm]));
  for (const arm of candidate.arms ?? []) {
    if (arm.outcome !== 'verified') {
      regressions.push(`${arm.name}: candidate outcome is ${arm.outcome} (${arm.reason ?? 'failed'})`);
      continue;
    }
    const base = baseByName.get(arm.name);
    if (!base) continue;
    const deltaMs = Math.round((arm.elapsed_ms - base.elapsed_ms) * 10) / 10;
    const allowedMs = Math.max(base.elapsed_ms * (1 + maxRegressionRatio), base.elapsed_ms + noiseFloorMs);
    if (arm.elapsed_ms > allowedMs) {
      regressions.push(`${arm.name}: regressed ${base.elapsed_ms}ms -> ${arm.elapsed_ms}ms (+${deltaMs}ms)`);
    } else if (deltaMs < -noiseFloorMs) {
      improvements.push(`${arm.name}: improved ${base.elapsed_ms}ms -> ${arm.elapsed_ms}ms (${deltaMs}ms)`);
    }
  }
  const baseSupp = baseline.debt?.bug_class_suppression_ceiling ?? 0;
  const candSupp = candidate.debt?.bug_class_suppression_ceiling ?? 0;
  if (candSupp > baseSupp) {
    regressions.push(`bug_class_suppression_ceiling increased ${baseSupp} -> ${candSupp}`);
  }
  return {
    passed: regressions.length === 0,
    regressions,
    improvements,
  };
}

function buildSummaryMarkdown(rev, arms, debt, comparison) {
  const lines = [
    `# Mneme Self-Telemetry Run (\`${rev.slice(0, 8)}\`)`,
    '',
    '| Arm | Outcome | Elapsed (ms) | SLO (ms) |',
    '| --- | --- | ---: | ---: |',
    ...arms.map((arm) => `| \`${arm.name}\` | \`${arm.outcome}\` | ${arm.elapsed_ms} | ${arm.slo_ms} |`),
    '',
    `- Octet deny lints: **${debt.deny_lint_count}** (disabled: ${debt.disabled_lint_count}, low-count burn-down candidates: ${debt.low_count_lints.length})`,
    `- Bug-class suppression ceiling: **${debt.bug_class_suppression_ceiling}**`,
    `- Grandfathered Rust monoliths (>1,500 LoC): **${debt.monolith_count}**`,
  ];
  if (comparison) {
    lines.push(`- Comparison vs baseline: **${comparison.passed ? 'PASS' : 'REGRESSION'}**`);
    for (const r of comparison.regressions) lines.push(`  - REGRESSION: ${r}`);
    for (const imp of comparison.improvements) lines.push(`  - IMPROVED: ${imp}`);
  }
  return `${lines.join('\n')}\n`;
}

function writeLabRunDir(runDir, inputs, results, summaryMd) {
  fs.mkdirSync(runDir, { recursive: true });
  fs.writeFileSync(path.join(runDir, 'inputs.json'), `${JSON.stringify(inputs, null, 2)}\n`);
  fs.writeFileSync(path.join(runDir, 'results.json'), `${JSON.stringify(results, null, 2)}\n`);
  fs.writeFileSync(path.join(runDir, 'summary.md'), summaryMd);
  fs.writeFileSync(path.join(runDir, 'COMPLETE'), '');
}

function parseArgs(argv) {
  const opts = {
    vault: process.env.MNEME_DOGFOOD_VAULT ? path.resolve(ROOT, process.env.MNEME_DOGFOOD_VAULT) : DEFAULT_VAULT,
    outDir: null,
    ingest: false,
    withPlanning: false,
    compare: null,
    json: false,
  };
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === '--vault') opts.vault = path.resolve(ROOT, argv[++i]);
    else if (arg === '--out-dir') opts.outDir = path.resolve(ROOT, argv[++i]);
    else if (arg === '--ingest') opts.ingest = true;
    else if (arg === '--with-planning') opts.withPlanning = true;
    else if (arg === '--compare') opts.compare = path.resolve(ROOT, argv[++i]);
    else if (arg === '--json') opts.json = true;
  }
  return opts;
}

function main() {
  const opts = parseArgs(process.argv.slice(2));
  const mnemeBin = resolveMnemeBin(ROOT);
  const rev = readGitHead(ROOT);
  const hasVault = fs.existsSync(path.join(opts.vault, 'ledger.sqlite3'));

  const arms = [
    timeCommand(
      'check-arch',
      mnemeBin,
      ['check', 'docs/architecture.mneme', '--strict', '--json'],
      DEFAULT_SLOS_MS['check-arch'],
    ),
  ];

  if (hasVault) {
    // Ensure code index is at HEAD before timing the incremental no-op arm so
    // catch-up indexing after a commit does not masquerade as a no-op regression.
    spawnSync(
      mnemeBin,
      ['code', 'index', opts.vault, '.', '--scope', CODE_SCOPE, '--repo', REPO_NAME],
      { cwd: ROOT, encoding: 'utf8', maxBuffer: MAX_BUFFER },
    );
    arms.push(
      timeCommand(
        'workspace-status',
        mnemeBin,
        ['workspace', 'status', opts.vault],
        DEFAULT_SLOS_MS['workspace-status'],
      ),
      timeCommand(
        'playbook-list',
        mnemeBin,
        ['playbook', 'list', '--workspace', opts.vault, '--scope', OPS_SCOPE, '--json'],
        DEFAULT_SLOS_MS['playbook-list'],
      ),
      timeCommand(
        'code-index-noop',
        mnemeBin,
        ['code', 'index', opts.vault, '.', '--scope', CODE_SCOPE, '--repo', REPO_NAME],
        DEFAULT_SLOS_MS['code-index-noop'],
      ),
    );
  }

  if (opts.withPlanning) {
    arms.push(
      timeCommand(
        'check-planning',
        process.execPath,
        ['scripts/check-planning.mjs'],
        DEFAULT_SLOS_MS['check-planning'],
      ),
    );
  }

  const debt = readStaticDebtSnapshot(ROOT);
  const allVerified = arms.every((arm) => arm.outcome === 'verified') && debt.bug_class_suppression_ceiling === 0;
  const inputs = {
    schema: 'mneme.lab-run.v1',
    suite: 'self-telemetry',
    target_repo: REPO_NAME,
    target_rev: rev,
    vault_present: hasVault,
    slos_ms: DEFAULT_SLOS_MS,
  };
  const results = {
    schema: 'mneme.self-bench-results.v1',
    outcome: allVerified ? 'verified' : 'falsified',
    target_repo: REPO_NAME,
    target_rev: rev,
    arms,
    debt,
  };

  let comparison = null;
  if (opts.compare) {
    const baseline = JSON.parse(fs.readFileSync(opts.compare, 'utf8'));
    comparison = compareSelfBenchResults(baseline, results);
    results.comparison = comparison;
    if (!comparison.passed) results.outcome = 'falsified';
  }

  const stamp = new Date().toISOString().replace(/[:.]/g, '-');
  const runDir = opts.outDir ?? path.join(ROOT, '.runtime', 'self-bench', `${rev.slice(0, 8)}-${stamp}`);
  writeLabRunDir(runDir, inputs, results, buildSummaryMarkdown(rev, arms, debt, comparison));

  let ingested = null;
  if (opts.ingest && hasVault) {
    const ingestRes = spawnSync(
      mnemeBin,
      [
        'lab', 'ingest', opts.vault, runDir,
        '--lab', 'mneme-self',
        '--suite', 'self-telemetry',
        '--target-repo', REPO_NAME,
        '--target-rev', rev,
        '--flake-lock', path.join(ROOT, 'flake.lock'),
        '--scope', OPS_SCOPE,
      ],
      { cwd: ROOT, encoding: 'utf8', maxBuffer: MAX_BUFFER },
    );
    if (ingestRes.status !== 0) {
      console.error(`mneme lab ingest failed: ${(ingestRes.stderr || ingestRes.stdout).trim()}`);
      process.exit(1);
    }
    ingested = JSON.parse(ingestRes.stdout);
  }

  const output = {
    schema: 'mneme.self-bench-report.v1',
    run_dir: runDir,
    outcome: results.outcome,
    target_rev: rev,
    arms,
    debt,
    comparison,
    ingested,
  };

  if (opts.json) {
    process.stdout.write(`${JSON.stringify(output, null, 2)}\n`);
  } else {
    process.stdout.write(buildSummaryMarkdown(rev, arms, debt, comparison));
    console.log(`Run directory: ${runDir}`);
    if (ingested) {
      console.log(`Ingested into ${opts.vault} (${OPS_SCOPE}): revision=${ingested.revision} records=${ingested.recordsWritten}`);
    }
  }

  if (results.outcome !== 'verified') {
    process.exit(1);
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main();
}
