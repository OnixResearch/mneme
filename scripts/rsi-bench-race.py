#!/usr/bin/env python3
"""Locked interleaved head-to-head binary benchmark & semantic gate for Mneme RSI.

Compares a baseline `mneme` binary against a candidate `mneme` binary using
interleaved runs (base, cand, base, cand, ...) to cancel page-cache/CPU drift,
enforces strict semantic equivalence (non-empty valid JSON, item count floor),
and emits PROMOTE only if the target workload improves by >= min_speedup_pct
with <= max_regress_pct regression on guard workloads.
"""

from __future__ import annotations

import argparse
import json
import os
import statistics
import subprocess
import sys
import time
from pathlib import Path
from typing import Any

HOME = Path.home()
MAIN_VAULT = str(HOME / ".local" / "share" / "mneme")
ATLAS = str(HOME / ".config" / "mneme" / "vaults.json")
CODE_VAULT = str(HOME / ".local" / "share" / "mneme-fleet-code")
ASPEN_STATE = str(HOME / ".local" / "state" / "aspen-rising-tide")
DOGFOOD = str(HOME / "git" / "OnixResearch" / "mneme" / ".runtime" / "dogfood-vault")

WORKLOADS: dict[str, list[str]] = {
    "perf:explore-eig": [
        "explore",
        "eig",
        MAIN_VAULT,
        "--atlas",
        ATLAS,
        "--code-vault",
        CODE_VAULT,
        "--aspen-state-root",
        ASPEN_STATE,
        "--limit",
        "12",
    ],
    "perf:explore-impact": [
        "explore",
        "impact",
        CODE_VAULT,
        "--file",
        "crates/mneme-cli/src/explorecmd/platonic.rs",
        "--playbooks-vault",
        DOGFOOD,
        "--json",
    ],
    "perf:explore-atlas": [
        "explore",
        "atlas",
        "--atlas",
        ATLAS,
    ],
}


def run_once(binary: str, args: list[str], timeout: float = 45.0) -> tuple[bool, float, dict[str, Any]]:
    t0 = time.perf_counter()
    proc = subprocess.run(
        [binary, *args],
        capture_output=True,
        text=True,
        timeout=timeout,
        check=False,
    )
    ms = (time.perf_counter() - t0) * 1000.0
    if proc.returncode != 0:
        return False, ms, {"error": (proc.stderr or proc.stdout).strip()[:200]}
    try:
        parsed = json.loads(proc.stdout)
    except json.JSONDecodeError as exc:
        return False, ms, {"error": f"invalid JSON: {exc}"}
    return True, ms, parsed if isinstance(parsed, dict) else {"value": parsed}


def semantic_fingerprint(target: str, payload: dict[str, Any]) -> tuple[bool, dict[str, Any]]:
    if target == "perf:explore-eig":
        agenda = payload.get("agenda")
        if not isinstance(agenda, list) or len(agenda) == 0:
            return False, {"reason": "empty agenda"}
        top_eig = agenda[0].get("eigScore") if isinstance(agenda[0], dict) else None
        return True, {"agendaCount": len(agenda), "topEig": top_eig}
    if target == "perf:explore-impact":
        syms = payload.get("symbolsInFile")
        calls = payload.get("incomingCallCount")
        if not isinstance(syms, list) or len(syms) == 0 or not isinstance(calls, int):
            return False, {"reason": "missing symbols or incomingCallCount"}
        return True, {"symbolCount": len(syms), "incomingCallCount": calls}
    if target == "perf:explore-atlas":
        vaults = payload.get("vaults")
        if not isinstance(vaults, list) or len(vaults) < 5:
            return False, {"reason": "missing atlas vaults"}
        return True, {"vaultCount": len(vaults)}
    return True, {}


def race_workload(
    base_bin: str, cand_bin: str, name: str, runs: int
) -> dict[str, Any]:
    args = WORKLOADS[name]
    base_ms: list[float] = []
    cand_ms: list[float] = []
    base_fp: dict[str, Any] = {}
    cand_fp: dict[str, Any] = {}

    for _ in range(runs):
        ok_b, ms_b, pay_b = run_once(base_bin, args)
        if not ok_b:
            return {"ok": False, "error": f"base failed on {name}: {pay_b}"}
        sem_b, fp_b = semantic_fingerprint(name, pay_b)
        if not sem_b:
            return {"ok": False, "error": f"base semantic check failed: {fp_b}"}
        base_ms.append(round(ms_b, 2))
        base_fp = fp_b

        ok_c, ms_c, pay_c = run_once(cand_bin, args)
        if not ok_c:
            return {"ok": False, "error": f"cand failed on {name}: {pay_c}"}
        sem_c, fp_c = semantic_fingerprint(name, pay_c)
        if not sem_c:
            return {"ok": False, "error": f"cand semantic check failed: {fp_c}"}
        cand_ms.append(round(ms_c, 2))
        cand_fp = fp_c

    # Semantic non-degradation: candidate must preserve item/symbol counts.
    for key in ("agendaCount", "symbolCount", "incomingCallCount", "vaultCount"):
        if key in base_fp and key in cand_fp:
            if cand_fp[key] < base_fp[key]:
                return {
                    "ok": False,
                    "error": f"semantic regression on {name}.{key}: base={base_fp[key]} > cand={cand_fp[key]}",
                    "baseFp": base_fp,
                    "candFp": cand_fp,
                }

    b_med = round(statistics.median(base_ms), 2)
    c_med = round(statistics.median(cand_ms), 2)
    speedup_pct = round(((b_med - c_med) / b_med) * 100.0, 2) if b_med > 0 else 0.0
    return {
        "ok": True,
        "workload": name,
        "baseRunsMs": base_ms,
        "candRunsMs": cand_ms,
        "baseMedianMs": b_med,
        "candMedianMs": c_med,
        "speedupPct": speedup_pct,
        "baseFingerprint": base_fp,
        "candFingerprint": cand_fp,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="Locked head-to-head Mneme binary race")
    parser.add_argument("--base-bin", required=True)
    parser.add_argument("--cand-bin", required=True)
    parser.add_argument("--target", default="perf:explore-eig", choices=sorted(WORKLOADS.keys()))
    parser.add_argument("--runs", type=int, default=3)
    parser.add_argument("--min-speedup-pct", type=float, default=10.0)
    parser.add_argument("--max-regress-pct", type=float, default=10.0)
    args = parser.parse_args()

    target_res = race_workload(args.base_bin, args.cand_bin, args.target, args.runs)
    guards: dict[str, Any] = {}
    reasons: list[str] = []

    if not target_res.get("ok"):
        reasons.append(str(target_res.get("error")))
    else:
        if target_res["speedupPct"] < args.min_speedup_pct:
            reasons.append(
                f"target speedup {target_res['speedupPct']}% < required {args.min_speedup_pct}%"
            )
        for guard_name in WORKLOADS:
            if guard_name == args.target:
                continue
            gres = race_workload(args.base_bin, args.cand_bin, guard_name, max(2, args.runs - 1))
            guards[guard_name] = gres
            if not gres.get("ok"):
                reasons.append(f"guard {guard_name} failed: {gres.get('error')}")
            elif gres["speedupPct"] < -args.max_regress_pct:
                reasons.append(
                    f"guard {guard_name} regressed by {-gres['speedupPct']}% (> {args.max_regress_pct}%)"
                )

    decision = "PROMOTE" if not reasons else "REJECT"
    out = {
        "schema": "mneme.rsi-race.v1",
        "decision": decision,
        "target": args.target,
        "baseBin": args.base_bin,
        "candBin": args.cand_bin,
        "targetResult": target_res,
        "guardResults": guards,
        "reasons": reasons,
    }
    print(json.dumps(out, indent=2))
    return 0 if decision == "PROMOTE" else 1


if __name__ == "__main__":
    raise SystemExit(main())
