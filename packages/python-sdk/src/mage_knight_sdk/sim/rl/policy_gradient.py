from __future__ import annotations

from collections.abc import Iterator, Sequence
import contextlib
from dataclasses import asdict, dataclass, is_dataclass
import math
import os
from pathlib import Path
import random
import tempfile
from typing import TYPE_CHECKING, Any
import warnings

import numpy as np
import torch
from torch import nn
from .entity_transformer import (
    HERO_VOCAB_SIZE,
    EntityTransformerNetwork,
    _to_long_tensor,
)
from .features import NUM_ENTITY_TYPES_V2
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

if TYPE_CHECKING:
    from .vec_env_runner import RolloutBatch


# v14 vocabulary / v4 encoding:
# - vocabulary v4 (#1253): removed legacy unused action-type, source, and mode rows;
#   intentional checkpoint compatibility boundary (pre-v4 checkpoints are rejected).
# - vocabulary v5 (#526): added Shades of Tezla faction token action types and sources;
#   intentional checkpoint compatibility boundary (pre-v5 checkpoints are rejected).
# - vocabulary v6 (#489): added Volkare attack decisions, sources and pending mode.
# - vocabulary v7 (#1474): added Krang Master of Chaos free start-of-turn rotation.
# - vocabulary v8 (#1473): added Krang skill flip-back action and sources.
# - vocabulary v10 (#1027): added multi-hex rampaging challenge actions, mode, and sources.
# - vocabulary v11 (#532): added Maze & Labyrinth path commitment and abandon actions & sources.
# - vocabulary v12 (#515): added Pursuit enemy ability actions, mode, and sources.
# - vocabulary v13 (#502): added Control Over the Offers solo variant action, mode, and source.
# - vocabulary v14 (#529): added both Shades of Tezla faction leader enemy IDs.
# - vocabulary v17 (#452, #453): added PvP initiation & Defender Attendance actions, mode, and sources.
# - vocabulary v18 (#457): added PvP Melee artifact stealing & forced retreat actions and sources.
# - vocabulary v19 (#546): added Shades of Tezla Starting at a Higher Level draft action, mode, and sources.
# - vocabulary v20 (#491): added Volkare Cooperative Combat (Assault & Defense) actions, mode, and sources.
# - vocabulary v21 (#499): added Volkare's Camp variant actions and sources (AddRegularUnitToOffer, PursueStragglers).
# - vocabulary v22 (#503): added Lost Legion Magical Seals RemoveMagicalSeal action and sources.
# - vocabulary v23 (#505): added Lost Legion Ghostly Attacks ResolveGhostlyAttack action, mode, and sources.
# - vocabulary v24 (#504): added Lost Legion Envy & Pity ResolvePityWound action, mode, and sources.
# - vocabulary v25 (#538): added Shades of Tezla Realm of the Dead SealGraveyard action and source.
# - encoding v2 (#1211): stripped token suffix for revealed map enemies
# - encoding v3 (#1233): exhaustive choice enrichment via shared choice descriptors
# - encoding v4 (#1315): Magic Talent offer-spell Basic/Powered flags and discard choice
# - vocabulary v25 (#538): added Shades of Tezla Realm of the Dead SealGraveyard action and source.
# - vocabulary v26 (#542): added Shades of Tezla The Hidden Valley FreeExplore mode, SkipFreeExplore action and source.
# - vocabulary v27 (#488): added Interactive Combat variant SelectInteractiveCombatColor action, mode, and source.
# - vocabulary v28 (#475): added Auctioning the Heroes PickAuctionHero, BidHeroAuction, PassHeroAuction, mode, and sources.
# - vocabulary v29 (#493): added Drafting at the Start InitialAaDraft & DraftedAaDeckInsert actions, modes, and sources.
# - vocabulary v30 (#492): added Action Upgrades deck-building variant action, mode, and sources.
# - vocabulary v31 (#1845): added dedicated pooled healing action types and sources.
# - encoding v5 (#1671): combat_resolution parity in state/action encoders, rampager deduplication,
#   Fame / 100.0 scaling, and distinct encodings for supported payloads (identical unit copies remain indistinguishable).
# - arch_version 2 (#1704): replaced scalar MSE critic + ValueNormalizer with DistributionalValueHead.
# - encoding v6 / arch_version 3 (#1673, #1674): Encoder v2 pre-unified flat entity sequence +
#   EntityTransformerNetwork + PointerActionHead (clean-cut v1 retirement).
# - encoding v7 (#1771): unpack CardEffect::Compound in shared choice action scalar enrichment
#   while preserving the first non-zero SLOT_AMOUNT.
CHECKPOINT_VOCABULARY_VERSION = 31
CHECKPOINT_ENCODING_VERSION = 7
CHECKPOINT_ARCH_VERSION = 3
_LOGIT_CLAMP = 50.0
MAX_ENTROPY_FLOOR_BOOST_RATIO = 10.0


def _compute_effective_entropy_coef_tensor(
    base_coef: float,
    entropy: torch.Tensor,
    entropy_floor: float,
    max_boost_ratio: float = MAX_ENTROPY_FLOOR_BOOST_RATIO,
) -> torch.Tensor:
    """Boost entropy_coef when policy entropy dips below *entropy_floor* (zero CUDA syncs)."""
    base = torch.full_like(entropy, base_coef)
    if entropy_floor <= 0.0:
        return base
    boost = (entropy_floor / entropy.clamp(min=1e-6)).clamp(max=max_boost_ratio)
    return torch.where(entropy < entropy_floor, base * boost, base)


def _compute_effective_entropy_coef(
    base_coef: float,
    entropy: float,
    entropy_floor: float,
    max_boost_ratio: float = MAX_ENTROPY_FLOOR_BOOST_RATIO,
) -> float:
    """Scalar wrapper over ``_compute_effective_entropy_coef_tensor``."""
    return float(
        _compute_effective_entropy_coef_tensor(
            base_coef,
            torch.tensor(entropy, dtype=torch.float64),
            entropy_floor,
            max_boost_ratio,
        ).item()
    )

_EXPECTED_EMBEDDING_VOCABS: tuple[tuple[str, Vocabulary], ...] = (
    ("card_emb.weight", CARD_VOCAB),
    ("unit_emb.weight", UNIT_VOCAB),
    ("enemy_emb.weight", ENEMY_VOCAB),
    ("action_type_emb.weight", ACTION_TYPE_VOCAB),
    ("source_emb.weight", SOURCE_VOCAB),
    ("mode_emb.weight", MODE_VOCAB),
    ("terrain_emb.weight", TERRAIN_VOCAB),
    ("site_emb.weight", SITE_VOCAB),
    ("skill_emb.weight", SKILL_VOCAB),
)


def verify_mk_python_versions() -> None:
    """Verify the installed mk_python extension matches expected encoding and vocabulary versions."""
    try:
        import mk_python
    except ImportError:
        return
    ext_encoding = getattr(mk_python, "FEATURE_ENCODING_VERSION_V2", None)
    if ext_encoding != CHECKPOINT_ENCODING_VERSION:
        raise ValueError(
            f"Installed mk_python FEATURE_ENCODING_VERSION_V2 ({ext_encoding!r}) does not match "
            f"expected CHECKPOINT_ENCODING_VERSION ({CHECKPOINT_ENCODING_VERSION}); "
            "rebuild mk_python"
        )
    ext_vocab = getattr(mk_python, "FEATURE_VOCABULARY_VERSION", None)
    if ext_vocab != CHECKPOINT_VOCABULARY_VERSION:
        raise ValueError(
            f"Installed mk_python FEATURE_VOCABULARY_VERSION ({ext_vocab!r}) does not match "
            f"expected CHECKPOINT_VOCABULARY_VERSION ({CHECKPOINT_VOCABULARY_VERSION}); "
            "rebuild mk_python"
        )


def _load_and_validate_checkpoint_payload(
    path: str | Path,
) -> tuple[dict[str, Any], PolicyGradientConfig]:
    """Load and validate checkpoint version metadata, config, and embedding table shapes."""
    verify_mk_python_versions()
    checkpoint_path = Path(path)
    payload = torch.load(checkpoint_path, map_location="cpu", weights_only=True)
    if not isinstance(payload, dict):
        raise ValueError(f"Invalid checkpoint {checkpoint_path}: expected a mapping payload")

    vocabulary_version = payload.get("vocabulary_version")
    if vocabulary_version != CHECKPOINT_VOCABULARY_VERSION:
        raise ValueError(
            f"Incompatible checkpoint {checkpoint_path}: "
            f"vocabulary_version={vocabulary_version!r}, expected {CHECKPOINT_VOCABULARY_VERSION} "
            "(checkpoints from earlier vocabulary versions cannot be resumed or evaluated — "
            "start a new training run)"
        )

    encoding_version = payload.get("encoding_version")
    if encoding_version != CHECKPOINT_ENCODING_VERSION:
        raise ValueError(
            f"Incompatible checkpoint {checkpoint_path}: "
            f"encoding_version={encoding_version!r}, expected {CHECKPOINT_ENCODING_VERSION} "
            "(incompatible feature encoding semantics across checkpoint versions)"
        )

    arch_version = payload.get("arch_version")
    if arch_version != CHECKPOINT_ARCH_VERSION:
        raise ValueError(
            f"Incompatible checkpoint {checkpoint_path}: "
            f"arch_version={arch_version!r}, expected {CHECKPOINT_ARCH_VERSION} "
            "(legacy scalar-critic checkpoints cannot be resumed or evaluated — "
            "start a new training run)"
        )

    config_dict = payload.get("config")
    if not isinstance(config_dict, dict):
        raise ValueError(f"Invalid checkpoint {checkpoint_path}: missing or invalid 'config'")
    config = PolicyGradientConfig(
        **{k: v for k, v in config_dict.items() if k in PolicyGradientConfig.__dataclass_fields__}
    )

    model = payload.get("model_state_dict")
    if not isinstance(model, dict):
        raise ValueError(f"Invalid checkpoint {checkpoint_path}: missing or invalid 'model_state_dict'")
    for param_name, vocab in _EXPECTED_EMBEDDING_VOCABS:
        tensor = model.get(param_name)
        expected_shape = (vocab.size, config.embedding_dim)
        if not isinstance(tensor, torch.Tensor) or tuple(tensor.shape) != expected_shape:
            actual = tuple(tensor.shape) if isinstance(tensor, torch.Tensor) else type(tensor).__name__
            raise ValueError(
                f"Incompatible checkpoint {checkpoint_path}: {param_name} has shape {actual}, "
                f"expected {expected_shape} for {vocab.name!r} vocabulary "
                f"(v{CHECKPOINT_VOCABULARY_VERSION})"
            )

    for param_name, expected_shape in (
        ("hero_emb.weight", (HERO_VOCAB_SIZE, config.embedding_dim)),
        ("entity_type_emb.weight", (NUM_ENTITY_TYPES_V2, config.d_model)),
        ("value_head.proj.weight", (config.num_value_bins, config.d_model)),
    ):
        tensor = model.get(param_name)
        if not isinstance(tensor, torch.Tensor) or tuple(tensor.shape) != expected_shape:
            actual = tuple(tensor.shape) if isinstance(tensor, torch.Tensor) else type(tensor).__name__
            raise ValueError(
                f"Incompatible checkpoint {checkpoint_path}: {param_name} has shape {actual}, "
                f"expected {expected_shape}"
            )

    return payload, config


def _is_int_ge(value: Any, minimum: int) -> bool:
    return not isinstance(value, bool) and isinstance(value, int) and value >= minimum


@dataclass(frozen=True)
class PolicyGradientConfig:
    gamma: float = 0.99
    gamma_intra: float = 1.0
    learning_rate: float = 3e-4
    entropy_coefficient: float = 0.03
    critic_coefficient: float = 0.5
    normalize_returns: bool = True
    device: str = "auto"
    embedding_dim: int = 32
    d_model: int = 192
    n_heads: int = 6
    n_layers: int = 3
    ffn_mult: int = 4
    use_bf16: bool = False
    use_compile: bool = False
    num_value_bins: int = 65
    value_symlog_max: float = 6.5

    def __post_init__(self) -> None:
        if not (0.0 < self.gamma <= 1.0):
            raise ValueError(f"gamma must be in (0, 1], got {self.gamma}")
        if not (0.0 < self.gamma_intra <= 1.0):
            raise ValueError(f"gamma_intra must be in (0, 1], got {self.gamma_intra}")
        if not _is_int_ge(self.embedding_dim, 1):
            raise ValueError(f"embedding_dim must be an integer >= 1, got {self.embedding_dim!r}")
        if not _is_int_ge(self.d_model, 1):
            raise ValueError(f"d_model must be an integer > 0, got {self.d_model!r}")
        if not _is_int_ge(self.n_heads, 1):
            raise ValueError(f"n_heads must be an integer >= 1, got {self.n_heads!r}")
        if self.d_model % self.n_heads != 0:
            raise ValueError(
                f"d_model ({self.d_model}) must be divisible by n_heads ({self.n_heads})"
            )
        if not _is_int_ge(self.n_layers, 1):
            raise ValueError(f"n_layers must be an integer >= 1, got {self.n_layers!r}")
        if not _is_int_ge(self.ffn_mult, 1):
            raise ValueError(f"ffn_mult must be an integer >= 1, got {self.ffn_mult!r}")
        if (
            not _is_int_ge(self.num_value_bins, 3)
            or self.num_value_bins % 2 == 0
        ):
            raise ValueError(
                f"num_value_bins must be an odd integer >= 3, got {self.num_value_bins!r}"
            )
        if self.value_symlog_max <= 0.0:
            raise ValueError(f"value_symlog_max must be > 0, got {self.value_symlog_max}")


@dataclass(frozen=True)
class OptimizationStats:
    loss: float
    total_reward: float
    mean_reward: float
    entropy: float
    action_count: int
    critic_loss: float = 0.0
    epochs_used: int = 0
    approx_kl: float = 0.0
    effective_entropy_coef: float = 0.0
    clip_fraction: float = 0.0
    learning_rate: float = 0.0


@dataclass(frozen=True)
class StepInfo:
    """Info from the last choose_action call, used by PPO trainer."""

    encoded_step: Any
    action_index: int
    log_prob: float
    value: float


@dataclass(frozen=True)
class Transition:
    """Single decision step stored for PPO optimization."""

    encoded_step: Any
    action_index: int
    log_prob: float
    value: float
    reward: float
    bootstrap_value: float | None = None


def _cuda_device_context(device: torch.device) -> contextlib.AbstractContextManager[Any]:
    if device.type == "cuda" and device.index is not None:
        return torch.cuda.device(device)
    return contextlib.nullcontext()


def compute_gae_arrays(
    rewards: np.ndarray,
    values: np.ndarray,
    dones: np.ndarray,
    truncated: np.ndarray,
    panicked: np.ndarray,
    bootstrap_values: np.ndarray,
    final_values: np.ndarray,
    valid_mask: np.ndarray,
    gamma: float,
    gae_lambda: float,
    is_turn_boundary: np.ndarray | None = None,
    gamma_intra: float | None = None,
) -> tuple[np.ndarray, np.ndarray]:
    """Single vectorized GAE core shared by ``compute_gae`` and ``compute_gae_matrix``."""
    if gamma_intra is not None and not (0.0 < gamma_intra <= 1.0):
        raise ValueError(f"gamma_intra must be in (0, 1], got {gamma_intra}")

    rew = np.asarray(rewards, dtype=np.float64)
    vals = np.asarray(values, dtype=np.float64)
    bootstraps = np.asarray(bootstrap_values, dtype=np.float64)
    final_vals = np.asarray(final_values, dtype=np.float64)

    t_steps, n_envs = rew.shape
    use_turn_gamma = is_turn_boundary is not None and gamma_intra is not None
    if use_turn_gamma:
        turn_boundaries = np.asarray(is_turn_boundary, dtype=np.bool_)
        if turn_boundaries.shape != rew.shape:
            raise ValueError(
                f"is_turn_boundary shape {turn_boundaries.shape} must match rewards shape {rew.shape}"
            )
        step_gamma_arr = np.where(turn_boundaries, float(gamma), float(gamma_intra))

    advantages = np.zeros((t_steps, n_envs), dtype=np.float64)
    gae = np.zeros(n_envs, dtype=np.float64)

    for t in range(t_steps - 1, -1, -1):
        done_t = dones[t]
        trunc_t = truncated[t]
        panic_t = panicked[t]
        done_or_panic = done_t | panic_t

        ongoing_next = final_vals if t == t_steps - 1 else vals[t + 1]
        is_trunc_bootstrap = done_t & trunc_t & ~panic_t
        next_value = np.where(
            ~done_or_panic,
            ongoing_next,
            np.where(is_trunc_bootstrap, bootstraps[t], 0.0),
        )
        next_nonterminal = (~done_or_panic).astype(np.float64)

        step_gamma = step_gamma_arr[t] if use_turn_gamma else float(gamma)
        delta = rew[t] + step_gamma * next_value - vals[t]
        gae = delta + step_gamma * gae_lambda * next_nonterminal * gae
        advantages[t] = gae

    returns = advantages + vals
    advantages = np.where(valid_mask, advantages, 0.0)
    returns = np.where(valid_mask, returns, 0.0)
    return advantages, returns


class ReinforcePolicy:
    """Candidate-ranking policy optimized with episodic REINFORCE or PPO."""

    def __init__(self, config: PolicyGradientConfig | None = None) -> None:
        self.config = config or PolicyGradientConfig()
        self._device = _resolve_device(self.config.device)
        if self.config.use_bf16 and self._device.type == "cuda":
            with _cuda_device_context(self._device):
                if not torch.cuda.is_bf16_supported():
                    raise RuntimeError(
                        "bf16 mixed precision (--bf16) requested, but this CUDA device "
                        "does not support bfloat16"
                    )
        self._use_bf16 = bool(self.config.use_bf16 and self._device.type == "cuda")
        self._use_compile = bool(self.config.use_compile and self._device.type == "cuda")

        self._network = EntityTransformerNetwork(
            emb_dim=self.config.embedding_dim,
            d_model=self.config.d_model,
            n_heads=self.config.n_heads,
            n_layers=self.config.n_layers,
            ffn_mult=self.config.ffn_mult,
            num_value_bins=self.config.num_value_bins,
            value_symlog_max=self.config.value_symlog_max,
        ).to(self._device)
        if self._use_compile:
            self._network.enable_compile()
        adam_kwargs: dict[str, Any] = {"lr": self.config.learning_rate}
        if self._device.type == "cuda":
            adam_kwargs["fused"] = True
        self._optimizer = torch.optim.Adam(self._network.parameters(), **adam_kwargs)

        self._episode_log_probs: list[torch.Tensor] = []
        self._episode_entropies: list[torch.Tensor] = []
        self._episode_rewards: list[float] = []
        self._episode_values: list[torch.Tensor] = []
        self._episode_value_logits: list[torch.Tensor] = []
        self._next_reward_index = 0
        self.last_step_info: StepInfo | None = None

    @contextlib.contextmanager
    def _bf16_autocast(self) -> Iterator[None]:
        with _cuda_device_context(self._device):
            with torch.amp.autocast("cuda", dtype=torch.bfloat16, enabled=self._use_bf16):
                yield

    def choose_action_from_encoded(
        self,
        encoded_step: Any,
        rng: random.Random | None = None,
    ) -> int:
        """Choose an action from a pre-encoded v2 step (native Rust path).

        Returns the action index directly instead of a CandidateAction.
        Used by the native RL runner where encoding happens in Rust.
        """
        del rng
        action_count_attr = getattr(encoded_step, "action_count", None)
        action_count = (
            int(action_count_attr())
            if callable(action_count_attr)
            else int(encoded_step.action_ids.shape[0])
        )
        if action_count == 0:
            return 0

        self._network.train()
        logits, value_logits = self._network.forward_raw(encoded_step, self._device)
        value = self._network.value_head.expected_value(value_logits)

        # Clamp finite logits to prevent NaN from exploding gradients
        logits = logits.clamp(min=-_LOGIT_CLAMP, max=_LOGIT_CLAMP)
        log_probs = torch.log_softmax(logits, dim=0)
        selected_index = int(torch.multinomial(log_probs.exp(), 1).item())

        self._episode_log_probs.append(log_probs[selected_index])
        probs = log_probs.exp()
        self._episode_entropies.append(-(probs * log_probs).sum())
        self._episode_rewards.append(0.0)
        self._episode_values.append(value)
        self._episode_value_logits.append(value_logits)

        self.last_step_info = StepInfo(
            encoded_step=encoded_step,
            action_index=selected_index,
            log_prob=float(log_probs[selected_index].detach().cpu().item()),
            value=float(value.detach().cpu().item()),
        )

        return selected_index

    @torch.inference_mode()
    def choose_actions_batch(
        self, batch_dict: dict,
    ) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
        """Choose actions for all envs in a VecEnv batch.

        Args:
            batch_dict: dict of numpy arrays from PyVecEnv.encode_batch()

        Returns:
            (actions, log_probs, values) as numpy arrays, all shape (N,).
            actions: int32, log_probs: float32, values: float32.
        """
        self._network.train()
        with self._bf16_autocast():
            logits, values = self._network.forward_batch(batch_dict, self._device)
        logits = logits.float()
        values = values.float()
        # logits: (N, max_M) with -inf at invalid positions
        # Clamp finite logits to prevent NaN from exploding gradients
        finite_mask = logits != float("-inf")
        logits = logits.clamp(min=-_LOGIT_CLAMP, max=_LOGIT_CLAMP).masked_fill(
            ~finite_mask, float("-inf"),
        )
        log_probs_all = torch.log_softmax(logits, dim=-1)  # (N, max_M)
        probs = log_probs_all.exp()
        # Guard against NaN/Inf/<0 without pre-sampling CUDA syncs or CUDA_KERNEL_ASSERT
        # poisoning: substitute safe uniform weights for invalid rows, then check `bad_rows`
        # on CPU alongside the unavoidable per-step D2H transfer.
        bad_rows = (~torch.isfinite(probs) | (probs < 0)).any(dim=-1)
        safe_probs = torch.where(bad_rows.unsqueeze(-1), torch.ones_like(probs), probs)
        selected = torch.multinomial(safe_probs, 1).squeeze(-1)  # (N,)

        n = logits.shape[0]
        arange_n = torch.arange(n, device=self._device)
        selected_log_probs = log_probs_all[arange_n, selected]  # (N,)

        self.last_step_info = None  # batch mode doesn't use per-step info

        bad_rows_np = bad_rows.detach().cpu().numpy()
        selected_np = selected.detach().cpu().numpy().astype(np.int32)
        log_probs_np = selected_log_probs.detach().cpu().numpy().astype(np.float32)
        values_np = values.detach().cpu().numpy().astype(np.float32)

        if bad_rows_np.any():
            for i in np.flatnonzero(bad_rows_np)[:3].tolist():
                print(f"[NaN DEBUG] env={i}")
                print(f"  raw logits:  {logits[i][finite_mask[i]]}")
                print(f"  probs:       {probs[i][finite_mask[i]]}")
                print(f"  values:      {values[i]}")
                n_actions = int(batch_dict["action_counts"][i]) if "action_counts" in batch_dict else "?"
                print(f"  action_counts: {n_actions}")
                if "action_scalars" in batch_dict:
                    raw_scalars = batch_dict["action_scalars"]
                    scalars = None
                    if hasattr(raw_scalars, "shape"):
                        if (
                            len(raw_scalars.shape) == 2
                            and raw_scalars.shape[0] == logits.shape[0] * logits.shape[1]
                        ):
                            scalars = raw_scalars.reshape(logits.shape[0], logits.shape[1], -1)[i]
                        elif len(raw_scalars.shape) == 3:
                            scalars = raw_scalars[i]
                    if scalars is not None:
                        limit = n_actions if isinstance(n_actions, int) else 5
                        for j in range(min(limit, scalars.shape[0])):
                            print(f"  action[{j}] scalars: {scalars[j]}")
            raise RuntimeError(
                "probability tensor contains either `inf`, `nan` or element < 0"
            )

        return selected_np, log_probs_np, values_np

    def evaluate_search_batch(
        self, batch_dict: dict[str, Any],
    ) -> tuple[np.ndarray, np.ndarray]:
        """Return policy priors and values without recording PPO transitions.

        This is the standalone MCTS inference boundary. It performs exactly one
        batched network forward pass, restores the network training mode afterward,
        and safely handles an all-terminal batch whose action counts are all zero.
        """

        action_counts = np.asarray(batch_dict["action_counts"], dtype=np.int64)
        if action_counts.ndim != 1 or action_counts.size == 0:
            raise ValueError("search batch must contain at least one action count")

        was_training = self._network.training
        self._network.eval()
        try:
            with torch.inference_mode():
                with self._bf16_autocast():
                    logits, values = self._network.forward_batch(batch_dict, self._device)
                logits = logits.float()
                values = values.float()
                max_m = logits.shape[1]
                if max_m == 0:
                    priors = torch.zeros_like(logits)
                else:
                    ac_t = torch.as_tensor(action_counts, dtype=torch.long, device=self._device)
                    action_mask = torch.arange(max_m, device=self._device).unsqueeze(0) < ac_t.unsqueeze(1)
                    has_actions = (ac_t > 0).unsqueeze(1)
                    masked_logits = logits.clamp(min=-_LOGIT_CLAMP, max=_LOGIT_CLAMP).masked_fill(
                        ~action_mask, float("-inf"),
                    )
                    # Replace all-masked rows with zeros before softmax to avoid NaN, then zero out.
                    safe_logits = torch.where(has_actions, masked_logits, torch.zeros_like(masked_logits))
                    priors = torch.softmax(safe_logits, dim=-1) * has_actions.to(dtype=logits.dtype)
        finally:
            self._network.train(was_training)

        return (
            priors.cpu().numpy().astype(np.float32),
            values.cpu().numpy().astype(np.float32),
        )

    def evaluate_values_batch(self, batch_dict: dict[str, Any]) -> np.ndarray:
        """Evaluate state values without sampling actions or recording PPO data."""
        was_training = self._network.training
        self._network.eval()
        try:
            with torch.inference_mode():
                with self._bf16_autocast():
                    _, values = self._network.forward_batch(batch_dict, self._device)
                values = values.float()
        finally:
            self._network.train(was_training)
        return values.cpu().numpy().astype(np.float32)

    def evaluate_encoded_value(self, encoded_step: Any) -> float:
        """Evaluate one post-step state for time-limit bootstrapping."""
        was_training = self._network.training
        self._network.eval()
        try:
            with torch.inference_mode():
                _, value = self._network(encoded_step, self._device)
        finally:
            self._network.train(was_training)
        return float(value.detach().cpu().item())

    def record_step_reward(self, reward: float) -> None:
        if self._next_reward_index >= len(self._episode_rewards):
            return
        self._episode_rewards[self._next_reward_index] += reward
        self._next_reward_index += 1

    def add_terminal_reward(self, reward: float) -> None:
        if not self._episode_rewards:
            return
        self._episode_rewards[-1] += reward

    def optimize_episode(self, compute_gradients_only: bool = False) -> OptimizationStats:
        if not self._episode_log_probs:
            self._reset_episode_buffers()
            return OptimizationStats(
                loss=0.0,
                total_reward=0.0,
                mean_reward=0.0,
                entropy=0.0,
                action_count=0,
                learning_rate=self.current_learning_rate(),
            )

        returns = _discounted_returns(self._episode_rewards, gamma=self.config.gamma)
        returns_tensor = torch.tensor(returns, dtype=torch.float32, device=self._device)

        log_probs = torch.stack(self._episode_log_probs)
        entropies = torch.stack(self._episode_entropies)

        # Actor-Critic: use advantages instead of raw returns when value estimates exist
        critic_loss_val = 0.0
        has_values = len(self._episode_values) == len(self._episode_log_probs)
        if has_values:
            if len(self._episode_value_logits) != len(self._episode_log_probs):
                raise RuntimeError(
                    "value logits buffer length "
                    f"({len(self._episode_value_logits)}) must match episode steps "
                    f"({len(self._episode_log_probs)})"
                )
            values = torch.stack(self._episode_values)
            value_logits = torch.stack(self._episode_value_logits)
            critic_loss = self._network.value_head.loss(
                value_logits, returns_tensor.detach(), reduction="mean",
            )
            critic_loss_val = float(critic_loss.detach().cpu().item())
            # Advantages: how much better the actual return was vs predicted
            advantages = (returns_tensor - values.detach())
            if self.config.normalize_returns and advantages.numel() > 1:
                adv_std = advantages.std(unbiased=False)
                if float(adv_std.item()) > 1e-8:
                    advantages = (advantages - advantages.mean()) / adv_std
            policy_loss = -(log_probs * advantages).mean()
        else:
            # Legacy REINFORCE: no value head, use normalized returns directly
            critic_loss = torch.tensor(0.0, device=self._device)
            if self.config.normalize_returns and returns_tensor.numel() > 1:
                returns_mean = returns_tensor.mean()
                returns_std = returns_tensor.std(unbiased=False)
                if float(returns_std.item()) > 1e-8:
                    returns_tensor = (returns_tensor - returns_mean) / returns_std
            policy_loss = -(log_probs * returns_tensor).mean()

        entropy_bonus = entropies.mean()
        loss = (
            policy_loss
            + self.config.critic_coefficient * critic_loss
            - self.config.entropy_coefficient * entropy_bonus
        )

        self._optimizer.zero_grad(set_to_none=True)
        loss.backward()
        if not compute_gradients_only:
            self._optimizer.step()

        stats = OptimizationStats(
            loss=float(loss.detach().cpu().item()),
            total_reward=float(sum(self._episode_rewards)),
            mean_reward=float(sum(self._episode_rewards) / len(self._episode_rewards)),
            entropy=float(entropies.detach().cpu().mean().item()),
            action_count=len(self._episode_rewards),
            critic_loss=critic_loss_val,
            learning_rate=self.current_learning_rate(),
        )
        self._reset_episode_buffers()
        return stats

    def optimize_ppo_batch(
        self,
        rollout_batch: RolloutBatch,
        advantages: np.ndarray | torch.Tensor | None = None,
        returns: np.ndarray | torch.Tensor | None = None,
        clip_epsilon: float = 0.2,
        ppo_epochs: int = 4,
        max_grad_norm: float = 0.5,
        mini_batch_size: int = 256,
        target_kl: float | None = None,
        entropy_floor: float = 0.0,
        max_critic_loss: float = 0.0,
    ) -> OptimizationStats:
        """Run PPO clipped surrogate update directly over a flat CSR ``RolloutBatch``.

        WHY: Unifies PPO mini-batch evaluation onto ``net.forward_batch_raw`` so
        rollout inference and optimization share a single batched encoder path
        with guaranteed numerical parity and zero duplicated collation logic.
        """
        if max_critic_loss > 0:
            warnings.warn(
                "max_critic_loss is deprecated and ignored for distributional critic "
                "cross-entropy loss (softmax CE gradients are already bounded in [-1, 1])",
                DeprecationWarning,
                stacklevel=2,
            )

        adv_src = rollout_batch.advantages if advantages is None else advantages
        ret_src = rollout_batch.returns if returns is None else returns
        if adv_src is None or ret_src is None:
            raise ValueError(
                "optimize_ppo_batch requires advantages and returns either as arguments "
                "or attached to rollout_batch"
            )

        valid_flat = torch.as_tensor(rollout_batch.valid_mask.reshape(-1), dtype=torch.bool)
        valid_indices = torch.nonzero(valid_flat, as_tuple=False).squeeze(-1)
        n = int(valid_indices.numel())
        if n == 0:
            return OptimizationStats(
                loss=0.0, total_reward=0.0, mean_reward=0.0,
                entropy=0.0, action_count=0,
                learning_rate=self.current_learning_rate(),
            )

        def _flat_cpu_f32(src: np.ndarray | torch.Tensor) -> torch.Tensor:
            if isinstance(src, torch.Tensor):
                return src.detach().to(device="cpu", dtype=torch.float32).reshape(-1)
            return torch.as_tensor(np.asarray(src, dtype=np.float32)).reshape(-1)

        adv_all = _flat_cpu_f32(adv_src)
        ret_all = _flat_cpu_f32(ret_src)
        if adv_all.numel() != rollout_batch.batch_size or ret_all.numel() != rollout_batch.batch_size:
            raise ValueError(
                f"advantages ({adv_all.numel()}) and returns ({ret_all.numel()}) must match "
                f"rollout_batch.batch_size ({rollout_batch.batch_size})"
            )

        adv_t = adv_all[valid_indices].to(device=self._device, dtype=torch.float32)
        ret_t = ret_all[valid_indices].to(device=self._device, dtype=torch.float32)

        old_lp = (
            torch.as_tensor(rollout_batch.log_probs.reshape(-1), dtype=torch.float32)[valid_indices]
            .to(device=self._device)
        )
        action_indices_valid = (
            torch.as_tensor(rollout_batch.actions.reshape(-1), dtype=torch.long)[valid_indices]
            .to(device=self._device)
        )

        # Normalize advantages globally across valid transitions
        if adv_t.numel() > 1:
            std = adv_t.std(unbiased=False)
            if float(std.item()) > 1e-8:
                adv_t = (adv_t - adv_t.mean()) / std

        # Stage large CSR payload tensors onto the target device once per rollout
        # (keeping small CSR offset arrays on CPU so slice_minibatch needs zero syncs),
        # and always release them when the update exits so VRAM is not held until GC.
        total_loss_t = torch.zeros((), dtype=torch.float32, device=self._device)
        total_critic_t = torch.zeros((), dtype=torch.float32, device=self._device)
        total_entropy_t = torch.zeros((), dtype=torch.float32, device=self._device)
        total_clipped_t = torch.zeros((), dtype=torch.float32, device=self._device)
        total_clip_samples = 0
        num_batches = 0

        net = self._network
        net.train()

        epochs_used = 0
        last_epoch_kl_sum_t = torch.zeros((), dtype=torch.float32, device=self._device)
        last_epoch_kl_count = 0
        epoch_kl = 0.0
        check_target_kl = target_kl is not None and target_kl > 0.0

        try:
            if hasattr(rollout_batch, "prepare_device"):
                rollout_batch.prepare_device(self._device)
            for _epoch in range(ppo_epochs):
                perm = torch.randperm(n)
                epoch_kl_sum_t = torch.zeros((), dtype=torch.float32, device=self._device)
                epoch_kl_count = 0

                for start in range(0, n, mini_batch_size):
                    mb_pos = perm[start : start + mini_batch_size]
                    bs = int(mb_pos.numel())
                    rollout_idx = valid_indices[mb_pos]
                    mb_pos_dev = mb_pos.to(device=self._device)

                    self._optimizer.zero_grad(set_to_none=True)

                    minibatch = rollout_batch.slice_minibatch(rollout_idx, self._device)
                    with self._bf16_autocast():
                        logits, value_logits = net.forward_batch_raw(minibatch, self._device)
                    logits = logits.float()
                    value_logits = value_logits.float()

                    # Clamp finite logits to match rollout sampling, preserving -inf at padded slots
                    max_m = logits.shape[1]
                    ac_t = _to_long_tensor(minibatch["action_counts"], self._device)
                    action_mask = torch.arange(max_m, device=self._device).unsqueeze(0) < ac_t.unsqueeze(1)
                    logits = logits.clamp(min=-_LOGIT_CLAMP, max=_LOGIT_CLAMP).masked_fill(
                        ~action_mask, float("-inf"),
                    )
                    log_probs = torch.log_softmax(logits, dim=-1)

                    batch_action_idx = action_indices_valid[mb_pos_dev]
                    arange_bs = torch.arange(bs, device=self._device)
                    new_lps = log_probs[arange_bs, batch_action_idx]

                    # Vectorized PPO clipped surrogate loss (strictly float32)
                    ratios = torch.exp(new_lps - old_lp[mb_pos_dev])
                    surr1 = ratios * adv_t[mb_pos_dev]
                    surr2 = torch.clamp(
                        ratios, 1.0 - clip_epsilon, 1.0 + clip_epsilon,
                    ) * adv_t[mb_pos_dev]
                    b_policy = -torch.min(surr1, surr2).sum()

                    # Zero out masked positions to avoid 0 * (-inf) = NaN
                    safe_lp = log_probs.masked_fill(~action_mask, 0.0)
                    safe_p = log_probs.exp().masked_fill(~action_mask, 0.0)
                    per_sample_entropy = -(safe_p * safe_lp).sum(dim=-1)
                    b_entropy = per_sample_entropy.sum()

                    b_critic = net.value_head.loss(
                        value_logits, ret_t[mb_pos_dev], reduction="sum",
                    )

                    avg_entropy_t = b_entropy.detach() / bs
                    ent_coef = _compute_effective_entropy_coef_tensor(
                        self.config.entropy_coefficient, avg_entropy_t, entropy_floor,
                    )

                    loss = (
                        b_policy / bs
                        + self.config.critic_coefficient * b_critic / bs
                        - ent_coef * b_entropy / bs
                    )
                    loss.backward()
                    nn.utils.clip_grad_norm_(self._network.parameters(), max_norm=max_grad_norm)
                    self._optimizer.step()

                    with torch.no_grad():
                        total_loss_t += loss.detach()
                        total_critic_t += b_critic.detach() / bs
                        total_entropy_t += avg_entropy_t
                        num_batches += 1

                        log_ratio = new_lps - old_lp[mb_pos_dev]
                        epoch_kl_sum_t += ((torch.exp(log_ratio) - 1.0) - log_ratio).sum()
                        epoch_kl_count += bs
                        total_clipped_t += ((ratios - 1.0).abs() > clip_epsilon).sum().to(torch.float32)
                        total_clip_samples += bs

                epochs_used = _epoch + 1
                last_epoch_kl_sum_t = epoch_kl_sum_t
                last_epoch_kl_count = epoch_kl_count
                if check_target_kl and epoch_kl_count > 0:
                    epoch_kl = float(epoch_kl_sum_t.item()) / epoch_kl_count
                    if epoch_kl > target_kl:
                        break
        finally:
            if hasattr(rollout_batch, "release_device"):
                rollout_batch.release_device()

        if not check_target_kl and last_epoch_kl_count > 0:
            epoch_kl = float(last_epoch_kl_sum_t.item()) / last_epoch_kl_count

        total_loss, total_critic, total_entropy, total_clipped = (
            torch.stack([total_loss_t, total_critic_t, total_entropy_t, total_clipped_t])
            .cpu()
            .tolist()
        )

        d = max(num_batches, 1)
        total_reward = float(rollout_batch.rewards.reshape(-1)[valid_flat.numpy()].sum())
        final_entropy = total_entropy / d if d > 0 else 0.0
        effective_ent_coef = _compute_effective_entropy_coef(
            self.config.entropy_coefficient, final_entropy, entropy_floor,
        )
        clip_fraction = total_clipped / max(total_clip_samples, 1)
        return OptimizationStats(
            loss=total_loss / d,
            total_reward=total_reward,
            mean_reward=total_reward / n,
            entropy=final_entropy,
            action_count=n,
            critic_loss=total_critic / d,
            epochs_used=epochs_used,
            approx_kl=epoch_kl,
            effective_entropy_coef=effective_ent_coef,
            clip_fraction=clip_fraction,
            learning_rate=self.current_learning_rate(),
        )

    def optimize_ppo(
        self,
        transitions: list[Transition],
        advantages: list[float],
        returns: list[float],
        clip_epsilon: float = 0.2,
        ppo_epochs: int = 4,
        max_grad_norm: float = 0.5,
        mini_batch_size: int = 256,
        target_kl: float | None = None,
        entropy_floor: float = 0.0,
        max_critic_loss: float = 0.0,
    ) -> OptimizationStats:
        """Run PPO clipped surrogate update over legacy ``list[Transition]``."""
        if not transitions:
            return OptimizationStats(
                loss=0.0, total_reward=0.0, mean_reward=0.0,
                entropy=0.0, action_count=0,
                learning_rate=self.current_learning_rate(),
            )
        from .vec_env_runner import RolloutBatch

        rollout_batch = RolloutBatch.from_transitions(transitions, advantages, returns)
        return self.optimize_ppo_batch(
            rollout_batch,
            clip_epsilon=clip_epsilon,
            ppo_epochs=ppo_epochs,
            max_grad_norm=max_grad_norm,
            mini_batch_size=mini_batch_size,
            target_kl=target_kl,
            entropy_floor=entropy_floor,
            max_critic_loss=max_critic_loss,
        )

    def current_learning_rate(self) -> float:
        """Return the active optimizer learning rate."""
        if not self._optimizer.param_groups:
            return float(self.config.learning_rate)
        return float(self._optimizer.param_groups[0]["lr"])

    def update_learning_rate(
        self,
        progress_remaining: float,
        *,
        min_lr_ratio: float = 0.0,
        schedule: str = "linear",
    ) -> float:
        """Decay learning rate as *progress_remaining* goes from 1.0 -> 0.0.

        Supports ``linear`` and ``cosine`` schedules with a non-negative floor
        at ``min_lr_ratio * self.config.learning_rate``.
        """
        if not (0.0 <= min_lr_ratio <= 1.0):
            raise ValueError(f"min_lr_ratio must be in [0, 1], got {min_lr_ratio}")
        if schedule not in ("linear", "cosine"):
            raise ValueError(f"Unsupported lr schedule {schedule!r}; expected 'linear' or 'cosine'")
        clamped = min(max(float(progress_remaining), 0.0), 1.0)
        if schedule == "cosine":
            decay = 0.5 * (1.0 + math.cos(math.pi * (1.0 - clamped)))
        else:
            decay = clamped
        factor = min_lr_ratio + (1.0 - min_lr_ratio) * decay
        new_lr = self.config.learning_rate * factor
        for pg in self._optimizer.param_groups:
            pg["lr"] = new_lr
        return new_lr

    def save_checkpoint(
        self,
        path: str | Path,
        metadata: dict[str, Any] | None = None,
        reward_normalizer_state: dict[str, float | int] | None = None,
        reward_config: Any | None = None,
    ) -> None:
        verify_mk_python_versions()
        target = Path(path)
        target.parent.mkdir(parents=True, exist_ok=True)
        payload: dict[str, Any] = {
            "vocabulary_version": CHECKPOINT_VOCABULARY_VERSION,
            "encoding_version": CHECKPOINT_ENCODING_VERSION,
            "arch_version": CHECKPOINT_ARCH_VERSION,
            "config": asdict(self.config),
            "model_state_dict": self._network.state_dict(),
            "optimizer_state_dict": self._optimizer.state_dict(),
        }
        meta_out: dict[str, Any] | None = dict(metadata) if metadata is not None else None
        if reward_config is not None:
            serialized_reward = (
                asdict(reward_config)
                if is_dataclass(reward_config) and not isinstance(reward_config, type)
                else dict(reward_config)
            )
            if meta_out is None:
                meta_out = {}
            meta_out["reward_config"] = serialized_reward
        if meta_out is not None:
            payload["metadata"] = meta_out
        if reward_normalizer_state is not None:
            payload["reward_normalizer"] = reward_normalizer_state
        fd, tmp_name = tempfile.mkstemp(
            dir=target.parent,
            prefix=f".{target.name}.",
            suffix=".tmp",
        )
        os.close(fd)
        tmp_path = Path(tmp_name)
        try:
            torch.save(payload, tmp_path)
            os.replace(tmp_path, target)
        except BaseException:
            tmp_path.unlink(missing_ok=True)
            raise

    @classmethod
    def validate_checkpoint(cls, path: str | Path) -> None:
        """Fail early if *path* is incompatible with the current vocabulary/encoding schema."""
        _load_and_validate_checkpoint_payload(path)

    @classmethod
    def load_weights(
        cls,
        path: str | Path,
        *,
        gamma: float | None = None,
        gamma_intra: float | None = None,
        learning_rate: float | None = None,
        entropy_coefficient: float | None = None,
        critic_coefficient: float | None = None,
        device_override: str | None = None,
        use_bf16_override: bool | None = None,
        use_compile_override: bool | None = None,
    ) -> tuple[ReinforcePolicy, dict[str, Any]]:
        """Load model weights only with a fresh optimizer for cross-stage transfer.

        WHY: Cross-stage transfer reuses learned network weights while resetting
        Adam moments, decayed learning rates (e.g. lr == 0.0), and curriculum counters.
        """
        payload, config = _load_and_validate_checkpoint_payload(path)
        merged = asdict(config)
        for key, value in (
            ("gamma", gamma),
            ("gamma_intra", gamma_intra),
            ("learning_rate", learning_rate),
            ("entropy_coefficient", entropy_coefficient),
            ("critic_coefficient", critic_coefficient),
            ("device", device_override),
            ("use_bf16", use_bf16_override),
            ("use_compile", use_compile_override),
        ):
            if value is not None:
                merged[key] = value
        policy = cls(config=PolicyGradientConfig(**merged))
        policy._network.load_state_dict(payload["model_state_dict"])
        raw_meta = payload.get("metadata")
        metadata = dict(raw_meta) if isinstance(raw_meta, dict) else {}
        return policy, metadata

    @classmethod
    def load_checkpoint(
        cls,
        path: str | Path,
        device_override: str | None = None,
        use_bf16_override: bool | None = None,
        use_compile_override: bool | None = None,
    ) -> tuple[ReinforcePolicy, dict[str, Any]]:
        """Load policy and optimizer from checkpoint. Returns (policy, metadata dict)."""
        payload, config = _load_and_validate_checkpoint_payload(path)
        device = device_override if device_override is not None else config.device
        use_bf16 = use_bf16_override if use_bf16_override is not None else config.use_bf16
        use_compile = (
            use_compile_override if use_compile_override is not None else config.use_compile
        )
        policy = cls(
            config=PolicyGradientConfig(
                **{
                    **asdict(config),
                    "device": device,
                    "use_bf16": use_bf16,
                    "use_compile": use_compile,
                },
            )
        )
        policy._network.load_state_dict(payload["model_state_dict"])
        if "optimizer_state_dict" in payload:
            # Reconcile Adam's `fused` flag BEFORE load_state_dict so PyTorch migrates
            # initialized `step` tensors to the target device (CUDA for fused=True, CPU
            # for fused=False) rather than leaving them mismatched on cross-device resume.
            raw_opt_state = payload["optimizer_state_dict"]
            use_fused = policy._device.type == "cuda"
            if isinstance(raw_opt_state, dict) and isinstance(raw_opt_state.get("param_groups"), list):
                opt_state = {
                    **raw_opt_state,
                    "param_groups": [
                        {**group, "fused": use_fused}
                        for group in raw_opt_state["param_groups"]
                    ],
                }
            else:
                opt_state = raw_opt_state
            policy._optimizer.load_state_dict(opt_state)
        raw_meta = payload.get("metadata")
        metadata = dict(raw_meta) if isinstance(raw_meta, dict) else {}
        reward_normalizer = payload.get("reward_normalizer")
        if isinstance(reward_normalizer, dict):
            metadata["reward_normalizer"] = reward_normalizer
        return policy, metadata

    def _reset_episode_buffers(self) -> None:
        self._episode_log_probs.clear()
        self._episode_entropies.clear()
        self._episode_rewards.clear()
        self._episode_values.clear()
        self._episode_value_logits.clear()
        self._next_reward_index = 0


def _discounted_returns(rewards: list[float], gamma: float) -> list[float]:
    running = 0.0
    out_reversed: list[float] = []
    for reward in reversed(rewards):
        running = reward + gamma * running
        out_reversed.append(running)
    return list(reversed(out_reversed))


def compute_gae(
    episodes: list[list[Transition]],
    gamma: float,
    gae_lambda: float,
    terminated: list[bool] | None = None,
    is_turn_boundary: Sequence[Sequence[bool]] | None = None,
    gamma_intra: float | None = None,
) -> tuple[list[Transition], list[float], list[float]]:
    """Compute GAE advantages and target returns for collected episodes.

    Delegates to the shared ``compute_gae_arrays`` kernel so episodic and
    fixed-horizon matrix GAE use one single-source-of-truth recurrence.
    """
    if is_turn_boundary is not None and len(is_turn_boundary) != len(episodes):
        raise ValueError(
            f"is_turn_boundary length ({len(is_turn_boundary)}) must match episodes ({len(episodes)})"
        )

    all_transitions: list[Transition] = []
    dones_list: list[bool] = []
    trunc_list: list[bool] = []
    bootstraps_list: list[float] = []
    turn_boundary_list: list[bool] = []

    for ep_idx, episode in enumerate(episodes):
        if is_turn_boundary is not None:
            ep_flags = is_turn_boundary[ep_idx]
            if len(ep_flags) != len(episode):
                raise ValueError(
                    f"is_turn_boundary[{ep_idx}] length ({len(ep_flags)}) must match "
                    f"episode length ({len(episode)})"
                )
        if not episode:
            continue
        ep_terminated = True if terminated is None else terminated[ep_idx]
        bootstrap_value = 0.0
        if not ep_terminated:
            if episode[-1].bootstrap_value is None:
                raise ValueError(
                    "truncated episode is missing its post-step bootstrap value"
                )
            bootstrap_value = float(episode[-1].bootstrap_value)

        n = len(episode)
        all_transitions.extend(episode)
        dones_list.extend([False] * (n - 1) + [True])
        trunc_list.extend([False] * (n - 1) + [not ep_terminated])
        bootstraps_list.extend([0.0] * (n - 1) + [bootstrap_value])
        if is_turn_boundary is not None:
            turn_boundary_list.extend(bool(flag) for flag in is_turn_boundary[ep_idx])

    if not all_transitions:
        return [], [], []

    t_len = len(all_transitions)
    adv_arr, ret_arr = compute_gae_arrays(
        rewards=np.asarray([tr.reward for tr in all_transitions], dtype=np.float64).reshape(t_len, 1),
        values=np.asarray([tr.value for tr in all_transitions], dtype=np.float64).reshape(t_len, 1),
        dones=np.asarray(dones_list, dtype=np.bool_).reshape(t_len, 1),
        truncated=np.asarray(trunc_list, dtype=np.bool_).reshape(t_len, 1),
        panicked=np.zeros((t_len, 1), dtype=np.bool_),
        bootstrap_values=np.asarray(bootstraps_list, dtype=np.float64).reshape(t_len, 1),
        final_values=np.zeros((1,), dtype=np.float64),
        valid_mask=np.ones((t_len, 1), dtype=np.bool_),
        gamma=gamma,
        gae_lambda=gae_lambda,
        is_turn_boundary=(
            np.asarray(turn_boundary_list, dtype=np.bool_).reshape(t_len, 1)
            if is_turn_boundary is not None
            else None
        ),
        gamma_intra=gamma_intra,
    )
    return (
        all_transitions,
        adv_arr.reshape(-1).tolist(),
        ret_arr.reshape(-1).tolist(),
    )


def _resolve_device(requested: str) -> torch.device:
    if requested != "auto":
        return torch.device(requested)
    if torch.cuda.is_available():
        return torch.device("cuda")
    # MPS (Apple GPU) is deliberately excluded from auto-detection:
    # the CPU↔GPU sync overhead per step far exceeds compute savings
    # for our entity transformer (~1.86M default params) and tiny batch sizes (5-25).
    # CPU is ~6x faster end-to-end. Use --device mps to force it.
    return torch.device("cpu")
