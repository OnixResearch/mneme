#!/usr/bin/env python3
"""Opt-in coding-agent harness hook for Mneme (OMP, Claude Code, Codex, Antigravity).

Design invariants:
1. Strictly opt-in: does nothing (exits 0 with a non-blocking no-op envelope)
   unless `MNEME_HOOK_ENABLED=1` or `--enable` is explicitly passed.
2. Fail-open & non-blocking: `mnemed` unavailability, connection errors,
   capability denials, or wall-clock deadline exhaustion NEVER fail or block
   the coding-agent session (always exits 0 with a valid harness response).
3. Secret scrubbing BEFORE transmission: every captured tool outcome, command,
   stdout/stderr excerpt, and checkpoint note passes through `mneme_sdk.scrub`
   (including active sensitive env var values and `/run/secrets` references)
   BEFORE any `Episode` or `Checkpoint` record is built or sent to `mnemed`.
"""

from __future__ import annotations

import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import re
import secrets
import sys
import time
from typing import Any, Mapping

_REPO_SDK_DIR = Path(__file__).resolve().parent.parent / "python"
if str(_REPO_SDK_DIR) not in sys.path:
    sys.path.insert(0, str(_REPO_SDK_DIR))

from mneme_sdk import (  # noqa: E402
    CapabilityToken,
    MnemeClient,
    MnemeError,
    ScrubReport,
    StringVal,
    checkpoint_record,
    episode_record,
    local_ref_value,
    scrub_payload,
    scrub_text,
)

SUPPORTED_HARNESSES = ("omp", "claude-code", "codex", "antigravity", "generic")
DEFAULT_TIMEOUT_MS = 300
DEFAULT_TOKEN_BUDGET = 1024
DEFAULT_MAX_BYTES = 4096
MAX_SUMMARY_CHARS = 1024
_SLUG_RE = re.compile(r"[^a-z0-9._-]+")


def derive_project_scope(project_dir: str | Path | None = None, explicit_scope: str | None = None) -> str:
    """Derive a deterministic per-project scope (`project:<slug>`) unless explicitly supplied."""
    if explicit_scope and explicit_scope.strip():
        return explicit_scope.strip()
    root = Path(project_dir or os.getcwd()).resolve()
    raw_name = root.name.lower()
    slug = _SLUG_RE.sub("-", raw_name).strip("-") or "workspace"
    digest = hashlib.sha256(str(root).encode("utf-8")).hexdigest()[:8]
    return f"project:{slug}-{digest}"


def is_hook_enabled(flag_enable: bool, environ: Mapping[str, str] | None = None) -> bool:
    """Hooks are strictly opt-in: disabled unless explicitly enabled."""
    if flag_enable:
        return True
    env = os.environ if environ is None else environ
    val = env.get("MNEME_HOOK_ENABLED", "").strip().lower()
    return val in ("1", "true", "yes", "on")


def _build_client(
    *,
    socket_path: str | None,
    http_url: str | None,
    token_file: str | None,
    capability_file: str | None,
    presenter: str | None,
    scope: str,
    timeout_s: float,
    environ: Mapping[str, str],
) -> MnemeClient | None:
    cap: CapabilityToken | None = None
    cap_path = capability_file or environ.get("MNEME_CAPABILITY_FILE")
    if cap_path:
        cap = CapabilityToken.from_file(cap_path)

    resolved_http = http_url or environ.get("MNEME_HTTP_URL")
    resolved_token_file = token_file or environ.get("MNEME_TOKEN_FILE")
    resolved_presenter = presenter or environ.get("MNEME_CAPABILITY_PRESENTER")

    if resolved_http:
        return MnemeClient.http(
            resolved_http,
            token_file=resolved_token_file,
            scope=scope,
            capability=cap,
            presenter=resolved_presenter,
            timeout_s=timeout_s,
        )

    resolved_sock = socket_path or environ.get("MNEME_SOCKET")
    if not resolved_sock:
        xdg = environ.get("XDG_RUNTIME_DIR", "").strip()
        if not xdg:
            return None
        resolved_sock = str(Path(xdg) / "mneme" / "mnemed.sock")

    if not Path(resolved_sock).exists():
        return None
    return MnemeClient.unix(
        resolved_sock,
        scope=scope,
        capability=cap,
        presenter=resolved_presenter,
        timeout_s=timeout_s,
    )


def format_session_start_output(
    harness: str,
    context_text: str | None,
    *,
    status: str,
    scope: str,
    reason: str | None = None,
) -> dict[str, Any]:
    """Render the harness-specific SessionStart response envelope."""
    if harness == "claude-code":
        out: dict[str, Any] = {
            "hookSpecificOutput": {
                "hookEventName": "SessionStart",
                "additionalContext": context_text or "",
            }
        }
        return out
    if harness == "antigravity":
        payload: dict[str, Any] = {"continue": True}
        if context_text:
            payload["systemMessage"] = context_text
        return payload
    if harness == "omp":
        return {
            "status": status,
            "scope": scope,
            "additionalContext": context_text or "",
            **({"reason": reason} if reason else {}),
        }
    if harness == "codex":
        return {
            "status": status,
            "scope": scope,
            "context": context_text or "",
            **({"reason": reason} if reason else {}),
        }
    return {
        "harness": harness,
        "status": status,
        "scope": scope,
        "context": context_text or "",
        **({"reason": reason} if reason else {}),
    }


def render_context_packet_brief(packet: Mapping[str, Any]) -> str:
    """Render a compact, data-only text summary of a `mneme.context-packet` v1."""
    scope = str(packet.get("scope", ""))
    revision = str(packet.get("revision", ""))[:12]
    evidence = packet.get("evidence") or []
    decisions = packet.get("decisions") or []
    conflicts = packet.get("conflicts") or []
    lines = [
        f"[mneme context (data-only, scope={scope}, rev={revision})]",
        f"evidence_groups={len(evidence)} decisions={len(decisions)} conflicts={len(conflicts)}",
    ]
    for group in evidence[:5]:
        for support in (group.get("supports") or [])[:2]:
            excerpt = str(support.get("excerpt", "")).strip().replace("\n", " ")
            if excerpt:
                lines.append(f"- {excerpt[:240]}")
    return "\n".join(lines)


def handle_session_start(
    *,
    harness: str,
    event: Mapping[str, Any],
    scope: str,
    client: MnemeClient | None,
    timeout_s: float,
    token_budget: int,
    max_bytes: int,
    as_of: str | None = None,
) -> dict[str, Any]:
    """Inject bounded `mneme_compile_context`, failing open on timeout or outage."""
    if client is None:
        return format_session_start_output(
            harness, None, status="skipped", scope=scope, reason="mnemed_unavailable"
        )
    task_raw = str(event.get("task") or event.get("prompt") or f"session start for {scope}").strip()
    task = scrub_text(task_raw)[:512] or f"session start for {scope}"
    try:
        packet = client.compile_context(
            task=task,
            scope=scope,
            as_of=as_of,
            token_budget=token_budget,
            max_bytes=max_bytes,
            timeout_s=timeout_s,
        )
        brief = render_context_packet_brief(packet)
        return format_session_start_output(harness, brief, status="ok", scope=scope)
    except (MnemeError, OSError, ValueError) as exc:
        return format_session_start_output(
            harness,
            None,
            status="fail_open",
            scope=scope,
            reason=f"{type(exc).__name__}",
        )


def _current_revision(client: MnemeClient, explicit_base: str | None, timeout_s: float) -> str | None:
    if explicit_base:
        return explicit_base
    try:
        st = client.status(timeout_s=timeout_s)
        state = st.get("state")
        if isinstance(state, dict) and isinstance(state.get("revision"), str):
            return str(state["revision"])
    except MnemeError:
        pass
    return None


def build_scrubbed_capture_records(
    *,
    event: Mapping[str, Any],
    harness: str,
    scope: str,
    capture_kind: str,
    workspace_revision: str | None = None,
    now_nanos: int | None = None,
    env: Mapping[str, str] | None = None,
) -> tuple[list[Any], ScrubReport, str]:
    """Scrub `event` strictly BEFORE constructing typed `Episode` / `Checkpoint` records."""
    report = ScrubReport()
    cleaned = scrub_payload(dict(event), env=env, report=report)
    ts_nanos = time.time_ns() if now_nanos is None else now_nanos
    actor = f"hook:{harness}"

    tool_name = str(cleaned.get("tool") or cleaned.get("command") or capture_kind).strip()
    outcome = str(cleaned.get("outcome") or cleaned.get("status") or "verified").strip()
    raw_summary = str(cleaned.get("summary") or cleaned.get("output") or "").strip()
    summary_text = f"[{harness}] {tool_name} ({outcome}): {raw_summary}".strip()
    summary_text = scrub_text(summary_text, env=env, report=report)[:MAX_SUMMARY_CHARS]

    ep_id = secrets.token_hex(16)
    ep_rev = secrets.token_hex(16)
    ep_type = "outcome" if outcome in ("pass", "passed", "ok", "verified", "success") else "attempt"
    ep = episode_record(
        record_id=ep_id,
        revision_id=ep_rev,
        scope=scope,
        actor=actor,
        episode_type=ep_type,
        occurred_nanos=ts_nanos,
        summary=summary_text,
        extensions={
            "harness": StringVal(harness),
            "outcome": StringVal(outcome),
            "redactions": StringVal(str(report.total)),
        },
    )

    records: list[Any] = [ep]
    idem_basis = f"{harness}:{capture_kind}:{scope}:{ep_id}"

    if capture_kind == "session-end" or cleaned.get("checkpoint") is True:
        goal_raw = str(cleaned.get("goal") or f"session checkpoint for {scope}").strip()
        goal = scrub_text(goal_raw, env=env, report=report)[:MAX_SUMMARY_CHARS]
        note_raw = str(cleaned.get("note") or summary_text).strip()
        note = scrub_text(note_raw, env=env, report=report)[:MAX_SUMMARY_CHARS]
        state = str(cleaned.get("checkpoint_state") or "completed").strip()
        ep_ref = local_ref_value(ep_id, "episode")
        verified_refs = (ep_ref,) if ep_type == "outcome" else ()
        cp = checkpoint_record(
            record_id=secrets.token_hex(16),
            revision_id=secrets.token_hex(16),
            scope=scope,
            goal=goal,
            state=state,
            recorded_nanos=ts_nanos,
            workspace_revision=workspace_revision,
            episodes=(ep_ref,),
            verified_outcomes=verified_refs,
            note=note,
        )
        records.append(cp)

    return records, report, idem_basis


def handle_capture(
    *,
    harness: str,
    capture_kind: str,
    event: Mapping[str, Any],
    scope: str,
    client: MnemeClient | None,
    timeout_s: float,
    base_revision: str | None = None,
    env: Mapping[str, str] | None = None,
) -> dict[str, Any]:
    """Scrub and persist verified outcomes/checkpoints as Episode/Checkpoint records."""
    deadline = time.monotonic() + timeout_s
    rev: str | None = None
    if client is not None:
        remaining = max(0.005, deadline - time.monotonic())
        rev = _current_revision(client, base_revision, remaining)
    records, report, idem_key = build_scrubbed_capture_records(
        event=event,
        harness=harness,
        scope=scope,
        capture_kind=capture_kind,
        workspace_revision=rev,
        env=env,
    )
    if client is None:
        return {
            "harness": harness,
            "status": "skipped",
            "reason": "mnemed_unavailable",
            "scope": scope,
            "redactions": report.total,
        }
    try:
        if rev is None:
            return {
                "harness": harness,
                "status": "fail_open",
                "reason": "missing_base_revision",
                "scope": scope,
                "redactions": report.total,
            }
        remaining = max(0.005, deadline - time.monotonic())
        client.record(
            scope=scope,
            base_revision=rev,
            idempotency_key=idem_key,
            records=records,
            timeout_s=remaining,
        )
        return {
            "harness": harness,
            "status": "captured",
            "scope": scope,
            "records": len(records),
            "redactions": report.total,
        }
    except (MnemeError, OSError, ValueError) as exc:
        return {
            "harness": harness,
            "status": "fail_open",
            "reason": type(exc).__name__,
            "scope": scope,
            "redactions": report.total,
        }


MAX_STDIN_BYTES = 1024 * 1024


def _parse_timeout_ms(raw: str | None) -> int:
    if raw is None or not raw.strip():
        return DEFAULT_TIMEOUT_MS
    try:
        parsed = int(raw.strip())
    except ValueError:
        return DEFAULT_TIMEOUT_MS
    return max(10, min(parsed, 60_000))


def _read_stdin_event() -> dict[str, Any]:
    if sys.stdin is None or sys.stdin.isatty():
        return {}
    raw = sys.stdin.read(MAX_STDIN_BYTES).strip()
    if not raw:
        return {}
    try:
        parsed = json.loads(raw)
        return parsed if isinstance(parsed, dict) else {"summary": raw}
    except json.JSONDecodeError:
        return {"summary": raw}


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Opt-in Mneme coding-agent harness hook")
    parser.add_argument("event_kind", choices=("session-start", "capture-outcome", "session-end"))
    parser.add_argument("--harness", choices=SUPPORTED_HARNESSES, default="generic")
    parser.add_argument("--enable", action="store_true", help="Explicit opt-in override")
    parser.add_argument("--project-dir", default=None)
    parser.add_argument("--scope", default=None)
    parser.add_argument("--socket", default=None)
    parser.add_argument("--http-url", default=None)
    parser.add_argument("--token-file", default=None)
    parser.add_argument("--capability-file", default=None)
    parser.add_argument("--presenter", default=None)
    parser.add_argument("--base-revision", default=None)
    parser.add_argument("--as-of", default=None)
    parser.add_argument("--timeout-ms", type=int, default=None)
    parser.add_argument("--token-budget", type=int, default=DEFAULT_TOKEN_BUDGET)
    parser.add_argument("--max-bytes", type=int, default=DEFAULT_MAX_BYTES)
    args = parser.parse_args(argv)

    env = dict(os.environ)
    scope = derive_project_scope(args.project_dir, args.scope or env.get("MNEME_SCOPE"))
    if not is_hook_enabled(args.enable, env):
        if args.event_kind == "session-start":
            out = format_session_start_output(
                args.harness, None, status="disabled", scope=scope, reason="opt_in_required"
            )
        else:
            out = {"harness": args.harness, "status": "disabled", "scope": scope}
        print(json.dumps(out, separators=(",", ":")))
        return 0

    timeout_ms = (
        max(10, min(args.timeout_ms, 60_000))
        if args.timeout_ms is not None
        else _parse_timeout_ms(env.get("MNEME_HOOK_TIMEOUT_MS"))
    )
    timeout_s = max(0.01, timeout_ms / 1000.0)
    event = _read_stdin_event()
    try:
        client = _build_client(
            socket_path=args.socket,
            http_url=args.http_url,
            token_file=args.token_file,
            capability_file=args.capability_file,
            presenter=args.presenter,
            scope=scope,
            timeout_s=timeout_s,
            environ=env,
        )
    except Exception:
        client = None

    if args.event_kind == "session-start":
        as_of = args.as_of or datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
        result = handle_session_start(
            harness=args.harness,
            event=event,
            scope=scope,
            client=client,
            timeout_s=timeout_s,
            token_budget=args.token_budget,
            max_bytes=args.max_bytes,
            as_of=as_of,
        )
    else:
        result = handle_capture(
            harness=args.harness,
            capture_kind=args.event_kind,
            event=event,
            scope=scope,
            client=client,
            timeout_s=timeout_s,
            base_revision=args.base_revision,
            env=env,
        )

    print(json.dumps(result, separators=(",", ":")))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
