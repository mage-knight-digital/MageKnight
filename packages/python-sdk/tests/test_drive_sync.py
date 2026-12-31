"""Stdlib-only unit & integration tests for packages/python-sdk/scripts/drive_sync.py.

Uses an in-process `http.server.ThreadingHTTPServer` enforcing real Google Drive API v3
contracts (including rejecting `parents` on `PATCH`, `308` resumable offset queries,
`429 Retry-After`, `503` chunk retries, `401 -> exit 42`, and `size == 0` checksum rules).
"""

from __future__ import annotations

import concurrent.futures
import contextlib
import hashlib
import http.server
import importlib.util
import io
import json
import os
import re
import stat
import subprocess
import tempfile
import threading
import time
import unittest
import urllib.parse
from pathlib import Path
from types import ModuleType
from typing import Any


def _load_drive_sync_module() -> ModuleType:
    script_path = Path(__file__).resolve().parent.parent / "scripts" / "drive_sync.py"
    spec = importlib.util.spec_from_file_location("drive_sync", script_path)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    # Register in sys.modules before exec_module so @dataclass works cleanly on Python 3.13+.
    import sys

    sys.modules["drive_sync"] = module
    spec.loader.exec_module(module)
    return module


drive_sync = _load_drive_sync_module()

VALID_TOKEN = "mk_ephemeral_test_token_xyz987"


class _MockDriveState:
    def __init__(self, expected_token: str = VALID_TOKEN) -> None:
        self.lock = threading.Lock()
        self.expected_token = expected_token
        self.next_id = 1
        self.clock_seq = 1
        self.items: dict[str, dict[str, Any]] = {
            "root": {
                "id": "root",
                "name": "root",
                "mimeType": drive_sync.FOLDER_MIME,
                "parents": [],
                "modifiedTime": "2026-01-01T00:00:00Z",
            }
        }
        self.blobs: dict[str, bytes] = {}
        self.sessions: dict[str, dict[str, Any]] = {}
        self.upload_order: list[str] = []
        self.patch_requests: list[dict[str, Any]] = []
        self.folder_create_calls: list[tuple[str, str]] = []
        self.inject_429_list_once = False
        self.inject_403_ratelimit_list_once = False
        self.inject_403_forbidden_list = False
        self.list_call_count = 0
        self.inject_503_chunk_once = False
        self.always_503_chunk = False
        self.always_308_no_range = False
        self.chunk_put_count = 0
        self.tokeninfo_response: tuple[int, dict[str, Any]] = (
            200,
            {"scope": drive_sync.DRIVE_FILE_SCOPE_URI, "expires_in": "3500"},
        )
        self.omit_sha_for_empty = True
        self.corrupt_download_filename: str | None = None
        self.corrupt_upload_sha_filename: str | None = None
        self.force_500_echo_token = False

    def alloc_id(self) -> str:
        fid = f"id_{self.next_id}"
        self.next_id += 1
        return fid

    def next_mtime(self) -> str:
        sec = self.clock_seq
        self.clock_seq += 1
        mins, rem = divmod(sec, 60)
        return f"2026-12-31T00:{mins:02d}:{rem:02d}Z"

    def seed_folder(self, parent_id: str, name: str) -> str:
        with self.lock:
            for item in self.items.values():
                if (
                    item.get("mimeType") == drive_sync.FOLDER_MIME
                    and item["name"] == name
                    and parent_id in item.get("parents", [])
                ):
                    return str(item["id"])
            fid = self.alloc_id()
            self.items[fid] = {
                "id": fid,
                "name": name,
                "mimeType": drive_sync.FOLDER_MIME,
                "parents": [parent_id],
                "modifiedTime": self.next_mtime(),
            }
            return fid

    def seed_file(
        self,
        parent_id: str,
        name: str,
        content: bytes,
        *,
        modified_time: str | None = None,
    ) -> str:
        with self.lock:
            fid = self.alloc_id()
            item: dict[str, Any] = {
                "id": fid,
                "name": name,
                "mimeType": "application/octet-stream",
                "parents": [parent_id],
                "size": str(len(content)),
                "modifiedTime": modified_time or self.next_mtime(),
            }
            if len(content) > 0 or not self.omit_sha_for_empty:
                item["sha256Checksum"] = hashlib.sha256(content).hexdigest()
            self.items[fid] = item
            self.blobs[fid] = content
            return fid


class _MockDriveServer:
    """Context manager hosting a real local `ThreadingHTTPServer` mocking Drive API v3."""

    def __init__(self, state: _MockDriveState | None = None) -> None:
        self.state = state if state is not None else _MockDriveState()
        self._server: http.server.ThreadingHTTPServer | None = None
        self._thread: threading.Thread | None = None
        self.base_url = ""

    @property
    def api_base(self) -> str:
        return f"{self.base_url}/drive/v3"

    @property
    def upload_base(self) -> str:
        return f"{self.base_url}/upload/drive/v3"

    def __enter__(self) -> _MockDriveServer:
        state = self.state
        server_ref = self

        class _Handler(http.server.BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def log_message(self, _fmt: str, *_args: Any) -> None:
                return

            def _send_bytes(
                self,
                code: int,
                body: bytes,
                headers: dict[str, str] | None = None,
            ) -> None:
                self.send_response(code)
                hdrs = {"Content-Length": str(len(body)), "Connection": "close"}
                if headers:
                    hdrs.update(headers)
                for k, v in hdrs.items():
                    self.send_header(k, v)
                self.end_headers()
                if body:
                    self.wfile.write(body)

            def _send_json(
                self,
                code: int,
                obj: dict[str, Any],
                headers: dict[str, str] | None = None,
            ) -> None:
                h = {"Content-Type": "application/json"}
                if headers:
                    h.update(headers)
                self._send_bytes(code, json.dumps(obj).encode("utf-8"), h)

            def _read_body(self) -> bytes:
                raw_len = self.headers.get("Content-Length")
                if not raw_len:
                    return b""
                return self.rfile.read(int(raw_len))

            def _check_auth(self) -> bool:
                auth = self.headers.get("Authorization", "")
                if auth != f"Bearer {state.expected_token}":
                    self._send_json(401, {"error": {"code": 401, "message": "Invalid Credentials"}})
                    return False
                if state.force_500_echo_token:
                    self._send_json(
                        500,
                        {"error": f"internal error with token {state.expected_token}"},
                    )
                    return False
                return True

            def _store_uploaded(
                self,
                existing_id: str | None,
                meta: dict[str, Any],
                payload: bytes,
            ) -> dict[str, Any]:
                digest = hashlib.sha256(payload).hexdigest()
                with state.lock:
                    if existing_id is not None and existing_id in state.items:
                        fid = existing_id
                        item = dict(state.items[fid])
                        if "name" in meta:
                            item["name"] = meta["name"]
                    else:
                        fid = state.alloc_id()
                        item = {
                            "id": fid,
                            "name": meta["name"],
                            "mimeType": meta.get("mimeType", "application/octet-stream"),
                            "parents": list(meta.get("parents", ["root"])),
                        }
                    item["size"] = str(len(payload))
                    if len(payload) == 0 and state.omit_sha_for_empty:
                        item.pop("sha256Checksum", None)
                    elif item["name"] == state.corrupt_upload_sha_filename:
                        item["sha256Checksum"] = "0" * 64
                    else:
                        item["sha256Checksum"] = digest
                    item["modifiedTime"] = state.next_mtime()
                    state.items[fid] = item
                    state.blobs[fid] = payload
                    state.upload_order.append(str(item["name"]))
                    return dict(item)

            def _handle_upload(self, existing_id: str | None) -> None:
                parsed = urllib.parse.urlparse(self.path)
                qs = urllib.parse.parse_qs(parsed.query)
                up_type = qs.get("uploadType", [""])[0]
                raw = self._read_body()
                is_patch = existing_id is not None

                if up_type == "multipart":
                    ctype = self.headers.get("Content-Type", "")
                    bm = re.search(r"boundary=([^\s;]+)", ctype)
                    if bm is None:
                        self._send_json(400, {"error": "missing multipart boundary"})
                        return
                    bnd = f"--{bm.group(1)}".encode("utf-8")
                    parts = raw.split(bnd)
                    meta_part = parts[1].split(b"\r\n\r\n", 1)[1].rstrip(b"\r\n")
                    file_part = parts[2].split(b"\r\n\r\n", 1)[1][:-2]
                    meta = json.loads(meta_part.decode("utf-8"))
                    if is_patch:
                        with state.lock:
                            state.patch_requests.append({"type": "multipart", "id": existing_id, "meta": meta})
                        if "parents" in meta:
                            self._send_json(
                                400,
                                {"error": "The 'parents' field is not directly writable in PATCH"},
                            )
                            return
                    item = self._store_uploaded(existing_id, meta, file_part)
                    self._send_json(200, item)
                    return

                if up_type == "resumable":
                    meta = json.loads(raw.decode("utf-8"))
                    if is_patch:
                        with state.lock:
                            state.patch_requests.append({"type": "resumable", "id": existing_id, "meta": meta})
                        if "parents" in meta:
                            self._send_json(
                                400,
                                {"error": "The 'parents' field is not directly writable in PATCH"},
                            )
                            return
                    total = int(self.headers.get("X-Upload-Content-Length", "0"))
                    with state.lock:
                        sid = f"sess_{state.alloc_id()}"
                        state.sessions[sid] = {
                            "existing_id": existing_id,
                            "meta": meta,
                            "total": total,
                            "buf": bytearray(),
                        }
                    loc = f"{server_ref.base_url}/upload/session/{sid}"
                    self._send_json(200, {}, {"Location": loc})
                    return

                self._send_json(400, {"error": f"unsupported uploadType {up_type}"})

            def do_GET(self) -> None:
                if not self._check_auth():
                    return
                parsed = urllib.parse.urlparse(self.path)
                qs = urllib.parse.parse_qs(parsed.query)
                if parsed.path == "/drive/v3/files":
                    with state.lock:
                        state.list_call_count += 1
                        if state.inject_429_list_once:
                            state.inject_429_list_once = False
                            self._send_json(429, {"error": "rateLimitExceeded"}, {"Retry-After": "0.01"})
                            return
                        if state.inject_403_ratelimit_list_once:
                            state.inject_403_ratelimit_list_once = False
                            self._send_json(
                                403,
                                {
                                    "error": {
                                        "code": 403,
                                        "errors": [{"reason": "userRateLimitExceeded"}],
                                        "message": "User rate limit exceeded.",
                                    }
                                },
                            )
                            return
                        if state.inject_403_forbidden_list:
                            self._send_json(
                                403,
                                {
                                    "error": {
                                        "code": 403,
                                        "errors": [{"reason": "insufficientPermissions"}],
                                        "message": "Insufficient Permission",
                                    }
                                },
                            )
                            return
                        q = qs.get("q", [""])[0]
                        parent_m = re.search(r"'([^']+)' in parents", q)
                        name_m = re.search(r"name = '((?:\\.|[^'\\])*)'", q)
                        mime_m = re.search(r"mimeType = '([^']+)'", q)
                        target_name = (
                            name_m.group(1).replace("\\'", "'").replace("\\\\", "\\")
                            if name_m
                            else None
                        )
                        matched = []
                        for item in state.items.values():
                            if item["id"] == "root":
                                continue
                            if parent_m and parent_m.group(1) not in item.get("parents", []):
                                continue
                            if target_name is not None and item["name"] != target_name:
                                continue
                            if mime_m and item["mimeType"] != mime_m.group(1):
                                continue
                            matched.append(dict(item))
                    self._send_json(200, {"files": matched})
                    return

                m = re.match(r"^/drive/v3/files/([^/]+)$", parsed.path)
                if m:
                    fid = urllib.parse.unquote(m.group(1))
                    with state.lock:
                        item = state.items.get(fid)
                        blob = state.blobs.get(fid)
                    if item is None:
                        self._send_json(404, {"error": "not found"})
                        return
                    if qs.get("alt", [""])[0] == "media":
                        body = blob or b""
                        if item["name"] == state.corrupt_download_filename and body:
                            body = bytes([body[0] ^ 0xFF]) + body[1:]
                        self._send_bytes(200, body, {"Content-Type": "application/octet-stream"})
                        return
                    self._send_json(200, dict(item))
                    return
                self._send_json(404, {"error": "unknown route"})

            def do_POST(self) -> None:
                parsed = urllib.parse.urlparse(self.path)
                if parsed.path == "/oauth2/v3/tokeninfo":
                    self._read_body()
                    code, payload = state.tokeninfo_response
                    self._send_json(code, payload)
                    return
                if not self._check_auth():
                    return
                if parsed.path == "/drive/v3/files":
                    meta = json.loads((self._read_body() or b"{}").decode("utf-8"))
                    with state.lock:
                        fid = state.alloc_id()
                        parent_id = str((meta.get("parents") or ["root"])[0])
                        item = {
                            "id": fid,
                            "name": meta["name"],
                            "mimeType": meta["mimeType"],
                            "parents": [parent_id],
                            "modifiedTime": state.next_mtime(),
                        }
                        state.items[fid] = item
                        state.folder_create_calls.append((parent_id, str(meta["name"])))
                    self._send_json(200, dict(item))
                    return
                if parsed.path == "/upload/drive/v3/files":
                    self._handle_upload(None)
                    return
                self._send_json(404, {"error": "unknown route"})

            def do_PATCH(self) -> None:
                if not self._check_auth():
                    return
                parsed = urllib.parse.urlparse(self.path)
                m = re.match(r"^/upload/drive/v3/files/([^/]+)$", parsed.path)
                if m:
                    self._handle_upload(urllib.parse.unquote(m.group(1)))
                    return
                self._send_json(404, {"error": "unknown route"})

            def do_PUT(self) -> None:
                if not self._check_auth():
                    return
                parsed = urllib.parse.urlparse(self.path)
                m = re.match(r"^/upload/session/([^/]+)$", parsed.path)
                if not m:
                    self._send_json(404, {"error": "unknown session"})
                    return
                sid = m.group(1)
                chunk = self._read_body()
                cr = self.headers.get("Content-Range", "")
                with state.lock:
                    sess = state.sessions.get(sid)
                if sess is None:
                    self._send_json(404, {"error": "expired session"})
                    return
                if cr.startswith("bytes */"):
                    with state.lock:
                        cur_len = len(sess["buf"])
                    hdrs = {"Range": f"bytes=0-{cur_len - 1}"} if cur_len > 0 else {}
                    self._send_bytes(308, b"", hdrs)
                    return
                rm = re.match(r"^bytes (\d+)-(\d+)/(\d+)$", cr)
                if rm is None:
                    self._send_json(400, {"error": f"malformed Content-Range: {cr}"})
                    return
                start, end, total = int(rm.group(1)), int(rm.group(2)), int(rm.group(3))
                if end - start + 1 != len(chunk) or end >= total or total != sess["total"]:
                    self._send_json(400, {"error": f"invalid Content-Range {cr} for len={len(chunk)}"})
                    return
                with state.lock:
                    state.chunk_put_count += 1
                    if state.always_308_no_range:
                        self._send_bytes(308, b"", {})
                        return
                    if state.always_503_chunk:
                        self._send_json(503, {"error": "backendError"})
                        return
                    if start > 0 and state.inject_503_chunk_once:
                        state.inject_503_chunk_once = False
                        self._send_json(503, {"error": "backendError"})
                        return
                    if start == len(sess["buf"]):
                        sess["buf"].extend(chunk)
                    cur_len = len(sess["buf"])
                if cur_len < total:
                    self._send_bytes(308, b"", {"Range": f"bytes=0-{cur_len - 1}"})
                    return
                item = self._store_uploaded(sess["existing_id"], sess["meta"], bytes(sess["buf"]))
                self._send_json(200, item)

        self._server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), _Handler)
        port = self._server.server_address[1]
        self.base_url = f"http://127.0.0.1:{port}"
        self._thread = threading.Thread(
            target=self._server.serve_forever,
            kwargs={"poll_interval": 0.05},
            daemon=True,
        )
        self._thread.start()
        return self

    def __exit__(self, *_exc: Any) -> None:
        if self._server is not None:
            self._server.shutdown()
            self._server.server_close()
        if self._thread is not None:
            self._thread.join(timeout=5.0)


def _make_client(srv: _MockDriveServer, **kwargs: Any) -> Any:
    defaults: dict[str, Any] = {
        "api_base": srv.api_base,
        "upload_base": srv.upload_base,
        "backoff_scale": 0.0,
    }
    defaults.update(kwargs)
    return drive_sync.DriveV3Client(VALID_TOKEN, **defaults)


class TestValidationAndTokenHygiene(unittest.TestCase):
    def test_artifact_subpath_prefix_and_fuse_validation(self) -> None:
        self.assertEqual(drive_sync.validate_artifact_path("runs/c2a-v1"), "runs/c2a-v1")
        self.assertEqual(
            drive_sync.validate_artifact_path("evaluations/mk-solo-skill-v1/eval-001"),
            "evaluations/mk-solo-skill-v1/eval-001",
        )
        self.assertEqual(drive_sync.validate_artifact_path("single"), "single")

        for bad in ("", "/runs/a", "runs//a", "runs/a/", "../x", "runs/./x", "a/b/c/d", "runs\\a"):
            with self.assertRaises(ValueError, msg=f"expected rejection for {bad!r}"):
                drive_sync.validate_artifact_path(bad)

        self.assertEqual(drive_sync.validate_subpath("checkpoints/policy_final.pt"), "checkpoints/policy_final.pt")
        for bad_sub in ("", "/etc/passwd", "a/../b", "a//b", "a\\b"):
            with self.assertRaises(ValueError, msg=f"expected rejection for {bad_sub!r}"):
                drive_sync.validate_subpath(bad_sub)

        with self.assertRaises(RuntimeError):
            drive_sync.guard_fuse_path(Path("/content/drive/MyDrive/mage-knight-rl"), allow_fuse=False)
        drive_sync.guard_fuse_path(Path("/content/drive/MyDrive/mage-knight-rl"), allow_fuse=True)
        drive_sync.guard_fuse_path(Path("/content/mk_runs/c2a"), allow_fuse=False)

    def test_vm_pull_refuses_fuse_and_scrubs_token_file(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            tok_path = Path(tmpdir) / "tok.json"
            drive_sync.write_ephemeral_token_file(
                tok_path,
                {"access_token": VALID_TOKEN, "token_type": "Bearer", "expiry": "2099-01-01T00:00:00Z"},
            )
            stderr = io.StringIO()
            with contextlib.redirect_stderr(stderr):
                rc = drive_sync.main([
                    "vm-pull",
                    "--artifact", "runs/test",
                    "--dest", "/content/drive/MyDrive/runs/test",
                    "--token-file", str(tok_path),
                ])
            self.assertEqual(rc, 2)
            self.assertFalse(tok_path.exists(), "VM token file must be scrubbed even on FUSE refusal")
            self.assertIn("FUSE", stderr.getvalue())

    def test_extract_local_ephemeral_token_uses_config_dump_and_handles_percent_and_errors(self) -> None:
        dump_payload = {
            "gdrive": {
                "type": "drive",
                "scope": "drive.file",
                "client_secret": "secret%with%percent",
                "token": json.dumps({
                    "access_token": "tok_from_dump_100%safe",
                    "token_type": "Bearer",
                    "refresh_token": "NEVER_EXTRACT_THIS",
                    "expiry": "2099-01-01T00:00:00Z",
                }),
            }
        }

        def fake_runner(cmd: list[str], **_kw: Any) -> subprocess.CompletedProcess[str]:
            if cmd[1] == "about":
                return subprocess.CompletedProcess(cmd, 0, "", "")
            if cmd[1:3] == ["config", "dump"]:
                return subprocess.CompletedProcess(cmd, 0, json.dumps(dump_payload), "")
            raise AssertionError(f"unexpected cmd: {cmd}")

        tok, scope = drive_sync.extract_local_ephemeral_token(
            "gdrive",
            runner=fake_runner,
            which=lambda name: "/opt/homebrew/bin/rclone" if name == "rclone" else None,
        )
        self.assertEqual(scope, "drive.file")
        self.assertEqual(set(tok.keys()), {"access_token", "token_type", "expiry"})
        self.assertEqual(tok["access_token"], "tok_from_dump_100%safe")
        self.assertNotIn("refresh_token", tok)
        self.assertNotIn("client_secret", tok)

        # Fallback to `rclone config file` + ConfigParser(interpolation=None) when dump fails.
        with tempfile.TemporaryDirectory() as tmpdir:
            cfg = Path(tmpdir) / "rclone.conf"
            cfg.write_text(
                "[gdrive]\n"
                "type = drive\n"
                "scope = drive.file\n"
                "client_secret = abc%100%xyz\n"
                'token = {"access_token":"tok_fallback_%1","refresh_token":"NO","token_type":"Bearer","expiry":"2099-01-01T00:00:00Z"}\n',
                encoding="utf-8",
            )

            def fallback_runner(cmd: list[str], **_kw: Any) -> subprocess.CompletedProcess[str]:
                if cmd[1] == "about":
                    return subprocess.CompletedProcess(cmd, 0, "", "")
                if cmd[1:3] == ["config", "dump"]:
                    return subprocess.CompletedProcess(cmd, 1, "", "unsupported")
                if cmd[1:3] == ["config", "file"]:
                    return subprocess.CompletedProcess(cmd, 0, f"Configuration file is stored at:\n{cfg}\n", "")
                raise AssertionError(f"unexpected cmd: {cmd}")

            tok2, _ = drive_sync.extract_local_ephemeral_token(
                "gdrive",
                runner=fallback_runner,
                which=lambda _: "/usr/local/bin/rclone",
            )
            self.assertEqual(tok2["access_token"], "tok_fallback_%1")
            self.assertEqual(set(tok2.keys()), {"access_token", "token_type", "expiry"})

        # Expired / invalid_grant must surface exact reconnect remediation.
        def expired_runner(cmd: list[str], **_kw: Any) -> subprocess.CompletedProcess[str]:
            return subprocess.CompletedProcess(cmd, 1, "", "oauth2: cannot fetch token: invalid_grant")

        with self.assertRaises(RuntimeError) as ctx:
            drive_sync.extract_local_ephemeral_token(
                "gdrive",
                runner=expired_runner,
                which=lambda _: "/usr/local/bin/rclone",
            )
        self.assertIn("rclone config reconnect gdrive:", str(ctx.exception))

    def test_write_0600_load_scrub_and_zero_residue_audit(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            tok_path = Path(tmpdir) / "ephemeral.json"
            with self.assertRaises(ValueError):
                drive_sync.write_ephemeral_token_file(
                    tok_path,
                    {"access_token": "abc", "refresh_token": "forbidden"},
                )

            drive_sync.write_ephemeral_token_file(
                tok_path,
                {"access_token": VALID_TOKEN, "token_type": "Bearer", "expiry": "2099-01-01T00:00:00Z"},
            )
            mode = stat.S_IMODE(tok_path.stat().st_mode)
            self.assertEqual(mode, 0o600)

            loaded = drive_sync.load_ephemeral_token(tok_path)
            self.assertFalse(tok_path.exists(), "token file must be immediately scrubbed and unlinked")
            self.assertEqual(loaded["access_token"], VALID_TOKEN)
            self.assertEqual(set(loaded.keys()), {"access_token", "token_type", "expiry"})

            # Audit detects residual files and env vars.
            stray = Path(tmpdir) / "stray_tok.json"
            stray.write_text("{}", encoding="utf-8")
            old_env = os.environ.get("RCLONE_CONFIG_PASS")
            os.environ["RCLONE_CONFIG_PASS"] = "secret"
            try:
                files_found, env_found = drive_sync.audit_zero_credential_residue([stray])
                self.assertIn(str(stray), files_found)
                self.assertIn("RCLONE_CONFIG_PASS", env_found)
            finally:
                if old_env is None:
                    os.environ.pop("RCLONE_CONFIG_PASS", None)
                else:
                    os.environ["RCLONE_CONFIG_PASS"] = old_env
            stray.unlink()
            files_after, env_after = drive_sync.audit_zero_credential_residue([stray])
            self.assertNotIn(str(stray), files_after)
            self.assertNotIn("RCLONE_CONFIG_PASS", env_after)


class TestDriveV3PushPullVerify(unittest.TestCase):
    def test_push_multipart_resumable_exclusions_retries_and_commit_marker_last(self) -> None:
        state = _MockDriveState()
        state.inject_429_list_once = True
        state.inject_503_chunk_once = True

        with _MockDriveServer(state) as srv, tempfile.TemporaryDirectory() as tmpdir:
            src = Path(tmpdir) / "run_c2a"
            (src / "checkpoints").mkdir(parents=True)
            (src / "tensorboard").mkdir(parents=True)

            (src / "run_config.json").write_text('{"run": "c2a"}\n', encoding="utf-8")
            (src / "checkpoints" / "policy_ep_000100.pt").write_bytes(os.urandom(140_000))
            (src / "tensorboard" / "events.out.tfevents.1").write_bytes(b"tb-event-bytes")

            # Temp/internal files that MUST be excluded from upload.
            (src / "checkpoints" / ".policy_ep_000200.pt.abcd.tmp").write_bytes(b"partial")
            (src / "checkpoints" / "policy_ep_000300.pt.tmp").write_bytes(b"partial")
            (src / "scratch.tmp").write_bytes(b"temp")
            (src / drive_sync.MANIFEST_FILENAME).write_text("stale local manifest", encoding="utf-8")

            client = _make_client(srv, multipart_max_bytes=32_768, resumable_chunk_bytes=32_768)
            try:
                with contextlib.redirect_stdout(io.StringIO()):
                    res1 = drive_sync.sync_push(
                        client,
                        remote_prefix="mage-knight-rl",
                        artifact="runs/c2a",
                        src_dir=src,
                        transfers=4,
                    )
                self.assertTrue(res1["verified"])
                self.assertEqual(res1["uploaded_files"], 3)
                self.assertEqual(res1["skipped_files"], 0)
                self.assertEqual(res1["manifest_entries"], 3)
                self.assertFalse(state.inject_429_list_once, "429 Retry-After retry must be exercised")
                self.assertFalse(state.inject_503_chunk_once, "503 resumable 308 recovery must be exercised")
                self.assertEqual(
                    state.upload_order[-1],
                    drive_sync.MANIFEST_FILENAME,
                    f"manifest must be uploaded LAST, order={state.upload_order}",
                )
                uploaded_names = {r["rel_path"] for r in res1["files"]}
                self.assertEqual(
                    uploaded_names,
                    {"run_config.json", "checkpoints/policy_ep_000100.pt", "tensorboard/events.out.tfevents.1"},
                )

                # Identical re-push skips 100% of payload files.
                with contextlib.redirect_stdout(io.StringIO()):
                    res2 = drive_sync.sync_push(
                        client,
                        remote_prefix="mage-knight-rl",
                        artifact="runs/c2a",
                        src_dir=src,
                        transfers=4,
                    )
                self.assertEqual(res2["uploaded_files"], 0)
                self.assertEqual(res2["skipped_files"], 3)

                # Strict verify passes both remotely and against local_dir.
                ver = drive_sync.sync_verify(
                    client,
                    remote_prefix="mage-knight-rl",
                    artifact="runs/c2a",
                    local_dir=src,
                )
                self.assertTrue(ver["verified"])
                self.assertEqual(ver["verified_files"], 3)
                self.assertEqual(ver["local_checked"], 3)
            finally:
                client.close()

    def test_in_place_patch_omits_parents_and_duplicate_sibling_selects_newest(self) -> None:
        state = _MockDriveState()
        with _MockDriveServer(state) as srv, tempfile.TemporaryDirectory() as tmpdir:
            src = Path(tmpdir) / "run_patch"
            src.mkdir()
            (src / "small.txt").write_bytes(b"v1-small")
            (src / "large.bin").write_bytes(b"A" * 80_000)

            client = _make_client(srv, multipart_max_bytes=16_384, resumable_chunk_bytes=16_384)
            try:
                with contextlib.redirect_stdout(io.StringIO()):
                    drive_sync.sync_push(
                        client, remote_prefix="mage-knight-rl", artifact="runs/patch", src_dir=src, transfers=2,
                    )

                # Inject an older duplicate sibling for small.txt directly on server.
                art_item = client.resolve_path_item(["mage-knight-rl", "runs", "patch"])
                assert art_item is not None
                art_id = art_item["id"]
                newest_before = client.find_child(art_id, "small.txt")
                assert newest_before is not None
                older_id = state.seed_file(
                    art_id, "small.txt", b"older-dup", modified_time="2020-01-01T00:00:00Z",
                )
                self.assertNotEqual(older_id, newest_before["id"])

                # Modify both small (multipart PATCH) and large (resumable PATCH).
                (src / "small.txt").write_bytes(b"v2-small-updated")
                (src / "large.bin").write_bytes(b"B" * 90_000)

                stderr = io.StringIO()
                with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(stderr):
                    res = drive_sync.sync_push(
                        client, remote_prefix="mage-knight-rl", artifact="runs/patch", src_dir=src, transfers=2,
                    )
                self.assertEqual(res["uploaded_files"], 2)
                self.assertIn("duplicate remote siblings", stderr.getvalue())
                # Server strictly rejected PATCH with "parents" — also explicitly assert recorded PATCHes.
                self.assertGreaterEqual(len(state.patch_requests), 2)
                patch_types = {p["type"] for p in state.patch_requests}
                self.assertEqual(patch_types, {"multipart", "resumable"})
                for p in state.patch_requests:
                    self.assertNotIn("parents", p["meta"])
                # Verify newest sibling was updated (not older_id).
                small_rec = next(r for r in res["files"] if r["rel_path"] == "small.txt")
                self.assertEqual(small_rec["id"], newest_before["id"])
            finally:
                client.close()

    def test_mutable_snapshots_trim_partial_ndjson_and_clean_up_tmp_snapshot(self) -> None:
        state = _MockDriveState()
        with _MockDriveServer(state) as srv, tempfile.TemporaryDirectory() as tmpdir:
            td = Path(tmpdir)
            src = td / "run_mut"
            snap_dir = td / "snaps"
            src.mkdir()

            # Small (in-memory) NDJSON with partial trailing line.
            small_complete = '{"ep":1}\n{"ep":2}\n'
            (src / "small.ndjson").write_text(small_complete + '{"ep":3, "partial', encoding="utf-8")

            # Large (> mem_max_bytes) NDJSON with partial trailing line.
            large_lines = "".join(f'{{"ep":{i},"pad":"{"x" * 120}"}}\n' for i in range(60))
            (src / "training_log.ndjson").write_text(
                large_lines + '{"ep":999,"truncated":tru', encoding="utf-8",
            )

            client = _make_client(srv, multipart_max_bytes=2048, resumable_chunk_bytes=2048)
            try:
                with contextlib.redirect_stdout(io.StringIO()):
                    res = drive_sync.sync_push(
                        client,
                        remote_prefix="mage-knight-rl",
                        artifact="runs/mut",
                        src_dir=src,
                        transfers=2,
                        snapshot_mem_max_bytes=2048,
                        snapshot_temp_dir=snap_dir,
                    )
                self.assertEqual(res["uploaded_files"], 2)
                # Temporary >mem_max snapshot must be deleted in finally.
                remaining_snaps = list(snap_dir.glob("*")) if snap_dir.exists() else []
                self.assertEqual(remaining_snaps, [])

                # Pull back and assert both NDJSON files contain ONLY valid complete lines.
                dst = td / "pulled"
                with contextlib.redirect_stdout(io.StringIO()):
                    drive_sync.sync_pull(
                        client, remote_prefix="mage-knight-rl", artifact="runs/mut", dest=dst,
                    )
                self.assertEqual((dst / "small.ndjson").read_text(encoding="utf-8"), small_complete)
                self.assertEqual((dst / "training_log.ndjson").read_text(encoding="utf-8"), large_lines)
            finally:
                client.close()

    def test_skip_mutable_preserves_verified_remote_hashes_in_manifest(self) -> None:
        state = _MockDriveState()
        with _MockDriveServer(state) as srv, tempfile.TemporaryDirectory() as tmpdir:
            src = Path(tmpdir) / "run_skip_mut"
            (src / "checkpoints").mkdir(parents=True)
            (src / "tensorboard").mkdir(parents=True)
            (src / "checkpoints" / "policy_ep_000100.pt").write_bytes(b"ckpt100")
            (src / "training_log.ndjson").write_text('{"ep":1}\n', encoding="utf-8")
            (src / "tensorboard" / "events.out.tfevents.1").write_bytes(b"tb1")
            (src / "run_config.json").write_text('{"v":1}\n', encoding="utf-8")

            client = _make_client(srv)
            try:
                with contextlib.redirect_stdout(io.StringIO()):
                    drive_sync.sync_push(
                        client, remote_prefix="mage-knight-rl", artifact="runs/skip", src_dir=src,
                    )

                # Now mutate logs and add a new checkpoint, then push with --skip-mutable.
                (src / "training_log.ndjson").write_text('{"ep":1}\n{"ep":2}\n', encoding="utf-8")
                (src / "tensorboard" / "events.out.tfevents.1").write_bytes(b"tb1-updated")
                (src / "checkpoints" / "policy_ep_000200.pt").write_bytes(b"ckpt200")

                with contextlib.redirect_stdout(io.StringIO()):
                    res = drive_sync.sync_push(
                        client,
                        remote_prefix="mage-knight-rl",
                        artifact="runs/skip",
                        src_dir=src,
                        skip_mutable=True,
                    )
                self.assertEqual(res["uploaded_files"], 1)
                self.assertEqual(res["skipped_files"], 1)
                # All 5 files (3 earlier mutable + 2 checkpoints) preserved in remote manifest!
                self.assertEqual(res["manifest_entries"], 5)

                # Strict remote verify succeeds because manifest kept earlier verified mutable hashes.
                ver = drive_sync.sync_verify(client, remote_prefix="mage-knight-rl", artifact="runs/skip")
                self.assertTrue(ver["verified"])
                self.assertEqual(ver["verified_files"], 5)
            finally:
                client.close()

    def test_zero_byte_file_without_remote_sha256_roundtrip(self) -> None:
        state = _MockDriveState()
        state.omit_sha_for_empty = True
        with _MockDriveServer(state) as srv, tempfile.TemporaryDirectory() as tmpdir:
            td = Path(tmpdir)
            src = td / "run_empty"
            (src / "tensorboard").mkdir(parents=True)
            (src / "tensorboard" / "events.out.tfevents.0").write_bytes(b"")
            (src / "run_config.json").write_text("{}\n", encoding="utf-8")

            client = _make_client(srv)
            try:
                with contextlib.redirect_stdout(io.StringIO()):
                    r1 = drive_sync.sync_push(
                        client, remote_prefix="mage-knight-rl", artifact="runs/empty", src_dir=src,
                    )
                self.assertEqual(r1["uploaded_files"], 2)
                # Second push skips the 0-byte file cleanly.
                with contextlib.redirect_stdout(io.StringIO()):
                    r2 = drive_sync.sync_push(
                        client, remote_prefix="mage-knight-rl", artifact="runs/empty", src_dir=src,
                    )
                self.assertEqual(r2["uploaded_files"], 0)
                self.assertEqual(r2["skipped_files"], 2)

                dst = td / "pulled"
                with contextlib.redirect_stdout(io.StringIO()):
                    p = drive_sync.sync_pull(
                        client, remote_prefix="mage-knight-rl", artifact="runs/empty", dest=dst,
                    )
                self.assertEqual(p["downloaded_files"], 2)
                self.assertEqual((dst / "tensorboard" / "events.out.tfevents.0").read_bytes(), b"")

                v = drive_sync.sync_verify(
                    client, remote_prefix="mage-knight-rl", artifact="runs/empty", local_dir=dst,
                )
                self.assertTrue(v["verified"])
            finally:
                client.close()

    def test_concurrent_ensure_folder_path_creates_each_folder_once(self) -> None:
        state = _MockDriveState()
        with _MockDriveServer(state) as srv:
            client = _make_client(srv)
            try:
                parts = ["mage-knight-rl", "runs", "concurrent-run", "checkpoints"]
                with concurrent.futures.ThreadPoolExecutor(max_workers=8) as pool:
                    futs = [pool.submit(client.ensure_folder_path, parts) for _ in range(16)]
                    ids = {f.result() for f in futs}
                self.assertEqual(len(ids), 1)
                self.assertEqual(len(state.folder_create_calls), len(parts))
            finally:
                client.close()

    def test_subpath_single_file_pull_and_expected_sha256(self) -> None:
        state = _MockDriveState()
        with _MockDriveServer(state) as srv, tempfile.TemporaryDirectory() as tmpdir:
            td = Path(tmpdir)
            src = td / "stage_c2a"
            (src / "checkpoints").mkdir(parents=True)
            weights_bytes = b"stage-c2a-final-weights-blob"
            weights_sha = hashlib.sha256(weights_bytes).hexdigest()
            (src / "checkpoints" / "policy_final.pt").write_bytes(weights_bytes)

            client = _make_client(srv)
            try:
                with contextlib.redirect_stdout(io.StringIO()):
                    drive_sync.sync_push(
                        client, remote_prefix="mage-knight-rl", artifact="runs/c2a", src_dir=src,
                    )

                # Pull single file to explicit file destination with matching expected_sha256.
                dest_file = td / "init" / "init_weights.pt"
                with contextlib.redirect_stdout(io.StringIO()):
                    res = drive_sync.sync_pull(
                        client,
                        remote_prefix="mage-knight-rl",
                        artifact="runs/c2a",
                        dest=dest_file,
                        subpath="checkpoints/policy_final.pt",
                        expected_sha256=weights_sha,
                    )
                self.assertEqual(res["total_files"], 1)
                self.assertEqual(dest_file.read_bytes(), weights_bytes)
                self.assertFalse((dest_file.parent / drive_sync.MANIFEST_FILENAME).exists())

                # Wrong expected_sha256 must fail closed.
                with self.assertRaises(RuntimeError) as ctx:
                    drive_sync.sync_pull(
                        client,
                        remote_prefix="mage-knight-rl",
                        artifact="runs/c2a",
                        dest=td / "bad.pt",
                        subpath="checkpoints/policy_final.pt",
                        expected_sha256="f" * 64,
                    )
                self.assertIn("SHA-256 mismatch", str(ctx.exception))
            finally:
                client.close()

    def test_decoupled_pull_recovers_ahead_of_manifest_while_strict_verify_fails(self) -> None:
        state = _MockDriveState()
        with _MockDriveServer(state) as srv, tempfile.TemporaryDirectory() as tmpdir:
            td = Path(tmpdir)
            src = td / "run_preempt"
            (src / "checkpoints").mkdir(parents=True)
            (src / "checkpoints" / "policy_ep_000100.pt").write_bytes(b"ckpt-100")
            (src / "training_log.ndjson").write_text('{"ep":1}\n', encoding="utf-8")

            client = _make_client(srv)
            try:
                with contextlib.redirect_stdout(io.StringIO()):
                    drive_sync.sync_push(
                        client, remote_prefix="mage-knight-rl", artifact="runs/preempt", src_dir=src,
                    )

                # Simulate preemption mid-push: newer checkpoint + updated mutable NDJSON exist
                # on Drive, while .sync_manifest.sha256.json still reflects the earlier push.
                art_item = client.resolve_path_item(["mage-knight-rl", "runs", "preempt"])
                ckpt_item = client.resolve_path_item(["mage-knight-rl", "runs", "preempt", "checkpoints"])
                assert art_item is not None and ckpt_item is not None
                state.seed_file(ckpt_item["id"], "policy_ep_000250.pt", b"ckpt-250-unmanifested")
                log_item = client.find_child(art_item["id"], "training_log.ndjson")
                assert log_item is not None
                with state.lock:
                    new_log = b'{"ep":1}\n{"ep":2}\n'
                    state.blobs[log_item["id"]] = new_log
                    state.items[log_item["id"]]["size"] = str(len(new_log))
                    state.items[log_item["id"]]["sha256Checksum"] = hashlib.sha256(new_log).hexdigest()

                # Decoupled pull MUST succeed with warnings, download the newer checkpoint & log,
                # and never write .sync_manifest.sha256.json locally.
                dst = td / "recovered"
                stderr = io.StringIO()
                with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(stderr):
                    pull_res = drive_sync.sync_pull(
                        client, remote_prefix="mage-knight-rl", artifact="runs/preempt", dest=dst,
                    )
                self.assertEqual(pull_res["downloaded_files"], 3)
                self.assertEqual(len(pull_res["warnings"]), 2)
                self.assertEqual((dst / "checkpoints" / "policy_ep_000250.pt").read_bytes(), b"ckpt-250-unmanifested")
                self.assertEqual((dst / "training_log.ndjson").read_bytes(), b'{"ep":1}\n{"ep":2}\n')
                self.assertFalse((dst / drive_sync.MANIFEST_FILENAME).exists())

                # --strict-manifest and verify MUST fail closed.
                with self.assertRaises(RuntimeError):
                    drive_sync.sync_pull(
                        client,
                        remote_prefix="mage-knight-rl",
                        artifact="runs/preempt",
                        dest=td / "strict_dst",
                        strict_manifest=True,
                    )
                with self.assertRaises(RuntimeError):
                    drive_sync.sync_verify(client, remote_prefix="mage-knight-rl", artifact="runs/preempt")

                # Missing manifest-listed file MUST fail closed even on decoupled pull.
                ep100 = client.find_child(ckpt_item["id"], "policy_ep_000100.pt")
                assert ep100 is not None
                with state.lock:
                    del state.items[ep100["id"]]
                with self.assertRaises(RuntimeError) as miss_ctx:
                    drive_sync.sync_pull(
                        client, remote_prefix="mage-knight-rl", artifact="runs/preempt", dest=td / "miss",
                    )
                self.assertIn("missing", str(miss_ctx.exception).lower())
            finally:
                client.close()

    def test_download_checksum_mismatch_fails_closed(self) -> None:
        state = _MockDriveState()
        with _MockDriveServer(state) as srv, tempfile.TemporaryDirectory() as tmpdir:
            td = Path(tmpdir)
            src = td / "src"
            src.mkdir()
            (src / "weights.pt").write_bytes(b"real-bytes")
            client = _make_client(srv)
            try:
                with contextlib.redirect_stdout(io.StringIO()):
                    drive_sync.sync_push(
                        client, remote_prefix="mage-knight-rl", artifact="runs/corrupt", src_dir=src,
                    )
                state.corrupt_download_filename = "weights.pt"
                dst = td / "dst"
                with self.assertRaises(RuntimeError) as ctx:
                    drive_sync.sync_pull(
                        client, remote_prefix="mage-knight-rl", artifact="runs/corrupt", dest=dst,
                    )
                self.assertIn("SHA-256 mismatch", str(ctx.exception))
                self.assertFalse((dst / "weights.pt").exists())
                self.assertEqual(list(dst.glob("*.tmp")), [])
            finally:
                client.close()

    def test_pull_rejects_malicious_remote_path_traversal_filename(self) -> None:
        state = _MockDriveState()
        root_id = state.seed_folder("root", "mage-knight-rl")
        runs_id = state.seed_folder(root_id, "runs")
        evil_id = state.seed_folder(runs_id, "evil")
        state.seed_file(evil_id, "../escape.txt", b"pwned")

        with _MockDriveServer(state) as srv, tempfile.TemporaryDirectory() as tmpdir:
            td = Path(tmpdir)
            dst = td / "nested" / "dst"
            client = _make_client(srv)
            try:
                with self.assertRaises(RuntimeError) as ctx:
                    drive_sync.sync_pull(
                        client,
                        remote_prefix="mage-knight-rl",
                        artifact="runs/evil",
                        dest=dst,
                    )
                self.assertIn("unsafe remote drive filename", str(ctx.exception).lower())
                self.assertFalse((td / "nested" / "escape.txt").exists())
            finally:
                client.close()

    def test_non_strict_pull_recovers_replaced_immutable_file_while_strict_fails(self) -> None:
        state = _MockDriveState()
        with _MockDriveServer(state) as srv, tempfile.TemporaryDirectory() as tmpdir:
            td = Path(tmpdir)
            src = td / "run_imm"
            (src / "checkpoints").mkdir(parents=True)
            (src / "checkpoints" / "policy_final.pt").write_bytes(b"v1-final-weights")

            client = _make_client(srv)
            try:
                with contextlib.redirect_stdout(io.StringIO()):
                    drive_sync.sync_push(
                        client, remote_prefix="mage-knight-rl", artifact="runs/imm", src_dir=src,
                    )

                # Simulate interrupted push that replaced immutable policy_final.pt before manifest update.
                ckpt_item = client.resolve_path_item(["mage-knight-rl", "runs", "imm", "checkpoints"])
                assert ckpt_item is not None
                final_item = client.find_child(ckpt_item["id"], "policy_final.pt")
                assert final_item is not None
                with state.lock:
                    v2 = b"v2-final-weights-updated"
                    state.blobs[final_item["id"]] = v2
                    state.items[final_item["id"]]["size"] = str(len(v2))
                    state.items[final_item["id"]]["sha256Checksum"] = hashlib.sha256(v2).hexdigest()

                dst = td / "recovered_imm"
                stderr = io.StringIO()
                with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(stderr):
                    pull_res = drive_sync.sync_pull(
                        client, remote_prefix="mage-knight-rl", artifact="runs/imm", dest=dst,
                    )
                self.assertEqual(pull_res["downloaded_files"], 1)
                self.assertEqual(len(pull_res["warnings"]), 1)
                self.assertEqual((dst / "checkpoints" / "policy_final.pt").read_bytes(), v2)

                with self.assertRaises(RuntimeError):
                    drive_sync.sync_pull(
                        client,
                        remote_prefix="mage-knight-rl",
                        artifact="runs/imm",
                        dest=td / "strict_imm",
                        strict_manifest=True,
                    )
                with self.assertRaises(RuntimeError):
                    drive_sync.sync_verify(client, remote_prefix="mage-knight-rl", artifact="runs/imm")
            finally:
                client.close()

    def test_http_403_rate_limit_retries_while_403_permission_fails_fast(self) -> None:
        state = _MockDriveState()
        state.inject_403_ratelimit_list_once = True
        with _MockDriveServer(state) as srv:
            client = _make_client(srv, max_retries=3)
            try:
                children = client.list_children("root")
                self.assertEqual(children, [])
                self.assertFalse(state.inject_403_ratelimit_list_once)
                self.assertEqual(state.list_call_count, 2)

                state.list_call_count = 0
                state.inject_403_forbidden_list = True
                with self.assertRaises(RuntimeError) as ctx:
                    client.list_children("root")
                self.assertIn("HTTP 403", str(ctx.exception))
                self.assertEqual(state.list_call_count, 1, "permission 403 must not retry")
            finally:
                client.close()

    def test_resumable_upload_bounds_no_progress_retries(self) -> None:
        state = _MockDriveState()
        state.always_503_chunk = True
        with _MockDriveServer(state) as srv, tempfile.TemporaryDirectory() as tmpdir:
            src = Path(tmpdir) / "stall"
            src.mkdir()
            (src / "big.bin").write_bytes(b"Z" * 80_000)

            client = _make_client(srv, max_retries=3, multipart_max_bytes=16_384, resumable_chunk_bytes=16_384)
            try:
                with self.assertRaises(RuntimeError) as ctx:
                    drive_sync.sync_push(
                        client, remote_prefix="mage-knight-rl", artifact="runs/stall", src_dir=src, transfers=1,
                    )
                self.assertIn("no progress", str(ctx.exception).lower())
                self.assertEqual(state.chunk_put_count, 3)
            finally:
                client.close()

    def test_scope_missing_defaults_empty_and_vm_scope_guard_fails_closed(self) -> None:
        dump_no_scope = {
            "gdrive": {
                "type": "drive",
                "token": json.dumps({
                    "access_token": "tok_no_scope",
                    "token_type": "Bearer",
                    "expiry": "2099-01-01T00:00:00Z",
                }),
            }
        }

        def runner_no_scope(cmd: list[str], **_kw: Any) -> subprocess.CompletedProcess[str]:
            if cmd[1] == "about":
                return subprocess.CompletedProcess(cmd, 0, "", "")
            return subprocess.CompletedProcess(cmd, 0, json.dumps(dump_no_scope), "")

        _tok, scope = drive_sync.extract_local_ephemeral_token(
            "gdrive", runner=runner_no_scope, which=lambda _: "/usr/bin/rclone",
        )
        self.assertEqual(scope, "")
        for bad_scope in ("", "drive", "drive.readonly"):
            with self.assertRaises(RuntimeError):
                drive_sync.assert_vm_drive_scope(bad_scope, remote="gdrive")
        drive_sync.assert_vm_drive_scope("drive.file", remote="gdrive")

    def test_verify_ephemeral_token_grant_checks_remote_scope_and_ttl(self) -> None:
        import datetime as _dt

        state = _MockDriveState()
        with _MockDriveServer(state) as srv:
            tokeninfo_url = f"{srv.base_url}/oauth2/v3/tokeninfo"
            good_exp = (
                _dt.datetime.now(_dt.timezone.utc) + _dt.timedelta(minutes=45)
            ).strftime("%Y-%m-%dT%H:%M:%SZ")
            good_tok = {"access_token": VALID_TOKEN, "token_type": "Bearer", "expiry": good_exp}
            drive_sync.verify_ephemeral_token_grant(good_tok, verify_remote=True, tokeninfo_url=tokeninfo_url)

            # Broad granted scope from tokeninfo MUST fail closed even if rclone config said drive.file.
            state.tokeninfo_response = (
                200,
                {"scope": "https://www.googleapis.com/auth/drive", "expires_in": "3500"},
            )
            with self.assertRaises(RuntimeError) as ctx_broad:
                drive_sync.verify_ephemeral_token_grant(good_tok, verify_remote=True, tokeninfo_url=tokeninfo_url)
            self.assertIn("granted scopes", str(ctx_broad.exception))

            # Expired local timestamp fails before remote call.
            expired_tok = {
                "access_token": VALID_TOKEN,
                "token_type": "Bearer",
                "expiry": "2020-01-01T00:00:00Z",
            }
            with self.assertRaises(RuntimeError) as ctx_exp:
                drive_sync.verify_ephemeral_token_grant(expired_tok, verify_remote=False)
            self.assertIn("expired", str(ctx_exp.exception).lower())

            # Excessively long TTL fails closed.
            long_exp = (
                _dt.datetime.now(_dt.timezone.utc) + _dt.timedelta(hours=5)
            ).strftime("%Y-%m-%dT%H:%M:%SZ")
            with self.assertRaises(RuntimeError) as ctx_ttl:
                drive_sync.verify_ephemeral_token_grant(
                    {"access_token": VALID_TOKEN, "expiry": long_exp},
                    verify_remote=False,
                )
            self.assertIn("TTL", str(ctx_ttl.exception))

    def test_single_file_strict_manifest_and_directory_expected_sha256_rejection(self) -> None:
        state = _MockDriveState()
        with _MockDriveServer(state) as srv, tempfile.TemporaryDirectory() as tmpdir:
            td = Path(tmpdir)
            src = td / "src"
            (src / "checkpoints").mkdir(parents=True)
            (src / "checkpoints" / "policy_final.pt").write_bytes(b"v1")

            client = _make_client(srv)
            try:
                with contextlib.redirect_stdout(io.StringIO()):
                    drive_sync.sync_push(
                        client, remote_prefix="mage-knight-rl", artifact="runs/strict-sub", src_dir=src,
                    )

                # Expected-sha256 on directory subpath MUST fail with ValueError.
                with self.assertRaises(ValueError):
                    drive_sync.sync_pull(
                        client,
                        remote_prefix="mage-knight-rl",
                        artifact="runs/strict-sub",
                        dest=td / "dir_out",
                        subpath="checkpoints",
                        expected_sha256="a" * 64,
                    )

                # Unlisted single file fails under --strict-manifest.
                ckpt_item = client.resolve_path_item(["mage-knight-rl", "runs", "strict-sub", "checkpoints"])
                assert ckpt_item is not None
                state.seed_file(ckpt_item["id"], "unlisted.pt", b"secret")
                with self.assertRaises(RuntimeError) as ctx_unlisted:
                    drive_sync.sync_pull(
                        client,
                        remote_prefix="mage-knight-rl",
                        artifact="runs/strict-sub",
                        dest=td / "unlisted.pt",
                        subpath="checkpoints/unlisted.pt",
                        strict_manifest=True,
                    )
                self.assertIn("not listed", str(ctx_unlisted.exception))
            finally:
                client.close()

    def test_308_without_range_does_not_advance_and_symlinks_and_vm_token_stdin(self) -> None:
        from unittest.mock import patch

        state = _MockDriveState()
        state.always_308_no_range = True
        with _MockDriveServer(state) as srv, tempfile.TemporaryDirectory() as tmpdir:
            td = Path(tmpdir)
            src = td / "no_range"
            src.mkdir()
            (src / "big.bin").write_bytes(b"X" * 80_000)

            client = _make_client(srv, max_retries=3, multipart_max_bytes=16_384, resumable_chunk_bytes=16_384)
            try:
                with contextlib.redirect_stdout(io.StringIO()), self.assertRaises(RuntimeError) as ctx:
                    drive_sync.sync_push(
                        client, remote_prefix="mage-knight-rl", artifact="runs/norange", src_dir=src, transfers=1,
                    )
                self.assertIn("no progress", str(ctx.exception).lower())
            finally:
                client.close()

            # Symlink pointing outside src_dir MUST be refused.
            outside = td / "outside_secret.txt"
            outside.write_text("top secret", encoding="utf-8")
            sym_src = td / "sym_run"
            sym_src.mkdir()
            (sym_src / "leak.txt").symlink_to(outside)
            with self.assertRaises(RuntimeError) as sym_ctx:
                drive_sync.collect_local_sync_files(sym_src)
            self.assertIn("symlink", str(sym_ctx.exception).lower())

            # vm-push --token-stdin reads stdin cleanly without defaulting --token-file.
            state.always_308_no_range = False
            vm_home = td / "vm_home"
            vm_home.mkdir()
            stdin_src = td / "stdin_run"
            stdin_src.mkdir()
            (stdin_src / "a.txt").write_text("ok", encoding="utf-8")
            tok_json = json.dumps({
                "access_token": VALID_TOKEN,
                "token_type": "Bearer",
                "expiry": "",
            })
            with (
                patch.dict(os.environ, {"HOME": str(vm_home)}),
                patch.object(drive_sync.sys, "stdin", io.StringIO(tok_json)),
                contextlib.redirect_stdout(io.StringIO()),
            ):
                rc = drive_sync.main([
                    "vm-push",
                    "--artifact", "runs/stdin-test",
                    "--src", str(stdin_src),
                    "--token-stdin",
                    "--lock-file", str(td / "sync.lock"),
                    "--api-base", srv.api_base,
                    "--upload-base", srv.upload_base,
                    "--backoff-scale", "0",
                ])
            self.assertEqual(rc, 0)

    def test_http_401_exits_42_and_errors_never_leak_token(self) -> None:
        state = _MockDriveState(expected_token=VALID_TOKEN)
        with _MockDriveServer(state) as srv, tempfile.TemporaryDirectory() as tmpdir:
            td = Path(tmpdir)
            src = td / "src"
            src.mkdir()
            (src / "a.txt").write_text("hi", encoding="utf-8")

            bad_tok = td / "expired.json"
            expired_secret = "EXPIRED_SECRET_BEARER_VALUE_12345"
            drive_sync.write_ephemeral_token_file(
                bad_tok,
                {"access_token": expired_secret, "token_type": "Bearer", "expiry": "2020-01-01T00:00:00Z"},
            )
            stderr = io.StringIO()
            with contextlib.redirect_stderr(stderr):
                rc = drive_sync.main([
                    "vm-push",
                    "--artifact", "runs/auth-test",
                    "--src", str(src),
                    "--token-file", str(bad_tok),
                    "--lock-file", str(td / "sync.lock"),
                    "--api-base", srv.api_base,
                    "--upload-base", srv.upload_base,
                    "--backoff-scale", "0",
                ])
            self.assertEqual(rc, drive_sync.EXIT_AUTH_EXPIRED)
            self.assertFalse(bad_tok.exists())
            self.assertNotIn(expired_secret, stderr.getvalue())
            self.assertNotIn("Authorization", stderr.getvalue())

            # Also verify 500 error redacts token even if echoed in upstream body.
            state.force_500_echo_token = True
            good_tok = td / "good.json"
            drive_sync.write_ephemeral_token_file(
                good_tok,
                {"access_token": VALID_TOKEN, "token_type": "Bearer", "expiry": "2099-01-01T00:00:00Z"},
            )
            stderr500 = io.StringIO()
            with contextlib.redirect_stderr(stderr500):
                rc500 = drive_sync.main([
                    "vm-push",
                    "--artifact", "runs/err-test",
                    "--src", str(src),
                    "--token-file", str(good_tok),
                    "--lock-file", str(td / "sync.lock"),
                    "--api-base", srv.api_base,
                    "--upload-base", srv.upload_base,
                    "--backoff-scale", "0",
                ])
            self.assertEqual(rc500, 1)
            self.assertNotIn(VALID_TOKEN, stderr500.getvalue())

    def test_cli_vm_push_pull_list_verify_and_flock_serialization(self) -> None:
        from unittest.mock import patch

        state = _MockDriveState()
        with _MockDriveServer(state) as srv, tempfile.TemporaryDirectory() as tmpdir:
            td = Path(tmpdir)
            vm_home = td / "vm_home"
            vm_home.mkdir()
            lock_path = td / "sync.lock"

            # Verify no --self-test flag exists in CLI parser.
            with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
                drive_sync.build_parser().parse_args(["--self-test"])

            # Verify flock serializes concurrent critical sections.
            events: list[tuple[str, float]] = []
            entered = threading.Event()

            def holder() -> None:
                with drive_sync.acquire_sync_lock(lock_path):
                    events.append(("holder_enter", time.monotonic()))
                    entered.set()
                    time.sleep(0.08)
                    events.append(("holder_exit", time.monotonic()))

            def waiter() -> None:
                entered.wait(timeout=2.0)
                with drive_sync.acquire_sync_lock(lock_path):
                    events.append(("waiter_enter", time.monotonic()))

            t1 = threading.Thread(target=holder)
            t2 = threading.Thread(target=waiter)
            t1.start()
            t2.start()
            t1.join(timeout=5.0)
            t2.join(timeout=5.0)
            self.assertEqual([e[0] for e in events], ["holder_enter", "holder_exit", "waiter_enter"])

            # End-to-end CLI vm-push -> list -> verify -> vm-pull under isolated VM HOME.
            src = td / "run_cli"
            (src / "checkpoints").mkdir(parents=True)
            (src / "checkpoints" / "policy_ep_000010.pt").write_bytes(b"weights-10")

            def _tok_file(name: str) -> Path:
                p = td / name
                drive_sync.write_ephemeral_token_file(
                    p,
                    {"access_token": VALID_TOKEN, "token_type": "Bearer", "expiry": "2099-01-01T00:00:00Z"},
                )
                return p

            with patch.dict(os.environ, {"HOME": str(vm_home)}):
                t_push = _tok_file("t_push.json")
                with contextlib.redirect_stdout(io.StringIO()):
                    rc_push = drive_sync.main([
                        "vm-push",
                        "--artifact", "runs/cli-test",
                        "--src", str(src),
                        "--token-file", str(t_push),
                        "--lock-file", str(lock_path),
                        "--api-base", srv.api_base,
                        "--upload-base", srv.upload_base,
                        "--backoff-scale", "0",
                    ])
                self.assertEqual(rc_push, 0)
                self.assertFalse(t_push.exists())

                list_out = io.StringIO()
                t_list = _tok_file("t_list.json")
                with contextlib.redirect_stdout(list_out):
                    rc_list = drive_sync.main([
                        "list",
                        "--artifact", "runs/cli-test",
                        "--json",
                        "--token-file", str(t_list),
                        "--api-base", srv.api_base,
                        "--upload-base", srv.upload_base,
                        "--backoff-scale", "0",
                    ])
                self.assertEqual(rc_list, 0)
                listed = json.loads(list_out.getvalue())
                self.assertIn("checkpoints/policy_ep_000010.pt", [f["path"] for f in listed["files"]])

                dst = td / "pulled_cli"
                t_pull = _tok_file("t_pull.json")
                with contextlib.redirect_stdout(io.StringIO()):
                    rc_pull = drive_sync.main([
                        "vm-pull",
                        "--artifact", "runs/cli-test",
                        "--dest", str(dst),
                        "--token-file", str(t_pull),
                        "--lock-file", str(lock_path),
                        "--api-base", srv.api_base,
                        "--upload-base", srv.upload_base,
                        "--backoff-scale", "0",
                    ])
                self.assertEqual(rc_pull, 0)
                self.assertFalse(t_pull.exists())
                self.assertEqual((dst / "checkpoints" / "policy_ep_000010.pt").read_bytes(), b"weights-10")

                t_ver = _tok_file("t_ver.json")
                with contextlib.redirect_stdout(io.StringIO()):
                    rc_ver = drive_sync.main([
                        "verify",
                        "--artifact", "runs/cli-test",
                        "--local-dir", str(dst),
                        "--token-file", str(t_ver),
                        "--api-base", srv.api_base,
                        "--upload-base", srv.upload_base,
                        "--backoff-scale", "0",
                    ])
                self.assertEqual(rc_ver, 0)

                # If rclone.conf exists on a VM, vm-push must fail the zero-residue audit.
                bad_rclone = vm_home / ".config" / "rclone" / "rclone.conf"
                bad_rclone.parent.mkdir(parents=True)
                bad_rclone.write_text("[gdrive]\n", encoding="utf-8")
                t_res = _tok_file("t_res.json")
                err_buf = io.StringIO()
                with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(err_buf):
                    rc_res = drive_sync.main([
                        "vm-push",
                        "--artifact", "runs/cli-test",
                        "--src", str(src),
                        "--token-file", str(t_res),
                        "--lock-file", str(lock_path),
                        "--api-base", srv.api_base,
                        "--upload-base", srv.upload_base,
                        "--backoff-scale", "0",
                    ])
                self.assertEqual(rc_res, 1)
                self.assertIn("Residual credentials", err_buf.getvalue())


if __name__ == "__main__":
    unittest.main()
