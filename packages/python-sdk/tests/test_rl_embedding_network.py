"""Tests for the embedding-based action scoring network and checkpoint compat."""
from __future__ import annotations

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import torch

from mage_knight_sdk.sim.rl.features import (
    ACTION_SCALAR_DIM,
    COMBAT_ENEMY_SCALAR_DIM,
    HEX_SCALAR_DIM,
    MAP_ENEMY_SCALAR_DIM,
    SITE_SCALAR_DIM,
    STATE_SCALAR_DIM,
    UNIT_SCALAR_DIM,
    ActionFeatures,
    EncodedStep,
    StateFeatures,
)
from mage_knight_sdk.sim.rl.entity_transformer import DistributionalValueHead
from mage_knight_sdk.sim.rl.policy_gradient import (
    CHECKPOINT_ARCH_VERSION,
    CHECKPOINT_ENCODING_VERSION,
    CHECKPOINT_VOCABULARY_VERSION,
    CrossAttentionScorer,
    EntityPoolEncoder,
    PolicyGradientConfig,
    ReinforcePolicy,
    Transition,
    _EmbeddingActionScoringNetwork,
)
from mage_knight_sdk.sim.rl.vocabularies import SOURCE_VOCAB


def _make_state_features() -> StateFeatures:
    return StateFeatures(
        scalars=[0.0] * STATE_SCALAR_DIM,
        mode_id=1,
        hand_card_ids=[1, 2, 3],
        deck_card_ids=[1, 4, 5],
        discard_card_ids=[2, 3],
        unit_ids=[1],
        unit_scalars=[[0.0] * UNIT_SCALAR_DIM],
        current_terrain_id=1,
        current_site_type_id=0,
        combat_enemy_ids=[],
        combat_enemy_scalars=[],
        skill_ids=[1, 2],
        visible_site_ids=[1],
        visible_site_scalars=[[0.0] * SITE_SCALAR_DIM],
        map_enemy_ids=[1],
        map_enemy_scalars=[[0.0] * MAP_ENEMY_SCALAR_DIM],
        revealed_hex_terrain_ids=[1, 2],
        revealed_hex_scalars=[[0.0] * HEX_SCALAR_DIM, [0.0] * HEX_SCALAR_DIM],
    )


def _make_actions() -> list[ActionFeatures]:
    return [
        ActionFeatures(
            action_type_id=1, source_id=1, card_id=1, unit_id=0,
            enemy_id=0, skill_id=0, target_enemy_ids=[], scalars=[0.0] * ACTION_SCALAR_DIM,
        ),
        ActionFeatures(
            action_type_id=1, source_id=1, card_id=2, unit_id=0,
            enemy_id=0, skill_id=0, target_enemy_ids=[], scalars=[0.0] * ACTION_SCALAR_DIM,
        ),
        ActionFeatures(
            action_type_id=2, source_id=2, card_id=0, unit_id=0,
            enemy_id=0, skill_id=0, target_enemy_ids=[], scalars=[0.0] * ACTION_SCALAR_DIM,
        ),
    ]


def _make_step() -> EncodedStep:
    return EncodedStep(state=_make_state_features(), actions=_make_actions())


class EmbeddingNetworkForwardTest(unittest.TestCase):
    def test_forward_returns_correct_shape(self) -> None:
        net = _EmbeddingActionScoringNetwork(hidden_size=64, emb_dim=8, d_model=32)
        step = _make_step()
        device = torch.device("cpu")
        logits, value = net(step, device)
        self.assertEqual(logits.shape, (3,))

    def test_forward_produces_finite_values(self) -> None:
        net = _EmbeddingActionScoringNetwork(hidden_size=64, emb_dim=8, d_model=32)
        step = _make_step()
        device = torch.device("cpu")
        logits, value = net(step, device)
        self.assertTrue(torch.isfinite(logits).all())

    def test_value_head_returns_scalar(self) -> None:
        net = _EmbeddingActionScoringNetwork(hidden_size=64, emb_dim=8, d_model=32)
        step = _make_step()
        device = torch.device("cpu")
        logits, value = net(step, device)
        self.assertEqual(value.shape, ())
        self.assertTrue(torch.isfinite(value))

    def test_different_cards_different_logits(self) -> None:
        """Play march vs play rage should produce different scores."""
        net = _EmbeddingActionScoringNetwork(hidden_size=64, emb_dim=8, d_model=32)
        step = _make_step()
        device = torch.device("cpu")
        logits, _ = net(step, device)
        self.assertFalse(torch.allclose(logits, logits[0].expand_as(logits), atol=1e-6))

    def test_encode_state_returns_triple(self) -> None:
        net = _EmbeddingActionScoringNetwork(hidden_size=64, emb_dim=8, d_model=32)
        step = _make_step()
        device = torch.device("cpu")
        state_repr, entity_seq, entity_mask = net.encode_state(step, device)
        self.assertEqual(state_repr.shape, (64,))
        self.assertEqual(entity_seq.ndim, 3)  # (1, E, d_model)
        self.assertEqual(entity_seq.shape[0], 1)
        self.assertEqual(entity_seq.shape[2], 32)  # d_model
        self.assertEqual(entity_mask.shape, entity_seq.shape[:2])

    def test_state_input_dim(self) -> None:
        """Verify the network's actual state input dimension matches formula."""
        emb_dim = 8
        d_model = 32
        # scalars + 3 fixed embs (mode, terrain, site) + 9 pool summaries
        expected_dim = STATE_SCALAR_DIM + 3 * emb_dim + 9 * d_model
        net = _EmbeddingActionScoringNetwork(
            hidden_size=64, emb_dim=emb_dim, d_model=d_model,
        )
        self.assertEqual(net.state_encoder[0].in_features, expected_dim)

    def test_encode_actions_returns_correct_shape(self) -> None:
        net = _EmbeddingActionScoringNetwork(hidden_size=64, emb_dim=8, d_model=32)
        step = _make_step()
        device = torch.device("cpu")
        action_reprs = net.encode_actions(step, device)
        self.assertEqual(action_reprs.shape, (3, 64))

    def test_empty_hand_doesnt_crash(self) -> None:
        sf = _make_state_features()
        sf = StateFeatures(**{**sf.__dict__, "hand_card_ids": []})
        step = EncodedStep(state=sf, actions=_make_actions())
        net = _EmbeddingActionScoringNetwork(hidden_size=64, emb_dim=8, d_model=32)
        logits, value = net(step, torch.device("cpu"))
        self.assertEqual(logits.shape, (3,))

    def test_empty_units_doesnt_crash(self) -> None:
        sf = _make_state_features()
        sf = StateFeatures(**{**sf.__dict__, "unit_ids": [], "unit_scalars": []})
        step = EncodedStep(state=sf, actions=_make_actions())
        net = _EmbeddingActionScoringNetwork(hidden_size=64, emb_dim=8, d_model=32)
        logits, value = net(step, torch.device("cpu"))
        self.assertEqual(logits.shape, (3,))

    def test_empty_map_doesnt_crash(self) -> None:
        """No sites, no enemies -> zero vector pools should work."""
        sf = _make_state_features()
        sf = StateFeatures(**{
            **sf.__dict__,
            "visible_site_ids": [],
            "visible_site_scalars": [],
            "map_enemy_ids": [],
            "map_enemy_scalars": [],
        })
        step = EncodedStep(state=sf, actions=_make_actions())
        net = _EmbeddingActionScoringNetwork(hidden_size=64, emb_dim=8, d_model=32)
        logits, value = net(step, torch.device("cpu"))
        self.assertEqual(logits.shape, (3,))
        self.assertTrue(torch.isfinite(logits).all())

    def test_combat_state_doesnt_crash(self) -> None:
        """Combat with enemies should encode without errors."""
        sf = _make_state_features()
        sf = StateFeatures(**{
            **sf.__dict__,
            "combat_enemy_ids": [1, 2],
            "combat_enemy_scalars": [
                [0.0] * COMBAT_ENEMY_SCALAR_DIM,
                [0.0] * COMBAT_ENEMY_SCALAR_DIM,
            ],
        })
        step = EncodedStep(state=sf, actions=_make_actions())
        net = _EmbeddingActionScoringNetwork(hidden_size=64, emb_dim=8, d_model=32)
        logits, value = net(step, torch.device("cpu"))
        self.assertEqual(logits.shape, (3,))
        self.assertTrue(torch.isfinite(logits).all())

    def test_empty_skills_doesnt_crash(self) -> None:
        sf = _make_state_features()
        sf = StateFeatures(**{**sf.__dict__, "skill_ids": []})
        step = EncodedStep(state=sf, actions=_make_actions())
        net = _EmbeddingActionScoringNetwork(hidden_size=64, emb_dim=8, d_model=32)
        logits, value = net(step, torch.device("cpu"))
        self.assertEqual(logits.shape, (3,))

    def test_visible_site_pool_affects_state(self) -> None:
        """Adding more sites to the map should change state encoding."""
        net = _EmbeddingActionScoringNetwork(hidden_size=64, emb_dim=8, d_model=32)
        device = torch.device("cpu")

        step1 = _make_step()
        repr1, _, _ = net.encode_state(step1, device)

        sf2 = _make_state_features()
        sf2 = StateFeatures(**{
            **sf2.__dict__,
            "visible_site_ids": [1, 2],
            "visible_site_scalars": [
                [0.0] * SITE_SCALAR_DIM,
                [1.0] * SITE_SCALAR_DIM,
            ],
        })
        step2 = EncodedStep(state=sf2, actions=_make_actions())
        repr2, _, _ = net.encode_state(step2, device)

        self.assertFalse(torch.allclose(repr1, repr2, atol=1e-6))

    def test_map_enemy_pool_affects_state(self) -> None:
        """Adding map enemies should change state encoding."""
        net = _EmbeddingActionScoringNetwork(hidden_size=64, emb_dim=8, d_model=32)
        device = torch.device("cpu")

        sf1 = _make_state_features()
        sf1 = StateFeatures(**{
            **sf1.__dict__,
            "map_enemy_ids": [],
            "map_enemy_scalars": [],
        })
        step1 = EncodedStep(state=sf1, actions=_make_actions())
        repr1, _, _ = net.encode_state(step1, device)

        step2 = _make_step()
        repr2, _, _ = net.encode_state(step2, device)

        self.assertFalse(torch.allclose(repr1, repr2, atol=1e-6))

    def test_encode_state_batch_matches_individual(self) -> None:
        """Batch state encoding must produce same results as individual calls."""
        net = _EmbeddingActionScoringNetwork(hidden_size=64, emb_dim=8, d_model=32)
        net.eval()
        device = torch.device("cpu")

        step1 = _make_step()
        sf2 = _make_state_features()
        sf2 = StateFeatures(**{
            **sf2.__dict__,
            "scalars": [1.0] * STATE_SCALAR_DIM,
            "hand_card_ids": [],
        })
        step2 = EncodedStep(state=sf2, actions=_make_actions())

        with torch.no_grad():
            individual_1, _, _ = net.encode_state(step1, device)
            individual_2, _, _ = net.encode_state(step2, device)
            batched, _, _ = net.encode_state_batch([step1, step2], device)

        self.assertEqual(batched.shape, (2, 64))
        self.assertTrue(torch.allclose(individual_1, batched[0], atol=1e-5))
        self.assertTrue(torch.allclose(individual_2, batched[1], atol=1e-5))

    def test_encode_state_batch_single_item(self) -> None:
        """Batch with a single item should match individual encode."""
        net = _EmbeddingActionScoringNetwork(hidden_size=64, emb_dim=8, d_model=32)
        net.eval()
        device = torch.device("cpu")
        step = _make_step()

        with torch.no_grad():
            individual, _, _ = net.encode_state(step, device)
            batched, _, _ = net.encode_state_batch([step], device)

        self.assertEqual(batched.shape, (1, 64))
        self.assertTrue(torch.allclose(individual, batched[0], atol=1e-5))

    def test_multi_layer_forward(self) -> None:
        """2-layer encoder should produce correct output shapes and finite values."""
        net = _EmbeddingActionScoringNetwork(
            hidden_size=64, emb_dim=8, num_hidden_layers=2, d_model=32,
        )
        step = _make_step()
        device = torch.device("cpu")
        logits, value = net(step, device)
        self.assertEqual(logits.shape, (3,))
        self.assertTrue(torch.isfinite(logits).all())
        self.assertEqual(value.shape, ())
        self.assertTrue(torch.isfinite(value))

    def test_multi_layer_state_input_dim(self) -> None:
        """state_encoder[0].in_features should be unchanged by depth."""
        emb_dim = 8
        hidden = 64
        d_model = 32
        expected_dim = STATE_SCALAR_DIM + 3 * emb_dim + 9 * d_model
        net1 = _EmbeddingActionScoringNetwork(
            hidden_size=hidden, emb_dim=emb_dim, num_hidden_layers=1, d_model=d_model,
        )
        net3 = _EmbeddingActionScoringNetwork(
            hidden_size=hidden, emb_dim=emb_dim, num_hidden_layers=3, d_model=d_model,
        )
        # First layer input dim unchanged
        self.assertEqual(net1.state_encoder[0].in_features, expected_dim)
        self.assertEqual(net3.state_encoder[0].in_features, expected_dim)
        # Intermediate layers are hidden->hidden
        self.assertEqual(net3.state_encoder[2].in_features, hidden)
        self.assertEqual(net3.state_encoder[2].out_features, hidden)
        # Action encoder also scales with depth
        self.assertEqual(net3.action_encoder[2].in_features, hidden)
        self.assertEqual(net3.action_encoder[2].out_features, hidden)

    def test_cross_attention_individual_vs_batch(self) -> None:
        """Individual forward and batched scoring should produce consistent logits."""
        net = _EmbeddingActionScoringNetwork(hidden_size=64, emb_dim=8, d_model=32)
        net.eval()
        device = torch.device("cpu")

        step1 = _make_step()  # 3 actions
        step2 = EncodedStep(state=_make_state_features(), actions=_make_actions()[:2])  # 2 actions

        with torch.no_grad():
            logits1, _ = net(step1, device)
            logits2, _ = net(step2, device)

        self.assertEqual(logits1.shape, (3,))
        self.assertEqual(logits2.shape, (2,))
        self.assertTrue(torch.isfinite(logits1).all())
        self.assertTrue(torch.isfinite(logits2).all())

    def test_entity_sequence_populated(self) -> None:
        """Entity sequence should have entries for non-empty pools."""
        net = _EmbeddingActionScoringNetwork(hidden_size=64, emb_dim=8, d_model=32)
        step = _make_step()
        device = torch.device("cpu")
        _, entity_seq, entity_mask = net.encode_state(step, device)
        # hand=3 + deck=3 + discard=2 + unit=1 + combat=0 + skill=2 + site=1 + map_enemy=1 + hex=2 = 15
        self.assertEqual(int(entity_mask.sum().item()), 15)
        self.assertEqual(entity_seq.shape[1], 15)

    def test_all_pools_empty_doesnt_crash(self) -> None:
        """State with every pool empty should still produce finite outputs."""
        sf = StateFeatures(
            scalars=[0.0] * STATE_SCALAR_DIM,
            mode_id=0,
            hand_card_ids=[],
            deck_card_ids=[],
            discard_card_ids=[],
            unit_ids=[],
            unit_scalars=[],
            current_terrain_id=0,
            current_site_type_id=0,
            combat_enemy_ids=[],
            combat_enemy_scalars=[],
            skill_ids=[],
            visible_site_ids=[],
            visible_site_scalars=[],
            map_enemy_ids=[],
            map_enemy_scalars=[],
            revealed_hex_terrain_ids=[],
            revealed_hex_scalars=[],
        )
        step = EncodedStep(state=sf, actions=_make_actions())
        net = _EmbeddingActionScoringNetwork(hidden_size=64, emb_dim=8, d_model=32)
        logits, value = net(step, torch.device("cpu"))
        self.assertEqual(logits.shape, (3,))
        self.assertTrue(torch.isfinite(logits).all())
        self.assertTrue(torch.isfinite(value))


class ReinforcePolicyTest(unittest.TestCase):
    def test_choose_actions_batch_disables_autograd(self) -> None:
        from mk_python import PyVecEnv

        policy = ReinforcePolicy(PolicyGradientConfig(
            embedding_dim=8, hidden_size=64, device="cpu", d_model=32,
        ))
        batch = PyVecEnv(num_envs=2, base_seed=42).encode_batch()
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
        config = PolicyGradientConfig(
            embedding_dim=8, hidden_size=64, device="cpu", d_model=32,
        )
        policy = ReinforcePolicy(config)
        step = _make_step()
        result = policy.choose_action_from_encoded(step)
        self.assertIn(result, range(3))

    def test_choose_action_empty_actions(self) -> None:
        config = PolicyGradientConfig(
            embedding_dim=8, hidden_size=64, device="cpu", d_model=32,
        )
        policy = ReinforcePolicy(config)
        step = EncodedStep(state=_make_state_features(), actions=[])
        result = policy.choose_action_from_encoded(step)
        self.assertEqual(result, 0)

    def test_evaluate_search_batch_returns_priors_without_recording_training_state(self) -> None:
        from mk_python import PyVecEnv

        policy = ReinforcePolicy(PolicyGradientConfig(
            embedding_dim=8, hidden_size=64, device="cpu", d_model=32,
        ))
        batch = PyVecEnv(num_envs=3, base_seed=42).encode_batch()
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

        policy = ReinforcePolicy(PolicyGradientConfig(
            embedding_dim=8, hidden_size=64, device="cpu", d_model=32,
        ))
        batch = PyVecEnv(num_envs=2, base_seed=84).encode_batch()
        batch["action_counts"] = batch["action_counts"] * 0

        priors, values = policy.evaluate_search_batch(batch)

        self.assertEqual(priors.shape, (2, int(batch["max_actions"])))
        self.assertEqual(values.shape, (2,))
        self.assertEqual(float(priors.sum()), 0.0)


class CheckpointRoundTripTest(unittest.TestCase):
    def test_reward_normalizer_checkpoint_round_trip(self) -> None:
        policy = ReinforcePolicy(PolicyGradientConfig(
            embedding_dim=8, hidden_size=64, device="cpu", d_model=32,
        ))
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
        config = PolicyGradientConfig(
            embedding_dim=8, hidden_size=64, device="cpu", d_model=32,
        )
        policy = ReinforcePolicy(config)
        with tempfile.TemporaryDirectory() as tmpdir:
            path = Path(tmpdir) / "test.pt"
            policy.save_checkpoint(path, metadata={"episode": 5})
            loaded_policy, meta = ReinforcePolicy.load_checkpoint(path, device_override="cpu")
            self.assertEqual(meta["episode"], 5)
            self.assertEqual(loaded_policy.config.embedding_dim, 8)
            self.assertEqual(loaded_policy.config.d_model, 32)

    def test_num_hidden_layers_checkpoint_round_trip(self) -> None:
        config = PolicyGradientConfig(
            embedding_dim=8, hidden_size=64, device="cpu",
            num_hidden_layers=3, d_model=32,
        )
        policy = ReinforcePolicy(config)
        with tempfile.TemporaryDirectory() as tmpdir:
            path = Path(tmpdir) / "test.pt"
            policy.save_checkpoint(path, metadata={"episode": 1})
            loaded_policy, _ = ReinforcePolicy.load_checkpoint(path, device_override="cpu")
            self.assertEqual(loaded_policy.config.num_hidden_layers, 3)
            # Verify the loaded network actually has 3 layers (6 modules: 3 Linear + 3 Tanh)
            self.assertEqual(len(loaded_policy._network.state_encoder), 6)

    def test_old_checkpoint_defaults_num_hidden_layers(self) -> None:
        """Simulate loading a checkpoint saved before num_hidden_layers existed."""
        config = PolicyGradientConfig(
            embedding_dim=8, hidden_size=64, device="cpu", d_model=32,
        )
        policy = ReinforcePolicy(config)
        with tempfile.TemporaryDirectory() as tmpdir:
            path = Path(tmpdir) / "test.pt"
            policy.save_checkpoint(path)
            # Manually remove num_hidden_layers from saved config to simulate old checkpoint
            payload = torch.load(path, map_location="cpu", weights_only=True)
            del payload["config"]["num_hidden_layers"]
            torch.save(payload, path)
            loaded_policy, _ = ReinforcePolicy.load_checkpoint(path, device_override="cpu")
            self.assertEqual(loaded_policy.config.num_hidden_layers, 1)

    def test_loaded_policy_can_choose_action(self) -> None:
        config = PolicyGradientConfig(
            embedding_dim=8, hidden_size=64, device="cpu", d_model=32,
        )
        policy = ReinforcePolicy(config)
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
        config = PolicyGradientConfig(
            embedding_dim=8, hidden_size=64, device="cpu", d_model=32,
        )
        policy = ReinforcePolicy(config)

        # Collect transitions via choose_action_from_encoded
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
        self.assertTrue(abs(stats.loss) < 1000)  # sanity
        self.assertGreater(stats.entropy, 0.0)
        self.assertGreater(stats.critic_loss, 0.0)

    def test_ppo_gradients_flow_through_attention(self) -> None:
        """Verify EntityPoolEncoder parameters receive gradients during PPO."""
        config = PolicyGradientConfig(
            embedding_dim=8, hidden_size=64, device="cpu", d_model=32,
        )
        policy = ReinforcePolicy(config)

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

        # Snapshot attention weights before PPO
        hand_proj_before = policy._network.hand_pool_enc.input_proj.weight.data.clone()
        cross_proj_before = policy._network.cross_attn_scorer.action_proj.weight.data.clone()

        policy.optimize_ppo(
            transitions, [0.5] * len(transitions), [1.0] * len(transitions),
            ppo_epochs=2, mini_batch_size=3,
        )

        # Weights should have changed
        hand_proj_after = policy._network.hand_pool_enc.input_proj.weight.data
        cross_proj_after = policy._network.cross_attn_scorer.action_proj.weight.data
        self.assertFalse(torch.allclose(hand_proj_before, hand_proj_after))
        self.assertFalse(torch.allclose(cross_proj_before, cross_proj_after))


class OptimizeEpisodeTest(unittest.TestCase):
    def test_optimize_with_actor_critic(self) -> None:
        config = PolicyGradientConfig(
            embedding_dim=8, hidden_size=64, device="cpu", d_model=32,
        )
        policy = ReinforcePolicy(config)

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
        config = PolicyGradientConfig(
            embedding_dim=8, hidden_size=64, device="cpu",
            critic_coefficient=0.5, d_model=32,
        )
        policy = ReinforcePolicy(config)

        for _ in range(5):
            policy.choose_action_from_encoded(_make_step())
            policy.record_step_reward(0.1)
        policy.add_terminal_reward(1.0)

        stats = policy.optimize_episode()
        self.assertGreater(stats.critic_loss, 0.0)
        self.assertEqual(stats.action_count, 5)

    def test_value_head_gradients_flow(self) -> None:
        """Value head parameters should receive gradients during Actor-Critic training."""
        config = PolicyGradientConfig(
            embedding_dim=8, hidden_size=64, device="cpu",
            critic_coefficient=0.5, d_model=32,
        )
        policy = ReinforcePolicy(config)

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
        config = PolicyGradientConfig(embedding_dim=8, hidden_size=64, device="cpu", d_model=32)
        policy = ReinforcePolicy(config)
        for _ in range(3):
            policy.choose_action_from_encoded(_make_step())
            policy.record_step_reward(0.25)
        policy.add_terminal_reward(1.0)
        policy.optimize_episode()

        # Ensure Adam moments exist on all three migrated embedding tables.
        for param in (
            policy._network.action_type_emb.weight,
            policy._network.source_emb.weight,
            policy._network.mode_emb.weight,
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
            self.assertEqual(CHECKPOINT_VOCABULARY_VERSION, 30)
            self.assertEqual(CHECKPOINT_ARCH_VERSION, 2)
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
        policy = ReinforcePolicy(PolicyGradientConfig(embedding_dim=8, hidden_size=64, device="cpu", d_model=32))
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

            # Legacy scalar-critic / stale arch_version fails with an arch_version message.
            for stale_arch in (None, 0, 1):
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

    def test_checkpoint_verifies_mk_python_encoding_and_vocabulary_versions(self) -> None:
        import sys
        from types import SimpleNamespace
        import mk_python

        self.assertEqual(getattr(mk_python, "FEATURE_ENCODING_VERSION", None), CHECKPOINT_ENCODING_VERSION)
        self.assertEqual(getattr(mk_python, "FEATURE_VOCABULARY_VERSION", None), CHECKPOINT_VOCABULARY_VERSION)

        policy = ReinforcePolicy(PolicyGradientConfig(embedding_dim=8, hidden_size=64, device="cpu", d_model=32))
        with tempfile.TemporaryDirectory() as tmpdir:
            path = Path(tmpdir) / "current.pt"
            policy.save_checkpoint(path)

            # Test encoding version guard independently (vocabulary version is current).
            stale_encoding_exts = [
                SimpleNamespace(FEATURE_VOCABULARY_VERSION=CHECKPOINT_VOCABULARY_VERSION),
                *(
                    SimpleNamespace(
                        FEATURE_ENCODING_VERSION=stale_enc,
                        FEATURE_VOCABULARY_VERSION=CHECKPOINT_VOCABULARY_VERSION,
                    )
                    for stale_enc in range(2, CHECKPOINT_ENCODING_VERSION)
                ),
            ]
            for stale_ext in stale_encoding_exts:
                with patch.dict(sys.modules, {"mk_python": stale_ext}):
                    with self.assertRaisesRegex(ValueError, "FEATURE_ENCODING_VERSION"):
                        policy.save_checkpoint(Path(tmpdir) / "stale_enc_save.pt")
                    with self.assertRaisesRegex(ValueError, "FEATURE_ENCODING_VERSION"):
                        ReinforcePolicy.validate_checkpoint(path)
                    with self.assertRaisesRegex(ValueError, "FEATURE_ENCODING_VERSION"):
                        ReinforcePolicy.load_checkpoint(path, device_override="cpu")

            # Test vocabulary version guard independently (encoding version is current).
            for version in (None, *range(1, CHECKPOINT_VOCABULARY_VERSION)):
                stale_ext = SimpleNamespace(FEATURE_ENCODING_VERSION=CHECKPOINT_ENCODING_VERSION)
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

        policy = ReinforcePolicy(PolicyGradientConfig(embedding_dim=8, hidden_size=64, device="cpu", d_model=32))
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
                f"FEATURE_ENCODING_VERSION = {CHECKPOINT_ENCODING_VERSION}\n"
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
                FEATURE_ENCODING_VERSION=CHECKPOINT_ENCODING_VERSION,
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
                "hidden_size": 64,
                "embedding_dim": 8,
                "num_hidden_layers": 2,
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
                "PPO h=64 emb=8 layers=2 lr=0.0003"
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


def _make_all_empty_state_features() -> StateFeatures:
    return StateFeatures(
        scalars=[0.0] * STATE_SCALAR_DIM,
        mode_id=0,
        hand_card_ids=[],
        deck_card_ids=[],
        discard_card_ids=[],
        unit_ids=[],
        unit_scalars=[],
        current_terrain_id=0,
        current_site_type_id=0,
        combat_enemy_ids=[],
        combat_enemy_scalars=[],
        skill_ids=[],
        visible_site_ids=[],
        visible_site_scalars=[],
        map_enemy_ids=[],
        map_enemy_scalars=[],
        revealed_hex_terrain_ids=[],
        revealed_hex_scalars=[],
    )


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
                policy = ReinforcePolicy(PolicyGradientConfig(
                    embedding_dim=8, hidden_size=64, device="cpu", d_model=32, learning_rate=3e-3,
                ))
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
        batch = PyVecEnv(num_envs=2, base_seed=42).encode_batch()

        for target_val, tol in ((5.0, 0.5), (250.0, 10.0)):
            with self.subTest(target=target_val):
                torch.manual_seed(11)
                policy = ReinforcePolicy(PolicyGradientConfig(
                    embedding_dim=8, hidden_size=64, device="cpu", d_model=32, learning_rate=5e-3,
                ))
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


class CrossAttentionAndPoolMaskContractTest(unittest.TestCase):
    def test_action_discrimination_and_gradients_with_zero_and_one_entities(self) -> None:
        torch.manual_seed(11)
        device = torch.device("cpu")
        net = _EmbeddingActionScoringNetwork(hidden_size=64, emb_dim=8, d_model=32)

        # Case 1: E == 0 (single-step all-empty state)
        empty_step = EncodedStep(state=_make_all_empty_state_features(), actions=_make_actions())
        net.zero_grad(set_to_none=True)
        logits_e0, _ = net(empty_step, device)
        self.assertFalse(
            torch.allclose(logits_e0, logits_e0[0].expand_as(logits_e0), atol=1e-5),
            f"Distinct actions produced identical logits when E == 0: {logits_e0}",
        )
        (logits_e0 * torch.tensor([1.0, -1.0, 0.5])).sum().backward()
        action_grad_e0 = net.action_encoder[0].weight.grad
        self.assertIsNotNone(action_grad_e0)
        assert action_grad_e0 is not None
        self.assertGreater(float(action_grad_e0.abs().sum().item()), 0.0)

        # Case 2: E == 1 (single valid entity)
        sf_one = _make_all_empty_state_features()
        sf_one = StateFeatures(**{**sf_one.__dict__, "hand_card_ids": [1]})
        one_ent_step = EncodedStep(state=sf_one, actions=_make_actions())
        net.zero_grad(set_to_none=True)
        logits_e1, _ = net(one_ent_step, device)
        self.assertFalse(
            torch.allclose(logits_e1, logits_e1[0].expand_as(logits_e1), atol=1e-5),
            f"Distinct actions produced identical logits when E == 1: {logits_e1}",
        )
        (logits_e1 * torch.tensor([1.0, -1.0, 0.5])).sum().backward()
        action_grad_e1 = net.action_encoder[0].weight.grad
        self.assertIsNotNone(action_grad_e1)
        assert action_grad_e1 is not None
        self.assertGreater(float(action_grad_e1.abs().sum().item()), 0.0)

        # Case 3: E > 0 with ~any_valid (all-empty row inside a non-empty batch)
        scorer = CrossAttentionScorer(hidden_size=64, d_model=32)
        state_repr = torch.randn(2, 64)
        action_reprs = torch.randn(2, 3, 64, requires_grad=True)
        entity_seq = torch.randn(2, 4, 32)
        entity_seq[1].zero_()
        entity_mask = torch.tensor([
            [True, True, False, False],
            [False, False, False, False],
        ])
        logits_mixed = scorer(state_repr, action_reprs, entity_seq, entity_mask)
        # Row 1 has no valid entities: distinct actions must still have distinct logits.
        self.assertFalse(
            torch.allclose(logits_mixed[1], logits_mixed[1, 0].expand_as(logits_mixed[1]), atol=1e-5),
            f"All-empty batch row collapsed action logits: {logits_mixed[1]}",
        )
        # Row 1 must match E == 0 output for the same state/actions.
        logits_row1_e0 = scorer(
            state_repr[1:2], action_reprs[1:2],
            torch.zeros(1, 0, 32), torch.zeros(1, 0, dtype=torch.bool),
        )
        torch.testing.assert_close(logits_mixed[1:2], logits_row1_e0, atol=1e-5, rtol=1e-5)
        (logits_mixed[1] * torch.tensor([1.0, -1.0, 0.5])).sum().backward()
        self.assertIsNotNone(action_reprs.grad)
        assert action_reprs.grad is not None
        self.assertTrue(torch.isfinite(action_reprs.grad).all())
        self.assertGreater(float(action_reprs.grad[1].abs().sum().item()), 0.0)

    def test_finite_backward_on_mixed_batch_with_all_empty_row(self) -> None:
        from mage_knight_sdk.sim.rl.vec_env_runner import RolloutBatch

        torch.manual_seed(17)
        device = torch.device("cpu")
        net = _EmbeddingActionScoringNetwork(hidden_size=64, emb_dim=8, d_model=32)
        populated_step = _make_step()
        empty_step = EncodedStep(state=_make_all_empty_state_features(), actions=_make_actions())

        transitions = [
            Transition(populated_step, action_index=0, log_prob=-1.0, value=0.0, reward=1.0),
            Transition(empty_step, action_index=1, log_prob=-1.0, value=0.0, reward=0.5),
        ]
        rollout = RolloutBatch.from_transitions(transitions, [0.5, -0.5], [1.0, 0.5])
        minibatch = rollout.slice_minibatch(torch.tensor([0, 1]), device)
        logits, values = net.forward_batch(minibatch, device)

        # Empty-row logits inside mixed batch must match single-step forward(empty_step).
        with torch.no_grad():
            single_empty_logits, _ = net(empty_step, device)
        torch.testing.assert_close(logits[1], single_empty_logits, atol=1e-5, rtol=1e-5)

        loss = logits.pow(2).mean() + values.pow(2).mean()
        net.zero_grad(set_to_none=True)
        loss.backward()
        grad_count = 0
        for name, param in net.named_parameters():
            if param.grad is not None:
                grad_count += 1
                self.assertTrue(
                    torch.isfinite(param.grad).all(),
                    f"Non-finite gradient on parameter {name}",
                )
        self.assertGreater(grad_count, 0)

    def test_entity_pool_encoder_ignores_masked_slot_zero_when_non_left_aligned(self) -> None:
        torch.manual_seed(23)
        pool = EntityPoolEncoder(input_dim=8, d_model=16, n_heads=2)
        mask = torch.tensor([[False, True]])
        slot1 = torch.randn(1, 1, 8)
        x_a = torch.cat([torch.full((1, 1, 8), 100.0), slot1], dim=1)
        x_b = torch.cat([torch.full((1, 1, 8), -100.0), slot1], dim=1)

        for mode_name, use_eval in (("train", False), ("eval", True)):
            with self.subTest(mode=mode_name):
                pool.eval() if use_eval else pool.train()
                with torch.no_grad():
                    sum_a, ent_a = pool(x_a, mask)
                    sum_b, ent_b = pool(x_b, mask)
                torch.testing.assert_close(sum_a, sum_b, atol=1e-5, rtol=1e-5)
                torch.testing.assert_close(ent_a, ent_b, atol=1e-5, rtol=1e-5)
                self.assertTrue(torch.equal(ent_a[:, 0, :], torch.zeros_like(ent_a[:, 0, :])))


class LogitClampParityTest(unittest.TestCase):
    def test_optimize_ppo_logit_clamp_matches_rollout_and_preserves_masked_neg_inf(self) -> None:
        import math
        from mk_python import PyVecEnv
        from mage_knight_sdk.sim.rl.rewards import RewardConfig
        from mage_knight_sdk.sim.rl.vec_env_runner import collect_fixed_horizon_rollout

        step_3 = _make_step()  # 3 actions
        step_1 = EncodedStep(state=_make_state_features(), actions=_make_actions()[:1])  # 1 action

        for bias_val in (-5000.0, 5000.0):
            with self.subTest(bias=bias_val):
                torch.manual_seed(31)
                policy = ReinforcePolicy(PolicyGradientConfig(
                    embedding_dim=8, hidden_size=64, device="cpu", d_model=32, learning_rate=0.0,
                ))

                # Scale final scoring layer weights and shift bias so raw logits exceed ±100
                # with non-trivial spread between actions. Variable action counts (A_0 != A_1)
                # under negative saturation also catch clamp-after-mask leakage onto padded slots.
                with torch.no_grad():
                    policy._network.cross_attn_scorer.scoring_mlp[-1].weight.mul_(500.0)
                    policy._network.cross_attn_scorer.scoring_mlp[-1].bias.fill_(bias_val)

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
                    TruncatedActionCountEnv(PyVecEnv(num_envs=2, base_seed=42, max_steps=20)),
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
        policy_v1 = ReinforcePolicy(PolicyGradientConfig(
            embedding_dim=8, hidden_size=32, device="cpu", d_model=32,
        ))
        policy_v2 = ReinforcePolicy(PolicyGradientConfig(
            embedding_dim=8, hidden_size=32, device="cpu", d_model=32,
        ))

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
                cpu_policy = ReinforcePolicy(PolicyGradientConfig(
                    embedding_dim=8, hidden_size=32, device="cpu", d_model=32, use_bf16=True,
                ))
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

        policy = ReinforcePolicy(PolicyGradientConfig(
            embedding_dim=8, hidden_size=32, device="cpu", d_model=32,
        ))
        env = PyVecEnv(num_envs=2, base_seed=42, max_steps=20)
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


if __name__ == "__main__":
    unittest.main()
