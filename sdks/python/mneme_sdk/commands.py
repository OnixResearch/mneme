"""Thin typed command builders for `mneme.agent-command` v1 and MCP tools.

All domain validation and epistemic transitions stay inside the Rust engine;
this module only constructs canonical wire documents.
"""

from __future__ import annotations

from typing import Any, Mapping, Sequence

from .preserves import (
    BoolVal,
    BytesVal,
    DictVal,
    IntVal,
    RecordVal,
    SequenceVal,
    StringVal,
    SymbolVal,
    Value,
    encode_document,
    record_id_value,
    revision_id_value,
    scope_value,
    workspace_revision_value,
)

COMMAND_FORMAT = "mneme.agent-command"
COMMAND_VERSION = 1
RESULT_FORMAT = "mneme.agent-result"
RESULT_VERSION = 1
MCP_CONTRACT_VERSION = 1


def command_envelope(request_id: str, operation: str, payload: Mapping[str, Value]) -> dict[str, Any]:
    """Encode a canonical `mneme.agent-command` v1 tagged JSON document."""
    value = DictVal.symbol_dict(
        [
            ("format", StringVal(COMMAND_FORMAT)),
            ("version", IntVal(COMMAND_VERSION)),
            ("request-id", StringVal(request_id)),
            ("operation", SymbolVal(operation)),
            ("payload", DictVal.symbol_dict(payload.items())),
        ]
    )
    return encode_document(value)


def capabilities_command(request_id: str) -> dict[str, Any]:
    return command_envelope(request_id, "capabilities", {})


def recall_command(
    *,
    request_id: str,
    scope: str,
    query: str,
    at: str,
    revision: str | None = None,
    temporal: str | None = None,
    modes: Sequence[str] | None = None,
    allow_stale: bool | None = None,
    allow_fallback: bool | None = None,
    allow_partial: bool | None = None,
    include_disputed: bool | None = None,
    include_hypothetical: bool | None = None,
    max_items: int | None = None,
    max_context_bytes: int | None = None,
    max_quote_bytes: int | None = None,
    max_time_ms: int | None = None,
) -> dict[str, Any]:
    payload: dict[str, Value] = {
        "scope": scope_value(scope),
        "query": StringVal(query),
        "at": StringVal(at),
    }
    if revision is not None:
        payload["revision"] = workspace_revision_value(revision)
    if temporal is not None:
        payload["temporal"] = SymbolVal(temporal)
    if modes is not None:
        payload["modes"] = SequenceVal(tuple(SymbolVal(m) for m in modes))
    if allow_stale is not None:
        payload["allow-stale"] = BoolVal(allow_stale)
    if allow_fallback is not None:
        payload["allow-fallback"] = BoolVal(allow_fallback)
    if allow_partial is not None:
        payload["allow-partial"] = BoolVal(allow_partial)
    if include_disputed is not None:
        payload["include-disputed"] = BoolVal(include_disputed)
    if include_hypothetical is not None:
        payload["include-hypothetical"] = BoolVal(include_hypothetical)
    if max_items is not None:
        payload["max-items"] = IntVal(max_items)
    if max_context_bytes is not None:
        payload["max-context-bytes"] = IntVal(max_context_bytes)
    if max_quote_bytes is not None:
        payload["max-quote-bytes"] = IntVal(max_quote_bytes)
    if max_time_ms is not None:
        payload["max-time-ms"] = IntVal(max_time_ms)
    return command_envelope(request_id, "recall", payload)


def record_command(
    *,
    request_id: str,
    scope: str,
    base_revision: str,
    idempotency_key: str,
    records: Sequence[RecordVal],
    sources: Sequence[tuple[bytes, str]] | None = None,
) -> dict[str, Any]:
    payload: dict[str, Value] = {
        "scope": scope_value(scope),
        "base-revision": workspace_revision_value(base_revision),
        "idempotency-key": StringVal(idempotency_key),
        "records": SequenceVal(tuple(records)),
    }
    if sources is not None:
        payload["sources"] = SequenceVal(
            tuple(
                DictVal.symbol_dict(
                    [("bytes", BytesVal(data)), ("media-type", StringVal(media_type))]
                )
                for data, media_type in sources
            )
        )
    return command_envelope(request_id, "record", payload)


def explain_command(
    *,
    request_id: str,
    scope: str,
    assertion: str,
    max_nodes: int | None = None,
    max_excerpt_bytes: int | None = None,
) -> dict[str, Any]:
    payload: dict[str, Value] = {
        "scope": scope_value(scope),
        "assertion": record_id_value(assertion),
    }
    if max_nodes is not None:
        payload["max-nodes"] = IntVal(max_nodes)
    if max_excerpt_bytes is not None:
        payload["max-excerpt-bytes"] = IntVal(max_excerpt_bytes)
    return command_envelope(request_id, "explain", payload)


def revise_command(
    *,
    request_id: str,
    scope: str,
    base_revision: str,
    idempotency_key: str,
    assertion: str,
    action: str,
    rationale: str,
    decision: str,
    decision_revision: str,
    revised_revision: str,
    superseded_by: str | None = None,
) -> dict[str, Any]:
    payload: dict[str, Value] = {
        "scope": scope_value(scope),
        "base-revision": workspace_revision_value(base_revision),
        "idempotency-key": StringVal(idempotency_key),
        "assertion": record_id_value(assertion),
        "action": SymbolVal(action),
        "rationale": StringVal(rationale),
        "decision": record_id_value(decision),
        "decision-revision": revision_id_value(decision_revision),
        "revised-revision": revision_id_value(revised_revision),
    }
    if superseded_by is not None:
        payload["superseded-by"] = record_id_value(superseded_by)
    return command_envelope(request_id, "revise", payload)


def resume_command(*, request_id: str, scope: str, checkpoint: str) -> dict[str, Any]:
    return command_envelope(
        request_id,
        "resume",
        {
            "scope": scope_value(scope),
            "checkpoint": record_id_value(checkpoint),
        },
    )


def forget_command(
    *,
    request_id: str,
    scope: str,
    base_revision: str,
    idempotency_key: str,
    selector_kind: str,
    target: str,
    revision: str | None = None,
    effective: str | None = None,
) -> dict[str, Any]:
    selector_fields: dict[str, Value] = {
        "kind": SymbolVal(selector_kind),
        "target": record_id_value(target),
    }
    if revision is not None:
        selector_fields["revision"] = revision_id_value(revision)
    payload: dict[str, Value] = {
        "scope": scope_value(scope),
        "base-revision": workspace_revision_value(base_revision),
        "idempotency-key": StringVal(idempotency_key),
        "selector": DictVal.symbol_dict(selector_fields.items()),
    }
    if effective is not None:
        payload["effective"] = StringVal(effective)
    return command_envelope(request_id, "forget", payload)


def mcp_recall_arguments(
    *,
    request_id: str,
    query: str,
    at: str,
    scope: str | None = None,
    revision: str | None = None,
    temporal: str | None = None,
    modes: Sequence[str] | None = None,
    max_items: int | None = None,
    max_context_bytes: int | None = None,
    max_quote_bytes: int | None = None,
    max_time_ms: int | None = None,
    lexical_version: str | None = None,
    language_hint: str | None = None,
    temporal_constraint: Mapping[str, Any] | None = None,
    relative_temporal_policy: str | None = None,
    query_budget_bytes: int | None = None,
) -> dict[str, Any]:
    """Build typed arguments for the `mneme_recall` MCP tool (contract v1)."""
    args: dict[str, Any] = {
        "contract_version": MCP_CONTRACT_VERSION,
        "request_id": request_id,
        "query": query,
        "at": at,
    }
    if scope is not None:
        args["scope"] = scope
    if revision is not None:
        args["revision"] = revision
    if temporal is not None:
        args["temporal"] = temporal
    if modes is not None:
        args["modes"] = list(modes)
    if max_items is not None:
        args["max_items"] = max_items
    if max_context_bytes is not None:
        args["max_context_bytes"] = max_context_bytes
    if max_quote_bytes is not None:
        args["max_quote_bytes"] = max_quote_bytes
    if max_time_ms is not None:
        args["max_time_ms"] = max_time_ms
    if lexical_version is not None:
        args["lexical_version"] = lexical_version
    if language_hint is not None:
        args["language_hint"] = language_hint
    if temporal_constraint is not None:
        constraint: dict[str, Any] = {}
        for key, value in temporal_constraint.items():
            if isinstance(value, (list, tuple)):
                constraint[key] = list(value)
            else:
                constraint[key] = value
        args["temporal_constraint"] = constraint
    if relative_temporal_policy is not None:
        args["relative_temporal_policy"] = relative_temporal_policy
    if query_budget_bytes is not None:
        args["query_budget_bytes"] = query_budget_bytes
    return args


def mcp_compile_context_arguments(
    *,
    request_id: str,
    task: str,
    scope: str | None = None,
    as_of: str | None = None,
    token_budget: int | None = None,
    max_bytes: int | None = None,
) -> dict[str, Any]:
    """Build typed arguments for the `mneme_compile_context` MCP tool (contract v1)."""
    args: dict[str, Any] = {
        "contract_version": MCP_CONTRACT_VERSION,
        "request_id": request_id,
        "task": task,
    }
    if scope is not None:
        args["scope"] = scope
    if as_of is not None:
        args["as_of"] = as_of
    if token_budget is not None:
        args["token_budget"] = token_budget
    if max_bytes is not None:
        args["max_bytes"] = max_bytes
    return args


def mcp_branch_create_arguments(
    *,
    request_id: str,
    name: str,
    scope: str | None = None,
    base_revision: str | None = None,
    actor: str | None = None,
    purpose: str | None = None,
) -> dict[str, Any]:
    """Build typed arguments for the `mneme_branch_create` MCP tool (contract v1)."""
    args: dict[str, Any] = {
        "contract_version": MCP_CONTRACT_VERSION,
        "request_id": request_id,
        "name": name,
    }
    if scope is not None:
        args["scope"] = scope
    if base_revision is not None:
        args["base_revision"] = base_revision
    if actor is not None:
        args["actor"] = actor
    if purpose is not None:
        args["purpose"] = purpose
    return args


def mcp_branch_list_arguments(
    *,
    request_id: str,
    scope: str | None = None,
    include_closed: bool | None = None,
    limit: int | None = None,
) -> dict[str, Any]:
    """Build typed arguments for the `mneme_branch_list` MCP tool (contract v1)."""
    args: dict[str, Any] = {
        "contract_version": MCP_CONTRACT_VERSION,
        "request_id": request_id,
    }
    if scope is not None:
        args["scope"] = scope
    if include_closed is not None:
        args["include_closed"] = include_closed
    if limit is not None:
        args["limit"] = limit
    return args


def mcp_branch_diff_arguments(
    *,
    request_id: str,
    branch: str,
    scope: str | None = None,
    max_entries: int | None = None,
) -> dict[str, Any]:
    """Build typed arguments for the `mneme_branch_diff` MCP tool (contract v1)."""
    args: dict[str, Any] = {
        "contract_version": MCP_CONTRACT_VERSION,
        "request_id": request_id,
        "branch": branch,
    }
    if scope is not None:
        args["scope"] = scope
    if max_entries is not None:
        args["max_entries"] = max_entries
    return args


def mcp_branch_merge_arguments(
    *,
    request_id: str,
    branch: str,
    scope: str | None = None,
    actor: str | None = None,
    idempotency_key: str | None = None,
    resolutions: Mapping[str, str] | None = None,
) -> dict[str, Any]:
    """Build typed arguments for the `mneme_branch_merge` MCP tool (contract v1)."""
    args: dict[str, Any] = {
        "contract_version": MCP_CONTRACT_VERSION,
        "request_id": request_id,
        "branch": branch,
    }
    if scope is not None:
        args["scope"] = scope
    if actor is not None:
        args["actor"] = actor
    if idempotency_key is not None:
        args["idempotency_key"] = idempotency_key
    if resolutions is not None:
        args["resolutions"] = dict(resolutions)
    return args


def mcp_branch_abort_arguments(
    *,
    request_id: str,
    branch: str,
    scope: str | None = None,
    actor: str | None = None,
    reason: str | None = None,
) -> dict[str, Any]:
    """Build typed arguments for the `mneme_branch_abort` MCP tool (contract v1)."""
    args: dict[str, Any] = {
        "contract_version": MCP_CONTRACT_VERSION,
        "request_id": request_id,
        "branch": branch,
    }
    if scope is not None:
        args["scope"] = scope
    if actor is not None:
        args["actor"] = actor
    if reason is not None:
        args["reason"] = reason
    return args


def _require_str_sequence(name: str, values: Sequence[str]) -> list[str]:
    if isinstance(values, (str, bytes)):
        raise TypeError(f"{name} must be a sequence of strings, not {type(values).__name__}")
    return list(values)


def _serialize_playbook_steps(steps: Sequence[str | Mapping[str, str]]) -> list[str | dict[str, str]]:
    if isinstance(steps, (str, bytes)):
        raise TypeError(f"steps must be a sequence of step strings or mappings, not {type(steps).__name__}")
    out: list[str | dict[str, str]] = []
    for step in steps:
        if isinstance(step, str):
            out.append(step)
        else:
            out.append(dict(step))
    return out


def mcp_playbook_create_arguments(
    *,
    request_id: str,
    title: str,
    steps: Sequence[str | Mapping[str, str]],
    scope: str | None = None,
    actor: str | None = None,
    trigger_tags: Sequence[str] | None = None,
    preconditions: Sequence[str] | None = None,
    pin_dependencies: Sequence[str] | None = None,
    outcome_evidence: Sequence[str] | None = None,
    idempotency_key: str | None = None,
) -> dict[str, Any]:
    """Build typed arguments for the `mneme_playbook_create` MCP tool (contract v1)."""
    args: dict[str, Any] = {
        "contract_version": MCP_CONTRACT_VERSION,
        "request_id": request_id,
        "title": title,
        "steps": _serialize_playbook_steps(steps),
    }
    if scope is not None:
        args["scope"] = scope
    if actor is not None:
        args["actor"] = actor
    if trigger_tags is not None:
        args["trigger_tags"] = _require_str_sequence("trigger_tags", trigger_tags)
    if preconditions is not None:
        args["preconditions"] = _require_str_sequence("preconditions", preconditions)
    if pin_dependencies is not None:
        args["pin_dependencies"] = _require_str_sequence("pin_dependencies", pin_dependencies)
    if outcome_evidence is not None:
        args["outcome_evidence"] = _require_str_sequence("outcome_evidence", outcome_evidence)
    if idempotency_key is not None:
        args["idempotency_key"] = idempotency_key
    return args


def mcp_playbook_list_arguments(
    *,
    request_id: str,
    scope: str | None = None,
    include_inactive: bool | None = None,
    limit: int | None = None,
) -> dict[str, Any]:
    """Build typed arguments for the `mneme_playbook_list` MCP tool (contract v1)."""
    args: dict[str, Any] = {
        "contract_version": MCP_CONTRACT_VERSION,
        "request_id": request_id,
    }
    if scope is not None:
        args["scope"] = scope
    if include_inactive is not None:
        args["include_inactive"] = include_inactive
    if limit is not None:
        args["limit"] = limit
    return args


def mcp_playbook_inspect_arguments(
    *,
    request_id: str,
    playbook_id: str,
    scope: str | None = None,
    history: bool | None = None,
) -> dict[str, Any]:
    """Build typed arguments for the `mneme_playbook_inspect` MCP tool (contract v1)."""
    args: dict[str, Any] = {
        "contract_version": MCP_CONTRACT_VERSION,
        "request_id": request_id,
        "playbook_id": playbook_id,
    }
    if scope is not None:
        args["scope"] = scope
    if history is not None:
        args["history"] = history
    return args


def mcp_playbook_reverify_arguments(
    *,
    request_id: str,
    playbook_id: str,
    scope: str | None = None,
    actor: str | None = None,
    pin_dependencies: Sequence[str] | None = None,
    outcome_evidence: Sequence[str] | None = None,
    title: str | None = None,
    trigger_tags: Sequence[str] | None = None,
    preconditions: Sequence[str] | None = None,
    steps: Sequence[str | Mapping[str, str]] | None = None,
    idempotency_key: str | None = None,
) -> dict[str, Any]:
    """Build typed arguments for the `mneme_playbook_reverify` MCP tool (contract v1)."""
    args: dict[str, Any] = {
        "contract_version": MCP_CONTRACT_VERSION,
        "request_id": request_id,
        "playbook_id": playbook_id,
    }
    if scope is not None:
        args["scope"] = scope
    if actor is not None:
        args["actor"] = actor
    if pin_dependencies is not None:
        args["pin_dependencies"] = _require_str_sequence("pin_dependencies", pin_dependencies)
    if outcome_evidence is not None:
        args["outcome_evidence"] = _require_str_sequence("outcome_evidence", outcome_evidence)
    if title is not None:
        args["title"] = title
    if trigger_tags is not None:
        args["trigger_tags"] = _require_str_sequence("trigger_tags", trigger_tags)
    if preconditions is not None:
        args["preconditions"] = _require_str_sequence("preconditions", preconditions)
    if steps is not None:
        args["steps"] = _serialize_playbook_steps(steps)
    if idempotency_key is not None:
        args["idempotency_key"] = idempotency_key
    return args


def mcp_watch_poll_arguments(
    *,
    request_id: str,
    kind: str,
    scope: str | None = None,
    since_revision: str | None = None,
    entity_id: str | None = None,
    max_rows: int | None = None,
    max_fuel: int | None = None,
    max_delta_tuples: int | None = None,
) -> dict[str, Any]:
    """Build typed arguments for the `mneme_watch_poll` MCP tool (contract v1)."""
    args: dict[str, Any] = {
        "contract_version": MCP_CONTRACT_VERSION,
        "request_id": request_id,
        "kind": kind,
    }
    if scope is not None:
        args["scope"] = scope
    if since_revision is not None:
        args["since_revision"] = since_revision
    if entity_id is not None:
        args["entity_id"] = entity_id
    if max_rows is not None:
        args["max_rows"] = max_rows
    if max_fuel is not None:
        args["max_fuel"] = max_fuel
    if max_delta_tuples is not None:
        args["max_delta_tuples"] = max_delta_tuples
    return args
