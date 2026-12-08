"""Strict secret and credential scrubber for Mneme coding-agent harness hooks.

Every piece of text or structured payload captured from a coding-agent session
MUST pass through `scrub_text` / `scrub_payload` BEFORE leaving the hook or
being serialized into an `Episode` / `Checkpoint` record.
"""

from __future__ import annotations

from dataclasses import dataclass, field
import os
import re
from typing import Any, Mapping

REDACTED = "[REDACTED]"
_MIN_ENV_SECRET_LEN = 8

_PEM_BLOCK_RE = re.compile(
    r"-{5}BEGIN(?:\s+[A-Z0-9]+)*\s+PRIVATE\s+KEY-{5}"
    r"[\s\S]*?"
    r"-{5}END(?:\s+[A-Z0-9]+)*\s+PRIVATE\s+KEY-{5}",
    re.MULTILINE,
)
_PEM_HEADER_RE = re.compile(r"-{5}BEGIN(?:\s+[A-Z0-9]+)*\s+PRIVATE\s+KEY-{5}")

_SECRET_PATTERNS: tuple[tuple[str, re.Pattern[str]], ...] = (
    ("pem_private_key_block", _PEM_BLOCK_RE),
    ("pem_private_key_header", _PEM_HEADER_RE),
    ("github_token", re.compile(r"\b(?:gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{22,})\b")),
    ("slack_token", re.compile(r"\bxox[abprs]-[A-Za-z0-9-]{10,}")),
    ("aws_access_key_id", re.compile(r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b")),
    (
        "aws_secret_access_key",
        re.compile(
            r"(?i)(aws_secret_access_key\s*[:=]\s*['\"]?)([A-Za-z0-9/+=]{24,})(['\"]?)"
        ),
    ),
    ("google_api_key", re.compile(r"\bAIza[0-9A-Za-z_-]{35}\b")),
    ("prefixed_api_key", re.compile(r"\b(?:sk-(?:proj-|ant-|live-|test-)?|hf_)[A-Za-z0-9_-]{20,}\b")),
    ("jwt_token", re.compile(r"\beyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\b")),
    ("bearer_header", re.compile(r"(?i)(Authorization\s*:\s*Bearer\s+)([^\s'\",;]+)")),
    ("basic_auth_header", re.compile(r"(?i)(Authorization\s*:\s*Basic\s+)([A-Za-z0-9+/=]{8,})")),
    ("url_credentials", re.compile(r"([A-Za-z][A-Za-z0-9+.-]*://[^/\s:@]+:)([^/\s@]+)(@)")),
    ("run_secrets_path", re.compile(r"(?:/run/secrets(?:/[^\s'\"`,;)]*)?|/etc/secrets(?:/[^\s'\"`,;)]*)?)")),
    (
        "secret_assignment",
        re.compile(
            r"(?i)(\b[A-Z0-9_]*(?:SECRET|TOKEN|API_KEY|ACCESS_KEY|PRIVATE_KEY|PASSWORD|PASSWD|CREDENTIAL|AUTH_KEY)[A-Z0-9_]*\s*[:=]\s*)(?:\"([^\"\r\n]+)\"|'([^'\r\n]+)'|([^\s'\",;}{]+))"
        ),
    ),
)

_SENSITIVE_ENV_KEY_RE = re.compile(
    r"(?i)(?:SECRET|TOKEN|API_KEY|ACCESS_KEY|PRIVATE_KEY|PASSWORD|PASSWD|CREDENTIAL|AUTH|BEARER|COOKIE|SESSION_KEY|AWS_SECRET|GITHUB_TOKEN|OPENAI_API_KEY|ANTHROPIC_API_KEY|HF_TOKEN)"
)

_SENSITIVE_KEY_NAME_RE = re.compile(
    r"(?i)^(?:authorization|x-api-key|x-mneme-capability|api[_-]?key|access[_-]?token|refresh[_-]?token|secret|password|passwd|private[_-]?key|token|credential|cookie)$"
)


@dataclass
class ScrubReport:
    """Counts of redacted matches by rule category (never stores raw secret values)."""

    redactions: dict[str, int] = field(default_factory=dict)

    def record(self, category: str, count: int = 1) -> None:
        if count > 0:
            self.redactions[category] = self.redactions.get(category, 0) + count

    @property
    def total(self) -> int:
        return sum(self.redactions.values())


def collect_sensitive_env_values(
    environ: Mapping[str, str] | None = None,
) -> tuple[str, ...]:
    """Collect active sensitive environment variable values to scrub from captures."""
    source = os.environ if environ is None else environ
    values: set[str] = set()
    for key, val in source.items():
        if _SENSITIVE_ENV_KEY_RE.search(key):
            cleaned = val.strip()
            if len(cleaned) >= _MIN_ENV_SECRET_LEN:
                values.add(cleaned)
    # Longest first so substrings do not leave fragments.
    return tuple(sorted(values, key=len, reverse=True))


def scrub_text(
    text: str,
    *,
    env: Mapping[str, str] | None = None,
    extra_secrets: tuple[str, ...] = (),
    report: ScrubReport | None = None,
) -> str:
    """Scrub credentials, keys, `/run/secrets` references, and sensitive env values."""
    if not text:
        return text
    out = text

    for category, pattern in _SECRET_PATTERNS:
        if category == "aws_secret_access_key":
            out, count = pattern.subn(rf"\1{REDACTED}\3", out)
        elif category == "secret_assignment":
            def _replace_secret(match: re.Match[str]) -> str:
                prefix = match.group(1)
                if match.group(2) is not None:
                    return f'{prefix}"{REDACTED}"'
                if match.group(3) is not None:
                    return f"{prefix}'{REDACTED}'"
                return f"{prefix}{REDACTED}"

            out, count = pattern.subn(_replace_secret, out)
        elif category in ("bearer_header", "basic_auth_header"):
            out, count = pattern.subn(rf"\1{REDACTED}", out)
        elif category == "url_credentials":
            out, count = pattern.subn(rf"\1{REDACTED}\3", out)
        else:
            out, count = pattern.subn(REDACTED, out)
        if report is not None and count:
            report.record(category, count)

    env_secrets = collect_sensitive_env_values(env)
    for secret in (*env_secrets, *extra_secrets):
        if len(secret) >= _MIN_ENV_SECRET_LEN and secret in out:
            count = out.count(secret)
            out = out.replace(secret, REDACTED)
            if report is not None:
                report.record("env_secret", count)

    return out


def scrub_payload(
    value: Any,
    *,
    env: Mapping[str, str] | None = None,
    extra_secrets: tuple[str, ...] = (),
    report: ScrubReport | None = None,
) -> Any:
    """Recursively scrub strings and sensitive-named fields in a JSON-like payload."""
    if isinstance(value, str):
        return scrub_text(value, env=env, extra_secrets=extra_secrets, report=report)
    if isinstance(value, list):
        return [
            scrub_payload(item, env=env, extra_secrets=extra_secrets, report=report)
            for item in value
        ]
    if isinstance(value, tuple):
        return tuple(
            scrub_payload(item, env=env, extra_secrets=extra_secrets, report=report)
            for item in value
        )
    if isinstance(value, dict):
        cleaned: dict[str, Any] = {}
        for key, item in value.items():
            key_str = str(key)
            if _SENSITIVE_KEY_NAME_RE.match(key_str) and item not in (None, "", False):
                cleaned[key_str] = REDACTED
                if report is not None:
                    report.record("sensitive_field", 1)
            else:
                cleaned[key_str] = scrub_payload(
                    item, env=env, extra_secrets=extra_secrets, report=report
                )
        return cleaned
    return value
