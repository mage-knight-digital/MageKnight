"""Tests for vectorized environment (PyVecEnv) and batched forward pass."""

from __future__ import annotations

import unittest

import numpy as np

from mage_knight_sdk.sim.rl.features import STATE_SCALAR_DIM

try:
    from tests.vec_env_helpers import (
        assert_gil_released_during,
        assert_writable_contiguous_arrays,
    )
except ModuleNotFoundError:
    from vec_env_helpers import (
        assert_gil_released_during,
        assert_writable_contiguous_arrays,
    )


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
        assert_writable_contiguous_arrays(self, payload.items())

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

    def test_parameterized_full_game_and_invalid_json_raises_value_error(self) -> None:
        from mage_knight_sdk.sim.rl.curriculum import TrainingScenario

        sc = TrainingScenario.full_game(starting_level=4, city_levels=[2, 4])
        env = self.PyVecEnv(
            num_envs=2,
            base_seed=7,
            hero="random",
            max_steps=5,
            scenario=sc.to_rust_json(),
            scenario_id="solo_conquest",
            encoder_version=2,
        )
        res = env.step_batch([0, 0])
        self.assertTrue(np.all(res["player_levels"] >= 4))
        self.assertFalse(np.any(res["panicked"]))

        # Invalid/unknown-field/incompatible FullGame JSON raises Python ValueError (never panics).
        for bad_scenario, sid in (
            ('{"type":"FullGame","city_level":[2,4]}', "solo_conquest"),
            ('{"type":"FullGame","starting_level":0}', "solo_conquest"),
            ('{"type":"FullGame","starting_level":11}', "solo_conquest"),
            ('{"type":"FullGame","city_levels":[2]}', "solo_conquest"),
            ('{"type":"FullGame","city_levels":[2]}', "first_reconnaissance"),
            ('{"type":"FullGame","starting_level":1}', "lost_relic_solo"),
        ):
            with self.subTest(bad_scenario=bad_scenario, sid=sid):
                with self.assertRaises(ValueError):
                    self.PyVecEnv(
                        num_envs=1,
                        base_seed=1,
                        scenario=bad_scenario,
                        scenario_id=sid,
                        encoder_version=2,
                    )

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

        # 1. PyVecEnv.__new__ has zero post-detach Python FFI work before returning
        assert_gil_released_during(
            self,
            "PyVecEnv.__new__",
            lambda: self.PyVecEnv(
                num_envs=1024, base_seed=1, hero="random", scenario_id="solo_conquest",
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
        assert_gil_released_during(
            self, "PyVecEnv.step_batch", lambda: drill_env.step_batch(actions)
        )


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
    """Tests for the batched forward pass on EntityTransformerNetwork."""

    def setUp(self) -> None:
        from mage_knight_sdk.sim.rl.policy_gradient import (
            PolicyGradientConfig,
            ReinforcePolicy,
        )
        self.config = PolicyGradientConfig(
            embedding_dim=8,
            d_model=32,
            n_heads=2,
            n_layers=1,
            ffn_mult=2,
            device="cpu",
        )
        self.policy = ReinforcePolicy(self.config)

    def test_forward_batch_shapes(self) -> None:
        """forward_batch should produce (N, max_M) logits and (N,) values."""
        from mk_python import PyVecEnv

        n = 4
        env = PyVecEnv(num_envs=n, base_seed=42, encoder_version=2)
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
        env = PyVecEnv(num_envs=n, base_seed=1, encoder_version=2)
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
        env = PyVecEnv(num_envs=n, base_seed=100, encoder_version=2)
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
    """Tests for fixed-horizon CSR rollout collection, slicing, and GAE matrix."""

    @staticmethod
    def _small_config(**overrides: object):
        from mage_knight_sdk.sim.rl.policy_gradient import PolicyGradientConfig

        params: dict[str, object] = {
            "embedding_dim": 8,
            "d_model": 32,
            "n_heads": 2,
            "n_layers": 1,
            "ffn_mult": 2,
            "device": "cpu",
        }
        params.update(overrides)
        return PolicyGradientConfig(**params)  # type: ignore[arg-type]

    def test_terminal_end_bonus_is_not_applied_to_hard_limit(self) -> None:
        """A time-limit truncation must not be rewarded as a natural ending."""
        from mk_python import PyVecEnv
        from mage_knight_sdk.sim.rl.policy_gradient import ReinforcePolicy
        from mage_knight_sdk.sim.rl.rewards import RewardConfig
        from mage_knight_sdk.sim.rl.vec_env_runner import collect_fixed_horizon_rollout

        policy = ReinforcePolicy(self._small_config())
        env = PyVecEnv(num_envs=2, base_seed=42, max_steps=1, encoder_version=2)
        rewards = RewardConfig(
            fame_delta_scale=0.0,
            terminal_end_bonus=7.0,
            terminal_fame_scale=5.0,
            terminal_max_steps_penalty=0.0,
        )

        result = collect_fixed_horizon_rollout(env, policy, rewards, rollout_steps=1)

        self.assertEqual(result.total_episodes, 2)
        self.assertTrue(all(meta.truncated for meta in result.episode_metas))
        self.assertTrue(
            all(meta.termination_cause == "hard_limit" for meta in result.episode_metas)
        )
        for env_i, meta in enumerate(result.episode_metas):
            self.assertAlmostEqual(meta.total_reward, 0.0)
            self.assertAlmostEqual(float(result.batch.rewards[0, env_i]), 0.0)

    def test_terminal_fame_reward_is_applied_to_natural_end(self) -> None:
        """Natural endings receive final fame through the dedicated scale."""
        from mk_python import PyVecEnv
        from mage_knight_sdk.sim.rl.curriculum import TrainingScenario
        from mage_knight_sdk.sim.rl.policy_gradient import ReinforcePolicy
        from mage_knight_sdk.sim.rl.rewards import RewardConfig
        from mage_knight_sdk.sim.rl.vec_env_runner import collect_fixed_horizon_rollout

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
            encoder_version=2,
        )
        policy = ReinforcePolicy(self._small_config())
        rewards = RewardConfig(
            fame_delta_scale=0.0,
            terminal_fame_scale=0.5,
            terminal_max_steps_penalty=-3.0,
        )

        result = collect_fixed_horizon_rollout(env, policy, rewards, rollout_steps=1)

        self.assertEqual(result.total_episodes, 2)
        for env_i, meta in enumerate(result.episode_metas):
            self.assertFalse(meta.truncated)
            self.assertEqual(meta.termination_cause, "natural_end")
            expected = 0.5 * meta.total_fame_delta
            self.assertAlmostEqual(meta.total_reward, expected)
            self.assertAlmostEqual(float(result.batch.rewards[0, env_i]), expected)
            self.assertAlmostEqual(meta.reward_breakdown.terminal_fame, expected)
            self.assertAlmostEqual(meta.reward_breakdown.terminal_bonus, 0.0)

    def test_zero_fame_cutoff_has_distinct_termination_cause(self) -> None:
        from mk_python import PyVecEnv
        from mage_knight_sdk.sim.rl.policy_gradient import ReinforcePolicy
        from mage_knight_sdk.sim.rl.rewards import RewardConfig
        from mage_knight_sdk.sim.rl.vec_env_runner import collect_fixed_horizon_rollout

        env = PyVecEnv(
            num_envs=2,
            base_seed=42,
            max_steps=10,
            early_term_fame_step=1,
            encoder_version=2,
        )
        policy = ReinforcePolicy(self._small_config())

        result = collect_fixed_horizon_rollout(
            env,
            policy,
            RewardConfig(fame_delta_scale=0.0),
            rollout_steps=1,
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
        from mage_knight_sdk.sim.rl.policy_gradient import ReinforcePolicy
        from mage_knight_sdk.sim.rl.rewards import RewardConfig
        from mage_knight_sdk.sim.rl.vec_env_runner import collect_fixed_horizon_rollout

        policy = ReinforcePolicy(self._small_config())
        env = PyVecEnv(num_envs=2, base_seed=42, max_steps=1, encoder_version=2)
        rewards = RewardConfig(
            fame_delta_scale=0.0,
            terminal_end_bonus=0.0,
            terminal_max_steps_penalty=-3.0,
        )

        result = collect_fixed_horizon_rollout(env, policy, rewards, rollout_steps=1)

        self.assertEqual(result.total_episodes, 2)
        for env_i, meta in enumerate(result.episode_metas):
            self.assertAlmostEqual(meta.total_reward, -3.0)
            self.assertAlmostEqual(float(result.batch.rewards[0, env_i]), -3.0)

    def test_simultaneous_horizon_and_truncation_bootstraps_from_pre_reset_not_final_batch(
        self,
    ) -> None:
        """When t == T-1 and truncated[T-1, i] == True, GAE MUST use bootstrap_values, not final_values."""
        from mk_python import PyVecEnv
        from mage_knight_sdk.sim.rl.policy_gradient import ReinforcePolicy
        from mage_knight_sdk.sim.rl.rewards import RewardConfig
        from mage_knight_sdk.sim.rl.vec_env_runner import (
            collect_fixed_horizon_rollout,
            compute_gae_matrix,
        )

        policy = ReinforcePolicy(self._small_config())
        eval_calls: list[int] = []

        # Call 1 is pre-reset bootstrap_batch (+17.0); call 2 is post-reset final_batch (-99.0).
        def scripted_eval_values(batch: dict) -> np.ndarray:
            eval_calls.append(len(batch["action_counts"]))
            val = 17.0 if len(eval_calls) == 1 else -99.0
            return np.full(len(batch["action_counts"]), val, dtype=np.float32)

        policy.evaluate_values_batch = scripted_eval_values  # type: ignore[method-assign]
        env = PyVecEnv(num_envs=2, base_seed=42, max_steps=3, encoder_version=2)

        result = collect_fixed_horizon_rollout(
            env,
            policy,
            RewardConfig(fame_delta_scale=0.0, terminal_max_steps_penalty=-2.0),
            rollout_steps=3,
        )

        self.assertEqual(eval_calls, [2, 2])
        batch = result.batch
        self.assertTrue(bool(np.all(batch.dones[2])))
        self.assertTrue(bool(np.all(batch.truncated[2])))
        np.testing.assert_allclose(batch.bootstrap_values[2], [17.0, 17.0])
        np.testing.assert_allclose(batch.final_values, [-99.0, -99.0])

        gamma = 0.9
        advantages, returns = compute_gae_matrix(batch, gamma=gamma, gae_lambda=0.95)
        for env_i in range(2):
            expected_ret = float(batch.rewards[2, env_i]) + gamma * 17.0
            self.assertAlmostEqual(float(returns[2, env_i]), expected_ret, places=4)
            self.assertAlmostEqual(
                float(advantages[2, env_i]),
                expected_ret - float(batch.values[2, env_i]),
                places=4,
            )

        # Verify ongoing env at t == T-1 DOES use final_values (-99.0) when not done.
        batch_mixed = result.batch
        batch_mixed.dones[2, 1] = False
        batch_mixed.truncated[2, 1] = False
        _, mixed_returns = compute_gae_matrix(batch_mixed, gamma=gamma, gae_lambda=0.95)
        self.assertAlmostEqual(
            float(mixed_returns[2, 0]),
            float(batch_mixed.rewards[2, 0]) + gamma * 17.0,
            places=4,
        )
        self.assertAlmostEqual(
            float(mixed_returns[2, 1]),
            float(batch_mixed.rewards[2, 1]) + gamma * (-99.0),
            places=4,
        )

    def test_missing_bootstrap_value_for_truncated_env_raises_value_error(self) -> None:
        """Missing bootstrap_batch on a truncated step must fail fast instead of silently using 0.0."""
        from mk_python import PyVecEnv
        from mage_knight_sdk.sim.rl.policy_gradient import (
            ReinforcePolicy,
        )
        from mage_knight_sdk.sim.rl.rewards import RewardConfig
        from mage_knight_sdk.sim.rl.vec_env_runner import collect_fixed_horizon_rollout

        class MissingBootstrapEnv:
            def __init__(self, inner: PyVecEnv) -> None:
                self._inner = inner

            def num_envs(self) -> int:
                return self._inner.num_envs()

            def seeds(self) -> list[int]:
                return self._inner.seeds()

            def heroes(self) -> list[str]:
                return self._inner.heroes()

            def encode_batch(self) -> dict:
                return self._inner.encode_batch()

            def step_batch(self, actions) -> dict:
                res = dict(self._inner.step_batch(actions))
                res["bootstrap_batch"] = None
                res["bootstrap_indices"] = np.empty(0, dtype=np.int32)
                return res

        policy = ReinforcePolicy(self._small_config())
        env = MissingBootstrapEnv(PyVecEnv(num_envs=2, base_seed=42, max_steps=1, encoder_version=2))
        with self.assertRaisesRegex(ValueError, "missing its post-step bootstrap value"):
            collect_fixed_horizon_rollout(env, policy, RewardConfig(), rollout_steps=1)

    def test_fixed_horizon_rollout_caches_final_batch_and_tracks_hero_across_horizons(
        self,
    ) -> None:
        """EpisodeTracker caches final_batch as step 0 of next rollout and records hero/cities."""
        from mk_python import PyVecEnv
        from mage_knight_sdk.sim.rl.policy_gradient import (
            ReinforcePolicy,
        )
        from mage_knight_sdk.sim.rl.rewards import RewardConfig
        from mage_knight_sdk.sim.rl.vec_env_runner import (
            EpisodeTracker,
            collect_fixed_horizon_rollout,
            compute_gae_matrix,
        )

        class CountingVecEnv:
            def __init__(self, inner: PyVecEnv) -> None:
                self._inner = inner
                self.encode_calls = 0

            def num_envs(self) -> int:
                return self._inner.num_envs()

            def seeds(self) -> list[int]:
                return self._inner.seeds()

            def heroes(self) -> list[str]:
                return self._inner.heroes()

            def encode_batch(self) -> dict:
                self.encode_calls += 1
                return self._inner.encode_batch()

            def step_batch(self, actions) -> dict:
                return self._inner.step_batch(actions)

        policy = ReinforcePolicy(self._small_config())
        inner = PyVecEnv(
            num_envs=4,
            base_seed=42,
            hero="random",
            scenario_id="solo_conquest",
            max_steps=10,
            encoder_version=2,
        )
        initial_heroes = list(inner.heroes())
        env = CountingVecEnv(inner)
        tracker = EpisodeTracker()

        # Rollout 1 (T=6): episodes straddle the boundary (max_steps=10).
        from mage_knight_sdk.sim.rl.features import STATE_ID_COUNT_V2, STATE_SCALAR_DIM_V2

        r1 = collect_fixed_horizon_rollout(env, policy, RewardConfig(), rollout_steps=6, tracker=tracker)
        self.assertEqual(env.encode_calls, 7)  # 6 steps + 1 final_batch
        self.assertIsNotNone(tracker.cached_batch)
        self.assertEqual(r1.batch.state_scalars.shape, (6, 4, STATE_SCALAR_DIM_V2))
        self.assertEqual(r1.batch.state_ids.shape, (6, 4, STATE_ID_COUNT_V2))
        self.assertEqual(r1.batch.is_turn_boundary.shape, (6, 4))
        self.assertEqual(r1.total_steps, 24)

        # Rollout 2 (T=6): reuses cached_batch for step 0 -> only 6 encode calls (5 steps + 1 final_batch).
        r2 = collect_fixed_horizon_rollout(env, policy, RewardConfig(), rollout_steps=6, tracker=tracker)
        self.assertEqual(env.encode_calls, 13)
        self.assertEqual(r2.total_episodes, 4)
        self.assertEqual([m.hero for m in r2.episode_metas], initial_heroes)
        self.assertTrue(all(m.steps == 10 for m in r2.episode_metas))
        self.assertTrue(all(m.cities_conquered >= 0 for m in r2.episode_metas))

        adv, ret = compute_gae_matrix(r2.batch, gamma=0.99, gae_lambda=0.95)
        opt_stats = policy.optimize_ppo_batch(r2.batch, advantages=adv, returns=ret, ppo_epochs=1, mini_batch_size=8)
        self.assertEqual(opt_stats.action_count, 24)
        self.assertTrue(np.isfinite(opt_stats.loss))

    def test_empty_entity_pools_slice_minibatch_without_oob(self) -> None:
        """All-empty v2 entity sequences in a mini-batch must yield (bs, 0) entity tensors with zero counts."""
        import torch
        from mage_knight_sdk.sim.rl.features import (
            ACTION_ID_COUNT,
            ACTION_SCALAR_DIM,
            ENTITY_ID_COUNT_V2,
            ENTITY_SCALAR_DIM_V2,
            STATE_SCALAR_DIM_V2,
            EncodedStepV2,
        )
        from mage_knight_sdk.sim.rl.policy_gradient import (
            ReinforcePolicy,
            Transition,
        )
        from mage_knight_sdk.sim.rl.vec_env_runner import RolloutBatch

        empty_step = EncodedStepV2(
            state_scalars=np.zeros((STATE_SCALAR_DIM_V2,), dtype=np.float32),
            state_ids=np.array([1, 0, 0, 1, 0], dtype=np.int32),
            entity_types=np.empty((0,), dtype=np.int32),
            entity_ids=np.empty((0, ENTITY_ID_COUNT_V2), dtype=np.int32),
            entity_scalars=np.empty((0, ENTITY_SCALAR_DIM_V2), dtype=np.float32),
            action_ids=np.array([[1, 1, 0, 0, 0, 0], [2, 1, 0, 0, 0, 0]], dtype=np.int32),
            action_scalars=np.vstack([
                np.zeros(ACTION_SCALAR_DIM, dtype=np.float32),
                np.ones(ACTION_SCALAR_DIM, dtype=np.float32),
            ]),
            action_target_entity_idx=np.array([-1, -1], dtype=np.int32),
            action_secondary_entity_idx=np.array([-1, -1], dtype=np.int32),
            action_target_offsets=np.zeros((3,), dtype=np.int32),
            action_target_ids=np.empty((0,), dtype=np.int32),
            action_target_entity_offsets=np.zeros((3,), dtype=np.int32),
            action_target_entity_indices=np.empty((0,), dtype=np.int32),
        )
        transitions = [
            Transition(
                encoded_step=empty_step,
                action_index=0,
                log_prob=-0.69,
                value=0.1,
                reward=0.5,
            )
            for _ in range(3)
        ]
        batch = RolloutBatch.from_transitions(transitions, [0.1, 0.2, 0.3], [0.5, 0.6, 0.7])
        self.assertEqual(batch.entities.types.shape, (0,))
        self.assertEqual(batch.action_target_ids.shape, (0,))
        self.assertEqual(batch.action_target_entity_indices.shape, (0,))

        device = torch.device("cpu")
        mb = batch.slice_minibatch(torch.tensor([0, 2]), device)
        bs = 2
        self.assertEqual(mb["max_entities"], 0)
        self.assertEqual(tuple(mb["entity_types"].shape), (bs, 0))
        self.assertEqual(tuple(mb["entity_ids"].shape), (bs, 0, ENTITY_ID_COUNT_V2))
        self.assertEqual(tuple(mb["entity_scalars"].shape), (bs, 0, ENTITY_SCALAR_DIM_V2))
        self.assertTrue(torch.equal(mb["entity_counts"], torch.zeros((bs,), dtype=torch.long)))
        self.assertEqual(tuple(mb["action_ids"].shape), (bs * 2, ACTION_ID_COUNT))
        self.assertEqual(tuple(mb["action_target_ids"].shape), (0,))
        self.assertEqual(tuple(mb["action_target_entity_indices"].shape), (0,))

        policy = ReinforcePolicy(self._small_config())
        logits, values = policy._network.forward_batch(mb, device)
        self.assertEqual(tuple(logits.shape), (bs, 2))
        self.assertTrue(torch.isfinite(logits).all())
        self.assertTrue(torch.isfinite(values).all())

    def test_multi_target_action_pooling_parity_across_forward_batch_slice_minibatch_and_single(
        self,
    ) -> None:
        """Vectorized multi-target vocab + entity CSR pooling must match forward() to 1e-5."""
        from mk_python import PyVecEnv
        import torch
        from mage_knight_sdk.sim.rl.features import EncodedStepV2
        from mage_knight_sdk.sim.rl.policy_gradient import (
            ReinforcePolicy,
            Transition,
        )
        from mage_knight_sdk.sim.rl.rewards import RewardConfig
        from mage_knight_sdk.sim.rl.vec_env_runner import (
            RolloutBatch,
            collect_fixed_horizon_rollout,
        )

        env = PyVecEnv(num_envs=2, base_seed=42, max_steps=20, encoder_version=2)
        batch = env.encode_batch()
        n = 2
        max_m = int(batch["max_actions"])
        ac0 = int(batch["action_counts"][0])
        ac1 = int(batch["action_counts"][1])
        ec0 = int(batch["entity_counts"][0])
        ec1 = int(batch["entity_counts"][1])
        self.assertGreaterEqual(ac0, 2)
        self.assertGreaterEqual(ac1, 2)
        self.assertGreaterEqual(ec0, 3)
        self.assertGreaterEqual(ec1, 3)

        # Inject multi-target enemy vocab IDs AND multi-target entity indices:
        # env 0 action 1 -> vocab [12, 34], entity [1, 2]; env 1 action 0 -> vocab [5, 19, 27], entity [0, 2]
        target_ids: list[int] = []
        target_ent_indices: list[int] = []
        offsets = np.zeros(n * (max_m + 1), dtype=np.int32)
        ent_offsets = np.zeros(n * (max_m + 1), dtype=np.int32)
        for env_i in range(n):
            base = env_i * (max_m + 1)
            for j in range(max_m):
                offsets[base + j] = len(target_ids)
                ent_offsets[base + j] = len(target_ent_indices)
                if env_i == 0 and j == 1:
                    target_ids.extend([12, 34])
                    target_ent_indices.extend([1, 2])
                elif env_i == 1 and j == 0:
                    target_ids.extend([5, 19, 27])
                    target_ent_indices.extend([0, 2])
            offsets[base + max_m] = len(target_ids)
            ent_offsets[base + max_m] = len(target_ent_indices)

        batch["action_target_offsets"] = offsets
        batch["action_target_ids"] = np.array(target_ids, dtype=np.int32)
        batch["action_target_entity_offsets"] = ent_offsets
        batch["action_target_entity_indices"] = np.array(target_ent_indices, dtype=np.int32)

        def _batch_row_to_encoded_step(b: dict, i: int) -> EncodedStepV2:
            ec = int(b["entity_counts"][i])
            ac = int(b["action_counts"][i])
            row_start = i * max_m
            csr_off = i * (max_m + 1)
            v_off_raw = b["action_target_offsets"][csr_off : csr_off + ac + 1]
            v_base = int(v_off_raw[0])
            v_end = int(v_off_raw[-1])
            e_off_raw = b["action_target_entity_offsets"][csr_off : csr_off + ac + 1]
            e_base = int(e_off_raw[0])
            e_end = int(e_off_raw[-1])
            return EncodedStepV2(
                state_scalars=b["state_scalars"][i].copy(),
                state_ids=b["state_ids"][i].copy(),
                entity_types=b["entity_types"][i, :ec].copy(),
                entity_ids=b["entity_ids"][i, :ec].copy(),
                entity_scalars=b["entity_scalars"][i, :ec].copy(),
                action_ids=b["action_ids"][row_start : row_start + ac].copy(),
                action_scalars=b["action_scalars"][row_start : row_start + ac].copy(),
                action_target_entity_idx=b["action_target_entity_idx"][row_start : row_start + ac].copy(),
                action_secondary_entity_idx=b["action_secondary_entity_idx"][row_start : row_start + ac].copy(),
                action_target_offsets=(v_off_raw - v_base).astype(np.int32),
                action_target_ids=b["action_target_ids"][v_base:v_end].copy(),
                action_target_entity_offsets=(e_off_raw - e_base).astype(np.int32),
                action_target_entity_indices=b["action_target_entity_indices"][e_base:e_end].copy(),
            )

        step0 = _batch_row_to_encoded_step(batch, 0)
        step1 = _batch_row_to_encoded_step(batch, 1)

        class InjectedBatchEnv:
            def __init__(self, inner: PyVecEnv, injected: dict) -> None:
                self._inner = inner
                self._injected = injected
                self._used = False

            def num_envs(self) -> int:
                return self._inner.num_envs()

            def seeds(self) -> list[int]:
                return self._inner.seeds()

            def heroes(self) -> list[str]:
                return self._inner.heroes()

            def encode_batch(self) -> dict:
                if not self._used:
                    self._used = True
                    return self._injected
                return self._inner.encode_batch()

            def step_batch(self, actions) -> dict:
                return self._inner.step_batch(actions)

        policy = ReinforcePolicy(self._small_config())
        rollout_res = collect_fixed_horizon_rollout(
            InjectedBatchEnv(env, batch),
            policy,
            RewardConfig(),
            rollout_steps=1,
        )
        from_tr_batch = RolloutBatch.from_transitions(
            [
                Transition(step0, action_index=1, log_prob=-0.5, value=0.0, reward=0.0),
                Transition(step1, action_index=0, log_prob=-0.5, value=0.0, reward=0.0),
            ],
            advantages=[0.5, -0.5],
            returns=[1.0, 0.5],
        )

        device = torch.device("cpu")
        net = policy._network
        net.eval()
        with torch.no_grad():
            direct_logits, _ = net.forward_batch(batch, device)
            logits0, _ = net.forward(step0, device)
            logits1, _ = net.forward(step1, device)
            mb_rollout = rollout_res.batch.slice_minibatch(torch.tensor([1, 0]), device)
            rollout_slice_logits, _ = net.forward_batch(mb_rollout, device)
            mb_tr = from_tr_batch.slice_minibatch(torch.tensor([0, 1]), device)
            tr_slice_logits, _ = net.forward_batch(mb_tr, device)

        np.testing.assert_allclose(direct_logits[0, :ac0].numpy(), logits0.numpy(), atol=1e-5, rtol=1e-5)
        np.testing.assert_allclose(direct_logits[1, :ac1].numpy(), logits1.numpy(), atol=1e-5, rtol=1e-5)
        np.testing.assert_allclose(rollout_slice_logits[0, :ac1].numpy(), logits1.numpy(), atol=1e-5, rtol=1e-5)
        np.testing.assert_allclose(rollout_slice_logits[1, :ac0].numpy(), logits0.numpy(), atol=1e-5, rtol=1e-5)
        np.testing.assert_allclose(tr_slice_logits[0, :ac0].numpy(), logits0.numpy(), atol=1e-5, rtol=1e-5)
        np.testing.assert_allclose(tr_slice_logits[1, :ac1].numpy(), logits1.numpy(), atol=1e-5, rtol=1e-5)

        # Verify gradients flow through index_add_ into enemy_emb for targeted enemy IDs
        # and through entity pointer gather into entity_proj for targeted entities.
        net.train()
        net.zero_grad(set_to_none=True)
        grad_mb = rollout_res.batch.slice_minibatch(torch.tensor([0, 1]), device)
        grad_logits, _ = net.forward_batch(grad_mb, device)
        (grad_logits[0, 1] + grad_logits[1, 0]).backward()
        assert net.enemy_emb.weight.grad is not None
        for enemy_id in (12, 34, 5, 19, 27):
            self.assertGreater(
                float(net.enemy_emb.weight.grad[enemy_id].abs().sum().item()),
                0.0,
                f"Expected non-zero gradient for targeted enemy_id={enemy_id}",
            )
        assert net.entity_proj.weight.grad is not None
        self.assertGreater(float(net.entity_proj.weight.grad.abs().sum().item()), 0.0)

    def test_panic_mid_rollout_masks_only_crashed_episode_segment_and_isolates_adjacent_envs(
        self,
    ) -> None:
        """A mid-rollout panic masks only t_ep_start..=t in that column, keeps reset steps valid, and isolates other envs."""
        from mk_python import PyVecEnv
        import torch
        from mage_knight_sdk.sim.rl.policy_gradient import (
            ReinforcePolicy,
        )
        from mage_knight_sdk.sim.rl.rewards import RewardConfig
        from mage_knight_sdk.sim.rl.vec_env_runner import (
            TERMINATION_CAUSE_ENGINE_FAILURE,
            TERMINATION_CAUSE_NATURAL_END,
            collect_fixed_horizon_rollout,
            compute_gae_matrix,
        )

        # Env 1 finishes a clean 1-step episode at t=0, starts a 2nd episode at t=1..2
        # that panics at t=2, then runs a clean reset episode at t=3..4.
        # Envs 0 and 2 run uninterrupted throughout t=0..4.
        class PanicInjectingEnv:
            def __init__(self, inner: PyVecEnv, inject_panic: bool) -> None:
                self._inner = inner
                self._inject_panic = inject_panic
                self._step = 0

            def num_envs(self) -> int:
                return self._inner.num_envs()

            def seeds(self) -> list[int]:
                return self._inner.seeds()

            def heroes(self) -> list[str]:
                return self._inner.heroes()

            def encode_batch(self) -> dict:
                return self._inner.encode_batch()

            def step_batch(self, actions) -> dict:
                res = dict(self._inner.step_batch(actions))
                res["dones"] = res["dones"].copy()
                res["panicked"] = res["panicked"].copy()
                res["truncated"] = res["truncated"].copy()
                res["termination_causes"] = res["termination_causes"].copy()
                res["fame_deltas"] = res["fame_deltas"].copy()
                # Deterministic distinct rewards so GAE cross-talk is impossible to miss.
                res["fame_deltas"][:] = np.array([1, 2, 3], dtype=np.int32)
                if self._inject_panic:
                    if self._step == 0:
                        res["dones"][1] = True
                        res["truncated"][1] = False
                        res["panicked"][1] = False
                        res["termination_causes"][1] = TERMINATION_CAUSE_NATURAL_END
                    elif self._step == 2:
                        res["dones"][1] = True
                        res["truncated"][1] = False
                        res["panicked"][1] = True
                        res["termination_causes"][1] = TERMINATION_CAUSE_ENGINE_FAILURE
                self._step += 1
                return res

        torch.manual_seed(101)
        policy_panic = ReinforcePolicy(self._small_config())
        torch.manual_seed(101)
        policy_clean = ReinforcePolicy(self._small_config())

        torch.manual_seed(202)
        res_panic = collect_fixed_horizon_rollout(
            PanicInjectingEnv(PyVecEnv(num_envs=3, base_seed=50, max_steps=100, encoder_version=2), inject_panic=True),
            policy_panic,
            RewardConfig(fame_delta_scale=1.0),
            rollout_steps=5,
        )
        torch.manual_seed(202)
        res_clean = collect_fixed_horizon_rollout(
            PanicInjectingEnv(PyVecEnv(num_envs=3, base_seed=50, max_steps=100, encoder_version=2), inject_panic=False),
            policy_clean,
            RewardConfig(fame_delta_scale=1.0),
            rollout_steps=5,
        )

        # Verify valid_mask: column 1 has t=0 valid (prior completed ep), t=1..2 masked (crashed ep),
        # t=3..4 valid (reset ep); columns 0 and 2 are all True.
        expected_mask = np.array([
            [True, True, True],
            [True, False, True],
            [True, False, True],
            [True, True, True],
            [True, True, True],
        ])
        np.testing.assert_array_equal(res_panic.batch.valid_mask, expected_mask)
        self.assertEqual(res_panic.panicked_episodes, 1)
        self.assertEqual(len(res_panic.failed_episode_metas), 1)
        self.assertEqual(res_panic.failed_episode_metas[0].termination_cause, "engine_failure")
        self.assertEqual(res_panic.total_episodes, 1)  # clean t=0 episode in col 1

        gamma = 0.99
        lam = 0.95
        adv_p, ret_p = compute_gae_matrix(res_panic.batch, gamma=gamma, gae_lambda=lam)
        adv_c, ret_c = compute_gae_matrix(res_clean.batch, gamma=gamma, gae_lambda=lam)

        # Crashed segment (t=1, 2 in col 1) must be zeroed.
        self.assertEqual(float(adv_p[1, 1]), 0.0)
        self.assertEqual(float(adv_p[2, 1]), 0.0)
        self.assertEqual(float(ret_p[1, 1]), 0.0)
        self.assertEqual(float(ret_p[2, 1]), 0.0)

        # Clean episode at t=0 in col 1 ended naturally -> return == reward[0, 1] (no leak from panic).
        self.assertAlmostEqual(float(ret_p[0, 1]), float(res_panic.batch.rewards[0, 1]), places=5)

        # Reset episode at t=3..4 in col 1 computes exact horizon-bootstrapped GAE cleanly.
        v3 = float(res_panic.batch.values[3, 1])
        v4 = float(res_panic.batch.values[4, 1])
        vf = float(res_panic.batch.final_values[1])
        r3 = float(res_panic.batch.rewards[3, 1])
        r4 = float(res_panic.batch.rewards[4, 1])
        delta4 = r4 + gamma * vf - v4
        delta3 = r3 + gamma * v4 - v3
        expected_adv3 = delta3 + gamma * lam * delta4
        self.assertAlmostEqual(float(adv_p[4, 1]), delta4, places=5)
        self.assertAlmostEqual(float(adv_p[3, 1]), expected_adv3, places=5)

        # Adjacent envs (cols 0 and 2) must be completely unaffected by col 1's panic.
        np.testing.assert_allclose(adv_p[:, 0], adv_c[:, 0], atol=1e-5)
        np.testing.assert_allclose(ret_p[:, 0], ret_c[:, 0], atol=1e-5)
        np.testing.assert_allclose(adv_p[:, 2], adv_c[:, 2], atol=1e-5)
        np.testing.assert_allclose(ret_p[:, 2], ret_c[:, 2], atol=1e-5)

        # optimize_ppo_batch must exclude the 2 masked transitions (15 - 2 = 13 valid actions).
        opt_stats = policy_panic.optimize_ppo_batch(
            res_panic.batch, advantages=adv_p, returns=ret_p, ppo_epochs=1, mini_batch_size=8,
        )
        self.assertEqual(opt_stats.action_count, 13)
        self.assertTrue(np.isfinite(opt_stats.loss))

    def test_choose_actions_batch_nan_debug_uses_action_counts(self) -> None:
        """NaN debug block must read batch_dict['action_counts'] and log scalars."""
        import io
        from contextlib import redirect_stdout
        from unittest.mock import patch
        from mk_python import PyVecEnv
        import torch
        from mage_knight_sdk.sim.rl.policy_gradient import (
            ReinforcePolicy,
        )

        env = PyVecEnv(num_envs=2, base_seed=42, max_steps=20, encoder_version=2)
        batch = env.encode_batch()
        max_m = int(batch["max_actions"])
        expected_count = int(batch["action_counts"][0])

        policy = ReinforcePolicy(self._small_config())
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

    def test_empty_entities_batch_parity_across_forward_batch_slice_minibatch_and_single(self) -> None:
        """Zero-entity row batched with populated row must match single-step and CSR minibatch logits."""
        from mk_python import PyVecEnv
        import torch
        from mage_knight_sdk.sim.rl.features import EncodedStepV2
        from mage_knight_sdk.sim.rl.policy_gradient import (
            PolicyGradientConfig,
            ReinforcePolicy,
            Transition,
        )
        from mage_knight_sdk.sim.rl.vec_env_runner import RolloutBatch

        torch.manual_seed(19)
        env = PyVecEnv(num_envs=2, base_seed=42, max_steps=20, encoder_version=2)
        batch = env.encode_batch()
        self.assertGreater(int(batch["entity_counts"][0]), 0)

        # Make env 1 a zero-entity state while env 0 retains its entities.
        batch["entity_counts"] = batch["entity_counts"].copy()
        batch["entity_types"] = batch["entity_types"].copy()
        batch["entity_ids"] = batch["entity_ids"].copy()
        batch["entity_scalars"] = batch["entity_scalars"].copy()
        batch["action_target_entity_idx"] = batch["action_target_entity_idx"].copy()
        batch["action_secondary_entity_idx"] = batch["action_secondary_entity_idx"].copy()
        batch["action_target_entity_offsets"] = batch["action_target_entity_offsets"].copy()

        max_m = int(batch["max_actions"])
        ac0 = int(batch["action_counts"][0])
        ac1 = int(batch["action_counts"][1])
        batch["entity_counts"][1] = 0
        batch["entity_types"][1, :] = 0
        batch["entity_ids"][1, :, :] = 0
        batch["entity_scalars"][1, :, :] = 0.0
        batch["action_target_entity_idx"][max_m : 2 * max_m] = -1
        batch["action_secondary_entity_idx"][max_m : 2 * max_m] = -1
        # Reset env 1 multi-target entity spans to empty at the end of env 0's span.
        end_env0 = int(batch["action_target_entity_offsets"][max_m])
        batch["action_target_entity_offsets"][max_m + 1 :] = end_env0
        batch["action_target_entity_indices"] = batch["action_target_entity_indices"][:end_env0].copy()

        def _row_to_transition(i: int) -> Transition:
            ec = int(batch["entity_counts"][i])
            ac = int(batch["action_counts"][i])
            row_start = i * max_m
            csr_off = i * (max_m + 1)
            v_off_raw = batch["action_target_offsets"][csr_off : csr_off + ac + 1]
            v_base = int(v_off_raw[0])
            v_end = int(v_off_raw[-1])
            e_off_raw = batch["action_target_entity_offsets"][csr_off : csr_off + ac + 1]
            e_base = int(e_off_raw[0])
            e_end = int(e_off_raw[-1])
            step = EncodedStepV2(
                state_scalars=batch["state_scalars"][i].copy(),
                state_ids=batch["state_ids"][i].copy(),
                entity_types=batch["entity_types"][i, :ec].copy(),
                entity_ids=batch["entity_ids"][i, :ec].copy(),
                entity_scalars=batch["entity_scalars"][i, :ec].copy(),
                action_ids=batch["action_ids"][row_start : row_start + ac].copy(),
                action_scalars=batch["action_scalars"][row_start : row_start + ac].copy(),
                action_target_entity_idx=batch["action_target_entity_idx"][row_start : row_start + ac].copy(),
                action_secondary_entity_idx=batch["action_secondary_entity_idx"][row_start : row_start + ac].copy(),
                action_target_offsets=(v_off_raw - v_base).astype(np.int32),
                action_target_ids=batch["action_target_ids"][v_base:v_end].copy(),
                action_target_entity_offsets=(e_off_raw - e_base).astype(np.int32),
                action_target_entity_indices=batch["action_target_entity_indices"][e_base:e_end].copy(),
            )
            return Transition(step, 0, -0.5, 0.0, 0.0)

        t0 = _row_to_transition(0)
        t1 = _row_to_transition(1)
        self.assertEqual(t1.encoded_step.entity_count(), 0)

        policy = ReinforcePolicy(PolicyGradientConfig(
            embedding_dim=8, d_model=32, n_heads=2, n_layers=1, ffn_mult=2, device="cpu", learning_rate=0.0,
        ))
        net = policy._network
        device = torch.device("cpu")
        net.eval()

        rollout = RolloutBatch.from_transitions([t0, t1], [0.5, -0.5], [1.0, 0.5])
        with torch.no_grad():
            batch_logits, _ = net.forward_batch(batch, device)
            single_logits1, _ = net.forward(t1.encoded_step, device)
            mb = rollout.slice_minibatch(torch.tensor([0, 1]), device)
            ppo_logits, _ = net.forward_batch(mb, device)

        np.testing.assert_allclose(
            batch_logits[0, :ac0].numpy(), ppo_logits[0, :ac0].numpy(), atol=1e-5, rtol=1e-5,
        )
        np.testing.assert_allclose(
            batch_logits[1, :ac1].numpy(), single_logits1.numpy(), atol=1e-5, rtol=1e-5,
        )
        np.testing.assert_allclose(
            ppo_logits[1, :ac1].numpy(), single_logits1.numpy(), atol=1e-5, rtol=1e-5,
        )


class TurnBoundaryGaeTest(unittest.TestCase):
    def test_intra_turn_vs_turn_boundary_discounting_and_truncation_at_horizon(self) -> None:
        from mage_knight_sdk.sim.rl.policy_gradient import compute_gae_arrays
        from mage_knight_sdk.sim.rl.vec_env_runner import CsrPool, RolloutBatch, compute_gae_matrix
        from mage_knight_sdk.sim.rl.features import (
            ACTION_ID_COUNT,
            ACTION_SCALAR_DIM,
            STATE_ID_COUNT_V2,
            STATE_SCALAR_DIM_V2,
        )

        # T=4, N=2:
        # Env 0: intra-turn chain (t=0,1 False), turn boundary at t=2 (True), mid-turn truncation at t=3 (False)
        # Env 1: turn boundary at t=0 (True), intra-turn (t=1,2 False), turn-boundary truncation at t=3 (True)
        gamma = 0.9
        gamma_intra = 1.0
        lam = 0.5
        rewards = np.array([
            [1.0, 2.0],
            [3.0, 4.0],
            [5.0, 6.0],
            [7.0, 8.0],
        ], dtype=np.float32)
        values = np.array([
            [0.5, 1.0],
            [1.5, 2.0],
            [2.5, 3.0],
            [3.5, 4.0],
        ], dtype=np.float32)
        dones = np.array([
            [False, False],
            [False, False],
            [False, False],
            [True, True],
        ], dtype=np.bool_)
        truncated = np.array([
            [False, False],
            [False, False],
            [False, False],
            [True, True],
        ], dtype=np.bool_)
        panicked = np.zeros((4, 2), dtype=np.bool_)
        bootstrap_values = np.array([
            [0.0, 0.0],
            [0.0, 0.0],
            [0.0, 0.0],
            [10.0, 20.0],
        ], dtype=np.float32)
        final_values = np.array([-999.0, -999.0], dtype=np.float32)  # Must be ignored for truncated envs
        is_turn_boundary = np.array([
            [False, True],
            [False, False],
            [True, False],
            [False, True],
        ], dtype=np.bool_)
        valid_mask = np.ones((4, 2), dtype=np.bool_)

        batch = RolloutBatch(
            num_steps=4,
            num_envs=2,
            state_scalars=np.zeros((4, 2, STATE_SCALAR_DIM_V2), dtype=np.float32),
            state_ids=np.zeros((4, 2, STATE_ID_COUNT_V2), dtype=np.int32),
            actions=np.zeros((4, 2), dtype=np.int64),
            log_probs=np.zeros((4, 2), dtype=np.float32),
            values=values,
            rewards=rewards,
            dones=dones,
            truncated=truncated,
            panicked=panicked,
            bootstrap_values=bootstrap_values,
            is_turn_boundary=is_turn_boundary,
            valid_mask=valid_mask,
            final_values=final_values,
            entities=CsrPool.empty(8),
            action_ids=np.empty((0, ACTION_ID_COUNT), dtype=np.int32),
            action_scalars=np.empty((0, ACTION_SCALAR_DIM), dtype=np.float32),
            action_offsets=np.zeros(9, dtype=np.int64),
            action_target_entity_idx=np.empty(0, dtype=np.int32),
            action_secondary_entity_idx=np.empty(0, dtype=np.int32),
            action_target_ids=np.empty(0, dtype=np.int32),
            action_target_offsets=np.zeros(1, dtype=np.int64),
            action_target_entity_indices=np.empty(0, dtype=np.int32),
            action_target_entity_offsets=np.zeros(1, dtype=np.int64),
        )

        adv, ret = compute_gae_matrix(batch, gamma=gamma, gae_lambda=lam, gamma_intra=gamma_intra)

        # Manual recurrence per env using exact step_gamma
        for env_i in range(2):
            expected_adv = np.zeros(4, dtype=np.float64)
            gae = 0.0
            for t in range(3, -1, -1):
                g_t = gamma if is_turn_boundary[t, env_i] else gamma_intra
                nxt = bootstrap_values[t, env_i] if t == 3 else values[t + 1, env_i]
                nonterm = 0.0 if t == 3 else 1.0
                delta = rewards[t, env_i] + g_t * nxt - values[t, env_i]
                gae = delta + g_t * lam * nonterm * gae
                expected_adv[t] = gae
            np.testing.assert_allclose(adv[:, env_i], expected_adv, atol=1e-5)
            np.testing.assert_allclose(ret[:, env_i], expected_adv + values[:, env_i], atol=1e-5)

        # Specifically verify t=3 used bootstrap_values with step_gamma (1.0 for env 0, 0.9 for env 1), not final_values.
        self.assertAlmostEqual(float(ret[3, 0]), 7.0 + 1.0 * 10.0, places=5)
        self.assertAlmostEqual(float(ret[3, 1]), 8.0 + 0.9 * 20.0, places=5)

        # Verify pure intra-turn chain with lam=1.0 has zero decay across steps t=0..2 in env 0.
        adv_lam1, ret_lam1 = compute_gae_arrays(
            rewards=np.array([[1.0], [2.0], [3.0], [4.0]]),
            values=np.array([[0.0], [0.0], [0.0], [0.0]]),
            dones=np.array([[False], [False], [False], [True]]),
            truncated=np.array([[False], [False], [False], [False]]),
            panicked=np.zeros((4, 1), dtype=np.bool_),
            bootstrap_values=np.zeros((4, 1)),
            final_values=np.zeros((1,)),
            valid_mask=np.ones((4, 1), dtype=np.bool_),
            gamma=0.9,
            gae_lambda=1.0,
            is_turn_boundary=np.array([[False], [False], [True], [True]]),
            gamma_intra=1.0,
        )
        # t=3: 4.0; t=2 (boundary): 3 + 0.9*4 = 6.6; t=1 (intra): 2 + 1.0*6.6 = 8.6; t=0 (intra): 1 + 1.0*8.6 = 9.6
        np.testing.assert_allclose(ret_lam1[:, 0], [9.6, 8.6, 6.6, 4.0], atol=1e-6)
        np.testing.assert_allclose(adv_lam1[:, 0], [9.6, 8.6, 6.6, 4.0], atol=1e-6)

    def test_mid_rollout_panic_isolation_under_turn_boundary_gae(self) -> None:
        from mage_knight_sdk.sim.rl.policy_gradient import compute_gae_arrays

        # T=4, N=2: env 0 has t=0 clean natural end, t=1..2 panicked episode, t=3 fresh reset.
        # Env 1 runs cleanly across all 4 steps with alternating turn boundaries.
        gamma = 0.8
        gamma_intra = 1.0
        lam = 0.9
        rewards = np.array([
            [5.0, 1.0],
            [9.0, 2.0],
            [9.0, 3.0],
            [4.0, 4.0],
        ])
        values = np.array([
            [1.0, 0.5],
            [2.0, 1.0],
            [3.0, 1.5],
            [0.5, 2.0],
        ])
        dones = np.array([
            [True, False],
            [False, False],
            [True, False],
            [False, False],
        ])
        truncated = np.zeros((4, 2), dtype=np.bool_)
        panicked = np.array([
            [False, False],
            [False, False],
            [True, False],
            [False, False],
        ])
        valid_mask = np.array([
            [True, True],
            [False, True],
            [False, True],
            [True, True],
        ])
        is_turn_boundary = np.array([
            [False, True],
            [True, False],
            [False, True],
            [True, False],
        ])
        final_values = np.array([10.0, 20.0])

        adv, ret = compute_gae_arrays(
            rewards=rewards,
            values=values,
            dones=dones,
            truncated=truncated,
            panicked=panicked,
            bootstrap_values=np.zeros((4, 2)),
            final_values=final_values,
            valid_mask=valid_mask,
            gamma=gamma,
            gae_lambda=lam,
            is_turn_boundary=is_turn_boundary,
            gamma_intra=gamma_intra,
        )

        # Env 0: t=0 natural end -> ret[0,0] = 5.0; t=1,2 masked -> 0.0; t=3 boundary -> 4 + 0.8 * 10 = 12.0
        self.assertAlmostEqual(float(ret[0, 0]), 5.0)
        self.assertEqual(float(adv[1, 0]), 0.0)
        self.assertEqual(float(ret[1, 0]), 0.0)
        self.assertEqual(float(adv[2, 0]), 0.0)
        self.assertEqual(float(ret[2, 0]), 0.0)
        self.assertAlmostEqual(float(ret[3, 0]), 4.0 + 0.8 * 10.0)

        # Env 1: unaffected by env 0's panic, exact turn-boundary discounts [0.8, 1.0, 0.8, 1.0]
        adv_clean, ret_clean = compute_gae_arrays(
            rewards=rewards[:, 1:2],
            values=values[:, 1:2],
            dones=np.zeros((4, 1), dtype=np.bool_),
            truncated=np.zeros((4, 1), dtype=np.bool_),
            panicked=np.zeros((4, 1), dtype=np.bool_),
            bootstrap_values=np.zeros((4, 1)),
            final_values=final_values[1:2],
            valid_mask=np.ones((4, 1), dtype=np.bool_),
            gamma=gamma,
            gae_lambda=lam,
            is_turn_boundary=is_turn_boundary[:, 1:2],
            gamma_intra=gamma_intra,
        )
        np.testing.assert_allclose(adv[:, 1], adv_clean[:, 0])
        np.testing.assert_allclose(ret[:, 1], ret_clean[:, 0])

    def test_wound_shaping_invariance_with_step_gamma_and_rollout_parity(self) -> None:
        from mk_python import PyVecEnv
        from mage_knight_sdk.sim.rl.policy_gradient import (
            PolicyGradientConfig,
            ReinforcePolicy,
            compute_gae_arrays,
        )
        from mage_knight_sdk.sim.rl.rewards import (
            EpisodeRewardAccumulator,
            RewardConfig,
            StepRewardSignals,
        )
        from mage_knight_sdk.sim.rl.vec_env_runner import collect_fixed_horizon_rollout

        # 1. Potential-based shaping telescoping invariance under variable step_gamma:
        # Start with 0 wounds (phi_0 = 0), gain wounds mid-turn, cross turn boundary, heal back to 0 at end.
        # Discounted return at t=0 must be 0.0 ONLY when record_step uses the same step_gamma as GAE.
        gamma_turn = 0.75
        gamma_intra = 1.0
        cfg = RewardConfig(fame_delta_scale=0.0, wound_shaping_k=10.0)
        is_tb = [False, True, False, True]
        wound_seq = [2, 3, 1, 0]
        acc = EpisodeRewardAccumulator()
        step_rewards = []
        for tb, wounds in zip(is_tb, wound_seq):
            step_g = gamma_turn if tb else gamma_intra
            r = acc.record_step(
                cfg,
                step_g,
                StepRewardSignals(full_deck_wound_count=wounds, full_deck_card_count=10),
            )
            step_rewards.append(r)

        _, returns = compute_gae_arrays(
            rewards=np.asarray(step_rewards, dtype=np.float64).reshape(4, 1),
            values=np.zeros((4, 1), dtype=np.float64),
            dones=np.array([[False], [False], [False], [True]]),
            truncated=np.zeros((4, 1), dtype=np.bool_),
            panicked=np.zeros((4, 1), dtype=np.bool_),
            bootstrap_values=np.zeros((4, 1), dtype=np.float64),
            final_values=np.zeros((1,), dtype=np.float64),
            valid_mask=np.ones((4, 1), dtype=np.bool_),
            gamma=gamma_turn,
            gae_lambda=1.0,
            is_turn_boundary=np.asarray(is_tb, dtype=np.bool_).reshape(4, 1),
            gamma_intra=gamma_intra,
        )
        self.assertAlmostEqual(float(returns[0, 0]), 0.0, places=10)

        # 2. Verify collect_fixed_horizon_rollout forwards step_gamma = gamma on turn boundary else gamma_intra.
        class RecordingWoundEnv:
            def __init__(self, inner: PyVecEnv) -> None:
                self._inner = inner
                self.step_boundaries: list[np.ndarray] = []

            def num_envs(self) -> int:
                return self._inner.num_envs()

            def seeds(self) -> list[int]:
                return self._inner.seeds()

            def heroes(self) -> list[str]:
                return self._inner.heroes()

            def encode_batch(self) -> dict:
                return self._inner.encode_batch()

            def step_batch(self, actions) -> dict:
                res = dict(self._inner.step_batch(actions))
                # Inject deterministic alternating turn boundaries and non-zero wounds so
                # gamma vs gamma_intra produces measurably different shaping rewards.
                t_idx = len(self.step_boundaries)
                res["is_turn_boundary"] = np.array([t_idx % 2 == 1, t_idx % 2 == 0], dtype=np.bool_)
                res["wound_counts"] = np.array([2, 2], dtype=np.int32)
                res["total_card_counts"] = np.array([10, 10], dtype=np.int32)
                self.step_boundaries.append(res["is_turn_boundary"].copy())
                return res

        policy = ReinforcePolicy(PolicyGradientConfig(
            embedding_dim=8, d_model=32, n_heads=2, n_layers=1, ffn_mult=2, device="cpu",
            gamma=0.5, gamma_intra=1.0,
        ))
        rcfg = RewardConfig(fame_delta_scale=0.0, wound_shaping_k=10.0)
        res = collect_fixed_horizon_rollout(
            RecordingWoundEnv(PyVecEnv(num_envs=2, base_seed=42, max_steps=10, encoder_version=2)),
            policy,
            rcfg,
            rollout_steps=3,
            gamma_intra=policy.config.gamma_intra,
        )
        # Step 0: env 0 is intra-turn (gamma=1.0), env 1 is turn-boundary (gamma=0.5).
        # phi_new = -10.0 * (2/10)^2 = -0.4; shaping = step_gamma * (-0.4) - 0.0
        self.assertAlmostEqual(float(res.batch.rewards[0, 0]), -0.4, places=5)
        self.assertAlmostEqual(float(res.batch.rewards[0, 1]), -0.2, places=5)

        # Default gamma_intra=None uses scalar policy.config.gamma on both envs (matching compute_gae_matrix default).
        res_scalar = collect_fixed_horizon_rollout(
            RecordingWoundEnv(PyVecEnv(num_envs=2, base_seed=42, max_steps=10, encoder_version=2)),
            policy,
            rcfg,
            rollout_steps=3,
        )
        self.assertAlmostEqual(float(res_scalar.batch.rewards[0, 0]), -0.2, places=5)
        self.assertAlmostEqual(float(res_scalar.batch.rewards[0, 1]), -0.2, places=5)

    def test_missing_is_turn_boundary_defaults_to_turn_gamma_for_shaping_and_gae(self) -> None:
        from mk_python import PyVecEnv
        from mage_knight_sdk.sim.rl.policy_gradient import PolicyGradientConfig, ReinforcePolicy
        from mage_knight_sdk.sim.rl.rewards import RewardConfig
        from mage_knight_sdk.sim.rl.vec_env_runner import collect_fixed_horizon_rollout, compute_gae_matrix

        class NoTurnBoundaryEnv:
            def __init__(self, inner: PyVecEnv) -> None:
                self._inner = inner

            def num_envs(self) -> int:
                return self._inner.num_envs()

            def seeds(self) -> list[int]:
                return self._inner.seeds()

            def heroes(self) -> list[str]:
                return self._inner.heroes()

            def encode_batch(self) -> dict:
                return self._inner.encode_batch()

            def step_batch(self, actions) -> dict:
                res = dict(self._inner.step_batch(actions))
                res.pop("is_turn_boundary", None)
                res["wound_counts"] = np.array([2], dtype=np.int32)
                res["total_card_counts"] = np.array([10], dtype=np.int32)
                return res

        gamma_turn = 0.5
        gamma_intra = 1.0
        policy = ReinforcePolicy(PolicyGradientConfig(
            embedding_dim=8, d_model=32, n_heads=2, n_layers=1, ffn_mult=2, device="cpu",
            gamma=gamma_turn, gamma_intra=gamma_intra,
        ))
        res = collect_fixed_horizon_rollout(
            NoTurnBoundaryEnv(PyVecEnv(num_envs=1, base_seed=42, max_steps=10, encoder_version=2)),
            policy,
            RewardConfig(fame_delta_scale=0.0, wound_shaping_k=10.0),
            rollout_steps=3,
            gamma_intra=gamma_intra,
        )
        self.assertTrue(bool(np.all(res.batch.is_turn_boundary)))
        # phi_new = -0.4 -> step 0 shaping uses gamma_turn=0.5: 0.5 * (-0.4) - 0 = -0.2
        self.assertAlmostEqual(float(res.batch.rewards[0, 0]), -0.2, places=5)
        # GAE with gamma_intra=1.0 must agree with scalar gamma=0.5 since is_turn_boundary defaulted to True.
        adv_turn, ret_turn = compute_gae_matrix(
            res.batch, gamma=gamma_turn, gae_lambda=0.95, gamma_intra=gamma_intra,
        )
        adv_scalar, ret_scalar = compute_gae_matrix(
            res.batch, gamma=gamma_turn, gae_lambda=0.95,
        )
        np.testing.assert_allclose(adv_turn, adv_scalar, atol=1e-6)
        np.testing.assert_allclose(ret_turn, ret_scalar, atol=1e-6)

    def test_mid_turn_card_play_preserves_deck_count_and_zero_wound_shaping(self) -> None:
        import json

        from mk_python import GameEngine, PyVecEnv, get_vocabularies
        from mage_knight_sdk.sim.rl.rewards import (
            EpisodeRewardAccumulator,
            RewardConfig,
            StepRewardSignals,
        )

        vocabs = get_vocabularies()
        action_types = vocabs["action_type"]
        cards = vocabs["card"]
        # Vocab lists exclude <UNK> at index 0, so encoded IDs are 1-based.
        play_sideways_id = action_types.index("PLAY_CARD_SIDEWAYS") + 1
        end_phase_id = action_types.index("END_COMBAT_PHASE") + 1
        wound_id = cards.index("wound") + 1

        # 1. CombatDrill with a wound + non-wound cards in hand: playing non-wound cards
        #    mid-turn into play_area must keep total_card_counts constant and yield
        #    wound_shaping == 0.0 under gamma=1.0, wound_shaping_k=10.0.
        drill_json = json.dumps({
            "type": "CombatDrill",
            "enemy_tokens": ["diggers_1"],
            "is_fortified": False,
            "extra_cards": ["wound"],
            "hand_override": ["wound", "march", "rage", "swiftness", "determination"],
        })
        drill_env = PyVecEnv(
            num_envs=1,
            base_seed=42,
            hero="arythea",
            max_steps=50,
            scenario=drill_json,
        )
        cfg = RewardConfig(fame_delta_scale=0.0, wound_shaping_k=10.0)
        acc = EpisodeRewardAccumulator()

        def find_non_wound_play_action_vec(env: PyVecEnv) -> int | None:
            batch = env.encode_batch()
            action_count = int(batch["action_counts"][0])
            action_ids = batch["action_ids"]
            for idx in range(action_count):
                if int(action_ids[idx, 0]) == play_sideways_id and int(action_ids[idx, 2]) != wound_id:
                    return idx
            return None

        def find_end_combat_phase_action_vec(env: PyVecEnv) -> int:
            batch = env.encode_batch()
            action_count = int(batch["action_counts"][0])
            action_ids = batch["action_ids"]
            for idx in range(action_count):
                if int(action_ids[idx, 0]) == end_phase_id:
                    return idx
            raise AssertionError("Expected END_COMBAT_PHASE when no play-card action is available")

        def find_play_card_action(env_actions: list[dict]) -> int:
            for idx, action in enumerate(env_actions):
                if "PlayCardSideways" in action or "PlayCardBasic" in action or "PlayCardPowered" in action:
                    return idx
            raise AssertionError(f"Expected a play-card legal action, got {env_actions}")

        # Advance out of RangedSiege if no play-card action is available yet.
        for _ in range(3):
            if find_non_wound_play_action_vec(drill_env) is not None:
                break
            drill_env.step_batch([find_end_combat_phase_action_vec(drill_env)])

        play_0 = find_non_wound_play_action_vec(drill_env)
        self.assertIsNotNone(play_0, "Expected a non-wound play-card legal action in CombatDrill")
        r0 = drill_env.step_batch([play_0])
        total_0 = int(r0["total_card_counts"][0])
        wounds_0 = int(r0["wound_counts"][0])
        self.assertEqual(total_0, 17)
        self.assertEqual(wounds_0, 1)
        acc.record_step(
            cfg,
            1.0,
            StepRewardSignals(full_deck_wound_count=wounds_0, full_deck_card_count=total_0),
        )

        # Play a second non-wound card mid-turn; shaping delta must be exactly 0.0.
        play_1 = find_non_wound_play_action_vec(drill_env)
        self.assertIsNotNone(play_1, "Expected a second non-wound play-card legal action in CombatDrill")
        r1 = drill_env.step_batch([play_1])
        total_1 = int(r1["total_card_counts"][0])
        wounds_1 = int(r1["wound_counts"][0])
        self.assertEqual(total_1, total_0)
        self.assertEqual(wounds_1, wounds_0)
        r_shape = acc.record_step(
            cfg,
            1.0,
            StepRewardSignals(full_deck_wound_count=wounds_1, full_deck_card_count=total_1),
        )
        self.assertAlmostEqual(r_shape, 0.0, places=6)

        # 2. Parity between GameEngine and PyVecEnv after playing a card into play_area.
        engine = GameEngine(seed=42, hero="arythea")
        engine.set_rl_mode(True)
        vec = PyVecEnv(num_envs=1, base_seed=42, hero="arythea", max_steps=50)
        tactic_idx = next(
            i for i, a in enumerate(json.loads(engine.legal_actions_json())) if "SelectTactic" in a
        )
        engine.apply_action(tactic_idx)
        vec.step_batch([tactic_idx])

        play_idx = find_play_card_action(json.loads(engine.legal_actions_json()))
        engine.apply_action(play_idx)
        step_res = vec.step_batch([play_idx])
        self.assertEqual(engine.full_deck_card_count(), 16)
        self.assertEqual(engine.full_deck_card_count(), int(step_res["total_card_counts"][0]))
        self.assertEqual(engine.full_deck_wound_count(), int(step_res["wound_counts"][0]))


class RolloutPerfHelpersTest(unittest.TestCase):
    def test_rollout_phase_timings_and_staged_payload_slice_parity(self) -> None:
        import torch
        from mk_python import PyVecEnv
        from mage_knight_sdk.sim.rl.policy_gradient import (
            PolicyGradientConfig,
            ReinforcePolicy,
        )
        from mage_knight_sdk.sim.rl.rewards import RewardConfig
        from mage_knight_sdk.sim.rl.vec_env_runner import collect_fixed_horizon_rollout

        from unittest.mock import patch

        env = PyVecEnv(num_envs=2, base_seed=42, hero="arythea", max_steps=40, encoder_version=2)
        policy = ReinforcePolicy(PolicyGradientConfig(d_model=32, n_heads=2, n_layers=1, embedding_dim=8))

        # Controlled monotonic clock (+1.0s per perf_counter call) proves every exercised
        # phase accumulator actually records elapsed time rather than staying at default 0.0.
        clock_ticks = {"t": 0.0}

        def fake_perf_counter() -> float:
            val = clock_ticks["t"]
            clock_ticks["t"] += 1.0
            return val

        with patch("mage_knight_sdk.sim.rl.vec_env_runner.time.perf_counter", side_effect=fake_perf_counter):
            res = collect_fixed_horizon_rollout(
                env, policy, RewardConfig(), rollout_steps=4,
            )
        self.assertIsNotNone(res.phase_timings)
        assert res.phase_timings is not None
        self.assertAlmostEqual(res.phase_timings.encode_s, 5.0, places=6)       # 4 steps + final_batch
        self.assertAlmostEqual(res.phase_timings.choose_actions_s, 4.0, places=6)
        self.assertAlmostEqual(res.phase_timings.step_s, 4.0, places=6)
        self.assertAlmostEqual(res.phase_timings.bootstrap_s, 4.0, places=6)
        self.assertAlmostEqual(res.phase_timings.reward_loop_s, 4.0, places=6)
        self.assertAlmostEqual(res.phase_timings.record_step_s, 5.0, places=6)  # 4 steps + build()
        self.assertAlmostEqual(res.phase_timings.final_value_s, 1.0, places=6)
        self.assertAlmostEqual(res.phase_timings.total_s, 55.0, places=6)

        # Verify CPU path matches staged-payload path bit-for-bit across all minibatch keys.
        # Always test the staged path via force=True on CPU (so CPU-only CI covers it) AND
        # on CUDA/MPS when an accelerator is available, plus verify release_device() frees state.
        idx = torch.tensor([0, 3, 5, 7], dtype=torch.long)
        cpu_mb = res.batch.slice_minibatch(idx, torch.device("cpu"))

        from mage_knight_sdk.sim.rl.features import (
            ACTION_ID_COUNT,
            ACTION_SCALAR_DIM,
            ENTITY_ID_COUNT_V2,
            ENTITY_SCALAR_DIM_V2,
            STATE_ID_COUNT_V2,
            STATE_SCALAR_DIM_V2,
            EncodedStepV2,
        )
        from mage_knight_sdk.sim.rl.policy_gradient import Transition
        from mage_knight_sdk.sim.rl.vec_env_runner import RolloutBatch

        step_nested = EncodedStepV2(
            state_scalars=np.zeros(STATE_SCALAR_DIM_V2, dtype=np.float32),
            state_ids=np.zeros(STATE_ID_COUNT_V2, dtype=np.int32),
            entity_types=np.array([0, 9, 9], dtype=np.int32),
            entity_ids=np.zeros((3, ENTITY_ID_COUNT_V2), dtype=np.int32),
            entity_scalars=np.zeros((3, ENTITY_SCALAR_DIM_V2), dtype=np.float32),
            action_ids=np.zeros((2, ACTION_ID_COUNT), dtype=np.int32),
            action_scalars=np.zeros((2, ACTION_SCALAR_DIM), dtype=np.float32),
            action_target_entity_idx=np.array([1, -1], dtype=np.int32),
            action_secondary_entity_idx=np.array([-1, 2], dtype=np.int32),
            action_target_offsets=np.array([0, 2, 3], dtype=np.int32),
            action_target_ids=np.array([4, 7, 2], dtype=np.int32),
            action_target_entity_offsets=np.array([0, 2, 2], dtype=np.int32),
            action_target_entity_indices=np.array([1, 2], dtype=np.int32),
        )
        nested_rb = RolloutBatch.from_transitions(
            [Transition(step_nested, 0, -0.5, 0.1, 0.2), Transition(step_nested, 1, -0.7, 0.2, 0.3)],
            [0.1, -0.1],
            [0.2, 0.3],
        )
        n_idx = torch.tensor([1, 0], dtype=torch.long)
        nested_cpu = nested_rb.slice_minibatch(n_idx, torch.device("cpu"))

        devices_to_test: list[tuple[torch.device, bool]] = [(torch.device("cpu"), True)]
        if torch.cuda.is_available():
            devices_to_test.append((torch.device("cuda"), False))
        elif torch.backends.mps.is_available():
            devices_to_test.append((torch.device("mps"), False))

        for target_dev, force_stage in devices_to_test:
            res.batch.prepare_device(target_dev, force=force_stage)
            self.assertEqual(res.batch._payload_device, target_dev)
            dev_mb = res.batch.slice_minibatch(idx, target_dev)
            self.assertEqual(set(dev_mb.keys()), set(cpu_mb.keys()))
            for key, val in cpu_mb.items():
                if isinstance(val, torch.Tensor):
                    torch.testing.assert_close(dev_mb[key].cpu(), val)
                else:
                    self.assertEqual(dev_mb[key], val)
            res.batch.release_device()
            self.assertIsNone(res.batch._payload_device)
            self.assertIsNone(res.batch._entity_types_dev)

            nested_rb.prepare_device(target_dev, force=force_stage)
            nested_dev = nested_rb.slice_minibatch(n_idx, target_dev)
            for key, val in nested_cpu.items():
                if isinstance(val, torch.Tensor):
                    torch.testing.assert_close(nested_dev[key].cpu(), val)
                else:
                    self.assertEqual(nested_dev[key], val)
            nested_rb.release_device()
            self.assertIsNone(nested_rb._payload_device)

        # Verify optimize_ppo_batch releases any staged payloads upon completion.
        nested_rb.prepare_device(torch.device("cpu"), force=True)
        policy.optimize_ppo_batch(nested_rb, ppo_epochs=1, mini_batch_size=2)
        self.assertIsNone(nested_rb._payload_device)

    def test_step_batch_include_eval_stats_false_omits_eval_keys_and_preserves_rl_signals(
        self,
    ) -> None:
        from mk_python import PyVecEnv

        env_full = PyVecEnv(
            num_envs=2, base_seed=42, hero="arythea", max_steps=2, encoder_version=2,
        )
        env_compact = PyVecEnv(
            num_envs=2, base_seed=42, hero="arythea", max_steps=2, encoder_version=2,
        )
        eval_only_keys = {
            "player_levels",
            "reputations",
            "rounds",
            "hand_sizes",
            "deck_sizes",
            "discard_sizes",
            "crystal_counts",
            "unit_counts",
            "ready_unit_counts",
            "wounded_unit_counts",
            "skill_counts",
            "spell_counts",
            "advanced_action_counts",
            "artifact_counts",
            "total_rounds",
        }

        # Step 1 (non-terminal): eval-only keys omitted and achievement_categories deferred to None.
        r_full_1 = env_full.step_batch([0, 0])
        r_comp_1 = env_compact.step_batch([0, 0], include_eval_stats=False)
        self.assertTrue(eval_only_keys.issubset(r_full_1.keys()))
        self.assertTrue(eval_only_keys.isdisjoint(r_comp_1.keys()))
        self.assertFalse(bool(np.any(r_comp_1["dones"])))
        self.assertIsNone(r_comp_1["achievement_categories"])
        for key in (
            "fame_deltas",
            "dones",
            "fames",
            "is_turn_boundary",
            "game_score_deltas",
            "objective_score_deltas",
            "wound_counts",
            "total_card_counts",
        ):
            np.testing.assert_array_equal(r_comp_1[key], r_full_1[key])

        # Step 2 (terminal at max_steps=2): achievement_categories IS materialized for done envs.
        r_full_2 = env_full.step_batch([0, 0])
        r_comp_2 = env_compact.step_batch([0, 0], include_eval_stats=False)
        self.assertTrue(bool(np.any(r_comp_2["dones"])))
        self.assertIsNotNone(r_comp_2["achievement_categories"])
        np.testing.assert_array_equal(
            r_comp_2["achievement_categories"], r_full_2["achievement_categories"],
        )


if __name__ == "__main__":
    unittest.main()
