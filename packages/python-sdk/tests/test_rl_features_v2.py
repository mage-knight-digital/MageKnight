"""Tests for v2 RL feature bindings (BatchOutputV2, PyEncodedStepV2, PyVecEnv encoder_version=2)."""

from __future__ import annotations

import json
import threading
import time
import unittest
import warnings

import numpy as np
import torch


EXPECTED_V2_BATCH_KEYS = frozenset({
    "state_scalars",
    "state_ids",
    "entity_types",
    "entity_ids",
    "entity_scalars",
    "entity_counts",
    "pool_offsets",
    "action_ids",
    "action_scalars",
    "action_target_entity_idx",
    "action_secondary_entity_idx",
    "action_counts",
    "action_target_offsets",
    "action_target_ids",
    "action_target_entity_offsets",
    "action_target_entity_indices",
    "fames",
    "max_entities",
    "max_actions",
})


class TestV2ExportsAndDimensions(unittest.TestCase):
    def test_v2_exports_and_feature_dimensions(self) -> None:
        import mk_python

        self.assertEqual(mk_python.FEATURE_ENCODING_VERSION, 5)
        self.assertEqual(mk_python.FEATURE_ENCODING_VERSION_V2, 6)

        dims = mk_python.get_feature_dimensions_v2()
        self.assertEqual(list(dims), sorted(dims))
        self.assertEqual(
            dims,
            {
                "action_id_count": 6,
                "action_scalar_dim": 34,
                "encoding_version": 6,
                "entity_id_count": 3,
                "entity_scalar_dim": 64,
                "num_entity_types": 11,
                "num_pools": 11,
                "state_id_count": 5,
                "state_scalar_dim": 188,
                "vocabulary_version": mk_python.FEATURE_VOCABULARY_VERSION,
            },
        )


class TestV2PythonBindings(unittest.TestCase):
    def _assert_v2_batch_schema_writable_contiguous(self, batch: dict, num_envs: int) -> None:
        from mk_python import get_feature_dimensions_v2

        dims = get_feature_dimensions_v2()
        self.assertEqual(set(batch.keys()), EXPECTED_V2_BATCH_KEYS)
        self.assertIsInstance(batch["max_entities"], int)
        self.assertIsInstance(batch["max_actions"], int)

        max_e = batch["max_entities"]
        max_m = batch["max_actions"]

        expected_shapes = {
            "state_scalars": ((num_envs, dims["state_scalar_dim"]), np.float32),
            "state_ids": ((num_envs, dims["state_id_count"]), np.int32),
            "entity_types": ((num_envs, max_e), np.int32),
            "entity_ids": ((num_envs, max_e, dims["entity_id_count"]), np.int32),
            "entity_scalars": ((num_envs, max_e, dims["entity_scalar_dim"]), np.float32),
            "entity_counts": ((num_envs,), np.int32),
            "pool_offsets": ((num_envs, dims["num_pools"] + 1), np.int32),
            "action_ids": ((num_envs * max_m, dims["action_id_count"]), np.int32),
            "action_scalars": ((num_envs * max_m, dims["action_scalar_dim"]), np.float32),
            "action_target_entity_idx": ((num_envs * max_m,), np.int32),
            "action_secondary_entity_idx": ((num_envs * max_m,), np.int32),
            "action_counts": ((num_envs,), np.int32),
            "action_target_offsets": ((num_envs * (max_m + 1),), np.int32),
            "action_target_ids": (batch["action_target_ids"].shape, np.int32),
            "action_target_entity_offsets": ((num_envs * (max_m + 1),), np.int32),
            "action_target_entity_indices": (batch["action_target_entity_indices"].shape, np.int32),
            "fames": ((num_envs,), np.int32),
        }

        with warnings.catch_warnings(record=True) as caught:
            warnings.simplefilter("always")
            for key, (shape, dtype) in expected_shapes.items():
                arr = batch[key]
                self.assertIsInstance(arr, np.ndarray, key)
                self.assertEqual(arr.shape, shape, key)
                self.assertEqual(arr.dtype, np.dtype(dtype), key)
                self.assertTrue(arr.flags.writeable, f"{key} must be writable")
                self.assertTrue(arr.flags.c_contiguous, f"{key} must be C-contiguous")
                tensor = torch.from_numpy(arr)
                self.assertEqual(tuple(tensor.shape), shape, key)
        non_writable = [w for w in caught if "not writable" in str(w.message).lower()]
        self.assertEqual(non_writable, [])

    def _assert_single_step_matches_batch_row(self, step_v2, batch: dict) -> None:
        self.assertEqual(batch["entity_counts"][0], step_v2.entity_count())
        self.assertEqual(batch["action_counts"][0], step_v2.action_count())
        self.assertEqual(batch["fames"][0], step_v2.fame())

        np.testing.assert_array_equal(batch["state_scalars"][0], step_v2.state_scalars())
        np.testing.assert_array_equal(batch["state_ids"][0], step_v2.state_ids())
        np.testing.assert_array_equal(batch["entity_types"][0], step_v2.entity_types())
        np.testing.assert_array_equal(batch["entity_ids"][0], step_v2.entity_ids())
        np.testing.assert_array_equal(batch["entity_scalars"][0], step_v2.entity_scalars())
        np.testing.assert_array_equal(batch["pool_offsets"][0], step_v2.pool_offsets())
        np.testing.assert_array_equal(batch["action_ids"], step_v2.action_ids())
        np.testing.assert_array_equal(batch["action_scalars"], step_v2.action_scalars())
        np.testing.assert_array_equal(
            batch["action_target_entity_idx"],
            step_v2.action_target_entity_idx(),
        )
        np.testing.assert_array_equal(
            batch["action_secondary_entity_idx"],
            step_v2.action_secondary_entity_idx(),
        )
        np.testing.assert_array_equal(
            batch["action_target_offsets"],
            step_v2.action_target_offsets(),
        )
        np.testing.assert_array_equal(batch["action_target_ids"], step_v2.action_target_ids())
        np.testing.assert_array_equal(
            batch["action_target_entity_offsets"],
            step_v2.action_target_entity_offsets(),
        )
        np.testing.assert_array_equal(
            batch["action_target_entity_indices"],
            step_v2.action_target_entity_indices(),
        )

    def test_cross_path_schema_and_bit_exact_parity(self) -> None:
        from mk_python import GameEngine, PyVecEnv

        engine = GameEngine(seed=42, hero="arythea", scenario_id="solo_conquest")
        engine.set_rl_mode(True)
        live0 = engine.encode_step_v2()

        # PyEncodedStepV2 arrays must also be writable and C-contiguous.
        for name in (
            "state_scalars",
            "state_ids",
            "entity_types",
            "entity_ids",
            "entity_scalars",
            "pool_offsets",
            "action_ids",
            "action_scalars",
            "action_target_entity_idx",
            "action_secondary_entity_idx",
            "action_target_offsets",
            "action_target_ids",
            "action_target_entity_offsets",
            "action_target_entity_indices",
        ):
            arr = getattr(live0, name)()
            self.assertIsInstance(arr, np.ndarray, name)
            self.assertTrue(arr.flags.writeable, name)
            self.assertTrue(arr.flags.c_contiguous, name)

        env = PyVecEnv(
            num_envs=1,
            base_seed=42,
            hero="arythea",
            max_steps=1,
            scenario_id="solo_conquest",
            encoder_version=2,
        )
        self.assertEqual(env.encoder_version(), 2)

        live_batch = env.encode_batch()
        self._assert_v2_batch_schema_writable_contiguous(live_batch, num_envs=1)
        self._assert_single_step_matches_batch_row(live0, live_batch)

        # Empty multi-target arrays at game start must be (0,) int32 with all-zero offsets.
        self.assertEqual(live_batch["action_target_entity_indices"].shape, (0,))
        self.assertEqual(live_batch["action_target_entity_indices"].dtype, np.int32)
        np.testing.assert_array_equal(
            live_batch["action_target_entity_offsets"],
            np.zeros(live_batch["max_actions"] + 1, dtype=np.int32),
        )

        # Search batch on forked root matches live batch bit-for-bit.
        roots = env.fork_roots([0])
        search_batch = env.encode_search_batch(roots)
        self._assert_v2_batch_schema_writable_contiguous(search_batch, num_envs=1)
        self._assert_single_step_matches_batch_row(live0, search_batch)
        env.drop_search_states(roots)

        # Truncation at max_steps=1 emits pre-reset terminal v2 state in bootstrap_batch.
        engine.apply_action(0)
        live_pre_reset = engine.encode_step_v2()

        step_res = env.step_batch(np.zeros(1, dtype=np.int32))
        self.assertTrue(bool(step_res["truncated"][0]))
        bootstrap = step_res["bootstrap_batch"]
        self.assertIsNotNone(bootstrap)
        self._assert_v2_batch_schema_writable_contiguous(bootstrap, num_envs=1)
        self._assert_single_step_matches_batch_row(live_pre_reset, bootstrap)

        # Post-reset env has a new seed (43) so its live batch differs from pre-reset bootstrap.
        post_reset = env.encode_batch()
        self.assertFalse(np.array_equal(post_reset["state_scalars"], bootstrap["state_scalars"]))

    def test_non_truncation_step_returns_none_bootstrap_batch(self) -> None:
        from mk_python import PyVecEnv

        env = PyVecEnv(num_envs=2, base_seed=42, max_steps=50, encoder_version=2)
        res = env.step_batch([0, 0])
        self.assertIsNone(res["bootstrap_batch"])
        self.assertEqual(res["bootstrap_indices"].shape, (0,))

    def test_heterogeneous_multi_env_tail_padding_and_pointer_invariance(self) -> None:
        from mk_python import PyVecEnv, SEARCH_COMBAT_MODE_CHEAP

        # CombatDrill with 2 enemies + SEARCH_COMBAT_MODE_CHEAP:
        # roots stay in combat (more entities, combat actions + pointers), while children
        # resolve combat and drop combat enemies (fewer entities, different action counts).
        drill_json = json.dumps({
            "type": "CombatDrill",
            "enemy_tokens": ["diggers_1", "prowlers_1"],
            "is_fortified": False,
            "hand_override": ["rage", "determination", "stamina"],
            "crystals": {"red": 3, "blue": 3, "green": 0, "white": 0},
        })
        env = PyVecEnv(
            num_envs=2,
            base_seed=10,
            hero="arythea",
            max_steps=50,
            scenario=drill_json,
            combat_oracle=False,
            encoder_version=2,
        )
        roots = env.fork_roots([0, 1])
        # Action 0 (play Rage) triggers greedy combat resolution under SEARCH_COMBAT_MODE_CHEAP.
        resolved = env.step_search_batch(roots, [0, 0], SEARCH_COMBAT_MODE_CHEAP)
        # Also step one root along an individual combat action without resolving combat by
        # inspecting single-step children? No, step_search_batch with cheap resolves combat.
        # Pair 2 in-combat roots with 2 post-combat children (or 1 root + 1 mid-combat + 2 post-combat).
        mixed_handles = [roots[0], roots[1], resolved[0], resolved[1]]
        batched = env.encode_search_batch(mixed_handles)
        self._assert_v2_batch_schema_writable_contiguous(batched, num_envs=4)

        singles = [env.encode_search_batch([h]) for h in mixed_handles]
        max_e = batched["max_entities"]
        max_m = batched["max_actions"]
        self.assertEqual(max_e, max(int(s["entity_counts"][0]) for s in singles))
        self.assertEqual(max_m, max(int(s["action_counts"][0]) for s in singles))
        self.assertGreater(
            len(set(int(x) for x in batched["entity_counts"])),
            1,
            f"expected heterogeneous entity_counts, got {batched['entity_counts']}",
        )
        self.assertGreater(
            len(set(int(x) for x in batched["action_counts"])),
            1,
            f"expected heterogeneous action_counts, got {batched['action_counts']}",
        )

        for i, single in enumerate(singles):
            ec = int(single["entity_counts"][0])
            mc = int(single["action_counts"][0])
            self.assertEqual(int(batched["entity_counts"][i]), ec)
            self.assertEqual(int(batched["action_counts"][i]), mc)

            np.testing.assert_array_equal(batched["state_scalars"][i], single["state_scalars"][0])
            np.testing.assert_array_equal(batched["state_ids"][i], single["state_ids"][0])
            np.testing.assert_array_equal(batched["pool_offsets"][i], single["pool_offsets"][0])

            # Active entity prefix matches bit-for-bit; tail E_i..max_entities is 0-padded.
            np.testing.assert_array_equal(
                batched["entity_types"][i, :ec],
                single["entity_types"][0, :ec],
            )
            np.testing.assert_array_equal(
                batched["entity_ids"][i, :ec],
                single["entity_ids"][0, :ec],
            )
            np.testing.assert_array_equal(
                batched["entity_scalars"][i, :ec],
                single["entity_scalars"][0, :ec],
            )
            if ec < max_e:
                self.assertTrue(np.all(batched["entity_types"][i, ec:] == 0))
                self.assertTrue(np.all(batched["entity_ids"][i, ec:] == 0))
                self.assertTrue(np.all(batched["entity_scalars"][i, ec:] == 0.0))

            # Active action slice matches bit-for-bit; pointer tail M_i..max_actions is -1-padded.
            row_start = i * max_m
            np.testing.assert_array_equal(
                batched["action_ids"][row_start : row_start + mc],
                single["action_ids"][:mc],
            )
            np.testing.assert_array_equal(
                batched["action_scalars"][row_start : row_start + mc],
                single["action_scalars"][:mc],
            )
            np.testing.assert_array_equal(
                batched["action_target_entity_idx"][row_start : row_start + mc],
                single["action_target_entity_idx"][:mc],
            )
            np.testing.assert_array_equal(
                batched["action_secondary_entity_idx"][row_start : row_start + mc],
                single["action_secondary_entity_idx"][:mc],
            )
            if mc < max_m:
                self.assertTrue(np.all(batched["action_ids"][row_start + mc : row_start + max_m] == 0))
                self.assertTrue(
                    np.all(batched["action_scalars"][row_start + mc : row_start + max_m] == 0.0)
                )
                self.assertTrue(
                    np.all(
                        batched["action_target_entity_idx"][row_start + mc : row_start + max_m] == -1
                    )
                )
                self.assertTrue(
                    np.all(
                        batched["action_secondary_entity_idx"][row_start + mc : row_start + max_m]
                        == -1
                    )
                )

            # All valid entity pointers fall strictly in 0..E_i.
            for ptr_key in ("action_target_entity_idx", "action_secondary_entity_idx"):
                ptrs = batched[ptr_key][row_start : row_start + mc]
                valid = ptrs[ptrs != -1]
                self.assertTrue(np.all((valid >= 0) & (valid < ec)), f"env {i} {ptr_key}: {valid}")

            # CSR entity and vocab targets match single-env encoding and stay in 0..E_i.
            csr_off = i * (max_m + 1)
            for j in range(mc):
                v_start = int(batched["action_target_offsets"][csr_off + j])
                v_end = int(batched["action_target_offsets"][csr_off + j + 1])
                s_v_start = int(single["action_target_offsets"][j])
                s_v_end = int(single["action_target_offsets"][j + 1])
                np.testing.assert_array_equal(
                    batched["action_target_ids"][v_start:v_end],
                    single["action_target_ids"][s_v_start:s_v_end],
                )

                e_start = int(batched["action_target_entity_offsets"][csr_off + j])
                e_end = int(batched["action_target_entity_offsets"][csr_off + j + 1])
                s_e_start = int(single["action_target_entity_offsets"][j])
                s_e_end = int(single["action_target_entity_offsets"][j + 1])
                ent_targets = batched["action_target_entity_indices"][e_start:e_end]
                np.testing.assert_array_equal(
                    ent_targets,
                    single["action_target_entity_indices"][s_e_start:s_e_end],
                )
                self.assertTrue(np.all((ent_targets >= 0) & (ent_targets < ec)))

            # Padded CSR offsets stay constant across M_i..max_actions.
            tail_v = batched["action_target_offsets"][csr_off + mc : csr_off + max_m + 1]
            self.assertTrue(np.all(tail_v == tail_v[0]))
            tail_e = batched["action_target_entity_offsets"][csr_off + mc : csr_off + max_m + 1]
            self.assertTrue(np.all(tail_e == tail_e[0]))

        env.drop_search_states(mixed_handles)

    def test_multi_target_combat_drill_entity_indices_preserved_across_batch(self) -> None:
        from mk_python import PyVecEnv

        drill_json = json.dumps({
            "type": "CombatDrill",
            "enemy_tokens": ["diggers_1", "prowlers_1"],
            "is_fortified": False,
            "hand_override": ["rage", "determination", "stamina"],
            "crystals": {"red": 3, "blue": 3, "green": 0, "white": 0},
        })
        env = PyVecEnv(
            num_envs=2,
            base_seed=42,
            hero="arythea",
            max_steps=50,
            scenario=drill_json,
            combat_oracle=False,
            encoder_version=2,
        )

        # Advance until we observe an action with multi-target entity indices (e.g., attack target
        # selection or multi-enemy declaration).
        saw_multi_target = False
        for _ in range(10):
            batch = env.encode_batch()
            self._assert_v2_batch_schema_writable_contiguous(batch, num_envs=2)
            if batch["action_target_entity_indices"].size > 0:
                saw_multi_target = True
                for i in range(2):
                    ec = int(batch["entity_counts"][i])
                    mc = int(batch["action_counts"][i])
                    csr_off = i * (batch["max_actions"] + 1)
                    start = int(batch["action_target_entity_offsets"][csr_off])
                    end = int(batch["action_target_entity_offsets"][csr_off + mc])
                    ptrs = batch["action_target_entity_indices"][start:end]
                    self.assertTrue(np.all((ptrs >= 0) & (ptrs < ec)))
                break
            # Pick a non-EndCombatPhase action when available to build attack/block or enter target choice.
            env.step_batch([0, 0])

        self.assertTrue(saw_multi_target, "expected CombatDrill to produce multi-target entity indices")

    def test_validation_and_v1_default_unaffected(self) -> None:
        from mk_python import PyVecEnv

        default_env = PyVecEnv(num_envs=1, base_seed=42)
        self.assertEqual(default_env.encoder_version(), 1)
        v1_batch = default_env.encode_batch()
        self.assertIn("hand_card_ids", v1_batch)
        self.assertNotIn("entity_types", v1_batch)

        for invalid in (-1, 0, 3, 99):
            with self.assertRaises(ValueError):
                PyVecEnv(num_envs=1, encoder_version=invalid)

    def test_v2_gil_release_allows_concurrent_python_thread_progress(self) -> None:
        from mk_python import PyVecEnv

        def assert_gil_released_during(label: str, fn) -> None:
            stop = threading.Event()
            started = threading.Event()
            lock = threading.Lock()
            active = False
            t0 = 0.0
            t1 = 0.0
            inside_count = 0
            last_inside: float | None = None
            max_gap = 0.0

            def sampler() -> None:
                nonlocal inside_count, last_inside, max_gap
                started.set()
                while not stop.is_set():
                    with lock:
                        if active:
                            now = time.perf_counter()
                            if now > t0:
                                prev = t0 if last_inside is None else last_inside
                                gap = now - prev
                                if gap > max_gap:
                                    max_gap = gap
                                last_inside = now
                                inside_count += 1
                    time.sleep(0.0001)

            worker = threading.Thread(target=sampler)
            worker.start()
            self.assertTrue(started.wait(timeout=5.0))
            with lock:
                t0 = time.perf_counter()
                active = True
            try:
                fn()
            finally:
                with lock:
                    t1 = time.perf_counter()
                    active = False
                stop.set()
                worker.join(timeout=5.0)

            elapsed = t1 - t0
            self.assertGreaterEqual(
                inside_count,
                2,
                f"{label}: worker recorded only {inside_count} timestamps inside {elapsed*1000:.2f}ms call",
            )
            assert last_inside is not None
            max_gap = max(max_gap, t1 - last_inside)
            self.assertLess(
                max_gap,
                0.75 * elapsed,
                f"{label}: worker stalled for {max_gap*1000:.2f}ms out of {elapsed*1000:.2f}ms (GIL not released)",
            )

        env = PyVecEnv(
            num_envs=1024,
            base_seed=1,
            hero="random",
            max_steps=50,
            scenario_id="solo_conquest",
            encoder_version=2,
        )
        assert_gil_released_during("PyVecEnv(v2).encode_batch", env.encode_batch)

        roots = env.fork_roots(list(range(1024)))
        assert_gil_released_during(
            "PyVecEnv(v2).encode_search_batch",
            lambda: env.encode_search_batch(roots * 4),
        )
        env.drop_search_states(roots)

        drill_json = json.dumps({
            "type": "CombatDrill",
            "enemy_tokens": ["diggers_1"],
            "is_fortified": False,
        })
        drill_env = PyVecEnv(
            num_envs=256,
            base_seed=1,
            hero="arythea",
            max_steps=1,
            scenario=drill_json,
            combat_oracle=True,
            encoder_version=2,
        )
        actions = [0] * 256
        assert_gil_released_during(
            "PyVecEnv(v2).step_batch",
            lambda: drill_env.step_batch(actions),
        )


if __name__ == "__main__":
    unittest.main()
