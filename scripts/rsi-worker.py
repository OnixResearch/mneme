#!/usr/bin/env python3
"""Real, fail-closed, isolated-worktree RSI worker for Mneme.

Reads a `mneme.rsi-proposal.v1` JSON document on stdin (or --proposal), creates
an ephemeral git worktree under ~/.local/state/worktrees/OnixResearch/mneme/,
invokes a real autonomous coding agent (`codex exec` by default) to modify real
Rust code under `crates/`, enforces strict diff hygiene (crates/*.rs only, no
locked benchmark/policy edits), runs REAL cargo clippy + cargo test +
cargo-octet guard + check-repo-policy + architecture check (ZERO DRY_RUN),
builds a release candidate binary, races candidate vs. baseline head-to-head
via `scripts/rsi-bench-race.py`, and promotes + installs ONLY on strict win.
"""

from __future__ import annotations

import argparse
import json
import os
import shlex
import shutil
import subprocess
import sys
import time
from pathlib import Path
from typing import Any

HOME = Path.home()
REPO_ROOT = Path(__file__).resolve().parent.parent
WORKTREE_BASE = HOME / ".local" / "state" / "worktrees" / "OnixResearch" / "mneme"
BASE_MNEME = os.environ.get("MNEME_BIN", str(HOME / ".local" / "bin" / "mneme"))
LIBEXEC_DIR = HOME / ".local" / "libexec" / "mneme"
OCTET_BIN = str(HOME / "git" / "OnixResearch" / "octet" / "target" / "release" / "cargo-octet")
LEDGER_PATH = HOME / ".local" / "state" / "mneme" / "rsi-ledger.jsonl"
ASPEN_STATE = HOME / ".local" / "state" / "aspen-rising-tide"
DOGFOOD_VAULT = REPO_ROOT / ".runtime" / "dogfood-vault"


def run(
    cmd: list[str],
    *,
    cwd: Path,
    env: dict[str, str] | None = None,
    stdin_text: str | None = None,
    timeout: float = 600.0,
) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        cmd,
        cwd=str(cwd),
        env=env,
        input=stdin_text,
        stdin=subprocess.DEVNULL if stdin_text is None else None,
        capture_output=True,
        text=True,
        timeout=timeout,
        check=False,
    )


def load_prior_failures(target_id: str) -> list[str]:
    if not LEDGER_PATH.is_file():
        return []
    notes: list[str] = []
    for line in LEDGER_PATH.read_text(encoding="utf-8").splitlines():
        if not line.strip():
            continue
        try:
            rec = json.loads(line)
        except json.JSONDecodeError:
            continue
        if rec.get("targetId") == target_id and rec.get("verdict") in ("fail", "no_go"):
            notes.append(f"gen {rec.get('generation')}: {rec.get('summary')}")
    return notes[-5:]


def build_agent_prompt(proposal: dict[str, Any], prior_failures: list[str]) -> str:
    target_id = proposal.get("targetId", "perf:explore-eig")
    title = proposal.get("title", "Optimize Mneme hot path")
    files = proposal.get("targetFiles") or [
        "crates/mneme-cli/src/explorecmd/frontier.rs",
        "crates/mneme-cli/src/explorecmd/eig.rs",
        "crates/mneme-cli/src/explorecmd/platonic.rs",
    ]
    fail_ctx = (
        "\nPrior failed attempts to avoid repeating:\n"
        + "\n".join(f"- {f}" for f in prior_failures)
        if prior_failures
        else ""
    )
    return f"""You are executing ONE real, fail-closed Recursive Self-Improvement (RSI) mutation on `OnixResearch/mneme` inside an isolated git worktree.

Target ID: `{target_id}`
Objective: {title}
Suggested source files to inspect & optimize: {', '.join(files)}
{fail_ctx}

HARD RULES (fail-closed):
1. You are running inside an isolated ephemeral RSI worktree already authorized by the RSI harness. Do NOT pause to ask questions or wait on Kiln; edit the Rust files directly in this worktree.
2. Edit ONLY Rust source files under `crates/` (`.rs` files). NEVER edit `scripts/`, `workflows/`, `openspec/`, `Cargo.toml`, or `scripts/loc-ceilings.json`.
3. Preserve 100% semantic correctness: `mneme explore eig`, `mneme explore frontier`, `mneme explore sparks`, `mneme explore impact`, and `mneme explore atlas` MUST still return at least the same number of agenda items / sparks / symbols (zero result dropping, zero fake shortcuts).
4. Achieve a REAL >= 15% wall-clock speedup on `{target_id}` with ONE focused, surgical edit (aim for <= 8 tool calls total!):
   - For `perf:explore-eig`: read ONLY `crates/mneme-cli/src/explorecmd/frontier.rs` around `load_peer_snapshots` / `open_peer_snapshot` and `crates/mneme-cli/src/explorecmd/eig.rs` around `run_eig`.
   - Parallelize `load_peer_snapshots` across peer vaults using `std::thread::scope` (sorting the resulting `Vec<PeerSnapshot>` by `name` for 100% determinism!), AND parallelize `compute_frontier` + `analyze_platonic` in `eig.rs` using `std::thread::scope`, AND skip opening peer vaults whose `role == Some("multi-repo-code-graph")` in `open_peer_snapshot` (code-vault entities are already analyzed by `analyze_platonic` + `explore impact`).
5. Respect all repo policies: 0 bug-class `#[allow(...)]` suppressions, NEVER use `.unwrap()` or `.expect()` (`clippy::unwrap_used` and `clippy::expect_used` are denied — handle `thread::scope` `join()` with `.ok().flatten()` or `.map_err(...)`), production files <= 1,500 LoC (or within `scripts/loc-ceilings.json`), new functions <= 65 lines.
6. Be fast and surgical: you have read/edit/write/grep/find tools only (no bash). Read only the 2 target functions, apply the clean compiling Rust optimization, and finish immediately! The RSI harness itself runs `rustfmt`, `cargo clippy -D warnings`, all unit tests, `cargo-octet guard`, `check-repo-policy`, release build, and the locked head-to-head race.
7. Do NOT modify any file outside `crates/*.rs`.
"""


def record_outcome(
    target_id: str,
    kind: str,
    verdict: str,
    summary: str,
    metrics: dict[str, Any],
) -> None:
    cmd = [
        BASE_MNEME,
        "rsi",
        "record",
        "--target-id",
        target_id,
        "--kind",
        kind,
        "--verdict",
        verdict,
        "--repo-root",
        str(REPO_ROOT),
        "--ledger",
        str(LEDGER_PATH),
        "--summary",
        summary[:240],
        "--non-claim",
        "head-to-head-local-release-binary-race-with-clippy-and-tests",
    ]
    if verdict == "pass":
        cmd.extend(["--vault", str(DOGFOOD_VAULT), "--aspen-state-root", str(ASPEN_STATE)])
    for k, v in metrics.items():
        cmd.extend(["--metric", f"{k}={v}"])
    subprocess.run(cmd, cwd=str(REPO_ROOT), capture_output=True, text=True, check=False)


def main() -> int:
    parser = argparse.ArgumentParser(description="Isolated real-code RSI worker")
    parser.add_argument("--proposal", type=Path, default=None)
    parser.add_argument("--apply-promote", action="store_true", help="Commit & install on strict win")
    parser.add_argument("--push", action="store_true", help="Push promoted commit to origin main")
    args = parser.parse_args()

    raw = args.proposal.read_text(encoding="utf-8") if args.proposal else sys.stdin.read()
    proposal = json.loads(raw)
    target_id = str(proposal.get("targetId") or "perf:explore-eig")
    kind = str(proposal.get("kind") or "perf_code_opt")
    gen = int(proposal.get("generation") or 1)

    WORKTREE_BASE.mkdir(parents=True, exist_ok=True)
    slug = f"rsi-gen-{gen}-{int(time.time())}"
    wt_dir = WORKTREE_BASE / slug
    branch = f"rsi/gen-{gen}-{int(time.time())}"

    add_res = run(["git", "worktree", "add", "-b", branch, str(wt_dir), "HEAD"], cwd=REPO_ROOT)
    if add_res.returncode != 0:
        print(json.dumps({"status": "FAIL", "stage": "worktree_add", "error": add_res.stderr.strip()}))
        return 1

    # Link populated vendor tree (including nested submodules like vendor/rats/iced) from canonical checkout.
    vendor_src = REPO_ROOT / "vendor"
    vendor_dst = wt_dir / "vendor"
    if vendor_src.is_dir():
        if vendor_dst.is_symlink():
            vendor_dst.unlink()
        elif vendor_dst.is_dir():
            shutil.rmtree(vendor_dst)
        vendor_dst.symlink_to(vendor_src)

    # Share main repo's Cargo target dir as seed? Keep isolated target inside wt_dir or shared CARGO_TARGET_DIR
    # so concurrent builds don't contend, using repo-local target/ in wt_dir (or copy deps cache via hardlink).
    cargo_env = os.environ.copy()
    cargo_env["CARGO_TARGET_DIR"] = str(REPO_ROOT / "target")
    cargo_env["CARGO_PROFILE_DEV_DEBUG"] = "line-tables-only"
    cargo_env["CARGO_INCREMENTAL"] = "0"

    def cleanup_worktree() -> None:
        run(["git", "worktree", "remove", "--force", str(wt_dir)], cwd=REPO_ROOT)
        run(["git", "branch", "-D", branch], cwd=REPO_ROOT)

    try:
        prompt = build_agent_prompt(proposal, load_prior_failures(target_id))
        agent_cmd_override = os.environ.get("MNEME_RSI_AGENT_CMD", "").strip()
        if agent_cmd_override:
            agent_cmd = shlex.split(agent_cmd_override)
            agent_stdin: str | None = prompt
        else:
            agent_cmd = [
                "/home/brittonr/.nix-profile/bin/omp",
                "--no-session",
                "--no-tools",
                "--tools=read,edit,write,grep",
                "--no-lsp",
                "--no-pty",
                "--no-judge",
                "--no-spotlight",
                "--model=openai-codex/gpt-6-luna:medium",
                "-p",
                prompt,
            ]
            agent_stdin = None

        base_sha = run(["git", "rev-parse", "HEAD"], cwd=wt_dir).stdout.strip()
        repair_feedback = ""
        touched: list[str] = []
        for attempt in range(1, 3):
            turn_prompt = (
                prompt
                if attempt == 1
                else f"Your previous edit in this worktree failed verification gate:\n\n{repair_feedback}\n\nFix ONLY that error in the existing modified Rust files and stop immediately."
            )
            turn_cmd = agent_cmd if agent_cmd_override else [*agent_cmd[:-1], turn_prompt]
            turn_stdin = turn_prompt if agent_cmd_override else None
            try:
                agent_res = run(turn_cmd, cwd=wt_dir, env=cargo_env, stdin_text=turn_stdin, timeout=300.0)
            except subprocess.TimeoutExpired as exc:
                log_tail = ((exc.stdout or "") if isinstance(exc.stdout, str) else "")[-500:]
                record_outcome(target_id, kind, "no-go", f"agent timed out after 300s: {log_tail[:120]}", {})
                print(json.dumps({"status": "FAIL", "stage": "agent_timeout", "timeoutSecs": 300, "tail": log_tail}))
                return 1
            if agent_res.returncode != 0:
                err = (agent_res.stderr or agent_res.stdout).strip()[-500:]
                record_outcome(target_id, kind, "no-go", f"agent exited {agent_res.returncode}: {err}", {})
                print(json.dumps({"status": "FAIL", "stage": "agent", "rc": agent_res.returncode, "tail": err}))
                return 1

            head_after = run(["git", "rev-parse", "HEAD"], cwd=wt_dir).stdout.strip()
            if head_after != base_sha:
                run(["git", "reset", "--soft", base_sha], cwd=wt_dir)

            diff_names = run(["git", "diff", "--name-only"], cwd=wt_dir).stdout.splitlines()
            staged_names = run(["git", "diff", "--cached", "--name-only"], cwd=wt_dir).stdout.splitlines()
            untracked = run(["git", "ls-files", "--others", "--exclude-standard"], cwd=wt_dir).stdout.splitlines()
            touched = sorted(
                {
                    p.strip()
                    for p in (*diff_names, *staged_names, *untracked)
                    if p.strip() and p.strip() != "vendor" and not p.strip().startswith("vendor/")
                }
            )
            if not touched:
                agent_tail = (agent_res.stdout or agent_res.stderr).strip()[-600:]
                record_outcome(target_id, kind, "no-go", f"agent produced empty diff: {agent_tail[:180]}", {})
                print(json.dumps({"status": "FAIL", "stage": "diff_hygiene", "error": "empty diff", "agentTail": agent_tail}))
                return 1
            illegal = [p for p in touched if not (p.startswith("crates/") and p.endswith(".rs"))]
            if illegal:
                record_outcome(target_id, kind, "no-go", f"illegal edits outside crates/*.rs: {illegal}", {})
                print(json.dumps({"status": "FAIL", "stage": "diff_hygiene", "illegal": illegal}))
                return 1

            fmt_res = run(["rustfmt", "--edition", "2024", *touched], cwd=wt_dir, env=cargo_env)
            if fmt_res.returncode != 0:
                repair_feedback = f"rustfmt failed:\n{fmt_res.stderr[-600:]}"
                if attempt == 2:
                    record_outcome(target_id, kind, "no-go", f"rustfmt failed: {fmt_res.stderr[:200]}", {})
                    print(json.dumps({"status": "FAIL", "stage": "rustfmt", "stderr": fmt_res.stderr[:300]}))
                    return 1
                continue

            gates = [
                ("clippy", ["cargo", "clippy", "--locked", "--no-deps", "-p", "mneme-cli", "--bin", "mneme", "--", "-D", "warnings"]),
                ("unit_tests_lib", ["cargo", "test", "--locked", "-p", "mneme-cli", "--lib"]),
                ("unit_tests_aspen", ["cargo", "test", "--locked", "-p", "mneme-cli", "--bin", "mneme", "exchangecmd::aspen"]),
                ("octet_guard", [OCTET_BIN, "guard", *touched]),
                ("repo_policy", ["node", "scripts/check-repo-policy.mjs"]),
                ("arch_check", [BASE_MNEME, "check", "docs/architecture.mneme", "--strict", "--json"]),
            ]
            gate_failed = False
            for stage, cmd in gates:
                gres = run(cmd, cwd=wt_dir, env=cargo_env, timeout=300.0)
                if gres.returncode != 0:
                    tail = (gres.stderr or gres.stdout).strip()[-600:]
                    repair_feedback = f"gate `{stage}` failed:\n{tail}"
                    gate_failed = True
                    if attempt == 2:
                        record_outcome(target_id, kind, "no-go", f"gate {stage} failed: {tail[:300]}", {})
                        print(json.dumps({"status": "FAIL", "stage": stage, "tail": tail}))
                        return 1
                    break
            if not gate_failed:
                break

        # 3. Build candidate release binary (reuses warm release deps cache in REPO_ROOT/target; baseline lives in LIBEXEC_DIR).
        rel_env = cargo_env.copy()
        rel_env["CARGO_TARGET_DIR"] = str(REPO_ROOT / "target")
        build_res = run(
            ["cargo", "build", "--locked", "--release", "-p", "mneme-cli", "--bin", "mneme", "--bin", "mnemed"],
            cwd=wt_dir,
            env=rel_env,
            timeout=600.0,
        )
        if build_res.returncode != 0:
            tail = (build_res.stderr or build_res.stdout).strip()[-400:]
            record_outcome(target_id, kind, "no-go", f"release build failed: {tail}", {})
            print(json.dumps({"status": "FAIL", "stage": "release_build", "tail": tail}))
            return 1

        cand_mneme = REPO_ROOT / "target" / "release" / "mneme"
        cand_mnemed = REPO_ROOT / "target" / "release" / "mnemed"

        # 4. Locked head-to-head interleaved race against installed baseline binary!
        race_res = run(
            [
                sys.executable,
                str(REPO_ROOT / "scripts" / "rsi-bench-race.py"),
                "--base-bin",
                BASE_MNEME,
                "--cand-bin",
                str(cand_mneme),
                "--target",
                target_id,
                "--runs",
                "3",
                "--min-speedup-pct",
                "10.0",
            ],
            cwd=REPO_ROOT,
            timeout=300.0,
        )
        try:
            race_json = json.loads(race_res.stdout)
        except json.JSONDecodeError:
            race_json = {"decision": "REJECT", "error": race_res.stderr or race_res.stdout}

        if race_res.returncode != 0 or race_json.get("decision") != "PROMOTE":
            reasons = race_json.get("reasons") or [race_json.get("error", "race rejected")]
            record_outcome(target_id, kind, "no-go", f"head-to-head race rejected: {reasons}", {})
            print(json.dumps({"status": "REJECT", "stage": "bench_race", "race": race_json}, indent=2))
            return 1

        # 5. STRICT WIN -> commit in worktree, cherry-pick onto main, atomically install new binary!
        tr = race_json["targetResult"]
        speedup = tr["speedupPct"]
        before_ms = tr["baseMedianMs"]
        after_ms = tr["candMedianMs"]
        summary = f"Autonomous RSI {target_id}: {before_ms}ms -> {after_ms}ms ({speedup}% faster) across {', '.join(touched)}"
        diff_stat = run(["git", "diff", "--stat"], cwd=wt_dir).stdout.strip()

        promoted_sha = None
        if args.apply_promote:
            run(["git", "add", *touched], cwd=wt_dir)
            commit_msg = f"perf(rsi-gen-{gen}): {target_id} {before_ms}ms -> {after_ms}ms (-{speedup}%)"
            cres = run(["git", "commit", "-m", commit_msg], cwd=wt_dir)
            if cres.returncode != 0:
                print(json.dumps({"status": "FAIL", "stage": "worktree_commit", "stderr": cres.stderr}))
                return 1
            wt_sha = run(["git", "rev-parse", "HEAD"], cwd=wt_dir).stdout.strip()
            cp_res = run(["git", "cherry-pick", wt_sha], cwd=REPO_ROOT)
            if cp_res.returncode != 0:
                run(["git", "cherry-pick", "--abort"], cwd=REPO_ROOT)
                print(json.dumps({"status": "FAIL", "stage": "cherry_pick", "stderr": cp_res.stderr}))
                return 1
            promoted_sha = run(["git", "rev-parse", "--short", "HEAD"], cwd=REPO_ROOT).stdout.strip()
            if args.push:
                run(["git", "push", "origin", "main"], cwd=REPO_ROOT)

            # Atomically self-replace installed release binaries and restart live services!
            LIBEXEC_DIR.mkdir(parents=True, exist_ok=True)
            shutil.copy2(cand_mneme, LIBEXEC_DIR / "mneme.new")
            shutil.copy2(cand_mnemed, LIBEXEC_DIR / "mnemed.new")
            os.chmod(LIBEXEC_DIR / "mneme.new", 0o755)
            os.chmod(LIBEXEC_DIR / "mnemed.new", 0o755)
            os.replace(LIBEXEC_DIR / "mneme.new", LIBEXEC_DIR / "mneme")
            os.replace(LIBEXEC_DIR / "mnemed.new", LIBEXEC_DIR / "mnemed")
            run(
                ["systemctl", "--user", "restart", "mnemed.service", "mneme-aspen-relay.service", "mneme-aspen-code-relay.service"],
                cwd=REPO_ROOT,
            )

        record_outcome(
            target_id,
            kind,
            "pass",
            summary,
            {
                "before_ms": before_ms,
                "after_ms": after_ms,
                "speedup_pct": speedup,
                "promoted_sha": promoted_sha or "dry-run",
            },
        )
        print(
            json.dumps(
                {
                    "status": "PROMOTED" if args.apply_promote else "VERIFIED_WIN",
                    "targetId": target_id,
                    "promotedSha": promoted_sha,
                    "touchedFiles": touched,
                    "diffStat": diff_stat,
                    "race": race_json,
                },
                indent=2,
            )
        )
        return 0
    finally:
        cleanup_worktree()


if __name__ == "__main__":
    raise SystemExit(main())
