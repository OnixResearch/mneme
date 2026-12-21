#!/usr/bin/env node
// Deterministic self-improvement target selector (`mneme.self-improve-target.v1`).
// Reads Mneme's dogfood vault (`lab frontier`, `explore platonic`, `playbook list`)
// plus static debt ratchets (`octet-baseline.json`, `scripts/loc-ceilings.json`)
// and emits ONE bounded, falsifiable, non-promoting target proposal.
//
//   node scripts/propose-self-improve.mjs [--vault DIR] [--bench-results PATH] [--limit N]
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { readStaticDebtSnapshot } from './self-bench.mjs';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const DEFAULT_VAULT = path.join(ROOT, '.runtime', 'dogfood-vault');
const OPS_SCOPE = 'project:mneme-ops';
const CODE_SCOPE = 'project:mneme';
const MAX_BUFFER = 64 * 1024 * 1024;

function resolveMnemeBin(root = ROOT) {
  const targetDir = process.env.CARGO_TARGET_DIR || path.join(root, 'target');
  for (const candidate of [
    process.env.MNEME_BIN,
    path.join(targetDir, 'debug', 'mneme'),
    path.join(root, 'target', 'debug', 'mneme'),
  ].filter(Boolean)) {
    try {
      fs.accessSync(candidate, fs.constants.X_OK);
      return candidate;
    } catch {
      // continue
    }
  }
  return 'mneme';
}

function tryRunJson(command, args, cwd = ROOT) {
  const res = spawnSync(command, args, { cwd, encoding: 'utf8', maxBuffer: MAX_BUFFER });
  if (res.error || res.status !== 0) return null;
  try {
    return JSON.parse(res.stdout);
  } catch {
    return null;
  }
}

export function kilnUnitForFile(relPath) {
  if (relPath.startsWith('crates/mneme-cli/src/')) {
    const parts = relPath.split('/');
    return parts.length >= 5 ? `crates/mneme-cli/src/${parts[3]}*` : 'crates/mneme-cli/src/*';
  }
  if (relPath.startsWith('crates/mneme-desktop/src/')) {
    const parts = relPath.split('/');
    return parts.length >= 5 ? `crates/mneme-desktop/src/${parts[3]}/*` : 'crates/mneme-desktop/src/*';
  }
  if (relPath.startsWith('crates/mneme-eval/src/')) return 'crates/mneme-eval/src/*';
  if (relPath.startsWith('crates/mneme-app/src/')) return 'crates/mneme-app/src/*';
  if (relPath.startsWith('crates/mneme-notes/')) return 'crates/mneme-notes';
  if (relPath.startsWith('crates/mneme-build-info/')) return 'crates/mneme-build-info';
  if (relPath.startsWith('crates/mneme-tablet/')) return 'crates/mneme-tablet';
  if (relPath.startsWith('scripts/')) return 'scripts';
  if (relPath.startsWith('workflows/')) return 'workflows';
  if (relPath.startsWith('docs/')) return 'docs';
  return relPath;
}

export function selectSelfImprovementTarget({
  benchResults = null,
  debt,
  platonic = null,
  blockedTargetIds = [],
  playbooks = [],
  limit = 5,
}) {
  const blocked = new Set(blockedTargetIds);
  const candidates = [];

  // Priority 1: Any SLO regression or failing self-telemetry arm.
  for (const arm of benchResults?.arms ?? []) {
    if (arm.outcome !== 'verified') {
      const id = `slo-regression:${arm.name}`;
      candidates.push({
        id,
        category: 'slo-regression',
        priority: 1,
        score: 10000 + Math.round(arm.elapsed_ms),
        title: `Fix self-telemetry SLO regression in ${arm.name}`,
        reason: arm.reason ?? `arm ${arm.name} reported ${arm.outcome}`,
        kiln_units: ['crates/mneme-cli/src/*', 'scripts'],
        acceptance_predicate: `node scripts/self-bench.mjs reports arm '${arm.name}' verified within ${arm.slo_ms}ms with 0 regressions`,
      });
    }
  }

  // Priority 2: Low-count disabled/warn Octet lints ready for burn-down -> deny promotion.
  for (const item of debt?.low_count_lints ?? []) {
    const id = `octet-burndown:${item.lint}`;
    const units = [...new Set(['dylint.toml', ...item.files.map(kilnUnitForFile)])].sort();
    candidates.push({
      id,
      category: 'octet-lint-burndown',
      priority: 2,
      score: Math.max(100, 5000 - item.count * 100),
      title: `Burn down Octet lint '${item.lint}' (${item.count} finding(s)) and promote to deny`,
      reason: `Only ${item.count} finding(s) remain across ${item.files.length} file(s); burning down unlocks permanent deny ratchet in dylint.toml`,
      files: item.files,
      kiln_units: units,
      acceptance_predicate: `cargo-octet reports 0 findings for '${item.lint}', dylint.toml sets ${item.lint} = "deny", and 0 bug-class suppressions remain`,
    });
  }

  // Priority 3: Largest grandfathered production Rust monoliths (>2,500 LoC).
  for (const monolith of debt?.top_monoliths ?? []) {
    if (monolith.ceiling <= 2500) continue;
    const id = `monolith-split:${monolith.file}`;
    candidates.push({
      id,
      category: 'monolith-decomposition',
      priority: 3,
      score: monolith.ceiling,
      title: `Decompose Rust monolith ${monolith.file} (${monolith.ceiling} LoC)`,
      reason: `File sits at ${monolith.ceiling} LoC (limit 1,500 LoC), increasing compile times and multi-agent Kiln contention`,
      files: [monolith.file],
      kiln_units: [kilnUnitForFile(monolith.file), 'scripts'],
      acceptance_predicate: `Split ${monolith.file} into cohesive submodules, run 'node scripts/check-repo-policy.mjs --lower-loc-ceilings', and pass clippy/nextest/octet-guard with 0 regressions`,
    });
  }

  // Priority 4: High-degree unbound code gold from `mneme explore platonic`.
  for (const item of platonic?.unbound_code_gold ?? []) {
    if (!item.path || item.path.includes('tests')) continue;
    const id = `platonic-gold:${item.path}:${item.label}`;
    candidates.push({
      id,
      category: 'platonic-unbound-gold',
      priority: 4,
      score: Math.round(item.score ?? item.degree ?? 0),
      title: `Document & contract-bind high-degree symbol ${item.label} (${item.path})`,
      reason: item.reason ?? `high-degree symbol (${item.degree}) lacks linked decisions or contracts`,
      files: [item.path],
      kiln_units: [kilnUnitForFile(item.path), 'docs'],
      acceptance_predicate: `Bind ${item.label} contract/decision in docs/architecture.mneme or vault decision and pass 'just check-arch'`,
    });
  }

  const eligible = candidates
    .filter((candidate) => !blocked.has(candidate.id))
    .sort((a, b) => a.priority - b.priority || b.score - a.score || a.id.localeCompare(b.id));

  const selected = eligible[0] ?? null;
  return {
    schema: 'mneme.self-improve-target.v1',
    epistemic_layer: 'proposed',
    grants_acceptance: false,
    status: selected ? 'proposed' : 'idle',
    selected,
    candidates: eligible.slice(0, limit),
    blocked_target_ids: [...blocked].sort(),
    active_playbooks: playbooks.map((p) => ({
      playbook_id: p.playbookId,
      title: p.title,
      status: p.eligibility?.status ?? 'unknown',
    })),
  };
}

function parseArgs(argv) {
  const opts = {
    vault: process.env.MNEME_DOGFOOD_VAULT ? path.resolve(ROOT, process.env.MNEME_DOGFOOD_VAULT) : DEFAULT_VAULT,
    benchResults: null,
    limit: 5,
  };
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === '--vault') opts.vault = path.resolve(ROOT, argv[++i]);
    else if (arg === '--bench-results') opts.benchResults = path.resolve(ROOT, argv[++i]);
    else if (arg === '--limit') opts.limit = Math.max(1, Number(argv[++i]) || 5);
  }
  return opts;
}

function main() {
  const opts = parseArgs(process.argv.slice(2));
  const mnemeBin = resolveMnemeBin(ROOT);
  const hasVault = fs.existsSync(path.join(opts.vault, 'ledger.sqlite3'));

  let benchResults = null;
  if (opts.benchResults && fs.existsSync(opts.benchResults)) {
    benchResults = JSON.parse(fs.readFileSync(opts.benchResults, 'utf8'));
  }

  const debt = readStaticDebtSnapshot(ROOT);
  const platonic = hasVault
    ? tryRunJson(mnemeBin, ['explore', 'platonic', opts.vault, '--scope', CODE_SCOPE, '--limit', '10', '--json'])
    : null;
  const frontier = hasVault
    ? tryRunJson(mnemeBin, ['lab', 'frontier', opts.vault, '--scope', OPS_SCOPE])
    : null;
  const playbookResp = hasVault
    ? tryRunJson(mnemeBin, ['playbook', 'list', '--workspace', opts.vault, '--scope', OPS_SCOPE, '--json'])
    : null;

  const blockedTargetIds = (frontier?.activeNoGoBlockers ?? [])
    .map((blocker) => blocker.target ?? blocker.suite ?? blocker.id)
    .filter(Boolean);

  const proposal = selectSelfImprovementTarget({
    benchResults,
    debt,
    platonic,
    blockedTargetIds,
    playbooks: playbookResp?.playbooks ?? [],
    limit: opts.limit,
  });

  process.stdout.write(`${JSON.stringify(proposal, null, 2)}\n`);
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main();
}
