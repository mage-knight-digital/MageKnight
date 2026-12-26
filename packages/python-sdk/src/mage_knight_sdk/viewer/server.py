"""Flask server for sim artifact viewer: list artifacts, prepare NDJSON index, serve slices."""

from __future__ import annotations

import logging
import threading
from pathlib import Path

from flask import Flask, jsonify, request, send_from_directory
from werkzeug.exceptions import NotFound
from werkzeug.security import safe_join

from .ndjson_index import (
    build_ndjson_and_index,
    build_ndjson_from_message_log,
    count_entries,
    read_slice,
)
from .replay_converter import (
    convert_replay_to_artifact,
    detect_format,
    is_valid_converted_artifact,
)
from .states_index import (
    build_states_ndjson,
    read_state_at_step,
    read_states_index_meta,
)

# Artifacts dir relative to package (python-sdk/sim-artifacts)
VIEWER_DIR = Path(__file__).resolve().parent
PKG_ROOT = VIEWER_DIR.parent.parent.parent
ARTIFACTS_DIR = PKG_ROOT / "sim-artifacts"

VIEWER_CACHE_DIR = ".viewer-cache"


def _safe_artifact_path(root: Path, name: str) -> Path | None:
    """Return the resolved path for an artifact name, or None if it escapes root.

    Uses werkzeug.security.safe_join (a known path-traversal sanitizer) after
    stripping all directory components from name, so '../../etc/passwd' reduces
    to 'passwd' before the join is attempted.
    """
    safe_name = Path(name).name  # discard any directory components
    if not safe_name or safe_name.startswith("."):
        return None
    try:
        return Path(safe_join(str(root.resolve()), safe_name))
    except NotFound:
        return None


def _safe_unlink(path: Path) -> bool:
    """Remove path if present, returning False on filesystem errors."""
    try:
        path.unlink(missing_ok=True)
        return True
    except OSError:
        logging.warning("Could not remove %s", path)
        return False


def _has_valid_replay_cache(root: Path, json_path: Path) -> bool:
    """Return True unless json_path is a replay lacking a valid converted cache artifact."""
    try:
        fmt = detect_format(json_path)
    except (OSError, UnicodeDecodeError):
        return False
    if fmt != "replay":
        return True
    cache_artifact = root / VIEWER_CACHE_DIR / json_path.name
    return cache_artifact.is_file() and is_valid_converted_artifact(
        cache_artifact, replay_path=json_path
    )


def _has_ready_states(states_path: Path, states_index_path: Path) -> bool:
    """Return True when both states NDJSON and its finalized index metadata are valid."""
    return states_path.is_file() and read_states_index_meta(states_index_path) is not None


def create_app(artifacts_dir: Path | None = None) -> Flask:
    root = artifacts_dir or ARTIFACTS_DIR
    app = Flask(__name__, static_folder=VIEWER_DIR / "static", static_url_path="")

    # Per-app build state: artifact name -> "building" | "error" | total_count
    build_status: dict[str, str | int] = {}
    states_building: set[str] = set()
    build_lock = threading.Lock()
    # Maps replay filename -> converted artifact path (so states are built from
    # the full artifact, not the lightweight replay).
    effective_json: dict[str, Path] = {}

    @app.route("/")
    def index():
        return send_from_directory(app.static_folder, "index.html")

    @app.route("/api/artifacts")
    def list_artifacts():
        if not root.exists():
            return jsonify({"artifacts": []})
        files = sorted(
            p for p in root.iterdir()
            if p.suffix == ".json"
            and p.name != "fuzz-analysis-details.json"
            and not p.name.endswith(".artifact.json")
            and p.parent.name != VIEWER_CACHE_DIR
        )
        with build_lock:
            building_artifacts = {k for k, v in build_status.items() if v == "building"}
            building_states = set(states_building)
        artifacts = []
        for p in files:
            ndjson_path = p.with_suffix(p.suffix + ".ndjson")
            index_path = p.with_suffix(p.suffix + ".ndjson.idx")
            states_path = p.with_suffix(p.suffix + ".states.ndjson")
            states_index_path = p.with_suffix(p.suffix + ".states.ndjson.idx")
            total = (
                count_entries(index_path)
                if p.name not in building_artifacts
                and ndjson_path.is_file()
                and _has_valid_replay_cache(root, p)
                else None
            )
            is_ready = total is not None
            artifacts.append({
                "name": p.name,
                "size": p.stat().st_size,
                "total": total,
                "ready": is_ready,
                "hasStates": (
                    is_ready
                    and p.name not in building_states
                    and _has_ready_states(states_path, states_index_path)
                ),
            })
        return jsonify({"artifacts": artifacts})

    @app.route("/api/artifacts/<path:name>/prepare", methods=["POST"])
    def prepare(name: str):
        json_path = _safe_artifact_path(root, name)
        if json_path is None or not json_path.is_file() or json_path.suffix != ".json":
            return jsonify({"error": "not found"}), 404
        artifact_key = json_path.name
        ndjson_path = json_path.with_suffix(json_path.suffix + ".ndjson")
        index_path = json_path.with_suffix(json_path.suffix + ".ndjson.idx")
        states_path = json_path.with_suffix(json_path.suffix + ".states.ndjson")
        states_index_path = json_path.with_suffix(json_path.suffix + ".states.ndjson.idx")
        rebuild_states = request.args.get("rebuild_states", "").lower() in ("1", "true", "yes")

        def _ensure_replay_artifact() -> Path | None:
            cache_artifact = root / VIEWER_CACHE_DIR / artifact_key
            if cache_artifact.is_file() and not is_valid_converted_artifact(
                cache_artifact, replay_path=json_path
            ):
                if not _safe_unlink(cache_artifact):
                    return None
            if not cache_artifact.is_file():
                if not convert_replay_to_artifact(json_path, cache_artifact):
                    return None
            with build_lock:
                effective_json[artifact_key] = cache_artifact
            return cache_artifact

        def _resolve_effective_json() -> Path | None:
            """Return the artifact path to use for state building (may differ from json_path for replays)."""
            with build_lock:
                cached = effective_json.get(artifact_key)
            if (
                cached is not None
                and cached.is_file()
                and is_valid_converted_artifact(cached, replay_path=json_path)
            ):
                return cached
            if detect_format(json_path) == "replay":
                return _ensure_replay_artifact()
            return json_path

        def do_build_states_only():
            import ijson

            effective: Path | None = None
            try:
                effective = _resolve_effective_json()
                if effective is None:
                    logging.warning("Could not resolve converted artifact for %s", artifact_key)
                    return
                total_for_states = count_entries(index_path)
                build_states_ndjson(
                    effective, states_path, states_index_path,
                    action_trace_total=total_for_states,
                )
                with build_lock:
                    if build_status.get(artifact_key) == "error":
                        build_status[artifact_key] = total_for_states
            except (ijson.JSONError, AttributeError, TypeError, ValueError):
                logging.exception("Failed to parse artifact while building states ndjson")
                cache_artifact = root / VIEWER_CACHE_DIR / artifact_key
                used_cache = effective is not None and effective == cache_artifact
                if used_cache:
                    _safe_unlink(cache_artifact)
                for partial in (states_path, states_index_path):
                    _safe_unlink(partial)
                if used_cache:
                    with build_lock:
                        effective_json.pop(artifact_key, None)
                        build_status[artifact_key] = "error"
            except Exception:
                logging.exception("Failed to build states ndjson")
                for partial in (states_path, states_index_path):
                    _safe_unlink(partial)
            finally:
                with build_lock:
                    states_building.discard(artifact_key)

        def do_build():
            converted_artifact_path: Path | None = None
            try:
                fmt = detect_format(json_path)

                if fmt == "replay":
                    artifact_path = _ensure_replay_artifact()
                    if artifact_path is None:
                        with build_lock:
                            build_status[artifact_key] = "error"
                        return
                    converted_artifact_path = artifact_path
                    # Build step index from artifact's messageLog
                    total = build_ndjson_from_message_log(artifact_path, ndjson_path, index_path)
                    # Build state index from the artifact
                    build_states_ndjson(
                        artifact_path, states_path, states_index_path,
                        action_trace_total=total,
                    )

                elif fmt == "artifact_no_trace":
                    # Artifact with messageLog but no actionTrace
                    total = build_ndjson_from_message_log(json_path, ndjson_path, index_path)
                    build_states_ndjson(
                        json_path, states_path, states_index_path,
                        action_trace_total=total,
                    )

                else:
                    # Old-style artifact with actionTrace
                    total = build_ndjson_and_index(json_path, ndjson_path, index_path)
                    build_states_ndjson(
                        json_path, states_path, states_index_path,
                        action_trace_total=total,
                    )

                with build_lock:
                    build_status[artifact_key] = total
            except Exception:
                logging.exception("Failed to prepare artifact %s", artifact_key)
                if converted_artifact_path is not None:
                    _safe_unlink(converted_artifact_path)
                for partial in (ndjson_path, index_path, states_path, states_index_path):
                    _safe_unlink(partial)
                with build_lock:
                    if converted_artifact_path is not None:
                        effective_json.pop(artifact_key, None)
                    build_status[artifact_key] = "error"

        with build_lock:
            if build_status.get(artifact_key) == "building":
                return jsonify({"status": "building"})
            total = count_entries(index_path) if ndjson_path.is_file() else None
            if total is None and artifact_key in states_building:
                return jsonify({"status": "building"})
            if total is not None:
                if _has_valid_replay_cache(root, json_path):
                    if artifact_key in states_building:
                        return jsonify({
                            "total": total,
                            "status": "ready",
                            "hasStates": False,
                        })
                    if rebuild_states or not _has_ready_states(states_path, states_index_path):
                        if rebuild_states:
                            _safe_unlink(states_path)
                            _safe_unlink(states_index_path)
                        states_building.add(artifact_key)
                        try:
                            threading.Thread(target=do_build_states_only, daemon=True).start()
                        except RuntimeError:
                            states_building.discard(artifact_key)
                            raise
                        return jsonify({
                            "total": total,
                            "status": "ready",
                            "hasStates": False,
                        })
                    return jsonify({"total": total, "status": "ready", "hasStates": True})
                for stale in (ndjson_path, index_path, states_path, states_index_path):
                    _safe_unlink(stale)
            build_status[artifact_key] = "building"
            try:
                threading.Thread(target=do_build, daemon=True).start()
            except RuntimeError:
                build_status.pop(artifact_key, None)
                raise
            return jsonify({"status": "building"})

    @app.route("/api/artifacts/<path:name>/status")
    def status(name: str):
        json_path = _safe_artifact_path(root, name)
        if json_path is None:
            return jsonify({"error": "not found"}), 404
        artifact_key = json_path.name
        ndjson_path = json_path.with_suffix(json_path.suffix + ".ndjson")
        index_path = json_path.with_suffix(json_path.suffix + ".ndjson.idx")
        with build_lock:
            st = build_status.get(artifact_key)
            is_building_states = artifact_key in states_building
        if st == "building":
            return jsonify({"status": "building"})
        if st == "error":
            return jsonify({"status": "error"})
        total = count_entries(index_path) if ndjson_path.is_file() else None
        if total is not None and _has_valid_replay_cache(root, json_path):
            states_path = json_path.with_suffix(json_path.suffix + ".states.ndjson")
            states_index_path = json_path.with_suffix(json_path.suffix + ".states.ndjson.idx")
            return jsonify({
                "total": total,
                "status": "ready",
                "hasStates": (
                    not is_building_states
                    and _has_ready_states(states_path, states_index_path)
                ),
            })
        return jsonify({"status": "none"})

    @app.route("/api/artifacts/<path:name>/entries")
    def entries(name: str):
        json_path = _safe_artifact_path(root, name)
        if json_path is None:
            return jsonify({"error": "not found"}), 404
        ndjson_path = json_path.with_suffix(json_path.suffix + ".ndjson")
        index_path = json_path.with_suffix(json_path.suffix + ".ndjson.idx")
        with build_lock:
            is_building = build_status.get(json_path.name) == "building"
        if is_building or not ndjson_path.is_file() or count_entries(index_path) is None:
            return jsonify({"error": "not prepared"}), 400
        try:
            offset = int(request.args.get("offset", 0))
            limit = min(int(request.args.get("limit", 100)), 500)
        except ValueError:
            return jsonify({"error": "invalid offset/limit"}), 400
        if offset < 0 or limit < 1:
            return jsonify({"error": "invalid offset/limit"}), 400
        try:
            items = read_slice(ndjson_path, index_path, offset, limit)
        except FileNotFoundError:
            return jsonify({"error": "not prepared"}), 400
        return jsonify({"entries": items, "offset": offset})

    @app.route("/api/artifacts/<path:name>/state")
    def state_at_step(name: str):
        json_path = _safe_artifact_path(root, name)
        if json_path is None:
            return jsonify({"error": "not found"}), 404
        artifact_key = json_path.name
        states_path = json_path.with_suffix(json_path.suffix + ".states.ndjson")
        states_index_path = json_path.with_suffix(json_path.suffix + ".states.ndjson.idx")

        def _is_states_unready() -> bool:
            with build_lock:
                if (
                    build_status.get(artifact_key) == "building"
                    or artifact_key in states_building
                ):
                    return True
            return not _has_ready_states(states_path, states_index_path)

        if _is_states_unready():
            return jsonify({"error": "states not prepared"}), 400
        try:
            step = int(request.args.get("step", 0))
        except ValueError:
            return jsonify({"error": "invalid step"}), 400
        if step < 0:
            return jsonify({"error": "invalid step"}), 400
        updates = read_state_at_step(states_path, states_index_path, step)
        if updates is None:
            if _is_states_unready():
                return jsonify({"error": "states not prepared"}), 400
            # Retry once in case an atomic publication finished between readiness and read.
            updates = read_state_at_step(states_path, states_index_path, step)
            if updates is None:
                if _is_states_unready():
                    return jsonify({"error": "states not prepared"}), 400
                return jsonify({"error": "step out of range"}), 404
        return jsonify({"step": step, "updates": updates})

    return app


def run(host: str = "127.0.0.1", port: int = 8765, artifacts_dir: Path | None = None):
    root = artifacts_dir or ARTIFACTS_DIR
    app = create_app(root)
    print(f"Sim artifact viewer: http://{host}:{port}")
    print(f"Artifacts from: {root}")
    app.run(host=host, port=port, threaded=True)
