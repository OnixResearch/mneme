"""Thin typed Python client for `mnemed` over Unix socket or loopback HTTP.

Zero external dependencies; supports attenuated `mneme.sync-capability.v1`
capability tokens, strict wall-clock timeouts, and typed wrappers for
`mneme_recall`, `mneme_compile_context`, `mneme_branch_*`, `mneme_playbook_*`,
`mneme_watch_poll`, `capabilities`, `record`, `explain`, `revise`, `resume`,
and `forget`.
"""

from __future__ import annotations

from dataclasses import dataclass
import http.client
import ipaddress
import itertools
import json
from pathlib import Path
import socket
import time
from typing import Any, Mapping, Sequence
from urllib.parse import urlparse

from .capability import CapabilityToken
from .commands import (
    capabilities_command,
    explain_command,
    forget_command,
    mcp_branch_abort_arguments,
    mcp_branch_create_arguments,
    mcp_branch_diff_arguments,
    mcp_branch_list_arguments,
    mcp_branch_merge_arguments,
    mcp_compile_context_arguments,
    mcp_playbook_create_arguments,
    mcp_playbook_inspect_arguments,
    mcp_playbook_list_arguments,
    mcp_playbook_reverify_arguments,
    mcp_recall_arguments,
    mcp_watch_poll_arguments,
    record_command,
    resume_command,
    revise_command,
)
from .preserves import (
    DictVal,
    RecordVal,
    StringVal,
    SymbolVal,
    Value,
    decode_document,
    parse_json_unique,
)

UNIX_PROTOCOL_VERSION = 1
MAX_FRAME_BYTES = 4 * 1024 * 1024


class MnemeError(Exception):
    """Base error for the Mneme Python SDK."""


class MnemeTransportError(MnemeError):
    """Connection, socket, HTTP, or wall-clock timeout failure."""


class MnemeAuthError(MnemeError):
    """HTTP 401/403 or capability authorization refusal."""


def _is_loopback_host(hostname: str) -> bool:
    host = hostname.strip().lower().rstrip(".")
    if host == "localhost":
        return True
    try:
        return ipaddress.ip_address(host).is_loopback
    except ValueError:
        return False


class MnemeProtocolError(MnemeError):
    """Malformed frame, invalid JSON-RPC envelope, or duplicate key."""


class MnemeRpcError(MnemeError):
    """JSON-RPC 2.0 error returned by `mnemed`."""

    def __init__(self, code: int, message: str) -> None:
        super().__init__(f"JSON-RPC error {code}: {message}")
        self.code = code
        self.rpc_message = message


class MnemeApiError(MnemeError):
    """Structured `mneme.agent-result` / MCP tool refusal returned by Mneme."""

    def __init__(self, message: str, *, code: str | None = None, raw_text: str = "") -> None:
        super().__init__(message)
        self.code = code
        self.raw_text = raw_text


@dataclass(frozen=True)
class ToolCallOutcome:
    """Raw MCP `tools/call` text payload plus decoded structured value."""

    text: str
    is_error: bool
    decoded_preserves: Value | None = None
    decoded_json: Any = None


class MnemeClient:
    """Thin typed client speaking `mnemed`'s Unix socket or loopback HTTP protocol."""

    def __init__(
        self,
        *,
        socket_path: str | Path | None = None,
        http_url: str | None = None,
        bearer_token: str | None = None,
        token_file: str | Path | None = None,
        scope: str | None = None,
        capability: CapabilityToken | str | None = None,
        presenter: str | None = None,
        timeout_s: float = 5.0,
    ) -> None:
        if (socket_path is None) == (http_url is None):
            raise ValueError("specify exactly one of socket_path or http_url")
        self._socket_path = Path(socket_path) if socket_path is not None else None
        self._http_url = http_url
        if bearer_token is None and token_file is not None:
            bearer_token = Path(token_file).read_text(encoding="utf-8").strip()
        self._bearer_token = bearer_token
        self._default_scope = scope
        self._capability = capability
        self._presenter = presenter
        self._timeout_s = float(timeout_s)
        self._id_counter = itertools.count(1)

        self._http_host: str | None = None
        self._http_port: int | None = None
        if http_url is not None:
            parsed = urlparse(http_url)
            if parsed.scheme != "http" or not parsed.hostname or not _is_loopback_host(parsed.hostname):
                raise ValueError(f"http_url must be a loopback http:// URL, got {http_url!r}")
            self._http_host = parsed.hostname
            self._http_port = parsed.port or 80

    @classmethod
    def unix(
        cls,
        socket_path: str | Path,
        *,
        scope: str | None = None,
        capability: CapabilityToken | str | None = None,
        presenter: str | None = None,
        timeout_s: float = 5.0,
    ) -> MnemeClient:
        return cls(
            socket_path=socket_path,
            scope=scope,
            capability=capability,
            presenter=presenter,
            timeout_s=timeout_s,
        )

    @classmethod
    def http(
        cls,
        url: str,
        *,
        bearer_token: str | None = None,
        token_file: str | Path | None = None,
        scope: str | None = None,
        capability: CapabilityToken | str | None = None,
        presenter: str | None = None,
        timeout_s: float = 5.0,
    ) -> MnemeClient:
        return cls(
            http_url=url,
            bearer_token=bearer_token,
            token_file=token_file,
            scope=scope,
            capability=capability,
            presenter=presenter,
            timeout_s=timeout_s,
        )

    def with_capability(
        self,
        capability: CapabilityToken | str | None,
        *,
        presenter: str | None = None,
    ) -> MnemeClient:
        """Return a shallow clone bound to a different attenuated capability token."""
        return MnemeClient(
            socket_path=self._socket_path,
            http_url=self._http_url,
            bearer_token=self._bearer_token,
            scope=self._default_scope,
            capability=capability,
            presenter=self._presenter if presenter is None else presenter,
            timeout_s=self._timeout_s,
        )

    def _next_id(self) -> int:
        return next(self._id_counter)

    def _capability_b64(self) -> str | None:
        if self._capability is None:
            return None
        if isinstance(self._capability, CapabilityToken):
            return self._capability.to_base64url()
        return self._capability

    def _capability_unix(self) -> Any:
        if self._capability is None:
            return None
        if isinstance(self._capability, CapabilityToken):
            return self._capability.to_base64url()
        return self._capability

    # --- Low-level transports ---

    def _unix_exchange(self, frame: Mapping[str, Any], *, timeout_s: float | None = None) -> dict[str, Any]:
        assert self._socket_path is not None
        budget = self._timeout_s if timeout_s is None else float(timeout_s)
        deadline = time.monotonic() + budget
        encoded = (json.dumps(frame, separators=(",", ":"), ensure_ascii=False) + "\n").encode("utf-8")
        if len(encoded) - 1 > MAX_FRAME_BYTES:
            raise MnemeProtocolError("request frame exceeds MAX_FRAME_BYTES")

        sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        try:
            sock.settimeout(max(0.001, deadline - time.monotonic()))
            try:
                sock.connect(str(self._socket_path))
                sock.sendall(encoded)
            except OSError as exc:
                raise MnemeTransportError(f"unix connect/send failed: {exc}") from exc

            buf = bytearray()
            while True:
                remaining = deadline - time.monotonic()
                if remaining <= 0:
                    raise MnemeTransportError("unix request deadline expired")
                sock.settimeout(remaining)
                try:
                    chunk = sock.recv(16384)
                except OSError as exc:
                    raise MnemeTransportError(f"unix read failed: {exc}") from exc
                if not chunk:
                    if not buf:
                        raise MnemeTransportError("daemon closed connection without reply")
                    raise MnemeProtocolError("daemon closed connection mid-frame")
                buf.extend(chunk)
                nl = buf.find(b"\n")
                if nl >= 0:
                    line = bytes(buf[:nl])
                    if len(line) > MAX_FRAME_BYTES:
                        raise MnemeProtocolError("response frame exceeds MAX_FRAME_BYTES")
                    parsed = parse_json_unique(line.decode("utf-8"))
                    if not isinstance(parsed, dict):
                        raise MnemeProtocolError("daemon reply frame must be a JSON object")
                    return parsed
                if len(buf) > MAX_FRAME_BYTES:
                    raise MnemeProtocolError("response frame exceeds MAX_FRAME_BYTES")
        finally:
            sock.close()

    def _http_request(
        self,
        method: str,
        path: str,
        body: bytes | None = None,
        *,
        timeout_s: float | None = None,
    ) -> tuple[int, bytes]:
        assert self._http_host is not None and self._http_port is not None
        budget = self._timeout_s if timeout_s is None else float(timeout_s)
        headers: dict[str, str] = {
            "Host": f"{self._http_host}:{self._http_port}",
            "Connection": "close",
        }
        if self._bearer_token:
            headers["Authorization"] = f"Bearer {self._bearer_token}"
        cap = self._capability_b64()
        if cap is not None:
            headers["X-Mneme-Capability"] = cap
        if self._presenter is not None:
            headers["X-Mneme-Presenter"] = self._presenter
        if body is not None:
            headers["Content-Type"] = "application/json"
            headers["Content-Length"] = str(len(body))

        conn = http.client.HTTPConnection(self._http_host, self._http_port, timeout=max(0.001, budget))
        try:
            conn.request(method, path, body=body, headers=headers)
            resp = conn.getresponse()
            data = resp.read(MAX_FRAME_BYTES + 1)
            if len(data) > MAX_FRAME_BYTES:
                raise MnemeProtocolError("HTTP response exceeds MAX_FRAME_BYTES")
            return resp.status, data
        except (OSError, http.client.HTTPException) as exc:
            raise MnemeTransportError(f"HTTP {method} {path} failed: {exc}") from exc
        finally:
            conn.close()

    # --- Daemon & MCP RPC primitives ---

    def health(self, *, timeout_s: float | None = None) -> dict[str, Any]:
        """Call `GET /health` (HTTP) or `status` (Unix)."""
        if self._socket_path is not None:
            return self.status(timeout_s=timeout_s)
        status, data = self._http_request("GET", "/health", timeout_s=timeout_s)
        if status in (401, 403):
            raise MnemeAuthError(data.decode("utf-8", errors="replace").strip())
        if status != 200:
            raise MnemeTransportError(f"HTTP {status}: {data.decode('utf-8', errors='replace').strip()}")
        parsed = parse_json_unique(data.decode("utf-8"))
        if not isinstance(parsed, dict):
            raise MnemeProtocolError("health response must be a JSON object")
        return parsed

    def status(self, *, timeout_s: float | None = None) -> dict[str, Any]:
        """Call Unix `status` frame (returns revision, generation, cache/write counters)."""
        if self._socket_path is None:
            raise MnemeTransportError("status() requires a Unix socket connection")
        reply = self._unix_exchange({"v": UNIX_PROTOCOL_VERSION, "op": "status"}, timeout_s=timeout_s)
        if not reply.get("ok"):
            raise MnemeTransportError(str(reply.get("error", "status refused")))
        status_obj = reply.get("status")
        if not isinstance(status_obj, dict):
            raise MnemeProtocolError("status reply missing 'status' object")
        return status_obj

    def mcp_rpc(
        self,
        method: str,
        params: Mapping[str, Any] | None = None,
        *,
        scope: str | None = None,
        timeout_s: float | None = None,
    ) -> Any:
        """Send one JSON-RPC 2.0 MCP message and return its `result`."""
        rpc_req: dict[str, Any] = {
            "jsonrpc": "2.0",
            "id": self._next_id(),
            "method": method,
        }
        if params is not None:
            rpc_req["params"] = dict(params)

        if self._socket_path is not None:
            target_scope = scope if scope is not None else self._default_scope
            if not target_scope:
                raise ValueError("Unix MCP calls require a scope (pass scope=... or client default)")
            frame: dict[str, Any] = {
                "v": UNIX_PROTOCOL_VERSION,
                "op": "mcp",
                "scope": target_scope,
                "body": rpc_req,
            }
            cap = self._capability_unix()
            if cap is not None:
                frame["capability"] = cap
            if self._presenter is not None:
                frame["presenter"] = self._presenter
            reply = self._unix_exchange(frame, timeout_s=timeout_s)
            if not reply.get("ok"):
                err_msg = str(reply.get("error", "request refused"))
                if "capability" in err_msg.lower() or "denied" in err_msg.lower() or "scope" in err_msg.lower():
                    raise MnemeAuthError(err_msg)
                raise MnemeTransportError(err_msg)
            rpc_resp = reply.get("body")
        else:
            raw_body = json.dumps(rpc_req, separators=(",", ":"), ensure_ascii=False).encode("utf-8")
            status, data = self._http_request("POST", "/mcp", raw_body, timeout_s=timeout_s)
            if status in (401, 403):
                raise MnemeAuthError(data.decode("utf-8", errors="replace").strip())
            if status != 200:
                raise MnemeTransportError(f"HTTP {status}: {data.decode('utf-8', errors='replace').strip()}")
            rpc_resp = parse_json_unique(data.decode("utf-8"))

        if not isinstance(rpc_resp, dict):
            raise MnemeProtocolError("JSON-RPC reply must be an object")
        if "error" in rpc_resp:
            err = rpc_resp["error"]
            raise MnemeRpcError(int(err.get("code", -32603)), str(err.get("message", "rpc error")))
        return rpc_resp.get("result")

    def initialize(self, *, scope: str | None = None, timeout_s: float | None = None) -> dict[str, Any]:
        return dict(self.mcp_rpc("initialize", {}, scope=scope, timeout_s=timeout_s))

    def list_tools(self, *, scope: str | None = None, timeout_s: float | None = None) -> list[dict[str, Any]]:
        result = self.mcp_rpc("tools/list", {}, scope=scope, timeout_s=timeout_s)
        return list(result.get("tools", []))

    def call_tool(
        self,
        name: str,
        arguments: Mapping[str, Any] | None = None,
        *,
        scope: str | None = None,
        timeout_s: float | None = None,
    ) -> ToolCallOutcome:
        result = self.mcp_rpc(
            "tools/call",
            {"name": name, "arguments": dict(arguments or {})},
            scope=scope,
            timeout_s=timeout_s,
        )
        content = result.get("content", [])
        text = content[0]["text"] if content and isinstance(content[0], dict) else ""
        is_error = bool(result.get("isError", False))
        decoded_preserves: Value | None = None
        decoded_json: Any = None
        if text:
            try:
                parsed = parse_json_unique(text)
                decoded_json = parsed
                if (
                    isinstance(parsed, dict)
                    and parsed.get("format") == "mneme.preserves-tagged-json"
                    and parsed.get("version") == 1
                ):
                    decoded_preserves = decode_document(text)
            except Exception:
                pass
        return ToolCallOutcome(
            text=text,
            is_error=is_error,
            decoded_preserves=decoded_preserves,
            decoded_json=decoded_json,
        )

    def _raise_on_tool_error(self, outcome: ToolCallOutcome) -> None:
        if not outcome.is_error:
            return
        code: str | None = None
        message = outcome.text or "tool call failed"
        if isinstance(outcome.decoded_preserves, DictVal):
            err_val = outcome.decoded_preserves.get_symbol("error")
            if isinstance(err_val, DictVal):
                c = err_val.get_symbol("code")
                m = err_val.get_symbol("message")
                if isinstance(c, SymbolVal):
                    code = c.value
                if isinstance(m, StringVal):
                    message = m.value
        elif isinstance(outcome.decoded_json, dict):
            raw_code = outcome.decoded_json.get("code")
            if isinstance(raw_code, str):
                code = raw_code
            raw_msg = outcome.decoded_json.get("message") or outcome.decoded_json.get("error")
            if isinstance(raw_msg, str):
                message = raw_msg
        if code == "denied":
            raise MnemeAuthError(message)
        raise MnemeApiError(message, code=code, raw_text=outcome.text)

    def _call_json_tool(
        self,
        name: str,
        arguments: Mapping[str, Any],
        *,
        scope: str | None = None,
        timeout_s: float | None = None,
    ) -> dict[str, Any]:
        outcome = self.call_tool(name, arguments, scope=scope, timeout_s=timeout_s)
        self._raise_on_tool_error(outcome)
        if not isinstance(outcome.decoded_json, dict):
            raise MnemeProtocolError(f"{name} reply was not a JSON object")
        return outcome.decoded_json

    # --- High-level typed Mneme API wrappers ---

    def execute_command(
        self,
        document: Mapping[str, Any],
        *,
        scope: str | None = None,
        timeout_s: float | None = None,
    ) -> Value:
        """Execute a canonical tagged `mneme.agent-command` document via `mneme_command`."""
        outcome = self.call_tool("mneme_command", {"document": document}, scope=scope, timeout_s=timeout_s)
        self._raise_on_tool_error(outcome)
        if outcome.decoded_preserves is None:
            raise MnemeProtocolError("mneme_command reply was not a tagged Preserves document")
        return outcome.decoded_preserves

    def capabilities(
        self,
        *,
        request_id: str | None = None,
        scope: str | None = None,
        timeout_s: float | None = None,
    ) -> Value:
        doc = capabilities_command(request_id or f"py-cap-{self._next_id()}")
        return self.execute_command(doc, scope=scope, timeout_s=timeout_s)

    def recall(
        self,
        *,
        query: str,
        at: str,
        scope: str | None = None,
        request_id: str | None = None,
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
        timeout_s: float | None = None,
    ) -> Value:
        """Call the typed `mneme_recall` MCP tool (contract version 1)."""
        target_scope = scope if scope is not None else self._default_scope
        args = mcp_recall_arguments(
            request_id=request_id or f"py-recall-{self._next_id()}",
            query=query,
            at=at,
            scope=target_scope,
            revision=revision,
            temporal=temporal,
            modes=modes,
            max_items=max_items,
            max_context_bytes=max_context_bytes,
            max_quote_bytes=max_quote_bytes,
            max_time_ms=max_time_ms,
            lexical_version=lexical_version,
            language_hint=language_hint,
            temporal_constraint=temporal_constraint,
            relative_temporal_policy=relative_temporal_policy,
            query_budget_bytes=query_budget_bytes,
        )
        outcome = self.call_tool("mneme_recall", args, scope=target_scope, timeout_s=timeout_s)
        self._raise_on_tool_error(outcome)
        if outcome.decoded_preserves is None:
            raise MnemeProtocolError("mneme_recall reply was not a tagged Preserves document")
        return outcome.decoded_preserves

    # --- CoW Memory Branches (`mneme_branch_*`) ---

    def branch_create(
        self,
        scope: str | None,
        name: str,
        *,
        base_revision: str | None = None,
        purpose: str | None = None,
        actor: str | None = None,
        request_id: str | None = None,
        timeout_s: float | None = None,
    ) -> dict[str, Any]:
        """Call `mneme_branch_create` (contract v1; requires write capability)."""
        target_scope = scope if scope is not None else self._default_scope
        args = mcp_branch_create_arguments(
            request_id=request_id or f"py-branch-create-{self._next_id()}",
            name=name,
            scope=target_scope,
            base_revision=base_revision,
            actor=actor,
            purpose=purpose,
        )
        return self._call_json_tool("mneme_branch_create", args, scope=target_scope, timeout_s=timeout_s)

    def branch_list(
        self,
        scope: str | None = None,
        *,
        include_closed: bool = False,
        limit: int | None = None,
        request_id: str | None = None,
        timeout_s: float | None = None,
    ) -> dict[str, Any]:
        """Call `mneme_branch_list` (contract v1)."""
        target_scope = scope if scope is not None else self._default_scope
        args = mcp_branch_list_arguments(
            request_id=request_id or f"py-branch-list-{self._next_id()}",
            scope=target_scope,
            include_closed=include_closed,
            limit=limit,
        )
        return self._call_json_tool("mneme_branch_list", args, scope=target_scope, timeout_s=timeout_s)

    def branch_diff(
        self,
        scope: str | None,
        branch: str,
        *,
        max_entries: int | None = None,
        request_id: str | None = None,
        timeout_s: float | None = None,
    ) -> dict[str, Any]:
        """Call `mneme_branch_diff` (contract v1)."""
        target_scope = scope if scope is not None else self._default_scope
        args = mcp_branch_diff_arguments(
            request_id=request_id or f"py-branch-diff-{self._next_id()}",
            branch=branch,
            scope=target_scope,
            max_entries=max_entries,
        )
        return self._call_json_tool("mneme_branch_diff", args, scope=target_scope, timeout_s=timeout_s)

    def branch_merge(
        self,
        scope: str | None,
        branch: str,
        *,
        resolutions: Mapping[str, str] | None = None,
        actor: str | None = None,
        idempotency_key: str | None = None,
        request_id: str | None = None,
        timeout_s: float | None = None,
    ) -> dict[str, Any]:
        """Call `mneme_branch_merge` (contract v1; requires write capability)."""
        target_scope = scope if scope is not None else self._default_scope
        args = mcp_branch_merge_arguments(
            request_id=request_id or f"py-branch-merge-{self._next_id()}",
            branch=branch,
            scope=target_scope,
            actor=actor,
            idempotency_key=idempotency_key,
            resolutions=resolutions,
        )
        return self._call_json_tool("mneme_branch_merge", args, scope=target_scope, timeout_s=timeout_s)

    def branch_abort(
        self,
        scope: str | None,
        branch: str,
        *,
        reason: str | None = None,
        actor: str | None = None,
        request_id: str | None = None,
        timeout_s: float | None = None,
    ) -> dict[str, Any]:
        """Call `mneme_branch_abort` (contract v1; requires write capability)."""
        target_scope = scope if scope is not None else self._default_scope
        args = mcp_branch_abort_arguments(
            request_id=request_id or f"py-branch-abort-{self._next_id()}",
            branch=branch,
            scope=target_scope,
            actor=actor,
            reason=reason,
        )
        return self._call_json_tool("mneme_branch_abort", args, scope=target_scope, timeout_s=timeout_s)

    # --- Procedural Playbooks (`mneme_playbook_*`) ---

    def playbook_create(
        self,
        scope: str | None,
        title: str,
        *,
        steps: Sequence[str | Mapping[str, str]],
        trigger_tags: Sequence[str] | None = None,
        preconditions: Sequence[str] | None = None,
        pin_dependencies: Sequence[str] | None = None,
        outcome_evidence: Sequence[str] | None = None,
        actor: str | None = None,
        idempotency_key: str | None = None,
        request_id: str | None = None,
        timeout_s: float | None = None,
    ) -> dict[str, Any]:
        """Call `mneme_playbook_create` (contract v1; requires write capability)."""
        target_scope = scope if scope is not None else self._default_scope
        args = mcp_playbook_create_arguments(
            request_id=request_id or f"py-playbook-create-{self._next_id()}",
            title=title,
            steps=steps,
            scope=target_scope,
            actor=actor,
            trigger_tags=trigger_tags,
            preconditions=preconditions,
            pin_dependencies=pin_dependencies,
            outcome_evidence=outcome_evidence,
            idempotency_key=idempotency_key,
        )
        return self._call_json_tool("mneme_playbook_create", args, scope=target_scope, timeout_s=timeout_s)

    def playbook_list(
        self,
        scope: str | None = None,
        *,
        include_inactive: bool = False,
        limit: int | None = None,
        request_id: str | None = None,
        timeout_s: float | None = None,
    ) -> dict[str, Any]:
        """Call `mneme_playbook_list` (contract v1)."""
        target_scope = scope if scope is not None else self._default_scope
        args = mcp_playbook_list_arguments(
            request_id=request_id or f"py-playbook-list-{self._next_id()}",
            scope=target_scope,
            include_inactive=include_inactive,
            limit=limit,
        )
        return self._call_json_tool("mneme_playbook_list", args, scope=target_scope, timeout_s=timeout_s)

    def playbook_inspect(
        self,
        scope: str | None,
        playbook_id: str,
        *,
        history: bool = False,
        request_id: str | None = None,
        timeout_s: float | None = None,
    ) -> dict[str, Any]:
        """Call `mneme_playbook_inspect` (contract v1)."""
        target_scope = scope if scope is not None else self._default_scope
        args = mcp_playbook_inspect_arguments(
            request_id=request_id or f"py-playbook-inspect-{self._next_id()}",
            playbook_id=playbook_id,
            scope=target_scope,
            history=history,
        )
        return self._call_json_tool("mneme_playbook_inspect", args, scope=target_scope, timeout_s=timeout_s)

    def playbook_reverify(
        self,
        scope: str | None,
        playbook_id: str,
        *,
        pin_dependencies: Sequence[str] | None = None,
        outcome_evidence: Sequence[str] | None = None,
        title: str | None = None,
        trigger_tags: Sequence[str] | None = None,
        preconditions: Sequence[str] | None = None,
        steps: Sequence[str | Mapping[str, str]] | None = None,
        actor: str | None = None,
        idempotency_key: str | None = None,
        request_id: str | None = None,
        timeout_s: float | None = None,
    ) -> dict[str, Any]:
        """Call `mneme_playbook_reverify` (contract v1; requires write capability)."""
        target_scope = scope if scope is not None else self._default_scope
        args = mcp_playbook_reverify_arguments(
            request_id=request_id or f"py-playbook-reverify-{self._next_id()}",
            playbook_id=playbook_id,
            scope=target_scope,
            actor=actor,
            pin_dependencies=pin_dependencies,
            outcome_evidence=outcome_evidence,
            title=title,
            trigger_tags=trigger_tags,
            preconditions=preconditions,
            steps=steps,
            idempotency_key=idempotency_key,
        )
        return self._call_json_tool("mneme_playbook_reverify", args, scope=target_scope, timeout_s=timeout_s)

    # --- Prospective Memory Watches (`mneme_watch_poll`) ---

    def watch_poll(
        self,
        scope: str | None,
        kind: str,
        *,
        since_revision: str | None = None,
        entity_id: str | None = None,
        max_rows: int | None = None,
        max_fuel: int | None = None,
        max_delta_tuples: int | None = None,
        request_id: str | None = None,
        timeout_s: float | None = None,
    ) -> dict[str, Any]:
        """Call `mneme_watch_poll` (contract v1)."""
        target_scope = scope if scope is not None else self._default_scope
        args = mcp_watch_poll_arguments(
            request_id=request_id or f"py-watch-poll-{self._next_id()}",
            kind=kind,
            scope=target_scope,
            since_revision=since_revision,
            entity_id=entity_id,
            max_rows=max_rows,
            max_fuel=max_fuel,
            max_delta_tuples=max_delta_tuples,
        )
        return self._call_json_tool("mneme_watch_poll", args, scope=target_scope, timeout_s=timeout_s)

    def compile_context(
        self,
        *,
        task: str,
        scope: str | None = None,
        request_id: str | None = None,
        as_of: str | None = None,
        token_budget: int | None = None,
        max_bytes: int | None = None,
        timeout_s: float | None = None,
    ) -> dict[str, Any]:
        """Call `mneme_compile_context` and return the decoded `mneme.context-packet` v1 dict."""
        target_scope = scope if scope is not None else self._default_scope
        args = mcp_compile_context_arguments(
            request_id=request_id or f"py-ctx-{self._next_id()}",
            task=task,
            scope=target_scope,
            as_of=as_of,
            token_budget=token_budget,
            max_bytes=max_bytes,
        )
        outcome = self.call_tool("mneme_compile_context", args, scope=target_scope, timeout_s=timeout_s)
        self._raise_on_tool_error(outcome)
        if not isinstance(outcome.decoded_json, dict) or outcome.decoded_json.get("format") != "mneme.context-packet":
            raise MnemeProtocolError("mneme_compile_context reply was not a mneme.context-packet")
        return outcome.decoded_json

    def record(
        self,
        *,
        scope: str,
        base_revision: str,
        idempotency_key: str,
        records: Sequence[RecordVal],
        sources: Sequence[tuple[bytes, str]] | None = None,
        request_id: str | None = None,
        timeout_s: float | None = None,
    ) -> Value:
        doc = record_command(
            request_id=request_id or f"py-record-{self._next_id()}",
            scope=scope,
            base_revision=base_revision,
            idempotency_key=idempotency_key,
            records=records,
            sources=sources,
        )
        return self.execute_command(doc, scope=scope, timeout_s=timeout_s)

    def explain(
        self,
        *,
        scope: str,
        assertion: str,
        max_nodes: int | None = None,
        max_excerpt_bytes: int | None = None,
        request_id: str | None = None,
        timeout_s: float | None = None,
    ) -> Value:
        doc = explain_command(
            request_id=request_id or f"py-explain-{self._next_id()}",
            scope=scope,
            assertion=assertion,
            max_nodes=max_nodes,
            max_excerpt_bytes=max_excerpt_bytes,
        )
        return self.execute_command(doc, scope=scope, timeout_s=timeout_s)

    def revise(
        self,
        *,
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
        request_id: str | None = None,
        timeout_s: float | None = None,
    ) -> Value:
        doc = revise_command(
            request_id=request_id or f"py-revise-{self._next_id()}",
            scope=scope,
            base_revision=base_revision,
            idempotency_key=idempotency_key,
            assertion=assertion,
            action=action,
            rationale=rationale,
            decision=decision,
            decision_revision=decision_revision,
            revised_revision=revised_revision,
            superseded_by=superseded_by,
        )
        return self.execute_command(doc, scope=scope, timeout_s=timeout_s)

    def resume(
        self,
        *,
        scope: str,
        checkpoint: str,
        request_id: str | None = None,
        timeout_s: float | None = None,
    ) -> Value:
        doc = resume_command(
            request_id=request_id or f"py-resume-{self._next_id()}",
            scope=scope,
            checkpoint=checkpoint,
        )
        return self.execute_command(doc, scope=scope, timeout_s=timeout_s)

    def forget(
        self,
        *,
        scope: str,
        base_revision: str,
        idempotency_key: str,
        selector_kind: str,
        target: str,
        revision: str | None = None,
        effective: str | None = None,
        request_id: str | None = None,
        timeout_s: float | None = None,
    ) -> Value:
        doc = forget_command(
            request_id=request_id or f"py-forget-{self._next_id()}",
            scope=scope,
            base_revision=base_revision,
            idempotency_key=idempotency_key,
            selector_kind=selector_kind,
            target=target,
            revision=revision,
            effective=effective,
        )
        return self.execute_command(doc, scope=scope, timeout_s=timeout_s)
