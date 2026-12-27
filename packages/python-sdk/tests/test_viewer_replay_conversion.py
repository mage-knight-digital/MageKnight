"""Tests for replay-to-artifact conversion and viewer status/cache handling."""

from __future__ import annotations

import json
import stat
import sys
import tempfile
import threading
import time
import unittest
from pathlib import Path
from unittest import mock

REPO_ROOT = Path(__file__).resolve().parents[3]
SDK_SRC = REPO_ROOT / "packages/python-sdk/src"
if str(SDK_SRC) not in sys.path:
    sys.path.insert(0, str(SDK_SRC))

from mage_knight_sdk.sim.reporting import (
    OUTCOME_ENDED,
    OUTCOME_IN_PROGRESS,
    OUTCOME_INVARIANT_FAILURE,
    REPLAY_ARTIFACT_VERSION,
)
from mage_knight_sdk.viewer.ndjson_index import (
    build_ndjson_from_message_log,
    count_entries,
    read_slice,
)
from mage_knight_sdk.viewer.replay_converter import (
    convert_replay_to_artifact,
    is_valid_converted_artifact,
    read_artifact_hero,
    read_artifact_outcome,
)
from mage_knight_sdk.viewer.server import VIEWER_CACHE_DIR, create_app
from mage_knight_sdk.viewer.states_index import build_states_ndjson, read_state_at_step

OUTCOME_ERROR = "error"
OUTCOME_STUCK = "stuck"


def _write_fake_mk_cli(
    script_dir: Path, name: str, *, exit_code: int, artifact: dict | str
) -> Path:
    """Create an executable script mimicking mk-cli --replay <in> --to-artifact <out>."""
    script_path = script_dir / name
    artifact_json = artifact if isinstance(artifact, str) else json.dumps(artifact)
    script_path.write_text(
        f"#!{sys.executable}\n"
        "import pathlib, sys\n"
        "args = sys.argv[1:]\n"
        "out_idx = args.index('--to-artifact') + 1\n"
        f"pathlib.Path(args[out_idx]).write_text({artifact_json!r}, encoding='utf-8')\n"
        f"if {exit_code} != 0:\n"
        "    sys.stderr.write('Step 1: action index 999999 out of range (0..10)\\n')\n"
        f"sys.exit({exit_code})\n",
        encoding="utf-8",
    )
    script_path.chmod(script_path.stat().st_mode | stat.S_IEXEC)
    return script_path


def _sample_artifact(
    outcome: str, *, game_ended: bool, steps: int = 1, hero: str = "arythea"
) -> dict:
    messages = [
        {
            "player_id": "player_0",
            "message_type": "state_update",
            "payload": {
                "events": [{"type": "gameStarted", "seed": 42, "hero": hero}],
                "state": {"gameEnded": False, "round": 1},
            },
        }
    ]
    for idx in range(steps):
        messages.append(
            {
                "player_id": "player_0",
                "message_type": "state_update",
                "payload": {
                    "events": [
                        {
                            "type": "tacticSelected",
                            "player_id": "player_0",
                            "tactic_id": "early_bird",
                        }
                    ],
                    "state": {
                        "gameEnded": game_ended if idx == steps - 1 else False,
                        "round": 1,
                    },
                    "legal_actions": [{"SelectTactic": {"tactic_id": "early_bird"}}],
                    "chosen_action_index": 0,
                    "chosen_action": {"SelectTactic": {"tactic_id": "early_bird"}},
                },
            }
        )
    return {
        "artifact_version": REPLAY_ARTIFACT_VERSION,
        "run": {
            "seed": 42,
            "outcome": outcome,
            "steps": steps,
            "run_index": 0,
            "game_id": "replay-42",
        },
        "messageLog": messages,
    }


def _is_build_finished(data: dict) -> bool:
    return data.get("status") not in ("building", "none")


def _has_states_ready(data: dict) -> bool:
    return bool(data.get("hasStates"))


def _is_error_status(data: dict) -> bool:
    return data.get("status") == "error"


def _poll_status(client, name: str, predicate=_is_build_finished, timeout: float = 5.0) -> dict:
    deadline = time.monotonic() + timeout
    last_data: dict = {}
    while time.monotonic() < deadline:
        resp = client.get(f"/api/artifacts/{name}/status")
        assert resp.status_code == 200
        last_data = resp.get_json()
        if predicate(last_data):
            return last_data
        time.sleep(0.02)
    return last_data


class TestViewerReplayConversion(unittest.TestCase):
    def test_failed_conversion_reports_error_and_leaves_no_cache(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            replay_path = root / "bad_replay.json"
            replay_path.write_text(
                json.dumps({"seed": 42, "hero": "Arythea", "actions": [0, 999999]}),
                encoding="utf-8",
            )
            fake_cli = _write_fake_mk_cli(
                root,
                "fake-mk-cli-fail",
                exit_code=1,
                artifact=_sample_artifact(OUTCOME_ERROR, game_ended=False, steps=1),
            )

            with mock.patch(
                "mage_knight_sdk.viewer.replay_converter.find_mk_cli",
                return_value=fake_cli,
            ):
                cache_target = root / VIEWER_CACHE_DIR / "direct.json"
                self.assertFalse(convert_replay_to_artifact(replay_path, cache_target))
                self.assertFalse(cache_target.exists())

                app = create_app(root)
                client = app.test_client()
                prep = client.post("/api/artifacts/bad_replay.json/prepare")
                self.assertEqual(prep.status_code, 200)
                status = _poll_status(client, "bad_replay.json")
                self.assertEqual(status, {"status": "error"})

                # Neither cache file nor derived ndjson/index files may exist.
                cache_dir = root / VIEWER_CACHE_DIR
                cached_files = list(cache_dir.iterdir()) if cache_dir.exists() else []
                self.assertEqual(cached_files, [])
                self.assertFalse((root / "bad_replay.json.ndjson").exists())
                self.assertFalse((root / "bad_replay.json.ndjson.idx").exists())

                # Re-preparing must still report error (never falsely ready from cache).
                prep_again = client.post("/api/artifacts/bad_replay.json/prepare")
                self.assertEqual(prep_again.status_code, 200)
                self.assertEqual(_poll_status(client, "bad_replay.json"), {"status": "error"})

    def test_zero_exit_with_failure_outcome_is_rejected_and_not_cached(self) -> None:
        for bad_outcome in (OUTCOME_ERROR, OUTCOME_STUCK):
            with self.subTest(outcome=bad_outcome), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                replay_path = root / "legacy_fail.json"
                replay_path.write_text(
                    json.dumps({"seed": 42, "hero": "Arythea", "actions": [0, 999999]}),
                    encoding="utf-8",
                )
                fake_cli = _write_fake_mk_cli(
                    root,
                    "fake-mk-cli-zero-bad",
                    exit_code=0,
                    artifact=_sample_artifact(bad_outcome, game_ended=False, steps=1),
                )

                with mock.patch(
                    "mage_knight_sdk.viewer.replay_converter.find_mk_cli",
                    return_value=fake_cli,
                ):
                    app = create_app(root)
                    client = app.test_client()
                    self.assertEqual(
                        client.post("/api/artifacts/legacy_fail.json/prepare").status_code, 200
                    )
                    self.assertEqual(
                        _poll_status(client, "legacy_fail.json"),
                        {"status": "error"},
                    )
                    cache_dir = root / VIEWER_CACHE_DIR
                    cached_files = list(cache_dir.iterdir()) if cache_dir.exists() else []
                    self.assertEqual(cached_files, [])

    def test_stale_failed_cache_entry_is_evicted_not_reused(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            replay_path = root / "stale.json"
            replay_path.write_text(
                json.dumps({"seed": 42, "hero": "Arythea", "actions": [0, 999999]}),
                encoding="utf-8",
            )
            cache_dir = root / VIEWER_CACHE_DIR
            cache_dir.mkdir(parents=True)
            stale_cache = cache_dir / "stale.json"
            stale_cache.write_text(
                json.dumps(_sample_artifact(OUTCOME_ERROR, game_ended=False, steps=1)),
                encoding="utf-8",
            )

            fake_cli = _write_fake_mk_cli(
                root,
                "fake-mk-cli-fail",
                exit_code=1,
                artifact=_sample_artifact(OUTCOME_ERROR, game_ended=False, steps=1),
            )

            with mock.patch(
                "mage_knight_sdk.viewer.replay_converter.find_mk_cli",
                return_value=fake_cli,
            ):
                app = create_app(root)
                client = app.test_client()
                self.assertEqual(
                    client.post("/api/artifacts/stale.json/prepare").status_code, 200
                )
                self.assertEqual(
                    _poll_status(client, "stale.json"),
                    {"status": "error"},
                )
                self.assertFalse(stale_cache.exists())

    def test_valid_prefix_in_progress_loads_ready_in_viewer(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            replay_path = root / "prefix.json"
            replay_path.write_text(
                json.dumps({"seed": 42, "hero": "Arythea", "actions": [0]}),
                encoding="utf-8",
            )
            fake_cli = _write_fake_mk_cli(
                root,
                "fake-mk-cli-prefix",
                exit_code=0,
                artifact=_sample_artifact(OUTCOME_IN_PROGRESS, game_ended=False, steps=1),
            )

            with mock.patch(
                "mage_knight_sdk.viewer.replay_converter.find_mk_cli",
                return_value=fake_cli,
            ):
                app = create_app(root)
                client = app.test_client()
                self.assertEqual(
                    client.post("/api/artifacts/prefix.json/prepare").status_code, 200
                )
                status = _poll_status(client, "prefix.json")
                self.assertEqual(status, {"status": "ready", "total": 1, "hasStates": True})

                entries_resp = client.get("/api/artifacts/prefix.json/entries?offset=0&limit=10")
                self.assertEqual(entries_resp.status_code, 200)
                self.assertEqual(len(entries_resp.get_json()["entries"]), 1)

                state_resp = client.get("/api/artifacts/prefix.json/state?step=0")
                self.assertEqual(state_resp.status_code, 200)
                updates = state_resp.get_json()["updates"]
                self.assertEqual(updates[0]["payload"]["state"]["gameEnded"], False)

                cached = root / VIEWER_CACHE_DIR / "prefix.json"
                self.assertTrue(cached.is_file())
                self.assertEqual(read_artifact_outcome(cached), OUTCOME_IN_PROGRESS)

    def test_stale_unversioned_cache_entry_is_reconverted_to_v2(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            replay_path = root / "legacy_cache.json"
            replay_path.write_text(
                json.dumps({"seed": 42, "hero": "Arythea", "actions": [0]}),
                encoding="utf-8",
            )
            cache_dir = root / VIEWER_CACHE_DIR
            cache_dir.mkdir(parents=True)
            stale_artifact = _sample_artifact(OUTCOME_IN_PROGRESS, game_ended=False, steps=1)
            del stale_artifact["artifact_version"]
            stale_cache = cache_dir / "legacy_cache.json"
            stale_cache.write_text(json.dumps(stale_artifact), encoding="utf-8")
            self.assertFalse(is_valid_converted_artifact(stale_cache))

            v2_artifact = _sample_artifact(OUTCOME_IN_PROGRESS, game_ended=False, steps=1)
            fake_cli = _write_fake_mk_cli(
                root,
                "fake-mk-cli-v2",
                exit_code=0,
                artifact=v2_artifact,
            )

            with mock.patch(
                "mage_knight_sdk.viewer.replay_converter.find_mk_cli",
                return_value=fake_cli,
            ):
                app = create_app(root)
                client = app.test_client()
                self.assertEqual(
                    client.post("/api/artifacts/legacy_cache.json/prepare").status_code, 200
                )
                status = _poll_status(client, "legacy_cache.json")
                self.assertEqual(status, {"status": "ready", "total": 1, "hasStates": True})
                self.assertTrue(is_valid_converted_artifact(stale_cache))
                rebuilt = json.loads(stale_cache.read_text(encoding="utf-8"))
                self.assertEqual(rebuilt["artifact_version"], REPLAY_ARTIFACT_VERSION)

    def test_complete_replay_ended_loads_ready_in_viewer(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            replay_path = root / "complete.json"
            replay_path.write_text(
                json.dumps({"seed": 42, "hero": "Arythea", "actions": [0, 1]}),
                encoding="utf-8",
            )
            fake_cli = _write_fake_mk_cli(
                root,
                "fake-mk-cli-complete",
                exit_code=0,
                artifact=_sample_artifact(OUTCOME_ENDED, game_ended=True, steps=2),
            )

            with mock.patch(
                "mage_knight_sdk.viewer.replay_converter.find_mk_cli",
                return_value=fake_cli,
            ):
                app = create_app(root)
                client = app.test_client()
                self.assertEqual(
                    client.post("/api/artifacts/complete.json/prepare").status_code, 200
                )
                status = _poll_status(client, "complete.json")
                self.assertEqual(status, {"status": "ready", "total": 2, "hasStates": True})

                state_resp = client.get("/api/artifacts/complete.json/state?step=1")
                self.assertEqual(state_resp.status_code, 200)
                updates = state_resp.get_json()["updates"]
                self.assertEqual(updates[0]["payload"]["state"]["gameEnded"], True)

                cached = root / VIEWER_CACHE_DIR / "complete.json"
                self.assertTrue(cached.is_file())
                self.assertEqual(read_artifact_outcome(cached), OUTCOME_ENDED)

    def test_read_artifact_outcome_handles_key_orders_and_invalid_files(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)

            # Standard mk-cli layout (run first)
            fast_path = root / "fast.json"
            fast_path.write_text(
                json.dumps(_sample_artifact(OUTCOME_IN_PROGRESS, game_ended=False)),
                encoding="utf-8",
            )
            self.assertEqual(read_artifact_outcome(fast_path), OUTCOME_IN_PROGRESS)
            self.assertTrue(is_valid_converted_artifact(fast_path))

            # Preceding top-level keys before run
            v2_path = root / "v2.json"
            v2_path.write_text(
                json.dumps({"artifact_version": 2, **_sample_artifact(OUTCOME_ENDED, game_ended=True)}),
                encoding="utf-8",
            )
            self.assertEqual(read_artifact_outcome(v2_path), OUTCOME_ENDED)

            # Sorted-key layout where "run" appears after >4KB of messageLog
            padded_messages = [
                {
                    "player_id": "player_0",
                    "message_type": "state_update",
                    "payload": {"padding": "x" * 1024, "state": {"gameEnded": False}},
                }
                for _ in range(6)
            ]
            fallback_path = root / "sorted.json"
            fallback_path.write_text(
                json.dumps(
                    {
                        "messageLog": padded_messages,
                        "run": {"seed": 42, "outcome": OUTCOME_ENDED, "steps": 6},
                    },
                    sort_keys=True,
                ),
                encoding="utf-8",
            )
            self.assertEqual(read_artifact_outcome(fallback_path), OUTCOME_ENDED)

            # Corrupt and missing-outcome files fail closed
            corrupt_path = root / "corrupt.json"
            corrupt_path.write_text("{not valid json", encoding="utf-8")
            self.assertIsNone(read_artifact_outcome(corrupt_path))
            self.assertFalse(is_valid_converted_artifact(corrupt_path))

            missing_outcome_path = root / "no_outcome.json"
            missing_outcome_path.write_text(
                json.dumps({"run": {"seed": 42}, "messageLog": []}),
                encoding="utf-8",
            )
            self.assertIsNone(read_artifact_outcome(missing_outcome_path))
            self.assertFalse(is_valid_converted_artifact(missing_outcome_path))

    def test_direct_failure_artifact_remains_viewable_and_apps_are_isolated(self) -> None:
        with tempfile.TemporaryDirectory() as tmp1, tempfile.TemporaryDirectory() as tmp2:
            root1 = Path(tmp1)
            root2 = Path(tmp2)

            # app1 fails preparing shared_name.json, leaving build_status["shared_name.json"] = "error".
            bad_replay = root1 / "shared_name.json"
            bad_replay.write_text(
                json.dumps({"seed": 42, "hero": "Arythea", "actions": [0, 999999]}),
                encoding="utf-8",
            )
            fake_cli = _write_fake_mk_cli(
                root1,
                "fake-mk-cli-fail",
                exit_code=1,
                artifact=_sample_artifact(OUTCOME_ERROR, game_ended=False, steps=1),
            )
            with mock.patch(
                "mage_knight_sdk.viewer.replay_converter.find_mk_cli",
                return_value=fake_cli,
            ):
                app1 = create_app(root1)
                client1 = app1.test_client()
                self.assertEqual(
                    client1.post("/api/artifacts/shared_name.json/prepare").status_code, 200
                )
                self.assertEqual(
                    _poll_status(client1, "shared_name.json"),
                    {"status": "error"},
                )

            # Before app2 ever calls prepare, its /status for the same filename must be "none"
            # (would leak app1's "error" if build_status were module-level).
            direct_path = root2 / "shared_name.json"
            direct_path.write_text(
                json.dumps(_sample_artifact(OUTCOME_INVARIANT_FAILURE, game_ended=False, steps=1)),
                encoding="utf-8",
            )
            app2 = create_app(root2)
            client2 = app2.test_client()
            self.assertEqual(
                client2.get("/api/artifacts/shared_name.json/status").get_json(),
                {"status": "none"},
            )

            # Direct artifact (not a lightweight replay) with failure outcome still loads.
            self.assertEqual(
                client2.post("/api/artifacts/shared_name.json/prepare").status_code, 200
            )
            self.assertEqual(
                _poll_status(client2, "shared_name.json"),
                {"status": "ready", "total": 1, "hasStates": True},
            )

    def test_rebuild_states_in_fresh_app_resolves_cached_replay_artifact(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            replay_path = root / "prefix.json"
            replay_path.write_text(
                json.dumps({"seed": 42, "hero": "Arythea", "actions": [0]}),
                encoding="utf-8",
            )
            fake_cli = _write_fake_mk_cli(
                root,
                "fake-mk-cli-prefix",
                exit_code=0,
                artifact=_sample_artifact(OUTCOME_IN_PROGRESS, game_ended=False, steps=1),
            )

            with mock.patch(
                "mage_knight_sdk.viewer.replay_converter.find_mk_cli",
                return_value=fake_cli,
            ):
                app1 = create_app(root)
                client1 = app1.test_client()
                self.assertEqual(
                    client1.post("/api/artifacts/prefix.json/prepare").status_code, 200
                )
                self.assertEqual(
                    _poll_status(client1, "prefix.json"),
                    {"status": "ready", "total": 1, "hasStates": True},
                )

            # Simulate a fresh app/server instance with empty in-memory maps rebuilding states.
            app2 = create_app(root)
            client2 = app2.test_client()
            rebuild = client2.post("/api/artifacts/prefix.json/prepare?rebuild_states=true")
            self.assertEqual(rebuild.status_code, 200)
            self.assertEqual(rebuild.get_json()["hasStates"], False)

            status = _poll_status(client2, "prefix.json", _has_states_ready)
            self.assertTrue(status.get("hasStates"))
            state_resp = client2.get("/api/artifacts/prefix.json/state?step=0")
            self.assertEqual(state_resp.status_code, 200)
            updates = state_resp.get_json()["updates"]
            self.assertEqual(updates[0]["payload"]["state"]["gameEnded"], False)

    def test_status_and_state_stay_consistent_while_states_rebuild_is_in_flight(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            replay_path = root / "prefix.json"
            replay_path.write_text(
                json.dumps({"seed": 42, "hero": "Arythea", "actions": [0]}),
                encoding="utf-8",
            )
            fake_cli = _write_fake_mk_cli(
                root,
                "fake-mk-cli-prefix",
                exit_code=0,
                artifact=_sample_artifact(OUTCOME_IN_PROGRESS, game_ended=False, steps=1),
            )

            with mock.patch(
                "mage_knight_sdk.viewer.replay_converter.find_mk_cli",
                return_value=fake_cli,
            ):
                app1 = create_app(root)
                client1 = app1.test_client()
                self.assertEqual(
                    client1.post("/api/artifacts/prefix.json/prepare").status_code, 200
                )
                self.assertEqual(
                    _poll_status(client1, "prefix.json"),
                    {"status": "ready", "total": 1, "hasStates": True},
                )

            write_started = threading.Event()
            allow_finish = threading.Event()
            real_dumps = json.dumps
            main_thread = threading.current_thread()

            def gated_dumps(*args, **kwargs):
                if threading.current_thread() is not main_thread:
                    write_started.set()
                    allow_finish.wait(timeout=5.0)
                return real_dumps(*args, **kwargs)

            app2 = create_app(root)
            client2 = app2.test_client()
            app3 = create_app(root)
            client3 = app3.test_client()

            try:
                with mock.patch(
                    "mage_knight_sdk.viewer.states_index.json.dumps",
                    side_effect=gated_dumps,
                ):
                    rebuild = client2.post(
                        "/api/artifacts/prefix.json/prepare?rebuild_states=true"
                    )
                    self.assertEqual(rebuild.status_code, 200)
                    self.assertEqual(rebuild.get_json()["hasStates"], False)
                    self.assertTrue(write_started.wait(timeout=5.0))
                    self.assertFalse((root / "prefix.json.states.ndjson").exists())
                    self.assertFalse((root / "prefix.json.states.ndjson.idx").exists())

                    self.assertFalse(
                        client2.get("/api/artifacts/prefix.json/status").get_json()["hasStates"]
                    )
                    self.assertFalse(
                        client3.get("/api/artifacts/prefix.json/status").get_json()["hasStates"]
                    )
                    listed = client3.get("/api/artifacts").get_json()["artifacts"]
                    self.assertFalse(listed[0]["hasStates"])
                    self.assertEqual(
                        client2.get("/api/artifacts/prefix.json/state?step=0").status_code,
                        400,
                    )

                    second_prep = client2.post("/api/artifacts/prefix.json/prepare")
                    self.assertEqual(second_prep.status_code, 200)
                    self.assertFalse(second_prep.get_json()["hasStates"])

                    allow_finish.set()
                    status = _poll_status(client2, "prefix.json", _has_states_ready)
                    self.assertTrue(status.get("hasStates"))
            finally:
                allow_finish.set()
                _poll_status(client2, "prefix.json", _has_states_ready, timeout=1.0)

            state_resp = client2.get("/api/artifacts/prefix.json/state?step=0")
            self.assertEqual(state_resp.status_code, 200)
            updates = state_resp.get_json()["updates"]
            self.assertEqual(updates[0]["payload"]["state"]["gameEnded"], False)

    def test_states_building_blocks_premature_readiness_and_clears_on_exception(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            artifact_path = root / "marker.json"
            artifact_path.write_text(
                json.dumps(_sample_artifact(OUTCOME_ENDED, game_ended=True, steps=1)),
                encoding="utf-8",
            )
            app = create_app(root)
            client = app.test_client()
            self.assertEqual(client.post("/api/artifacts/marker.json/prepare").status_code, 200)
            self.assertEqual(
                _poll_status(client, "marker.json"),
                {"status": "ready", "total": 1, "hasStates": True},
            )

            # Part 1: even after final states files are published on disk, states_building
            # must block premature readiness until the worker exits its finally block.
            published = threading.Event()
            allow_exit = threading.Event()
            build_calls = 0

            def paused_after_publish(*args, **kwargs):
                nonlocal build_calls
                build_calls += 1
                count = build_states_ndjson(*args, **kwargs)
                published.set()
                allow_exit.wait(timeout=5.0)
                return count

            try:
                with mock.patch(
                    "mage_knight_sdk.viewer.server.build_states_ndjson",
                    side_effect=paused_after_publish,
                ):
                    rebuild = client.post("/api/artifacts/marker.json/prepare?rebuild_states=true")
                    self.assertEqual(rebuild.status_code, 200)
                    self.assertFalse(rebuild.get_json()["hasStates"])
                    self.assertTrue(published.wait(timeout=5.0))

                    self.assertTrue((root / "marker.json.states.ndjson").is_file())
                    self.assertTrue((root / "marker.json.states.ndjson.idx").is_file())
                    self.assertFalse(
                        client.get("/api/artifacts/marker.json/status").get_json()["hasStates"]
                    )
                    self.assertFalse(
                        client.get("/api/artifacts").get_json()["artifacts"][0]["hasStates"]
                    )
                    self.assertEqual(
                        client.get("/api/artifacts/marker.json/state?step=0").status_code,
                        400,
                    )
                    dup = client.post("/api/artifacts/marker.json/prepare")
                    self.assertEqual(dup.status_code, 200)
                    self.assertFalse(dup.get_json()["hasStates"])

                    # Even if the entries index disappears while states_building is active,
                    # /prepare must not launch a concurrent full build.
                    entries_idx = root / "marker.json.ndjson.idx"
                    saved_entries_idx = entries_idx.read_text(encoding="utf-8")
                    try:
                        entries_idx.unlink()
                        full_attempt = client.post("/api/artifacts/marker.json/prepare")
                        self.assertEqual(full_attempt.status_code, 200)
                        self.assertEqual(full_attempt.get_json(), {"status": "building"})
                    finally:
                        entries_idx.write_text(saved_entries_idx, encoding="utf-8")

                    allow_exit.set()
                    status = _poll_status(client, "marker.json", _has_states_ready)
                    self.assertTrue(status.get("hasStates"))
                    self.assertEqual(build_calls, 1)
            finally:
                allow_exit.set()
                _poll_status(client, "marker.json", _has_states_ready, timeout=1.0)

            # Part 2: when build_states_ndjson raises, finally must clear states_building so
            # subsequent prepare attempts rebuild instead of staying stuck on hasStates=False.
            threads: list[threading.Thread] = []
            real_thread = threading.Thread

            def tracking_thread(*args, **kwargs):
                t = real_thread(*args, **kwargs)
                threads.append(t)
                return t

            fail_once_calls = 0

            def fail_first_then_succeed(*args, **kwargs):
                nonlocal fail_once_calls
                fail_once_calls += 1
                if fail_once_calls == 1:
                    raise RuntimeError("boom")
                return build_states_ndjson(*args, **kwargs)

            with (
                mock.patch("mage_knight_sdk.viewer.server.threading.Thread", side_effect=tracking_thread),
                mock.patch(
                    "mage_knight_sdk.viewer.server.build_states_ndjson",
                    side_effect=fail_first_then_succeed,
                ),
            ):
                failed_rebuild = client.post(
                    "/api/artifacts/marker.json/prepare?rebuild_states=true"
                )
                self.assertEqual(failed_rebuild.status_code, 200)
                self.assertEqual(len(threads), 1)
                threads[0].join(timeout=5.0)
                self.assertFalse(threads[0].is_alive())

                retry = client.post("/api/artifacts/marker.json/prepare")
                self.assertEqual(retry.status_code, 200)
                self.assertFalse(retry.get_json()["hasStates"])
                status = _poll_status(client, "marker.json", _has_states_ready)
                self.assertTrue(status.get("hasStates"))
                self.assertEqual(fail_once_calls, 2)
                self.assertEqual(
                    client.get("/api/artifacts/marker.json/state?step=0").status_code,
                    200,
                )

    def test_orphan_states_file_without_index_triggers_rebuild_instead_of_404(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            replay_path = root / "orphan.json"
            replay_path.write_text(
                json.dumps({"seed": 42, "hero": "Arythea", "actions": [0]}),
                encoding="utf-8",
            )
            fake_cli = _write_fake_mk_cli(
                root,
                "fake-mk-cli-orphan",
                exit_code=0,
                artifact=_sample_artifact(OUTCOME_IN_PROGRESS, game_ended=False, steps=1),
            )

            with mock.patch(
                "mage_knight_sdk.viewer.replay_converter.find_mk_cli",
                return_value=fake_cli,
            ):
                app1 = create_app(root)
                client1 = app1.test_client()
                self.assertEqual(
                    client1.post("/api/artifacts/orphan.json/prepare").status_code, 200
                )
                self.assertEqual(
                    _poll_status(client1, "orphan.json"),
                    {"status": "ready", "total": 1, "hasStates": True},
                )

            # Remove the states index file to simulate observing states.ndjson before .idx exists.
            (root / "orphan.json.states.ndjson.idx").unlink()

            app2 = create_app(root)
            client2 = app2.test_client()
            self.assertFalse(
                client2.get("/api/artifacts/orphan.json/status").get_json()["hasStates"]
            )
            listed = client2.get("/api/artifacts").get_json()["artifacts"]
            self.assertFalse(listed[0]["hasStates"])
            self.assertEqual(
                client2.get("/api/artifacts/orphan.json/state?step=0").status_code,
                400,
            )

            prep = client2.post("/api/artifacts/orphan.json/prepare")
            self.assertEqual(prep.status_code, 200)
            self.assertEqual(prep.get_json(), {"total": 1, "status": "ready", "hasStates": False})

            status = _poll_status(client2, "orphan.json", _has_states_ready)
            self.assertTrue(status.get("hasStates"))
            state_resp = client2.get("/api/artifacts/orphan.json/state?step=0")
            self.assertEqual(state_resp.status_code, 200)
            self.assertEqual(
                state_resp.get_json()["updates"][0]["payload"]["state"]["gameEnded"],
                False,
            )

    def test_malformed_index_totals_report_not_ready_and_rebuild_cleanly(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)

            # Negative totals in an index file must be rejected as invalid.
            neg_idx = root / "negative.ndjson.idx"
            neg_idx.write_text("total\t-1\n", encoding="utf-8")
            self.assertIsNone(count_entries(neg_idx))

            # Empty messageLog writes a zero-count index without creating states.ndjson.
            empty_artifact = root / "empty.json"
            empty_artifact.write_text(
                json.dumps(
                    {
                        "artifact_version": REPLAY_ARTIFACT_VERSION,
                        "run": {"seed": 1, "outcome": OUTCOME_ENDED},
                        "messageLog": [],
                    }
                ),
                encoding="utf-8",
            )
            empty_states = root / "empty.json.states.ndjson"
            empty_states.write_text("stale\n", encoding="utf-8")
            empty_idx = root / "empty.json.states.ndjson.idx"
            self.assertEqual(build_states_ndjson(empty_artifact, empty_states, empty_idx), 0)
            self.assertFalse(empty_states.exists())
            self.assertEqual(count_entries(empty_idx), 0)

            artifact_path = root / "malformed.json"
            artifact_path.write_text(
                json.dumps(_sample_artifact(OUTCOME_ENDED, game_ended=True, steps=1)),
                encoding="utf-8",
            )
            (root / "malformed.json.ndjson").write_text('{"step": 0}\n', encoding="utf-8")
            (root / "malformed.json.ndjson.idx").write_text("total\tbroken\n", encoding="utf-8")
            (root / "malformed.json.states.ndjson").write_text(
                '{"payload": {}}\n', encoding="utf-8"
            )
            (root / "malformed.json.states.ndjson.idx").write_text(
                "total\tbroken\n", encoding="utf-8"
            )

            app = create_app(root)
            client = app.test_client()

            listed = [
                a for a in client.get("/api/artifacts").get_json()["artifacts"]
                if a["name"] == "malformed.json"
            ]
            self.assertEqual(len(listed), 1)
            self.assertFalse(listed[0]["ready"])
            self.assertFalse(listed[0]["hasStates"])
            self.assertIsNone(listed[0]["total"])

            self.assertEqual(
                client.get("/api/artifacts/malformed.json/status").get_json(),
                {"status": "none"},
            )
            self.assertEqual(
                client.get("/api/artifacts/malformed.json/entries").status_code,
                400,
            )
            self.assertEqual(
                client.get("/api/artifacts/malformed.json/state?step=0").status_code,
                400,
            )

            prep = client.post("/api/artifacts/malformed.json/prepare")
            self.assertEqual(prep.status_code, 200)
            self.assertEqual(
                _poll_status(client, "malformed.json"),
                {"status": "ready", "total": 1, "hasStates": True},
            )
            self.assertEqual(
                client.get("/api/artifacts/malformed.json/state?step=0").status_code,
                200,
            )

            # Valid entries index + malformed states index must enter the states-only rebuild branch.
            replay_path = root / "states_malformed.json"
            replay_path.write_text(
                json.dumps({"seed": 42, "hero": "Arythea", "actions": [0]}),
                encoding="utf-8",
            )
            fake_cli = _write_fake_mk_cli(
                root,
                "fake-mk-cli-malformed-states",
                exit_code=0,
                artifact=_sample_artifact(OUTCOME_IN_PROGRESS, game_ended=False, steps=1),
            )
            with mock.patch(
                "mage_knight_sdk.viewer.replay_converter.find_mk_cli",
                return_value=fake_cli,
            ):
                app_s = create_app(root)
                client_s = app_s.test_client()
                self.assertEqual(
                    client_s.post("/api/artifacts/states_malformed.json/prepare").status_code, 200
                )
                self.assertEqual(
                    _poll_status(client_s, "states_malformed.json"),
                    {"status": "ready", "total": 1, "hasStates": True},
                )

                (root / "states_malformed.json.states.ndjson.idx").write_text(
                    "total\tbroken\n", encoding="utf-8"
                )
                app_s2 = create_app(root)
                client_s2 = app_s2.test_client()
                self.assertFalse(
                    client_s2.get("/api/artifacts/states_malformed.json/status").get_json()[
                        "hasStates"
                    ]
                )
                prep_states = client_s2.post("/api/artifacts/states_malformed.json/prepare")
                self.assertEqual(prep_states.status_code, 200)
                self.assertEqual(
                    prep_states.get_json(),
                    {"total": 1, "status": "ready", "hasStates": False},
                )
                status_s2 = _poll_status(client_s2, "states_malformed.json", _has_states_ready)
                self.assertTrue(status_s2.get("hasStates"))
                self.assertEqual(
                    client_s2.get("/api/artifacts/states_malformed.json/state?step=0").status_code,
                    200,
                )

                # Malformed player_count metadata with a valid numeric total must also be
                # rejected as unready (400 on /state, not 404) and rebuilt by prepare.
                (root / "states_malformed.json.states.ndjson.idx").write_text(
                    "total\t2\nplayer_count\tbroken\n", encoding="utf-8"
                )
                app_s3 = create_app(root)
                client_s3 = app_s3.test_client()
                self.assertFalse(
                    client_s3.get("/api/artifacts/states_malformed.json/status").get_json()[
                        "hasStates"
                    ]
                )
                self.assertEqual(
                    client_s3.get("/api/artifacts/states_malformed.json/state?step=0").status_code,
                    400,
                )
                prep_player_count = client_s3.post("/api/artifacts/states_malformed.json/prepare")
                self.assertEqual(prep_player_count.status_code, 200)
                self.assertEqual(
                    prep_player_count.get_json(),
                    {"total": 1, "status": "ready", "hasStates": False},
                )
                self.assertTrue(
                    _poll_status(client_s3, "states_malformed.json", _has_states_ready)[
                        "hasStates"
                    ]
                )
                self.assertEqual(
                    client_s3.get("/api/artifacts/states_malformed.json/state?step=0").status_code,
                    200,
                )

    def test_state_endpoint_rejects_mid_read_index_invalidation_as_400_not_404(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            artifact_path = root / "invalidation.json"
            artifact_path.write_text(
                json.dumps(_sample_artifact(OUTCOME_ENDED, game_ended=True, steps=1)),
                encoding="utf-8",
            )
            app = create_app(root)
            client = app.test_client()
            self.assertEqual(
                client.post("/api/artifacts/invalidation.json/prepare").status_code, 200
            )
            self.assertEqual(
                _poll_status(client, "invalidation.json"),
                {"status": "ready", "total": 1, "hasStates": True},
            )

            # 1. If states.ndjson.idx is unlinked after passing readiness, /state must return
            # 400 "states not prepared" rather than 404 "step out of range" or FileNotFoundError.
            idx_path = root / "invalidation.json.states.ndjson.idx"
            unlinked_once = False

            def unlink_before_read(s_path: Path, i_path: Path, step: int):
                nonlocal unlinked_once
                if not unlinked_once:
                    unlinked_once = True
                    idx_path.unlink(missing_ok=True)
                return read_state_at_step(s_path, i_path, step)

            with mock.patch(
                "mage_knight_sdk.viewer.server.read_state_at_step",
                side_effect=unlink_before_read,
            ):
                resp = client.get("/api/artifacts/invalidation.json/state?step=0")
                self.assertEqual(resp.status_code, 400)
                self.assertTrue(unlinked_once)

            # Restore states index, then corrupt entries index so prepare starts a full build
            # while usable states files still exist; /state during the in-flight full build
            # must return 400 (exercising build_status == "building" in _is_states_unready).
            self.assertEqual(
                client.post("/api/artifacts/invalidation.json/prepare").status_code, 200
            )
            self.assertTrue(
                _poll_status(client, "invalidation.json", _has_states_ready)["hasStates"]
            )

            # 2. If entries index is unlinked after /entries passes readiness, /entries must
            # return 400 "not prepared" rather than raising FileNotFoundError (500).
            entries_idx_path = root / "invalidation.json.ndjson.idx"
            entries_unlinked = False

            def unlink_entries_before_read(n_path: Path, i_path: Path, offset: int, limit: int):
                nonlocal entries_unlinked
                if not entries_unlinked:
                    entries_unlinked = True
                    entries_idx_path.unlink(missing_ok=True)
                return read_slice(n_path, i_path, offset, limit)

            with mock.patch(
                "mage_knight_sdk.viewer.server.read_slice",
                side_effect=unlink_entries_before_read,
            ):
                entries_resp = client.get("/api/artifacts/invalidation.json/entries?offset=0&limit=1")
                self.assertEqual(entries_resp.status_code, 400)
                self.assertTrue(entries_unlinked)

            entries_idx_path.write_text("total\tbroken\n", encoding="utf-8")

            full_build_started = threading.Event()
            allow_full_build = threading.Event()

            def gated_full_build(j_path: Path, n_path: Path, i_path: Path):
                full_build_started.set()
                allow_full_build.wait(timeout=5.0)
                return build_ndjson_from_message_log(j_path, n_path, i_path)

            try:
                with mock.patch(
                    "mage_knight_sdk.viewer.server.build_ndjson_from_message_log",
                    side_effect=gated_full_build,
                ):
                    prep = client.post("/api/artifacts/invalidation.json/prepare")
                    self.assertEqual(prep.status_code, 200)
                    self.assertEqual(prep.get_json(), {"status": "building"})
                    self.assertTrue(full_build_started.wait(timeout=5.0))
                    self.assertTrue((root / "invalidation.json.states.ndjson").is_file())
                    self.assertTrue(idx_path.is_file())
                    self.assertEqual(
                        client.get("/api/artifacts/invalidation.json/state?step=0").status_code,
                        400,
                    )
                    allow_full_build.set()
                    self.assertEqual(
                        _poll_status(client, "invalidation.json"),
                        {"status": "ready", "total": 1, "hasStates": True},
                    )
                    self.assertEqual(
                        client.get("/api/artifacts/invalidation.json/state?step=0").status_code,
                        200,
                    )
            finally:
                allow_full_build.set()
                _poll_status(client, "invalidation.json", timeout=1.0)

    def test_preexisting_derived_files_from_failed_cache_are_not_reported_ready(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            replay_path = root / "old_bad.json"
            replay_path.write_text(
                json.dumps({"seed": 42, "hero": "Arythea", "actions": [0, 999999]}),
                encoding="utf-8",
            )
            cache_dir = root / VIEWER_CACHE_DIR
            cache_dir.mkdir(parents=True)
            stale_cache = cache_dir / "old_bad.json"
            stale_cache.write_text(
                json.dumps(_sample_artifact(OUTCOME_ERROR, game_ended=False, steps=1)),
                encoding="utf-8",
            )
            # Simulate derived files left behind by an older viewer version.
            ndjson_path = root / "old_bad.json.ndjson"
            index_path = root / "old_bad.json.ndjson.idx"
            states_path = root / "old_bad.json.states.ndjson"
            ndjson_path.write_text('{"step": 0}\n', encoding="utf-8")
            index_path.write_text("0\t0\ntotal\t1\n", encoding="utf-8")
            states_path.write_text('{"payload": {}}\n', encoding="utf-8")

            fake_cli = _write_fake_mk_cli(
                root,
                "fake-mk-cli-fail",
                exit_code=1,
                artifact=_sample_artifact(OUTCOME_ERROR, game_ended=False, steps=1),
            )
            with mock.patch(
                "mage_knight_sdk.viewer.replay_converter.find_mk_cli",
                return_value=fake_cli,
            ):
                app = create_app(root)
                client = app.test_client()

                listed = client.get("/api/artifacts").get_json()["artifacts"]
                self.assertEqual(len(listed), 1)
                self.assertFalse(listed[0]["ready"])
                self.assertFalse(listed[0]["hasStates"])
                self.assertIsNone(listed[0]["total"])

                self.assertEqual(
                    client.get("/api/artifacts/old_bad.json/status").get_json(),
                    {"status": "none"},
                )

                prep = client.post("/api/artifacts/old_bad.json/prepare")
                self.assertEqual(prep.status_code, 200)
                self.assertEqual(prep.get_json(), {"status": "building"})
                self.assertEqual(
                    _poll_status(client, "old_bad.json"),
                    {"status": "error"},
                )
                self.assertFalse(stale_cache.exists())
                self.assertFalse(ndjson_path.exists())
                self.assertFalse(index_path.exists())
                self.assertFalse(states_path.exists())

    def test_truncated_cached_artifact_is_evicted_on_parse_failure_and_recovers(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            replay_path = root / "recoverable.json"
            replay_path.write_text(
                json.dumps({"seed": 42, "hero": "Arythea", "actions": [0]}),
                encoding="utf-8",
            )
            cache_dir = root / VIEWER_CACHE_DIR
            cache_dir.mkdir(parents=True)
            truncated_cache = cache_dir / "recoverable.json"
            valid_frame_0 = _sample_artifact(
                OUTCOME_IN_PROGRESS, game_ended=False, steps=0, hero="arythea"
            )["messageLog"][0]
            truncated_after_frame_0 = (
                '{"artifact_version": 2, "run": {"seed": 42, "outcome": "in_progress", "steps": 1}, '
                f'"messageLog": [{json.dumps(valid_frame_0)}, {{'
            )
            # Complete version + run + frame 0 (passes fast header/hero checks), truncated on frame 1.
            truncated_cache.write_text(truncated_after_frame_0, encoding="utf-8")
            fake_cli = _write_fake_mk_cli(
                root,
                "fake-mk-cli-ok",
                exit_code=0,
                artifact=_sample_artifact(OUTCOME_IN_PROGRESS, game_ended=False, steps=1),
            )
            with mock.patch(
                "mage_knight_sdk.viewer.replay_converter.find_mk_cli",
                return_value=fake_cli,
            ):
                app = create_app(root)
                client = app.test_client()

                # First prepare hits mid-stream parse failure on frame 1 and evicts cache.
                self.assertEqual(
                    client.post("/api/artifacts/recoverable.json/prepare").status_code, 200
                )
                self.assertEqual(
                    _poll_status(client, "recoverable.json"),
                    {"status": "error"},
                )
                self.assertFalse(truncated_cache.exists())

                # Second prepare reconverts cleanly from the valid source replay.
                self.assertEqual(
                    client.post("/api/artifacts/recoverable.json/prepare").status_code, 200
                )
                self.assertEqual(
                    _poll_status(client, "recoverable.json"),
                    {"status": "ready", "total": 1, "hasStates": True},
                )
                self.assertTrue(truncated_cache.is_file())

                # State-only rebuild against either a frame-1 truncated cache or an invalid message
                # schema (null frame 1 in messageLog) must evict the cache, record status "error",
                # and allow the next prepare to rebuild cleanly.
                for bad_payload in (
                    truncated_after_frame_0,
                    json.dumps(
                        {
                            "artifact_version": REPLAY_ARTIFACT_VERSION,
                            "run": {"seed": 42, "outcome": OUTCOME_IN_PROGRESS, "steps": 1},
                            "messageLog": [valid_frame_0, None],
                        }
                    ),
                ):
                    with self.subTest(bad_payload=bad_payload[:40]):
                        truncated_cache.write_text(bad_payload, encoding="utf-8")
                        rebuild = client.post(
                            "/api/artifacts/recoverable.json/prepare?rebuild_states=true"
                        )
                        self.assertEqual(rebuild.status_code, 200)
                        _poll_status(client, "recoverable.json", _is_error_status)
                        self.assertEqual(
                            client.get("/api/artifacts/recoverable.json/status").get_json(),
                            {"status": "error"},
                        )
                        self.assertFalse(truncated_cache.exists())

                        self.assertEqual(
                            client.post("/api/artifacts/recoverable.json/prepare").status_code,
                            200,
                        )
                        self.assertEqual(
                            _poll_status(client, "recoverable.json"),
                            {"status": "ready", "total": 1, "hasStates": True},
                        )
                        self.assertTrue(truncated_cache.is_file())

    def test_failed_conversion_preserves_existing_published_target_and_cleanup_error_sets_error(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            replay_path = root / "race.json"
            replay_path.write_text(
                json.dumps({"seed": 42, "hero": "Arythea", "actions": [0]}),
                encoding="utf-8",
            )
            cache_dir = root / VIEWER_CACHE_DIR
            cache_dir.mkdir(parents=True)
            published_target = cache_dir / "race.json"
            published_target.write_text(
                json.dumps(_sample_artifact(OUTCOME_ENDED, game_ended=True, steps=1)),
                encoding="utf-8",
            )

            # A failed conversion attempt must only clean its own temp file, never an
            # already-published artifact at artifact_path owned by another writer.
            fake_cli = _write_fake_mk_cli(
                root,
                "fake-mk-cli-fail",
                exit_code=1,
                artifact=_sample_artifact(OUTCOME_ERROR, game_ended=False, steps=1),
            )
            with mock.patch(
                "mage_knight_sdk.viewer.replay_converter.find_mk_cli",
                return_value=fake_cli,
            ):
                self.assertFalse(convert_replay_to_artifact(replay_path, published_target))
                self.assertTrue(published_target.is_file())
                self.assertEqual(read_artifact_outcome(published_target), OUTCOME_ENDED)
                self.assertEqual([p.name for p in cache_dir.iterdir()], ["race.json"])

            # Even if cleanup unlink raises OSError during a build failure, /status must
            # still transition out of "building" to "error".
            broken = root / "cleanup_err.json"
            broken.write_text(
                json.dumps(_sample_artifact(OUTCOME_ENDED, game_ended=True, steps=1)),
                encoding="utf-8",
            )
            app = create_app(root)
            client = app.test_client()
            with (
                mock.patch(
                    "mage_knight_sdk.viewer.server.build_ndjson_from_message_log",
                    side_effect=RuntimeError("boom"),
                ),
                mock.patch.object(Path, "unlink", side_effect=PermissionError("read-only")),
            ):
                self.assertEqual(
                    client.post("/api/artifacts/cleanup_err.json/prepare").status_code, 200
                )
                self.assertEqual(
                    _poll_status(client, "cleanup_err.json"),
                    {"status": "error"},
                )

    def test_subdirectory_path_variant_uses_canonical_cache_and_status_key(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            ok_replay = root / "canon.json"
            ok_replay.write_text(
                json.dumps({"seed": 42, "hero": "Arythea", "actions": [0]}),
                encoding="utf-8",
            )
            bad_replay = root / "bad_canon.json"
            bad_replay.write_text(
                json.dumps({"seed": 42, "hero": "Arythea", "actions": [0, 999999]}),
                encoding="utf-8",
            )
            fake_ok = _write_fake_mk_cli(
                root,
                "fake-mk-cli-ok",
                exit_code=0,
                artifact=_sample_artifact(OUTCOME_IN_PROGRESS, game_ended=False, steps=1),
            )
            fake_fail = _write_fake_mk_cli(
                root,
                "fake-mk-cli-fail",
                exit_code=1,
                artifact=_sample_artifact(OUTCOME_ERROR, game_ended=False, steps=1),
            )

            app = create_app(root)
            client = app.test_client()

            with mock.patch(
                "mage_knight_sdk.viewer.replay_converter.find_mk_cli",
                return_value=fake_ok,
            ):
                self.assertEqual(
                    client.post("/api/artifacts/sub/canon.json/prepare").status_code, 200
                )
                self.assertEqual(
                    _poll_status(client, "canon.json"),
                    {"status": "ready", "total": 1, "hasStates": True},
                )
                cache_dir = root / VIEWER_CACHE_DIR
                self.assertEqual([p.name for p in cache_dir.iterdir()], ["canon.json"])

            with mock.patch(
                "mage_knight_sdk.viewer.replay_converter.find_mk_cli",
                return_value=fake_fail,
            ):
                self.assertEqual(
                    client.post("/api/artifacts/sub/bad_canon.json/prepare").status_code, 200
                )
                self.assertEqual(
                    _poll_status(client, "bad_canon.json"),
                    {"status": "error"},
                )
                self.assertTrue(bad_replay.is_file())

    def test_invalid_cache_whose_eviction_fails_returns_error_without_indexing(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            replay_path = root / "locked.json"
            replay_path.write_text(
                json.dumps({"seed": 42, "hero": "Arythea", "actions": [0, 999999]}),
                encoding="utf-8",
            )
            cache_dir = root / VIEWER_CACHE_DIR
            cache_dir.mkdir(parents=True)
            locked_cache = cache_dir / "locked.json"
            locked_cache.write_text(
                json.dumps(_sample_artifact(OUTCOME_ERROR, game_ended=False, steps=1)),
                encoding="utf-8",
            )

            app = create_app(root)
            client = app.test_client()
            with mock.patch.object(Path, "unlink", side_effect=PermissionError("read-only")):
                self.assertEqual(
                    client.post("/api/artifacts/locked.json/prepare").status_code, 200
                )
                self.assertEqual(
                    _poll_status(client, "locked.json"),
                    {"status": "error"},
                )
            self.assertFalse((root / "locked.json.ndjson").exists())
            self.assertFalse((root / "locked.json.ndjson.idx").exists())

    def test_unknown_hero_and_hero_mismatch_rejected_preserving_existing_artifact(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            cache_dir = root / VIEWER_CACHE_DIR
            cache_dir.mkdir(parents=True)
            existing_target = cache_dir / "hero_check.json"
            existing_payload = _sample_artifact(OUTCOME_ENDED, game_ended=True, steps=1)
            existing_target.write_text(json.dumps(existing_payload), encoding="utf-8")

            # Legacy/buggy mk-cli that silently substitutes Arythea and exits 0.
            arythea_artifact = _sample_artifact(
                OUTCOME_IN_PROGRESS, game_ended=False, steps=1, hero="arythea"
            )
            fake_cli = _write_fake_mk_cli(
                root,
                "fake-mk-cli-arythea-fallback",
                exit_code=0,
                artifact=arythea_artifact,
            )

            # 1. Unknown or missing hero in replay JSON must fail before promotion and preserve existing artifact.
            unknown_replay = root / "unknown_hero.json"
            for bad_replay_data in (
                {"seed": 42, "hero": "NotAHero", "actions": [0]},
                {"seed": 42, "hero": "", "actions": [0]},
                {"seed": 42, "actions": [0]},
            ):
                unknown_replay.write_text(json.dumps(bad_replay_data), encoding="utf-8")
                with mock.patch(
                    "mage_knight_sdk.viewer.replay_converter.find_mk_cli",
                    return_value=fake_cli,
                ):
                    self.assertFalse(convert_replay_to_artifact(unknown_replay, existing_target))
                    self.assertEqual(
                        json.loads(existing_target.read_text(encoding="utf-8")),
                        existing_payload,
                    )
                    self.assertEqual([p.name for p in cache_dir.iterdir()], ["hero_check.json"])

            # Viewer /prepare on an unknown-hero replay must report error and create no cache entry.
            unknown_replay.write_text(
                json.dumps({"seed": 42, "hero": "NotAHero", "actions": [0]}),
                encoding="utf-8",
            )
            with mock.patch(
                "mage_knight_sdk.viewer.replay_converter.find_mk_cli",
                return_value=fake_cli,
            ):
                app = create_app(root)
                client = app.test_client()
                self.assertEqual(
                    client.post("/api/artifacts/unknown_hero.json/prepare").status_code, 200
                )
                self.assertEqual(
                    _poll_status(client, "unknown_hero.json"),
                    {"status": "error"},
                )
                self.assertFalse((cache_dir / "unknown_hero.json").exists())

            tovak_replay = root / "tovak.json"
            tovak_replay.write_text(
                json.dumps({"seed": 42, "hero": "Tovak", "actions": [0]}),
                encoding="utf-8",
            )

            # 2. Valid replay hero ("Tovak") whose artifact reports a mismatched hero ("arythea"),
            # missing/non-string gameStarted.hero, empty messageLog, or truncated messageLog must
            # fail closed without overwriting existing_target.
            missing_hero_artifact = _sample_artifact(OUTCOME_IN_PROGRESS, game_ended=False, steps=1)
            del missing_hero_artifact["messageLog"][0]["payload"]["events"][0]["hero"]
            non_string_hero_artifact = _sample_artifact(
                OUTCOME_IN_PROGRESS, game_ended=False, steps=1
            )
            non_string_hero_artifact["messageLog"][0]["payload"]["events"][0]["hero"] = 123
            empty_log_artifact = {
                "artifact_version": REPLAY_ARTIFACT_VERSION,
                "run": {"seed": 42, "outcome": OUTCOME_IN_PROGRESS, "steps": 0},
                "messageLog": [],
            }
            truncated_log_payload = (
                '{"artifact_version": 2, '
                '"run": {"seed": 42, "outcome": "in_progress", "steps": 1}, "messageLog": ['
            )

            for label, bad_output in (
                ("mismatch", arythea_artifact),
                ("missing_hero", missing_hero_artifact),
                ("non_string_hero", non_string_hero_artifact),
                ("empty_message_log", empty_log_artifact),
                ("truncated_message_log", truncated_log_payload),
            ):
                with self.subTest(case=label):
                    bad_cli = _write_fake_mk_cli(
                        root,
                        f"fake-mk-cli-{label}",
                        exit_code=0,
                        artifact=bad_output,
                    )
                    with mock.patch(
                        "mage_knight_sdk.viewer.replay_converter.find_mk_cli",
                        return_value=bad_cli,
                    ):
                        self.assertFalse(convert_replay_to_artifact(tovak_replay, existing_target))
                        self.assertEqual(
                            json.loads(existing_target.read_text(encoding="utf-8")),
                            existing_payload,
                        )
                        self.assertEqual(
                            [p.name for p in cache_dir.iterdir()], ["hero_check.json"]
                        )

            # 3. Valid hero with matching gameStarted.hero converts cleanly.
            tovak_artifact = _sample_artifact(
                OUTCOME_IN_PROGRESS, game_ended=False, steps=1, hero="tovak"
            )
            fake_tovak_cli = _write_fake_mk_cli(
                root,
                "fake-mk-cli-tovak",
                exit_code=0,
                artifact=tovak_artifact,
            )
            fresh_target = cache_dir / "tovak.json"
            with mock.patch(
                "mage_knight_sdk.viewer.replay_converter.find_mk_cli",
                return_value=fake_tovak_cli,
            ):
                self.assertTrue(convert_replay_to_artifact(tovak_replay, fresh_target))
                self.assertTrue(fresh_target.is_file())
                self.assertEqual(read_artifact_outcome(fresh_target), OUTCOME_IN_PROGRESS)
                self.assertEqual(read_artifact_hero(fresh_target), "tovak")

    def test_stale_cache_with_invalid_or_mismatched_hero_is_evicted_and_handled_cleanly(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            cache_dir = root / VIEWER_CACHE_DIR
            cache_dir.mkdir(parents=True)

            # (a) Unknown-hero replay with a stale pre-existing Arythea cache + derived files
            # must not report ready, must evict the cache on /prepare, and must end in error.
            bad_replay = root / "stale_unknown.json"
            bad_replay.write_text(
                json.dumps({"seed": 42, "hero": "NotAHero", "actions": [0]}),
                encoding="utf-8",
            )
            stale_unknown_cache = cache_dir / "stale_unknown.json"
            stale_unknown_cache.write_text(
                json.dumps(_sample_artifact(OUTCOME_IN_PROGRESS, game_ended=False, hero="arythea")),
                encoding="utf-8",
            )
            (root / "stale_unknown.json.ndjson").write_text('{"step": 0}\n', encoding="utf-8")
            (root / "stale_unknown.json.ndjson.idx").write_text(
                "0\t0\ntotal\t1\n", encoding="utf-8"
            )
            (root / "stale_unknown.json.states.ndjson").write_text(
                '{"payload": {}}\n', encoding="utf-8"
            )
            (root / "stale_unknown.json.states.ndjson.idx").write_text(
                "0\t0\ntotal\t1\nplayer_count\t1\n", encoding="utf-8"
            )
            self.assertFalse(
                is_valid_converted_artifact(stale_unknown_cache, replay_path=bad_replay)
            )

            # (b) Valid Tovak replay with a stale pre-existing Arythea cache + derived files
            # must not report ready, must evict the Arythea cache, and must reconvert to Tovak.
            tovak_replay = root / "stale_tovak.json"
            tovak_replay.write_text(
                json.dumps({"seed": 42, "hero": "Tovak", "actions": [0]}),
                encoding="utf-8",
            )
            stale_tovak_cache = cache_dir / "stale_tovak.json"
            stale_tovak_cache.write_text(
                json.dumps(_sample_artifact(OUTCOME_IN_PROGRESS, game_ended=False, hero="arythea")),
                encoding="utf-8",
            )
            (root / "stale_tovak.json.ndjson").write_text('{"step": 0}\n', encoding="utf-8")
            (root / "stale_tovak.json.ndjson.idx").write_text(
                "0\t0\ntotal\t1\n", encoding="utf-8"
            )
            self.assertFalse(
                is_valid_converted_artifact(stale_tovak_cache, replay_path=tovak_replay)
            )

            fake_tovak_cli = _write_fake_mk_cli(
                root,
                "fake-mk-cli-tovak-reconvert",
                exit_code=0,
                artifact=_sample_artifact(OUTCOME_IN_PROGRESS, game_ended=False, hero="tovak"),
            )
            with mock.patch(
                "mage_knight_sdk.viewer.replay_converter.find_mk_cli",
                return_value=fake_tovak_cli,
            ):
                app = create_app(root)
                client = app.test_client()

                listed = {a["name"]: a for a in client.get("/api/artifacts").get_json()["artifacts"]}
                self.assertFalse(listed["stale_unknown.json"]["ready"])
                self.assertFalse(listed["stale_unknown.json"]["hasStates"])
                self.assertFalse(listed["stale_tovak.json"]["ready"])
                self.assertEqual(
                    client.get("/api/artifacts/stale_unknown.json/status").get_json(),
                    {"status": "none"},
                )
                self.assertEqual(
                    client.get("/api/artifacts/stale_tovak.json/status").get_json(),
                    {"status": "none"},
                )

                self.assertEqual(
                    client.post("/api/artifacts/stale_unknown.json/prepare").status_code, 200
                )
                self.assertEqual(
                    _poll_status(client, "stale_unknown.json"),
                    {"status": "error"},
                )
                self.assertFalse(stale_unknown_cache.exists())

                self.assertEqual(
                    client.post("/api/artifacts/stale_tovak.json/prepare").status_code, 200
                )
                self.assertEqual(
                    _poll_status(client, "stale_tovak.json"),
                    {"status": "ready", "total": 1, "hasStates": True},
                )
                self.assertTrue(stale_tovak_cache.is_file())
                self.assertEqual(read_artifact_hero(stale_tovak_cache), "tovak")
                self.assertTrue(
                    is_valid_converted_artifact(stale_tovak_cache, replay_path=tovak_replay)
                )


if __name__ == "__main__":
    unittest.main()
