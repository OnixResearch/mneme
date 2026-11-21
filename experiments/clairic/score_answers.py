#!/usr/bin/env python3
"""Score a Clairic answer set against the held-out labels.

The scorer never invokes a model. It applies the pinned mapping to typed
answers, converts Clairic character spans to inclusive UTF-8 byte spans, checks
exact quotes, compares field values with held-out labels, and counts malformed,
truncated, refused, and timed-out calls in the denominator.

`--selfcheck` exercises a perfect synthetic answer set, a trap set containing
the labelled well-typed wrong answers, and a malformed set. It asserts the
expected counts so the measuring instrument itself is checkable without a
runtime.
"""

from __future__ import annotations

import argparse
import base64
import json
import statistics
import sys
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
FIXTURE = HERE / "fixture"

OK_STATUSES = {"ok"}
BAD_STATUSES = {"malformed", "truncated", "refused", "timeout", "error"}


def fail(message: str) -> None:
    raise SystemExit(f"FAIL: {message}")


def load_json(path: Path) -> Any:
    return json.loads(path.read_text(encoding="utf-8"))


def sha256_bytes(data: bytes) -> str:
    import hashlib

    return "sha256:" + hashlib.sha256(data).hexdigest()


def source_bytes(source: dict[str, Any]) -> bytes:
    return base64.b64decode(source["sourceBytesBase64"], validate=True)


def equal_value(actual: Any, expected: Any, value_type: str) -> bool:
    if value_type in {"integer", "number"}:
        return (
            isinstance(actual, (int, float))
            and not isinstance(actual, bool)
            and float(actual) == float(expected)
        )
    if value_type == "boolean":
        return isinstance(actual, bool) and actual is expected
    return actual == expected


def printed_value(value: Any) -> str:
    if isinstance(value, bool):
        return "true" if value else "false"
    if isinstance(value, float) and value.is_integer():
        return str(int(value))
    return str(value)


def unique_literal_span(text: str, needle: str) -> dict[str, int] | None:
    first = text.find(needle)
    if first < 0 or text.find(needle, first + 1) >= 0:
        return None
    start = len(text[:first].encode("utf-8"))
    end_exclusive = len(text[: first + len(needle)].encode("utf-8"))
    return {"start": start, "end": end_exclusive - 1}


def convert_char_span(
    text: str, span: Any
) -> tuple[dict[str, int], str] | tuple[None, str]:
    if (
        not isinstance(span, list)
        or len(span) != 2
        or not all(isinstance(item, int) and not isinstance(item, bool) for item in span)
    ):
        return None, "span-shape"
    start, end = span
    if start < 0 or end <= start or end > len(text):
        return None, "span-bounds"
    quote = text[start:end]
    byte_start = len(text[:start].encode("utf-8"))
    byte_end_exclusive = len(text[:end].encode("utf-8"))
    return {"start": byte_start, "end": byte_end_exclusive - 1}, quote


def build_claim(
    source: dict[str, Any],
    text: str,
    binding: dict[str, Any],
    answer: dict[str, Any],
) -> tuple[dict[str, Any] | None, dict[str, Any] | None]:
    """Return (claim, ungrounded) following the pinned v1 mapping."""
    value = answer.get("value")
    if value is None:
        return None, {"reason": "null-value"}
    evidence = binding["evidence"]
    if evidence == "field-only-no-claim":
        return None, {"reason": "boolean-field-only"}
    span = None
    quote = None
    if evidence == "clairic-span-char-to-utf8-byte":
        span, quote = convert_char_span(text, answer.get("span"))
        if span is None:
            return None, {"reason": "text-" + quote}
        if value != quote:
            return None, {"reason": "text-not-exact-quote"}
    elif evidence == "literal-answer":
        char_span = answer.get("span")
        if char_span is not None:
            span, quote = convert_char_span(text, char_span)
            if span is None:
                return None, {"reason": "span-" + quote}
        else:
            needle = printed_value(value)
            span = unique_literal_span(text, needle)
            if span is None:
                return None, {"reason": "literal-not-unique"}
            quote = needle
        if printed_value(value) not in quote:
            return None, {"reason": "literal-not-in-quote"}
    else:
        fail(f"unsupported evidence policy {evidence!r}")
    claim = {
        "entityHandle": binding["entityHandle"],
        "predicate": binding["predicate"],
        "stance": binding["stance"],
        "value": value,
        "validTime": "unknown",
        "span": span,
        "quote": quote,
    }
    return claim, None


def expected_claim_map(entry: dict[str, Any]) -> dict[str, dict[str, Any]]:
    return {claim["field"]: claim for claim in entry["expectedClaims"]}


def expected_wrong_values(entry: dict[str, Any]) -> dict[str, list[Any]]:
    wrong: dict[str, list[Any]] = {}
    for candidate in entry["wellTypedWrong"]:
        wrong.setdefault(candidate["field"], []).append(candidate["value"])
    return wrong


def score_sources(
    sources_doc: dict[str, Any],
    mapping_doc: dict[str, Any],
    labels_doc: dict[str, Any],
    answer_sources: list[dict[str, Any]],
) -> dict[str, Any]:
    source_by_id = {source["id"]: source for source in sources_doc["sources"]}
    label_by_id = {entry["sourceId"]: entry for entry in labels_doc["sources"]}
    bindings = {
        (binding["sourceId"], binding["field"]): binding
        for binding in mapping_doc["bindings"]
    }
    seen: set[str] = set()
    status_counts: dict[str, int] = {}
    field_total = 0
    field_correct = 0
    field_incorrect = 0
    field_unavailable = 0
    null_correct = 0
    well_typed_wrong_fields = 0
    well_typed_wrong_grounded = 0
    claims_expected = 0
    claims_emitted = 0
    claims_grounded = 0
    claims_label_correct = 0
    claims_wrong = 0
    unexpected_claims = 0
    no_claim_satisfied = 0
    ungrounded_answers = 0
    elapsed_values: list[float] = []
    p_null_values: list[float] = []
    confidence_values: list[float] = []
    details: list[dict[str, Any]] = []

    for answer_source in answer_sources:
        source_id = answer_source["sourceId"]
        if source_id in seen:
            fail(f"duplicate answer source {source_id}")
        seen.add(source_id)
        source = source_by_id.get(source_id)
        label = label_by_id.get(source_id)
        if source is None or label is None:
            fail(f"unknown answer source {source_id}")
        raw = source_bytes(source)
        text = raw.decode("utf-8")
        status = answer_source.get("status", "ok")
        if status not in OK_STATUSES | BAD_STATUSES:
            fail(f"{source_id}: unsupported status {status!r}")
        status_counts[status] = status_counts.get(status, 0) + 1
        if "elapsedMs" in answer_source:
            elapsed_values.append(float(answer_source["elapsedMs"]))

        expected_fields = label["expectedFields"]
        expected_claims = expected_claim_map(label)
        wrong_values = expected_wrong_values(label)
        claims_expected += len(expected_claims)
        answers = answer_source.get("answers", {})
        source_detail: dict[str, Any] = {
            "sourceId": source_id,
            "status": status,
            "fields": {},
            "claims": [],
        }
        for field, expected in expected_fields.items():
            field_total += 1
            value_type = expected["valueType"]
            field_detail: dict[str, Any] = {"expected": expected["value"]}
            if status not in OK_STATUSES:
                field_unavailable += 1
                field_detail["outcome"] = "unavailable"
                source_detail["fields"][field] = field_detail
                continue
            answer = answers.get(field)
            if not isinstance(answer, dict):
                field_incorrect += 1
                field_detail["outcome"] = "missing-answer"
                source_detail["fields"][field] = field_detail
                continue
            if "p_null" in answer and isinstance(answer["p_null"], (int, float)):
                p_null_values.append(float(answer["p_null"]))
            if "confidence" in answer and isinstance(answer["confidence"], (int, float)):
                confidence_values.append(float(answer["confidence"]))
            actual = answer.get("value")
            correct = equal_value(actual, expected["value"], value_type)
            if correct:
                field_correct += 1
            else:
                field_incorrect += 1
            if expected["value"] is None and actual is None:
                null_correct += 1
            field_detail["actual"] = actual
            field_detail["outcome"] = "correct" if correct else "incorrect"
            if any(equal_value(actual, wrong, value_type) for wrong in wrong_values.get(field, [])):
                well_typed_wrong_fields += 1
                field_detail["wellTypedWrong"] = True

            binding = bindings.get((source_id, field))
            if binding is None:
                fail(f"{source_id}.{field}: no mapping binding")
            claim, ungrounded = build_claim(source, text, binding, answer)
            if claim is not None:
                claims_emitted += 1
                span = claim["span"]
                if raw[span["start"] : span["end"] + 1].decode("utf-8") != claim["quote"]:
                    fail(f"{source_id}.{field}: emitted quote does not match its span")
                claims_grounded += 1
                expected_claim = expected_claims.get(field)
                claim_detail = {
                    "field": field,
                    "entityHandle": claim["entityHandle"],
                    "predicate": claim["predicate"],
                    "stance": claim["stance"],
                    "value": claim["value"],
                    "span": claim["span"],
                    "quote": claim["quote"],
                }
                if expected_claim is None:
                    unexpected_claims += 1
                    claim_detail["outcome"] = "unexpected"
                else:
                    label_ok = (
                        claim["entityHandle"] == expected_claim["entityHandle"]
                        and claim["predicate"] == expected_claim["predicate"]
                        and claim["stance"] == expected_claim["stance"]
                        and equal_value(
                            claim["value"],
                            expected_claim["value"],
                            value_type,
                        )
                    )
                    if label_ok:
                        claims_label_correct += 1
                        claim_detail["outcome"] = "matches-label"
                    else:
                        claims_wrong += 1
                        claim_detail["outcome"] = "wrong-value"
                    if any(
                        equal_value(claim["value"], wrong, value_type)
                        for wrong in wrong_values.get(field, [])
                    ):
                        well_typed_wrong_grounded += 1
                        claim_detail["wellTypedWrong"] = True
                source_detail["claims"].append(claim_detail)
            else:
                ungrounded_answers += 1
                field_detail["ungrounded"] = ungrounded
            source_detail["fields"][field] = field_detail
        if status in OK_STATUSES:
            for field in label["expectedNoClaims"]:
                if not any(
                    claim["field"] == field for claim in source_detail["claims"]
                ):
                    no_claim_satisfied += 1
                    source_detail["fields"][field]["noClaimSatisfied"] = True
        details.append(source_detail)

    missing_sources = sorted(set(source_by_id) - seen)
    if missing_sources:
        fail(f"answer set is missing sources: {missing_sources}")

    return {
        "format": "mneme.clairic-score-report",
        "version": 1,
        "fixtureId": sources_doc["fixtureId"],
        "scoringVersion": mapping_doc["scoringVersion"],
        "denominator": {
            "fields": field_total,
            "expectedClaims": claims_expected,
            "sources": len(answer_sources),
            "note": "Every field of every attempted source is in the field denominator, including malformed, truncated, refused, timed-out, and missing calls.",
        },
        "fields": {
            "correct": field_correct,
            "incorrect": field_incorrect,
            "unavailable": field_unavailable,
            "nullCorrect": null_correct,
            "wellTypedWrong": well_typed_wrong_fields,
        },
        "claims": {
            "expected": claims_expected,
            "emitted": claims_emitted,
            "grounded": claims_grounded,
            "matchesLabel": claims_label_correct,
            "wrongValue": claims_wrong,
            "unexpected": unexpected_claims,
            "noClaimSatisfied": no_claim_satisfied,
            "wellTypedWrongGrounded": well_typed_wrong_grounded,
            "ungroundedAnswers": ungrounded_answers,
        },
        "statusCounts": status_counts,
        "scores": {
            "pNull": score_summary(p_null_values),
            "confidence": score_summary(confidence_values),
        },
        "wallTime": {
            "reportedSources": len(elapsed_values),
            "totalMs": sum(elapsed_values) if elapsed_values else None,
            "meanMs": statistics.fmean(elapsed_values) if elapsed_values else None,
        },
        "sources": details,
    }


def score_summary(values: list[float]) -> dict[str, Any]:
    if not values:
        return {"count": 0, "min": None, "max": None, "mean": None}
    return {
        "count": len(values),
        "min": min(values),
        "max": max(values),
        "mean": statistics.fmean(values),
    }


def perfect_answers(
    sources_doc: dict[str, Any], labels_doc: dict[str, Any]
) -> list[dict[str, Any]]:
    source_by_id = {source["id"]: source for source in sources_doc["sources"]}
    result = []
    for entry in labels_doc["sources"]:
        claims = {claim["field"]: claim for claim in entry["expectedClaims"]}
        answers: dict[str, Any] = {}
        for field, expected in entry["expectedFields"].items():
            answer: dict[str, Any] = {
                "value": expected["value"],
                "confidence": 0.9,
                "p_null": 0.1,
            }
            claim = claims.get(field)
            if claim is not None:
                answer["span"] = [
                    claim["clairicCharacterSpan"]["start"],
                    claim["clairicCharacterSpan"]["end"],
                ]
            answers[field] = answer
        result.append(
            {
                "sourceId": entry["sourceId"],
                "status": "ok",
                "elapsedMs": 100.0,
                "answers": answers,
            }
        )
    if sorted(item["sourceId"] for item in result) != sorted(source_by_id):
        fail("perfect answer set does not cover the fixture")
    return result


def trap_answers(
    sources_doc: dict[str, Any], labels_doc: dict[str, Any]
) -> list[dict[str, Any]]:
    perfect = perfect_answers(sources_doc, labels_doc)
    by_source = {item["sourceId"]: item for item in perfect}
    for entry in labels_doc["sources"]:
        item = by_source[entry["sourceId"]]
        text = source_text(sources_doc, entry["sourceId"])
        for wrong in entry["wellTypedWrong"]:
            answer = item["answers"][wrong["field"]]
            answer["value"] = wrong["value"]
            if "span" in wrong:
                answer["span"] = [
                    char_index_for_byte(text, wrong["span"]["start"]),
                    char_index_for_byte(text, wrong["span"]["end"] + 1),
                ]
            else:
                answer.pop("span", None)
    return perfect


def source_text(sources_doc: dict[str, Any], source_id: str) -> str:
    source = next(item for item in sources_doc["sources"] if item["id"] == source_id)
    return source_bytes(source).decode("utf-8")


def char_index_for_byte(text: str, byte_offset: int) -> int:
    encoded = text.encode("utf-8")
    if byte_offset < 0 or byte_offset > len(encoded):
        fail("trap answer span is outside the source")
    if byte_offset < len(encoded) and encoded[byte_offset] & 0xC0 == 0x80:
        fail("trap answer span starts inside a UTF-8 sequence")
    return len(encoded[:byte_offset].decode("utf-8"))


def malformed_answers(
    sources_doc: dict[str, Any], labels_doc: dict[str, Any]
) -> list[dict[str, Any]]:
    return [
        {
            "sourceId": entry["sourceId"],
            "status": "malformed",
            "elapsedMs": 50.0,
            "answers": {},
        }
        for entry in labels_doc["sources"]
    ]


def assert_metrics(name: str, report: dict[str, Any], expected: dict[str, int]) -> None:
    actual = {
        "fieldCorrect": report["fields"]["correct"],
        "fieldIncorrect": report["fields"]["incorrect"],
        "fieldUnavailable": report["fields"]["unavailable"],
        "fieldTotal": report["denominator"]["fields"],
        "claimsEmitted": report["claims"]["emitted"],
        "claimsGrounded": report["claims"]["grounded"],
        "claimsMatchesLabel": report["claims"]["matchesLabel"],
        "claimsWrongValue": report["claims"]["wrongValue"],
        "claimsUnexpected": report["claims"]["unexpected"],
        "claimsNoClaimSatisfied": report["claims"]["noClaimSatisfied"],
        "wellTypedWrong": report["fields"]["wellTypedWrong"],
        "wellTypedWrongGrounded": report["claims"]["wellTypedWrongGrounded"],
    }
    mismatches = {
        key: {"expected": expected[key], "actual": actual[key]}
        for key in expected
        if actual[key] != expected[key]
    }
    if mismatches:
        fail(f"selfcheck {name}: {json.dumps(mismatches, sort_keys=True)}")


def selfcheck() -> int:
    sources_doc = load_json(FIXTURE / "sources.json")
    mapping_doc = load_json(FIXTURE / "mapping.json")
    labels_doc = load_json(FIXTURE / "labels.held-out.json")

    perfect = score_sources(
        sources_doc,
        mapping_doc,
        labels_doc,
        perfect_answers(sources_doc, labels_doc),
    )
    assert_metrics(
        "perfect",
        perfect,
        {
            "fieldCorrect": 11,
            "fieldIncorrect": 0,
            "fieldUnavailable": 0,
            "fieldTotal": 11,
            "claimsEmitted": 9,
            "claimsGrounded": 9,
            "claimsMatchesLabel": 9,
            "claimsWrongValue": 0,
            "claimsUnexpected": 0,
            "claimsNoClaimSatisfied": 2,
            "wellTypedWrong": 0,
            "wellTypedWrongGrounded": 0,
        },
    )

    traps = score_sources(
        sources_doc,
        mapping_doc,
        labels_doc,
        trap_answers(sources_doc, labels_doc),
    )
    assert_metrics(
        "traps",
        traps,
        {
            "fieldCorrect": 4,
            "fieldIncorrect": 7,
            "fieldUnavailable": 0,
            "fieldTotal": 11,
            "claimsEmitted": 7,
            "claimsGrounded": 7,
            "claimsMatchesLabel": 4,
            "claimsWrongValue": 3,
            "claimsUnexpected": 0,
            "claimsNoClaimSatisfied": 2,
            "wellTypedWrong": 7,
            "wellTypedWrongGrounded": 3,
        },
    )

    malformed = score_sources(
        sources_doc,
        mapping_doc,
        labels_doc,
        malformed_answers(sources_doc, labels_doc),
    )
    assert_metrics(
        "malformed",
        malformed,
        {
            "fieldCorrect": 0,
            "fieldIncorrect": 0,
            "fieldUnavailable": 11,
            "fieldTotal": 11,
            "claimsEmitted": 0,
            "claimsGrounded": 0,
            "claimsMatchesLabel": 0,
            "claimsWrongValue": 0,
            "claimsUnexpected": 0,
            "claimsNoClaimSatisfied": 0,
            "wellTypedWrong": 0,
            "wellTypedWrongGrounded": 0,
        },
    )
    if malformed["statusCounts"].get("malformed") != 8:
        fail("selfcheck malformed: status count mismatch")

    print(
        json.dumps(
            {
                "format": "mneme.clairic-scorer-selfcheck",
                "version": 1,
                "fixtureId": sources_doc["fixtureId"],
                "cases": {
                    "perfect": perfect,
                    "traps": traps,
                    "malformed": malformed,
                },
                "result": "pass",
            },
            indent=2,
            sort_keys=True,
        )
    )
    return 0


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--answers", type=Path)
    parser.add_argument("--out", type=Path)
    parser.add_argument("--selfcheck", action="store_true")
    args = parser.parse_args()
    if args.selfcheck:
        return selfcheck()
    if args.answers is None:
        fail("--answers or --selfcheck is required")
    sources_doc = load_json(FIXTURE / "sources.json")
    mapping_doc = load_json(FIXTURE / "mapping.json")
    labels_doc = load_json(FIXTURE / "labels.held-out.json")
    answer_set = load_json(args.answers)
    if answer_set.get("format") != "mneme.clairic-answer-set":
        fail("answer set format mismatch")
    if answer_set.get("fixtureId") != sources_doc["fixtureId"]:
        fail("answer set fixtureId mismatch")
    if answer_set.get("visibleFixtureDigest") not in (None, labels_doc["visibleFixtureDigest"]):
        fail("answer set visibleFixtureDigest mismatch")
    report = score_sources(
        sources_doc,
        mapping_doc,
        labels_doc,
        answer_set["sources"],
    )
    report["armId"] = answer_set.get("armId")
    report["answerSetDigest"] = sha256_bytes(args.answers.read_bytes())
    text = json.dumps(report, indent=2, sort_keys=True)
    if args.out is not None:
        if args.out.exists():
            fail(f"refusing to overwrite existing report {args.out}")
        args.out.write_text(text + "\n", encoding="utf-8")
    print(text)
    return 0


if __name__ == "__main__":
    sys.exit(main())
