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
)
from .states_index import (
    build_states_ndjson,
    read_state_at_step,
    read_states_action_format,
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


# In-progress build state: artifact name -> "building" | total_count
_build_status: dict[str, str | int] = {}
_build_lock = threading.Lock()

# Maps replay filename -> converted artifact path (so states are built from
# the full artifact, not the lightweight replay).
_effective_json: dict[str, Path] = {}


def create_app(artifacts_dir: Path | None = None) -> Flask:
    root = artifacts_dir or ARTIFACTS_DIR
    app = Flask(__name__, static_folder=VIEWER_DIR / "static", static_url_path="")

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
        artifacts = []
        for p in files:
            ndjson_path = p.with_suffix(p.suffix + ".ndjson")
            index_path = p.with_suffix(p.suffix + ".ndjson.idx")
            states_path = p.with_suffix(p.suffix + ".states.ndjson")
            total = count_entries(index_path) if index_path.exists() else None
            artifacts.append({
                "name": p.name,
                "size": p.stat().st_size,
                "total": total,
                "ready": ndjson_path.exists() and index_path.exists(),
                "hasStates": states_path.exists(),
            })
        return jsonify({"artifacts": artifacts})

    @app.route("/api/artifacts/<path:name>/prepare", methods=["POST"])
    def prepare(name: str):
        json_path = _safe_artifact_path(root, name)
        if json_path is None or not json_path.is_file() or json_path.suffix != ".json":
            return jsonify({"error": "not found"}), 404
        ndjson_path = json_path.with_suffix(json_path.suffix + ".ndjson")
        index_path = json_path.with_suffix(json_path.suffix + ".ndjson.idx")
        states_path = json_path.with_suffix(json_path.suffix + ".states.ndjson")
        states_index_path = json_path.with_suffix(json_path.suffix + ".states.ndjson.idx")
        rebuild_states = request.args.get("rebuild_states", "").lower() in ("1", "true", "yes")

        def _resolve_effective_json() -> Path:
            """Return the artifact path to use for state building (may differ from json_path for replays)."""
            return _effective_json.get(name, json_path)

        def do_build_states_only():
            try:
                effective = _resolve_effective_json()
                total_for_states = count_entries(index_path)
                build_states_ndjson(
                    effective, states_path, states_index_path,
                    action_trace_total=total_for_states,
                )
            except Exception:
                logging.exception("Failed to build states ndjson")

        with _build_lock:
            if ndjson_path.exists() and index_path.exists():
                total = count_entries(index_path)
                if states_path.exists() and rebuild_states:
                    try:
                        states_path.unlink()
                        states_index_path.unlink(missing_ok=True)
                    except OSError:
                        logging.warning("Could not remove stale states files")
                if not states_path.exists():
                    threading.Thread(target=do_build_states_only, daemon=True).start()
                    return jsonify({
                        "total": total,
                        "status": "ready",
                        "hasStates": False,
                    })
                return jsonify({"total": total, "status": "ready", "hasStates": True})
            if _build_status.get(name) == "building":
                return jsonify({"status": "building"})

        def do_build():
            try:
                with _build_lock:
                    _build_status[name] = "building"

                fmt = detect_format(json_path)

                if fmt == "replay":
                    # Convert replay to full artifact first
                    cache_dir = root / VIEWER_CACHE_DIR
                    artifact_path = cache_dir / name
                    if not artifact_path.is_file():
                        ok = convert_replay_to_artifact(json_path, artifact_path)
                        if not ok:
                            with _build_lock:
                                _build_status[name] = "error"
                            return
                    _effective_json[name] = artifact_path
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

                with _build_lock:
                    _build_status[name] = total
            except Exception:
                with _build_lock:
                    _build_status[name] = "error"

        with _build_lock:
            if _build_status.get(name) == "building":
                return jsonify({"status": "building"})
            threading.Thread(target=do_build, daemon=True).start()
            return jsonify({"status": "building"})

    @app.route("/api/artifacts/<path:name>/status")
    def status(name: str):
        json_path = _safe_artifact_path(root, name)
        if json_path is None:
            return jsonify({"error": "not found"}), 404
        ndjson_path = json_path.with_suffix(json_path.suffix + ".ndjson")
        index_path = json_path.with_suffix(json_path.suffix + ".ndjson.idx")
        with _build_lock:
            st = _build_status.get(name)
        if st == "building":
            return jsonify({"status": "building"})
        if st == "error":
            return jsonify({"status": "error"})
        if ndjson_path.exists() and index_path.exists():
            total = count_entries(index_path)
            states_path = json_path.with_suffix(json_path.suffix + ".states.ndjson")
            return jsonify({
                "total": total,
                "status": "ready",
                "hasStates": states_path.exists(),
            })
        return jsonify({"status": "none"})

    @app.route("/api/artifacts/<path:name>/entries")
    def entries(name: str):
        json_path = _safe_artifact_path(root, name)
        if json_path is None:
            return jsonify({"error": "not found"}), 404
        ndjson_path = json_path.with_suffix(json_path.suffix + ".ndjson")
        index_path = json_path.with_suffix(json_path.suffix + ".ndjson.idx")
        if not ndjson_path.exists() or not index_path.exists():
            return jsonify({"error": "not prepared"}), 400
        try:
            offset = int(request.args.get("offset", 0))
            limit = min(int(request.args.get("limit", 100)), 500)
        except ValueError:
            return jsonify({"error": "invalid offset/limit"}), 400
        if offset < 0 or limit < 1:
            return jsonify({"error": "invalid offset/limit"}), 400
        items = read_slice(ndjson_path, index_path, offset, limit)
        return jsonify({"entries": items, "offset": offset})

    @app.route("/api/artifacts/<path:name>/state")
    def state_at_step(name: str):
        json_path = _safe_artifact_path(root, name)
        if json_path is None:
            return jsonify({"error": "not found"}), 404
        states_path = json_path.with_suffix(json_path.suffix + ".states.ndjson")
        states_index_path = json_path.with_suffix(json_path.suffix + ".states.ndjson.idx")
        if not states_path.exists():
            return jsonify({"error": "states not prepared"}), 400
        try:
            step = int(request.args.get("step", 0))
        except ValueError:
            return jsonify({"error": "invalid step"}), 400
        if step < 0:
            return jsonify({"error": "invalid step"}), 400
        updates = read_state_at_step(states_path, states_index_path, step)
        if updates is None:
            return jsonify({"error": "step out of range"}), 404
        action_format = read_states_action_format(states_index_path)
        return jsonify({"step": step, "action_format": action_format, "updates": updates})

    return app


def run(host: str = "127.0.0.1", port: int = 8765, artifacts_dir: Path | None = None):
    root = artifacts_dir or ARTIFACTS_DIR
    app = create_app(root)
    print(f"Sim artifact viewer: http://{host}:{port}")
    print(f"Artifacts from: {root}")
    app.run(host=host, port=port, threaded=True)
