#!/usr/bin/env python3
"""Validate the frozen Clairic fixture, labels, mapping, and request digests.

This checker never contacts a model or the network. It reads the fixture,
rebuilds the canonical model-visible requests from sources.json only, and
compares their digests with manifest.json when that file exists. It also proves
that mutating a held-out label leaves every request byte unchanged.
"""

from __future__ import annotations

import argparse
import base64
import copy
import hashlib
import json
import sys
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
FIXTURE = HERE / "fixture"

ALLOWED_FIELD_TYPES = {
    "text",
    "number",
    "date",
    "time",
    "datetime",
    "duration",
    "boolean",
    "enum",
    "object",
    "list",
    "compute",
    "estimate",
    "forecast",
}
STANCES = {"affirm", "deny", "hypothesis"}
EVIDENCE_BY_KIND = {
    "text": {"clairic-span-char-to-utf8-byte"},
    "number": {"literal-answer"},
    "date": {"literal-answer"},
    "enum": {"literal-answer"},
    "boolean": {"field-only-no-claim"},
}


def fail(message: str) -> None:
    raise SystemExit(f"FAIL: {message}")


def sha256_hex(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def load_json(path: Path) -> Any:
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except Exception as error:  # noqa: BLE001 - report the exact path.
        fail(f"cannot parse {path}: {error}")


def canonical_bytes(value: Any) -> bytes:
    return json.dumps(
        value, ensure_ascii=False, sort_keys=True, separators=(",", ":")
    ).encode("utf-8")


def decode_source(source: dict[str, Any]) -> bytes:
    try:
        return base64.b64decode(source["sourceBytesBase64"], validate=True)
    except Exception as error:  # noqa: BLE001
        fail(f"{source.get('id')}: invalid sourceBytesBase64: {error}")


def check_source_digests(sources: dict[str, Any]) -> None:
    for source in sources["sources"]:
        raw = decode_source(source)
        digest = "sha256:" + sha256_hex(raw)
        if digest != source["sourceDigest"]:
            fail(f"{source['id']}: sourceDigest {digest} != {source['sourceDigest']}")
        raw.decode("utf-8")


def check_entities(sources: dict[str, Any]) -> dict[str, dict[str, Any]]:
    by_handle: dict[str, dict[str, Any]] = {}
    record_ids: set[str] = set()
    for entity in sources["entities"]:
        handle = entity["handle"]
        record_id = entity["recordId"]
        if not handle or not entity["label"]:
            fail("entity handle and label must be non-empty")
        if len(record_id) != 64 or any(c not in "0123456789abcdef" for c in record_id):
            fail(f"{handle}: recordId must be 32 lowercase hex bytes")
        if handle in by_handle or record_id in record_ids:
            fail(f"duplicate entity identity {handle}")
        by_handle[handle] = entity
        record_ids.add(record_id)
    return by_handle


def check_field_specs(sources: dict[str, Any]) -> None:
    for source in sources["sources"]:
        fields = source["fields"]
        if not isinstance(fields, dict) or not fields:
            fail(f"{source['id']}: at least one field is required")
        for name, spec in fields.items():
            if not isinstance(name, str) or not name:
                fail(f"{source['id']}: invalid field name {name!r}")
            kind = spec.get("type")
            if kind not in ALLOWED_FIELD_TYPES:
                fail(f"{source['id']}.{name}: unsupported type {kind!r}")
            if not spec.get("instructions"):
                fail(f"{source['id']}.{name}: instructions are required")
            if kind == "enum":
                values = spec.get("enum")
                if not isinstance(values, list) or not values:
                    fail(f"{source['id']}.{name}: enum requires a non-empty enum list")
            if kind == "object":
                fail(f"{source['id']}.{name}: v1 fixture does not use object fields")


def check_mapping(
    sources: dict[str, Any], mapping: dict[str, Any], entities: dict[str, dict[str, Any]]
) -> None:
    if mapping.get("targetSchema") != "mneme.extractor-output/v1":
        fail("mapping targetSchema must be mneme.extractor-output/v1")
    if mapping.get("version") != 1:
        fail("mapping version must be 1")
    bindings = mapping["bindings"]
    if not isinstance(bindings, list) or not bindings:
        fail("mapping bindings are required")
    seen: set[tuple[str, str]] = set()
    for binding in bindings:
        key = (binding["sourceId"], binding["field"])
        if key in seen:
            fail(f"duplicate mapping binding {key}")
        seen.add(key)
        if binding["entityHandle"] not in entities:
            fail(f"{key}: entity handle is not in the fixture roster")
        if not binding["predicate"]:
            fail(f"{key}: predicate is required")
        if binding["stance"] not in STANCES:
            fail(f"{key}: unsupported stance {binding['stance']!r}")
        source = next(
            (item for item in sources["sources"] if item["id"] == binding["sourceId"]),
            None,
        )
        if source is None:
            fail(f"{key}: source does not exist")
        spec = source["fields"].get(binding["field"])
        if spec is None:
            fail(f"{key}: field does not exist in the source")
        kind = spec["type"]
        allowed = EVIDENCE_BY_KIND.get(kind)
        if allowed is None:
            fail(f"{key}: no v1 evidence policy for type {kind!r}")
        if binding["evidence"] not in allowed:
            fail(f"{key}: evidence {binding['evidence']!r} does not match type {kind!r}")
        if binding["valueKind"] != kind:
            fail(f"{key}: valueKind {binding['valueKind']!r} != field type {kind!r}")
    for source in sources["sources"]:
        for name in source["fields"]:
            if (source["id"], name) not in seen:
                fail(f"{source['id']}.{name}: no mapping binding")


def check_labels(
    sources: dict[str, Any],
    mapping: dict[str, Any],
    labels: dict[str, Any],
    entities: dict[str, dict[str, Any]],
) -> None:
    bindings = {
        (binding["sourceId"], binding["field"]): binding
        for binding in mapping["bindings"]
    }
    source_by_id = {source["id"]: source for source in sources["sources"]}
    label_ids = [entry["sourceId"] for entry in labels["sources"]]
    if sorted(label_ids) != sorted(source_by_id):
        fail("labels must cover every source exactly once")
    if labels.get("visibleFixtureDigest") is None:
        fail("labels must bind the visible fixture digest")
    for entry in labels["sources"]:
        source = source_by_id[entry["sourceId"]]
        raw = decode_source(source)
        text = raw.decode("utf-8")
        fields = source["fields"]
        expected = entry["expectedFields"]
        if set(expected) != set(fields):
            fail(f"{source['id']}: expectedFields must cover exactly every field")
        if entry["fieldDenominator"] != len(fields):
            fail(f"{source['id']}: fieldDenominator must equal the field count")
        for name, spec in fields.items():
            binding = bindings[(source["id"], name)]
            value = expected[name]["value"]
            if value is None:
                if spec.get("nullable") is not True:
                    fail(f"{source['id']}.{name}: null label needs nullable true")
                if name not in entry["expectedNoClaims"]:
                    fail(f"{source['id']}.{name}: null label must expect no claim")
                continue
            if name in entry["expectedNoClaims"]:
                if binding["evidence"] != "field-only-no-claim":
                    fail(f"{source['id']}.{name}: unexpected no-claim label")
            kind = spec["type"]
            if kind == "number" and not isinstance(value, (int, float)):
                fail(f"{source['id']}.{name}: number label has wrong type")
            if kind == "boolean" and not isinstance(value, bool):
                fail(f"{source['id']}.{name}: boolean label has wrong type")
            if kind in {"text", "date", "time", "datetime"} and not isinstance(value, str):
                fail(f"{source['id']}.{name}: {kind} label has wrong type")
        claim_fields = [claim["field"] for claim in entry["expectedClaims"]]
        if len(claim_fields) != len(set(claim_fields)):
            fail(f"{source['id']}: duplicate expected claim field")
        for claim in entry["expectedClaims"]:
            field = claim["field"]
            binding = bindings[(source["id"], field)]
            if binding["entityHandle"] != claim["entityHandle"]:
                fail(f"{source['id']}.{field}: label handle != mapping handle")
            if binding["predicate"] != claim["predicate"]:
                fail(f"{source['id']}.{field}: label predicate != mapping predicate")
            if binding["stance"] != claim["stance"]:
                fail(f"{source['id']}.{field}: label stance != mapping stance")
            if claim["value"] != expected[field]["value"]:
                fail(f"{source['id']}.{field}: claim value != expected field value")
            if claim["validTime"] != "unknown":
                fail(f"{source['id']}.{field}: v1 validTime must be unknown")
            check_span(text, raw, claim["span"], claim["quote"], field)
            if "clairicCharacterSpan" not in claim:
                fail(f"{source['id']}.{field}: missing clairicCharacterSpan")
            char_span = claim["clairicCharacterSpan"]
            check_char_span(text, char_span, claim["span"], claim["quote"], field)
            for alternative in claim.get("acceptedQuotes", []):
                check_span(
                    text,
                    raw,
                    alternative["span"],
                    alternative["quote"],
                    f"{field} alternative",
                )
        for name in entry["expectedNoClaims"]:
            if name not in fields:
                fail(f"{source['id']}: no-claim field {name} does not exist")
        for wrong in entry["wellTypedWrong"]:
            if wrong["field"] not in fields:
                fail(f"{source['id']}: wellTypedWrong field does not exist")
            if "span" in wrong:
                check_span(
                    text,
                    raw,
                    wrong["span"],
                    wrong["quote"],
                    f"{wrong['field']} wrong candidate",
                )


def check_span(
    text: str, raw: bytes, span: dict[str, int], quote: str, field: str
) -> None:
    start, end = span["start"], span["end"]
    if start < 0 or end < start or end >= len(raw):
        fail(f"{field}: span [{start},{end}] is outside the source bytes")
    actual = raw[start : end + 1]
    if actual != quote.encode("utf-8"):
        fail(f"{field}: quote does not equal the inclusive source bytes at the span")
    if start > 0 and (raw[start] & 0xC0) == 0x80:
        fail(f"{field}: span starts inside a UTF-8 sequence")
    if end + 1 < len(raw) and (raw[end + 1] & 0xC0) == 0x80:
        fail(f"{field}: span ends inside a UTF-8 sequence")


def check_char_span(
    text: str,
    char_span: dict[str, int],
    byte_span: dict[str, int],
    quote: str,
    field: str,
) -> None:
    start, end = char_span["start"], char_span["end"]
    if start < 0 or end <= start or end > len(text):
        fail(f"{field}: character span is outside the decoded source")
    if text[start:end] != quote:
        fail(f"{field}: character span does not cover the quote")
    start_byte = len(text[:start].encode("utf-8"))
    end_byte_exclusive = len(text[:end].encode("utf-8"))
    if start_byte != byte_span["start"] or end_byte_exclusive - 1 != byte_span["end"]:
        fail(f"{field}: character-to-byte span conversion mismatch")


def build_requests(sources: dict[str, Any]) -> dict[str, dict[str, bytes]]:
    """Build canonical requests from sources.json only. Labels are not accepted."""
    entities = sources["entities"]
    requests: dict[str, dict[str, bytes]] = {}
    for source in sources["sources"]:
        text = decode_source(source).decode("utf-8")
        clairic = {
            "fields": source["fields"],
            "reference_date": sources["referenceDate"],
            "state": text,
        }
        mneme_input = {
            "schema": "mneme.extractor-input/v1",
            "source_text": text,
            "source_byte_base": 0,
            "entity_handles": [
                {"handle": entity["handle"], "label": entity["label"]}
                for entity in entities
            ],
        }
        requests[source["id"]] = {
            "clairic": canonical_bytes(clairic),
            "mneme-input": canonical_bytes(mneme_input),
        }
    return requests


def request_digests(requests: dict[str, dict[str, bytes]]) -> dict[str, Any]:
    per_source: dict[str, Any] = {}
    bundle_lines: list[bytes] = []
    for source_id in sorted(requests):
        digests = {}
        for flavor in sorted(requests[source_id]):
            data = requests[source_id][flavor]
            digest = sha256_hex(data)
            digests[flavor] = {
                "sha256": "sha256:" + digest,
                "bytes": len(data),
            }
            bundle_lines.append(
                f"{digest}  {flavor}/{source_id}.json\n".encode("ascii")
            )
        per_source[source_id] = digests
    bundle = "sha256:" + sha256_hex(b"".join(bundle_lines))
    return {"perSource": per_source, "requestBundleDigest": bundle}


def mutation_check(
    sources: dict[str, Any], labels: dict[str, Any], expected_bundle: str
) -> str:
    mutated = copy.deepcopy(labels)
    changed = False
    for entry in mutated["sources"]:
        for name, expected in entry["expectedFields"].items():
            value = expected["value"]
            if isinstance(value, bool):
                expected["value"] = not value
                changed = True
                break
            if isinstance(value, (int, float)):
                expected["value"] = value + 1000
                changed = True
                break
            if isinstance(value, str):
                expected["value"] = value + " MUTATED"
                changed = True
                break
        if changed:
            break
    if not changed:
        fail("mutation check could not find a label value to change")
    mutated_digest = sha256_hex(canonical_bytes(mutated))
    original_digest = sha256_hex(canonical_bytes(labels))
    if mutated_digest == original_digest:
        fail("mutation check did not change the labels")
    rebuilt = request_digests(build_requests(sources))["requestBundleDigest"]
    if rebuilt != expected_bundle:
        fail("mutating a held-out label changed the model-visible request bytes")
    return mutated_digest


def check_no_label_leak(requests: dict[str, dict[str, bytes]]) -> None:
    forbidden = [
        b"wellTypedWrong",
        b"expectedFields",
        b"fieldDenominator",
        b"visibleFixtureDigest",
        b"clairicCharacterSpan",
    ]
    for source_id, flavors in requests.items():
        for flavor, data in flavors.items():
            for token in forbidden:
                if token in data:
                    fail(f"{flavor}/{source_id}: request contains label token {token!r}")


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument(
        "--manifest", type=Path, default=HERE / "manifest.json", help="pin file"
    )
    parser.add_argument("--print-requests", action="store_true")
    args = parser.parse_args()

    sources = load_json(FIXTURE / "sources.json")
    mapping = load_json(FIXTURE / "mapping.json")
    labels_path = FIXTURE / "labels.held-out.json"
    labels = load_json(labels_path)

    if sources.get("format") != "mneme.clairic-fixture-sources":
        fail("sources.json format mismatch")
    if labels.get("format") != "mneme.clairic-held-out-labels":
        fail("labels format mismatch")
    if labels.get("fixtureId") != sources.get("fixtureId"):
        fail("labels fixtureId mismatch")
    source_digest = "sha256:" + sha256_hex((FIXTURE / "sources.json").read_bytes())
    if labels["visibleFixtureDigest"] != source_digest:
        fail("labels visibleFixtureDigest is stale")
    mapping_digest = "sha256:" + sha256_hex((FIXTURE / "mapping.json").read_bytes())
    if labels.get("mappingDigest") != mapping_digest:
        fail("labels mappingDigest is stale")

    check_source_digests(sources)
    entities = check_entities(sources)
    check_field_specs(sources)
    check_mapping(sources, mapping, entities)
    check_labels(sources, mapping, labels, entities)

    requests = build_requests(sources)
    check_no_label_leak(requests)
    digests = request_digests(requests)

    labels_digest = "sha256:" + sha256_hex(labels_path.read_bytes())
    mutation_check(sources, labels, digests["requestBundleDigest"])

    summary = {
        "format": "mneme.clairic-fixture-check",
        "version": 1,
        "fixtureId": sources["fixtureId"],
        "visibleDigest": source_digest,
        "mappingDigest": mapping_digest,
        "labelsDigest": labels_digest,
        **digests,
    }

    if args.manifest.exists():
        manifest = load_json(args.manifest)
        fixture = manifest["fixture"]
        expected = {
            "visibleDigest": source_digest,
            "mappingDigest": mapping_digest,
            "labelsDigest": labels_digest,
            "requestBundleDigest": digests["requestBundleDigest"],
        }
        for key, value in expected.items():
            if fixture.get(key) != value:
                fail(f"manifest {key} {fixture.get(key)!r} != {value!r}")
        for source_id, values in digests["perSource"].items():
            for flavor, digest in values.items():
                pinned = fixture["requests"][source_id][flavor]
                if pinned != digest:
                    fail(
                        f"manifest request digest {source_id}/{flavor} is stale"
                    )

    if args.print_requests:
        for source_id in sorted(requests):
            for flavor in sorted(requests[source_id]):
                print(f"--- {flavor}/{source_id}.json")
                print(requests[source_id][flavor].decode("utf-8"))
    print(json.dumps(summary, indent=2, sort_keys=True))
    return 0


if __name__ == "__main__":
    sys.exit(main())
