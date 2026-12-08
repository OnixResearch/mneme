"""Tests for opt-in coding-agent harness hooks (OMP, Claude Code, Codex, Antigravity)
and strict pre-capture secret/credential scrubbing.
"""

from __future__ import annotations

import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import threading
import time
import unittest

REPO_ROOT = Path(__file__).resolve().parents[3]
HOOKS_DIR = REPO_ROOT / "sdks" / "hooks"
SDK_DIR = REPO_ROOT / "sdks" / "python"
for entry in (str(HOOKS_DIR), str(SDK_DIR)):
    if entry not in sys.path:
        sys.path.insert(0, entry)

import mneme_hook  # noqa: E402
from mneme_sdk import REDACTED, ScrubReport, encode_document_string, scrub_payload, scrub_text  # noqa: E402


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


def _build_synthetic_secrets() -> dict[str, str]:
    """Build realistic secret shapes dynamically so repo credential scanners stay clean."""
    pem_open = "-".join(["", "", "", "", "", "BEGIN RSA PRIVATE KEY", "", "", "", "", ""])
    pem_close = "-".join(["", "", "", "", "", "END RSA PRIVATE KEY", "", "", "", "", ""])
    return {
        "github": "ghp_" + ("A1b2C3d4" * 4) + "abcd",
        "slack": "xoxb-" + "1234567890-abcdef123456",
        "aws_id": "AKIA" + "0123456789ABCDEF",
        "aws_secret": "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
        "google": "AIza" + ("SyA1b2C3d4E5f6G7h8I9j0K1l2M3n4O5p6Q"[:35]),
        "api_sk": "sk-proj-" + ("AbCdEfGh12345678" * 2),
        "pem": f"{pem_open}\nMIIEowIBAAKCAQEAtokenbody\n{pem_close}",
        "jwt": "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJ1c2VyMTIzIn0.SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV_adQssw5c",
        "bearer": "Bearer supersecretbearertoken12345",
        "url_creds": "https://deploy:MySuperSecretPass99@internal.example.com/repo",
        "run_secrets": "/run/secrets/mneme_prod_signing_key",
        "env_secret": "ultra_sensitive_runtime_secret_value_98765",
    }


class SecretScrubbingTest(unittest.TestCase):
    def test_scrubs_all_secret_categories_before_capture(self) -> None:
        secrets_map = _build_synthetic_secrets()
        env = {"MY_CUSTOM_API_TOKEN": secrets_map["env_secret"], "SAFE_VAR": "hello"}

        raw_event = {
            "tool": "bash",
            "outcome": "passed",
            "summary": "\n".join(
                [
                    f"gh={secrets_map['github']}",
                    f"slack={secrets_map['slack']}",
                    f"aws={secrets_map['aws_id']} AWS_SECRET_ACCESS_KEY={secrets_map['aws_secret']}",
                    f"google={secrets_map['google']}",
                    f"openai={secrets_map['api_sk']}",
                    secrets_map["pem"],
                    f"jwt={secrets_map['jwt']}",
                    f"Authorization: {secrets_map['bearer']}",
                    f"remote={secrets_map['url_creds']}",
                    f"cat {secrets_map['run_secrets']}",
                    f"leaked_env={secrets_map['env_secret']}",
                ]
            ),
            "authorization": secrets_map["bearer"],
            "api_key": secrets_map["api_sk"],
        }

        report = ScrubReport()
        scrubbed = scrub_payload(raw_event, env=env, report=report)
        serialized = json.dumps(scrubbed)

        for label, secret_val in secrets_map.items():
            # For bearer/url_creds, check the secret portion itself is gone.
            needle = secret_val.split()[-1] if label == "bearer" else (
                "MySuperSecretPass99" if label == "url_creds" else secret_val
            )
            self.assertNotIn(needle, serialized, f"{label} leaked into scrubbed payload")

        self.assertGreaterEqual(report.total, 10)
        self.assertEqual(scrubbed["authorization"], REDACTED)
        self.assertEqual(scrubbed["api_key"], REDACTED)

        # Also verify built Episode & Checkpoint wire documents contain ZERO secret bytes!
        records, cap_report, _ = mneme_hook.build_scrubbed_capture_records(
            event={**raw_event, "checkpoint": True, "goal": f"deploy with {secrets_map['github']}"},
            harness="claude-code",
            scope="project:alpha",
            capture_kind="session-end",
            now_nanos=1_767_225_600_000_000_000,
            env=env,
        )
        self.assertEqual(len(records), 2)
        self.assertGreater(cap_report.total, 0)
        wire = "".join(encode_document_string(rec) for rec in records)
        for label, secret_val in secrets_map.items():
            needle = secret_val.split()[-1] if label == "bearer" else (
                "MySuperSecretPass99" if label == "url_creds" else secret_val
            )
            self.assertNotIn(needle, wire, f"{label} leaked into wire record")

    def test_safe_text_passes_through_unmodified(self) -> None:
        text = "cargo test -p mneme-cli passed: 42 ok, 0 failed"
        self.assertEqual(scrub_text(text, env={}), text)


class HarnessBehaviorTest(unittest.TestCase):
    def test_opt_in_disabled_by_default_across_all_harnesses(self) -> None:
        hook_script = HOOKS_DIR / "mneme_hook.py"
        clean_env = {k: v for k, v in os.environ.items() if not k.startswith("MNEME_")}
        for harness in ("omp", "claude-code", "codex", "antigravity"):
            with self.subTest(harness=harness):
                res = subprocess.run(
                    [sys.executable, str(hook_script), "session-start", "--harness", harness],
                    input="{}",
                    text=True,
                    capture_output=True,
                    env=clean_env,
                    check=False,
                )
                self.assertEqual(res.returncode, 0)
                parsed = json.loads(res.stdout)
                if harness == "claude-code":
                    self.assertEqual(parsed["hookSpecificOutput"]["additionalContext"], "")
                elif harness == "antigravity":
                    self.assertTrue(parsed["continue"])
                    self.assertNotIn("systemMessage", parsed)
                else:
                    self.assertEqual(parsed["status"], "disabled")

    def test_fail_open_and_strict_timeout_when_mnemed_hangs_or_missing(self) -> None:
        hook_script = HOOKS_DIR / "mneme_hook.py"
        with tempfile.TemporaryDirectory(prefix="mneme-hook-stall-") as tmp:
            # 1. Missing socket -> fail-open exit 0 immediately
            missing_sock = Path(tmp) / "missing.sock"
            res = subprocess.run(
                [
                    sys.executable,
                    str(hook_script),
                    "session-start",
                    "--enable",
                    "--harness",
                    "claude-code",
                    "--socket",
                    str(missing_sock),
                    "--timeout-ms",
                    "150",
                ],
                input='{"task":"start"}',
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(res.returncode, 0)
            out = json.loads(res.stdout)
            self.assertEqual(out["hookSpecificOutput"]["additionalContext"], "")

            # 2. Stalling socket -> strict wall-clock timeout and fail-open exit 0
            stall_sock = Path(tmp) / "stall.sock"
            srv = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
            srv.bind(str(stall_sock))
            srv.listen(1)
            stop = threading.Event()

            def stall() -> None:
                try:
                    conn, _ = srv.accept()
                    stop.wait(timeout=5.0)
                    conn.close()
                except OSError:
                    pass

            thread = threading.Thread(target=stall, daemon=True)
            thread.start()
            try:
                start = time.monotonic()
                res = subprocess.run(
                    [
                        sys.executable,
                        str(hook_script),
                        "session-start",
                        "--enable",
                        "--harness",
                        "omp",
                        "--socket",
                        str(stall_sock),
                        "--scope",
                        "project:alpha",
                        "--timeout-ms",
                        "120",
                    ],
                    input='{"task":"start"}',
                    text=True,
                    capture_output=True,
                    check=False,
                )
                elapsed = time.monotonic() - start
                self.assertEqual(res.returncode, 0)
                self.assertLess(elapsed, 1.0)
                parsed = json.loads(res.stdout)
                self.assertEqual(parsed["status"], "fail_open")
            finally:
                stop.set()
                srv.close()

    def test_live_mnemed_session_start_and_scrubbed_capture(self) -> None:
        mneme_bin = _find_bin("mneme")
        mnemed_bin = _find_bin("mnemed")
        if mneme_bin is None or mnemed_bin is None:
            self.skipTest("mneme/mnemed binaries not built")

        hook_script = HOOKS_DIR / "mneme_hook.py"
        secrets_map = _build_synthetic_secrets()

        with tempfile.TemporaryDirectory(prefix="mneme-hook-live-") as tmp:
            tmp_path = Path(tmp)
            ws_dir = tmp_path / "ws"
            subprocess.run([str(mneme_bin), "workspace", "init", str(ws_dir)], check=True, capture_output=True)
            session_path = tmp_path / "session.json"
            session_path.write_text(
                json.dumps(
                    {
                        "principal": "hook-tester",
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
                ],
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
            )
            try:
                assert proc.stdout is not None
                ready = json.loads(proc.stdout.readline())
                self.assertTrue(ready["ready"])

                env = dict(os.environ)
                env["MNEME_HOOK_ENABLED"] = "1"
                env["MY_SECRET_TOKEN"] = secrets_map["env_secret"]

                # 1. session-start injects bounded context packet across all 4 harnesses
                for harness in ("omp", "claude-code", "codex", "antigravity"):
                    res = subprocess.run(
                        [
                            sys.executable,
                            str(hook_script),
                            "session-start",
                            "--harness",
                            harness,
                            "--socket",
                            str(sock_path),
                            "--scope",
                            "project:alpha",
                            "--timeout-ms",
                            "2000",
                        ],
                        input='{"task":"start coding"}',
                        text=True,
                        capture_output=True,
                        env=env,
                        check=False,
                    )
                    self.assertEqual(res.returncode, 0, res.stderr)
                    parsed = json.loads(res.stdout)
                    if harness == "claude-code":
                        self.assertIn("project:alpha", parsed["hookSpecificOutput"]["additionalContext"])
                    elif harness == "antigravity":
                        self.assertIn("project:alpha", parsed["systemMessage"])
                    elif harness == "omp":
                        self.assertIn("project:alpha", parsed["additionalContext"])
                    elif harness == "codex":
                        self.assertIn("project:alpha", parsed["context"])

                # 2. capture-outcome & session-end scrub secrets and persist Episode + Checkpoint
                end_event = {
                    "tool": "cargo test",
                    "outcome": "passed",
                    "summary": f"tests ok; leaked={secrets_map['github']} env={secrets_map['env_secret']}",
                    "goal": "finish wave 4 hooks",
                }
                res = subprocess.run(
                    [
                        sys.executable,
                        str(hook_script),
                        "session-end",
                        "--harness",
                        "codex",
                        "--socket",
                        str(sock_path),
                        "--scope",
                        "project:alpha",
                        "--timeout-ms",
                        "2000",
                    ],
                    input=json.dumps(end_event),
                    text=True,
                    capture_output=True,
                    env=env,
                    check=False,
                )
                self.assertEqual(res.returncode, 0, res.stderr)
                parsed = json.loads(res.stdout)
                self.assertEqual(parsed["status"], "captured")
                self.assertEqual(parsed["records"], 2)
                self.assertGreaterEqual(parsed["redactions"], 2)
            finally:
                proc.terminate()
                proc.wait(timeout=5)
                if proc.stdout is not None:
                    proc.stdout.close()
                if proc.stderr is not None:
                    proc.stderr.close()

    def test_scrubs_non_http_url_creds_and_quoted_spaced_secrets_and_malformed_timeout(self) -> None:
        from mneme_sdk.scrub import scrub_text

        sample = 'conn=postgres://alice:s3cr3tpass@db.internal:5432/app PASSWORD="my spaced secret"'
        scrubbed = scrub_text(sample)
        self.assertNotIn("s3cr3tpass", scrubbed)
        self.assertNotIn("my spaced secret", scrubbed)
        self.assertIn("[REDACTED]", scrubbed)

        hook_script = HOOKS_DIR / "mneme_hook.py"
        env = dict(os.environ)
        env["MNEME_HOOK_ENABLED"] = "1"
        env["MNEME_HOOK_TIMEOUT_MS"] = "not-a-number"
        res = subprocess.run(
            [
                sys.executable,
                str(hook_script),
                "session-start",
                "--harness",
                "omp",
                "--socket",
                "/tmp/mneme-nonexistent-malformed-timeout.sock",
                "--scope",
                "project:alpha",
            ],
            input="{}",
            text=True,
            capture_output=True,
            env=env,
            check=False,
        )
        self.assertEqual(res.returncode, 0, res.stderr)
        self.assertIn(json.loads(res.stdout)["status"], ("skipped", "fail_open"))


if __name__ == "__main__":
    unittest.main()
