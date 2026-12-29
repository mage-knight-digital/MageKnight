"""Tests for vectorized environment (PyVecEnv) and batched forward pass."""

from __future__ import annotations

import unittest

import numpy as np

from mage_knight_sdk.sim.rl.features import STATE_SCALAR_DIM


class TestPyVecEnv(unittest.TestCase):
    """Tests for the PyVecEnv Rust-backed vectorized environment."""

    def setUp(self) -> None:
        from mk_python import PyVecEnv
        self.PyVecEnv = PyVecEnv

    def test_creation(self) -> None:
        env = self.PyVecEnv(num_envs=4, base_seed=42, hero="arythea", max_steps=100)
        self.assertEqual(env.num_envs(), 4)

    def test_encode_batch_returns_dict(self) -> None:
        env = self.PyVecEnv(num_envs=4, base_seed=42)
        batch = env.encode_batch()
        self.assertIsInstance(batch, dict)

    def test_encode_batch_shapes(self) -> None:
        n = 8
        env = self.PyVecEnv(num_envs=n, base_seed=1)
        batch = env.encode_batch()

        # State scalars use the shared Python/Rust encoding contract.
        self.assertEqual(batch["state_scalars"].shape, (n, STATE_SCALAR_DIM))
        self.assertEqual(batch["state_scalars"].dtype, np.float32)

        # State IDs: (N, 3)
        self.assertEqual(batch["state_ids"].shape, (n, 3))
        self.assertEqual(batch["state_ids"].dtype, np.int32)

        # Action counts: (N,)
        self.assertEqual(batch["action_counts"].shape, (n,))
        for c in batch["action_counts"]:
            self.assertGreater(c, 0, "Game start should have legal actions")

        # Hand card IDs: (N, max_H)
        self.assertEqual(batch["hand_card_ids"].shape[0], n)
        self.assertEqual(batch["hand_counts"].shape, (n,))

        # Fames: (N,)
        self.assertEqual(batch["fames"].shape, (n,))

    def test_step_batch_with_zeros(self) -> None:
        """Step all envs with action index 0 (always valid)."""
        n = 4
        env = self.PyVecEnv(num_envs=n, base_seed=42, max_steps=100)
        actions = np.zeros(n, dtype=np.int32)
        result = env.step_batch(actions)

        self.assertIn("fame_deltas", result)
        self.assertIn("dones", result)
        self.assertIn("fames", result)
        self.assertEqual(result["fame_deltas"].shape, (n,))
        self.assertEqual(result["dones"].shape, (n,))
        self.assertEqual(result["fames"].shape, (n,))

        # Evaluation terminal/resource snapshot fields are present on every step
        # so the auto-reset path cannot erase the final game state.
        self.assertEqual(result["player_levels"].shape, (n,))
        self.assertEqual(result["reputations"].shape, (n,))
        self.assertEqual(result["rounds"].shape, (n,))
        self.assertEqual(result["hand_sizes"].shape, (n,))
        self.assertEqual(result["deck_sizes"].shape, (n,))
        self.assertEqual(result["discard_sizes"].shape, (n,))
        self.assertEqual(result["crystal_counts"].shape, (n, 4))
        self.assertEqual(result["ready_unit_counts"].shape, (n,))
        self.assertEqual(result["wounded_unit_counts"].shape, (n,))
        self.assertEqual(result["skill_counts"].shape, (n,))

    def test_multiple_steps(self) -> None:
        """Run several steps and verify no crashes."""
        n = 4
        env = self.PyVecEnv(num_envs=n, base_seed=42, max_steps=50)

        for _ in range(20):
            env.encode_batch()
            actions = np.zeros(n, dtype=np.int32)
            env.step_batch(actions)
            # After step, encode should still work
            batch2 = env.encode_batch()
            self.assertEqual(batch2["state_scalars"].shape[0], n)

    def test_auto_reset_produces_valid_obs(self) -> None:
        """After an env is done, the auto-reset should produce valid observations."""
        n = 2
        env = self.PyVecEnv(num_envs=n, base_seed=42, max_steps=5)

        found_done = False
        for _ in range(50):
            env.encode_batch()
            actions = np.zeros(n, dtype=np.int32)
            result = env.step_batch(actions)
            if any(result["dones"]):
                found_done = True
                # After done + auto-reset, encode should work
                batch2 = env.encode_batch()
                for i in range(n):
                    self.assertGreater(
                        batch2["action_counts"][i], 0,
                        "Reset env should have legal actions",
                    )
                break

        self.assertTrue(found_done, "Expected at least one done within 50 steps with max_steps=5")

    def test_action_ids_shape(self) -> None:
        """Action IDs should be (N*max_M, 6) from Rust, reshaped on Python side."""
        n = 4
        env = self.PyVecEnv(num_envs=n, base_seed=42)
        batch = env.encode_batch()

        max_m = int(batch["action_counts"].max())
        # action_ids comes as (N*max_M, 6)
        self.assertEqual(batch["action_ids"].shape[0], n * max_m)
        self.assertEqual(batch["action_ids"].shape[1], 6)

        # action_scalars: (N*max_M, 34)
        self.assertEqual(batch["action_scalars"].shape[0], n * max_m)
        self.assertEqual(batch["action_scalars"].shape[1], 34)

    def _assert_all_arrays_writable_and_contiguous(self, payload: dict) -> None:
        import warnings
        import torch

        with warnings.catch_warnings(record=True) as caught:
            warnings.simplefilter("always")
            for key, value in payload.items():
                if not isinstance(value, np.ndarray):
                    continue
                self.assertTrue(value.flags.writeable, f"{key} must be writable")
                self.assertTrue(value.flags.c_contiguous, f"{key} must be C-contiguous")
                self.assertIn(
                    value.dtype,
                    (np.dtype(np.float32), np.dtype(np.int32), np.dtype(np.bool_)),
                    f"unexpected dtype for {key}: {value.dtype}",
                )
                tensor = torch.from_numpy(value)
                self.assertEqual(tuple(tensor.shape), value.shape)
        non_writable = [
            w for w in caught if "not writable" in str(w.message).lower()
        ]
        self.assertEqual(non_writable, [], f"unexpected non-writable torch warnings: {non_writable}")

    def test_zero_copy_arrays_are_writable_contiguous_and_handle_empty_slices(self) -> None:
        n = 4
        env = self.PyVecEnv(num_envs=n, base_seed=42, max_steps=100)
        batch = env.encode_batch()
        self._assert_all_arrays_writable_and_contiguous(batch)

        # Empty slice edge case 1: no multi-target combat attacks at game start -> shape=(0,)
        self.assertEqual(batch["action_target_ids"].shape, (0,))
        self.assertEqual(batch["action_target_ids"].dtype, np.int32)
        self.assertTrue(batch["action_target_ids"].flags.writeable)
        self.assertTrue(batch["action_target_ids"].flags.c_contiguous)

        # Empty slice edge case 2: no truncations on step 1 -> bootstrap_indices shape=(0,)
        res = env.step_batch(np.zeros(n, dtype=np.int32))
        self._assert_all_arrays_writable_and_contiguous(res)
        self.assertEqual(res["bootstrap_indices"].shape, (0,))
        self.assertEqual(res["bootstrap_indices"].dtype, np.int32)
        self.assertIsNone(res["bootstrap_batch"])

        # Search batch and non-empty bootstrap batch also use the same zero-copy path
        roots = env.fork_roots([0, 1])
        search_batch = env.encode_search_batch(roots)
        self._assert_all_arrays_writable_and_contiguous(search_batch)
        env.drop_search_states(roots)

        trunc_env = self.PyVecEnv(num_envs=2, base_seed=42, max_steps=1)
        trunc_res = trunc_env.step_batch([0, 0])
        self._assert_all_arrays_writable_and_contiguous(trunc_res)
        self.assertIsNotNone(trunc_res["bootstrap_batch"])
        self._assert_all_arrays_writable_and_contiguous(trunc_res["bootstrap_batch"])

    def test_step_batch_new_signals_unit_counts_preserved_and_dead_hrl_removed(self) -> None:
        n = 3
        env = self.PyVecEnv(num_envs=n, base_seed=42, scenario_id="solo_conquest")
        result = env.step_batch([0] * n)

        # 4 removed dead HRL keys
        for removed_key in (
            "player_positions",
            "is_interacting",
            "combat_just_ended",
            "site_type_ids",
        ):
            self.assertNotIn(removed_key, result, f"dead HRL field {removed_key} should be removed")

        # Preserved evaluation snapshot field
        self.assertIn("unit_counts", result)
        self.assertEqual(result["unit_counts"].shape, (n,))
        self.assertEqual(result["unit_counts"].dtype, np.int32)

        # 4 new signals
        self.assertEqual(result["is_turn_boundary"].shape, (n,))
        self.assertEqual(result["is_turn_boundary"].dtype, np.bool_)
        self.assertEqual(result["cities_conquered"].shape, (n,))
        self.assertEqual(result["cities_conquered"].dtype, np.int32)
        self.assertEqual(result["objective_score_deltas"].shape, (n,))
        self.assertEqual(result["objective_score_deltas"].dtype, np.int32)
        self.assertEqual(result["game_score_deltas"].shape, (n,))
        self.assertEqual(result["game_score_deltas"].dtype, np.int32)

    def test_multi_scenario_and_validation_errors(self) -> None:
        # Solo Conquest + expansion scenario with merged extra expansion
        solo = self.PyVecEnv(
            num_envs=2, base_seed=42, hero="arythea", scenario_id="solo_conquest",
        )
        self.assertEqual(solo.num_envs(), 2)
        self.assertEqual(solo.heroes(), ["arythea", "arythea"])
        self.assertGreater(int(solo.encode_batch()["action_counts"][0]), 0)

        volkare = self.PyVecEnv(
            num_envs=1,
            base_seed=42,
            hero="wolfhawk",
            scenario_id="volkares_return_1p",
            enabled_expansions=["krang"],
        )
        self.assertEqual(volkare.heroes(), ["wolfhawk"])

        # Multiplayer scenario, unknown scenario, unknown expansion, num_envs=0, action len mismatch -> ValueError
        with self.assertRaises(ValueError):
            self.PyVecEnv(num_envs=1, scenario_id="full_conquest_2p")
        with self.assertRaises(ValueError):
            self.PyVecEnv(num_envs=1, scenario_id="nonexistent_scenario")
        with self.assertRaises(ValueError):
            self.PyVecEnv(num_envs=1, enabled_expansions=["nonexistent_expansion"])
        with self.assertRaises(ValueError):
            self.PyVecEnv(num_envs=0)
        with self.assertRaises(ValueError):
            solo.step_batch([0])

    def test_random_hero_rotates_all_seven_heroes_on_create_and_reset(self) -> None:
        from mage_knight_sdk.sim.hero_selection import ALL_HEROES

        hero_count = len(ALL_HEROES)
        canonical_heroes = self.PyVecEnv(
            num_envs=hero_count,
            base_seed=0,
            hero="random",
            scenario_id="solo_conquest",
        ).heroes()
        self.assertEqual(len(canonical_heroes), hero_count)
        self.assertEqual(set(canonical_heroes), set(ALL_HEROES))

        base_seed = 3
        env = self.PyVecEnv(
            num_envs=hero_count,
            base_seed=base_seed,
            hero="RANDOM",
            max_steps=1,
            scenario_id="solo_conquest",
        )
        expected_initial = [canonical_heroes[(base_seed + i) % hero_count] for i in range(hero_count)]
        self.assertEqual(env.heroes(), expected_initial)
        self.assertEqual(env.seeds(), [base_seed + i for i in range(hero_count)])

        # Auto-reset rotates heroes deterministically with the new seeds
        res = env.step_batch([0] * hero_count)
        self.assertTrue(bool(np.all(res["dones"])))
        new_seeds = env.seeds()
        self.assertEqual(new_seeds, [base_seed + hero_count + i for i in range(hero_count)])
        self.assertEqual(env.heroes(), [canonical_heroes[s % hero_count] for s in new_seeds])

    def test_gil_release_allows_concurrent_python_thread_progress(self) -> None:
        import json
        import threading
        import time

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
            # If Rust held the GIL for the native call, the worker would freeze for the
            # entire native duration (max_gap >= ~0.95 * elapsed).
            self.assertLess(
                max_gap,
                0.75 * elapsed,
                f"{label}: worker stalled for {max_gap*1000:.2f}ms out of {elapsed*1000:.2f}ms (GIL not released)",
            )

        # 1. PyVecEnv.__new__ has zero post-detach Python FFI work before returning
        assert_gil_released_during(
            "PyVecEnv.__new__",
            lambda: self.PyVecEnv(
                num_envs=256, base_seed=1, hero="random", scenario_id="solo_conquest",
            ),
        )

        # 2. step_batch with combat_oracle on 256 CombatDrill envs spends >95% time inside Rust
        drill_json = json.dumps({
            "type": "CombatDrill",
            "enemy_tokens": ["diggers_1"],
            "is_fortified": False,
        })
        drill_env = self.PyVecEnv(
            num_envs=256,
            base_seed=1,
            hero="arythea",
            max_steps=50,
            scenario=drill_json,
            combat_oracle=True,
        )
        actions = [0] * 256
        assert_gil_released_during("PyVecEnv.step_batch", lambda: drill_env.step_batch(actions))


class TestSearchStateApi(unittest.TestCase):
    """Hypothetical states must remain isolated from the live PyVecEnv batch."""

    def setUp(self) -> None:
        from mk_python import (
            PyVecEnv,
            SEARCH_COMBAT_CHEAP_DEFAULT_NODE_LIMIT,
            SEARCH_COMBAT_CHEAP_MAX_NODE_LIMIT,
            SEARCH_COMBAT_MODE_CHEAP,
        )
        self.env = PyVecEnv(num_envs=2, base_seed=42, max_steps=500)
        self.cheap_combat_mode = SEARCH_COMBAT_MODE_CHEAP
        self.cheap_default_node_limit = SEARCH_COMBAT_CHEAP_DEFAULT_NODE_LIMIT
        self.cheap_max_node_limit = SEARCH_COMBAT_CHEAP_MAX_NODE_LIMIT

    @staticmethod
    def _copy_batch(batch: dict) -> dict:
        return {
            key: value.copy() if isinstance(value, np.ndarray) else value
            for key, value in batch.items()
        }

    @staticmethod
    def _assert_batches_equal(left: dict, right: dict) -> None:
        assert left.keys() == right.keys()
        for key in left:
            if isinstance(left[key], np.ndarray):
                np.testing.assert_array_equal(left[key], right[key], err_msg=key)
            else:
                assert left[key] == right[key], key

    def test_fork_step_encode_and_drop_are_isolated(self) -> None:
        real_before = self._copy_batch(self.env.encode_batch())
        roots = self.env.fork_roots([0, 1, 0])
        self.assertEqual(len(roots), 3)
        self.assertEqual(len(set(roots)), 3)
        self.assertEqual(self.env.search_state_count(), 3)
        self._assert_batches_equal(
            real_before,
            self.env.encode_search_batch(roots[:2]),
        )

        root_batch = self.env.encode_search_batch(roots)
        self.assertEqual(root_batch["state_scalars"].shape[0], 3)
        np.testing.assert_array_equal(
            root_batch["state_scalars"][0], root_batch["state_scalars"][2],
        )
        self.assertEqual(root_batch["action_counts"][0], root_batch["action_counts"][2])

        parent_before = self._copy_batch(self.env.encode_search_batch([roots[0]]))
        parent_action_count = int(parent_before["action_counts"][0])
        children = self.env.step_search_batch(
            [roots[0], roots[0]],
            [0, parent_action_count - 1],
            self.cheap_combat_mode,
        )
        self.assertEqual(len(children), 2)
        self.assertEqual(self.env.search_state_count(), 5)
        self._assert_batches_equal(
            parent_before,
            self.env.encode_search_batch([roots[0]]),
        )

        # Neither search branching nor search encoding may alter the real environments.
        self._assert_batches_equal(real_before, self.env.encode_batch())

        self.assertEqual(self.env.drop_search_states(roots + children), 5)
        self.assertEqual(self.env.drop_search_states(roots), 0)
        self.assertEqual(self.env.search_state_count(), 0)

    def test_search_api_rejects_invalid_inputs(self) -> None:
        root = self.env.fork_roots([0])[0]
        with self.assertRaises(ValueError):
            self.env.step_search_batch([root], [], self.cheap_combat_mode)
        with self.assertRaises(ValueError):
            self.env.step_search_batch([root], [0], "unknown")
        with self.assertRaises(ValueError):
            self.env.step_search_batch([root], [0], f"{self.cheap_combat_mode}:0")
        with self.assertRaises(ValueError):
            self.env.step_search_batch(
                [root],
                [0],
                f"{self.cheap_combat_mode}:{self.cheap_max_node_limit + 1}",
            )
        with self.assertRaises(ValueError):
            self.env.encode_search_batch([])
        self.env.drop_search_states([root])
        with self.assertRaises(ValueError):
            self.env.encode_search_batch([root])

    def test_cheap_mode_exports_tunable_budget(self) -> None:
        self.assertGreater(self.cheap_default_node_limit, 0)
        self.assertLessEqual(
            self.cheap_default_node_limit,
            self.cheap_max_node_limit,
        )
        root = self.env.fork_roots([0])[0]
        child = self.env.step_search_batch(
            [root],
            [0],
            f"{self.cheap_combat_mode}:{self.cheap_default_node_limit}",
        )[0]
        self.assertEqual(self.env.search_state_count(), 2)
        self.env.drop_search_states([root, child])


class TestBatchedForward(unittest.TestCase):
    """Tests for the batched forward pass on _EmbeddingActionScoringNetwork."""

    def setUp(self) -> None:
        from mage_knight_sdk.sim.rl.policy_gradient import (
            PolicyGradientConfig,
            ReinforcePolicy,
        )
        self.config = PolicyGradientConfig(
            hidden_size=64,
            embedding_dim=8,
            device="cpu",
        )
        self.policy = ReinforcePolicy(self.config)

    def test_forward_batch_shapes(self) -> None:
        """forward_batch should produce (N, max_M) logits and (N,) values."""
        from mk_python import PyVecEnv

        n = 4
        env = PyVecEnv(num_envs=n, base_seed=42)
        batch = env.encode_batch()

        import torch
        net = self.policy._network
        with torch.no_grad():
            logits, values = net.forward_batch(batch, torch.device("cpu"))

        self.assertEqual(values.shape, (n,))
        max_m = int(batch["action_counts"].max())
        self.assertEqual(logits.shape, (n, max_m))

        # Invalid positions should be -inf
        for i in range(n):
            ac = int(batch["action_counts"][i])
            if ac < max_m:
                self.assertTrue(
                    logits[i, ac:].eq(float("-inf")).all(),
                    f"Env {i}: positions after action_count should be -inf",
                )

    def test_choose_actions_batch(self) -> None:
        """choose_actions_batch should return valid action indices."""
        from mk_python import PyVecEnv

        n = 8
        env = PyVecEnv(num_envs=n, base_seed=1)
        batch = env.encode_batch()

        actions, log_probs, values = self.policy.choose_actions_batch(batch)

        self.assertEqual(actions.shape, (n,))
        self.assertEqual(log_probs.shape, (n,))
        self.assertEqual(values.shape, (n,))
        self.assertEqual(actions.dtype, np.int32)
        self.assertEqual(log_probs.dtype, np.float32)

        # All actions should be within valid range
        for i in range(n):
            ac = int(batch["action_counts"][i])
            self.assertGreaterEqual(actions[i], 0)
            self.assertLess(actions[i], ac, f"Env {i}: action {actions[i]} >= count {ac}")

    def test_choose_actions_batch_log_probs_finite(self) -> None:
        """Log probs should be finite (no NaN or -inf for selected actions)."""
        from mk_python import PyVecEnv

        n = 16
        env = PyVecEnv(num_envs=n, base_seed=100)
        batch = env.encode_batch()

        actions, log_probs, values = self.policy.choose_actions_batch(batch)

        self.assertTrue(
            np.all(np.isfinite(log_probs)),
            f"Non-finite log_probs: {log_probs}",
        )
        self.assertTrue(
            np.all(np.isfinite(values)),
            f"Non-finite values: {values}",
        )


class TestVecEnvRunner(unittest.TestCase):
    """Tests for the VecEnv collection loop."""

    def test_terminal_end_bonus_is_not_applied_to_hard_limit(self) -> None:
        """A time-limit truncation must not be rewarded as a natural ending."""
        from mk_python import PyVecEnv
        from mage_knight_sdk.sim.rl.policy_gradient import (
            PolicyGradientConfig,
            ReinforcePolicy,
        )
        from mage_knight_sdk.sim.rl.rewards import RewardConfig
        from mage_knight_sdk.sim.rl.vec_env_runner import collect_vecenv_rollout

        policy = ReinforcePolicy(PolicyGradientConfig(
            hidden_size=32, embedding_dim=8, device="cpu",
        ))
        env = PyVecEnv(num_envs=2, base_seed=42, max_steps=1)
        rewards = RewardConfig(
            fame_delta_scale=0.0,
            terminal_end_bonus=7.0,
            terminal_fame_scale=5.0,
            terminal_max_steps_penalty=0.0,
        )

        result = collect_vecenv_rollout(env, policy, rewards, total_steps=2)

        self.assertEqual(result.total_episodes, 2)
        self.assertTrue(all(meta.truncated for meta in result.episode_metas))
        self.assertTrue(
            all(meta.termination_cause == "hard_limit" for meta in result.episode_metas)
        )
        for episode in result.episodes:
            self.assertAlmostEqual(sum(t.reward for t in episode), 0.0)

    def test_terminal_fame_reward_is_applied_to_natural_end(self) -> None:
        """Natural endings receive final fame through the dedicated scale."""
        from mk_python import PyVecEnv
        from mage_knight_sdk.sim.rl.curriculum import TrainingScenario
        from mage_knight_sdk.sim.rl.policy_gradient import (
            PolicyGradientConfig,
            ReinforcePolicy,
        )
        from mage_knight_sdk.sim.rl.rewards import RewardConfig
        from mage_knight_sdk.sim.rl.vec_env_runner import collect_vecenv_rollout

        scenario = TrainingScenario.combat_drill(
            enemy_tokens=["diggers_1"],
            hand_override=["rage", "determination", "stamina"],
        ).to_rust_json()
        env = PyVecEnv(
            num_envs=2,
            base_seed=42,
            max_steps=20,
            scenario=scenario,
            combat_oracle=True,
        )
        policy = ReinforcePolicy(PolicyGradientConfig(
            hidden_size=32, embedding_dim=8, device="cpu",
        ))
        rewards = RewardConfig(
            fame_delta_scale=0.0,
            terminal_fame_scale=0.5,
            terminal_max_steps_penalty=-3.0,
        )

        result = collect_vecenv_rollout(env, policy, rewards, total_steps=2)

        self.assertEqual(result.total_episodes, 2)
        for episode, meta in zip(result.episodes, result.episode_metas):
            self.assertFalse(meta.truncated)
            self.assertEqual(meta.termination_cause, "natural_end")
            expected = 0.5 * meta.total_fame_delta
            self.assertAlmostEqual(sum(t.reward for t in episode), expected)
            self.assertAlmostEqual(meta.reward_breakdown.terminal_fame, expected)
            self.assertAlmostEqual(meta.reward_breakdown.terminal_bonus, 0.0)

    def test_zero_fame_cutoff_has_distinct_termination_cause(self) -> None:
        from mk_python import PyVecEnv
        from mage_knight_sdk.sim.rl.policy_gradient import (
            PolicyGradientConfig,
            ReinforcePolicy,
        )
        from mage_knight_sdk.sim.rl.rewards import RewardConfig
        from mage_knight_sdk.sim.rl.vec_env_runner import collect_vecenv_rollout

        env = PyVecEnv(
            num_envs=2,
            base_seed=42,
            max_steps=10,
            early_term_fame_step=1,
        )
        policy = ReinforcePolicy(PolicyGradientConfig(
            hidden_size=32, embedding_dim=8, device="cpu",
        ))

        result = collect_vecenv_rollout(
            env,
            policy,
            RewardConfig(fame_delta_scale=0.0),
            total_steps=2,
        )

        self.assertEqual(result.total_episodes, 2)
        self.assertTrue(
            all(
                meta.termination_cause == "early_zero_fame"
                for meta in result.episode_metas
            )
        )

    def test_terminal_max_steps_penalty_is_applied_to_hard_limit(self) -> None:
        """A hard environment time limit receives its configured penalty."""
        from mk_python import PyVecEnv
        from mage_knight_sdk.sim.rl.policy_gradient import (
            PolicyGradientConfig,
            ReinforcePolicy,
        )
        from mage_knight_sdk.sim.rl.rewards import RewardConfig
        from mage_knight_sdk.sim.rl.vec_env_runner import collect_vecenv_rollout

        policy = ReinforcePolicy(PolicyGradientConfig(
            hidden_size=32, embedding_dim=8, device="cpu",
        ))
        env = PyVecEnv(num_envs=2, base_seed=42, max_steps=1)
        rewards = RewardConfig(
            fame_delta_scale=0.0,
            terminal_end_bonus=0.0,
            terminal_max_steps_penalty=-3.0,
        )

        result = collect_vecenv_rollout(env, policy, rewards, total_steps=2)

        self.assertEqual(result.total_episodes, 2)
        for episode in result.episodes:
            self.assertAlmostEqual(sum(t.reward for t in episode), -3.0)

    def test_hard_limit_captures_post_step_bootstrap_value(self) -> None:
        """The runner evaluates the pre-reset resulting state at truncation."""
        from mk_python import PyVecEnv
        from mage_knight_sdk.sim.rl.policy_gradient import (
            PolicyGradientConfig,
            ReinforcePolicy,
        )
        from mage_knight_sdk.sim.rl.rewards import RewardConfig
        from mage_knight_sdk.sim.rl.vec_env_runner import collect_vecenv_rollout

        policy = ReinforcePolicy(PolicyGradientConfig(
            hidden_size=32, embedding_dim=8, device="cpu",
        ))
        evaluated_batches: list[dict] = []

        def fixed_post_step_values(batch: dict) -> np.ndarray:
            evaluated_batches.append(batch)
            return np.full(len(batch["action_counts"]), 7.0, dtype=np.float32)

        policy.evaluate_values_batch = fixed_post_step_values  # type: ignore[method-assign]
        env = PyVecEnv(num_envs=2, base_seed=42, max_steps=1)

        result = collect_vecenv_rollout(
            env,
            policy,
            RewardConfig(fame_delta_scale=0.0, terminal_max_steps_penalty=0.0),
            total_steps=2,
        )

        self.assertEqual(len(evaluated_batches), 1)
        self.assertEqual(len(evaluated_batches[0]["action_counts"]), 2)
        for episode in result.episodes:
            self.assertAlmostEqual(episode[-1].bootstrap_value or 0.0, 7.0)

    def test_collect_rollout(self) -> None:
        """Collect a small rollout and verify structure."""
        from mk_python import PyVecEnv
        from mage_knight_sdk.sim.rl.policy_gradient import (
            PolicyGradientConfig,
            ReinforcePolicy,
        )
        from mage_knight_sdk.sim.rl.rewards import RewardConfig
        from mage_knight_sdk.sim.rl.vec_env_runner import collect_vecenv_rollout

        policy = ReinforcePolicy(PolicyGradientConfig(
            hidden_size=32, embedding_dim=8, device="cpu",
        ))
        reward_config = RewardConfig()
        env = PyVecEnv(num_envs=4, base_seed=42, max_steps=50)

        result = collect_vecenv_rollout(env, policy, reward_config, total_steps=200)

        self.assertGreater(result.total_steps, 0)
        self.assertGreaterEqual(result.total_steps, 200)
        # With max_steps=50 and 200 total steps, we should have some episodes
        self.assertGreater(result.total_episodes, 0)

        # Check first episode structure
        ep = result.episodes[0]
        self.assertGreater(len(ep), 0)

        vt = ep[0]
        self.assertEqual(vt.state_scalars.shape, (STATE_SCALAR_DIM,))
        self.assertEqual(vt.state_ids.shape, (3,))
        self.assertGreater(vt.action_ids.shape[0], 0)

    def test_vec_transition_to_transition(self) -> None:
        """VecTransition should convert to Transition for optimize_ppo."""
        from mk_python import PyVecEnv
        from mage_knight_sdk.sim.rl.policy_gradient import (
            PolicyGradientConfig,
            ReinforcePolicy,
        )
        from mage_knight_sdk.sim.rl.rewards import RewardConfig
        from mage_knight_sdk.sim.rl.vec_env_runner import (
            collect_vecenv_rollout,
            vec_transition_to_transition,
        )

        policy = ReinforcePolicy(PolicyGradientConfig(
            hidden_size=32, embedding_dim=8, device="cpu",
        ))
        env = PyVecEnv(num_envs=2, base_seed=42, max_steps=20)

        result = collect_vecenv_rollout(env, policy, RewardConfig(), total_steps=100)
        self.assertGreater(len(result.episodes), 0)

        vt = result.episodes[0][0]
        t = vec_transition_to_transition(vt)

        self.assertEqual(len(t.encoded_step.state.scalars), STATE_SCALAR_DIM)
        self.assertGreater(len(t.encoded_step.actions), 0)
        self.assertIsInstance(t.reward, float)

    def test_vec_transition_preserves_target_enemy_ids(self) -> None:
        """VecTransition must preserve action_target_enemy_ids for PPO parity."""
        from mk_python import PyVecEnv
        import torch
        from mage_knight_sdk.sim.rl.policy_gradient import (
            PolicyGradientConfig,
            ReinforcePolicy,
        )
        from mage_knight_sdk.sim.rl.vec_env_runner import (
            _extract_vec_transition,
            vec_transition_to_transition,
        )

        # Build a realistic 2-env batch from PyVecEnv, then inject multi-target enemy IDs.
        env = PyVecEnv(num_envs=2, base_seed=42, max_steps=20)
        batch = env.encode_batch()
        n = 2
        max_m = int(batch["max_actions"])
        ac0 = int(batch["action_counts"][0])
        ac1 = int(batch["action_counts"][1])
        self.assertGreaterEqual(ac0, 2)
        self.assertGreaterEqual(ac1, 2)

        # Construct CSR offsets: env 0 action 1 targets [12, 34]; env 1 action 0 targets [56]
        target_ids: list[int] = []
        offsets = np.zeros(n * (max_m + 1), dtype=np.int32)
        for env_i in range(n):
            base = env_i * (max_m + 1)
            for j in range(max_m):
                offsets[base + j] = len(target_ids)
                if env_i == 0 and j == 1:
                    target_ids.extend([12, 34])
                elif env_i == 1 and j == 0:
                    target_ids.extend([56])
            offsets[base + max_m] = len(target_ids)

        batch["action_target_offsets"] = offsets
        batch["action_target_ids"] = np.array(target_ids, dtype=np.int32)

        vt0 = _extract_vec_transition(batch, 0, action_index=1, log_prob=-0.5, value=0.1, reward=0.0)
        vt1 = _extract_vec_transition(batch, 1, action_index=0, log_prob=-0.3, value=0.2, reward=0.0)
        t0 = vec_transition_to_transition(vt0)
        t1 = vec_transition_to_transition(vt1)

        self.assertEqual(t0.encoded_step.actions[0].target_enemy_ids, [])
        self.assertEqual(t0.encoded_step.actions[1].target_enemy_ids, [12, 34])
        self.assertEqual(t1.encoded_step.actions[0].target_enemy_ids, [56])
        self.assertEqual(t1.encoded_step.actions[1].target_enemy_ids, [])

        # Rollout forward_batch and PPO single-step forward must produce identical logits.
        policy = ReinforcePolicy(PolicyGradientConfig(
            hidden_size=32, embedding_dim=8, device="cpu",
        ))
        policy._network.eval()
        with torch.no_grad():
            batch_logits, _ = policy._network.forward_batch(batch, torch.device("cpu"))
            logits0, _ = policy._network.forward(t0.encoded_step, torch.device("cpu"))
            logits1, _ = policy._network.forward(t1.encoded_step, torch.device("cpu"))
        np.testing.assert_allclose(
            batch_logits[0, :ac0].numpy(), logits0.numpy(), atol=1e-5, rtol=1e-5,
        )
        np.testing.assert_allclose(
            batch_logits[1, :ac1].numpy(), logits1.numpy(), atol=1e-5, rtol=1e-5,
        )

    def test_choose_actions_batch_nan_debug_uses_action_counts(self) -> None:
        """NaN debug block must read batch_dict['action_counts'] and log scalars."""
        import io
        from contextlib import redirect_stdout
        from unittest.mock import patch
        from mk_python import PyVecEnv
        import torch
        from mage_knight_sdk.sim.rl.policy_gradient import (
            PolicyGradientConfig,
            ReinforcePolicy,
        )

        env = PyVecEnv(num_envs=2, base_seed=42, max_steps=20)
        batch = env.encode_batch()
        max_m = int(batch["max_actions"])
        expected_count = int(batch["action_counts"][0])

        policy = ReinforcePolicy(PolicyGradientConfig(
            hidden_size=32, embedding_dim=8, device="cpu",
        ))
        nan_logits = torch.full((2, max_m), float("nan"))
        values = torch.zeros(2)

        buf = io.StringIO()
        with (
            patch.object(policy._network, "forward_batch", return_value=(nan_logits, values)),
            redirect_stdout(buf),
        ):
            with self.assertRaises(RuntimeError):
                policy.choose_actions_batch(batch)

        output = buf.getvalue()
        self.assertNotIn("num_actions: ?", output)
        self.assertIn(f"action_counts: {expected_count}", output)
        self.assertIn("action[0] scalars:", output)

    def test_empty_hand_batch_parity_across_forward_batch_single_and_ppo(self) -> None:
        """Empty-hand row batched with non-empty-hand row must match single-step and PPO logits."""
        from mk_python import PyVecEnv
        import torch
        from mage_knight_sdk.sim.rl.policy_gradient import (
            PolicyGradientConfig,
            ReinforcePolicy,
        )
        from mage_knight_sdk.sim.rl.vec_env_runner import (
            _extract_vec_transition,
            vec_transition_to_transition,
        )

        torch.manual_seed(19)
        env = PyVecEnv(num_envs=2, base_seed=42, max_steps=20)
        batch = env.encode_batch()
        self.assertGreater(int(batch["hand_counts"][0]), 0)

        # Make env 1 an empty-hand state while env 0 retains its non-empty hand.
        batch["hand_counts"] = batch["hand_counts"].copy()
        batch["hand_card_ids"] = batch["hand_card_ids"].copy()
        batch["hand_counts"][1] = 0
        batch["hand_card_ids"][1, :] = 0

        ac0 = int(batch["action_counts"][0])
        ac1 = int(batch["action_counts"][1])
        t0 = vec_transition_to_transition(
            _extract_vec_transition(batch, 0, action_index=0, log_prob=-0.5, value=0.0, reward=0.0)
        )
        t1 = vec_transition_to_transition(
            _extract_vec_transition(batch, 1, action_index=0, log_prob=-0.5, value=0.0, reward=0.0)
        )
        self.assertEqual(t1.encoded_step.state.hand_card_ids, [])

        policy = ReinforcePolicy(PolicyGradientConfig(
            hidden_size=32, embedding_dim=8, d_model=32, device="cpu", learning_rate=0.0,
        ))
        net = policy._network
        device = torch.device("cpu")
        net.eval()

        with torch.no_grad():
            batch_logits, _ = net.forward_batch(batch, device)
            single_logits1, _ = net.forward(t1.encoded_step, device)

            # Also verify optimize_ppo's _encode_state_inputs_batched path matches.
            raw = net._precompute_state_raw_tensors([t0, t1], device)
            state_inputs, entity_seq, entity_mask = net._encode_state_inputs_batched(raw, [0, 1])
            state_reprs = net.state_encoder(state_inputs)
            max_a = max(ac0, ac1)
            action_reprs = torch.zeros(2, max_a, 32, device=device)
            action_reprs[0, :ac0] = net.encode_actions(t0.encoded_step, device)
            action_reprs[1, :ac1] = net.encode_actions(t1.encoded_step, device)
            ppo_logits = net.cross_attn_scorer(state_reprs, action_reprs, entity_seq, entity_mask)

        np.testing.assert_allclose(
            batch_logits[1, :ac1].numpy(), single_logits1.numpy(), atol=1e-5, rtol=1e-5,
        )
        np.testing.assert_allclose(
            ppo_logits[1, :ac1].numpy(), single_logits1.numpy(), atol=1e-5, rtol=1e-5,
        )
        np.testing.assert_allclose(
            batch_logits[1, :ac1].numpy(), ppo_logits[1, :ac1].numpy(), atol=1e-5, rtol=1e-5,
        )


if __name__ == "__main__":
    unittest.main()
