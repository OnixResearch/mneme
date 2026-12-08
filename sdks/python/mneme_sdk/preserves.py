"""Strict lossless codec for `mneme.preserves-tagged-json` version 1.

Mirrors `mneme-core/src/transport.rs` without duplicating domain validation:
every Preserves value kind carries an explicit `t` tag, symbols and strings
remain distinct, integers are decimal strings, doubles carry 16 lowercase hex
IEEE-754 bits, bytes use strict Base64, and duplicate JSON object keys are
refused at every depth.
"""

from __future__ import annotations

import base64
import binascii
from dataclasses import dataclass
import json
import re
import struct
from typing import Any, Iterable, Mapping, Sequence, Tuple, Union

TRANSPORT_FORMAT = "mneme.preserves-tagged-json"
TRANSPORT_VERSION = 1
MAX_DEPTH = 32
MAX_INTEGER_DIGITS = 9864

_LOWER_HEX_16 = re.compile(r"^[0-9a-f]{16}$")
_LOWER_HEX_32 = re.compile(r"^[0-9a-f]{32}$")
_DECIMAL_INT = re.compile(r"^-?(?:0|[1-9][0-9]*)$")
_SCOPE_CLASSES = frozenset({"user", "workspace", "project", "agent", "task", "hypothesis"})


class PreservesError(ValueError):
    """Raised when a tagged-JSON document violates the transport contract."""


@dataclass(frozen=True)
class BoolVal:
    value: bool


@dataclass(frozen=True)
class DoubleVal:
    """IEEE-754 binary64 preserved by its exact 16 lowercase hex bits."""

    bits_hex: str

    def __post_init__(self) -> None:
        if not _LOWER_HEX_16.match(self.bits_hex):
            raise PreservesError("double bits must be exactly 16 lowercase hexadecimal digits")

    @classmethod
    def from_float(cls, value: float) -> DoubleVal:
        raw = struct.pack(">d", value)
        return cls(raw.hex())

    def to_float(self) -> float:
        return float(struct.unpack(">d", bytes.fromhex(self.bits_hex))[0])


@dataclass(frozen=True)
class IntVal:
    value: int

    def __post_init__(self) -> None:
        if isinstance(self.value, bool) or not isinstance(self.value, int):
            raise PreservesError("int value must be an integer")


@dataclass(frozen=True)
class StringVal:
    value: str


@dataclass(frozen=True)
class SymbolVal:
    value: str


@dataclass(frozen=True)
class BytesVal:
    value: bytes


@dataclass(frozen=True)
class RecordVal:
    label: Value
    fields: Tuple[Value, ...]

    @classmethod
    def named(cls, label: str, fields: Sequence[Value] = ()) -> RecordVal:
        return cls(SymbolVal(label), tuple(fields))


@dataclass(frozen=True)
class SequenceVal:
    items: Tuple[Value, ...]


@dataclass(frozen=True)
class SetVal:
    items: Tuple[Value, ...]


@dataclass(frozen=True)
class DictVal:
    entries: Tuple[Tuple[Value, Value], ...]

    @classmethod
    def symbol_dict(cls, pairs: Iterable[Tuple[str, Value]]) -> DictVal:
        items = list(pairs)
        seen: set[str] = set()
        for key, _ in items:
            if key in seen:
                raise PreservesError(f"duplicate dictionary symbol key {key!r}")
            seen.add(key)
        # Canonical symbol key order matches Rust BTreeMap<Symbol, Value>.
        items.sort(key=lambda pair: pair[0])
        return cls(tuple((SymbolVal(k), v) for k, v in items))

    def get_symbol(self, name: str) -> Value | None:
        target = SymbolVal(name)
        for key, val in self.entries:
            if key == target:
                return val
        return None


@dataclass(frozen=True)
class EmbeddedVal:
    value: Value


Value = Union[
    BoolVal,
    DoubleVal,
    IntVal,
    StringVal,
    SymbolVal,
    BytesVal,
    RecordVal,
    SequenceVal,
    SetVal,
    DictVal,
    EmbeddedVal,
]


def _unique_object_pairs(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    out: dict[str, Any] = {}
    for key, val in pairs:
        if key in out:
            raise PreservesError(f"duplicate JSON object member {key!r}")
        out[key] = val
    return out


def parse_json_unique(text: str) -> Any:
    """Parse JSON while rejecting duplicate object keys at every depth."""
    try:
        return json.loads(text, object_pairs_hook=_unique_object_pairs)
    except PreservesError:
        raise
    except json.JSONDecodeError as exc:
        raise PreservesError(f"invalid JSON: {exc}") from exc


def encode_value(value: Value) -> dict[str, Any]:
    """Encode one Preserves value into its tagged JSON object form."""
    if isinstance(value, BoolVal):
        return {"t": "bool", "v": value.value}
    if isinstance(value, DoubleVal):
        return {"t": "double", "bits": value.bits_hex}
    if isinstance(value, IntVal):
        return {"t": "int", "v": str(value.value)}
    if isinstance(value, StringVal):
        return {"t": "string", "v": value.value}
    if isinstance(value, SymbolVal):
        return {"t": "symbol", "v": value.value}
    if isinstance(value, BytesVal):
        return {"t": "bytes", "v": base64.b64encode(value.value).decode("ascii")}
    if isinstance(value, RecordVal):
        return {
            "t": "record",
            "label": encode_value(value.label),
            "fields": [encode_value(field) for field in value.fields],
        }
    if isinstance(value, SequenceVal):
        return {"t": "sequence", "items": [encode_value(item) for item in value.items]}
    if isinstance(value, SetVal):
        return {"t": "set", "items": [encode_value(item) for item in value.items]}
    if isinstance(value, DictVal):
        return {
            "t": "dictionary",
            "entries": [
                {"t": "entry", "key": encode_value(k), "value": encode_value(v)}
                for k, v in value.entries
            ],
        }
    if isinstance(value, EmbeddedVal):
        return {"t": "embedded", "value": encode_value(value.value)}
    raise PreservesError(f"unsupported Preserves value type: {type(value).__name__}")


def encode_document(value: Value) -> dict[str, Any]:
    """Wrap one encoded Preserves value in the versioned transport envelope."""
    return {
        "format": TRANSPORT_FORMAT,
        "version": TRANSPORT_VERSION,
        "value": encode_value(value),
    }


def encode_document_string(value: Value) -> str:
    """Render a versioned tagged-JSON transport document as compact JSON."""
    return json.dumps(encode_document(value), separators=(",", ":"), ensure_ascii=False)


def _reject_extra(obj: Mapping[str, Any], allowed: frozenset[str], context: str) -> None:
    extra = set(obj.keys()) - allowed
    if extra:
        raise PreservesError(f"unexpected member(s) in {context}: {sorted(extra)}")


def decode_value(obj: Any, depth: int = 0) -> Value:
    """Decode one tagged JSON object without coercion or fallback."""
    if not isinstance(obj, dict):
        raise PreservesError("tagged value must be a JSON object")
    tag = obj.get("t")
    if not isinstance(tag, str):
        raise PreservesError("tagged value must carry a string 't' tag")

    if tag == "bool":
        _reject_extra(obj, frozenset({"t", "v"}), "bool")
        val = obj.get("v")
        if not isinstance(val, bool):
            raise PreservesError("bool value must be a JSON boolean")
        return BoolVal(val)

    if tag == "double":
        _reject_extra(obj, frozenset({"t", "bits"}), "double")
        bits = obj.get("bits")
        if not isinstance(bits, str) or not _LOWER_HEX_16.match(bits):
            raise PreservesError("double bits must be exactly 16 lowercase hexadecimal digits")
        return DoubleVal(bits)

    if tag == "int":
        _reject_extra(obj, frozenset({"t", "v"}), "int")
        text = obj.get("v")
        if not isinstance(text, str) or not _DECIMAL_INT.match(text):
            raise PreservesError("int value must be canonical decimal integer text")
        digits = len(text) - (1 if text.startswith("-") else 0)
        if digits > MAX_INTEGER_DIGITS:
            raise PreservesError(f"integer exceeds {MAX_INTEGER_DIGITS}-digit limit")
        return IntVal(int(text))

    if tag == "string":
        _reject_extra(obj, frozenset({"t", "v"}), "string")
        val = obj.get("v")
        if not isinstance(val, str):
            raise PreservesError("string value must be a JSON string")
        return StringVal(val)

    if tag == "symbol":
        _reject_extra(obj, frozenset({"t", "v"}), "symbol")
        val = obj.get("v")
        if not isinstance(val, str):
            raise PreservesError("symbol value must be a JSON string")
        return SymbolVal(val)

    if tag == "bytes":
        _reject_extra(obj, frozenset({"t", "v"}), "bytes")
        val = obj.get("v")
        if not isinstance(val, str) or not val.isascii():
            raise PreservesError("bytes value must be a strict Base64 ASCII string")
        try:
            raw = base64.b64decode(val, validate=True)
        except (binascii.Error, ValueError) as exc:
            raise PreservesError(f"invalid Base64 bytes: {exc}") from exc
        if base64.b64encode(raw).decode("ascii") != val:
            raise PreservesError("bytes Base64 encoding is not canonical")
        return BytesVal(raw)

    if depth >= MAX_DEPTH:
        raise PreservesError(f"value nesting exceeds {MAX_DEPTH} levels")

    if tag == "record":
        _reject_extra(obj, frozenset({"t", "label", "fields"}), "record")
        if "label" not in obj:
            raise PreservesError("record is missing its label")
        fields_raw = obj.get("fields")
        if not isinstance(fields_raw, list):
            raise PreservesError("record fields must be an array")
        return RecordVal(
            label=decode_value(obj["label"], depth + 1),
            fields=tuple(decode_value(item, depth + 1) for item in fields_raw),
        )

    if tag in ("sequence", "set"):
        _reject_extra(obj, frozenset({"t", "items"}), tag)
        items_raw = obj.get("items")
        if not isinstance(items_raw, list):
            raise PreservesError(f"{tag} items must be an array")
        decoded = tuple(decode_value(item, depth + 1) for item in items_raw)
        if tag == "set":
            if len(set(decoded)) != len(decoded):
                raise PreservesError("set contains a duplicate element")
            return SetVal(decoded)
        return SequenceVal(decoded)

    if tag == "dictionary":
        _reject_extra(obj, frozenset({"t", "entries"}), "dictionary")
        entries_raw = obj.get("entries")
        if not isinstance(entries_raw, list):
            raise PreservesError("dictionary entries must be an array")
        entries: list[tuple[Value, Value]] = []
        seen_keys: set[Value] = set()
        for entry in entries_raw:
            if not isinstance(entry, dict):
                raise PreservesError("dictionary entry must be an object")
            _reject_extra(entry, frozenset({"t", "key", "value"}), "entry")
            if entry.get("t") != "entry":
                raise PreservesError("dictionary entry must carry t='entry'")
            if "key" not in entry or "value" not in entry:
                raise PreservesError("dictionary entry must carry key and value")
            key = decode_value(entry["key"], depth + 1)
            if key in seen_keys:
                raise PreservesError("dictionary contains a duplicate key")
            seen_keys.add(key)
            val = decode_value(entry["value"], depth + 1)
            entries.append((key, val))
        return DictVal(tuple(entries))

    if tag == "embedded":
        _reject_extra(obj, frozenset({"t", "value"}), "embedded")
        if "value" not in obj:
            raise PreservesError("embedded value is missing 'value'")
        return EmbeddedVal(decode_value(obj["value"], depth + 1))

    raise PreservesError(f"unsupported tagged value type {tag!r}")


def decode_document_value(document: Any) -> Value:
    """Decode an already-parsed tagged-JSON transport document."""
    if not isinstance(document, dict):
        raise PreservesError("transport document must be a JSON object")
    _reject_extra(document, frozenset({"format", "version", "value"}), "document")
    if document.get("format") != TRANSPORT_FORMAT:
        raise PreservesError(f"unsupported transport format {document.get('format')!r}")
    version = document.get("version")
    if isinstance(version, bool) or version != TRANSPORT_VERSION:
        raise PreservesError(f"unsupported transport version {version!r}")
    if "value" not in document:
        raise PreservesError("transport document is missing its value")
    return decode_value(document["value"], depth=0)


def decode_document(text: str) -> Value:
    """Strictly decode a tagged-JSON transport document from text."""
    return decode_document_value(parse_json_unique(text))


# --- Typed Mneme Domain Value Constructors (pure wire builders) ---


def _require_hex32(hex_id: str, label: str) -> str:
    if not isinstance(hex_id, str) or not _LOWER_HEX_32.match(hex_id):
        raise PreservesError(f"{label} must be 32 lowercase hexadecimal digits")
    return hex_id


def record_id_value(hex_id: str) -> RecordVal:
    return RecordVal.named("record-id", (StringVal(_require_hex32(hex_id, "record-id")),))


def revision_id_value(hex_id: str) -> RecordVal:
    return RecordVal.named("revision-id", (StringVal(_require_hex32(hex_id, "revision-id")),))


def workspace_revision_value(hex_id: str) -> RecordVal:
    return RecordVal.named(
        "workspace-revision",
        (StringVal(_require_hex32(hex_id, "workspace-revision")),),
    )


def scope_value(scope: str) -> RecordVal:
    if ":" not in scope:
        raise PreservesError("scope must be class:local")
    cls, local = scope.split(":", 1)
    if cls not in _SCOPE_CLASSES or not local.strip():
        raise PreservesError(f"invalid scope {scope!r}")
    return RecordVal.named("scope", (SymbolVal(cls), StringVal(local)))


def instant_value(nanos: int) -> RecordVal:
    return RecordVal.named("instant", (IntVal(nanos),))


def valid_time_unknown() -> RecordVal:
    return RecordVal.named("valid-time", (SymbolVal("unknown"),))


def valid_time_instant(nanos: int) -> RecordVal:
    inst = instant_value(nanos)
    return RecordVal.named("valid-time", (inst, inst))


def valid_time_always() -> RecordVal:
    return RecordVal.named("valid-time", (SymbolVal("open"), SymbolVal("open")))


def recorded_time_value(nanos: int, revision_order: int = 0) -> RecordVal:
    return RecordVal.named("recorded-time", (instant_value(nanos), IntVal(revision_order)))


def local_ref_value(target_hex: str, kind: str) -> RecordVal:
    return RecordVal.named("local-ref", (record_id_value(target_hex), SymbolVal(kind)))


def pinned_ref_value(target_hex: str, revision_hex: str, kind: str) -> RecordVal:
    return RecordVal.named(
        "pinned-ref",
        (record_id_value(target_hex), revision_id_value(revision_hex), SymbolVal(kind)),
    )


def record_envelope(
    *,
    kind: str,
    record_id: str,
    revision_id: str,
    scope: str,
    recorded_nanos: int,
    payload: Mapping[str, Value],
    predecessor: str | None = None,
    schema_version: int = 1,
    revision_order: int = 0,
) -> RecordVal:
    """Build a `<mneme-record ...>` envelope in canonical field order."""
    pred: Value = SymbolVal("none") if predecessor is None else revision_id_value(predecessor)
    return RecordVal.named(
        "mneme-record",
        (
            IntVal(schema_version),
            SymbolVal(kind),
            record_id_value(record_id),
            revision_id_value(revision_id),
            pred,
            scope_value(scope),
            recorded_time_value(recorded_nanos, revision_order),
            DictVal.symbol_dict(payload.items()),
        ),
    )


def episode_record(
    *,
    record_id: str,
    revision_id: str,
    scope: str,
    actor: str,
    episode_type: str,
    occurred_nanos: int,
    summary: str,
    recorded_nanos: int | None = None,
    source_ref: RecordVal | None = None,
    related: Sequence[RecordVal] = (),
    extensions: Mapping[str, Value] | None = None,
) -> RecordVal:
    """Build a typed `episode` record envelope."""
    fields: dict[str, Value] = {
        "actor": StringVal(actor),
        "episode-type": SymbolVal(episode_type),
        "occurred": valid_time_instant(occurred_nanos),
        "summary": StringVal(summary),
    }
    if source_ref is not None:
        fields["source"] = source_ref
    if related:
        fields["related"] = SetVal(tuple(related))
    if extensions:
        for key, val in extensions.items():
            if key not in fields:
                fields[key] = val
    return record_envelope(
        kind="episode",
        record_id=record_id,
        revision_id=revision_id,
        scope=scope,
        recorded_nanos=occurred_nanos if recorded_nanos is None else recorded_nanos,
        payload=fields,
    )


def checkpoint_record(
    *,
    record_id: str,
    revision_id: str,
    scope: str,
    goal: str,
    state: str,
    recorded_nanos: int,
    workspace_revision: str | None = None,
    episodes: Sequence[RecordVal] = (),
    verified_outcomes: Sequence[RecordVal] = (),
    note: str | None = None,
    extensions: Mapping[str, Value] | None = None,
) -> RecordVal:
    """Build a typed `checkpoint` record envelope."""
    fields: dict[str, Value] = {
        "goal": StringVal(goal),
        "state": SymbolVal(state),
        "episodes": SetVal(tuple(episodes)),
        "verified-outcomes": SetVal(tuple(verified_outcomes)),
    }
    if workspace_revision is not None:
        fields["revision"] = workspace_revision_value(workspace_revision)
    if note is not None:
        fields["note"] = StringVal(note)
    if extensions:
        for key, val in extensions.items():
            if key not in fields:
                fields[key] = val
    return record_envelope(
        kind="checkpoint",
        record_id=record_id,
        revision_id=revision_id,
        scope=scope,
        recorded_nanos=recorded_nanos,
        payload=fields,
        schema_version=2 if workspace_revision is not None else 1,
    )
