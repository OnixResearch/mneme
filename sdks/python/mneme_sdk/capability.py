"""Thin typed wrapper for `mneme.sync-capability.v1` attenuated tokens.

Cryptographic verification, delegation attenuation, and revocation CRDT
enforcement remain solely in Rust (`mneme-sync` / `mnemed`). This module loads,
validates envelope structure, and encodes tokens for `X-Mneme-Capability`
(base64url) or Unix socket `capability` frames.
"""

from __future__ import annotations

import base64
from dataclasses import dataclass
import json
from pathlib import Path
from typing import Any

from .preserves import parse_json_unique

CAPABILITY_SCHEMA = "mneme.sync-capability.v1"
MAX_CAPABILITY_BYTES = 64 * 1024


class CapabilityError(ValueError):
    """Raised when a capability token envelope is malformed."""


@dataclass(frozen=True)
class CapabilityToken:
    """Wire representation of a signed `mneme.sync-capability.v1` token."""

    raw: dict[str, Any]

    def __post_init__(self) -> None:
        if not isinstance(self.raw, dict):
            raise CapabilityError("capability token must be a JSON object")
        if self.raw.get("schema") != CAPABILITY_SCHEMA:
            raise CapabilityError(f"unsupported capability schema {self.raw.get('schema')!r}")
        links = self.raw.get("links")
        if not isinstance(links, list) or not links:
            raise CapabilityError("capability token must carry at least one link")
        for link in links:
            if not isinstance(link, dict):
                raise CapabilityError("capability link must be a JSON object")
            for required in (
                "tokenId",
                "vaultId",
                "issuer",
                "subject",
                "scope",
                "authority",
                "issuedAtSecs",
                "expiresAtSecs",
                "remainingDepth",
                "signature",
            ):
                if required not in link:
                    raise CapabilityError(f"capability link missing {required!r}")

    @classmethod
    def from_json(cls, text: str) -> CapabilityToken:
        if len(text.encode("utf-8")) > MAX_CAPABILITY_BYTES:
            raise CapabilityError("capability token exceeds MAX_CAPABILITY_BYTES")
        parsed = parse_json_unique(text)
        return cls(parsed)

    @classmethod
    def from_file(cls, path: str | Path) -> CapabilityToken:
        data = Path(path).read_bytes()
        if len(data) > MAX_CAPABILITY_BYTES:
            raise CapabilityError("capability token file exceeds MAX_CAPABILITY_BYTES")
        return cls.from_json(data.decode("utf-8"))

    @classmethod
    def from_base64url(cls, encoded: str) -> CapabilityToken:
        trimmed = encoded.strip()
        padding = "=" * ((4 - len(trimmed) % 4) % 4)
        raw = base64.urlsafe_b64decode((trimmed + padding).encode("ascii"))
        if len(raw) > MAX_CAPABILITY_BYTES:
            raise CapabilityError("decoded capability token exceeds MAX_CAPABILITY_BYTES")
        return cls.from_json(raw.decode("utf-8"))

    def to_json(self) -> str:
        encoded = json.dumps(self.raw, separators=(",", ":"), ensure_ascii=False)
        if len(encoded.encode("utf-8")) > MAX_CAPABILITY_BYTES:
            raise CapabilityError("encoded capability token exceeds MAX_CAPABILITY_BYTES")
        return encoded

    def to_base64url(self) -> str:
        """Encode canonical JSON as unpadded RFC 4648 base64url for `X-Mneme-Capability`."""
        return base64.urlsafe_b64encode(self.to_json().encode("utf-8")).rstrip(b"=").decode("ascii")

    @property
    def links(self) -> list[dict[str, Any]]:
        return list(self.raw["links"])

    @property
    def root_link(self) -> dict[str, Any]:
        return self.raw["links"][0]

    @property
    def leaf_link(self) -> dict[str, Any]:
        return self.raw["links"][-1]

    @property
    def root_id(self) -> str:
        return str(self.root_link["tokenId"])

    @property
    def leaf_id(self) -> str:
        return str(self.leaf_link["tokenId"])

    @property
    def vault_id(self) -> str:
        return str(self.leaf_link["vaultId"])

    @property
    def subject(self) -> str:
        return str(self.leaf_link["subject"])

    @property
    def authority(self) -> str:
        return str(self.leaf_link["authority"])

    @property
    def scope(self) -> dict[str, Any]:
        return dict(self.leaf_link["scope"])

    @property
    def expires_at_secs(self) -> int:
        return int(self.leaf_link["expiresAtSecs"])
