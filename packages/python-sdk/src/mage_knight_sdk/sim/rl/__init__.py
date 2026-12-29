"""Reinforcement-learning utilities for Mage Knight simulation training."""

from .entity_transformer import DistributionalValueHead, encoded_step_to_batch_dict
from .features import ActionFeatures, EncodedStep, EncodedStepV2, StateFeatures
from .mcts import BatchedMCTS, MCTSConfig, MCTSNode, MCTSSearchReport, MCTSTree
from .native_rl_runner import (
    EpisodeTrainingStats,
    NativeRunResult,
    run_native_rl_game,
    run_native_rl_game_ppo,
)
from .policy_gradient import (
    CHECKPOINT_ARCH_VERSION,
    OptimizationStats,
    PolicyGradientConfig,
    ReinforcePolicy,
    StepInfo,
    Transition,
    compute_gae,
)
from .rewards import (
    EpisodeRewardAccumulator,
    RewardBreakdown,
    RewardConfig,
    StepRewardSignals,
    UNSUPPORTED_NATIVE_REWARD_FIELDS,
    validate_reward_config_for_native,
)
from .vocabularies import (
    ACTION_TYPE_VOCAB,
    CARD_VOCAB,
    ENEMY_VOCAB,
    MODE_VOCAB,
    SITE_VOCAB,
    SKILL_VOCAB,
    SOURCE_VOCAB,
    TERRAIN_VOCAB,
    UNIT_VOCAB,
    Vocabulary,
)

__all__ = [
    "ActionFeatures",
    "ACTION_TYPE_VOCAB",
    "BatchedMCTS",
    "CARD_VOCAB",
    "CHECKPOINT_ARCH_VERSION",
    "DistributionalValueHead",
    "ENEMY_VOCAB",
    "EncodedStep",
    "EncodedStepV2",
    "EpisodeRewardAccumulator",
    "EpisodeTrainingStats",
    "MODE_VOCAB",
    "MCTSConfig",
    "MCTSNode",
    "MCTSSearchReport",
    "MCTSTree",
    "NativeRunResult",
    "OptimizationStats",
    "PolicyGradientConfig",
    "ReinforcePolicy",
    "RewardBreakdown",
    "RewardConfig",
    "SITE_VOCAB",
    "SKILL_VOCAB",
    "SOURCE_VOCAB",
    "StateFeatures",
    "StepRewardSignals",
    "TERRAIN_VOCAB",
    "StepInfo",
    "Transition",
    "UNSUPPORTED_NATIVE_REWARD_FIELDS",
    "UNIT_VOCAB",
    "Vocabulary",
    "compute_gae",
    "encoded_step_to_batch_dict",
    "run_native_rl_game",
    "run_native_rl_game_ppo",
    "validate_reward_config_for_native",
]
