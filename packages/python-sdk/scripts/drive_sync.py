#!/usr/bin/env python3
"""Pure-Python stdlib Google Drive API v3 sync for Mage Knight RL.

Transfers run checkpoints, NDJSON logs, TensorBoard event files, and evaluation
results between Google Drive (`scope=drive.file`) and either a local Mac or a
Colab VM's fast local SSD (`/content/...`) — with ZERO Google Drive FUSE mounts,
ZERO VM-side `rclone` installs, and ZERO persisted credentials on Colab VMs.

Security model:
- On Mac ONLY, `extract_local_ephemeral_token` refreshes the local `rclone`
  remote and extracts strictly `access_token`, `token_type`, and `expiry`
  (<= 60 min TTL; never `refresh_token`, `client_secret`, or `rclone.conf`).
- On Colab VMs (`vm-pull`, `vm-push`), the temporary token file is read into
  memory, immediately overwritten with zero bytes, fsynced, and unlinked BEFORE
  any HTTP request begins; the in-memory token is cleared in `finally:`, HTTP
  errors never log `Authorization` headers, and `audit_zero_credential_residue`
  verifies zero residual token/config files or credential env vars.

Stdlib only — runs on stock macOS `python3` with no third-party dependencies.
"""

from __future__ import annotations

import argparse
import concurrent.futures
import configparser
import contextlib
import datetime
import fcntl
import hashlib
import http.client
import json
import os
import random
import shutil
import socket
import ssl
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
from collections.abc import Callable, Iterator, Sequence
from dataclasses import dataclass
from pathlib import Path
from typing import Any

MANIFEST_FILENAME = ".sync_manifest.sha256.json"
MANIFEST_SCHEMA_VERSION = 1

DEFAULT_RCLONE_REMOTE = "gdrive"
DEFAULT_REMOTE_PREFIX = "mage-knight-rl"
REMOTE_TOKEN_TMP = "/tmp/.mk_drive_ephemeral_token.json"
REMOTE_SCRIPT_PATH = "/tmp/mk_drive_sync.py"
SYNC_LOCK_PATH = "/tmp/.mk_drive_sync.lock"
COLAB_FUSE_PREFIX = Path("/content/drive")

DRIVE_API_V3 = "https://www.googleapis.com/drive/v3"
DRIVE_UPLOAD_V3 = "https://www.googleapis.com/upload/drive/v3"
FOLDER_MIME = "application/vnd.google-apps.folder"

MULTIPART_MAX_BYTES = 5 * 1024 * 1024
SNAPSHOT_MEM_MAX_BYTES = 5 * 1024 * 1024
RESUMABLE_CHUNK_BYTES = 8 * 1024 * 1024
DOWNLOAD_CHUNK_BYTES = 4 * 1024 * 1024
HASH_CHUNK_BYTES = 4 * 1024 * 1024

RETRYABLE_HTTP_CODES = frozenset({408, 429, 500, 502, 503, 504})
RETRYABLE_403_REASONS = frozenset({
    "rateLimitExceeded",
    "userRateLimitExceeded",
    "sharingRateLimitExceeded",
})
REQUIRED_VM_DRIVE_SCOPE = "drive.file"
DRIVE_FILE_SCOPE_URI = "https://www.googleapis.com/auth/drive.file"
OAUTH_TOKENINFO_URL = "https://www.googleapis.com/oauth2/v3/tokeninfo"
MAX_EPHEMERAL_TOKEN_TTL_SECS = 3900
EXIT_AUTH_EXPIRED = 42
EMPTY_SHA256 = hashlib.sha256(b"").hexdigest()

_ENV_CRED_PREFIXES = ("RCLONE", "GDRIVE", "MK_GDRIVE")


class DriveAuthExpiredError(RuntimeError):
    """Raised when Google Drive API v3 returns HTTP 401 (expired/invalid access token)."""


@dataclass(frozen=True)
class _UploadSource:
    """Immutable byte snapshot ready for upload and SHA-256 verification."""

    path: Path | None
    data: bytes | None
    size: int
    sha256: str


def fmt_bytes(num_bytes: int) -> str:
    if num_bytes >= 1024**3:
        return f"{num_bytes / (1024**3):.2f} GiB"
    if num_bytes >= 1024**2:
        return f"{num_bytes / (1024**2):.2f} MiB"
    if num_bytes >= 1024:
        return f"{num_bytes / 1024:.2f} KiB"
    return f"{num_bytes} B"


def sha256_file(path: Path) -> tuple[int, str]:
    h = hashlib.sha256()
    size = 0
    with open(path, "rb") as fh:
        while True:
            chunk = fh.read(HASH_CHUNK_BYTES)
            if not chunk:
                break
            h.update(chunk)
            size += len(chunk)
    return size, h.hexdigest()


def _validate_clean_posix_segments(
    raw: str,
    *,
    label: str,
    min_segments: int = 1,
    max_segments: int | None = None,
) -> list[str]:
    if not isinstance(raw, str):
        raise ValueError(f"Invalid {label}: expected string, got {type(raw).__name__}")
    cleaned = raw.strip()
    if not cleaned or cleaned.startswith("/") or "\\" in cleaned:
        raise ValueError(f"Invalid {label} {raw!r}: must be a clean relative POSIX path")
    parts = cleaned.split("/")
    if any(seg in ("", ".", "..") for seg in parts):
        raise ValueError(f"Unsafe {label} {raw!r}: empty, '.', or '..' segments are forbidden")
    if len(parts) < min_segments:
        raise ValueError(f"Invalid {label} {raw!r}: expected at least {min_segments} segment(s)")
    if max_segments is not None and len(parts) > max_segments:
        raise ValueError(
            f"Invalid {label} {raw!r}: expected 1-{max_segments} path segments, got {len(parts)}"
        )
    return parts


def validate_remote_prefix(prefix: str) -> list[str]:
    return _validate_clean_posix_segments(prefix, label="--remote-prefix", min_segments=1)


def validate_artifact_path(artifact: str) -> str:
    parts = _validate_clean_posix_segments(
        artifact, label="--artifact", min_segments=1, max_segments=3,
    )
    return "/".join(parts)


def validate_subpath(subpath: str) -> str:
    parts = _validate_clean_posix_segments(subpath, label="--subpath", min_segments=1)
    return "/".join(parts)


def guard_fuse_path(dest: Path, *, allow_fuse: bool = False) -> None:
    """Refuse Colab Google Drive FUSE paths unless `--allow-fuse` is explicitly enabled."""
    if allow_fuse:
        return
    raw_expanded = Path(os.path.expanduser(str(dest)))
    resolved = raw_expanded.resolve()
    fuse_resolved = COLAB_FUSE_PREFIX.resolve()
    for candidate in (raw_expanded, resolved):
        if (
            candidate == COLAB_FUSE_PREFIX
            or COLAB_FUSE_PREFIX in candidate.parents
            or candidate == fuse_resolved
            or fuse_resolved in candidate.parents
        ):
            raise RuntimeError(
                f"Refusing to sync to Google Drive FUSE path {dest}. "
                "Use fast local SSD (e.g. /content/mk_runs/...) or pass --allow-fuse."
            )


def is_excluded_local_file(rel_posix: str) -> bool:
    """Exclude temp/atomic-save artifacts and sync manifest during the data upload pass."""
    name = rel_posix.rsplit("/", 1)[-1]
    if name == MANIFEST_FILENAME:
        return True
    if name.endswith(".tmp"):
        return True
    if name.startswith(".policy_"):
        return True
    return False


def is_mutable_file(rel_posix: str) -> bool:
    """Return True for files actively appended or rewritten during live training."""
    name = rel_posix.rsplit("/", 1)[-1]
    if name.endswith(".ndjson"):
        return True
    if name.startswith("events.out.tfevents."):
        return True
    if name == "run_config.json":
        return True
    return False


def _trim_trailing_partial_ndjson_bytes(raw: bytes) -> bytes:
    """Drop an incomplete trailing NDJSON line lacking a terminating newline."""
    if not raw or raw.endswith(b"\n"):
        return raw
    last_nl = raw.rfind(b"\n")
    return raw[: last_nl + 1] if last_nl != -1 else b""


def _trim_trailing_partial_ndjson_file(path: Path) -> None:
    """Truncate a snapshot NDJSON file past its final newline byte in place."""
    size = path.stat().st_size
    if size == 0:
        return
    with open(path, "r+b") as fh:
        fh.seek(size - 1)
        if fh.read(1) == b"\n":
            return
        pos = size
        chunk_size = 64 * 1024
        trim_to = 0
        while pos > 0:
            read_start = max(0, pos - chunk_size)
            fh.seek(read_start)
            buf = fh.read(pos - read_start)
            idx = buf.rfind(b"\n")
            if idx != -1:
                trim_to = read_start + idx + 1
                break
            pos = read_start
        fh.truncate(trim_to)


@contextlib.contextmanager
def snapshot_upload_source(
    local_path: Path,
    rel_posix: str,
    *,
    mem_max_bytes: int = SNAPSHOT_MEM_MAX_BYTES,
    temp_dir: Path | None = None,
) -> Iterator[_UploadSource]:
    """Produce a size-stable upload source, snapshotting mutable files to avoid TOCTOU."""
    if not local_path.is_file():
        raise FileNotFoundError(f"Cannot upload missing file: {local_path}")

    if not is_mutable_file(rel_posix):
        size, digest = sha256_file(local_path)
        yield _UploadSource(path=local_path, data=None, size=size, sha256=digest)
        return

    is_ndjson = rel_posix.rsplit("/", 1)[-1].endswith(".ndjson")
    with open(local_path, "rb") as src_fh:
        head = src_fh.read(mem_max_bytes + 1)
        if len(head) <= mem_max_bytes:
            payload = _trim_trailing_partial_ndjson_bytes(head) if is_ndjson else head
            digest = hashlib.sha256(payload).hexdigest()
            yield _UploadSource(path=None, data=payload, size=len(payload), sha256=digest)
            return

        snap_root = temp_dir if temp_dir is not None else Path(tempfile.gettempdir())
        snap_root.mkdir(parents=True, exist_ok=True)
        fd, tmp_name = tempfile.mkstemp(
            prefix=f".mk_drive_snap_{os.getpid()}_",
            suffix=".tmp",
            dir=str(snap_root),
        )
        snap_path = Path(tmp_name)
        try:
            with os.fdopen(fd, "wb") as snap_fh:
                snap_fh.write(head)
                while True:
                    chunk = src_fh.read(HASH_CHUNK_BYTES)
                    if not chunk:
                        break
                    snap_fh.write(chunk)
        except BaseException:
            snap_path.unlink(missing_ok=True)
            raise

    try:
        if is_ndjson:
            _trim_trailing_partial_ndjson_file(snap_path)
        snap_size, snap_sha = sha256_file(snap_path)
        yield _UploadSource(path=snap_path, data=None, size=snap_size, sha256=snap_sha)
    finally:
        snap_path.unlink(missing_ok=True)


def scrub_and_unlink(path: Path) -> None:
    """Overwrite a sensitive file with zero bytes, flush/fsync, and unlink it."""
    if not path.exists() and not path.is_symlink():
        return
    try:
        size = path.stat().st_size
        with open(path, "r+b") as fh:
            fh.seek(0)
            fh.write(b"\x00" * max(size, 64))
            fh.flush()
            with contextlib.suppress(OSError):
                os.fsync(fh.fileno())
    except OSError:
        with contextlib.suppress(OSError):
            with open(path, "wb") as fh:
                fh.write(b"\x00" * 256)
                fh.flush()
    with contextlib.suppress(OSError):
        path.unlink()


def write_ephemeral_token_file(path: Path, token: dict[str, str]) -> None:
    """Write strictly `access_token`, `token_type`, and `expiry` with mode `0o600`."""
    if "refresh_token" in token or "client_secret" in token:
        raise ValueError("Refusing to write long-lived credentials to ephemeral token file.")
    access_token = str(token.get("access_token") or "")
    if not access_token:
        raise ValueError("Ephemeral token payload missing non-empty 'access_token'.")
    sanitized = {
        "access_token": access_token,
        "token_type": str(token.get("token_type", "Bearer")),
        "expiry": str(token.get("expiry", "")),
    }
    path.parent.mkdir(parents=True, exist_ok=True)
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(fd, "w", encoding="utf-8") as fh:
        json.dump(sanitized, fh, separators=(",", ":"))
        fh.flush()


def load_ephemeral_token(
    token_file: Path | None,
    *,
    token_stdin: bool = False,
    keep_token_file: bool = False,
) -> dict[str, str]:
    """Read an ephemeral OAuth token and immediately scrub its file BEFORE any HTTP calls."""
    raw: str | None = None
    if token_file is not None:
        try:
            raw = token_file.read_text(encoding="utf-8")
        finally:
            if not keep_token_file:
                scrub_and_unlink(token_file)
    elif token_stdin:
        raw = sys.stdin.read()
    else:
        raise RuntimeError(
            "An ephemeral Drive OAuth access token is required (--token-file or --token-stdin)."
        )

    parsed = json.loads(raw)
    if not isinstance(parsed, dict) or not parsed.get("access_token"):
        raise ValueError("Ephemeral token payload missing non-empty 'access_token'.")
    return {
        "access_token": str(parsed["access_token"]),
        "token_type": str(parsed.get("token_type", "Bearer")),
        "expiry": str(parsed.get("expiry", "")),
    }


def extract_local_ephemeral_token(
    remote: str = DEFAULT_RCLONE_REMOTE,
    *,
    runner: Callable[..., Any] = subprocess.run,
    which: Callable[[str], str | None] = shutil.which,
) -> tuple[dict[str, str], str]:
    """Mac-only: refresh local `rclone` remote and extract ONLY short-lived access token."""
    rclone_bin = which("rclone")
    if not rclone_bin:
        raise RuntimeError(
            "Local Mac `rclone` is required to mint an ephemeral Google Drive access token. "
            "Install via `brew install rclone` and configure a `drive.file` remote."
        )

    about = runner(
        [rclone_bin, "about", f"{remote}:"],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
        text=True,
        check=False,
        timeout=30.0,
    )
    if about.returncode != 0:
        err_text = (about.stderr or "").strip()
        err_lower = err_text.lower()
        remediation = (
            f" Run `rclone config reconnect {remote}:` to refresh the OAuth login."
            if any(k in err_lower for k in ("invalid_grant", "expired", "token", "oauth", "401"))
            else f" Verify remote with `rclone about {remote}:` or `rclone config reconnect {remote}:`."
        )
        raise RuntimeError(
            f"Local rclone remote {remote!r} failed preflight (rc={about.returncode}): "
            f"{err_text}.{remediation}"
        )

    remote_section: dict[str, Any] | None = None
    dump_proc = runner(
        [rclone_bin, "config", "dump"],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        check=False,
        timeout=30.0,
    )
    if dump_proc.returncode == 0 and (dump_proc.stdout or "").strip():
        try:
            dumped = json.loads(dump_proc.stdout)
            if isinstance(dumped, dict) and isinstance(dumped.get(remote), dict):
                remote_section = dumped[remote]
        except json.JSONDecodeError:
            remote_section = None

    if remote_section is None:
        cfg_proc = runner(
            [rclone_bin, "config", "file"],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            check=False,
            timeout=30.0,
        )
        if cfg_proc.returncode != 0 or not (cfg_proc.stdout or "").strip():
            raise RuntimeError(
                f"Failed to read local rclone config for remote {remote!r}: "
                f"{(cfg_proc.stderr or dump_proc.stderr or '').strip()}"
            )
        cfg_path = Path(cfg_proc.stdout.strip().splitlines()[-1].strip())
        cp = configparser.ConfigParser(interpolation=None)
        cp.read(cfg_path, encoding="utf-8")
        if remote not in cp:
            raise RuntimeError(f"Remote {remote!r} not found in local rclone config ({cfg_path}).")
        remote_section = dict(cp[remote])

    raw_token = remote_section.get("token")
    if not raw_token:
        raise RuntimeError(
            f"Remote {remote!r} is missing 'token' in local rclone config. "
            f"Run `rclone config reconnect {remote}:`."
        )
    full_tok = json.loads(raw_token) if isinstance(raw_token, str) else raw_token
    if not isinstance(full_tok, dict) or not full_tok.get("access_token"):
        raise RuntimeError(
            f"Remote {remote!r} has an empty access_token. "
            f"Run `rclone config reconnect {remote}:`."
        )

    ephemeral = {
        "access_token": str(full_tok["access_token"]),
        "token_type": str(full_tok.get("token_type", "Bearer")),
        "expiry": str(full_tok.get("expiry", "")),
    }
    assert "refresh_token" not in ephemeral and "client_secret" not in ephemeral
    # WHY: In rclone, omitting `scope` defaults to full `"drive"` access, never `"drive.file"`.
    scope = str(remote_section.get("scope") or "").strip()
    return ephemeral, scope


def assert_vm_drive_scope(scope: str, *, remote: str = DEFAULT_RCLONE_REMOTE) -> None:
    """Reject tokens broader than `drive.file` before transmitting them to a Colab VM."""
    normalized = (scope or "").strip()
    if normalized != REQUIRED_VM_DRIVE_SCOPE:
        raise RuntimeError(
            f"Refusing to send rclone remote {remote!r} token with scope "
            f"{normalized or '<unspecified (defaults to full drive)>'!r} to a Colab VM. "
            f"Only scope={REQUIRED_VM_DRIVE_SCOPE!r} is permitted on Colab VMs; "
            f"reconfigure with `rclone config` (choose scope=drive.file)."
        )


def _parse_iso_expiry_utc(expiry_raw: str) -> datetime.datetime | None:
    cleaned = (expiry_raw or "").strip()
    if not cleaned:
        return None
    if cleaned.endswith("Z"):
        cleaned = cleaned[:-1] + "+00:00"
    # Handle Go/rclone nanosecond timestamps (Python accepts up to microseconds).
    if "." in cleaned:
        head, tail = cleaned.split(".", 1)
        tz_pos = max(tail.find("+"), tail.find("-"))
        if tz_pos != -1:
            frac = tail[:tz_pos][:6].ljust(6, "0")
            cleaned = f"{head}.{frac}{tail[tz_pos:]}"
        else:
            cleaned = f"{head}.{tail[:6].ljust(6, '0')}"
    parsed = datetime.datetime.fromisoformat(cleaned)
    if parsed.tzinfo is None:
        parsed = parsed.replace(tzinfo=datetime.timezone.utc)
    return parsed.astimezone(datetime.timezone.utc)


def verify_ephemeral_token_grant(
    token: dict[str, str],
    *,
    verify_remote: bool = True,
    tokeninfo_url: str = OAUTH_TOKENINFO_URL,
    max_ttl_secs: int = MAX_EPHEMERAL_TOKEN_TTL_SECS,
    timeout: float = 15.0,
    opener: urllib.request.OpenerDirector | None = None,
) -> None:
    """Verify issued token expiry and (optionally) OAuth tokeninfo granted scopes before VM upload."""
    access_token = str(token.get("access_token") or "")
    if not access_token:
        raise RuntimeError("Refusing empty access_token before VM transmission.")

    expiry_str = str(token.get("expiry") or "").strip()
    if expiry_str:
        try:
            expiry_dt = _parse_iso_expiry_utc(expiry_str)
        except ValueError as exc:
            raise RuntimeError(f"Unparseable ephemeral token expiry {expiry_str!r}: {exc}") from exc
        if expiry_dt is not None:
            now_utc = datetime.datetime.now(datetime.timezone.utc)
            ttl_secs = (expiry_dt - now_utc).total_seconds()
            if ttl_secs <= 0:
                raise RuntimeError(
                    "Local ephemeral Drive access token is already expired; "
                    "refresh with `rclone config reconnect gdrive:`."
                )
            if ttl_secs > max_ttl_secs:
                raise RuntimeError(
                    f"Refusing Drive token with unexpected TTL ({ttl_secs:.0f}s > {max_ttl_secs}s)."
                )

    if not verify_remote:
        return

    req = urllib.request.Request(
        tokeninfo_url,
        data=b"",
        headers={
            "Authorization": f"Bearer {access_token}",
            "User-Agent": "mage-knight-drive-sync/1.0",
        },
        method="POST",
    )
    try:
        resp_cm = (
            opener.open(req, timeout=timeout)
            if opener is not None
            else urllib.request.urlopen(req, timeout=timeout)
        )
        with resp_cm as resp:
            raw = resp.read()
        info = json.loads(raw.decode("utf-8"))
    except urllib.error.HTTPError as exc:
        with contextlib.suppress(Exception):
            exc.close()
        raise RuntimeError(
            f"OAuth tokeninfo grant verification failed (HTTP {exc.code}); "
            "refusing to transmit unverified Drive token to Colab VM."
        ) from None
    except Exception as exc:
        raise RuntimeError(
            f"Unable to verify OAuth token grant ({type(exc).__name__}); "
            "refusing to transmit unverified Drive token to Colab VM."
        ) from None

    scopes = {s for s in str(info.get("scope") or "").split() if s}
    if scopes != {DRIVE_FILE_SCOPE_URI}:
        raise RuntimeError(
            f"Refusing to transmit Drive token with granted scopes {sorted(scopes)!r} "
            f"(expected strictly [{DRIVE_FILE_SCOPE_URI!r}]). "
            "Re-authenticate with `rclone config reconnect gdrive:` after setting scope=drive.file."
        )
    raw_exp_in = info.get("expires_in")
    try:
        exp_in = int(raw_exp_in)
    except (TypeError, ValueError):
        raise RuntimeError(
            f"OAuth tokeninfo missing valid expires_in ({raw_exp_in!r}); refusing unverified token."
        ) from None
    if exp_in <= 0 or exp_in > max_ttl_secs:
        raise RuntimeError(
            f"Refusing Drive token with invalid expires_in={exp_in}s (allowed: 1..{max_ttl_secs}s)."
        )


def audit_zero_credential_residue(
    extra_paths: Sequence[Path] | None = None,
) -> tuple[list[str], list[str]]:
    """Verify zero ephemeral token files, `rclone.conf`, or credential env vars exist."""
    cred_paths: list[Path] = [
        Path(REMOTE_TOKEN_TMP),
        Path.home() / ".config" / "rclone" / "rclone.conf",
    ]
    if extra_paths:
        for extra in extra_paths:
            if extra not in cred_paths:
                cred_paths.append(extra)
    found_files = [str(p) for p in cred_paths if p.exists() or p.is_symlink()]
    found_env = sorted(
        key
        for key in os.environ
        if any(key.startswith(prefix) for prefix in _ENV_CRED_PREFIXES)
    )
    return found_files, found_env


@contextlib.contextmanager
def acquire_sync_lock(lock_path: Path = Path(SYNC_LOCK_PATH)) -> Iterator[None]:
    """Serialize VM-side Drive pull/push operations with an exclusive file lock."""
    lock_path.parent.mkdir(parents=True, exist_ok=True)
    with open(lock_path, "a+", encoding="utf-8") as lock_fh:
        fcntl.flock(lock_fh.fileno(), fcntl.LOCK_EX)
        try:
            yield
        finally:
            fcntl.flock(lock_fh.fileno(), fcntl.LOCK_UN)


def _drive_q_escape(value: str) -> str:
    return value.replace("\\", "\\\\").replace("'", "\\'")


def _backoff_seconds(attempt: int, retry_after: str | None = None) -> float:
    if retry_after:
        try:
            val = float(retry_after.strip())
            if 0.0 < val <= 60.0:
                return val
        except ValueError:
            pass
    return min(1.5 * (2**attempt) + random.uniform(0.0, 0.5), 30.0)


def _parse_range_end(range_hdr: str | None) -> int | None:
    if not range_hdr:
        return None
    val = range_hdr.strip()
    if val.lower().startswith("bytes="):
        val = val[6:]
    if "-" not in val:
        return None
    _, end_str = val.split("-", 1)
    try:
        return int(end_str)
    except ValueError:
        return None


def _is_retryable_http_error(code: int, err_body: bytes) -> bool:
    """Return True for transient HTTP codes and Drive v3 HTTP 403 rate-limit errors."""
    if code in RETRYABLE_HTTP_CODES:
        return True
    if code != 403 or not err_body:
        return False
    try:
        parsed = json.loads(err_body.decode("utf-8", errors="replace"))
    except json.JSONDecodeError:
        return False
    if not isinstance(parsed, dict):
        return False
    err_obj = parsed.get("error")
    if not isinstance(err_obj, dict):
        return False
    errors_list = err_obj.get("errors")
    if not isinstance(errors_list, list):
        return False
    for entry in errors_list:
        if isinstance(entry, dict) and str(entry.get("reason") or "") in RETRYABLE_403_REASONS:
            return True
    return False


def _sanitize_url_for_log(url: str) -> str:
    return url.split("?", 1)[0]


def _read_source_slice(source: _UploadSource, offset: int, length: int) -> bytes:
    """Read strictly up to `min(length, source.size - offset)` bytes from snapshot."""
    remaining = max(0, source.size - offset)
    to_read = min(length, remaining)
    if to_read <= 0:
        return b""
    if source.data is not None:
        return source.data[offset : offset + to_read]
    assert source.path is not None
    with open(source.path, "rb") as fh:
        fh.seek(offset)
        return fh.read(to_read)


def _read_source_all(source: _UploadSource) -> bytes:
    if source.data is not None:
        return source.data
    assert source.path is not None
    with open(source.path, "rb") as fh:
        return fh.read(source.size)


class DriveV3Client:
    """Stdlib-only Google Drive v3 client with locked folder cache and resumable uploads."""

    def __init__(
        self,
        access_token: str,
        *,
        api_base: str = DRIVE_API_V3,
        upload_base: str = DRIVE_UPLOAD_V3,
        max_retries: int = 6,
        timeout: float = 120.0,
        multipart_max_bytes: int = MULTIPART_MAX_BYTES,
        resumable_chunk_bytes: int = RESUMABLE_CHUNK_BYTES,
        download_chunk_bytes: int = DOWNLOAD_CHUNK_BYTES,
        backoff_scale: float = 1.0,
        opener: urllib.request.OpenerDirector | None = None,
    ) -> None:
        if not access_token:
            raise ValueError("DriveV3Client requires a non-empty access_token.")
        self._access_token = access_token
        self.api_base = api_base.rstrip("/")
        self.upload_base = upload_base.rstrip("/")
        self.max_retries = max(1, int(max_retries))
        self.timeout = float(timeout)
        self.multipart_max_bytes = int(multipart_max_bytes)
        self.resumable_chunk_bytes = int(resumable_chunk_bytes)
        self.download_chunk_bytes = int(download_chunk_bytes)
        self.backoff_scale = float(backoff_scale)
        self._opener = opener
        self._folder_lock = threading.Lock()
        self._folder_cache: dict[tuple[str, ...], str] = {(): "root"}

    def close(self) -> None:
        self._access_token = ""

    def _urlopen(self, req: urllib.request.Request, timeout: float) -> Any:
        if self._opener is not None:
            return self._opener.open(req, timeout=timeout)
        return urllib.request.urlopen(req, timeout=timeout)

    def _auth_headers(self, extra: dict[str, str] | None = None) -> dict[str, str]:
        if not self._access_token:
            raise RuntimeError("DriveV3Client token has already been cleared.")
        headers = {
            "Authorization": f"Bearer {self._access_token}",
            "User-Agent": "mage-knight-drive-sync/1.0",
        }
        if extra:
            headers.update(extra)
        return headers

    def _sleep_backoff(self, attempt: int, retry_after: str | None = None) -> None:
        delay = _backoff_seconds(attempt, retry_after=retry_after) * self.backoff_scale
        if delay > 0:
            time.sleep(delay)

    def _scrub_error_text(self, text: str) -> str:
        if self._access_token and self._access_token in text:
            return text.replace(self._access_token, "<redacted>")
        return text

    def _open_with_retry(
        self,
        req_factory: Callable[[], urllib.request.Request],
        *,
        timeout: float | None = None,
        allow_308: bool = False,
    ) -> tuple[int, dict[str, str], bytes]:
        eff_timeout = self.timeout if timeout is None else timeout
        last_err: Exception | None = None
        for attempt in range(self.max_retries):
            req = req_factory()
            try:
                with self._urlopen(req, timeout=eff_timeout) as resp:
                    status = int(getattr(resp, "status", resp.getcode()))
                    headers = {k.lower(): v for k, v in resp.headers.items()}
                    body = resp.read()
                    return status, headers, body
            except urllib.error.HTTPError as exc:
                code = int(exc.code)
                headers = {k.lower(): v for k, v in (exc.headers.items() if exc.headers else [])}
                try:
                    err_body = exc.read()
                except Exception:
                    err_body = b""
                finally:
                    with contextlib.suppress(Exception):
                        exc.close()
                if allow_308 and code == 308:
                    return 308, headers, err_body
                if code == 401:
                    raise DriveAuthExpiredError(
                        f"Drive API HTTP 401 (expired/invalid access token) on "
                        f"{req.get_method()} {_sanitize_url_for_log(req.full_url)}"
                    ) from None
                if _is_retryable_http_error(code, err_body) and attempt + 1 < self.max_retries:
                    self._sleep_backoff(attempt, retry_after=headers.get("retry-after"))
                    last_err = exc
                    continue
                snippet = self._scrub_error_text(
                    err_body.decode("utf-8", errors="replace").strip()[:400]
                )
                raise RuntimeError(
                    f"Drive API HTTP {code} on {req.get_method()} "
                    f"{_sanitize_url_for_log(req.full_url)}: {snippet}"
                ) from None
            except (
                urllib.error.URLError,
                TimeoutError,
                socket.timeout,
                http.client.IncompleteRead,
                http.client.RemoteDisconnected,
                http.client.HTTPException,
                ConnectionError,
                ssl.SSLError,
                OSError,
            ) as exc:
                last_err = exc
                if attempt + 1 < self.max_retries:
                    self._sleep_backoff(attempt)
                    continue
                raise RuntimeError(
                    f"Drive API network error after {self.max_retries} attempts on "
                    f"{req.get_method()} {_sanitize_url_for_log(req.full_url)}: "
                    f"{type(exc).__name__}: {self._scrub_error_text(str(exc))}"
                ) from None
        raise RuntimeError(f"Drive API request failed after retries: {last_err}")

    def _request_json(
        self,
        method: str,
        url: str,
        payload: dict[str, Any] | None = None,
        extra_headers: dict[str, str] | None = None,
    ) -> dict[str, Any]:
        body_bytes = (
            json.dumps(payload, separators=(",", ":")).encode("utf-8")
            if payload is not None
            else None
        )

        def make_req() -> urllib.request.Request:
            headers = self._auth_headers(extra_headers)
            if body_bytes is not None:
                headers.setdefault("Content-Type", "application/json; charset=UTF-8")
            return urllib.request.Request(url, data=body_bytes, headers=headers, method=method)

        _, _, raw = self._open_with_retry(make_req)
        if not raw:
            return {}
        return json.loads(raw.decode("utf-8"))

    def list_children(
        self,
        parent_id: str,
        *,
        name: str | None = None,
        mime_type: str | None = None,
    ) -> list[dict[str, Any]]:
        clauses = [f"'{_drive_q_escape(parent_id)}' in parents", "trashed = false"]
        if name is not None:
            clauses.append(f"name = '{_drive_q_escape(name)}'")
        if mime_type is not None:
            clauses.append(f"mimeType = '{_drive_q_escape(mime_type)}'")
        query = " and ".join(clauses)

        items: list[dict[str, Any]] = []
        page_token: str | None = None
        while True:
            params: dict[str, str] = {
                "q": query,
                "fields": "nextPageToken,files(id,name,mimeType,size,sha256Checksum,modifiedTime)",
                "pageSize": "1000",
                "supportsAllDrives": "true",
                "includeItemsFromAllDrives": "true",
            }
            if page_token:
                params["pageToken"] = page_token
            url = f"{self.api_base}/files?{urllib.parse.urlencode(params)}"
            data = self._request_json("GET", url)
            items.extend(data.get("files", []))
            page_token = data.get("nextPageToken")
            if not page_token:
                break
        return items

    @staticmethod
    def _pick_latest(items: Sequence[dict[str, Any]], *, context_label: str = "") -> dict[str, Any] | None:
        if not items:
            return None
        if len(items) == 1:
            return items[0]
        ordered = sorted(
            items,
            key=lambda x: (str(x.get("modifiedTime", "")), str(x.get("id", ""))),
            reverse=True,
        )
        chosen = ordered[0]
        label = f" for {context_label}" if context_label else ""
        print(
            f"[drive_sync] WARNING: {len(items)} duplicate remote siblings{label} "
            f"(name={chosen.get('name')!r}); selecting newest id={chosen.get('id')}",
            file=sys.stderr,
            flush=True,
        )
        return chosen

    def find_child(
        self,
        parent_id: str,
        name: str,
        *,
        mime_type: str | None = None,
        exclude_folders: bool = False,
    ) -> dict[str, Any] | None:
        items = self.list_children(parent_id, name=name, mime_type=mime_type)
        if exclude_folders:
            items = [it for it in items if it.get("mimeType") != FOLDER_MIME]
        return self._pick_latest(items, context_label=f"parent={parent_id}")

    def resolve_path_item(
        self,
        parts: Sequence[str],
        *,
        start_id: str = "root",
    ) -> dict[str, Any] | None:
        cur_id = start_id
        cur_item: dict[str, Any] | None = {"id": start_id, "name": "", "mimeType": FOLDER_MIME}
        for idx, segment in enumerate(parts):
            is_last = idx == len(parts) - 1
            item = self.find_child(
                cur_id,
                segment,
                mime_type=None if is_last else FOLDER_MIME,
            )
            if item is None:
                return None
            cur_item = item
            cur_id = item["id"]
        return cur_item

    def ensure_folder_path(self, parts: Sequence[str]) -> str:
        """Create/resolve nested Drive folders under a lock so parallel callers cannot race."""
        clean_parts = tuple(p for p in parts if p)
        with self._folder_lock:
            if clean_parts in self._folder_cache:
                return self._folder_cache[clean_parts]
            parent_id = "root"
            for idx in range(len(clean_parts)):
                prefix = clean_parts[: idx + 1]
                if prefix in self._folder_cache:
                    parent_id = self._folder_cache[prefix]
                    continue
                segment = clean_parts[idx]
                found = self.find_child(parent_id, segment, mime_type=FOLDER_MIME)
                if found is not None:
                    folder_id = str(found["id"])
                else:
                    url = (
                        f"{self.api_base}/files?"
                        f"{urllib.parse.urlencode({'fields': 'id,name,mimeType', 'supportsAllDrives': 'true'})}"
                    )
                    created = self._request_json(
                        "POST",
                        url,
                        payload={
                            "name": segment,
                            "mimeType": FOLDER_MIME,
                            "parents": [parent_id],
                        },
                    )
                    folder_id = str(created["id"])
                self._folder_cache[prefix] = folder_id
                parent_id = folder_id
            return parent_id

    def list_tree_files(self, folder_id: str, rel_prefix: str = "") -> dict[str, dict[str, Any]]:
        out: dict[str, dict[str, Any]] = {}
        queue: list[tuple[str, str]] = [(folder_id, rel_prefix.strip("/"))]
        while queue:
            cur_id, cur_pref = queue.pop(0)
            children = self.list_children(cur_id)
            by_name: dict[str, list[dict[str, Any]]] = {}
            for child in children:
                by_name.setdefault(str(child["name"]), []).append(child)
            for name in sorted(by_name):
                chosen = self._pick_latest(
                    by_name[name],
                    context_label=f"{cur_pref}/{name}" if cur_pref else name,
                )
                assert chosen is not None
                if not name or name in (".", "..") or "/" in name or "\\" in name:
                    raise RuntimeError(
                        f"Refusing unsafe remote Drive filename {name!r} under {cur_pref or '<root>'}"
                    )
                rel = f"{cur_pref}/{name}" if cur_pref else name
                if chosen.get("mimeType") == FOLDER_MIME:
                    queue.append((str(chosen["id"]), rel))
                else:
                    raw_size = chosen.get("size")
                    size_val = int(raw_size) if raw_size is not None else 0
                    out[rel] = {
                        "id": str(chosen["id"]),
                        "name": name,
                        "size": size_val,
                        "sha256": str(chosen.get("sha256Checksum") or "").lower(),
                        "modifiedTime": str(chosen.get("modifiedTime") or ""),
                    }
        return dict(sorted(out.items()))

    def get_file_metadata(self, file_id: str) -> dict[str, Any]:
        params = {
            "fields": "id,name,mimeType,size,sha256Checksum,modifiedTime",
            "supportsAllDrives": "true",
        }
        url = f"{self.api_base}/files/{urllib.parse.quote(file_id, safe='')}?{urllib.parse.urlencode(params)}"
        return self._request_json("GET", url)

    def download_bytes(self, file_id: str) -> bytes:
        params = {"alt": "media", "supportsAllDrives": "true"}
        url = f"{self.api_base}/files/{urllib.parse.quote(file_id, safe='')}?{urllib.parse.urlencode(params)}"

        def make_req() -> urllib.request.Request:
            return urllib.request.Request(url, headers=self._auth_headers(), method="GET")

        _, _, raw = self._open_with_retry(make_req)
        return raw

    def download_file(
        self,
        file_id: str,
        dst_path: Path,
        *,
        expected_size: int | None = None,
        expected_sha256: str | None = None,
    ) -> tuple[int, str, bool]:
        """Download a Drive file atomically with retries and SHA-256 verification.

        Returns `(size, sha256, skipped)`.
        """
        exp_sha = (expected_sha256 or "").lower()
        if expected_size is not None and expected_size > 0 and not exp_sha:
            raise RuntimeError(
                f"Refusing to trust Drive file {dst_path.name} (size={expected_size}) "
                "without remote sha256Checksum metadata."
            )

        if dst_path.is_file() and expected_size is not None:
            if dst_path.stat().st_size == expected_size:
                if expected_size == 0 and not exp_sha:
                    return 0, EMPTY_SHA256, True
                if exp_sha:
                    act_size, act_sha = sha256_file(dst_path)
                    if act_size == expected_size and act_sha == exp_sha:
                        return act_size, act_sha, True

        dst_path.parent.mkdir(parents=True, exist_ok=True)
        params = {"alt": "media", "supportsAllDrives": "true"}
        url = f"{self.api_base}/files/{urllib.parse.quote(file_id, safe='')}?{urllib.parse.urlencode(params)}"
        tmp_path = dst_path.with_name(
            f".{dst_path.name}.dl.{os.getpid()}.{threading.get_ident()}.tmp"
        )

        last_err: Exception | None = None
        for attempt in range(self.max_retries):
            req = urllib.request.Request(url, headers=self._auth_headers(), method="GET")
            try:
                digest = hashlib.sha256()
                written = 0
                with self._urlopen(req, timeout=self.timeout) as resp, open(tmp_path, "wb") as out:
                    while True:
                        chunk = resp.read(self.download_chunk_bytes)
                        if not chunk:
                            break
                        out.write(chunk)
                        digest.update(chunk)
                        written += len(chunk)
                actual_sha = digest.hexdigest()
                if expected_size is not None and written != expected_size:
                    raise RuntimeError(
                        f"Download size mismatch for {dst_path.name}: "
                        f"expected={expected_size} actual={written}"
                    )
                if exp_sha and actual_sha != exp_sha:
                    raise RuntimeError(
                        f"Download SHA-256 mismatch for {dst_path.name}: "
                        f"expected={exp_sha} actual={actual_sha}"
                    )
                os.replace(tmp_path, dst_path)
                return written, actual_sha, False
            except urllib.error.HTTPError as exc:
                code = int(exc.code)
                headers = {k.lower(): v for k, v in (exc.headers.items() if exc.headers else [])}
                try:
                    err_body = exc.read()
                except Exception:
                    err_body = b""
                finally:
                    with contextlib.suppress(Exception):
                        exc.close()
                tmp_path.unlink(missing_ok=True)
                if code == 401:
                    raise DriveAuthExpiredError(
                        f"Drive download HTTP 401 (expired/invalid access token) for {dst_path.name}"
                    ) from None
                if _is_retryable_http_error(code, err_body) and attempt + 1 < self.max_retries:
                    self._sleep_backoff(attempt, retry_after=headers.get("retry-after"))
                    last_err = exc
                    continue
                snippet = self._scrub_error_text(
                    err_body.decode("utf-8", errors="replace").strip()[:400]
                )
                raise RuntimeError(
                    f"Drive download HTTP {code} for {dst_path.name} (id={file_id}): {snippet}"
                ) from None
            except (
                urllib.error.URLError,
                TimeoutError,
                socket.timeout,
                http.client.IncompleteRead,
                http.client.RemoteDisconnected,
                http.client.HTTPException,
                ConnectionError,
                ssl.SSLError,
                OSError,
            ) as exc:
                tmp_path.unlink(missing_ok=True)
                last_err = exc
                if attempt + 1 < self.max_retries:
                    self._sleep_backoff(attempt)
                    continue
                raise RuntimeError(
                    f"Drive download network error for {dst_path.name}: "
                    f"{type(exc).__name__}: {self._scrub_error_text(str(exc))}"
                ) from None
            except Exception:
                tmp_path.unlink(missing_ok=True)
                raise
        raise RuntimeError(f"Drive download failed for {dst_path.name}: {last_err}")

    def _upload_multipart(
        self,
        source: _UploadSource,
        parent_id: str,
        remote_name: str,
        existing_id: str | None,
    ) -> dict[str, Any]:
        boundary = f"mk_drive_mp_{os.getpid()}_{threading.get_ident()}_{random.randint(100000, 999999)}"
        meta: dict[str, Any] = {"name": remote_name}
        fields_qs = urllib.parse.urlencode(
            {
                "uploadType": "multipart",
                "fields": "id,name,size,sha256Checksum,modifiedTime",
                "supportsAllDrives": "true",
            }
        )
        if existing_id is None:
            meta["parents"] = [parent_id]
            url = f"{self.upload_base}/files?{fields_qs}"
            method = "POST"
        else:
            # WHY: Drive v3 rejects "parents" in PATCH metadata bodies with HTTP 400/403.
            url = f"{self.upload_base}/files/{urllib.parse.quote(existing_id, safe='')}?{fields_qs}"
            method = "PATCH"

        file_bytes = _read_source_all(source)
        meta_bytes = json.dumps(meta, separators=(",", ":")).encode("utf-8")
        body = (
            f"--{boundary}\r\n"
            "Content-Type: application/json; charset=UTF-8\r\n\r\n"
        ).encode("utf-8") + meta_bytes + (
            f"\r\n--{boundary}\r\n"
            "Content-Type: application/octet-stream\r\n\r\n"
        ).encode("utf-8") + file_bytes + f"\r\n--{boundary}--\r\n".encode("utf-8")

        def make_req() -> urllib.request.Request:
            headers = self._auth_headers(
                {
                    "Content-Type": f"multipart/related; boundary={boundary}",
                    "Content-Length": str(len(body)),
                }
            )
            return urllib.request.Request(url, data=body, headers=headers, method=method)

        _, _, raw = self._open_with_retry(make_req)
        return json.loads(raw.decode("utf-8"))

    def _initiate_resumable_session(
        self,
        total_size: int,
        parent_id: str,
        remote_name: str,
        existing_id: str | None,
    ) -> str:
        meta: dict[str, Any] = {"name": remote_name}
        fields_qs = urllib.parse.urlencode(
            {
                "uploadType": "resumable",
                "fields": "id,name,size,sha256Checksum,modifiedTime",
                "supportsAllDrives": "true",
            }
        )
        if existing_id is None:
            meta["parents"] = [parent_id]
            url = f"{self.upload_base}/files?{fields_qs}"
            method = "POST"
        else:
            # WHY: Drive v3 rejects "parents" in PATCH metadata bodies with HTTP 400/403.
            url = f"{self.upload_base}/files/{urllib.parse.quote(existing_id, safe='')}?{fields_qs}"
            method = "PATCH"

        meta_bytes = json.dumps(meta, separators=(",", ":")).encode("utf-8")

        def make_req() -> urllib.request.Request:
            headers = self._auth_headers(
                {
                    "Content-Type": "application/json; charset=UTF-8",
                    "X-Upload-Content-Type": "application/octet-stream",
                    "X-Upload-Content-Length": str(total_size),
                }
            )
            return urllib.request.Request(url, data=meta_bytes, headers=headers, method=method)

        _, headers, _ = self._open_with_retry(make_req)
        session_uri = headers.get("location")
        if not session_uri:
            raise RuntimeError(f"Drive resumable init missing Location header for {remote_name}")
        return session_uri

    def _query_resumable_offset(
        self,
        session_uri: str,
        total_size: int,
    ) -> tuple[int | None, dict[str, Any] | None]:
        def make_req() -> urllib.request.Request:
            headers = self._auth_headers(
                {
                    "Content-Length": "0",
                    "Content-Range": f"bytes */{total_size}",
                }
            )
            return urllib.request.Request(session_uri, data=b"", headers=headers, method="PUT")

        status, headers, raw = self._open_with_retry(make_req, allow_308=True)
        if status in (200, 201):
            return total_size, json.loads(raw.decode("utf-8"))
        if status == 308:
            end_byte = _parse_range_end(headers.get("range"))
            return (0 if end_byte is None else end_byte + 1), None
        raise RuntimeError(f"Unexpected resumable offset query status {status}")

    def _upload_resumable(
        self,
        source: _UploadSource,
        parent_id: str,
        remote_name: str,
        existing_id: str | None,
        *,
        rel_label: str = "",
    ) -> dict[str, Any]:
        total_size = source.size
        label = rel_label or remote_name
        for session_restart in range(3):
            session_uri = self._initiate_resumable_session(
                total_size=total_size,
                parent_id=parent_id,
                remote_name=remote_name,
                existing_id=existing_id,
            )
            offset = 0
            stalled_attempts = 0
            restart_needed = False
            while offset < total_size:
                chunk = _read_source_slice(source, offset, self.resumable_chunk_bytes)
                if not chunk:
                    break
                chunk_end = offset + len(chunk) - 1
                content_range = f"bytes {offset}-{chunk_end}/{total_size}"

                chunk_done = False
                for attempt in range(self.max_retries):
                    req = urllib.request.Request(
                        session_uri,
                        data=chunk,
                        headers=self._auth_headers(
                            {
                                "Content-Type": "application/octet-stream",
                                "Content-Length": str(len(chunk)),
                                "Content-Range": content_range,
                            }
                        ),
                        method="PUT",
                    )
                    try:
                        with self._urlopen(req, timeout=self.timeout) as resp:
                            status = int(getattr(resp, "status", resp.getcode()))
                            raw = resp.read()
                            if status in (200, 201):
                                print(
                                    f"[drive_sync] uploaded {label} ({fmt_bytes(total_size)})",
                                    flush=True,
                                )
                                return json.loads(raw.decode("utf-8"))
                            raise RuntimeError(
                                f"Unexpected HTTP {status} during resumable upload of {label}"
                            )
                    except urllib.error.HTTPError as exc:
                        code = int(exc.code)
                        headers = {
                            k.lower(): v for k, v in (exc.headers.items() if exc.headers else [])
                        }
                        try:
                            err_body = exc.read()
                        except Exception:
                            err_body = b""
                        finally:
                            with contextlib.suppress(Exception):
                                exc.close()
                        if code == 308:
                            range_hdr = headers.get("range")
                            if range_hdr:
                                range_end = _parse_range_end(range_hdr)
                                next_off = (range_end + 1) if range_end is not None else offset
                            else:
                                # Absent Range header means 0 bytes acknowledged — query server offset
                                # instead of advancing past unacknowledged bytes.
                                next_off_q, done_obj = self._query_resumable_offset(
                                    session_uri, total_size,
                                )
                                if done_obj is not None:
                                    return done_obj
                                assert next_off_q is not None
                                next_off = next_off_q
                            if next_off > offset:
                                stalled_attempts = 0
                            else:
                                stalled_attempts += 1
                                if stalled_attempts >= self.max_retries:
                                    raise RuntimeError(
                                        f"Drive resumable upload made no progress for {label} "
                                        f"after {stalled_attempts} consecutive retries at offset {offset}"
                                    ) from None
                                self._sleep_backoff(stalled_attempts - 1)
                            offset = next_off
                            print(
                                f"[drive_sync] chunk {label}: {fmt_bytes(offset)}/{fmt_bytes(total_size)}",
                                flush=True,
                            )
                            chunk_done = True
                            break
                        if code == 401:
                            raise DriveAuthExpiredError(
                                f"Drive resumable upload HTTP 401 (expired/invalid access token) for {label}"
                            ) from None
                        if code in (404, 410) and session_restart < 2:
                            restart_needed = True
                            break
                        if _is_retryable_http_error(code, err_body) and attempt + 1 < self.max_retries:
                            next_off, done_obj = self._query_resumable_offset(session_uri, total_size)
                            if done_obj is not None:
                                return done_obj
                            assert next_off is not None
                            if next_off > offset:
                                stalled_attempts = 0
                                backoff_idx = 0
                            else:
                                stalled_attempts += 1
                                if stalled_attempts >= self.max_retries:
                                    snippet = self._scrub_error_text(
                                        err_body.decode("utf-8", errors="replace").strip()[:400]
                                    )
                                    raise RuntimeError(
                                        f"Drive resumable upload HTTP {code} made no progress for "
                                        f"{label} after {stalled_attempts} retries at {content_range}: {snippet}"
                                    ) from None
                                backoff_idx = stalled_attempts - 1
                            self._sleep_backoff(backoff_idx, retry_after=headers.get("retry-after"))
                            offset = next_off
                            chunk_done = True
                            break
                        snippet = self._scrub_error_text(
                            err_body.decode("utf-8", errors="replace").strip()[:400]
                        )
                        raise RuntimeError(
                            f"Drive resumable upload HTTP {code} for {label} at {content_range}: {snippet}"
                        ) from None
                    except (
                        urllib.error.URLError,
                        TimeoutError,
                        socket.timeout,
                        http.client.IncompleteRead,
                        http.client.RemoteDisconnected,
                        http.client.HTTPException,
                        ConnectionError,
                        ssl.SSLError,
                        OSError,
                    ) as exc:
                        if attempt + 1 < self.max_retries:
                            try:
                                next_off, done_obj = self._query_resumable_offset(
                                    session_uri, total_size,
                                )
                                if done_obj is not None:
                                    return done_obj
                                assert next_off is not None
                                if next_off > offset:
                                    stalled_attempts = 0
                                    backoff_idx = 0
                                else:
                                    stalled_attempts += 1
                                    if stalled_attempts >= self.max_retries:
                                        raise RuntimeError(
                                            f"Drive resumable upload network error made no progress for "
                                            f"{label} after {stalled_attempts} retries at offset {offset}: "
                                            f"{type(exc).__name__}: {self._scrub_error_text(str(exc))}"
                                        ) from None
                                    backoff_idx = stalled_attempts - 1
                                self._sleep_backoff(backoff_idx)
                                offset = next_off
                                chunk_done = True
                                break
                            except DriveAuthExpiredError:
                                raise
                            except RuntimeError:
                                if stalled_attempts >= self.max_retries:
                                    raise
                                if session_restart < 2:
                                    restart_needed = True
                                    break
                                raise
                        raise RuntimeError(
                            f"Drive resumable upload network error for {label}: "
                            f"{type(exc).__name__}: {self._scrub_error_text(str(exc))}"
                        ) from None
                if restart_needed:
                    break
                if not chunk_done:
                    raise RuntimeError(f"Drive resumable upload stalled for {label}")
            if not restart_needed:
                raise RuntimeError(f"Drive resumable upload reached EOF without 200/201 for {label}")
        raise RuntimeError(f"Drive resumable upload exhausted restarts for {label}")

    def _verify_uploaded_response(
        self,
        resp: dict[str, Any],
        *,
        local_size: int,
        local_sha: str,
        remote_name: str,
    ) -> tuple[str, int, str]:
        file_id = str(resp.get("id") or "")
        if not file_id:
            raise RuntimeError(f"Drive upload response missing id for {remote_name}: {resp}")

        rem_sha = str(resp.get("sha256Checksum") or "").lower()
        rem_size = int(resp["size"]) if resp.get("size") is not None else -1
        if rem_size < 0 or (local_size > 0 and not rem_sha):
            meta = self.get_file_metadata(file_id)
            rem_sha = str(meta.get("sha256Checksum") or "").lower()
            rem_size = int(meta["size"]) if meta.get("size") is not None else -1

        if rem_size != local_size:
            raise RuntimeError(
                f"Drive upload size verification FAILED for {remote_name}: "
                f"local={local_size} remote={rem_size}"
            )
        if local_size == 0 and rem_size == 0:
            # Google Drive v3 may omit sha256Checksum for 0-byte files.
            if rem_sha and rem_sha != EMPTY_SHA256:
                raise RuntimeError(
                    f"Drive upload SHA-256 verification FAILED for empty {remote_name}: "
                    f"remote={rem_sha}"
                )
            return file_id, 0, EMPTY_SHA256

        if not rem_sha or rem_sha != local_sha:
            raise RuntimeError(
                f"Drive upload SHA-256 verification FAILED for {remote_name}: "
                f"local={local_sha} remote={rem_sha or '<missing>'}"
            )
        return file_id, rem_size, rem_sha

    def upload_source(
        self,
        source: _UploadSource,
        *,
        parent_id: str,
        remote_name: str,
        rel_label: str = "",
        existing_item: dict[str, Any] | None = None,
        existing_checked: bool = False,
    ) -> dict[str, Any]:
        """Upload `_UploadSource` if remote differs; strictly verify remote size + SHA-256."""
        existing = existing_item
        if existing is None and not existing_checked:
            existing = self.find_child(parent_id, remote_name, exclude_folders=True)

        existing_id: str | None = None
        if existing is not None and existing.get("mimeType") != FOLDER_MIME:
            rem_size = int(existing["size"]) if existing.get("size") is not None else -1
            rem_sha = str(existing.get("sha256Checksum") or existing.get("sha256") or "").lower()
            is_identical = (
                (source.size == 0 and rem_size == 0 and (not rem_sha or rem_sha == EMPTY_SHA256))
                or (source.size > 0 and rem_size == source.size and rem_sha == source.sha256)
            )
            if is_identical:
                return {
                    "status": "skipped",
                    "id": str(existing["id"]),
                    "name": remote_name,
                    "size": source.size,
                    "sha256": source.sha256,
                }
            existing_id = str(existing["id"])

        if source.size <= self.multipart_max_bytes:
            resp = self._upload_multipart(source, parent_id, remote_name, existing_id)
            print(
                f"[drive_sync] uploaded {rel_label or remote_name} ({fmt_bytes(source.size)})",
                flush=True,
            )
        else:
            resp = self._upload_resumable(
                source, parent_id, remote_name, existing_id, rel_label=rel_label or remote_name,
            )

        file_id, verified_size, verified_sha = self._verify_uploaded_response(
            resp,
            local_size=source.size,
            local_sha=source.sha256,
            remote_name=rel_label or remote_name,
        )
        return {
            "status": "uploaded",
            "id": file_id,
            "name": remote_name,
            "size": verified_size,
            "sha256": verified_sha,
        }

    def upload_bytes(
        self,
        data: bytes,
        *,
        parent_id: str,
        remote_name: str,
        rel_label: str = "",
        existing_item: dict[str, Any] | None = None,
        existing_checked: bool = False,
    ) -> dict[str, Any]:
        source = _UploadSource(
            path=None,
            data=data,
            size=len(data),
            sha256=hashlib.sha256(data).hexdigest(),
        )
        return self.upload_source(
            source,
            parent_id=parent_id,
            remote_name=remote_name,
            rel_label=rel_label,
            existing_item=existing_item,
            existing_checked=existing_checked,
        )


def collect_local_sync_files(
    local_dir: Path,
    *,
    skip_mutable: bool = False,
) -> list[tuple[Path, str]]:
    """Collect local files to upload, filtering temp artifacts, symlinks, and optional mutable files."""
    if not local_dir.is_dir():
        raise FileNotFoundError(f"Local source directory does not exist: {local_dir}")
    root_resolved = local_dir.resolve()
    collected: list[tuple[Path, str]] = []
    for path in sorted(local_dir.rglob("*")):
        rel = path.relative_to(local_dir).as_posix()
        if path.is_symlink():
            raise RuntimeError(f"Refusing to upload symlink {rel!r} inside {local_dir}")
        if not path.is_file():
            continue
        if not path.resolve().is_relative_to(root_resolved):
            raise RuntimeError(f"Refusing to upload path escaping source directory: {rel!r}")
        if is_excluded_local_file(rel):
            continue
        if skip_mutable and is_mutable_file(rel):
            continue
        collected.append((path, rel))
    return collected


def _split_rel_path(rel: str) -> tuple[tuple[str, ...], str]:
    clean = validate_subpath(rel)
    parts = clean.split("/")
    return tuple(parts[:-1]), parts[-1]


def _parse_manifest_payload(raw_bytes: bytes, *, source_label: str) -> dict[str, tuple[int, str]]:
    try:
        data = json.loads(raw_bytes.decode("utf-8"))
    except (UnicodeDecodeError, json.JSONDecodeError) as exc:
        raise RuntimeError(f"Corrupt {MANIFEST_FILENAME} at {source_label}: {exc}") from exc
    if not isinstance(data, dict) or not isinstance(data.get("files"), list):
        raise RuntimeError(f"Invalid {MANIFEST_FILENAME} schema at {source_label}")
    index: dict[str, tuple[int, str]] = {}
    for entry in data["files"]:
        if not isinstance(entry, dict) or "path" not in entry or "size" not in entry:
            raise RuntimeError(f"Malformed manifest entry in {MANIFEST_FILENAME}: {entry!r}")
        rel = validate_subpath(str(entry["path"]))
        size = int(entry["size"])
        sha = str(entry.get("sha256") or "").lower()
        index[rel] = (size, sha)
    return index


def _build_manifest_bytes(artifact: str, inventory: dict[str, tuple[int, str]]) -> bytes:
    payload = {
        "schema_version": MANIFEST_SCHEMA_VERSION,
        "artifact": artifact,
        "updated_at": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "files": [
            {"path": rel, "size": size, "sha256": sha}
            for rel, (size, sha) in sorted(inventory.items())
        ],
    }
    return (json.dumps(payload, indent=2, sort_keys=True) + "\n").encode("utf-8")


def sync_push(
    client: DriveV3Client,
    *,
    remote_prefix: str,
    artifact: str,
    src_dir: Path,
    skip_mutable: bool = False,
    transfers: int = 8,
    snapshot_mem_max_bytes: int = SNAPSHOT_MEM_MAX_BYTES,
    snapshot_temp_dir: Path | None = None,
) -> dict[str, Any]:
    """Push `src_dir` to Drive `<remote_prefix>/<artifact>` and write `.sync_manifest` LAST."""
    t0 = time.monotonic()
    prefix_parts = validate_remote_prefix(remote_prefix)
    clean_artifact = validate_artifact_path(artifact)
    root_parts = prefix_parts + clean_artifact.split("/")

    local_files = collect_local_sync_files(src_dir, skip_mutable=skip_mutable)

    # Sequentially pre-create artifact root + all required parent folders and pre-list
    # the existing remote tree ONCE BEFORE starting parallel uploads.
    artifact_id = client.ensure_folder_path(root_parts)
    existing_remote_tree = client.list_tree_files(artifact_id)
    existing_manifest_item = existing_remote_tree.pop(MANIFEST_FILENAME, None)

    needed_dirs = sorted({tuple()} | {_split_rel_path(rel)[0] for _, rel in local_files})
    dir_ids: dict[tuple[str, ...], str] = {tuple(): artifact_id}
    for rel_dir in needed_dirs:
        if rel_dir:
            dir_ids[rel_dir] = client.ensure_folder_path(root_parts + list(rel_dir))

    def _upload_one(local_path: Path, rel: str) -> dict[str, Any]:
        rel_dir, fname = _split_rel_path(rel)
        parent_id = dir_ids[rel_dir]
        existing = existing_remote_tree.get(rel)
        with snapshot_upload_source(
            local_path,
            rel,
            mem_max_bytes=snapshot_mem_max_bytes,
            temp_dir=snapshot_temp_dir,
        ) as source:
            rec = client.upload_source(
                source,
                parent_id=parent_id,
                remote_name=fname,
                rel_label=rel,
                existing_item=existing,
                existing_checked=True,
            )
        rec["rel_path"] = rel
        return rec

    results: list[dict[str, Any]] = []
    if local_files:
        max_workers = max(1, min(int(transfers), len(local_files)))
        with concurrent.futures.ThreadPoolExecutor(max_workers=max_workers) as pool:
            futures = [pool.submit(_upload_one, lp, rel) for lp, rel in local_files]
            for fut in futures:
                results.append(fut.result())

    # Build complete verified remote inventory (preserving unchanged remote files,
    # including previously pushed mutable files when --skip-mutable is set).
    inventory: dict[str, tuple[int, str]] = {}
    for rel, meta in existing_remote_tree.items():
        r_size = int(meta["size"])
        r_sha = str(meta["sha256"]).lower() or (EMPTY_SHA256 if r_size == 0 else "")
        inventory[rel] = (r_size, r_sha)
    for rec in results:
        inventory[rec["rel_path"]] = (int(rec["size"]), str(rec["sha256"]).lower())

    manifest_bytes = _build_manifest_bytes(clean_artifact, inventory)
    manifest_rec = client.upload_bytes(
        manifest_bytes,
        parent_id=artifact_id,
        remote_name=MANIFEST_FILENAME,
        rel_label=MANIFEST_FILENAME,
        existing_item=existing_manifest_item,
        existing_checked=True,
    )
    manifest_rec["rel_path"] = MANIFEST_FILENAME

    elapsed = time.monotonic() - t0
    uploaded_files = sum(1 for r in results if r["status"] == "uploaded")
    skipped_files = sum(1 for r in results if r["status"] == "skipped")
    uploaded_bytes = sum(int(r["size"]) for r in results if r["status"] == "uploaded")
    total_bytes = sum(int(r["size"]) for r in results)

    return {
        "operation": "push",
        "artifact": clean_artifact,
        "remote_root": "/".join(root_parts),
        "skip_mutable": bool(skip_mutable),
        "total_files": len(results),
        "uploaded_files": uploaded_files,
        "skipped_files": skipped_files,
        "manifest_entries": len(inventory),
        "manifest_status": manifest_rec["status"],
        "total_bytes": total_bytes,
        "uploaded_bytes": uploaded_bytes,
        "elapsed_s": round(elapsed, 3),
        "verified": True,
        "files": results,
    }


def _check_drive_vs_manifest_entry(
    rel: str,
    drive_size: int,
    drive_sha: str,
    manifest_size: int,
    manifest_sha: str,
) -> bool:
    if drive_size != manifest_size:
        return False
    if drive_size == 0:
        return (not drive_sha or drive_sha == EMPTY_SHA256) and (
            not manifest_sha or manifest_sha == EMPTY_SHA256
        )
    return bool(drive_sha) and drive_sha == manifest_sha


def sync_pull(
    client: DriveV3Client,
    *,
    remote_prefix: str,
    artifact: str,
    dest: Path,
    subpath: str | None = None,
    expected_sha256: str | None = None,
    strict_manifest: bool = False,
    allow_missing: bool = False,
    allow_fuse: bool = False,
    transfers: int = 8,
) -> dict[str, Any]:
    """Pull `<remote_prefix>/<artifact>` (or `--subpath`) from Drive with SHA-256 verification."""
    t0 = time.monotonic()
    prefix_parts = validate_remote_prefix(remote_prefix)
    clean_artifact = validate_artifact_path(artifact)
    clean_subpath = validate_subpath(subpath) if subpath else None
    guard_fuse_path(dest, allow_fuse=allow_fuse)

    exp_single_sha = expected_sha256.strip().lower() if expected_sha256 else None
    if exp_single_sha and len(exp_single_sha) != 64:
        raise ValueError(f"Invalid --expected-sha256 {expected_sha256!r}: expected 64 hex chars")

    root_parts = prefix_parts + clean_artifact.split("/")
    artifact_item = client.resolve_path_item(root_parts)
    if artifact_item is None or artifact_item.get("mimeType") != FOLDER_MIME:
        if allow_missing and clean_subpath is None:
            print(
                f"[drive_sync] Remote artifact {'/'.join(root_parts)} does not exist yet — starting fresh.",
                flush=True,
            )
            return {
                "operation": "pull",
                "artifact": clean_artifact,
                "remote_root": "/".join(root_parts),
                "dest": str(dest),
                "missing": True,
                "total_files": 0,
                "downloaded_files": 0,
                "skipped_files": 0,
                "total_bytes": 0,
                "warnings": [],
                "elapsed_s": round(time.monotonic() - t0, 3),
                "verified": True,
            }
        raise RuntimeError(f"Remote Drive artifact folder not found: {'/'.join(root_parts)}")

    artifact_id = str(artifact_item["id"])
    warnings: list[str] = []

    # Load remote manifest if present (NEVER written locally).
    manifest_map: dict[str, tuple[int, str]] | None = None
    manifest_item = client.find_child(artifact_id, MANIFEST_FILENAME, exclude_folders=True)
    if manifest_item is not None:
        raw_mf = client.download_bytes(str(manifest_item["id"]))
        manifest_map = _parse_manifest_payload(raw_mf, source_label="/".join(root_parts))

    if clean_subpath is not None:
        sub_parts = clean_subpath.split("/")
        sub_item = client.resolve_path_item(sub_parts, start_id=artifact_id)
        if sub_item is None:
            raise RuntimeError(
                f"Remote Drive subpath not found: {'/'.join(root_parts)}/{clean_subpath}"
            )
        if sub_item.get("mimeType") != FOLDER_MIME:
            # Single-file subpath pull.
            rem_size = int(sub_item["size"]) if sub_item.get("size") is not None else 0
            rem_sha = str(sub_item.get("sha256Checksum") or "").lower()
            if strict_manifest:
                if manifest_map is None:
                    raise RuntimeError(
                        f"--strict-manifest requested, but {MANIFEST_FILENAME} is missing in "
                        f"{'/'.join(root_parts)}"
                    )
                if clean_subpath not in manifest_map:
                    raise RuntimeError(
                        f"--strict-manifest requested, but {clean_subpath!r} is not listed in "
                        f"{MANIFEST_FILENAME}"
                    )
                m_size, m_sha = manifest_map[clean_subpath]
                if not _check_drive_vs_manifest_entry(clean_subpath, rem_size, rem_sha, m_size, m_sha):
                    raise RuntimeError(
                        f"Manifest mismatch for {clean_subpath}: "
                        f"drive=({rem_size}, {rem_sha}) manifest=({m_size}, {m_sha})"
                    )
            if exp_single_sha and rem_sha and rem_sha != exp_single_sha:
                raise RuntimeError(
                    f"Remote SHA-256 mismatch for {clean_subpath}: "
                    f"expected={exp_single_sha} remote={rem_sha}"
                )
            target_sha = exp_single_sha or rem_sha
            if dest.is_dir():
                remote_fname = str(sub_item["name"])
                _validate_clean_posix_segments(
                    remote_fname,
                    label="remote Drive filename",
                    min_segments=1,
                    max_segments=1,
                )
                dst_file = dest / remote_fname
            else:
                dst_file = dest
            written, actual_sha, skipped = client.download_file(
                str(sub_item["id"]),
                dst_file,
                expected_size=rem_size,
                expected_sha256=target_sha,
            )
            if exp_single_sha and actual_sha != exp_single_sha:
                raise RuntimeError(
                    f"Downloaded SHA-256 mismatch for {clean_subpath}: "
                    f"expected={exp_single_sha} actual={actual_sha}"
                )
            print(
                f"[drive_sync] {'cached' if skipped else 'pulled'} {clean_subpath} "
                f"-> {dst_file} ({fmt_bytes(written)})",
                flush=True,
            )
            return {
                "operation": "pull",
                "artifact": clean_artifact,
                "subpath": clean_subpath,
                "remote_root": "/".join(root_parts),
                "dest": str(dst_file),
                "total_files": 1,
                "downloaded_files": 0 if skipped else 1,
                "skipped_files": 1 if skipped else 0,
                "total_bytes": written,
                "sha256": actual_sha,
                "warnings": warnings,
                "elapsed_s": round(time.monotonic() - t0, 3),
                "verified": True,
            }

        # Subdirectory pull.
        if exp_single_sha is not None:
            raise ValueError(
                "--expected-sha256 requires --subpath targeting a single file, not a directory."
            )
        remote_files = client.list_tree_files(str(sub_item["id"]))
        remote_files.pop(MANIFEST_FILENAME, None)
        scoped_manifest: dict[str, tuple[int, str]] | None = None
        if manifest_map is not None:
            sub_pref = f"{clean_subpath}/"
            scoped_manifest = {
                rel[len(sub_pref) :]: meta
                for rel, meta in manifest_map.items()
                if rel.startswith(sub_pref)
            }
    else:
        if exp_single_sha is not None:
            raise ValueError("--expected-sha256 requires --subpath targeting a single file.")
        remote_files = client.list_tree_files(artifact_id)
        remote_files.pop(MANIFEST_FILENAME, None)
        scoped_manifest = manifest_map

    if strict_manifest and scoped_manifest is None:
        raise RuntimeError(
            f"--strict-manifest requested, but {MANIFEST_FILENAME} is missing in "
            f"{'/'.join(root_parts)}"
        )

    # Cross-check remote files against manifest (decoupled by default, strict if requested).
    if scoped_manifest is not None:
        missing_in_drive = sorted(rel for rel in scoped_manifest if rel not in remote_files)
        if missing_in_drive:
            raise RuntimeError(
                f"Drive is missing {len(missing_in_drive)} file(s) listed in "
                f"{MANIFEST_FILENAME}: {missing_in_drive[:5]}"
            )
        for rel, (m_size, m_sha) in sorted(scoped_manifest.items()):
            rm = remote_files[rel]
            if not _check_drive_vs_manifest_entry(rel, rm["size"], rm["sha256"], m_size, m_sha):
                if not strict_manifest:
                    msg = (
                        f"File {rel!r} differs from {MANIFEST_FILENAME} (likely interrupted push); "
                        "downloading and verifying against Drive authoritative sha256Checksum."
                    )
                    warnings.append(msg)
                    print(f"[drive_sync] WARNING: {msg}", file=sys.stderr, flush=True)
                else:
                    raise RuntimeError(
                        f"Manifest mismatch for {rel}: "
                        f"drive=({rm['size']}, {rm['sha256']}) manifest=({m_size}, {m_sha})"
                    )

        extra_in_drive = sorted(rel for rel in remote_files if rel not in scoped_manifest)
        if extra_in_drive:
            if strict_manifest:
                raise RuntimeError(
                    f"Drive contains {len(extra_in_drive)} unmanifested file(s) under "
                    f"--strict-manifest: {extra_in_drive[:5]}"
                )
            msg = (
                f"{len(extra_in_drive)} file(s) on Drive are newer than {MANIFEST_FILENAME} "
                f"({extra_in_drive[:5]}); downloading and verifying against Drive checksums."
            )
            warnings.append(msg)
            print(f"[drive_sync] WARNING: {msg}", file=sys.stderr, flush=True)

    dest.mkdir(parents=True, exist_ok=True)
    dest_resolved = dest.resolve()
    jobs: list[tuple[str, str, Path, int, str]] = []
    for rel, rm in sorted(remote_files.items()):
        clean_rel = validate_subpath(rel)
        dst_fp = (dest_resolved / clean_rel).resolve()
        if not dst_fp.is_relative_to(dest_resolved):
            raise RuntimeError(f"Refusing path traversal outside destination for remote path {rel!r}")
        jobs.append((clean_rel, rm["id"], dest / clean_rel, int(rm["size"]), str(rm["sha256"]).lower()))

    downloaded_files = 0
    skipped_files = 0
    total_bytes = 0

    def _download_one(rel: str, fid: str, dst_fp: Path, exp_sz: int, exp_sha: str) -> tuple[str, int, bool]:
        written, _sha, skipped = client.download_file(
            fid,
            dst_fp,
            expected_size=exp_sz,
            expected_sha256=exp_sha,
        )
        print(
            f"[drive_sync] {'cached' if skipped else 'pulled'} {rel} ({fmt_bytes(written)})",
            flush=True,
        )
        return rel, written, skipped

    if jobs:
        max_workers = max(1, min(int(transfers), len(jobs)))
        with concurrent.futures.ThreadPoolExecutor(max_workers=max_workers) as pool:
            futures = [
                pool.submit(_download_one, rel, fid, dst_fp, exp_sz, exp_sha)
                for rel, fid, dst_fp, exp_sz, exp_sha in jobs
            ]
            for fut in futures:
                _rel, written, skipped = fut.result()
                total_bytes += written
                if skipped:
                    skipped_files += 1
                else:
                    downloaded_files += 1

    return {
        "operation": "pull",
        "artifact": clean_artifact,
        "subpath": clean_subpath,
        "remote_root": "/".join(root_parts),
        "dest": str(dest),
        "missing": False,
        "total_files": len(jobs),
        "downloaded_files": downloaded_files,
        "skipped_files": skipped_files,
        "total_bytes": total_bytes,
        "warnings": warnings,
        "elapsed_s": round(time.monotonic() - t0, 3),
        "verified": True,
    }


def sync_verify(
    client: DriveV3Client,
    *,
    remote_prefix: str,
    artifact: str,
    local_dir: Path | None = None,
) -> dict[str, Any]:
    """Enforce strict equality between Drive inventory, `.sync_manifest`, and optional local dir."""
    prefix_parts = validate_remote_prefix(remote_prefix)
    clean_artifact = validate_artifact_path(artifact)
    root_parts = prefix_parts + clean_artifact.split("/")

    artifact_item = client.resolve_path_item(root_parts)
    if artifact_item is None or artifact_item.get("mimeType") != FOLDER_MIME:
        raise RuntimeError(f"Remote Drive artifact folder not found: {'/'.join(root_parts)}")

    artifact_id = str(artifact_item["id"])
    remote_files = client.list_tree_files(artifact_id)
    manifest_meta = remote_files.pop(MANIFEST_FILENAME, None)
    if manifest_meta is None:
        raise RuntimeError(f"Missing {MANIFEST_FILENAME} in remote artifact {'/'.join(root_parts)}")

    raw_mf = client.download_bytes(str(manifest_meta["id"]))
    manifest_map = _parse_manifest_payload(raw_mf, source_label="/".join(root_parts))

    missing_remote = sorted(rel for rel in manifest_map if rel not in remote_files)
    extra_remote = sorted(rel for rel in remote_files if rel not in manifest_map)
    mismatches: list[str] = []

    for rel, (m_size, m_sha) in sorted(manifest_map.items()):
        if rel not in remote_files:
            continue
        rm = remote_files[rel]
        if not _check_drive_vs_manifest_entry(rel, rm["size"], rm["sha256"], m_size, m_sha):
            mismatches.append(
                f"remote:{rel} drive=({rm['size']},{rm['sha256']}) manifest=({m_size},{m_sha})"
            )

    local_checked = 0
    if local_dir is not None:
        for rel, (m_size, m_sha) in sorted(manifest_map.items()):
            fp = local_dir / rel
            if not fp.is_file():
                mismatches.append(f"local_missing:{rel}")
                continue
            l_size, l_sha = sha256_file(fp)
            local_checked += 1
            if l_size != m_size or (m_size > 0 and l_sha != m_sha):
                mismatches.append(
                    f"local:{rel} local=({l_size},{l_sha}) manifest=({m_size},{m_sha})"
                )

    if missing_remote or extra_remote or mismatches:
        raise RuntimeError(
            f"Strict verify FAILED for {clean_artifact}: "
            f"missing_remote={missing_remote[:5]} extra_remote={extra_remote[:5]} "
            f"mismatches={mismatches[:5]}"
        )

    total_bytes = sum(size for size, _ in manifest_map.values())
    return {
        "operation": "verify",
        "artifact": clean_artifact,
        "remote_root": "/".join(root_parts),
        "verified_files": len(manifest_map),
        "local_checked": local_checked,
        "total_bytes": total_bytes,
        "verified": True,
    }


def sync_list(
    client: DriveV3Client,
    *,
    remote_prefix: str,
    artifact: str | None = None,
) -> dict[str, Any]:
    """List artifacts under `<remote_prefix>` or files inside `<remote_prefix>/<artifact>`."""
    prefix_parts = validate_remote_prefix(remote_prefix)
    if artifact is not None:
        clean_artifact = validate_artifact_path(artifact)
        target_parts = prefix_parts + clean_artifact.split("/")
        item = client.resolve_path_item(target_parts)
        if item is None or item.get("mimeType") != FOLDER_MIME:
            raise RuntimeError(f"Remote Drive folder not found: {'/'.join(target_parts)}")
        files = client.list_tree_files(str(item["id"]))
        return {
            "operation": "list",
            "remote_root": "/".join(target_parts),
            "files": [
                {"path": rel, "size": meta["size"], "sha256": meta["sha256"]}
                for rel, meta in sorted(files.items())
            ],
        }

    root_item = client.resolve_path_item(prefix_parts)
    if root_item is None or root_item.get("mimeType") != FOLDER_MIME:
        return {"operation": "list", "remote_root": "/".join(prefix_parts), "entries": []}
    children = client.list_children(str(root_item["id"]))
    entries = sorted(
        (
            {
                "name": str(ch["name"]),
                "is_folder": ch.get("mimeType") == FOLDER_MIME,
                "size": int(ch.get("size", 0)) if ch.get("size") is not None else 0,
                "modifiedTime": str(ch.get("modifiedTime") or ""),
            }
            for ch in children
        ),
        key=lambda e: e["name"],
    )
    return {
        "operation": "list",
        "remote_root": "/".join(prefix_parts),
        "entries": entries,
    }


def _resolve_token_for_command(args: argparse.Namespace, *, vm_mode: bool) -> dict[str, str]:
    token_file = Path(args.token_file) if getattr(args, "token_file", None) else None
    token_stdin = bool(getattr(args, "token_stdin", False))
    keep_token_file = bool(getattr(args, "keep_token_file", False))
    if vm_mode:
        if token_file is None and not token_stdin:
            token_file = Path(REMOTE_TOKEN_TMP)
        return load_ephemeral_token(
            token_file,
            token_stdin=token_stdin,
            keep_token_file=keep_token_file,
        )
    if token_file is not None or token_stdin:
        return load_ephemeral_token(
            token_file,
            token_stdin=token_stdin,
            keep_token_file=keep_token_file,
        )
    ephemeral, _scope = extract_local_ephemeral_token(args.rclone_remote)
    return ephemeral


def _write_json_report(path_arg: str | None, summary: dict[str, Any]) -> None:
    if path_arg is None:
        return
    out_path = Path(path_arg)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(json.dumps(summary, indent=2, sort_keys=True) + "\n", encoding="utf-8")


def _add_common_args(parser: argparse.ArgumentParser, *, vm_mode: bool) -> None:
    parser.add_argument(
        "--remote-prefix",
        default=DEFAULT_REMOTE_PREFIX,
        help=f"Top-level Drive folder prefix (default: {DEFAULT_REMOTE_PREFIX})",
    )
    if not vm_mode:
        parser.add_argument(
            "--rclone-remote",
            default=DEFAULT_RCLONE_REMOTE,
            help=f"Local Mac rclone remote name for ephemeral token refresh (default: {DEFAULT_RCLONE_REMOTE})",
        )
    parser.add_argument(
        "--token-file",
        default=None,
        help=(
            "Path to ephemeral access-token JSON (scrubbed & unlinked immediately before HTTP calls; "
            f"defaults to {REMOTE_TOKEN_TMP} on VM commands unless --token-stdin is set)"
        ),
    )
    parser.add_argument(
        "--token-stdin",
        action="store_true",
        help="Read ephemeral access-token JSON from stdin",
    )
    parser.add_argument(
        "--keep-token-file",
        action="store_true",
        help="Do not delete --token-file after reading (debugging only)",
    )
    parser.add_argument("--api-base", default=DRIVE_API_V3, help=argparse.SUPPRESS)
    parser.add_argument("--upload-base", default=DRIVE_UPLOAD_V3, help=argparse.SUPPRESS)
    parser.add_argument("--backoff-scale", type=float, default=1.0, help=argparse.SUPPRESS)


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description=(
            "Pure-Python Google Drive v3 sync for Mage Knight RL "
            "(zero FUSE mounts, zero VM rclone, zero persisted VM credentials)."
        )
    )
    sub = parser.add_subparsers(dest="command", required=True)

    for cmd_name, vm_mode in (("push", False), ("vm-push", True)):
        p = sub.add_parser(cmd_name, help=f"Upload local artifact directory to Drive ({cmd_name})")
        p.add_argument("--artifact", required=True, help="Relative artifact path (1-3 segments)")
        p.add_argument("--src", required=True, help="Local source directory to upload")
        p.add_argument(
            "--skip-mutable",
            action="store_true",
            help="Skip mutable files (*.ndjson, events.out.tfevents.*, run_config.json) for fast checkpoint pushes",
        )
        p.add_argument("--transfers", type=int, default=8, help="Parallel transfer workers (default: 8)")
        p.add_argument("--json-report", default=None, help="Optional path to write JSON sync summary")
        if vm_mode:
            p.add_argument("--lock-file", default=SYNC_LOCK_PATH, help=argparse.SUPPRESS)
        _add_common_args(p, vm_mode=vm_mode)

    for cmd_name, vm_mode in (("pull", False), ("vm-pull", True)):
        p = sub.add_parser(cmd_name, help=f"Download artifact (or --subpath) from Drive ({cmd_name})")
        p.add_argument("--artifact", required=True, help="Relative artifact path (1-3 segments)")
        p.add_argument("--dest", required=True, help="Local destination directory (or file path for single-file --subpath)")
        p.add_argument("--subpath", default=None, help="Optional relative file or subdir inside --artifact")
        p.add_argument("--expected-sha256", default=None, help="Optional expected SHA-256 hex digest for single-file --subpath")
        p.add_argument("--strict-manifest", action="store_true", help="Fail if Drive files differ from or exceed .sync_manifest.sha256.json")
        p.add_argument("--allow-missing", action="store_true", help="Succeed cleanly when remote artifact folder does not exist yet")
        p.add_argument("--allow-fuse", action="store_true", help="Allow syncing into /content/drive FUSE mount (discouraged)")
        p.add_argument("--transfers", type=int, default=8, help="Parallel transfer workers (default: 8)")
        p.add_argument("--json-report", default=None, help="Optional path to write JSON sync summary")
        if vm_mode:
            p.add_argument("--lock-file", default=SYNC_LOCK_PATH, help=argparse.SUPPRESS)
        _add_common_args(p, vm_mode=vm_mode)

    p_list = sub.add_parser("list", help="List artifacts or files on Google Drive")
    p_list.add_argument("--artifact", default=None, help="Optional artifact path to list files within")
    p_list.add_argument("--json", action="store_true", dest="as_json", help="Print JSON output")
    _add_common_args(p_list, vm_mode=False)

    p_verify = sub.add_parser("verify", help="Strictly verify remote artifact against .sync_manifest.sha256.json")
    p_verify.add_argument("--artifact", required=True, help="Relative artifact path (1-3 segments)")
    p_verify.add_argument("--local-dir", default=None, help="Optional local directory to verify against manifest too")
    p_verify.add_argument("--json-report", default=None, help="Optional path to write JSON verify summary")
    _add_common_args(p_verify, vm_mode=False)

    return parser


def main(argv: Sequence[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(list(argv) if argv is not None else None)
    vm_mode = args.command in ("vm-push", "vm-pull")

    # Reject FUSE destinations before making any network calls (scrubbing any VM token file).
    if args.command in ("pull", "vm-pull"):
        try:
            guard_fuse_path(Path(args.dest), allow_fuse=args.allow_fuse)
        except RuntimeError as exc:
            if vm_mode and not args.keep_token_file:
                if args.token_file:
                    scrub_and_unlink(Path(args.token_file))
                elif not args.token_stdin:
                    scrub_and_unlink(Path(REMOTE_TOKEN_TMP))
            print(f"error: {exc}", file=sys.stderr, flush=True)
            return 2

    token: dict[str, str] | None = None
    client: DriveV3Client | None = None
    try:
        token = _resolve_token_for_command(args, vm_mode=vm_mode)
        client = DriveV3Client(
            access_token=token["access_token"],
            api_base=args.api_base,
            upload_base=args.upload_base,
            backoff_scale=args.backoff_scale,
        )

        lock_ctx: contextlib.AbstractContextManager[None] = (
            acquire_sync_lock(Path(args.lock_file)) if vm_mode else contextlib.nullcontext()
        )
        with lock_ctx:
            if args.command in ("push", "vm-push"):
                summary = sync_push(
                    client,
                    remote_prefix=args.remote_prefix,
                    artifact=args.artifact,
                    src_dir=Path(args.src),
                    skip_mutable=args.skip_mutable,
                    transfers=args.transfers,
                )
                print(
                    f"[drive_sync] push verified: artifact={summary['artifact']} "
                    f"uploaded={summary['uploaded_files']} skipped={summary['skipped_files']} "
                    f"manifest_entries={summary['manifest_entries']} "
                    f"bytes={fmt_bytes(summary['uploaded_bytes'])}/{fmt_bytes(summary['total_bytes'])} "
                    f"elapsed={summary['elapsed_s']:.2f}s",
                    flush=True,
                )
                _write_json_report(args.json_report, summary)
            elif args.command in ("pull", "vm-pull"):
                summary = sync_pull(
                    client,
                    remote_prefix=args.remote_prefix,
                    artifact=args.artifact,
                    dest=Path(args.dest),
                    subpath=args.subpath,
                    expected_sha256=args.expected_sha256,
                    strict_manifest=args.strict_manifest,
                    allow_missing=args.allow_missing,
                    allow_fuse=args.allow_fuse,
                    transfers=args.transfers,
                )
                if not summary.get("missing"):
                    print(
                        f"[drive_sync] pull verified: artifact={summary['artifact']} "
                        f"downloaded={summary['downloaded_files']} skipped={summary['skipped_files']} "
                        f"bytes={fmt_bytes(summary['total_bytes'])} elapsed={summary['elapsed_s']:.2f}s",
                        flush=True,
                    )
                _write_json_report(args.json_report, summary)
            elif args.command == "verify":
                summary = sync_verify(
                    client,
                    remote_prefix=args.remote_prefix,
                    artifact=args.artifact,
                    local_dir=Path(args.local_dir) if args.local_dir else None,
                )
                print(
                    f"[drive_sync] verify OK: artifact={summary['artifact']} "
                    f"files={summary['verified_files']} bytes={fmt_bytes(summary['total_bytes'])}",
                    flush=True,
                )
                _write_json_report(args.json_report, summary)
            elif args.command == "list":
                summary = sync_list(
                    client,
                    remote_prefix=args.remote_prefix,
                    artifact=args.artifact,
                )
                if args.as_json:
                    print(json.dumps(summary, indent=2, sort_keys=True), flush=True)
                elif "files" in summary:
                    for item in summary["files"]:
                        print(f"{item['path']}\t{item['size']}\t{item['sha256']}", flush=True)
                else:
                    for entry in summary["entries"]:
                        kind = "dir" if entry["is_folder"] else "file"
                        print(f"[{kind}] {entry['name']}", flush=True)

        if vm_mode:
            extra_paths = (
                [Path(args.token_file)]
                if args.token_file and not args.keep_token_file
                else None
            )
            residual_files, residual_env = audit_zero_credential_residue(extra_paths)
            if residual_files or residual_env:
                raise RuntimeError(
                    f"Residual credentials detected on VM: files={residual_files}, env={residual_env}"
                )
        return 0
    except DriveAuthExpiredError as exc:
        print(f"error: {exc}", file=sys.stderr, flush=True)
        return EXIT_AUTH_EXPIRED
    except (ValueError, FileNotFoundError, RuntimeError) as exc:
        print(f"error: {exc}", file=sys.stderr, flush=True)
        return 1
    finally:
        if client is not None:
            client.close()
        if token is not None:
            token["access_token"] = ""
            token.clear()


if __name__ == "__main__":
    raise SystemExit(main())
