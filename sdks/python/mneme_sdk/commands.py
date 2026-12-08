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
