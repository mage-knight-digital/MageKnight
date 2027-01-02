"""Tests for EntityTransformerNetwork, PointerActionHead, and v2 checkpoint compat."""
from __future__ import annotations

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import numpy as np
import torch

from mage_knight_sdk.sim.rl.entity_transformer import (
    DistributionalValueHead,
    EntityTransformerNetwork,
    PointerActionHead,
    PreLNTransformerBlock,
)
from mage_knight_sdk.sim.rl.features import (
    ACTION_ID_COUNT,
    ACTION_SCALAR_DIM,
    ENTITY_ID_COUNT_V2,
    ENTITY_SCALAR_DIM_V2,
    STATE_SCALAR_DIM_V2,
    EncodedStepV2,
)
from mage_knight_sdk.sim.rl.policy_gradient import (
    CHECKPOINT_ARCH_VERSION,
    CHECKPOINT_ENCODING_VERSION,
    CHECKPOINT_VOCABULARY_VERSION,
    PolicyGradientConfig,
    ReinforcePolicy,
    Transition,
)
from mage_knight_sdk.sim.rl.vocabularies import SOURCE_VOCAB


def _small_config(**overrides) -> PolicyGradientConfig:
    defaults = dict(
        embedding_dim=8,
        d_model=32,
        n_heads=2,
        n_layers=1,
        ffn_mult=2,
        device="cpu",
    )
    defaults.update(overrides)
    return PolicyGradientConfig(**defaults)


def _make_step(
    *,
    entity_count: int = 4,
    action_count: int = 3,
    with_pointers: bool = True,
) -> EncodedStepV2:
    rng = np.random.default_rng(1234)
    state_scalars = np.zeros(STATE_SCALAR_DIM_V2, dtype=np.float32)
    state_ids = np.array([1, 1, 0, 1, 2], dtype=np.int32)

    if entity_count > 0:
        # Mix of entity types: Hex (0), HandCard (1), Unit (2), CombatEnemy (4), Offer (8).
        base_types = np.array([0, 1, 2, 4, 8], dtype=np.int32)
        entity_types = base_types[np.arange(entity_count) % len(base_types)].astype(np.int32)
        entity_ids = np.zeros((entity_count, ENTITY_ID_COUNT_V2), dtype=np.int32)
        entity_ids[:, 0] = (np.arange(entity_count, dtype=np.int32) % 3) + 1
        entity_scalars = np.zeros((entity_count, ENTITY_SCALAR_DIM_V2), dtype=np.float32)
        for idx in range(entity_count):
            et = int(entity_types[idx])
            if et == 0:
                entity_ids[idx, 1] = 1
                entity_ids[idx, 2] = 2
            elif et == 8:
                # Offer kind in s[0..5]; default to card offer (s[1] = 1.0)
                entity_scalars[idx, 1] = 1.0
            entity_scalars[idx, 10] = float(idx + 1) * 0.25
    else:
        entity_types = np.empty(0, dtype=np.int32)
        entity_ids = np.empty((0, ENTITY_ID_COUNT_V2), dtype=np.int32)
        entity_scalars = np.empty((0, ENTITY_SCALAR_DIM_V2), dtype=np.float32)

    action_ids = np.zeros((action_count, ACTION_ID_COUNT), dtype=np.int32)
    for j in range(action_count):
        action_ids[j, 0] = 1 if j < 2 else 2
        action_ids[j, 1] = 1 if j < 2 else 2
        action_ids[j, 2] = j + 1 if j < 2 else 0
    action_scalars = rng.uniform(-0.2, 0.2, size=(action_count, ACTION_SCALAR_DIM)).astype(np.float32)

    if with_pointers and entity_count > 0:
        primary = np.array(
            [(j if j < entity_count else -1) if j != 1 else -1 for j in range(action_count)],
            dtype=np.int32,
        )
        secondary = np.array(
            [(entity_count - 1 if j == 2 and entity_count >= 2 else -1) for j in range(action_count)],
            dtype=np.int32,
        )
        if action_count >= 2 and entity_count >= 2:
            e_offsets = np.zeros(action_count + 1, dtype=np.int32)
            e_indices: list[int] = []
            for j in range(action_count):
                e_offsets[j] = len(e_indices)
                if j == 1:
                    e_indices.extend([0, entity_count - 1])
            e_offsets[action_count] = len(e_indices)
            e_indices_arr = np.array(e_indices, dtype=np.int32)
        else:
            e_offsets = np.zeros(action_count + 1, dtype=np.int32)
            e_indices_arr = np.empty(0, dtype=np.int32)
    else:
        primary = np.full(action_count, -1, dtype=np.int32)
        secondary = np.full(action_count, -1, dtype=np.int32)
        e_offsets = np.zeros(action_count + 1, dtype=np.int32)
        e_indices_arr = np.empty(0, dtype=np.int32)

    return EncodedStepV2(
        state_scalars=state_scalars,
        state_ids=state_ids,
        entity_types=entity_types,
        entity_ids=entity_ids,
        entity_scalars=entity_scalars,
        action_ids=action_ids,
        action_scalars=action_scalars,
        action_target_entity_idx=primary,
        action_secondary_entity_idx=secondary,
        action_target_offsets=np.zeros(action_count + 1, dtype=np.int32),
        action_target_ids=np.empty(0, dtype=np.int32),
        action_target_entity_offsets=e_offsets,
        action_target_entity_indices=e_indices_arr,
    )


def _make_empty_state_step(action_count: int = 3) -> EncodedStepV2:
    return _make_step(entity_count=0, action_count=action_count, with_pointers=False)


class EntityTransformerForwardTest(unittest.TestCase):
    def test_parameter_budgets_for_default_and_scaled_configs(self) -> None:
        default_net = EntityTransformerNetwork(
            emb_dim=32, d_model=192, n_heads=6, n_layers=3, ffn_mult=4,
        )
        default_params = sum(p.numel() for p in default_net.parameters())
        self.assertGreaterEqual(default_params, 1_800_000)
        self.assertLessEqual(default_params, 2_000_000)

        scaled_net = EntityTransformerNetwork(
            emb_dim=32, d_model=256, n_heads=8, n_layers=4, ffn_mult=4,
        )
        scaled_params = sum(p.numel() for p in scaled_net.parameters())
        self.assertGreaterEqual(scaled_params, 3_700_000)
        self.assertLessEqual(scaled_params, 4_000_000)

    def test_config_invariants_reject_invalid_transformer_dims(self) -> None:
        with self.assertRaises(ValueError):
            PolicyGradientConfig(d_model=0)
        with self.assertRaises(ValueError):
            PolicyGradientConfig(n_heads=0)
        with self.assertRaises(ValueError):
            PolicyGradientConfig(d_model=100, n_heads=6)
        with self.assertRaises(ValueError):
            PolicyGradientConfig(n_layers=0)
        with self.assertRaises(ValueError):
            PolicyGradientConfig(ffn_mult=0)
        with self.assertRaises(ValueError):
            PolicyGradientConfig(embedding_dim=0)
        with self.assertRaises(ValueError):
            PreLNTransformerBlock(d_model=30, n_heads=4)
        with self.assertRaises(ValueError):
            PointerActionHead(d_model=30, n_heads=4, emb_dim=8)

    def test_forward_returns_correct_shape_and_finite_values(self) -> None:
        net = EntityTransformerNetwork(emb_dim=8, d_model=32, n_heads=2, n_layers=1, ffn_mult=2)
        step = _make_step()
        logits, value = net(step, torch.device("cpu"))
        self.assertEqual(logits.shape, (3,))
        self.assertEqual(value.shape, ())
        self.assertTrue(torch.isfinite(logits).all())
        self.assertTrue(torch.isfinite(value))

    def test_different_actions_produce_different_logits(self) -> None:
        net = EntityTransformerNetwork(emb_dim=8, d_model=32, n_heads=2, n_layers=1, ffn_mult=2)
        step = _make_step()
        logits, _ = net(step, torch.device("cpu"))
        self.assertFalse(torch.allclose(logits, logits[0].expand_as(logits), atol=1e-6))

    def test_adding_entity_changes_value_and_logits(self) -> None:
        net = EntityTransformerNetwork(emb_dim=8, d_model=32, n_heads=2, n_layers=1, ffn_mult=2)
        with torch.no_grad():
            net.value_head.proj.weight.normal_(std=0.1)
        net.eval()
        step_few = _make_step(entity_count=1, with_pointers=False)
        step_many = _make_step(entity_count=5, with_pointers=False)
        with torch.no_grad():
            logits1, val1 = net(step_few, torch.device("cpu"))
            logits2, val2 = net(step_many, torch.device("cpu"))
        self.assertFalse(torch.allclose(logits1, logits2, atol=1e-6))
        self.assertFalse(torch.allclose(val1, val2, atol=1e-6))

    def test_forward_batch_matches_single_step_on_mixed_and_single_batches(self) -> None:
        from mage_knight_sdk.sim.rl.entity_transformer import encoded_step_to_batch_dict

        net = EntityTransformerNetwork(emb_dim=8, d_model=32, n_heads=2, n_layers=2, ffn_mult=2)
        net.eval()
        device = torch.device("cpu")

        step1 = _make_step(entity_count=5, action_count=3)
        step2 = _make_empty_state_step(action_count=2)

        with torch.no_grad():
            s1_logits, s1_val = net(step1, device)
            s2_logits, s2_val = net(step2, device)
            single_batch_logits, single_batch_vals = net.forward_batch(
                encoded_step_to_batch_dict(step1), device,
            )

        self.assertEqual(single_batch_logits.shape, (1, 3))
        torch.testing.assert_close(single_batch_logits[0], s1_logits, atol=1e-5, rtol=1e-5)
        torch.testing.assert_close(single_batch_vals[0], s1_val, atol=1e-5, rtol=1e-5)
        self.assertTrue(torch.isfinite(s2_logits).all())
        self.assertTrue(torch.isfinite(s2_val))

    def test_multi_layer_transformer_depth(self) -> None:
        net1 = EntityTransformerNetwork(emb_dim=8, d_model=32, n_heads=2, n_layers=1, ffn_mult=2)
        net3 = EntityTransformerNetwork(emb_dim=8, d_model=32, n_heads=2, n_layers=3, ffn_mult=4)
        self.assertEqual(len(net1.blocks), 1)
        self.assertEqual(len(net3.blocks), 3)
        step = _make_step()
        logits, value = net3(step, torch.device("cpu"))
        self.assertEqual(logits.shape, (3,))
        self.assertEqual(value.shape, ())
        self.assertTrue(torch.isfinite(logits).all())
        self.assertTrue(torch.isfinite(value))


class ReinforcePolicyTest(unittest.TestCase):
    def test_choose_actions_batch_disables_autograd(self) -> None:
        from mk_python import PyVecEnv

        policy = ReinforcePolicy(_small_config())
        batch = PyVecEnv(num_envs=2, base_seed=42, encoder_version=2).encode_batch()
        grad_enabled_during_forward: list[bool] = []
        original_forward = policy._network.forward_batch

        def recording_forward(batch_dict: dict, device: torch.device):
            grad_enabled_during_forward.append(torch.is_grad_enabled())
            return original_forward(batch_dict, device)

        with patch.object(
            policy._network,
            "forward_batch",
            side_effect=recording_forward,
        ):
            policy.choose_actions_batch(batch)

        self.assertEqual(grad_enabled_during_forward, [False])

    def test_choose_action_from_encoded(self) -> None:
        policy = ReinforcePolicy(_small_config())
        step = _make_step()
        result = policy.choose_action_from_encoded(step)
        self.assertIn(result, range(3))

    def test_choose_action_empty_actions(self) -> None:
        policy = ReinforcePolicy(_small_config())
        step = _make_step(action_count=0)
        result = policy.choose_action_from_encoded(step)
        self.assertEqual(result, 0)

    def test_evaluate_search_batch_returns_priors_without_recording_training_state(self) -> None:
        from mk_python import PyVecEnv

        policy = ReinforcePolicy(_small_config())
        batch = PyVecEnv(num_envs=3, base_seed=42, encoder_version=2).encode_batch()
        policy._network.train()

        priors, values = policy.evaluate_search_batch(batch)

        self.assertEqual(priors.shape[0], 3)
        self.assertEqual(values.shape, (3,))
        self.assertTrue(policy._network.training)
        self.assertEqual(len(policy._episode_log_probs), 0)
        for row, raw_count in enumerate(batch["action_counts"]):
            action_count = int(raw_count)
            self.assertAlmostEqual(
                float(priors[row, :action_count].sum()), 1.0, places=6,
            )
            self.assertEqual(float(priors[row, action_count:].sum()), 0.0)

    def test_evaluate_search_batch_handles_all_terminal_rows(self) -> None:
        from mk_python import PyVecEnv

        policy = ReinforcePolicy(_small_config())
        batch = PyVecEnv(num_envs=2, base_seed=84, encoder_version=2).encode_batch()
        batch["action_counts"] = batch["action_counts"] * 0

        priors, values = policy.evaluate_search_batch(batch)

        self.assertEqual(priors.shape, (2, int(batch["max_actions"])))
        self.assertEqual(values.shape, (2,))
        self.assertEqual(float(priors.sum()), 0.0)


class CheckpointRoundTripTest(unittest.TestCase):
    def test_reward_normalizer_checkpoint_round_trip(self) -> None:
        policy = ReinforcePolicy(_small_config())
        reward_state = {"mean": 1.25, "var": 3.5, "count": 99}
        with tempfile.TemporaryDirectory() as tmpdir:
            path = Path(tmpdir) / "test.pt"
            policy.save_checkpoint(
                path,
                metadata={"episode": 5},
                reward_normalizer_state=reward_state,
            )
            _, meta = ReinforcePolicy.load_checkpoint(path, device_override="cpu")

        self.assertEqual(meta["reward_normalizer"], reward_state)

    def test_checkpoint_save_load(self) -> None:
        policy = ReinforcePolicy(_small_config())
        with tempfile.TemporaryDirectory() as tmpdir:
            path = Path(tmpdir) / "test.pt"
            policy.save_checkpoint(path, metadata={"episode": 5})
            loaded_policy, meta = ReinforcePolicy.load_checkpoint(path, device_override="cpu")
            self.assertEqual(meta["episode"], 5)
            self.assertEqual(loaded_policy.config.embedding_dim, 8)
            self.assertEqual(loaded_policy.config.d_model, 32)
            self.assertEqual(loaded_policy.config.n_heads, 2)
            self.assertEqual(loaded_policy.config.n_layers, 1)
            self.assertEqual(loaded_policy.config.ffn_mult, 2)

    def test_transformer_dims_checkpoint_round_trip(self) -> None:
        config = _small_config(d_model=64, n_heads=4, n_layers=3, ffn_mult=3)
        policy = ReinforcePolicy(config)
        with tempfile.TemporaryDirectory() as tmpdir:
            path = Path(tmpdir) / "test.pt"
            policy.save_checkpoint(path, metadata={"episode": 1})
            loaded_policy, _ = ReinforcePolicy.load_checkpoint(path, device_override="cpu")
            self.assertEqual(loaded_policy.config.d_model, 64)
            self.assertEqual(loaded_policy.config.n_heads, 4)
            self.assertEqual(loaded_policy.config.n_layers, 3)
            self.assertEqual(loaded_policy.config.ffn_mult, 3)
            self.assertEqual(len(loaded_policy._network.blocks), 3)

    def test_loaded_policy_can_choose_action(self) -> None:
        policy = ReinforcePolicy(_small_config())
        with tempfile.TemporaryDirectory() as tmpdir:
            path = Path(tmpdir) / "test.pt"
            policy.save_checkpoint(path)
            loaded_policy, _ = ReinforcePolicy.load_checkpoint(path, device_override="cpu")
            result = loaded_policy.choose_action_from_encoded(_make_step())
            self.assertIn(result, range(3))


class BatchedActionEncodingTest(unittest.TestCase):
    """Test that batched action encoding in optimize_ppo matches individual calls."""

    def test_optimize_ppo_batched(self) -> None:
        """optimize_ppo with batched encoding runs without error."""
        policy = ReinforcePolicy(_small_config())

        transitions = []
        for step_i in range(5):
            step = _make_step()
            policy.choose_action_from_encoded(step)
            policy.record_step_reward(0.1 * step_i)
            info = policy.last_step_info
            if info is not None:
                transitions.append(Transition(
                    encoded_step=info.encoded_step,
                    action_index=info.action_index,
                    log_prob=info.log_prob,
                    value=info.value,
                    reward=0.1 * step_i,
                ))

        advantages = [0.5] * len(transitions)
        returns = [1.0] * len(transitions)

        stats = policy.optimize_ppo(
            transitions, advantages, returns,
            ppo_epochs=2, mini_batch_size=3,
        )
        self.assertEqual(stats.action_count, len(transitions))
        self.assertIsInstance(stats.loss, float)
        self.assertTrue(abs(stats.loss) < 1000)
        self.assertGreater(stats.entropy, 0.0)
        self.assertGreater(stats.critic_loss, 0.0)

    def test_ppo_gradients_flow_through_transformer_and_pointer_head(self) -> None:
        """Verify Transformer blocks and PointerActionHead receive gradients during PPO."""
        policy = ReinforcePolicy(_small_config())

        transitions = []
        for step_i in range(5):
            step = _make_step()
            policy.choose_action_from_encoded(step)
            policy.record_step_reward(0.1 * step_i)
            info = policy.last_step_info
            if info is not None:
                transitions.append(Transition(
                    encoded_step=info.encoded_step,
                    action_index=info.action_index,
                    log_prob=info.log_prob,
                    value=info.value,
                    reward=0.1 * step_i,
                ))

        qkv_before = policy._network.blocks[0].qkv_proj.weight.data.clone()
        cross_q_before = policy._network.action_head.cross_q_proj.weight.data.clone()
        action_proj_before = policy._network.action_head.action_proj[0].weight.data.clone()

        policy.optimize_ppo(
            transitions, [0.5] * len(transitions), [1.0] * len(transitions),
            ppo_epochs=2, mini_batch_size=3,
        )

        self.assertFalse(torch.allclose(qkv_before, policy._network.blocks[0].qkv_proj.weight.data))
        self.assertFalse(torch.allclose(cross_q_before, policy._network.action_head.cross_q_proj.weight.data))
        self.assertFalse(torch.allclose(action_proj_before, policy._network.action_head.action_proj[0].weight.data))


class OptimizeEpisodeTest(unittest.TestCase):
    def test_optimize_with_actor_critic(self) -> None:
        policy = ReinforcePolicy(_small_config())

        for _ in range(3):
            policy.choose_action_from_encoded(_make_step())
            policy.record_step_reward(0.5)
        policy.add_terminal_reward(1.0)

        stats = policy.optimize_episode()
        self.assertEqual(stats.action_count, 3)
        self.assertIsInstance(stats.loss, float)
        self.assertIsInstance(stats.entropy, float)

    def test_actor_critic_produces_critic_loss(self) -> None:
        """Optimizer should report non-zero critic loss."""
        policy = ReinforcePolicy(_small_config(critic_coefficient=0.5))

        for _ in range(5):
            policy.choose_action_from_encoded(_make_step())
            policy.record_step_reward(0.1)
        policy.add_terminal_reward(1.0)

        stats = policy.optimize_episode()
        self.assertGreater(stats.critic_loss, 0.0)
        self.assertEqual(stats.action_count, 5)

    def test_value_head_gradients_flow(self) -> None:
        """Value head parameters should receive gradients during Actor-Critic training."""
        policy = ReinforcePolicy(_small_config(critic_coefficient=0.5))

        for _ in range(3):
            policy.choose_action_from_encoded(_make_step())
            policy.record_step_reward(0.5)
        policy.add_terminal_reward(1.0)

        vh_weight_before = policy._network.value_head.proj.weight.data.clone()
        policy.optimize_episode()
        vh_weight_after = policy._network.value_head.proj.weight.data

        self.assertFalse(torch.allclose(vh_weight_before, vh_weight_after))


class CheckpointCompatibilityTest(unittest.TestCase):
    def test_current_policy_and_optimizer_checkpoint_round_trip(self) -> None:
        policy = ReinforcePolicy(_small_config())
        for _ in range(3):
            policy.choose_action_from_encoded(_make_step())
            policy.record_step_reward(0.25)
        policy.add_terminal_reward(1.0)
        policy.optimize_episode()

        # Ensure Adam moments exist on core embedding and transformer tables.
        for param in (
            policy._network.action_type_emb.weight,
            policy._network.source_emb.weight,
            policy._network.mode_emb.weight,
            policy._network.hero_emb.weight,
            policy._network.entity_type_emb.weight,
        ):
            self.assertIn(param, policy._optimizer.state)
            self.assertIn("exp_avg", policy._optimizer.state[param])

        with tempfile.TemporaryDirectory() as tmpdir:
            path = Path(tmpdir) / "current.pt"
            policy.save_checkpoint(path, metadata={"episode": 12})
            payload = torch.load(path, map_location="cpu", weights_only=True)
            self.assertEqual(payload["vocabulary_version"], CHECKPOINT_VOCABULARY_VERSION)
            self.assertEqual(payload["encoding_version"], CHECKPOINT_ENCODING_VERSION)
            self.assertEqual(payload["arch_version"], CHECKPOINT_ARCH_VERSION)
            self.assertEqual(CHECKPOINT_VOCABULARY_VERSION, 31)
            self.assertEqual(CHECKPOINT_ENCODING_VERSION, 7)
            self.assertEqual(CHECKPOINT_ARCH_VERSION, 3)
            self.assertNotIn("value_normalizer", payload)

            ReinforcePolicy.validate_checkpoint(path)
            loaded, meta = ReinforcePolicy.load_checkpoint(path, device_override="cpu")
            self.assertEqual(meta["episode"], 12)

            for (name, orig_param), (_, loaded_param) in zip(
                policy._network.named_parameters(),
                loaded._network.named_parameters(),
                strict=True,
            ):
                self.assertTrue(torch.equal(orig_param, loaded_param), name)
                orig_state = policy._optimizer.state.get(orig_param, {})
                loaded_state = loaded._optimizer.state.get(loaded_param, {})
                self.assertEqual(set(orig_state.keys()), set(loaded_state.keys()), name)
                for key, orig_val in orig_state.items():
                    loaded_val = loaded_state[key]
                    if isinstance(orig_val, torch.Tensor):
                        self.assertTrue(torch.equal(orig_val, loaded_val), f"{name}.{key}")
                    else:
                        self.assertEqual(orig_val, loaded_val, f"{name}.{key}")

            # Verify resumed optimizer advances Adam step and updates weights.
            action_weight_before = loaded._network.action_type_emb.weight.detach().clone()
            step_before = loaded._optimizer.state[loaded._network.action_type_emb.weight]["step"].clone()
            for _ in range(2):
                loaded.choose_action_from_encoded(_make_step())
                loaded.record_step_reward(0.5)
            loaded.add_terminal_reward(1.0)
            stats = loaded.optimize_episode()
            self.assertEqual(stats.action_count, 2)
            step_after = loaded._optimizer.state[loaded._network.action_type_emb.weight]["step"]
            self.assertEqual(step_after.item(), step_before.item() + 1)
            self.assertFalse(torch.equal(action_weight_before, loaded._network.action_type_emb.weight))

    def test_load_checkpoint_rejects_incompatible_versions_and_shapes(self) -> None:
        policy = ReinforcePolicy(_small_config())
        with tempfile.TemporaryDirectory() as tmpdir:
            path = Path(tmpdir) / "current.pt"
            policy.save_checkpoint(path)
            payload = torch.load(path, map_location="cpu", weights_only=True)

            # Earlier vocabulary versions fail with a clear message
            # even when encoding_version is current.
            for stale_vocab in (None, *range(1, CHECKPOINT_VOCABULARY_VERSION)):
                stale_path = Path(tmpdir) / f"vocab_{stale_vocab}.pt"
                stale_payload = dict(payload)
                if stale_vocab is None:
                    stale_payload.pop("vocabulary_version", None)
                else:
                    stale_payload["vocabulary_version"] = stale_vocab
                torch.save(stale_payload, stale_path)
                with self.assertRaisesRegex(ValueError, "vocabulary_version"):
                    ReinforcePolicy.validate_checkpoint(stale_path)
                with self.assertRaisesRegex(ValueError, "vocabulary_version"):
                    ReinforcePolicy.load_checkpoint(stale_path, device_override="cpu")

            # Stale encoding_version fails with an encoding_version message when vocabulary_version is current.
            for stale_enc in (None, *range(1, CHECKPOINT_ENCODING_VERSION)):
                stale_path = Path(tmpdir) / f"enc_{stale_enc}.pt"
                stale_payload = dict(payload)
                if stale_enc is None:
                    stale_payload.pop("encoding_version", None)
                else:
                    stale_payload["encoding_version"] = stale_enc
                torch.save(stale_payload, stale_path)
                with self.assertRaisesRegex(ValueError, "encoding_version"):
                    ReinforcePolicy.validate_checkpoint(stale_path)
                with self.assertRaisesRegex(ValueError, "encoding_version"):
                    ReinforcePolicy.load_checkpoint(stale_path, device_override="cpu")

            # Legacy scalar-critic / #1704 v1 arch_version fails with an arch_version message.
            for stale_arch in (None, 0, 1, 2):
                stale_path = Path(tmpdir) / f"arch_{stale_arch}.pt"
                stale_payload = dict(payload)
                if stale_arch is None:
                    stale_payload.pop("arch_version", None)
                else:
                    stale_payload["arch_version"] = stale_arch
                torch.save(stale_payload, stale_path)
                with self.assertRaisesRegex(ValueError, "arch_version"):
                    ReinforcePolicy.validate_checkpoint(stale_path)
                with self.assertRaisesRegex(ValueError, "arch_version"):
                    ReinforcePolicy.load_checkpoint(stale_path, device_override="cpu")

            # Mismatched value_head bin shape fails with a clear shape error.
            bad_vh_path = Path(tmpdir) / "bad_vh.pt"
            bad_vh_model = dict(payload["model_state_dict"])
            bad_vh_model["value_head.proj.weight"] = torch.zeros((11, 64))
            torch.save({**payload, "model_state_dict": bad_vh_model}, bad_vh_path)
            with self.assertRaisesRegex(ValueError, "value_head.proj.weight"):
                ReinforcePolicy.validate_checkpoint(bad_vh_path)
            with self.assertRaisesRegex(ValueError, "value_head.proj.weight"):
                ReinforcePolicy.load_checkpoint(bad_vh_path, device_override="cpu")

            # A current checkpoint with mismatched embedding rows or width fails with a clear shape error.
            bad_rows_path = Path(tmpdir) / "bad_rows.pt"
            bad_rows_model = dict(payload["model_state_dict"])
            bad_rows_model["source_emb.weight"] = torch.zeros((SOURCE_VOCAB.size + 1, 8))
            torch.save({**payload, "model_state_dict": bad_rows_model}, bad_rows_path)
            with self.assertRaisesRegex(ValueError, "source_emb.weight"):
                ReinforcePolicy.validate_checkpoint(bad_rows_path)
            with self.assertRaisesRegex(ValueError, "source_emb.weight"):
                ReinforcePolicy.load_checkpoint(bad_rows_path, device_override="cpu")

            bad_width_path = Path(tmpdir) / "bad_width.pt"
            bad_width_model = dict(payload["model_state_dict"])
            bad_width_model["source_emb.weight"] = torch.zeros(
                (payload["model_state_dict"]["source_emb.weight"].shape[0], 16)
            )
            torch.save({**payload, "model_state_dict": bad_width_model}, bad_width_path)
            with self.assertRaisesRegex(ValueError, "source_emb.weight"):
                ReinforcePolicy.validate_checkpoint(bad_width_path)
            with self.assertRaisesRegex(ValueError, "source_emb.weight"):
                ReinforcePolicy.load_checkpoint(bad_width_path, device_override="cpu")

            for bad_tensor_key, bad_tensor in (
                ("hero_emb.weight", torch.zeros((99, 8))),
                ("entity_type_emb.weight", torch.zeros((99, 32))),
            ):
                bad_key_path = Path(tmpdir) / f"bad_{bad_tensor_key.replace('.', '_')}.pt"
                bad_key_model = dict(payload["model_state_dict"])
                bad_key_model[bad_tensor_key] = bad_tensor
                torch.save({**payload, "model_state_dict": bad_key_model}, bad_key_path)
                with self.assertRaisesRegex(ValueError, bad_tensor_key):
                    ReinforcePolicy.validate_checkpoint(bad_key_path)

    def test_checkpoint_verifies_mk_python_encoding_and_vocabulary_versions(self) -> None:
        import sys
        from types import SimpleNamespace
        import mk_python

        self.assertEqual(getattr(mk_python, "FEATURE_ENCODING_VERSION_V2", None), CHECKPOINT_ENCODING_VERSION)
        self.assertEqual(getattr(mk_python, "FEATURE_VOCABULARY_VERSION", None), CHECKPOINT_VOCABULARY_VERSION)

        policy = ReinforcePolicy(_small_config())
        with tempfile.TemporaryDirectory() as tmpdir:
            path = Path(tmpdir) / "current.pt"
            policy.save_checkpoint(path)

            # Test encoding version guard independently (vocabulary version is current).
            stale_encoding_exts = [
                SimpleNamespace(FEATURE_VOCABULARY_VERSION=CHECKPOINT_VOCABULARY_VERSION),
                *(
                    SimpleNamespace(
                        FEATURE_ENCODING_VERSION_V2=stale_enc,
                        FEATURE_VOCABULARY_VERSION=CHECKPOINT_VOCABULARY_VERSION,
                    )
                    for stale_enc in range(2, CHECKPOINT_ENCODING_VERSION)
                ),
            ]
            for stale_ext in stale_encoding_exts:
                with patch.dict(sys.modules, {"mk_python": stale_ext}):
                    with self.assertRaisesRegex(ValueError, "FEATURE_ENCODING_VERSION_V2"):
                        policy.save_checkpoint(Path(tmpdir) / "stale_enc_save.pt")
                    with self.assertRaisesRegex(ValueError, "FEATURE_ENCODING_VERSION_V2"):
                        ReinforcePolicy.validate_checkpoint(path)
                    with self.assertRaisesRegex(ValueError, "FEATURE_ENCODING_VERSION_V2"):
                        ReinforcePolicy.load_checkpoint(path, device_override="cpu")

            # Test vocabulary version guard independently (encoding version is current).
            for version in (None, *range(1, CHECKPOINT_VOCABULARY_VERSION)):
                stale_ext = SimpleNamespace(FEATURE_ENCODING_VERSION_V2=CHECKPOINT_ENCODING_VERSION)
                if version is not None:
                    stale_ext.FEATURE_VOCABULARY_VERSION = version
                with patch.dict(sys.modules, {"mk_python": stale_ext}):
                    with self.assertRaisesRegex(ValueError, "FEATURE_VOCABULARY_VERSION"):
                        policy.save_checkpoint(Path(tmpdir) / "stale_vocab_save.pt")
                    with self.assertRaisesRegex(ValueError, "FEATURE_VOCABULARY_VERSION"):
                        ReinforcePolicy.validate_checkpoint(path)
                    with self.assertRaisesRegex(ValueError, "FEATURE_VOCABULARY_VERSION"):
                        ReinforcePolicy.load_checkpoint(path, device_override="cpu")

    def test_resume_and_evaluation_entrypoints_fail_early_on_incompatible_checkpoint(self) -> None:
        import io
        import os
        import subprocess
        import sys
        from contextlib import redirect_stderr
        from mage_knight_sdk.cli.evaluate import main as evaluate_main
        from mage_knight_sdk.cli.train_rl import main as train_rl_main
        from mage_knight_sdk.evaluation.runner import CheckpointEvaluationPolicy

        policy = ReinforcePolicy(_small_config())
        with tempfile.TemporaryDirectory() as tmpdir:
            root = Path(tmpdir)
            current_ckpt = root / "current.pt"
            policy.save_checkpoint(current_ckpt, metadata={"episode": 5})

            # Supported evaluation policy loads a current checkpoint cleanly.
            eval_policy = CheckpointEvaluationPolicy(current_ckpt, name="current-check", device="cpu")
            self.assertEqual(eval_policy.metadata["policy_id"], "current-check")

            # Supported train_rl --resume loads saved weights and episode offset cleanly.
            with patch("mage_knight_sdk.cli.train_rl._train_ppo_native", return_value=0) as mock_train:
                resumed_dir = root / "resumed_run"
                rc = train_rl_main([
                    "--ppo",
                    "--episodes",
                    "1",
                    "--device",
                    "cpu",
                    "--resume",
                    str(current_ckpt),
                    "--checkpoint-dir",
                    str(resumed_dir),
                ])
                self.assertEqual(rc, 0)
                mock_train.assert_called_once()
                passed_policy = mock_train.call_args.args[1]
                passed_offset = mock_train.call_args.args[6]
                self.assertEqual(passed_offset, 5)
                for (name, orig_param), (_, resumed_param) in zip(
                    policy._network.named_parameters(),
                    passed_policy._network.named_parameters(),
                    strict=True,
                ):
                    self.assertTrue(
                        torch.equal(orig_param.detach().cpu(), resumed_param.detach().cpu()),
                        name,
                    )

            # Build an incompatible pre-#526 v4 checkpoint.
            payload = torch.load(current_ckpt, map_location="cpu", weights_only=True)
            payload["vocabulary_version"] = 4
            stale_ckpt = root / "stale_v4.pt"
            torch.save(payload, stale_ckpt)

            # 1a. Direct train_rl --resume fails early with exit code 2 before creating run dir.
            rejected_run_dir = root / "should_not_exist_train"
            train_stderr = io.StringIO()
            with redirect_stderr(train_stderr):
                rc = train_rl_main([
                    "--ppo",
                    "--episodes",
                    "1",
                    "--resume",
                    str(stale_ckpt),
                    "--checkpoint-dir",
                    str(rejected_run_dir),
                ])
            self.assertEqual(rc, 2)
            self.assertIn("vocabulary_version=4", train_stderr.getvalue())
            self.assertFalse(rejected_run_dir.exists())

            # 1b. Direct train_rl --resume with a missing checkpoint path fails early before creating run dir.
            missing_ckpt = root / "missing_checkpoint.pt"
            missing_run_dir = root / "should_not_exist_missing"
            missing_stderr = io.StringIO()
            with redirect_stderr(missing_stderr):
                rc = train_rl_main([
                    "--ppo",
                    "--episodes",
                    "1",
                    "--resume",
                    str(missing_ckpt),
                    "--checkpoint-dir",
                    str(missing_run_dir),
                ])
            self.assertEqual(rc, 2)
            self.assertIn(str(missing_ckpt), missing_stderr.getvalue())
            self.assertFalse(missing_run_dir.exists())

            # 2. Named-run auto-resume via scripts/train fails synchronously before detaching.
            training_root = root / "o'brien_training"
            named_run_ckpts = training_root / "runs" / "legacy-run" / "checkpoints"
            named_run_ckpts.mkdir(parents=True)
            torch.save(payload, named_run_ckpts / "policy_ep_000010.pt")

            # Isolate pgrep so unrelated local training runs do not mask checkpoint validation,
            # while recording the pattern to verify preflight commands are not treated as orphans.
            stub_bin = root / "stub_bin"
            stub_bin.mkdir()
            pgrep_args_file = root / "pgrep_args.txt"
            pgrep_stub = stub_bin / "pgrep"
            pgrep_stub.write_text(
                "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$MK_TEST_PGREP_ARGS\"\nexit 1\n",
                encoding="utf-8",
            )
            pgrep_stub.chmod(0o755)

            train_script = Path(__file__).resolve().parents[1] / "scripts" / "train"
            env = os.environ.copy()
            env["MK_TRAINING_DIR"] = str(training_root)
            env["MK_TEST_PGREP_ARGS"] = str(pgrep_args_file)
            env["VIRTUAL_ENV"] = sys.prefix
            env["PATH"] = f"{stub_bin}:{Path(sys.executable).parent}:{env.get('PATH', '')}"
            proc = subprocess.run(
                ["bash", str(train_script), "start", "legacy-run"],
                env=env,
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 2, msg=proc.stdout + proc.stderr)
            self.assertIn("vocabulary_version=4", proc.stderr)
            self.assertFalse((training_root / ".train.pid").exists())
            self.assertFalse((training_root / ".active_run").exists())
            self.assertFalse((training_root / "runs" / "legacy-run" / "train.log").exists())

            import re

            pgrep_args = pgrep_args_file.read_text(encoding="utf-8").splitlines()
            self.assertEqual(pgrep_args[0], "-f")
            orphan_pattern = pgrep_args[1]
            self.assertIsNotNone(
                re.search(orphan_pattern, f"{sys.executable} -m mage_knight_sdk.cli.train_rl --episodes 1")
            )
            self.assertIsNone(
                re.search(
                    orphan_pattern,
                    f"{sys.executable} -c from mage_knight_sdk.cli.train_rl import _build_parser",
                )
            )

            # Abbreviated --res override takes precedence over a valid auto-discovered checkpoint.
            current_run_ckpts = training_root / "runs" / "current-run" / "checkpoints"
            current_run_ckpts.mkdir(parents=True)
            policy.save_checkpoint(current_run_ckpts / "policy_ep_000010.pt", metadata={"episode": 10})
            override_proc = subprocess.run(
                ["bash", str(train_script), "start", "current-run", "--", "--res", str(stale_ckpt)],
                env=env,
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(override_proc.returncode, 2, msg=override_proc.stdout + override_proc.stderr)
            self.assertIn(str(stale_ckpt), override_proc.stderr)
            self.assertIn("vocabulary_version=4", override_proc.stderr)
            self.assertFalse((training_root / ".train.pid").exists())
            self.assertFalse((training_root / "runs" / "current-run" / "train.log").exists())

            # 2b. Fresh scripts/train start with a stale mk_python fails early before creating run dir.
            stale_site = root / "stale_site"
            stale_site.mkdir()
            (stale_site / "mk_python.py").write_text(
                f"FEATURE_ENCODING_VERSION_V2 = {CHECKPOINT_ENCODING_VERSION}\n"
                "FEATURE_VOCABULARY_VERSION = 4\n"
                "def get_vocabularies():\n"
                "    return {\n"
                "        name: []\n"
                "        for name in (\n"
                "            'card', 'unit', 'enemy', 'action_type', 'mode',\n"
                "            'source', 'site', 'terrain', 'skill',\n"
                "        )\n"
                "    }\n",
                encoding="utf-8",
            )
            stale_ext_env = {
                **env,
                "PYTHONPATH": f"{stale_site}:{env.get('PYTHONPATH', '')}".rstrip(":"),
            }
            stale_ext_proc = subprocess.run(
                ["bash", str(train_script), "start", "stale-ext-run"],
                env=stale_ext_env,
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(stale_ext_proc.returncode, 2, msg=stale_ext_proc.stdout + stale_ext_proc.stderr)
            self.assertIn("FEATURE_VOCABULARY_VERSION", stale_ext_proc.stderr)
            self.assertFalse((training_root / "runs" / "stale-ext-run").exists())
            self.assertFalse((training_root / ".train.pid").exists())

            # 2c. _python_bin prefers VIRTUAL_ENV/bin/python3 over PATH fallback.
            fake_venv = root / "fake_venv"
            (fake_venv / "bin").mkdir(parents=True)
            venv_marker = root / "venv_python_used"
            venv_python = fake_venv / "bin" / "python3"
            venv_python.write_text(
                f"#!/bin/sh\ntouch '{venv_marker}'\nexec '{sys.executable}' \"$@\"\n",
                encoding="utf-8",
            )
            venv_python.chmod(0o755)
            bad_path_bin = root / "bad_path_bin"
            bad_path_bin.mkdir()
            bad_python = bad_path_bin / "python3"
            bad_python.write_text("#!/bin/sh\necho wrong-python >&2\nexit 99\n", encoding="utf-8")
            bad_python.chmod(0o755)
            venv_env = {
                **env,
                "VIRTUAL_ENV": str(fake_venv),
                "PATH": f"{stub_bin}:{bad_path_bin}:{env.get('PATH', '')}",
            }
            venv_proc = subprocess.run(
                ["bash", str(train_script), "start", "legacy-run"],
                env=venv_env,
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(venv_proc.returncode, 2, msg=venv_proc.stdout + venv_proc.stderr)
            self.assertTrue(venv_marker.exists(), "scripts/train did not prefer VIRTUAL_ENV/bin/python3")
            self.assertIn("vocabulary_version=4", venv_proc.stderr)

            # 2d. Brand-new scripts/train start with no checkpoints/ dir completes an episode cleanly.
            import json
            import signal
            import time

            fresh_proc = subprocess.run(
                [
                    "bash",
                    str(train_script),
                    "start",
                    "brand-new-run",
                    "--",
                    "--curriculum",
                    "",
                    "--episodes",
                    "1",
                    "--max-steps",
                    "5",
                    "--batch-episodes",
                    "1",
                    "--no-final-checkpoint",
                    "--checkpoint-every",
                    "999999",
                    "--device",
                    "cpu",
                ],
                env=env,
                capture_output=True,
                text=True,
                check=False,
            )
            pid_file = training_root / ".train.pid"
            child_pid: int | None = None
            try:
                self.assertEqual(fresh_proc.returncode, 0, msg=fresh_proc.stdout + fresh_proc.stderr)
                pid_match = re.search(r"Training started \(PID (\d+)\)", fresh_proc.stdout)
                if pid_match is not None:
                    child_pid = int(pid_match.group(1))
                elif pid_file.exists():
                    try:
                        child_pid = int(pid_file.read_text(encoding="utf-8").strip())
                    except ValueError:
                        child_pid = None
                fresh_dir = training_root / "runs" / "brand-new-run"
                fresh_log = fresh_dir / "train.log"
                fresh_metrics = fresh_dir / "training_log.ndjson"
                self.assertTrue(fresh_dir.is_dir())
                deadline = time.monotonic() + 30.0
                metrics_lines: list[str] = []
                while time.monotonic() < deadline:
                    if fresh_metrics.is_file():
                        raw_metrics = fresh_metrics.read_text(encoding="utf-8")
                        if "\n" in raw_metrics:
                            metrics_lines = [line for line in raw_metrics.splitlines() if line.strip()]
                            if metrics_lines:
                                break
                    if child_pid is not None:
                        try:
                            os.kill(child_pid, 0)
                        except ProcessLookupError:
                            # Child exited — check metrics one final time before exiting loop.
                            if fresh_metrics.is_file():
                                metrics_lines = [
                                    line
                                    for line in fresh_metrics.read_text(encoding="utf-8").splitlines()
                                    if line.strip()
                                ]
                            break
                        except PermissionError:
                            pass
                    time.sleep(0.1)
                log_diag = fresh_log.read_text(encoding="utf-8") if fresh_log.is_file() else "<missing train.log>"
                self.assertTrue(fresh_log.is_file(), f"train.log was not created: {fresh_proc.stdout + fresh_proc.stderr}")
                self.assertGreater(fresh_log.stat().st_size, 0, f"train.log remained empty: {log_diag}")
                self.assertEqual(len(metrics_lines), 1, f"expected 1 episode metric record; train.log:\n{log_diag}")
                record = json.loads(metrics_lines[0])
                self.assertEqual(record["episode"], 1, f"unexpected episode record {record}; train.log:\n{log_diag}")
                self.assertNotEqual(record["outcome"], "engine_error", f"engine error in {record}; train.log:\n{log_diag}")
                self.assertNotEqual(
                    record["termination_cause"],
                    "engine_failure",
                    f"engine failure in {record}; train.log:\n{log_diag}",
                )
                self.assertGreater(record["steps"], 0, f"expected >0 steps in {record}; train.log:\n{log_diag}")
                self.assertGreater(
                    record["optimization"]["action_count"],
                    0,
                    f"expected >0 actions in {record}; train.log:\n{log_diag}",
                )
            finally:
                target_pid = child_pid
                if target_pid is None and pid_file.exists():
                    try:
                        target_pid = int(pid_file.read_text(encoding="utf-8").strip())
                    except ValueError:
                        target_pid = None
                if target_pid is not None:
                    try:
                        os.kill(target_pid, signal.SIGTERM)
                    except OSError:
                        pass

            # 3. Evaluation CLI fails early with exit code 2 before creating output directory.
            eval_out = root / "eval_out"
            eval_stderr = io.StringIO()
            with redirect_stderr(eval_stderr):
                rc = evaluate_main([
                    "run",
                    "--checkpoint",
                    str(stale_ckpt),
                    "--output-root",
                    str(eval_out),
                ])
            self.assertEqual(rc, 2)
            self.assertIn("vocabulary_version=4", eval_stderr.getvalue())
            self.assertFalse(eval_out.exists())

            # 4. Fresh train_rl run rejects a stale mk_python extension before creating run dir.
            from types import SimpleNamespace

            fresh_run_dir = root / "fresh_stale_ext_dir"
            fresh_stderr = io.StringIO()
            stale_ext = SimpleNamespace(
                FEATURE_ENCODING_VERSION_V2=CHECKPOINT_ENCODING_VERSION,
                FEATURE_VOCABULARY_VERSION=4,
            )
            with patch.dict(sys.modules, {"mk_python": stale_ext}), redirect_stderr(fresh_stderr):
                rc = train_rl_main([
                    "--ppo",
                    "--episodes",
                    "1",
                    "--checkpoint-dir",
                    str(fresh_run_dir),
                ])
            self.assertEqual(rc, 2)
            self.assertIn("FEATURE_VOCABULARY_VERSION", fresh_stderr.getvalue())
            self.assertFalse(fresh_run_dir.exists())

    def test_scripts_train_status_list_and_config_render_run_data(self) -> None:
        import json
        import os
        import subprocess
        import sys
        from datetime import datetime, timedelta, timezone

        train_script = Path(__file__).resolve().parents[1] / "scripts" / "train"
        expected_config = {
            "policy_config": {
                "d_model": 64,
                "n_heads": 4,
                "n_layers": 2,
                "ffn_mult": 2,
                "embedding_dim": 8,
                "learning_rate": 0.0003,
            },
            "cli": {"ppo": True},
        }

        with tempfile.TemporaryDirectory() as tmpdir:
            training_root = Path(tmpdir) / "o'brien_training"
            runs_dir = training_root / "runs"

            # Populated run (>100 episodes) so status computes last-100 avg/max and throughput.
            stats_dir = runs_dir / "stats-run"
            (stats_dir / "checkpoints").mkdir(parents=True)
            (stats_dir / ".started").write_text("2020-01-01T00:00:00Z\n", encoding="utf-8")
            (stats_dir / "checkpoints" / "policy_ep_000101.pt").write_bytes(b"")
            (stats_dir / "train.log").write_text("step marker from stats-run\n", encoding="utf-8")
            (stats_dir / "run_config.json").write_text(json.dumps(expected_config), encoding="utf-8")

            base_ts = datetime(2020, 1, 1, 0, 0, 0, tzinfo=timezone.utc)
            records = [
                # Outside the last-100 window; proves slicing uses the trailing 100 episodes.
                {"episode": 1, "total_reward": -999.0, "timestamp": base_ts.isoformat()},
            ]
            for idx in range(1, 101):
                records.append({
                    "episode": idx + 1,
                    "total_reward": float(idx),
                    "timestamp": (base_ts + timedelta(milliseconds=500 * idx)).isoformat(),
                })
            (stats_dir / "training_log.ndjson").write_text(
                "\n".join(json.dumps(rec) for rec in records) + "\n",
                encoding="utf-8",
            )

            # Newer empty run (0 episodes, no run_config.json) to exercise em-dash columns and sort order.
            empty_dir = runs_dir / "empty-run"
            empty_dir.mkdir(parents=True)
            (empty_dir / ".started").write_text("2020-01-02T00:00:00Z\n", encoding="utf-8")

            env = os.environ.copy()
            env["MK_TRAINING_DIR"] = str(training_root)
            env["VIRTUAL_ENV"] = sys.prefix
            env["PATH"] = f"{Path(sys.executable).parent}:{env.get('PATH', '')}"

            # 1. scripts/train status renders active PID, episode count, checkpoint, and Last 100 stats.
            pid_file = training_root / ".train.pid"
            active_run_file = training_root / ".active_run"
            pid_file.write_text(f"{os.getpid()}\n", encoding="utf-8")
            active_run_file.write_text("stats-run\n", encoding="utf-8")
            try:
                status_proc = subprocess.run(
                    ["bash", str(train_script), "status"],
                    env=env,
                    capture_output=True,
                    text=True,
                    check=False,
                )
            finally:
                pid_file.unlink(missing_ok=True)
                active_run_file.unlink(missing_ok=True)

            self.assertEqual(status_proc.returncode, 0, msg=status_proc.stdout + status_proc.stderr)
            self.assertIn(f"RUNNING: 'stats-run' (PID {os.getpid()})", status_proc.stdout)
            self.assertIn("  Episodes: 101", status_proc.stdout)
            self.assertIn("  Checkpoint: policy_ep_000101.pt", status_proc.stdout)
            self.assertIn(
                "  Last 100: avg_reward=50.5  max=100.0  throughput=2.0 ep/s",
                status_proc.stdout,
            )
            self.assertIn("    step marker from stats-run", status_proc.stdout)

            # 2. scripts/train config <run> loads and formats run_config.json via sys.argv.
            cfg_proc = subprocess.run(
                ["bash", str(train_script), "config", "stats-run"],
                env=env,
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(cfg_proc.returncode, 0, msg=cfg_proc.stdout + cfg_proc.stderr)
            self.assertEqual(json.loads(cfg_proc.stdout), expected_config)

            # 3. scripts/train list formats header, columns, stats, placeholders, and config summary.
            list_proc = subprocess.run(
                ["bash", str(train_script), "list"],
                env=env,
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(list_proc.returncode, 0, msg=list_proc.stdout + list_proc.stderr)
            list_lines = list_proc.stdout.splitlines()
            header_line = next(
                (line for line in list_lines if "Episodes" in line and "Avg(100)" in line),
                None,
            )
            self.assertIsNotNone(header_line, msg=list_proc.stdout)
            assert header_line is not None
            for col in ("Name", "Started", "Episodes", "Avg(100)", "Max", "g/s", "Config"):
                self.assertIn(col, header_line)

            expected_stats_row = (
                "  stats-run    2020-01-01       101      50.5   100.0      2.0  "
                "PPO d=64 h=4 L=2 ffn=2 emb=8 lr=0.0003"
            )
            expected_empty_row = "  empty-run    2020-01-02         0         —       —        —  "
            self.assertIn(expected_empty_row, list_lines, msg=list_proc.stdout)
            self.assertIn(expected_stats_row, list_lines, msg=list_proc.stdout)
            self.assertLess(
                list_lines.index(expected_empty_row),
                list_lines.index(expected_stats_row),
                msg=list_proc.stdout,
            )
            self.assertIn(f"tensorboard --logdir {runs_dir}", list_proc.stdout)


class DistributionalCriticContractTest(unittest.TestCase):
    def test_symlog_two_hot_bins_exact_recovery_and_bimodal_expectation(self) -> None:
        import math

        head = DistributionalValueHead(in_dim=32, num_bins=65, symlog_max=6.5)

        # Center bin is exact 0.0, bins are bit-exact symmetric, and endpoints span symexp(+-6.5) ~ +-664.14.
        self.assertEqual(float(head.bin_symlog[32].item()), 0.0)
        self.assertEqual(float(head.bin_centers[32].item()), 0.0)
        self.assertTrue(torch.equal(head.bin_centers, -head.bin_centers.flip(0)))
        self.assertAlmostEqual(float(head.bin_centers[-1].item()), math.expm1(6.5), places=3)
        self.assertAlmostEqual(float(head.bin_centers[0].item()), -math.expm1(6.5), places=3)

        # Zero-init weights -> uniform softmax -> expected_value == 0.0, CE loss == ln(65) > 2.0.
        h = torch.randn(4, 32)
        logits = head(h)
        self.assertTrue(torch.allclose(logits, torch.zeros_like(logits)))
        torch.testing.assert_close(head.expected_value(logits), torch.zeros(4), atol=1e-5, rtol=1e-5)
        init_loss = head.loss(logits, torch.tensor([0.0, 2.5, -25.0, 280.0]))
        self.assertAlmostEqual(float(init_loss.item()), math.log(65), places=4)
        self.assertGreater(float(init_loss.item()), 4.0)

        # Exact linear-space mean recovery for negative, zero, small, large, and boundary targets.
        targets = torch.tensor([-25.0, 0.0, 2.5, 280.0, float(head.bin_centers[0].item()), float(head.bin_centers[-1].item())])
        probs = head.target_probs(targets)
        self.assertEqual(probs.shape, (6, 65))
        torch.testing.assert_close(probs.sum(dim=-1), torch.ones(6), atol=1e-6, rtol=1e-6)
        recovered = (probs * head.bin_centers).sum(dim=-1)
        torch.testing.assert_close(recovered, targets, atol=1e-4, rtol=1e-5)

        # Out-of-range targets clamp cleanly to [bin_centers[0], bin_centers[-1]].
        extreme = torch.tensor([-5000.0, 5000.0])
        extreme_recovered = (head.target_probs(extreme) * head.bin_centers).sum(dim=-1)
        torch.testing.assert_close(
            extreme_recovered,
            torch.tensor([float(head.bin_centers[0].item()), float(head.bin_centers[-1].item())]),
            atol=1e-3,
            rtol=1e-5,
        )

        # Bimodal distribution: 50% at 0.0 + 50% at 200.0 -> expected_value == 100.0 (zero Jensen bias).
        bimodal_probs = 0.5 * head.target_probs(torch.tensor([0.0])) + 0.5 * head.target_probs(torch.tensor([200.0]))
        bimodal_logits = torch.log(bimodal_probs.clamp(min=1e-20))
        self.assertAlmostEqual(float(head.expected_value(bimodal_logits).item()), 100.0, places=3)

        # Invalid bin configs fail fast.
        for bad_bins in (1, 2, 4, 64, 65.5, True, False):
            with self.assertRaises(ValueError):
                DistributionalValueHead(in_dim=16, num_bins=bad_bins)  # type: ignore[arg-type]
            with self.assertRaises(ValueError):
                PolicyGradientConfig(num_value_bins=bad_bins)  # type: ignore[arg-type]
        with self.assertRaises(ValueError):
            DistributionalValueHead(in_dim=16, symlog_max=0.0)
        with self.assertRaises(ValueError):
            PolicyGradientConfig(value_symlog_max=-1.0)
        with self.assertRaisesRegex(ValueError, "non-finite"):
            DistributionalValueHead(in_dim=16, symlog_max=1000.0)
        with self.assertRaisesRegex(ValueError, "strictly increasing"):
            DistributionalValueHead(in_dim=16, num_bins=65, symlog_max=1e-44)

    def test_zero_init_distributional_critic_updates_on_step_one_and_ignores_max_critic_loss(self) -> None:
        import warnings
        from mage_knight_sdk.sim.rl.vec_env_runner import RolloutBatch

        step = _make_step()
        for max_critic_loss in (0.0, 2.0):
            with self.subTest(max_critic_loss=max_critic_loss):
                torch.manual_seed(7)
                policy = ReinforcePolicy(_small_config(learning_rate=3e-3))
                transitions = []
                for _ in range(4):
                    policy.choose_action_from_encoded(step)
                    info = policy.last_step_info
                    assert info is not None
                    transitions.append(Transition(
                        encoded_step=info.encoded_step,
                        action_index=info.action_index,
                        log_prob=info.log_prob,
                        value=info.value,
                        reward=50.0,
                    ))
                policy._reset_episode_buffers()
                rollout = RolloutBatch.from_transitions(
                    transitions, [0.0] * 4, [50.0, 50.0, 50.0, 50.0],
                )

                with warnings.catch_warnings(record=True) as caught:
                    warnings.simplefilter("always")
                    stats1 = policy.optimize_ppo_batch(
                        rollout, ppo_epochs=1, mini_batch_size=4, max_critic_loss=max_critic_loss,
                    )
                if max_critic_loss > 0:
                    self.assertTrue(
                        any(issubclass(w.category, DeprecationWarning) for w in caught),
                    )
                vh_weight = policy._network.value_head.proj.weight
                vh_bias = policy._network.value_head.proj.bias
                self.assertIsNotNone(vh_weight.grad)
                self.assertIsNotNone(vh_bias.grad)
                assert vh_weight.grad is not None and vh_bias.grad is not None
                self.assertGreater(float(vh_weight.grad.abs().sum().item()), 0.0)
                self.assertGreater(float(vh_bias.grad.abs().sum().item()), 0.0)

                stats2 = policy.optimize_ppo_batch(
                    rollout, ppo_epochs=1, mini_batch_size=4, max_critic_loss=max_critic_loss,
                )
                self.assertLess(stats2.critic_loss, stats1.critic_loss)

    def test_multi_scale_convergence_and_policy_value_boundaries_without_normalizer(self) -> None:
        from mk_python import PyVecEnv

        step = _make_step()
        batch = PyVecEnv(num_envs=2, base_seed=42, encoder_version=2).encode_batch()

        for target_val, tol in ((5.0, 0.5), (250.0, 10.0)):
            with self.subTest(target=target_val):
                torch.manual_seed(11)
                policy = ReinforcePolicy(_small_config(learning_rate=5e-3))
                transitions = []
                for _ in range(8):
                    policy.choose_action_from_encoded(step)
                    info = policy.last_step_info
                    assert info is not None
                    transitions.append(Transition(
                        encoded_step=info.encoded_step,
                        action_index=info.action_index,
                        log_prob=info.log_prob,
                        value=info.value,
                        reward=target_val,
                    ))
                policy._reset_episode_buffers()

                for _ in range(25):
                    policy.optimize_ppo(
                        transitions,
                        advantages=[0.0] * 8,
                        returns=[target_val] * 8,
                        ppo_epochs=2,
                        mini_batch_size=8,
                    )

                pred = policy.evaluate_encoded_value(step)
                self.assertAlmostEqual(pred, target_val, delta=tol)

        # Verify all inference boundaries match direct network expected_value and survive checkpointing.
        policy._network.eval()
        with torch.inference_mode():
            _, expected_step_v_t = policy._network(step, torch.device("cpu"))
            _, expected_batch_v_t = policy._network.forward_batch(batch, torch.device("cpu"))
            expected_step_v = float(expected_step_v_t.item())
            expected_batch_v = expected_batch_v_t.numpy()

        policy._reset_episode_buffers()
        policy.choose_action_from_encoded(step)
        assert policy.last_step_info is not None
        self.assertAlmostEqual(policy.last_step_info.value, expected_step_v, delta=1e-5)
        self.assertAlmostEqual(float(policy._episode_values[-1].item()), expected_step_v, delta=1e-5)
        policy._reset_episode_buffers()

        self.assertAlmostEqual(policy.evaluate_encoded_value(step), expected_step_v, delta=1e-5)
        _, _, chosen_batch_v = policy.choose_actions_batch(batch)
        torch.testing.assert_close(torch.from_numpy(chosen_batch_v), torch.from_numpy(expected_batch_v), atol=1e-5, rtol=1e-5)
        eval_batch_v = policy.evaluate_values_batch(batch)
        torch.testing.assert_close(torch.from_numpy(eval_batch_v), torch.from_numpy(expected_batch_v), atol=1e-5, rtol=1e-5)
        _, search_batch_v = policy.evaluate_search_batch(batch)
        torch.testing.assert_close(torch.from_numpy(search_batch_v), torch.from_numpy(expected_batch_v), atol=1e-5, rtol=1e-5)

        with tempfile.TemporaryDirectory() as tmpdir:
            ckpt = Path(tmpdir) / "dist_policy.pt"
            policy.save_checkpoint(ckpt, metadata={"episode": 1})
            reloaded, _ = ReinforcePolicy.load_checkpoint(ckpt, device_override="cpu")
            self.assertAlmostEqual(reloaded.evaluate_encoded_value(step), expected_step_v, delta=1e-5)
            torch.testing.assert_close(
                torch.from_numpy(reloaded.evaluate_values_batch(batch)),
                torch.from_numpy(expected_batch_v),
                atol=1e-5,
                rtol=1e-5,
            )


class EntityTransformerAndPointerEdgeCasesTest(unittest.TestCase):
    def test_mixed_length_batch_pointer_alignment_and_gradient_isolation(self) -> None:
        """Edge Case 1: mixed entity counts (15 vs 85), pointer alignment, -1 never leaks slot 0."""
        from dataclasses import replace

        torch.manual_seed(41)
        device = torch.device("cpu")
        net = EntityTransformerNetwork(emb_dim=8, d_model=32, n_heads=2, n_layers=1, ffn_mult=2)
        net.eval()

        # Construct two steps of vastly different entity lengths: E0=15, E1=85.
        # Ensure primary, secondary, and multi-target pointers index distinct slots,
        # and leave action 0 with primary=-1, secondary=-1, empty multi-target.
        step0 = _make_step(entity_count=15, action_count=3, with_pointers=False)
        step0.action_target_entity_idx[:] = np.array([-1, 3, 14], dtype=np.int32)
        step0.action_secondary_entity_idx[:] = np.array([-1, 12, -1], dtype=np.int32)
        step0 = replace(
            step0,
            action_target_entity_offsets=np.array([0, 0, 2, 2], dtype=np.int32),
            action_target_entity_indices=np.array([2, 10], dtype=np.int32),
        )

        step1 = _make_step(entity_count=85, action_count=4, with_pointers=False)
        step1.action_target_entity_idx[:] = np.array([-1, 70, 5, 84], dtype=np.int32)
        step1.action_secondary_entity_idx[:] = np.array([-1, -1, 80, 1], dtype=np.int32)
        step1 = replace(
            step1,
            action_target_entity_offsets=np.array([0, 0, 0, 3, 3], dtype=np.int32),
            action_target_entity_indices=np.array([4, 42, 83], dtype=np.int32),
        )

        # Build padded batch dictionary [E0=15, E1=85].
        max_e = 85
        max_a = 4
        b_entity_types = np.zeros((2, max_e), dtype=np.int32)
        b_entity_ids = np.zeros((2, max_e, ENTITY_ID_COUNT_V2), dtype=np.int32)
        b_entity_scalars = np.zeros((2, max_e, ENTITY_SCALAR_DIM_V2), dtype=np.float32)
        b_action_ids = np.zeros((2 * max_a, ACTION_ID_COUNT), dtype=np.int32)
        b_action_scalars = np.zeros((2 * max_a, ACTION_SCALAR_DIM), dtype=np.float32)
        b_primary = np.full(2 * max_a, -1, dtype=np.int32)
        b_secondary = np.full(2 * max_a, -1, dtype=np.int32)
        b_e_offsets = np.zeros(2 * (max_a + 1), dtype=np.int32)
        b_e_indices_list: list[int] = []

        for b_idx, st in enumerate((step0, step1)):
            ec = st.entity_count()
            ac = st.action_count()
            b_entity_types[b_idx, :ec] = st.entity_types
            b_entity_ids[b_idx, :ec] = st.entity_ids
            b_entity_scalars[b_idx, :ec] = st.entity_scalars
            row_start = b_idx * max_a
            b_action_ids[row_start : row_start + ac] = st.action_ids
            b_action_scalars[row_start : row_start + ac] = st.action_scalars
            b_primary[row_start : row_start + ac] = st.action_target_entity_idx
            b_secondary[row_start : row_start + ac] = st.action_secondary_entity_idx
            csr_base = b_idx * (max_a + 1)
            for j in range(max_a):
                b_e_offsets[csr_base + j] = len(b_e_indices_list)
                if j < ac:
                    s_j = int(st.action_target_entity_offsets[j])
                    e_j = int(st.action_target_entity_offsets[j + 1])
                    b_e_indices_list.extend(st.action_target_entity_indices[s_j:e_j].tolist())
            b_e_offsets[csr_base + max_a] = len(b_e_indices_list)

        batch_dict = {
            "state_scalars": np.stack([step0.state_scalars, step1.state_scalars]),
            "state_ids": np.stack([step0.state_ids, step1.state_ids]),
            "entity_counts": np.array([15, 85], dtype=np.int32),
            "max_entities": max_e,
            "entity_types": b_entity_types,
            "entity_ids": b_entity_ids,
            "entity_scalars": b_entity_scalars,
            "action_counts": np.array([3, 4], dtype=np.int32),
            "max_actions": max_a,
            "action_ids": b_action_ids,
            "action_scalars": b_action_scalars,
            "action_target_entity_idx": b_primary,
            "action_secondary_entity_idx": b_secondary,
            "action_target_offsets": np.zeros(2 * (max_a + 1), dtype=np.int32),
            "action_target_ids": np.empty(0, dtype=np.int32),
            "action_target_entity_offsets": b_e_offsets,
            "action_target_entity_indices": np.array(b_e_indices_list, dtype=np.int32),
        }

        with torch.no_grad():
            logits_b, vals_b = net.forward_batch(batch_dict, device)
            logits_s0, val_s0 = net.forward(step0, device)
            logits_s1, val_s1 = net.forward(step1, device)

        torch.testing.assert_close(logits_b[0, :3], logits_s0, atol=1e-5, rtol=1e-5)
        torch.testing.assert_close(logits_b[1, :4], logits_s1, atol=1e-5, rtol=1e-5)
        torch.testing.assert_close(vals_b[0], val_s0, atol=1e-5, rtol=1e-5)
        torch.testing.assert_close(vals_b[1], val_s1, atol=1e-5, rtol=1e-5)
        self.assertTrue(bool((logits_b[0, 3:] == float("-inf")).all().item()))

        # Gradient flow to exact pointed entity slots across primary, secondary, and multi-target CSR.
        leaf_scalars = torch.tensor(b_entity_scalars, dtype=torch.float32, requires_grad=True)
        grad_batch = {**batch_dict, "entity_scalars": leaf_scalars}
        net.train()
        net.zero_grad(set_to_none=True)
        grad_logits, _ = net.forward_batch(grad_batch, device)
        # Differentiate action 1 on row 0 (primary=3, secondary=12, multi=[2, 10]) + action 3 on row 1 (primary=84, sec=1)
        (grad_logits[0, 1] + grad_logits[1, 3]).backward()
        assert leaf_scalars.grad is not None
        for b_idx, slot in ((0, 3), (0, 12), (0, 2), (0, 10), (1, 84), (1, 1)):
            self.assertGreater(
                float(leaf_scalars.grad[b_idx, slot].abs().sum().item()),
                0.0,
                f"Expected non-zero gradient on entity ({b_idx}, {slot})",
            )

        # Isolate PointerActionHead gating: -1 primary/secondary pointers & empty multi-target
        # must NEVER leak entity slot 0 (`tokens[:, 1, :]`) when cross-attention residual is zeroed.
        head = PointerActionHead(d_model=32, n_heads=2, emb_dim=8)
        with torch.no_grad():
            head.cross_out_proj.weight.zero_()
            head.cross_out_proj.bias.zero_()
        action_raw = torch.randn(2, 2, 7 * 8 + ACTION_SCALAR_DIM)
        tokens_a = torch.randn(2, 1 + 4, 32, requires_grad=True)
        tokens_b = tokens_a.detach().clone()
        with torch.no_grad():
            tokens_b[:, 1, :] += 50.0  # Perturb ONLY entity slot 0 (seq index 1)
        token_mask = torch.ones(2, 5, dtype=torch.bool)
        action_mask = torch.ones(2, 2, dtype=torch.bool)
        neg1_primary = torch.full((2, 2), -1, dtype=torch.long)
        neg1_secondary = torch.full((2, 2), -1, dtype=torch.long)
        empty_csr_off = torch.zeros(2 * 3, dtype=torch.long)
        empty_csr_idx = torch.empty(0, dtype=torch.long)

        logits_a = head(
            action_raw, tokens_a, token_mask, action_mask,
            neg1_primary, neg1_secondary, empty_csr_off, empty_csr_idx,
        )
        with torch.no_grad():
            logits_perturbed = head(
                action_raw, tokens_b, token_mask, action_mask,
                neg1_primary, neg1_secondary, empty_csr_off, empty_csr_idx,
            )
        torch.testing.assert_close(logits_a, logits_perturbed, atol=0.0, rtol=0.0)
        logits_a.sum().backward()
        assert tokens_a.grad is not None
        self.assertEqual(float(tokens_a.grad[:, 1:, :].abs().sum().item()), 0.0)

    def test_pointer_head_positive_routing_and_multi_target_csr_override(self) -> None:
        """Isolated PointerActionHead: positive index k reads ONLY tokens[:, k + 1, :] and CSR override zeros primary grad."""
        torch.manual_seed(53)
        head = PointerActionHead(d_model=32, n_heads=2, emb_dim=8)
        with torch.no_grad():
            head.cross_out_proj.weight.zero_()
            head.cross_out_proj.bias.zero_()

        # B=2, E=6 -> tokens shape (2, 7, 32): slot 0 is [CLS], slot k+1 is entity k.
        action_raw = torch.randn(2, 2, 7 * 8 + ACTION_SCALAR_DIM)
        token_mask = torch.ones(2, 7, dtype=torch.bool)
        action_mask = torch.ones(2, 2, dtype=torch.bool)
        # Row 0, Action 0: primary=2, secondary=4, multi=[]
        # Row 0, Action 1: primary=1 (OVERRIDDEN by multi=[0, 3]), secondary=5
        # Row 1: primary=[0, -1], secondary=[-1, 2], multi=[[], []]
        pri = torch.tensor([[2, 1], [0, -1]], dtype=torch.long)
        sec = torch.tensor([[4, 5], [-1, 2]], dtype=torch.long)
        csr_off = torch.tensor([0, 0, 2, 2, 2, 2], dtype=torch.long)
        csr_idx = torch.tensor([0, 3], dtype=torch.long)

        # 1. Row 0, Action 0: reads tokens[0, 3] (entity 2) and tokens[0, 5] (entity 4) ONLY.
        tokens_g0 = torch.randn(2, 7, 32, requires_grad=True)
        logits_0 = head(action_raw, tokens_g0, token_mask, action_mask, pri, sec, csr_off, csr_idx)
        logits_0[0, 0].backward()
        assert tokens_g0.grad is not None
        self.assertGreater(float(tokens_g0.grad[0, 3].abs().sum().item()), 0.0)  # entity 2 (2 + 1)
        self.assertGreater(float(tokens_g0.grad[0, 5].abs().sum().item()), 0.0)  # entity 4 (4 + 1)
        for unselected_seq in (1, 2, 4, 6):
            self.assertEqual(float(tokens_g0.grad[0, unselected_seq].abs().sum().item()), 0.0)
        self.assertEqual(float(tokens_g0.grad[1, 1:].abs().sum().item()), 0.0)

        # Perturbing tokens[:, 2] (sequence idx k=2, i.e. entity 1) must NOT affect logits[0, 0] (primary=2 -> seq 3).
        tokens_p = tokens_g0.detach().clone()
        with torch.no_grad():
            tokens_p[0, 2, :] += 100.0
            logits_p = head(action_raw, tokens_p, token_mask, action_mask, pri, sec, csr_off, csr_idx)
        torch.testing.assert_close(logits_p[0, 0], logits_0[0, 0], atol=0.0, rtol=0.0)

        # Perturbing tokens[0, 3] (seq idx 2 + 1 = 3) MUST change logits[0, 0].
        tokens_p2 = tokens_g0.detach().clone()
        with torch.no_grad():
            tokens_p2[0, 3, :] += 10.0
            logits_p2 = head(action_raw, tokens_p2, token_mask, action_mask, pri, sec, csr_off, csr_idx)
        self.assertGreater(float((logits_p2[0, 0] - logits_0[0, 0]).abs().item()), 0.0)

        # 2. Row 0, Action 1: CSR [0, 3] overrides primary=1; secondary=5 -> grads on seq [1, 4, 6], 0.0 on seq 2 (entity 1)!
        tokens_g1 = tokens_g0.detach().clone().requires_grad_(True)
        logits_1 = head(action_raw, tokens_g1, token_mask, action_mask, pri, sec, csr_off, csr_idx)
        logits_1[0, 1].backward()
        assert tokens_g1.grad is not None
        for selected_seq in (1, 4, 6):
            self.assertGreater(float(tokens_g1.grad[0, selected_seq].abs().sum().item()), 0.0)
        for unselected_seq in (2, 3, 5):  # seq 2 is overridden primary=1
            self.assertEqual(float(tokens_g1.grad[0, unselected_seq].abs().sum().item()), 0.0)
        self.assertEqual(float(tokens_g1.grad[1, 1:].abs().sum().item()), 0.0)

        # Perturbing overridden primary entity 1 (tokens[0, 2]) causes exact 0.0 change in logits[0, 1].
        tokens_p3 = tokens_g0.detach().clone()
        with torch.no_grad():
            tokens_p3[0, 2, :] += 100.0
            logits_p3 = head(action_raw, tokens_p3, token_mask, action_mask, pri, sec, csr_off, csr_idx)
        torch.testing.assert_close(logits_p3[0, 1], logits_1[0, 1], atol=0.0, rtol=0.0)

    def test_active_modifier_omits_slot0_card_emb_while_play_area_card_uses_card_emb(self) -> None:
        """EntityType::PlayAreaOrModifier (5): ActiveModifier omits slot-0 lookup; PlayAreaCard uses card_emb."""
        from mage_knight_sdk.sim.rl.entity_transformer import encoded_step_to_batch_dict

        torch.manual_seed(61)
        device = torch.device("cpu")
        net = EntityTransformerNetwork(emb_dim=8, d_model=32, n_heads=2, n_layers=1, ffn_mult=2)

        def _single_play_area_or_modifier_step(is_play_area: bool, is_active_mod: bool, id0: int) -> EncodedStepV2:
            sc = np.zeros((1, ENTITY_SCALAR_DIM_V2), dtype=np.float32)
            if is_play_area:
                sc[0, 0] = 1.0
            if is_active_mod:
                sc[0, 1] = 1.0
            return EncodedStepV2(
                state_scalars=np.zeros(STATE_SCALAR_DIM_V2, dtype=np.float32),
                state_ids=np.array([1, 1, 0, 1, 0], dtype=np.int32),
                entity_types=np.array([5], dtype=np.int32),
                entity_ids=np.array([[id0, 0, 0]], dtype=np.int32),
                entity_scalars=sc,
                action_ids=np.array([[1, 1, 0, 0, 0, 0]], dtype=np.int32),
                action_scalars=np.zeros((1, ACTION_SCALAR_DIM), dtype=np.float32),
                action_target_entity_idx=np.array([0], dtype=np.int32),
                action_secondary_entity_idx=np.array([-1], dtype=np.int32),
                action_target_offsets=np.array([0, 0], dtype=np.int32),
                action_target_ids=np.empty(0, dtype=np.int32),
                action_target_entity_offsets=np.array([0, 0], dtype=np.int32),
                action_target_entity_indices=np.empty(0, dtype=np.int32),
            )

        # 1. ActiveModifier with non-card id0 (beyond CARD_VOCAB size) must NOT index card_emb or fail,
        # and varying id0 must produce exact 0.0 change and 0.0 gradient on vocab embedding tables.
        mod_step_a = _single_play_area_or_modifier_step(False, True, id0=5)
        mod_step_b = _single_play_area_or_modifier_step(False, True, id0=9999)
        net.zero_grad(set_to_none=True)
        logits_mod_a, val_mod_a = net.forward_batch(encoded_step_to_batch_dict(mod_step_a), device)
        (logits_mod_a.sum() + val_mod_a.sum()).backward()
        if net.card_emb.weight.grad is not None:
            self.assertEqual(float(net.card_emb.weight.grad[5].abs().sum().item()), 0.0)
        with torch.no_grad():
            logits_mod_b, val_mod_b = net.forward_batch(encoded_step_to_batch_dict(mod_step_b), device)
        torch.testing.assert_close(logits_mod_a, logits_mod_b, atol=0.0, rtol=0.0)
        torch.testing.assert_close(val_mod_a, val_mod_b, atol=0.0, rtol=0.0)

        # 2. PlayAreaCard MUST index self.card_emb[id0] (non-zero gradient on card_emb.weight[3]).
        card_step = _single_play_area_or_modifier_step(True, False, id0=3)
        net.zero_grad(set_to_none=True)
        logits_card, val_card = net.forward_batch(encoded_step_to_batch_dict(card_step), device)
        (logits_card.sum() + val_card.sum()).backward()
        assert net.card_emb.weight.grad is not None
        self.assertGreater(float(net.card_emb.weight.grad[3].abs().sum().item()), 0.0)

    def test_sdpa_mask_polarity_zero_entities_bf16_autocast_and_padded_slot_invariance(self) -> None:
        """Edge Case 2: SDPA mask polarity, max_E==0, mixed zero-entity batch, padded noise == 0.0, bf16."""
        from mage_knight_sdk.sim.rl.vec_env_runner import RolloutBatch

        torch.manual_seed(17)
        device = torch.device("cpu")
        net = EntityTransformerNetwork(emb_dim=8, d_model=32, n_heads=2, n_layers=2, ffn_mult=2)

        # 1. max_E == 0 single-step & batched forward/backward
        empty_step = _make_empty_state_step(action_count=3)
        empty_rollout = RolloutBatch.from_transitions(
            [Transition(empty_step, action_index=0, log_prob=-1.0, value=0.0, reward=1.0)],
            [0.5],
            [1.0],
        )
        empty_mb = empty_rollout.slice_minibatch(torch.tensor([0]), device)
        self.assertEqual(empty_mb["max_entities"], 0)
        logits_e0_single, val_e0_single = net(empty_step, device)
        logits_e0_batch, val_e0_batch = net.forward_batch(empty_mb, device)
        self.assertFalse(
            torch.allclose(logits_e0_single, logits_e0_single[0].expand_as(logits_e0_single), atol=1e-5),
        )
        torch.testing.assert_close(logits_e0_batch[0], logits_e0_single, atol=1e-5, rtol=1e-5)
        torch.testing.assert_close(val_e0_batch[0], val_e0_single, atol=1e-5, rtol=1e-5)
        net.zero_grad(set_to_none=True)
        (logits_e0_batch.pow(2).mean() + val_e0_batch.pow(2).mean()).backward()
        for name, param in net.named_parameters():
            if param.grad is not None:
                self.assertTrue(torch.isfinite(param.grad).all(), f"Non-finite grad for {name}")

        # 2. Mixed populated + zero-entity batch, including bf16 autocast and padded slot noise == 0.0
        populated_step = _make_step(entity_count=4, action_count=3)
        transitions = [
            Transition(populated_step, action_index=0, log_prob=-1.0, value=0.0, reward=1.0),
            Transition(empty_step, action_index=1, log_prob=-1.0, value=0.0, reward=0.5),
        ]
        rollout = RolloutBatch.from_transitions(transitions, [0.5, -0.5], [1.0, 0.5])
        minibatch = rollout.slice_minibatch(torch.tensor([0, 1]), device)

        net.eval()
        with torch.no_grad():
            single_empty_logits, _ = net(empty_step, device)
            logits_mixed, values_mixed = net.forward_batch(minibatch, device)
        torch.testing.assert_close(logits_mixed[1], single_empty_logits, atol=1e-5, rtol=1e-5)

        # Padded slots (>= entity_counts[b]) perturbed with extreme noise must change outputs by exact 0.0.
        mb_noisy = dict(minibatch)
        noisy_types = mb_noisy["entity_types"].clone()
        noisy_ids = mb_noisy["entity_ids"].clone()
        noisy_scalars = mb_noisy["entity_scalars"].clone()
        noisy_types[1, :] = 4
        noisy_ids[1, :, :] = 3
        noisy_scalars[1, :, :] = 1000.0
        mb_noisy["entity_types"] = noisy_types
        mb_noisy["entity_ids"] = noisy_ids
        mb_noisy["entity_scalars"] = noisy_scalars
        with torch.no_grad():
            logits_noisy, values_noisy = net.forward_batch(mb_noisy, device)
        torch.testing.assert_close(logits_mixed, logits_noisy, atol=0.0, rtol=0.0)
        torch.testing.assert_close(values_mixed, values_noisy, atol=0.0, rtol=0.0)

        # CPU bf16 autocast produces finite float32 outputs and finite backward grads.
        net.train()
        net.zero_grad(set_to_none=True)
        with torch.amp.autocast("cpu", dtype=torch.bfloat16, enabled=True):
            amp_logits, amp_val_logits = net.forward_batch_raw(minibatch, device)
            amp_actions, amp_vals = net.forward_batch(minibatch, device)
        self.assertEqual(amp_logits.dtype, torch.float32)
        self.assertEqual(amp_val_logits.dtype, torch.float32)
        self.assertEqual(amp_actions.dtype, torch.float32)
        self.assertEqual(amp_vals.dtype, torch.float32)
        self.assertTrue(torch.isfinite(amp_actions).all())
        self.assertTrue(torch.isfinite(amp_vals).all())
        (amp_actions.pow(2).mean() + amp_vals.pow(2).mean()).backward()
        for name, param in net.named_parameters():
            if param.grad is not None:
                self.assertTrue(torch.isfinite(param.grad).all(), f"Non-finite bf16 grad for {name}")

    def test_zero_dot_item_calls_in_forward_batch_raw(self) -> None:
        """Edge Case 3: forward_batch_raw must contain zero .item() calls (torch.compile safe)."""
        from mk_python import PyVecEnv
        from mage_knight_sdk.sim.rl.vec_env_runner import RolloutBatch

        net = EntityTransformerNetwork(emb_dim=8, d_model=32, n_heads=2, n_layers=1, ffn_mult=2)
        device = torch.device("cpu")
        vec_batch = PyVecEnv(num_envs=2, base_seed=42, encoder_version=2).encode_batch()
        empty_batch = RolloutBatch.from_transitions(
            [Transition(_make_empty_state_step(action_count=2), 0, -0.5, 0.0, 0.0)],
            [0.0],
            [0.0],
        ).slice_minibatch(torch.tensor([0]), device)

        def forbid_item(self_t: torch.Tensor):
            raise AssertionError("Tensor.item() must not be called inside forward_batch_raw")

        with patch.object(torch.Tensor, "item", new=forbid_item):
            logits_vec, val_vec = net.forward_batch_raw(vec_batch, device)
            logits_e0, val_e0 = net.forward_batch_raw(empty_batch, device)

        self.assertEqual(logits_vec.dtype, torch.float32)
        self.assertEqual(val_vec.dtype, torch.float32)
        self.assertEqual(logits_e0.dtype, torch.float32)
        self.assertEqual(val_e0.dtype, torch.float32)


class LogitClampParityTest(unittest.TestCase):
    def test_optimize_ppo_logit_clamp_matches_rollout_and_preserves_masked_neg_inf(self) -> None:
        import math
        from mk_python import PyVecEnv
        from mage_knight_sdk.sim.rl.rewards import RewardConfig
        from mage_knight_sdk.sim.rl.vec_env_runner import collect_fixed_horizon_rollout

        step_3 = _make_step(action_count=3)
        step_1 = _make_step(action_count=1)

        for bias_val in (-5000.0, 5000.0):
            with self.subTest(bias=bias_val):
                torch.manual_seed(31)
                policy = ReinforcePolicy(_small_config(learning_rate=0.0))

                # Scale final scoring layer weights and shift bias so raw logits exceed ±100
                # with non-trivial spread between actions. Variable action counts (A_0 != A_1)
                # under negative saturation also catch clamp-after-mask leakage onto padded slots.
                with torch.no_grad():
                    policy._network.action_head.fusion_mlp[-1].weight.mul_(500.0)
                    policy._network.action_head.fusion_mlp[-1].bias.fill_(bias_val)

                with torch.no_grad():
                    raw_3, _ = policy._network(step_3, torch.device("cpu"))
                    raw_1, _ = policy._network(step_1, torch.device("cpu"))
                self.assertGreater(float(raw_3.abs().max().item()), 100.0)
                self.assertGreater(float((raw_3.max() - raw_3.min()).item()), 1.0)
                self.assertGreater(float(raw_1.abs().max().item()), 100.0)

                # 1. Single-step rollout parity (choose_action_from_encoded -> optimize_ppo, lr=0.0)
                transitions_single = []
                for step in (step_3, step_1):
                    policy.choose_action_from_encoded(step)
                    info = policy.last_step_info
                    assert info is not None
                    transitions_single.append(Transition(
                        encoded_step=info.encoded_step,
                        action_index=info.action_index,
                        log_prob=info.log_prob,
                        value=info.value,
                        reward=1.0,
                    ))
                policy._reset_episode_buffers()

                stats_single = policy.optimize_ppo(
                    transitions_single,
                    advantages=[0.5, -0.5],
                    returns=[1.0, 0.5],
                    ppo_epochs=1,
                    mini_batch_size=2,
                )
                self.assertLess(abs(stats_single.approx_kl), 1e-6)
                # All 3 logits on step_3 clamp to the same ±50 bound (entropy = ln 3), while
                # step_1 has 1 valid action (entropy = 0); mean entropy = 0.5 * ln(3).
                # If padded slots leaked -50.0 instead of -inf, step_1 entropy would be ln(3).
                self.assertAlmostEqual(stats_single.entropy, 0.5 * math.log(3.0), places=4)

                # 2. Batched rollout parity (collect_fixed_horizon_rollout -> optimize_ppo_batch, lr=0.0)
                class TruncatedActionCountEnv:
                    def __init__(self, inner: PyVecEnv) -> None:
                        self._inner = inner

                    def num_envs(self) -> int:
                        return self._inner.num_envs()

                    def seeds(self) -> list[int]:
                        return self._inner.seeds()

                    def heroes(self) -> list[str]:
                        return self._inner.heroes()

                    def encode_batch(self) -> dict:
                        b = self._inner.encode_batch()
                        b["action_counts"] = b["action_counts"].copy()
                        b["action_counts"][1] = 1
                        return b

                    def step_batch(self, actions) -> dict:
                        return self._inner.step_batch(actions)

                rollout_res = collect_fixed_horizon_rollout(
                    TruncatedActionCountEnv(PyVecEnv(num_envs=2, base_seed=42, max_steps=20, encoder_version=2)),
                    policy,
                    RewardConfig(),
                    rollout_steps=1,
                )
                stats_batch = policy.optimize_ppo_batch(
                    rollout_res.batch,
                    advantages=[[0.5, -0.5]],
                    returns=[[1.0, 0.5]],
                    ppo_epochs=1,
                    mini_batch_size=2,
                )
                self.assertLess(abs(stats_batch.approx_kl), 1e-6)


class AtomicCheckpointAndBf16ContractTest(unittest.TestCase):
    def test_atomic_checkpoint_preserves_existing_file_and_cleans_tmp_on_save_failure(self) -> None:
        policy_v1 = ReinforcePolicy(_small_config())
        policy_v2 = ReinforcePolicy(_small_config())

        with tempfile.TemporaryDirectory() as tmpdir:
            root = Path(tmpdir)
            ckpt_path = root / "policy.pt"
            policy_v1.save_checkpoint(ckpt_path, metadata={"episode": 10})
            original_bytes = ckpt_path.read_bytes()

            def failing_save(_payload: object, dest: Path) -> None:
                Path(dest).write_bytes(b"corrupt-partial-write")
                raise OSError("simulated disk full")

            with patch("torch.save", side_effect=failing_save):
                with self.assertRaisesRegex(OSError, "simulated disk full"):
                    policy_v2.save_checkpoint(ckpt_path, metadata={"episode": 20})

            # Original checkpoint is untouched and still loads cleanly.
            self.assertEqual(ckpt_path.read_bytes(), original_bytes)
            _, meta = ReinforcePolicy.load_checkpoint(ckpt_path, device_override="cpu")
            self.assertEqual(meta["episode"], 10)
            # No stray .tmp files left behind.
            self.assertEqual(list(root.iterdir()), [ckpt_path])

    def test_bf16_fails_fast_on_unsupported_cuda_device_and_cli_exits_early(self) -> None:
        import contextlib
        import io
        from mage_knight_sdk.cli.train_rl import main as train_rl_main

        with patch("torch.cuda.is_bf16_supported", return_value=False):
            with self.assertRaisesRegex(RuntimeError, "bfloat16"):
                ReinforcePolicy(PolicyGradientConfig(device="cuda", use_bf16=True))

            # Explicit multi-GPU index (cuda:1) must scope capability check to cuda:1.
            selected_devices: list[torch.device] = []

            @contextlib.contextmanager
            def recording_cuda_device(dev: torch.device):
                selected_devices.append(dev)
                yield

            with patch("torch.cuda.device", side_effect=recording_cuda_device):
                with self.assertRaisesRegex(RuntimeError, "bfloat16"):
                    ReinforcePolicy(PolicyGradientConfig(device="cuda:1", use_bf16=True))
            self.assertEqual(selected_devices, [torch.device("cuda:1")])

            with tempfile.TemporaryDirectory() as tmpdir:
                run_dir = Path(tmpdir) / "should_not_exist_bf16"
                stderr = io.StringIO()
                with contextlib.redirect_stderr(stderr):
                    rc = train_rl_main([
                        "--ppo",
                        "--device", "cuda",
                        "--bf16",
                        "--episodes", "1",
                        "--checkpoint-dir", str(run_dir),
                    ])
                self.assertEqual(rc, 2)
                self.assertIn("bfloat16", stderr.getvalue())
                self.assertFalse(run_dir.exists())

            # --no-bf16 on --resume overrides a checkpoint saved with use_bf16=True.
            with tempfile.TemporaryDirectory() as tmpdir:
                root = Path(tmpdir)
                bf16_ckpt = root / "bf16_saved.pt"
                cpu_policy = ReinforcePolicy(_small_config(use_bf16=True))
                cpu_policy.save_checkpoint(bf16_ckpt, metadata={"episode": 3})
                loaded, _ = ReinforcePolicy.load_checkpoint(
                    bf16_ckpt, device_override="cpu", use_bf16_override=False,
                )
                self.assertFalse(loaded.config.use_bf16)

                with patch("mage_knight_sdk.cli.train_rl._train_ppo_native", return_value=0) as mock_train:
                    rc_override = train_rl_main([
                        "--ppo",
                        "--device", "cpu",
                        "--no-bf16",
                        "--episodes", "1",
                        "--resume", str(bf16_ckpt),
                        "--checkpoint-dir", str(root / "resumed_fp32"),
                    ])
                self.assertEqual(rc_override, 0)
                resumed_policy = mock_train.call_args.args[1]
                self.assertFalse(resumed_policy.config.use_bf16)

    def test_bf16_outputs_are_unconditionally_upcast_to_float32_before_sampling_and_loss(
        self,
    ) -> None:
        import contextlib
        from mk_python import PyVecEnv
        from mage_knight_sdk.sim.rl.vec_env_runner import RolloutBatch

        policy = ReinforcePolicy(_small_config())
        env = PyVecEnv(num_envs=2, base_seed=42, max_steps=20, encoder_version=2)
        batch = env.encode_batch()

        # 1. Real bfloat16 autocast on CPU must still return float32 outputs from forward_batch and forward_batch_raw.
        with torch.amp.autocast("cpu", dtype=torch.bfloat16, enabled=True):
            amp_logits, amp_values = policy._network.forward_batch(batch, torch.device("cpu"))
            amp_raw_logits, amp_value_logits = policy._network.forward_batch_raw(batch, torch.device("cpu"))
        self.assertEqual(amp_logits.dtype, torch.float32)
        self.assertEqual(amp_values.dtype, torch.float32)
        self.assertEqual(amp_raw_logits.dtype, torch.float32)
        self.assertEqual(amp_value_logits.dtype, torch.float32)
        self.assertTrue(torch.isfinite(amp_values).all())
        self.assertTrue(torch.isfinite(amp_value_logits).all())

        # 2. All four batched policy boundaries enter CUDA bf16 autocast when _use_bf16 is enabled
        #    and upcast returned bfloat16 tensors to float32 before log_softmax/multinomial/loss.
        orig_forward_batch = policy._network.forward_batch
        orig_forward_batch_raw = policy._network.forward_batch_raw
        observed_log_softmax_dtypes: list[torch.dtype] = []
        observed_critic_loss_dtypes: list[tuple[torch.dtype, torch.dtype]] = []
        observed_autocast_calls: list[tuple[str, torch.dtype, bool]] = []
        orig_log_softmax = torch.log_softmax
        orig_critic_loss = policy._network.value_head.loss

        @contextlib.contextmanager
        def spy_autocast(device_type: str, dtype: torch.dtype, enabled: bool = True):
            observed_autocast_calls.append((device_type, dtype, enabled))
            yield

        def bf16_forward_batch(batch_dict: dict, device: torch.device):
            logits, values = orig_forward_batch(batch_dict, device)
            return logits.to(torch.bfloat16), values.to(torch.bfloat16)

        def bf16_forward_batch_raw(batch_dict: dict, device: torch.device):
            logits, value_logits = orig_forward_batch_raw(batch_dict, device)
            return logits.to(torch.bfloat16), value_logits.to(torch.bfloat16)

        def spy_log_softmax(input_t: torch.Tensor, *args, **kwargs):
            observed_log_softmax_dtypes.append(input_t.dtype)
            return orig_log_softmax(input_t, *args, **kwargs)

        def spy_critic_loss(value_logits_t: torch.Tensor, target_t: torch.Tensor, *args, **kwargs):
            observed_critic_loss_dtypes.append((value_logits_t.dtype, target_t.dtype))
            return orig_critic_loss(value_logits_t, target_t, *args, **kwargs)

        step = _make_step()
        transitions = [
            Transition(step, action_index=0, log_prob=-1.0, value=0.0, reward=1.0),
            Transition(step, action_index=1, log_prob=-1.0, value=0.0, reward=0.5),
        ]
        rollout = RolloutBatch.from_transitions(transitions, [0.5, -0.5], [1.0, 0.5])

        policy._use_bf16 = True
        try:
            with (
                patch("torch.amp.autocast", side_effect=spy_autocast),
                patch.object(policy._network, "forward_batch", side_effect=bf16_forward_batch),
                patch.object(policy._network, "forward_batch_raw", side_effect=bf16_forward_batch_raw),
                patch("torch.log_softmax", side_effect=spy_log_softmax),
                patch.object(policy._network.value_head, "loss", side_effect=spy_critic_loss),
            ):
                actions, log_probs, values = policy.choose_actions_batch(batch)
                self.assertEqual(actions.shape, (2,))
                self.assertEqual(log_probs.dtype, torch.empty(0, dtype=torch.float32).numpy().dtype)
                self.assertEqual(values.dtype, torch.empty(0, dtype=torch.float32).numpy().dtype)

                priors, search_vals = policy.evaluate_search_batch(batch)
                self.assertEqual(priors.shape[0], 2)
                self.assertEqual(search_vals.shape, (2,))

                eval_vals = policy.evaluate_values_batch(batch)
                self.assertEqual(eval_vals.shape, (2,))

                stats = policy.optimize_ppo_batch(rollout, ppo_epochs=1, mini_batch_size=2)
                self.assertEqual(stats.action_count, 2)
        finally:
            policy._use_bf16 = False

        self.assertEqual(
            observed_autocast_calls,
            [("cuda", torch.bfloat16, True)] * 4,
        )
        self.assertGreaterEqual(len(observed_log_softmax_dtypes), 2)
        self.assertTrue(all(dt == torch.float32 for dt in observed_log_softmax_dtypes))
        self.assertGreaterEqual(len(observed_critic_loss_dtypes), 1)
        self.assertTrue(all(a == torch.float32 and b == torch.float32 for a, b in observed_critic_loss_dtypes))


class PerfQuickWinsParityTest(unittest.TestCase):
    def test_unified_entity_vocab_lookup_parity_gradients_and_state_dict(self) -> None:
        from mage_knight_sdk.sim.rl.entity_transformer import (
            EntityTransformerNetwork,
            ENTITY_SCALAR_DIM_V2,
        )

        torch.manual_seed(7)
        net = EntityTransformerNetwork(d_model=32, n_heads=2, n_layers=1, emb_dim=8)
        # Ensure index 0 (<UNK>) is strictly non-zero across all 7 tables so any accidental
        # routing of inactive/ActiveModifier slots to <UNK> fails immediately.
        tables = (
            net.terrain_emb,
            net.card_emb,
            net.unit_emb,
            net.skill_emb,
            net.enemy_emb,
            net.hero_emb,
            net.site_emb,
        )
        with torch.no_grad():
            for idx, tbl in enumerate(tables, start=1):
                tbl.weight[0].fill_(float(idx) * 3.5)

        self.assertNotIn("_zero_emb", net.state_dict())

        # Cover every entity type 0..10, all et=5 sub-kinds (including ActiveModifier),
        # all et=8 offer sub-kinds, plus masked padding slots.
        specs: list[tuple[int, tuple[int, int, int], dict[int, float]]] = [
            (0, (2, 3, 4), {}),          # Hex: terrain, site, top enemy
            (1, (1, 1, 1), {}),          # Frontier: no vocab slots
            (2, (5, 0, 0), {}),          # Hand card
            (3, (6, 0, 0), {}),          # Deck card
            (4, (7, 0, 0), {}),          # Discard card
            (5, (8, 0, 0), {0: 1.0}),    # PlayAreaCard
            (5, (9, 0, 0), {1: 1.0}),    # ActiveModifier (slot 0 intentionally omitted -> 0.0)
            (5, (3, 0, 0), {3: 1.0}),    # KeptEnemy
            (5, (2, 0, 0), {4: 1.0}),    # InteractiveSkill
            (6, (4, 9, 0), {}),          # Unit + banner card
            (7, (3, 0, 0), {}),          # Skill
            (8, (2, 0, 0), {0: 1.0}),    # UnitOffer
            (8, (10, 0, 0), {1: 1.0}),   # AAOffer
            (8, (11, 0, 0), {2: 1.0}),   # SpellOffer
            (8, (12, 0, 0), {3: 1.0}),   # MonasteryOffer
            (8, (4, 0, 0), {4: 1.0}),    # SkillOffer
            (8, (13, 0, 0), {5: 1.0}),   # ArtifactOffer
            (9, (5, 0, 0), {}),          # CombatEnemy
            (10, (3, 14, 0), {}),        # OtherPlayer hero + tactic card
            (0, (2, 3, 4), {}),          # Masked padding slot (must emit exact 0.0)
        ]
        max_e = len(specs)
        et = torch.zeros((1, max_e), dtype=torch.long)
        eids = torch.zeros((1, max_e, 3), dtype=torch.long)
        escalars = torch.zeros((1, max_e, ENTITY_SCALAR_DIM_V2), dtype=torch.float32)
        emask = torch.ones((1, max_e), dtype=torch.bool)
        emask[0, -1] = False

        for i, (t_id, ids3, s_map) in enumerate(specs):
            et[0, i] = t_id
            eids[0, i] = torch.tensor(ids3, dtype=torch.long)
            for k, v in s_map.items():
                escalars[0, i, k] = v

        actual = net._encode_entity_vocab_ids(et, eids, escalars, emask)

        # Reference per-table masked sum.
        safe_et = torch.where(emask, et, 0)
        safe_ids = torch.where(emask.unsqueeze(-1), eids, 0)
        id0, id1, id2 = safe_ids[..., 0], safe_ids[..., 1], safe_ids[..., 2]
        is_terrain_0 = emask & (safe_et == 0)
        is_card_0 = emask & (
            (safe_et == 2) | (safe_et == 3) | (safe_et == 4)
            | ((safe_et == 5) & (escalars[..., 0] > 0.5))
            | ((safe_et == 8) & ((escalars[..., 1] + escalars[..., 2] + escalars[..., 3] + escalars[..., 5]) > 0.5))
        )
        is_unit_0 = emask & ((safe_et == 6) | ((safe_et == 8) & (escalars[..., 0] > 0.5)))
        is_skill_0 = emask & ((safe_et == 7) | ((safe_et == 5) & (escalars[..., 4] > 0.5)) | ((safe_et == 8) & (escalars[..., 4] > 0.5)))
        is_enemy_0 = emask & ((safe_et == 9) | ((safe_et == 5) & (escalars[..., 3] > 0.5)))
        is_hero_0 = emask & (safe_et == 10)
        is_site_1 = emask & (safe_et == 0)
        is_card_1 = emask & ((safe_et == 6) | (safe_et == 10))
        is_enemy_2 = emask & (safe_et == 0)
        slot0 = (
            net.terrain_emb(torch.where(is_terrain_0, id0, 0)) * is_terrain_0.unsqueeze(-1)
            + net.card_emb(torch.where(is_card_0, id0, 0)) * is_card_0.unsqueeze(-1)
            + net.unit_emb(torch.where(is_unit_0, id0, 0)) * is_unit_0.unsqueeze(-1)
            + net.skill_emb(torch.where(is_skill_0, id0, 0)) * is_skill_0.unsqueeze(-1)
            + net.enemy_emb(torch.where(is_enemy_0, id0, 0)) * is_enemy_0.unsqueeze(-1)
            + net.hero_emb(torch.where(is_hero_0, id0, 0)) * is_hero_0.unsqueeze(-1)
        )
        slot1 = (
            net.site_emb(torch.where(is_site_1, id1, 0)) * is_site_1.unsqueeze(-1)
            + net.card_emb(torch.where(is_card_1, id1, 0)) * is_card_1.unsqueeze(-1)
        )
        slot2 = net.enemy_emb(torch.where(is_enemy_2, id2, 0)) * is_enemy_2.unsqueeze(-1)
        expected = torch.cat([slot0, slot1, slot2], dim=-1)

        torch.testing.assert_close(actual, expected, atol=1e-6, rtol=0.0)
        # ActiveModifier slot (index 6) and masked slot (index -1) must be exact zero.
        self.assertTrue(bool((actual[0, 6] == 0.0).all().item()))
        self.assertTrue(bool((actual[0, -1] == 0.0).all().item()))

        # Gradients must flow back into all 7 original nn.Embedding tables.
        actual.pow(2).sum().backward()
        for tbl in tables:
            self.assertIsNotNone(tbl.weight.grad)
            self.assertGreater(float(tbl.weight.grad.abs().sum().item()), 0.0)

    def test_expand_csr_and_pool_masked_csr_output_size_parity(self) -> None:
        from mage_knight_sdk.sim.rl.entity_transformer import (
            _pool_masked_csr,
            expand_csr_gather_indices,
        )

        starts = torch.tensor([0, 0, 2, 2, 5], dtype=torch.long)
        counts = torch.tensor([0, 2, 0, 3, 1], dtype=torch.long)
        s_none, g_none = expand_csr_gather_indices(starts, counts, output_size=None)
        s_opt, g_opt = expand_csr_gather_indices(starts, counts, output_size=6)
        torch.testing.assert_close(s_opt, s_none)
        torch.testing.assert_close(g_opt, g_none)

        s_zero, g_zero = expand_csr_gather_indices(
            torch.zeros(3, dtype=torch.long),
            torch.zeros(3, dtype=torch.long),
            output_size=0,
        )
        self.assertEqual(s_zero.numel(), 0)
        self.assertEqual(g_zero.numel(), 0)

        # Truncated action_mask (slot 0 of row 0 and slot 1 of row 1 masked out despite
        # CSR payload having entries): output_size=len(payload) must match output_size=None
        # with zero leakage into masked slots.
        offsets = torch.tensor([0, 2, 2, 2, 4, 5], dtype=torch.long)
        payload = torch.arange(1, 6, dtype=torch.float32).unsqueeze(-1).repeat(1, 4)
        action_mask = torch.tensor([[False, True], [True, False]], dtype=torch.bool)
        pooled_ref, cnt_ref = _pool_masked_csr(
            offsets,
            action_mask,
            lambda _s, g: payload[g],
            batch_size=2,
            max_actions=2,
            feature_dim=4,
            dtype=torch.float32,
            device=torch.device("cpu"),
            output_size=None,
        )
        pooled_fast, cnt_fast = _pool_masked_csr(
            offsets,
            action_mask,
            lambda _s, g: payload[g],
            batch_size=2,
            max_actions=2,
            feature_dim=4,
            dtype=torch.float32,
            device=torch.device("cpu"),
            output_size=int(payload.shape[0]),
        )
        torch.testing.assert_close(pooled_fast, pooled_ref)
        torch.testing.assert_close(cnt_fast, cnt_ref)
        # Independently verify expected pooled values & counts (row 1 slot 0 = flat slot 2
        # averages payload[2:4] = [3.0, 4.0] -> 3.5; masked/empty slots 0, 1, 3 are exact 0.0).
        expected_pooled = torch.zeros((4, 4), dtype=torch.float32)
        expected_pooled[2].fill_(3.5)
        torch.testing.assert_close(pooled_fast, expected_pooled, atol=1e-6, rtol=0.0)
        torch.testing.assert_close(cnt_fast, torch.tensor([0, 0, 2, 0], dtype=torch.long))

    def test_effective_entropy_coef_tensor_matches_expected_values(self) -> None:
        from mage_knight_sdk.sim.rl.policy_gradient import (
            _compute_effective_entropy_coef,
            _compute_effective_entropy_coef_tensor,
        )

        # Explicitly verify formula: base * min(floor / max(ent, 1e-6), 10.0) when ent < floor.
        cases = (
            (0.0, 0.6, 0.15, 0.0),
            (0.03, 0.0, 0.15, 0.03),
            (0.03, 0.6, 1.2, 0.03),
            (0.03, 0.6, 0.6, 0.03),
            (0.03, 0.6, 0.3, 0.06),
            (0.03, 0.6, 0.15, 0.12),
            (0.03, 0.6, 0.0, 0.30),  # capped at MAX_ENTROPY_FLOOR_BOOST_RATIO (10x)
        )
        for base, floor, ent, expected in cases:
            res = _compute_effective_entropy_coef_tensor(
                base, torch.tensor(ent, dtype=torch.float32), floor,
            )
            self.assertIsInstance(res, torch.Tensor)
            self.assertAlmostEqual(float(res.item()), expected, places=6)
            self.assertAlmostEqual(
                _compute_effective_entropy_coef(base, ent, floor), expected, places=6,
            )

    def test_choose_actions_batch_nan_guard_raises_cleanly(self) -> None:
        policy = ReinforcePolicy(_small_config())
        dummy_batch = {"action_counts": np.array([2, 2], dtype=np.int32)}

        def nan_forward(_batch: dict, device: torch.device):
            logits = torch.tensor([[0.5, float("nan")], [0.2, -0.3]], device=device)
            values = torch.tensor([0.1, 0.2], device=device)
            return logits, values

        with patch.object(policy._network, "forward_batch", side_effect=nan_forward):
            with self.assertRaisesRegex(RuntimeError, "probability tensor contains"):
                policy.choose_actions_batch(dummy_batch)

    def test_evaluate_search_batch_vectorized_softmax_handles_mixed_and_zero_counts(self) -> None:
        policy = ReinforcePolicy(_small_config())
        dummy_batch = {"action_counts": np.array([0, 3, 1], dtype=np.int32)}

        def fake_forward(_batch: dict, device: torch.device):
            logits = torch.tensor(
                [
                    [float("-inf"), float("-inf"), float("-inf")],
                    [1.0, 2.0, 0.0],
                    [0.5, float("-inf"), float("-inf")],
                ],
                dtype=torch.float32,
                device=device,
            )
            values = torch.tensor([0.1, 0.2, 0.3], dtype=torch.float32, device=device)
            return logits, values

        with patch.object(policy._network, "forward_batch", side_effect=fake_forward):
            priors, vals = policy.evaluate_search_batch(dummy_batch)

        self.assertEqual(priors.shape, (3, 3))
        self.assertEqual(vals.shape, (3,))
        np.testing.assert_allclose(priors[0], np.zeros(3, dtype=np.float32), atol=1e-7)
        np.testing.assert_allclose(
            priors[1],
            np.array([0.24472847, 0.66524096, 0.09003057], dtype=np.float32),
            atol=1e-6,
        )
        self.assertAlmostEqual(float(priors[1].sum()), 1.0, places=6)
        self.assertAlmostEqual(float(priors[2, 0]), 1.0, places=6)
        np.testing.assert_allclose(priors[2, 1:], np.zeros(2, dtype=np.float32), atol=1e-7)

    def test_unified_entity_vocab_bounds_check_and_rust_vocab_size_pin(self) -> None:
        import mk_python
        from mage_knight_sdk.sim.rl.entity_transformer import (
            EntityTransformerNetwork,
            ENTITY_SCALAR_DIM_V2,
            _checked_csr_output_size,
        )
        from mage_knight_sdk.sim.rl.vocabularies import (
            CARD_VOCAB,
            ENEMY_VOCAB,
            SITE_VOCAB,
            SKILL_VOCAB,
            TERRAIN_VOCAB,
            UNIT_VOCAB,
        )

        # Pin unified embedding table sizes directly against Rust mk_python vocabs.
        rust_sizes = mk_python.get_vocab_sizes()
        self.assertEqual(TERRAIN_VOCAB.size, rust_sizes["terrain"])
        self.assertEqual(CARD_VOCAB.size, rust_sizes["card"])
        self.assertEqual(UNIT_VOCAB.size, rust_sizes["unit"])
        self.assertEqual(SKILL_VOCAB.size, rust_sizes["skill"])
        self.assertEqual(ENEMY_VOCAB.size, rust_sizes["enemy"])
        self.assertEqual(SITE_VOCAB.size, rust_sizes["site"])

        # Out-of-range vocab ID on CPU must fail loudly instead of indexing a neighbor table.
        net = EntityTransformerNetwork(d_model=32, n_heads=2, n_layers=1, emb_dim=8)
        et = torch.tensor([[0]], dtype=torch.long)  # Hex -> slot 0 uses terrain_emb
        bad_eids = torch.tensor([[[TERRAIN_VOCAB.size, 0, 0]]], dtype=torch.long)
        escalars = torch.zeros((1, 1, ENTITY_SCALAR_DIM_V2), dtype=torch.float32)
        emask = torch.tensor([[True]], dtype=torch.bool)
        with self.assertRaisesRegex(IndexError, "Entity vocab ID out of range"):
            net._encode_entity_vocab_ids(et, bad_eids, escalars, emask)

        # Mismatched CSR offset span total vs payload length must raise ValueError.
        bad_offsets = np.array([0, 2, 2], dtype=np.int32)
        with self.assertRaisesRegex(ValueError, "CSR offset span total"):
            _checked_csr_output_size(bad_offsets, 3, 1, 2, name="action_target_offsets")

    def test_load_checkpoint_resets_optimizer_fused_flag_to_target_device(self) -> None:
        policy = ReinforcePolicy(_small_config())
        # Perform an optimizer step before saving so Adam's state dict contains initialized
        # `step`, `exp_avg`, and `exp_avg_sq` tensors.
        for p in policy._network.parameters():
            p.grad = torch.ones_like(p) * 0.01
        policy._optimizer.step()
        policy._optimizer.zero_grad()

        with tempfile.TemporaryDirectory() as tmpdir:
            # 1. CUDA fused checkpoint resumed on CPU -> fused reset to False before load_state_dict.
            ckpt_fused = Path(tmpdir) / "cuda_fused.pt"
            policy.save_checkpoint(ckpt_fused)
            payload = torch.load(ckpt_fused, map_location="cpu", weights_only=False)
            for group in payload["optimizer_state_dict"]["param_groups"]:
                group["fused"] = True
            torch.save(payload, ckpt_fused)

            loaded_cpu, _ = ReinforcePolicy.load_checkpoint(ckpt_fused, device_override="cpu")
            for group in loaded_cpu._optimizer.param_groups:
                self.assertFalse(group.get("fused", False))
            for p in loaded_cpu._network.parameters():
                p.grad = torch.zeros_like(p)
            loaded_cpu._optimizer.step()

            # 2. Pre-fused (non-fused) initialized checkpoint resumed on CUDA -> fused=True set
            #    before load_state_dict so Adam migrates `step` tensors onto CUDA cleanly.
            if torch.cuda.is_available():
                ckpt_nonfused = Path(tmpdir) / "cpu_nonfused.pt"
                policy.save_checkpoint(ckpt_nonfused)
                payload_nf = torch.load(ckpt_nonfused, map_location="cpu", weights_only=False)
                for group in payload_nf["optimizer_state_dict"]["param_groups"]:
                    group["fused"] = False
                torch.save(payload_nf, ckpt_nonfused)

                loaded_cuda, _ = ReinforcePolicy.load_checkpoint(
                    ckpt_nonfused, device_override="cuda",
                )
                for group in loaded_cuda._optimizer.param_groups:
                    self.assertTrue(group.get("fused", False))
                for p in loaded_cuda._network.parameters():
                    p.grad = torch.zeros_like(p)
                loaded_cuda._optimizer.step()

    def test_bucket_padding_matches_unpadded_forward_gradients_and_state_dict(self) -> None:
        from mk_python import PyVecEnv
        from mage_knight_sdk.sim.rl.entity_transformer import (
            EntityTransformerNetwork,
            _bucket_pad_size,
        )

        self.assertEqual(_bucket_pad_size(0, 16), 16)
        self.assertEqual(_bucket_pad_size(1, 16), 16)
        self.assertEqual(_bucket_pad_size(16, 16), 16)
        self.assertEqual(_bucket_pad_size(17, 16), 32)

        torch.manual_seed(11)
        net = EntityTransformerNetwork(d_model=32, n_heads=2, n_layers=1, emb_dim=8)
        # Value head projection defaults to zeros; initialize with deterministic nonzero
        # weights so critic logits and value-bin ordering are genuinely tested.
        with torch.no_grad():
            torch.nn.init.normal_(net.value_head.proj.weight, mean=0.0, std=0.25)
            net.value_head.proj.bias.copy_(
                torch.linspace(-0.5, 0.5, net.value_head.num_bins),
            )
        keys_before = list(net.state_dict().keys())

        env = PyVecEnv(num_envs=3, base_seed=42, hero="arythea", max_steps=40, encoder_version=2)
        batch = env.encode_batch()
        device = torch.device("cpu")
        bin_weights = torch.linspace(-1.0, 2.0, net.value_head.num_bins, device=device)

        def _bin_sensitive_loss(logits: torch.Tensor, val_logits: torch.Tensor) -> torch.Tensor:
            action_weights = torch.arange(
                1, logits.shape[1] + 1, device=logits.device, dtype=logits.dtype,
            ).unsqueeze(0)
            masked = logits.masked_fill(logits == float("-inf"), 0.0)
            return (masked * action_weights).sum() + (val_logits * bin_weights).sum()

        # Unpadded baseline forward + backward.
        net.zero_grad()
        logits_ref, val_ref = net.forward_batch_raw(batch, device)
        self.assertGreater(float(val_ref.abs().max().item()), 1e-3)
        loss_ref = _bin_sensitive_loss(logits_ref, val_ref)
        loss_ref.backward()
        grads_ref = {
            name: p.grad.detach().clone()
            for name, p in net.named_parameters()
            if p.grad is not None
        }

        # Bucket-padded (multiple=16) must actually pad inputs to multiples of 16 while
        # preserving exact output shapes, values, gradients, and checkpoint state_dict keys.
        net.enable_bucket_padding(16)
        self.assertEqual(list(net.state_dict().keys()), keys_before)
        seen_e: list[int] = []
        seen_m: list[int] = []
        orig_enc = net._encode_tokens
        orig_score = net._score_actions_dense

        def _spy_enc(*enc_args: Any, **enc_kwargs: Any) -> Any:
            seen_e.append(int(enc_args[2].shape[1]))
            return orig_enc(*enc_args, **enc_kwargs)

        def _spy_score(*sc_args: Any, **sc_kwargs: Any) -> Any:
            seen_m.append(int(sc_args[2].shape[1]))
            return orig_score(*sc_args, **sc_kwargs)

        net.zero_grad()
        with (
            unittest.mock.patch.object(net, "_encode_tokens", side_effect=_spy_enc),
            unittest.mock.patch.object(net, "_score_actions_dense", side_effect=_spy_score),
        ):
            logits_pad, val_pad = net.forward_batch_raw(batch, device)
        expected_e = _bucket_pad_size(int(batch["max_entities"]), 16)
        expected_m = _bucket_pad_size(int(batch["max_actions"]), 16)
        self.assertEqual(seen_e, [expected_e])
        self.assertEqual(seen_m, [expected_m])
        self.assertEqual(logits_pad.shape, logits_ref.shape)
        self.assertEqual(val_pad.shape, val_ref.shape)
        torch.testing.assert_close(logits_pad, logits_ref, atol=1e-5, rtol=1e-5)
        torch.testing.assert_close(val_pad, val_ref, atol=1e-5, rtol=1e-5)

        loss_pad = _bin_sensitive_loss(logits_pad, val_pad)
        loss_pad.backward()
        for name, ref_g in grads_ref.items():
            actual_g = dict(net.named_parameters())[name].grad
            self.assertIsNotNone(actual_g, f"missing grad for {name}")
            assert actual_g is not None
            torch.testing.assert_close(actual_g, ref_g, atol=1e-5, rtol=1e-5)

        # Also verify zero-entity batch (max_e=0 -> padded to 16) matches unpadded.
        zero_e_batch = {
            **batch,
            "entity_counts": np.zeros(3, dtype=np.int32),
            "entity_types": np.zeros((3, 0), dtype=np.int32),
            "entity_ids": np.zeros((3, 0, 3), dtype=np.int32),
            "entity_scalars": np.zeros((3, 0, batch["entity_scalars"].shape[-1]), dtype=np.float32),
            "max_entities": 0,
            "action_target_entity_idx": np.full_like(batch["action_target_entity_idx"], -1),
            "action_secondary_entity_idx": np.full_like(batch["action_secondary_entity_idx"], -1),
        }
        with torch.no_grad():
            net.enable_bucket_padding(0)
            l_zero_ref, v_zero_ref = net.forward_batch_raw(zero_e_batch, device)
            net.enable_bucket_padding(16)
            l_zero_pad, v_zero_pad = net.forward_batch_raw(zero_e_batch, device)
        torch.testing.assert_close(l_zero_pad, l_zero_ref, atol=1e-5, rtol=1e-5)
        torch.testing.assert_close(v_zero_pad, v_zero_ref, atol=1e-5, rtol=1e-5)

        # Build a multi-target CSR batch (non-empty action_target_ids and
        # action_target_entity_indices) and capture its unpadded eager reference first.
        b_size = int(batch["action_counts"].shape[0])
        max_m = int(batch["max_actions"])
        v_offs = np.zeros(b_size * (max_m + 1), dtype=np.int32)
        e_offs = np.zeros(b_size * (max_m + 1), dtype=np.int32)
        v_offs[1 : max_m + 1] = 2
        v_offs[max_m + 1 :] = 2
        e_offs[1 : max_m + 1] = 2
        e_offs[max_m + 1 :] = 2
        csr_batch = {
            **batch,
            "action_target_offsets": v_offs,
            "action_target_ids": np.array([1, 2], dtype=np.int32),
            "action_target_entity_offsets": e_offs,
            "action_target_entity_indices": np.array([0, 1], dtype=np.int32),
        }
        net.enable_bucket_padding(0)
        net.zero_grad()
        logits_csr_ref, val_csr_ref = net.forward_batch_raw(csr_batch, device)
        _bin_sensitive_loss(logits_csr_ref, val_csr_ref).backward()
        grads_csr_ref = {
            name: p.grad.detach().clone()
            for name, p in net.named_parameters()
            if p.grad is not None
        }
        # Env 0 action 0 pools multi-target embeddings + tokens -> distinct from dense logits,
        # while env 1 (no multi-targets) stays bit-exact with logits_ref[1].
        self.assertFalse(torch.allclose(logits_csr_ref[0, 0], logits_ref[0, 0], atol=1e-5))
        torch.testing.assert_close(logits_csr_ref[1], logits_ref[1], atol=1e-5, rtol=1e-5)

        # Exercise enable_compile (with eager backend so Dynamo tracing runs fast on CPU CI),
        # verify BOTH _compiled_encode and _compiled_score are installed and invoked on BOTH
        # dense batches AND multi-target CSR batches (shuffled PPO minibatches almost always
        # contain multi-target actions), and verify forward + backward gradient parity.
        self.assertIsNone(net._compiled_encode)
        self.assertIsNone(net._compiled_score)
        net.enable_compile(backend="eager", bucket_multiple=16)
        self.assertIsNotNone(net._compiled_encode)
        self.assertIsNotNone(net._compiled_score)
        self.assertEqual(list(net.state_dict().keys()), keys_before)
        enc_calls = 0
        score_calls = 0
        compiled_enc_fn = net._compiled_encode
        compiled_score_fn = net._compiled_score
        assert compiled_enc_fn is not None and compiled_score_fn is not None

        def _counting_enc(*c_args: Any, **c_kwargs: Any) -> Any:
            nonlocal enc_calls
            enc_calls += 1
            return compiled_enc_fn(*c_args, **c_kwargs)

        def _counting_score(*c_args: Any, **c_kwargs: Any) -> Any:
            nonlocal score_calls
            score_calls += 1
            return compiled_score_fn(*c_args, **c_kwargs)

        with (
            unittest.mock.patch.object(net, "_compiled_encode", side_effect=_counting_enc),
            unittest.mock.patch.object(net, "_compiled_score", side_effect=_counting_score),
        ):
            # 1) Dense batch compiled forward + backward
            net.zero_grad()
            logits_compiled, val_compiled = net.forward_batch_raw(batch, device)
            torch.testing.assert_close(logits_compiled, logits_ref, atol=1e-5, rtol=1e-5)
            torch.testing.assert_close(val_compiled, val_ref, atol=1e-5, rtol=1e-5)
            _bin_sensitive_loss(logits_compiled, val_compiled).backward()
            for name, ref_g in grads_ref.items():
                actual_g = dict(net.named_parameters())[name].grad
                self.assertIsNotNone(actual_g, f"missing compiled grad for {name}")
                assert actual_g is not None
                torch.testing.assert_close(actual_g, ref_g, atol=1e-5, rtol=1e-5)

            # 2) Multi-target CSR batch compiled forward + backward (must STILL hit compiled!)
            net.zero_grad()
            logits_csr_c, val_csr_c = net.forward_batch_raw(csr_batch, device)
            self.assertEqual(logits_csr_c.shape, logits_csr_ref.shape)
            torch.testing.assert_close(logits_csr_c, logits_csr_ref, atol=1e-5, rtol=1e-5)
            torch.testing.assert_close(val_csr_c, val_csr_ref, atol=1e-5, rtol=1e-5)
            _bin_sensitive_loss(logits_csr_c, val_csr_c).backward()
            for name, ref_g in grads_csr_ref.items():
                actual_g = dict(net.named_parameters())[name].grad
                self.assertIsNotNone(actual_g, f"missing compiled CSR grad for {name}")
                assert actual_g is not None
                torch.testing.assert_close(actual_g, ref_g, atol=1e-5, rtol=1e-5)

        self.assertEqual(enc_calls, 2)
        self.assertEqual(score_calls, 2)

    def test_use_compile_checkpoint_override_roundtrip(self) -> None:
        policy_on = ReinforcePolicy(_small_config(use_compile=True))
        policy_off = ReinforcePolicy(_small_config(use_compile=False))
        self.assertFalse(policy_on._use_compile)  # CPU disables CUDA compile cleanly
        with tempfile.TemporaryDirectory() as tmpdir:
            ckpt_on = Path(tmpdir) / "compile_on.pt"
            ckpt_off = Path(tmpdir) / "compile_off.pt"
            policy_on.save_checkpoint(ckpt_on)
            policy_off.save_checkpoint(ckpt_off)

            # load_checkpoint override semantics (None preserves, True/False override).
            loaded_default, _ = ReinforcePolicy.load_checkpoint(ckpt_on, device_override="cpu")
            self.assertTrue(loaded_default.config.use_compile)
            loaded_off, _ = ReinforcePolicy.load_checkpoint(
                ckpt_on, device_override="cpu", use_compile_override=False,
            )
            self.assertFalse(loaded_off.config.use_compile)
            loaded_on, _ = ReinforcePolicy.load_checkpoint(
                ckpt_off, device_override="cpu", use_compile_override=True,
            )
            self.assertTrue(loaded_on.config.use_compile)

            # load_weights override semantics (None preserves, True/False override).
            w_default, _ = ReinforcePolicy.load_weights(ckpt_on, device_override="cpu")
            self.assertTrue(w_default.config.use_compile)
            w_off, _ = ReinforcePolicy.load_weights(
                ckpt_on, device_override="cpu", use_compile_override=False,
            )
            self.assertFalse(w_off.config.use_compile)
            w_on, _ = ReinforcePolicy.load_weights(
                ckpt_off, device_override="cpu", use_compile_override=True,
            )
            self.assertTrue(w_on.config.use_compile)

    def test_train_rl_cli_compile_flag_wiring(self) -> None:
        from mage_knight_sdk.cli import train_rl

        parser = train_rl._build_parser()
        self.assertIsNone(parser.parse_args([]).compile)
        self.assertTrue(parser.parse_args(["--compile"]).compile)
        self.assertFalse(parser.parse_args(["--no-compile"]).compile)

        base_args = [
            "--ppo",
            "--episodes", "1",
            "--device", "cpu",
            "--embedding-dim", "8",
            "--d-model", "32",
            "--n-heads", "2",
            "--n-layers", "1",
            "--ffn-mult", "2",
        ]

        captured: list[ReinforcePolicy] = []

        def _capture_ppo(*_args: Any, **_kwargs: Any) -> int:
            captured.append(_args[1])
            return 0

        with tempfile.TemporaryDirectory() as tmpdir:
            tmp = Path(tmpdir)
            ckpt_on = tmp / "saved_compile_on.pt"
            ReinforcePolicy(_small_config(use_compile=True)).save_checkpoint(ckpt_on)

            with unittest.mock.patch.object(
                train_rl, "_train_ppo_native", side_effect=_capture_ppo,
            ):
                # 1) Fresh run: default -> False, --compile -> True, --no-compile -> False
                for idx, (extra, expected) in enumerate((
                    ([], False),
                    (["--compile"], True),
                    (["--no-compile"], False),
                )):
                    captured.clear()
                    rc = train_rl.main(
                        base_args + ["--checkpoint-dir", str(tmp / f"fresh_{idx}")] + extra,
                    )
                    self.assertEqual(rc, 0)
                    self.assertEqual(len(captured), 1)
                    self.assertIs(captured[0].config.use_compile, expected)

                # 2) --resume: omitted preserves saved True; --no-compile overrides to False
                for idx, (extra, expected) in enumerate((
                    ([], True),
                    (["--no-compile"], False),
                )):
                    captured.clear()
                    rc = train_rl.main(
                        base_args
                        + ["--resume", str(ckpt_on), "--checkpoint-dir", str(tmp / f"res_{idx}")]
                        + extra,
                    )
                    self.assertEqual(rc, 0)
                    self.assertEqual(len(captured), 1)
                    self.assertIs(captured[0].config.use_compile, expected)

                # 3) --init-weights: omitted preserves saved True; --no-compile overrides to False
                for idx, (extra, expected) in enumerate((
                    ([], True),
                    (["--no-compile"], False),
                )):
                    captured.clear()
                    rc = train_rl.main(
                        base_args
                        + [
                            "--init-weights", str(ckpt_on),
                            "--checkpoint-dir", str(tmp / f"init_{idx}"),
                        ]
                        + extra,
                    )
                    self.assertEqual(rc, 0)
                    self.assertEqual(len(captured), 1)
                    self.assertIs(captured[0].config.use_compile, expected)


if __name__ == "__main__":
    unittest.main()
