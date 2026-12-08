"""Unit, contract-vector, and live `mnemed` integration tests for the Python SDK."""

from __future__ import annotations

import json
import os
from pathlib import Path
import secrets
import socket
import subprocess
import sys
import tempfile
import threading
import time
import unittest

REPO_ROOT = Path(__file__).resolve().parents[3]
SDK_DIR = REPO_ROOT / "sdks" / "python"
VECTORS_PATH = REPO_ROOT / "sdks" / "contract-vectors" / "v1" / "vectors.json"
if str(SDK_DIR) not in sys.path:
    sys.path.insert(0, str(SDK_DIR))

from mneme_sdk import (  # noqa: E402
    CapabilityError,
    CapabilityToken,
    DictVal,
    DoubleVal,
    IntVal,
    MnemeApiError,
    MnemeAuthError,
    MnemeClient,
    MnemeTransportError,
    PreservesError,
    StringVal,
    SymbolVal,
    capabilities_command,
    checkpoint_record,
    decode_document,
    decode_document_value,
    encode_document,
    episode_record,
    explain_command,
    forget_command,
    local_ref_value,
    mcp_compile_context_arguments,
    mcp_recall_arguments,
    recall_command,
    record_command,
    resume_command,
    revise_command,
)


def _find_bin(name: str) -> Path | None:
    env_key = f"{name.upper()}_BIN"
    if env_key in os.environ:
        candidate = Path(os.environ[env_key])
        if candidate.is_file():
            return candidate
    env_target = os.environ.get("CARGO_TARGET_DIR")
    if env_target:
        for profile in ("debug", "release"):
            candidate = Path(env_target) / profile / name
            if candidate.is_file():
                return candidate
    candidates: list[Path] = []
    for base in (REPO_ROOT / "target", Path.home() / ".cargo-target"):
        for profile in ("debug", "release"):
            candidate = base / profile / name
            if candidate.is_file():
                candidates.append(candidate)
    if not candidates:
        return None
    return max(candidates, key=lambda p: p.stat().st_mtime)


class ContractVectorsTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.vectors = json.loads(VECTORS_PATH.read_text(encoding="utf-8"))

    def test_preserves_all_tags_round_trip(self) -> None:
        doc = self.vectors["preserves"]["allTags"]
        decoded = decode_document_value(doc)
        reencoded = encode_document(decoded)
        self.assertEqual(reencoded, doc)

        assert isinstance(decoded, DictVal)
        neg_zero = decoded.get_symbol("double-neg-zero")
        self.assertEqual(neg_zero, DoubleVal("8000000000000000"))
        big = decoded.get_symbol("int-big")
        self.assertEqual(big, IntVal(1234567890123456789012345678901234567890))
        self.assertEqual(decoded.get_symbol("string"), StringVal("hello mneme"))
        self.assertEqual(decoded.get_symbol("symbol"), SymbolVal("hello mneme"))
        self.assertNotEqual(decoded.get_symbol("string"), decoded.get_symbol("symbol"))

    def test_preserves_rejects_malformed_vectors(self) -> None:
        for case in self.vectors["preserves"]["invalidDocuments"]:
            with self.subTest(case=case["name"]):
                with self.assertRaises(PreservesError):
                    decode_document(case["text"])

    def test_command_builders_match_rust_canonical_vectors(self) -> None:
        cmds = self.vectors["commands"]
        scope = "project:alpha"
        base = "aa" * 16
        ep_id = "11" * 16
        ep_rev = "12" * 16
        cp_id = "21" * 16
        cp_rev = "22" * 16
        assert_id = "31" * 16
        dec_id = "41" * 16
        dec_rev = "42" * 16
        rev_rev = "43" * 16
        src_id = "51" * 16
        at = "2026-01-01T00:00:00Z"
        fixed_nanos = 1_767_225_600_000_000_000

        self.assertEqual(capabilities_command("vec-cap-1"), cmds["capabilities"])
        self.assertEqual(
            recall_command(
                request_id="vec-recall-1",
                scope=scope,
                query="wave 4 sdks",
                at=at,
                temporal="current",
                modes=["lexical"],
                max_items=8,
                max_context_bytes=4096,
                max_quote_bytes=1024,
                max_time_ms=500,
            ),
            cmds["recall"],
        )
        ep = episode_record(
            record_id=ep_id,
            revision_id=ep_rev,
            scope=scope,
            actor="hook:claude-code",
            episode_type="verification",
            occurred_nanos=fixed_nanos,
            summary="cargo test passed (42/42)",
        )
        ep_ref = local_ref_value(ep_id, "episode")
        cp = checkpoint_record(
            record_id=cp_id,
            revision_id=cp_rev,
            scope=scope,
            goal="ship wave 4 sdks",
            state="completed",
            recorded_nanos=fixed_nanos,
            episodes=[ep_ref],
            verified_outcomes=[ep_ref],
            note="all gates green",
        )
        self.assertEqual(
            record_command(
                request_id="vec-record-1",
                scope=scope,
                base_revision=base,
                idempotency_key="vec-idem-record",
                records=[ep, cp],
            ),
            cmds["record"],
        )
        self.assertEqual(
            explain_command(
                request_id="vec-explain-1",
                scope=scope,
                assertion=assert_id,
                max_nodes=32,
                max_excerpt_bytes=2048,
            ),
            cmds["explain"],
        )
        self.assertEqual(
            revise_command(
                request_id="vec-revise-1",
                scope=scope,
                base_revision=base,
                idempotency_key="vec-idem-revise",
                assertion=assert_id,
                action="dispute",
                rationale="contradicted by benchmark",
                decision=dec_id,
                decision_revision=dec_rev,
                revised_revision=rev_rev,
            ),
            cmds["revise"],
        )
        self.assertEqual(
            resume_command(request_id="vec-resume-1", scope=scope, checkpoint=cp_id),
            cmds["resume"],
        )
        self.assertEqual(
            forget_command(
                request_id="vec-forget-1",
                scope=scope,
                base_revision=base,
                idempotency_key="vec-idem-forget",
                selector_kind="source",
                target=src_id,
            ),
            cmds["forget"],
        )

    def test_mcp_tool_builders_match_vectors(self) -> None:
        tools = self.vectors["mcpTools"]
        self.assertEqual(
            mcp_recall_arguments(
                request_id="vec-mcp-recall-1",
                scope="project:alpha",
                query="wave 4 sdks",
                at="2026-01-01T00:00:00Z",
                temporal="current",
                modes=["lexical"],
                max_items=8,
                max_context_bytes=4096,
                max_quote_bytes=1024,
                max_time_ms=500,
            ),
            tools["mneme_recall"],
        )
        self.assertEqual(
            mcp_compile_context_arguments(
                request_id="vec-mcp-ctx-1",
                scope="project:alpha",
                task="verify wave 4 sdks",
                as_of="2026-01-01T00:00:00Z",
                token_budget=1024,
                max_bytes=4096,
            ),
            tools["mneme_compile_context"],
        )

    def test_capability_token_round_trip_and_rejection(self) -> None:
        sample = {
            "schema": "mneme.sync-capability.v1",
            "links": [
                {
                    "tokenId": "01" * 16,
                    "vaultId": "sdk-vault",
                    "issuer": "a" * 64,
                    "subject": "b" * 64,
                    "scope": {"mode": "scopes", "scopes": ["project:alpha"]},
                    "authority": "read-only",
                    "issuedAtSecs": 1700000000,
                    "expiresAtSecs": 1700003600,
                    "remainingDepth": 1,
                    "signature": "c" * 128,
                }
            ],
        }
        tok = CapabilityToken(sample)
        b64 = tok.to_base64url()
        self.assertEqual(CapabilityToken.from_base64url(b64).raw, sample)
        self.assertEqual(tok.vault_id, "sdk-vault")
        self.assertEqual(tok.authority, "read-only")
        with self.assertRaises(CapabilityError):
            CapabilityToken({"schema": "wrong", "links": []})


class TransportTimeoutTest(unittest.TestCase):
    def test_unix_client_enforces_wall_clock_timeout(self) -> None:
        with tempfile.TemporaryDirectory(prefix="mneme-py-to-") as tmp:
            sock_path = Path(tmp) / "stall.sock"
            srv = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
            srv.bind(str(sock_path))
            srv.listen(1)
            stop = threading.Event()

            def accept_and_stall() -> None:
                try:
                    conn, _ = srv.accept()
                    stop.wait(timeout=5.0)
                    conn.close()
                except OSError:
                    pass

            thread = threading.Thread(target=accept_and_stall, daemon=True)
            thread.start()
            try:
                client = MnemeClient.unix(sock_path, scope="project:alpha", timeout_s=0.12)
                start = time.monotonic()
                with self.assertRaises(MnemeTransportError):
                    client.status()
                elapsed = time.monotonic() - start
                self.assertLess(elapsed, 1.0)
            finally:
                stop.set()
                srv.close()


class LiveMnemedTest(unittest.TestCase):
    def test_end_to_end_unix_and_http_against_live_mnemed(self) -> None:
        mneme_bin = _find_bin("mneme")
        mnemed_bin = _find_bin("mnemed")
        if mneme_bin is None or mnemed_bin is None:
            self.skipTest("mneme/mnemed binaries not built")

        with tempfile.TemporaryDirectory(prefix="mneme-py-live-") as tmp:
            tmp_path = Path(tmp)
            ws_dir = tmp_path / "ws"
            subprocess.run([str(mneme_bin), "workspace", "init", str(ws_dir)], check=True, capture_output=True)

            session_path = tmp_path / "session.json"
            session_path.write_text(
                json.dumps(
                    {
                        "principal": "py-sdk-tester",
                        "workspace_root": str(ws_dir),
                        "scopes": ["project:alpha"],
                    }
                ),
                encoding="utf-8",
            )
            run_dir = tmp_path / "run"
            run_dir.mkdir(mode=0o700)
            sock_path = run_dir / "mnemed.sock"

            proc = subprocess.Popen(
                [
                    str(mnemed_bin),
                    "serve",
                    "--session",
                    str(session_path),
                    "--socket",
                    str(sock_path),
                    "--http",
                    "127.0.0.1:0",
                    "--http-scope",
                    "project:alpha",
                ],
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
            )
            try:
                assert proc.stdout is not None
                ready_line = proc.stdout.readline()
                ready = json.loads(ready_line)
                self.assertTrue(ready["ready"])
                http_url = f"http://{ready['http']}"
                token_file = Path(ready["tokenFile"])

                unix_client = MnemeClient.unix(sock_path, scope="project:alpha", timeout_s=5.0)
                http_client = MnemeClient.http(
                    http_url,
                    token_file=token_file,
                    scope="project:alpha",
                    timeout_s=5.0,
                )

                # Health, status, initialize, tools/list, capabilities
                self.assertEqual(http_client.health()["status"], "ok")
                st = unix_client.status()
                base_rev = st["state"]["revision"]
                self.assertEqual(len(base_rev), 32)
                tools = {t["name"] for t in http_client.list_tools()}
                self.assertIn("mneme_recall", tools)
                self.assertIn("mneme_compile_context", tools)
                self.assertIn("mneme_command", tools)
                cap_res = http_client.capabilities()
                self.assertIsInstance(cap_res, DictVal)

                # Record Episode + Checkpoint via HTTP
                now_nanos = time.time_ns()
                ep_id = secrets.token_hex(16)
                ep_rev = secrets.token_hex(16)
                cp_id = secrets.token_hex(16)
                cp_rev = secrets.token_hex(16)
                ep = episode_record(
                    record_id=ep_id,
                    revision_id=ep_rev,
                    scope="project:alpha",
                    actor="py-sdk-tester",
                    episode_type="outcome",
                    occurred_nanos=now_nanos,
                    summary="python sdk live verification passed",
                )
                ep_ref = local_ref_value(ep_id, "episode")
                cp = checkpoint_record(
                    record_id=cp_id,
                    revision_id=cp_rev,
                    scope="project:alpha",
                    goal="verify python sdk",
                    state="completed",
                    recorded_nanos=now_nanos,
                    workspace_revision=base_rev,
                    episodes=[ep_ref],
                    verified_outcomes=[ep_ref],
                    note="checkpoint recorded via python sdk",
                )
                rec_res = http_client.record(
                    scope="project:alpha",
                    base_revision=base_rev,
                    idempotency_key="py-live-record-1",
                    records=[ep, cp],
                )
                self.assertIsInstance(rec_res, DictVal)

                # Resume checkpoint via Unix socket
                resumed = unix_client.resume(scope="project:alpha", checkpoint=cp_id)
                self.assertIsInstance(resumed, DictVal)

                # Recall & Compile Context via both transports
                recalled = unix_client.recall(
                    query="python sdk live verification",
                    at="2026-12-09T00:00:00Z",
                    scope="project:alpha",
                )
                self.assertIsInstance(recalled, DictVal)

                packet = http_client.compile_context(
                    task="python sdk live verification",
                    scope="project:alpha",
                    as_of="2026-12-09T00:00:00Z",
                    token_budget=1024,
                    max_bytes=4096,
                )
                self.assertEqual(packet["format"], "mneme.context-packet")
                self.assertEqual(packet["scope"], "project:alpha")
                self.assertTrue(packet["boundary"]["data_only"])

                # Cross-scope access is denied
                with self.assertRaises(MnemeAuthError):
                    http_client.compile_context(
                        task="forbidden",
                        scope="project:beta",
                        as_of="2026-12-09T00:00:00Z",
                    )

                # Explain missing assertion returns structured MnemeApiError (not crash)
                with self.assertRaises(MnemeApiError):
                    http_client.explain(scope="project:alpha", assertion="99" * 16)
            finally:
                proc.terminate()
                proc.wait(timeout=5)
                if proc.stdout is not None:
                    proc.stdout.close()
                if proc.stderr is not None:
                    proc.stderr.close()

    def test_live_capability_scoping_and_revocation_from_python_sdk(self) -> None:
        mneme_bin = _find_bin("mneme")
        mnemed_bin = _find_bin("mnemed")
        if mneme_bin is None or mnemed_bin is None:
            self.skipTest("mneme/mnemed binaries not built")

        with tempfile.TemporaryDirectory(prefix="mneme-py-cap-") as tmp:
            tmp_path = Path(tmp)
            ws_dir = tmp_path / "ws"
            subprocess.run([str(mneme_bin), "workspace", "init", str(ws_dir)], check=True, capture_output=True)

            ident = json.loads(
                subprocess.run(
                    [str(mneme_bin), "sync", "identity", str(ws_dir)],
                    check=True,
                    capture_output=True,
                    text=True,
                ).stdout
            )
            root_id = ident["nodeId"]

            lease_path = tmp_path / "lease.json"
            subprocess.run(
                [
                    str(mneme_bin),
                    "sync",
                    "cap",
                    "grant",
                    str(ws_dir),
                    "--peer",
                    root_id,
                    "--scope",
                    "project:alpha",
                    "--authority",
                    "read-only",
                    "--ttl-secs",
                    "900",
                    "--out",
                    str(lease_path),
                ],
                check=True,
                capture_output=True,
                text=True,
            )
            token = CapabilityToken.from_file(lease_path)
            rev_path = ws_dir / "sync" / "revocations.json"
            rev_path.parent.mkdir(parents=True, exist_ok=True)
            rev_path.write_text(
                json.dumps({"schema": "mneme.sync-revocations.v1", "tombstones": []}),
                encoding="utf-8",
            )

            session_path = tmp_path / "session.json"
            session_path.write_text(
                json.dumps(
                    {
                        "principal": "py-cap-tester",
                        "workspace_root": str(ws_dir),
                        "scopes": ["project:alpha", "project:beta"],
                    }
                ),
                encoding="utf-8",
            )
            run_dir = tmp_path / "run"
            run_dir.mkdir(mode=0o700)
            sock_path = run_dir / "mnemed.sock"

            proc = subprocess.Popen(
                [
                    str(mnemed_bin),
                    "serve",
                    "--session",
                    str(session_path),
                    "--socket",
                    str(sock_path),
                    "--http",
                    "127.0.0.1:0",
                    "--http-scope",
                    "project:alpha",
                    "--http-scope",
                    "project:beta",
                    "--capability-root",
                    root_id,
                    "--capability-vault",
                    token.vault_id,
                    "--revocations",
                    str(rev_path),
                    "--require-capability",
                ],
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
            )
            try:
                assert proc.stdout is not None
                ready = json.loads(proc.stdout.readline())
                http_url = f"http://{ready['http']}"
                token_file = Path(ready["tokenFile"])

                # Missing capability -> rejected
                no_cap = MnemeClient.http(http_url, token_file=token_file, scope="project:alpha")
                with self.assertRaises(MnemeAuthError):
                    no_cap.compile_context(task="blocked", scope="project:alpha", as_of="2026-12-09T00:00:00Z")

                # Valid ReadOnly capability -> allowed on project:alpha
                authed = no_cap.with_capability(token)
                pkt = authed.compile_context(task="allowed", scope="project:alpha", as_of="2026-12-09T00:00:00Z")
                self.assertEqual(pkt["scope"], "project:alpha")

                # Over-scoped on project:beta -> rejected
                with self.assertRaises(MnemeAuthError):
                    authed.compile_context(task="overscoped", scope="project:beta", as_of="2026-12-09T00:00:00Z")

                # Tampered capability -> rejected
                tampered_raw = json.loads(token.to_json())
                tampered_raw["links"][0]["expiresAtSecs"] += 60
                tampered = CapabilityToken(tampered_raw)
                with self.assertRaises(MnemeAuthError):
                    no_cap.with_capability(tampered).compile_context(
                        task="tampered", scope="project:alpha", as_of="2026-12-09T00:00:00Z"
                    )

                # Live revocation via `mneme sync cap revoke` -> immediately rejected
                subprocess.run(
                    [
                        str(mneme_bin),
                        "sync",
                        "cap",
                        "revoke",
                        str(ws_dir),
                        "--token-id",
                        token.root_id,
                        "--reason",
                        "test-revoke",
                        "--out",
                        str(rev_path),
                    ],
                    check=True,
                    capture_output=True,
                    text=True,
                )
                with self.assertRaises(MnemeAuthError):
                    authed.compile_context(task="revoked", scope="project:alpha", as_of="2026-12-09T00:00:00Z")
            finally:
                proc.terminate()
                proc.wait(timeout=5)
                if proc.stdout is not None:
                    proc.stdout.close()
                if proc.stderr is not None:
                    proc.stderr.close()

    def test_http_client_refuses_non_loopback_hosts(self) -> None:
        with self.assertRaises(ValueError):
            MnemeClient.http("http://example.com:8080", bearer_token="tok")
        with self.assertRaises(ValueError):
            MnemeClient.http("http://192.168.1.5:8080", bearer_token="tok")
        ok_v4 = MnemeClient.http("http://127.0.0.1:8080", bearer_token="tok")
        self.assertEqual(ok_v4._http_host, "127.0.0.1")
        ok_v6 = MnemeClient.http("http://[::1]:8080", bearer_token="tok")
        self.assertEqual(ok_v6._http_host, "::1")


if __name__ == "__main__":
    unittest.main()
