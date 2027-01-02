"""Fixed-horizon vectorized rollout collector with flat CSR tensor storage.

Runs N parallel games for a fixed horizon of T steps via PyVecEnv, packing
variable-length entity pools and legal actions into contiguous CSR arrays
(zero per-env Python extraction loops, zero `.tolist()` conversions) and
computing vectorized horizon-bootstrapped GAE.
"""

from __future__ import annotations

from dataclasses import dataclass, field
import logging
import time
from typing import Any

import numpy as np
import torch

from ... import termination_codes
from .entity_transformer import _read_step_field, expand_csr_gather_indices
from .features import (
    ACTION_ID_COUNT,
    ACTION_SCALAR_DIM,
    ENTITY_ID_COUNT_V2,
    ENTITY_SCALAR_DIM_V2,
    STATE_ID_COUNT_V2,
    STATE_SCALAR_DIM_V2,
)
from .policy_gradient import (
    ReinforcePolicy,
    Transition,
    compute_gae_arrays,
)
from .rewards import (
    EpisodeRewardAccumulator,
    RewardBreakdown,
    RewardConfig,
    StepRewardSignals,
)

TERMINATION_CAUSE_ONGOING = termination_codes.TERMINATION_CAUSE_ONGOING
TERMINATION_CAUSE_NATURAL_END = termination_codes.TERMINATION_CAUSE_NATURAL_END
TERMINATION_CAUSE_EARLY_ZERO_FAME = termination_codes.TERMINATION_CAUSE_EARLY_ZERO_FAME
TERMINATION_CAUSE_HARD_LIMIT = termination_codes.TERMINATION_CAUSE_HARD_LIMIT
TERMINATION_CAUSE_ENGINE_FAILURE = termination_codes.TERMINATION_CAUSE_ENGINE_FAILURE
TERMINATION_CAUSE_NAMES = termination_codes.TERMINATION_CAUSE_NAMES
TERMINATION_NATURAL_END = termination_codes.TERMINATION_NATURAL_END

logger = logging.getLogger(__name__)


def termination_cause_name(code: int) -> str:
    """Map the stable Rust termination code to its logged name."""
    try:
        return TERMINATION_CAUSE_NAMES[code]
    except KeyError as error:
        raise ValueError(f"unknown termination cause code: {code}") from error


@dataclass
class CsrPool:
    """Contiguous CSR storage for the unified v2 entity sequence."""

    types: np.ndarray    # (TotalEntities,) int32
    ids: np.ndarray      # (TotalEntities, ENTITY_ID_COUNT_V2) int32
    scalars: np.ndarray  # (TotalEntities, ENTITY_SCALAR_DIM_V2) float32
    offsets: np.ndarray  # (B + 1,) int64

    def __post_init__(self) -> None:
        self.types = np.ascontiguousarray(self.types, dtype=np.int32)
        self.ids = np.ascontiguousarray(self.ids, dtype=np.int32).reshape(-1, ENTITY_ID_COUNT_V2)
        self.scalars = np.ascontiguousarray(self.scalars, dtype=np.float32).reshape(
            -1, ENTITY_SCALAR_DIM_V2,
        )
        self.offsets = np.ascontiguousarray(self.offsets, dtype=np.int64)

    @classmethod
    def empty(cls, batch_size: int = 0) -> CsrPool:
        return cls(
            types=np.empty(0, dtype=np.int32),
            ids=np.empty((0, ENTITY_ID_COUNT_V2), dtype=np.int32),
            scalars=np.empty((0, ENTITY_SCALAR_DIM_V2), dtype=np.float32),
            offsets=np.zeros(batch_size + 1, dtype=np.int64),
        )

    @property
    def nbytes(self) -> int:
        return self.types.nbytes + self.ids.nbytes + self.scalars.nbytes + self.offsets.nbytes


def _gather_nested_action_csr(
    flat_values_t: torch.Tensor,
    offsets_t: torch.Tensor,
    a_gather: torch.Tensor,
    a_valid: torch.Tensor,
    bs: int,
    max_m: int,
    device: torch.device,
) -> tuple[torch.Tensor, torch.Tensor]:
    """Gather a nested per-action CSR list (target vocab IDs or target entity indices).

    ``offsets_t``, ``a_gather``, and ``a_valid`` stay on CPU so ``total_mb`` requires
    zero CUDA syncs; ``flat_values_t`` may reside on CPU or ``device``.
    """
    if flat_values_t.numel() == 0:
        return (
            torch.zeros((bs * (max_m + 1),), dtype=torch.long, device=device),
            torch.empty((0,), dtype=torch.long, device=device),
        )
    t_starts = offsets_t[a_gather]
    t_ends = offsets_t[a_gather + 1]
    t_counts = torch.where(a_valid, t_ends - t_starts, torch.zeros_like(t_starts))
    t_counts_flat = t_counts.reshape(-1)
    total_mb = int(t_counts_flat.sum().item())
    if total_mb == 0:
        return (
            torch.zeros((bs * (max_m + 1),), dtype=torch.long, device=device),
            torch.empty((0,), dtype=torch.long, device=device),
        )
    cum_flat = t_counts_flat.cumsum(0)
    start_flat = cum_flat - t_counts_flat
    start_2d = start_flat.view(bs, max_m)
    end_2d = cum_flat.view(bs, max_m)
    mb_offsets_2d = torch.cat([start_2d, end_2d[:, -1:]], dim=1)

    _, gather_idx = expand_csr_gather_indices(
        t_starts.reshape(-1), t_counts_flat, output_size=total_mb,
    )
    if flat_values_t.device == device:
        mb_values = flat_values_t[gather_idx.to(device=device)].to(dtype=torch.long)
    else:
        mb_values = flat_values_t[gather_idx].to(device=device, dtype=torch.long)
    return (
        mb_offsets_2d.reshape(-1).to(device=device),
        mb_values,
    )


def _compact_nested_action_csr(
    values_step: np.ndarray | None,
    offsets_step: np.ndarray | None,
    n: int,
    max_m: int,
    a_mask: np.ndarray,
    k_act: int,
    count_chunks: list[np.ndarray],
    value_chunks: list[np.ndarray],
) -> None:
    """Compact one step's nested per-action CSR array into rollout builder chunks."""
    if (
        values_step is None
        or offsets_step is None
        or values_step.size == 0
        or k_act == 0
    ):
        if k_act > 0:
            count_chunks.append(np.zeros(k_act, dtype=np.int32))
        return

    to_2d = offsets_step.reshape(n, max_m + 1)
    t_starts = to_2d[:, :-1][a_mask]
    t_ends = to_2d[:, 1:][a_mask]
    compact_counts = np.maximum(t_ends - t_starts, 0).astype(np.int32, copy=False)
    count_chunks.append(compact_counts)
    total_t = int(compact_counts.sum())
    if total_t > 0:
        _, gather_idx = expand_csr_gather_indices(
            torch.as_tensor(t_starts, dtype=torch.long),
            torch.as_tensor(compact_counts, dtype=torch.long),
            output_size=total_t,
        )
        value_chunks.append(values_step[gather_idx.numpy()].astype(np.int32, copy=False))


@dataclass
class RolloutBatch:
    """Fixed-horizon (T, N) rollout storage with unified v2 CSR entity & pointer storage.

    WHY: Worst-case Mage Knight branching factors (>150 actions) are ~10x the mean
    (~18). Storing one pre-unified entity CSR array plus per-action entity pointers
    preserves exact ``0..E_b`` pointer indices across any minibatch shuffle with
    zero offset remapping while matching ``BatchOutputV2`` directly.
    """

    num_steps: int
    num_envs: int

    # Fixed-shape contiguous (T, N, ...) arrays
    state_scalars: np.ndarray     # (T, N, STATE_SCALAR_DIM_V2) float32
    state_ids: np.ndarray         # (T, N, STATE_ID_COUNT_V2) int32
    actions: np.ndarray           # (T, N) int64
    log_probs: np.ndarray         # (T, N) float32
    values: np.ndarray            # (T, N) float32
    rewards: np.ndarray           # (T, N) float32
    dones: np.ndarray             # (T, N) bool
    truncated: np.ndarray         # (T, N) bool
    panicked: np.ndarray          # (T, N) bool
    bootstrap_values: np.ndarray  # (T, N) float32
    is_turn_boundary: np.ndarray  # (T, N) bool
    valid_mask: np.ndarray        # (T, N) bool
    final_values: np.ndarray      # (N,) float32

    # Unified 1-pool v2 entity CSR storage
    entities: CsrPool

    # Variable-length legal actions + primary/secondary/multi-target pointers
    action_ids: np.ndarray                   # (TotalActions, ACTION_ID_COUNT) int32
    action_scalars: np.ndarray               # (TotalActions, ACTION_SCALAR_DIM) float32
    action_target_entity_idx: np.ndarray     # (TotalActions,) int32
    action_secondary_entity_idx: np.ndarray  # (TotalActions,) int32
    action_offsets: np.ndarray               # (B + 1,) int64
    action_target_ids: np.ndarray            # (TotalTargets,) int32
    action_target_offsets: np.ndarray        # (TotalActions + 1,) int64
    action_target_entity_indices: np.ndarray # (TotalEntityTargets,) int32
    action_target_entity_offsets: np.ndarray # (TotalActions + 1,) int64

    # Optional precomputed GAE outputs (e.g. from from_transitions)
    advantages: np.ndarray | None = None
    returns: np.ndarray | None = None

    # Cached zero-copy CPU tensor views for fast repeated mini-batch slicing
    _state_scalars_t: torch.Tensor = field(init=False, repr=False)
    _state_ids_t: torch.Tensor = field(init=False, repr=False)
    _entity_types_t: torch.Tensor = field(init=False, repr=False)
    _entity_ids_t: torch.Tensor = field(init=False, repr=False)
    _entity_scalars_t: torch.Tensor = field(init=False, repr=False)
    _entity_offsets_t: torch.Tensor = field(init=False, repr=False)
    _action_ids_t: torch.Tensor = field(init=False, repr=False)
    _action_scalars_t: torch.Tensor = field(init=False, repr=False)
    _action_target_entity_idx_t: torch.Tensor = field(init=False, repr=False)
    _action_secondary_entity_idx_t: torch.Tensor = field(init=False, repr=False)
    _action_offsets_t: torch.Tensor = field(init=False, repr=False)
    _action_target_ids_t: torch.Tensor = field(init=False, repr=False)
    _action_target_offsets_t: torch.Tensor = field(init=False, repr=False)
    _action_target_entity_indices_t: torch.Tensor = field(init=False, repr=False)
    _action_target_entity_offsets_t: torch.Tensor = field(init=False, repr=False)

    # Optional one-shot GPU payload cache (small CSR offset arrays stay on CPU for zero-sync shapes)
    _payload_device: torch.device | None = field(init=False, default=None, repr=False)
    _state_scalars_dev: torch.Tensor | None = field(init=False, default=None, repr=False)
    _state_ids_dev: torch.Tensor | None = field(init=False, default=None, repr=False)
    _entity_types_dev: torch.Tensor | None = field(init=False, default=None, repr=False)
    _entity_ids_dev: torch.Tensor | None = field(init=False, default=None, repr=False)
    _entity_scalars_dev: torch.Tensor | None = field(init=False, default=None, repr=False)
    _action_ids_dev: torch.Tensor | None = field(init=False, default=None, repr=False)
    _action_scalars_dev: torch.Tensor | None = field(init=False, default=None, repr=False)
    _action_target_entity_idx_dev: torch.Tensor | None = field(init=False, default=None, repr=False)
    _action_secondary_entity_idx_dev: torch.Tensor | None = field(init=False, default=None, repr=False)
    _action_target_ids_dev: torch.Tensor | None = field(init=False, default=None, repr=False)
    _action_target_entity_indices_dev: torch.Tensor | None = field(init=False, default=None, repr=False)

    def __post_init__(self) -> None:
        self.state_scalars = np.ascontiguousarray(self.state_scalars, dtype=np.float32)
        self.state_ids = np.ascontiguousarray(self.state_ids, dtype=np.int32)
        self.actions = np.ascontiguousarray(self.actions, dtype=np.int64)
        self.log_probs = np.ascontiguousarray(self.log_probs, dtype=np.float32)
        self.values = np.ascontiguousarray(self.values, dtype=np.float32)
        self.rewards = np.ascontiguousarray(self.rewards, dtype=np.float32)
        self.dones = np.ascontiguousarray(self.dones, dtype=np.bool_)
        self.truncated = np.ascontiguousarray(self.truncated, dtype=np.bool_)
        self.panicked = np.ascontiguousarray(self.panicked, dtype=np.bool_)
        self.bootstrap_values = np.ascontiguousarray(self.bootstrap_values, dtype=np.float32)
        self.is_turn_boundary = np.ascontiguousarray(self.is_turn_boundary, dtype=np.bool_)
        self.valid_mask = np.ascontiguousarray(self.valid_mask, dtype=np.bool_)
        self.final_values = np.ascontiguousarray(self.final_values, dtype=np.float32)
        self.action_ids = np.ascontiguousarray(self.action_ids, dtype=np.int32).reshape(
            -1, ACTION_ID_COUNT,
        )
        self.action_scalars = np.ascontiguousarray(self.action_scalars, dtype=np.float32).reshape(
            -1, ACTION_SCALAR_DIM,
        )
        self.action_target_entity_idx = np.ascontiguousarray(
            self.action_target_entity_idx, dtype=np.int32,
        )
        self.action_secondary_entity_idx = np.ascontiguousarray(
            self.action_secondary_entity_idx, dtype=np.int32,
        )
        self.action_offsets = np.ascontiguousarray(self.action_offsets, dtype=np.int64)
        self.action_target_ids = np.ascontiguousarray(self.action_target_ids, dtype=np.int32)
        self.action_target_offsets = np.ascontiguousarray(
            self.action_target_offsets, dtype=np.int64,
        )
        self.action_target_entity_indices = np.ascontiguousarray(
            self.action_target_entity_indices, dtype=np.int32,
        )
        self.action_target_entity_offsets = np.ascontiguousarray(
            self.action_target_entity_offsets, dtype=np.int64,
        )
        if self.advantages is not None:
            self.advantages = np.ascontiguousarray(self.advantages, dtype=np.float32)
        if self.returns is not None:
            self.returns = np.ascontiguousarray(self.returns, dtype=np.float32)

        b = self.num_steps * self.num_envs
        scalar_dim = (
            self.state_scalars.shape[-1]
            if self.state_scalars.ndim >= 1
            else STATE_SCALAR_DIM_V2
        )
        id_dim = (
            self.state_ids.shape[-1]
            if self.state_ids.ndim >= 1
            else STATE_ID_COUNT_V2
        )
        self._state_scalars_t = torch.from_numpy(self.state_scalars.reshape(b, scalar_dim))
        self._state_ids_t = torch.from_numpy(self.state_ids.reshape(b, id_dim))
        self._entity_types_t = torch.from_numpy(self.entities.types)
        self._entity_ids_t = torch.from_numpy(self.entities.ids)
        self._entity_scalars_t = torch.from_numpy(self.entities.scalars)
        self._entity_offsets_t = torch.from_numpy(self.entities.offsets)
        self._action_ids_t = torch.from_numpy(self.action_ids)
        self._action_scalars_t = torch.from_numpy(self.action_scalars)
        self._action_target_entity_idx_t = torch.from_numpy(self.action_target_entity_idx)
        self._action_secondary_entity_idx_t = torch.from_numpy(self.action_secondary_entity_idx)
        self._action_offsets_t = torch.from_numpy(self.action_offsets)
        self._action_target_ids_t = torch.from_numpy(self.action_target_ids)
        self._action_target_offsets_t = torch.from_numpy(self.action_target_offsets)
        self._action_target_entity_indices_t = torch.from_numpy(self.action_target_entity_indices)
        self._action_target_entity_offsets_t = torch.from_numpy(self.action_target_entity_offsets)

    @property
    def entity_types(self) -> np.ndarray:
        return self.entities.types

    @property
    def entity_ids(self) -> np.ndarray:
        return self.entities.ids

    @property
    def entity_scalars(self) -> np.ndarray:
        return self.entities.scalars

    @property
    def entity_offsets(self) -> np.ndarray:
        return self.entities.offsets

    @property
    def batch_size(self) -> int:
        return self.num_steps * self.num_envs

    @property
    def nbytes(self) -> int:
        total = (
            self.state_scalars.nbytes
            + self.state_ids.nbytes
            + self.actions.nbytes
            + self.log_probs.nbytes
            + self.values.nbytes
            + self.rewards.nbytes
            + self.dones.nbytes
            + self.truncated.nbytes
            + self.panicked.nbytes
            + self.bootstrap_values.nbytes
            + self.is_turn_boundary.nbytes
            + self.valid_mask.nbytes
            + self.final_values.nbytes
            + self.entities.nbytes
            + self.action_ids.nbytes
            + self.action_scalars.nbytes
            + self.action_target_entity_idx.nbytes
            + self.action_secondary_entity_idx.nbytes
            + self.action_offsets.nbytes
            + self.action_target_ids.nbytes
            + self.action_target_offsets.nbytes
            + self.action_target_entity_indices.nbytes
            + self.action_target_entity_offsets.nbytes
        )
        if self.advantages is not None:
            total += self.advantages.nbytes
        if self.returns is not None:
            total += self.returns.nbytes
        return total

    def prepare_device(self, device: torch.device) -> None:
        """Stage large CSR payload tensors onto ``device`` once per rollout.

        Small CSR offset arrays remain on CPU so ``slice_minibatch`` derives ``max_e``,
        ``max_m``, and ``total_mb`` with zero GPU→CPU synchronizations while performing
        all heavy gathers and masking directly on ``device``.
        """
        if device.type == "cpu" or self._payload_device == device:
            return
        self._state_scalars_dev = self._state_scalars_t.to(device=device, dtype=torch.float32)
        self._state_ids_dev = self._state_ids_t.to(device=device)
        self._entity_types_dev = self._entity_types_t.to(device=device)
        self._entity_ids_dev = self._entity_ids_t.to(device=device)
        self._entity_scalars_dev = self._entity_scalars_t.to(device=device, dtype=torch.float32)
        self._action_ids_dev = self._action_ids_t.to(device=device)
        self._action_scalars_dev = self._action_scalars_t.to(device=device, dtype=torch.float32)
        self._action_target_entity_idx_dev = self._action_target_entity_idx_t.to(device=device)
        self._action_secondary_entity_idx_dev = self._action_secondary_entity_idx_t.to(device=device)
        self._action_target_ids_dev = self._action_target_ids_t.to(device=device)
        self._action_target_entity_indices_dev = self._action_target_entity_indices_t.to(device=device)
        self._payload_device = device

    def slice_minibatch(
        self,
        indices: torch.Tensor,
        device: torch.device,
    ) -> dict[str, Any]:
        """Gather a dense mini-batch dict matching ``BatchOutputV2`` / ``forward_batch``."""
        idx = indices.detach().to(device="cpu", dtype=torch.long)
        bs = int(idx.shape[0])
        if device.type != "cpu" and self._payload_device != device:
            self.prepare_device(device)
        on_dev = self._payload_device == device and device.type != "cpu"

        if on_dev:
            assert self._state_scalars_dev is not None
            assert self._state_ids_dev is not None
            idx_dev = idx.to(device=device)
            batch: dict[str, Any] = {
                "state_scalars": self._state_scalars_dev[idx_dev],
                "state_ids": self._state_ids_dev[idx_dev].to(dtype=torch.long),
            }
        else:
            batch = {
                "state_scalars": self._state_scalars_t[idx].to(
                    device=device, dtype=torch.float32,
                ),
                "state_ids": self._state_ids_t[idx].to(
                    device=device, dtype=torch.long,
                ),
            }

        # Gather unified entity pool (tail-padded at E_b..max_e, so pointers stay exact).
        # Offset math stays on CPU -> zero CUDA syncs for max_e.
        e_starts = self._entity_offsets_t[idx]
        e_ends = self._entity_offsets_t[idx + 1]
        e_counts = e_ends - e_starts
        max_e = int(e_counts.max().item()) if bs > 0 else 0

        if max_e == 0:
            batch["entity_types"] = torch.zeros((bs, 0), dtype=torch.long, device=device)
            batch["entity_ids"] = torch.zeros(
                (bs, 0, ENTITY_ID_COUNT_V2), dtype=torch.long, device=device,
            )
            batch["entity_scalars"] = torch.zeros(
                (bs, 0, ENTITY_SCALAR_DIM_V2), dtype=torch.float32, device=device,
            )
            batch["entity_counts"] = torch.zeros((bs,), dtype=torch.long, device=device)
            batch["max_entities"] = 0
        elif on_dev:
            assert self._entity_types_dev is not None
            assert self._entity_ids_dev is not None
            assert self._entity_scalars_dev is not None
            e_starts_dev = e_starts.to(device=device)
            e_counts_dev = e_counts.to(device=device)
            col_e = torch.arange(max_e, dtype=torch.long, device=device)
            e_valid = col_e.unsqueeze(0) < e_counts_dev.unsqueeze(1)
            e_gather = (e_starts_dev.unsqueeze(1) + col_e.unsqueeze(0)).clamp(
                max=self._entity_types_dev.shape[0] - 1,
            )
            batch["entity_types"] = (
                self._entity_types_dev[e_gather]
                .to(dtype=torch.long)
                .masked_fill(~e_valid, 0)
            )
            batch["entity_ids"] = (
                self._entity_ids_dev[e_gather]
                .to(dtype=torch.long)
                .masked_fill(~e_valid.unsqueeze(-1), 0)
            )
            batch["entity_scalars"] = (
                self._entity_scalars_dev[e_gather]
                .masked_fill(~e_valid.unsqueeze(-1), 0.0)
            )
            batch["entity_counts"] = e_counts_dev
            batch["max_entities"] = max_e
        else:
            col_e = torch.arange(max_e, dtype=torch.long)
            e_valid = col_e.unsqueeze(0) < e_counts.unsqueeze(1)
            e_gather = (e_starts.unsqueeze(1) + col_e.unsqueeze(0)).clamp(
                max=self._entity_types_t.shape[0] - 1,
            )
            batch["entity_types"] = (
                self._entity_types_t[e_gather]
                .to(dtype=torch.long)
                .masked_fill(~e_valid, 0)
                .to(device=device)
            )
            batch["entity_ids"] = (
                self._entity_ids_t[e_gather]
                .to(dtype=torch.long)
                .masked_fill(~e_valid.unsqueeze(-1), 0)
                .to(device=device)
            )
            batch["entity_scalars"] = (
                self._entity_scalars_t[e_gather]
                .masked_fill(~e_valid.unsqueeze(-1), 0.0)
                .to(device=device)
            )
            batch["entity_counts"] = e_counts.to(device=device)
            batch["max_entities"] = max_e

        # Gather legal actions + pointers + nested CSR targets
        a_starts = self._action_offsets_t[idx]
        a_ends = self._action_offsets_t[idx + 1]
        a_counts = a_ends - a_starts
        max_m = int(a_counts.max().item()) if bs > 0 else 0

        if max_m == 0:
            batch["action_ids"] = torch.zeros((0, ACTION_ID_COUNT), dtype=torch.long, device=device)
            batch["action_scalars"] = torch.zeros(
                (0, ACTION_SCALAR_DIM), dtype=torch.float32, device=device,
            )
            batch["action_target_entity_idx"] = torch.empty((0,), dtype=torch.long, device=device)
            batch["action_secondary_entity_idx"] = torch.empty((0,), dtype=torch.long, device=device)
            batch["action_counts"] = torch.zeros((bs,), dtype=torch.long, device=device)
            batch["action_target_offsets"] = torch.zeros((bs,), dtype=torch.long, device=device)
            batch["action_target_ids"] = torch.empty((0,), dtype=torch.long, device=device)
            batch["action_target_entity_offsets"] = torch.zeros(
                (bs,), dtype=torch.long, device=device,
            )
            batch["action_target_entity_indices"] = torch.empty(
                (0,), dtype=torch.long, device=device,
            )
            batch["max_actions"] = 0
            return batch

        if on_dev:
            assert self._action_ids_dev is not None
            assert self._action_scalars_dev is not None
            assert self._action_target_entity_idx_dev is not None
            assert self._action_secondary_entity_idx_dev is not None
            assert self._action_target_ids_dev is not None
            assert self._action_target_entity_indices_dev is not None
            a_starts_dev = a_starts.to(device=device)
            a_counts_dev = a_counts.to(device=device)
            col_dev = torch.arange(max_m, dtype=torch.long, device=device)
            a_valid_dev = col_dev.unsqueeze(0) < a_counts_dev.unsqueeze(1)
            a_gather_dev = (a_starts_dev.unsqueeze(1) + col_dev.unsqueeze(0)).clamp(
                max=self._action_ids_dev.shape[0] - 1,
            )
            batch["action_ids"] = (
                self._action_ids_dev[a_gather_dev]
                .to(dtype=torch.long)
                .masked_fill(~a_valid_dev.unsqueeze(-1), 0)
                .reshape(bs * max_m, ACTION_ID_COUNT)
            )
            batch["action_scalars"] = (
                self._action_scalars_dev[a_gather_dev]
                .masked_fill(~a_valid_dev.unsqueeze(-1), 0.0)
                .reshape(bs * max_m, ACTION_SCALAR_DIM)
            )
            batch["action_target_entity_idx"] = (
                self._action_target_entity_idx_dev[a_gather_dev]
                .to(dtype=torch.long)
                .masked_fill(~a_valid_dev, -1)
                .reshape(bs * max_m)
            )
            batch["action_secondary_entity_idx"] = (
                self._action_secondary_entity_idx_dev[a_gather_dev]
                .to(dtype=torch.long)
                .masked_fill(~a_valid_dev, -1)
                .reshape(bs * max_m)
            )
            batch["action_counts"] = a_counts_dev

            has_nested_vocab = self._action_target_ids_dev.numel() > 0
            has_nested_ent = self._action_target_entity_indices_dev.numel() > 0
            if has_nested_vocab or has_nested_ent:
                col_cpu = torch.arange(max_m, dtype=torch.long)
                a_valid_cpu = col_cpu.unsqueeze(0) < a_counts.unsqueeze(1)
                a_gather_cpu = (a_starts.unsqueeze(1) + col_cpu.unsqueeze(0)).clamp(
                    max=self._action_ids_t.shape[0] - 1,
                )
                mb_target_offsets, mb_target_ids = _gather_nested_action_csr(
                    self._action_target_ids_dev,
                    self._action_target_offsets_t,
                    a_gather_cpu,
                    a_valid_cpu,
                    bs,
                    max_m,
                    device,
                )
                mb_ent_offsets, mb_ent_indices = _gather_nested_action_csr(
                    self._action_target_entity_indices_dev,
                    self._action_target_entity_offsets_t,
                    a_gather_cpu,
                    a_valid_cpu,
                    bs,
                    max_m,
                    device,
                )
            else:
                mb_target_offsets = torch.zeros((bs * (max_m + 1),), dtype=torch.long, device=device)
                mb_target_ids = torch.empty((0,), dtype=torch.long, device=device)
                mb_ent_offsets = torch.zeros((bs * (max_m + 1),), dtype=torch.long, device=device)
                mb_ent_indices = torch.empty((0,), dtype=torch.long, device=device)
        else:
            col = torch.arange(max_m, dtype=torch.long)
            a_valid = col.unsqueeze(0) < a_counts.unsqueeze(1)
            a_gather = (a_starts.unsqueeze(1) + col.unsqueeze(0)).clamp(
                max=self._action_ids_t.shape[0] - 1,
            )

            mb_action_ids = (
                self._action_ids_t[a_gather]
                .to(dtype=torch.long)
                .masked_fill(~a_valid.unsqueeze(-1), 0)
                .reshape(bs * max_m, ACTION_ID_COUNT)
            )
            mb_action_scalars = (
                self._action_scalars_t[a_gather]
                .masked_fill(~a_valid.unsqueeze(-1), 0.0)
                .reshape(bs * max_m, ACTION_SCALAR_DIM)
            )
            mb_primary_ptr = (
                self._action_target_entity_idx_t[a_gather]
                .to(dtype=torch.long)
                .masked_fill(~a_valid, -1)
                .reshape(bs * max_m)
            )
            mb_secondary_ptr = (
                self._action_secondary_entity_idx_t[a_gather]
                .to(dtype=torch.long)
                .masked_fill(~a_valid, -1)
                .reshape(bs * max_m)
            )

            mb_target_offsets, mb_target_ids = _gather_nested_action_csr(
                self._action_target_ids_t,
                self._action_target_offsets_t,
                a_gather,
                a_valid,
                bs,
                max_m,
                device,
            )
            mb_ent_offsets, mb_ent_indices = _gather_nested_action_csr(
                self._action_target_entity_indices_t,
                self._action_target_entity_offsets_t,
                a_gather,
                a_valid,
                bs,
                max_m,
                device,
            )

            batch["action_ids"] = mb_action_ids.to(device=device)
            batch["action_scalars"] = mb_action_scalars.to(device=device)
            batch["action_target_entity_idx"] = mb_primary_ptr.to(device=device)
            batch["action_secondary_entity_idx"] = mb_secondary_ptr.to(device=device)
            batch["action_counts"] = a_counts.to(device=device)

        batch["action_target_offsets"] = mb_target_offsets
        batch["action_target_ids"] = mb_target_ids
        batch["action_target_entity_offsets"] = mb_ent_offsets
        batch["action_target_entity_indices"] = mb_ent_indices
        batch["max_actions"] = max_m
        return batch

    @classmethod
    def from_transitions(
        cls,
        transitions: list[Transition],
        advantages: list[float] | np.ndarray,
        returns: list[float] | np.ndarray,
    ) -> RolloutBatch:
        """Pack ``list[Transition]`` (v2 steps) into a (T, 1) CSR ``RolloutBatch``."""
        t_len = len(transitions)
        adv_arr = np.asarray(advantages, dtype=np.float32).reshape(t_len, 1)
        ret_arr = np.asarray(returns, dtype=np.float32).reshape(t_len, 1)

        if t_len == 0:
            return cls(
                num_steps=0,
                num_envs=1,
                state_scalars=np.empty((0, 1, STATE_SCALAR_DIM_V2), dtype=np.float32),
                state_ids=np.empty((0, 1, STATE_ID_COUNT_V2), dtype=np.int32),
                actions=np.empty((0, 1), dtype=np.int64),
                log_probs=np.empty((0, 1), dtype=np.float32),
                values=np.empty((0, 1), dtype=np.float32),
                rewards=np.empty((0, 1), dtype=np.float32),
                dones=np.empty((0, 1), dtype=np.bool_),
                truncated=np.empty((0, 1), dtype=np.bool_),
                panicked=np.empty((0, 1), dtype=np.bool_),
                bootstrap_values=np.empty((0, 1), dtype=np.float32),
                is_turn_boundary=np.empty((0, 1), dtype=np.bool_),
                valid_mask=np.empty((0, 1), dtype=np.bool_),
                final_values=np.zeros((1,), dtype=np.float32),
                entities=CsrPool.empty(0),
                action_ids=np.empty((0, ACTION_ID_COUNT), dtype=np.int32),
                action_scalars=np.empty((0, ACTION_SCALAR_DIM), dtype=np.float32),
                action_target_entity_idx=np.empty(0, dtype=np.int32),
                action_secondary_entity_idx=np.empty(0, dtype=np.int32),
                action_offsets=np.zeros(1, dtype=np.int64),
                action_target_ids=np.empty(0, dtype=np.int32),
                action_target_offsets=np.zeros(1, dtype=np.int64),
                action_target_entity_indices=np.empty(0, dtype=np.int32),
                action_target_entity_offsets=np.zeros(1, dtype=np.int64),
                advantages=adv_arr,
                returns=ret_arr,
            )

        state_scalars = np.empty((t_len, 1, STATE_SCALAR_DIM_V2), dtype=np.float32)
        state_ids = np.empty((t_len, 1, STATE_ID_COUNT_V2), dtype=np.int32)

        entity_offsets = np.empty(t_len + 1, dtype=np.int64)
        entity_offsets[0] = 0
        entity_type_chunks: list[np.ndarray] = []
        entity_id_chunks: list[np.ndarray] = []
        entity_scalar_chunks: list[np.ndarray] = []
        entity_cursor = 0

        action_offsets = np.empty(t_len + 1, dtype=np.int64)
        action_offsets[0] = 0
        action_id_chunks: list[np.ndarray] = []
        action_scalar_chunks: list[np.ndarray] = []
        primary_ptr_chunks: list[np.ndarray] = []
        secondary_ptr_chunks: list[np.ndarray] = []
        target_id_chunks: list[np.ndarray] = []
        target_count_chunks: list[np.ndarray] = []
        target_ent_idx_chunks: list[np.ndarray] = []
        target_ent_count_chunks: list[np.ndarray] = []
        action_cursor = 0

        for idx, tr in enumerate(transitions):
            es = tr.encoded_step
            state_scalars[idx, 0] = _read_step_field(es, "state_scalars")
            state_ids[idx, 0] = _read_step_field(es, "state_ids")

            e_types = np.asarray(_read_step_field(es, "entity_types"), dtype=np.int32)
            e_count = int(e_types.shape[0])
            if e_count > 0:
                entity_type_chunks.append(e_types)
                entity_id_chunks.append(
                    np.asarray(_read_step_field(es, "entity_ids"), dtype=np.int32),
                )
                entity_scalar_chunks.append(
                    np.asarray(_read_step_field(es, "entity_scalars"), dtype=np.float32),
                )
            entity_cursor += e_count
            entity_offsets[idx + 1] = entity_cursor

            a_ids = np.asarray(_read_step_field(es, "action_ids"), dtype=np.int32)
            a_count = int(a_ids.shape[0])
            if a_count > 0:
                action_id_chunks.append(a_ids)
                action_scalar_chunks.append(
                    np.asarray(_read_step_field(es, "action_scalars"), dtype=np.float32),
                )
                primary_ptr_chunks.append(
                    np.asarray(
                        _read_step_field(es, "action_target_entity_idx"), dtype=np.int32,
                    ),
                )
                secondary_ptr_chunks.append(
                    np.asarray(
                        _read_step_field(es, "action_secondary_entity_idx"), dtype=np.int32,
                    ),
                )
                v_off = np.asarray(_read_step_field(es, "action_target_offsets"), dtype=np.int64)
                target_count_chunks.append(np.diff(v_off))
                v_ids = np.asarray(_read_step_field(es, "action_target_ids"), dtype=np.int32)
                if v_ids.size > 0:
                    target_id_chunks.append(v_ids)

                e_off = np.asarray(
                    _read_step_field(es, "action_target_entity_offsets"), dtype=np.int64,
                )
                target_ent_count_chunks.append(np.diff(e_off))
                e_idxs = np.asarray(
                    _read_step_field(es, "action_target_entity_indices"), dtype=np.int32,
                )
                if e_idxs.size > 0:
                    target_ent_idx_chunks.append(e_idxs)

            action_cursor += a_count
            action_offsets[idx + 1] = action_cursor

        entities = CsrPool(
            types=(
                np.concatenate(entity_type_chunks)
                if entity_type_chunks
                else np.empty(0, dtype=np.int32)
            ),
            ids=(
                np.concatenate(entity_id_chunks, axis=0)
                if entity_id_chunks
                else np.empty((0, ENTITY_ID_COUNT_V2), dtype=np.int32)
            ),
            scalars=(
                np.concatenate(entity_scalar_chunks, axis=0)
                if entity_scalar_chunks
                else np.empty((0, ENTITY_SCALAR_DIM_V2), dtype=np.float32)
            ),
            offsets=entity_offsets,
        )

        action_target_offsets = np.empty(action_cursor + 1, dtype=np.int64)
        action_target_offsets[0] = 0
        action_target_entity_offsets = np.empty(action_cursor + 1, dtype=np.int64)
        action_target_entity_offsets[0] = 0
        if action_cursor > 0:
            np.cumsum(np.concatenate(target_count_chunks), out=action_target_offsets[1:])
            np.cumsum(
                np.concatenate(target_ent_count_chunks),
                out=action_target_entity_offsets[1:],
            )

        return cls(
            num_steps=t_len,
            num_envs=1,
            state_scalars=state_scalars,
            state_ids=state_ids,
            actions=np.asarray(
                [tr.action_index for tr in transitions], dtype=np.int64,
            ).reshape(t_len, 1),
            log_probs=np.asarray(
                [tr.log_prob for tr in transitions], dtype=np.float32,
            ).reshape(t_len, 1),
            values=np.asarray([tr.value for tr in transitions], dtype=np.float32).reshape(t_len, 1),
            rewards=np.asarray(
                [tr.reward for tr in transitions], dtype=np.float32,
            ).reshape(t_len, 1),
            dones=np.zeros((t_len, 1), dtype=np.bool_),
            truncated=np.zeros((t_len, 1), dtype=np.bool_),
            panicked=np.zeros((t_len, 1), dtype=np.bool_),
            bootstrap_values=np.asarray(
                [tr.bootstrap_value if tr.bootstrap_value is not None else 0.0 for tr in transitions],
                dtype=np.float32,
            ).reshape(t_len, 1),
            is_turn_boundary=np.zeros((t_len, 1), dtype=np.bool_),
            valid_mask=np.ones((t_len, 1), dtype=np.bool_),
            final_values=np.zeros((1,), dtype=np.float32),
            entities=entities,
            action_ids=(
                np.concatenate(action_id_chunks, axis=0)
                if action_id_chunks
                else np.empty((0, ACTION_ID_COUNT), dtype=np.int32)
            ),
            action_scalars=(
                np.concatenate(action_scalar_chunks, axis=0)
                if action_scalar_chunks
                else np.empty((0, ACTION_SCALAR_DIM), dtype=np.float32)
            ),
            action_target_entity_idx=(
                np.concatenate(primary_ptr_chunks)
                if primary_ptr_chunks
                else np.empty(0, dtype=np.int32)
            ),
            action_secondary_entity_idx=(
                np.concatenate(secondary_ptr_chunks)
                if secondary_ptr_chunks
                else np.empty(0, dtype=np.int32)
            ),
            action_offsets=action_offsets,
            action_target_ids=(
                np.concatenate(target_id_chunks)
                if target_id_chunks
                else np.empty(0, dtype=np.int32)
            ),
            action_target_offsets=action_target_offsets,
            action_target_entity_indices=(
                np.concatenate(target_ent_idx_chunks)
                if target_ent_idx_chunks
                else np.empty(0, dtype=np.int32)
            ),
            action_target_entity_offsets=action_target_entity_offsets,
            advantages=adv_arr,
            returns=ret_arr,
        )


class _RolloutBuilder:
    """Step-wise vectorized CSR accumulator for a single (T, N) v2 rollout."""

    def __init__(self, num_steps: int, num_envs: int, state_scalar_dim: int) -> None:
        self.num_steps = num_steps
        self.num_envs = num_envs

        self.state_scalars = np.empty((num_steps, num_envs, state_scalar_dim), dtype=np.float32)
        self.state_ids = np.empty((num_steps, num_envs, STATE_ID_COUNT_V2), dtype=np.int32)
        self.actions = np.empty((num_steps, num_envs), dtype=np.int64)
        self.log_probs = np.empty((num_steps, num_envs), dtype=np.float32)
        self.values = np.empty((num_steps, num_envs), dtype=np.float32)
        self.rewards = np.empty((num_steps, num_envs), dtype=np.float32)
        self.dones = np.empty((num_steps, num_envs), dtype=np.bool_)
        self.truncated = np.empty((num_steps, num_envs), dtype=np.bool_)
        self.panicked = np.empty((num_steps, num_envs), dtype=np.bool_)
        self.bootstrap_values = np.zeros((num_steps, num_envs), dtype=np.float32)
        self.is_turn_boundary = np.ones((num_steps, num_envs), dtype=np.bool_)
        self.valid_mask = np.ones((num_steps, num_envs), dtype=np.bool_)

        self._entity_counts = np.empty((num_steps, num_envs), dtype=np.int32)
        self._entity_type_chunks: list[np.ndarray] = []
        self._entity_id_chunks: list[np.ndarray] = []
        self._entity_scalar_chunks: list[np.ndarray] = []

        self._action_counts = np.empty((num_steps, num_envs), dtype=np.int32)
        self._action_id_chunks: list[np.ndarray] = []
        self._action_scalar_chunks: list[np.ndarray] = []
        self._primary_ptr_chunks: list[np.ndarray] = []
        self._secondary_ptr_chunks: list[np.ndarray] = []
        self._target_count_chunks: list[np.ndarray] = []
        self._target_id_chunks: list[np.ndarray] = []
        self._target_ent_count_chunks: list[np.ndarray] = []
        self._target_ent_idx_chunks: list[np.ndarray] = []

    def record_step(
        self,
        t: int,
        batch_dict: dict[str, Any],
        *,
        actions: np.ndarray,
        log_probs: np.ndarray,
        values: np.ndarray,
        rewards: np.ndarray,
        dones: np.ndarray,
        truncated: np.ndarray,
        panicked: np.ndarray,
        is_turn_boundary: np.ndarray | None,
    ) -> None:
        n = self.num_envs
        self.state_scalars[t] = batch_dict["state_scalars"]
        self.state_ids[t] = batch_dict["state_ids"]
        self.actions[t] = actions
        self.log_probs[t] = log_probs
        self.values[t] = values
        self.rewards[t] = rewards
        self.dones[t] = dones
        self.truncated[t] = truncated
        self.panicked[t] = panicked
        self.is_turn_boundary[t] = True if is_turn_boundary is None else is_turn_boundary

        # Compact unified entity sequence via vectorized NumPy boolean masking
        ec = batch_dict["entity_counts"]
        self._entity_counts[t] = ec
        max_e = int(batch_dict.get("max_entities", batch_dict["entity_types"].shape[1]))
        if max_e > 0:
            e_mask = np.arange(max_e, dtype=np.int32)[None, :] < ec[:, None]
            compact_e_types = batch_dict["entity_types"][e_mask]
            if compact_e_types.size > 0:
                self._entity_type_chunks.append(compact_e_types.astype(np.int32, copy=False))
                self._entity_id_chunks.append(
                    batch_dict["entity_ids"][e_mask].astype(np.int32, copy=False),
                )
                self._entity_scalar_chunks.append(
                    batch_dict["entity_scalars"][e_mask].astype(np.float32, copy=False),
                )

        # Compact legal actions + entity pointers + nested CSR targets
        ac = batch_dict["action_counts"]
        self._action_counts[t] = ac
        max_m = int(batch_dict.get("max_actions", ac.max() if ac.size else 0))
        if max_m == 0:
            return
        a_mask = np.arange(max_m, dtype=np.int32)[None, :] < ac[:, None]
        compact_a_ids = batch_dict["action_ids"].reshape(n, max_m, ACTION_ID_COUNT)[a_mask]
        compact_a_sc = batch_dict["action_scalars"].reshape(n, max_m, ACTION_SCALAR_DIM)[a_mask]
        compact_pri = batch_dict["action_target_entity_idx"].reshape(n, max_m)[a_mask]
        compact_sec = batch_dict["action_secondary_entity_idx"].reshape(n, max_m)[a_mask]
        k_act = int(compact_a_ids.shape[0])
        if k_act > 0:
            self._action_id_chunks.append(compact_a_ids.astype(np.int32, copy=False))
            self._action_scalar_chunks.append(compact_a_sc.astype(np.float32, copy=False))
            self._primary_ptr_chunks.append(compact_pri.astype(np.int32, copy=False))
            self._secondary_ptr_chunks.append(compact_sec.astype(np.int32, copy=False))

        _compact_nested_action_csr(
            batch_dict.get("action_target_ids"),
            batch_dict.get("action_target_offsets"),
            n,
            max_m,
            a_mask,
            k_act,
            self._target_count_chunks,
            self._target_id_chunks,
        )
        _compact_nested_action_csr(
            batch_dict.get("action_target_entity_indices"),
            batch_dict.get("action_target_entity_offsets"),
            n,
            max_m,
            a_mask,
            k_act,
            self._target_ent_count_chunks,
            self._target_ent_idx_chunks,
        )

    def build(self, final_values: np.ndarray) -> RolloutBatch:
        b = self.num_steps * self.num_envs
        entity_offsets = np.empty(b + 1, dtype=np.int64)
        entity_offsets[0] = 0
        np.cumsum(self._entity_counts.reshape(-1), dtype=np.int64, out=entity_offsets[1:])

        entities = CsrPool(
            types=(
                np.concatenate(self._entity_type_chunks)
                if self._entity_type_chunks
                else np.empty(0, dtype=np.int32)
            ),
            ids=(
                np.concatenate(self._entity_id_chunks, axis=0)
                if self._entity_id_chunks
                else np.empty((0, ENTITY_ID_COUNT_V2), dtype=np.int32)
            ),
            scalars=(
                np.concatenate(self._entity_scalar_chunks, axis=0)
                if self._entity_scalar_chunks
                else np.empty((0, ENTITY_SCALAR_DIM_V2), dtype=np.float32)
            ),
            offsets=entity_offsets,
        )

        action_offsets = np.empty(b + 1, dtype=np.int64)
        action_offsets[0] = 0
        np.cumsum(self._action_counts.reshape(-1), dtype=np.int64, out=action_offsets[1:])
        total_actions = int(action_offsets[-1])

        action_target_offsets = np.empty(total_actions + 1, dtype=np.int64)
        action_target_offsets[0] = 0
        action_target_entity_offsets = np.empty(total_actions + 1, dtype=np.int64)
        action_target_entity_offsets[0] = 0
        if total_actions > 0:
            np.cumsum(
                np.concatenate(self._target_count_chunks),
                dtype=np.int64,
                out=action_target_offsets[1:],
            )
            np.cumsum(
                np.concatenate(self._target_ent_count_chunks),
                dtype=np.int64,
                out=action_target_entity_offsets[1:],
            )

        return RolloutBatch(
            num_steps=self.num_steps,
            num_envs=self.num_envs,
            state_scalars=self.state_scalars,
            state_ids=self.state_ids,
            actions=self.actions,
            log_probs=self.log_probs,
            values=self.values,
            rewards=self.rewards,
            dones=self.dones,
            truncated=self.truncated,
            panicked=self.panicked,
            bootstrap_values=self.bootstrap_values,
            is_turn_boundary=self.is_turn_boundary,
            valid_mask=self.valid_mask,
            final_values=np.asarray(final_values, dtype=np.float32),
            entities=entities,
            action_ids=(
                np.concatenate(self._action_id_chunks, axis=0)
                if self._action_id_chunks
                else np.empty((0, ACTION_ID_COUNT), dtype=np.int32)
            ),
            action_scalars=(
                np.concatenate(self._action_scalar_chunks, axis=0)
                if self._action_scalar_chunks
                else np.empty((0, ACTION_SCALAR_DIM), dtype=np.float32)
            ),
            action_target_entity_idx=(
                np.concatenate(self._primary_ptr_chunks)
                if self._primary_ptr_chunks
                else np.empty(0, dtype=np.int32)
            ),
            action_secondary_entity_idx=(
                np.concatenate(self._secondary_ptr_chunks)
                if self._secondary_ptr_chunks
                else np.empty(0, dtype=np.int32)
            ),
            action_offsets=action_offsets,
            action_target_ids=(
                np.concatenate(self._target_id_chunks)
                if self._target_id_chunks
                else np.empty(0, dtype=np.int32)
            ),
            action_target_offsets=action_target_offsets,
            action_target_entity_indices=(
                np.concatenate(self._target_ent_idx_chunks)
                if self._target_ent_idx_chunks
                else np.empty(0, dtype=np.int32)
            ),
            action_target_entity_offsets=action_target_entity_offsets,
        )


@dataclass(frozen=True)
class CompletedEpisodeMeta:
    """Metadata for a completed episode: seed, hero, reward breakdown, and replay trace."""

    seed: int
    action_indices: list[int]
    truncated: bool = False  # True for any artificial cutoff (early or hard limit)
    termination_cause: str = TERMINATION_NATURAL_END
    scenario_end_triggered: bool = False  # True if scenario end condition was met (e.g. city revealed)
    total_fame_delta: int = 0  # Cumulative fame gained during the episode
    tiles_explored: int = 0  # Number of new tiles revealed during the episode
    reward_breakdown: RewardBreakdown = field(default_factory=RewardBreakdown)
    total_wounds: int = 0  # Total wounds gained during the episode
    combats_entered: int = 0  # Number of combats entered during the episode
    turns_resting: int = 0  # Number of turns spent resting
    total_achievement_delta: int = 0  # Cumulative achievement score change (excluding wounds)
    game_score: int = 0  # Official Mage Knight game score (fame + all achievements)
    achievement_breakdown: dict[str, int] | None = None  # Per-category base points
    hero: str = ""  # Snake-case hero name for this episode
    cities_conquered: int = 0  # Number of cities conquered during the episode
    steps: int = 0  # Total steps taken in the episode
    total_reward: float = 0.0  # Total raw shaped reward across the episode


def _vec_env_heroes(vec_env: Any, num_envs: int) -> list[str]:
    if hasattr(vec_env, "heroes"):
        return [str(h) for h in vec_env.heroes()]
    return [""] * num_envs


@dataclass
class EpisodeTracker:
    """Metadata-only per-env episode state persisted across fixed-horizon rollouts."""

    seeds: list[int] = field(default_factory=list)
    heroes: list[str] = field(default_factory=list)
    action_indices: list[list[int]] = field(default_factory=list)
    reward_accumulators: list[EpisodeRewardAccumulator] = field(default_factory=list)
    episode_rewards: list[float] = field(default_factory=list)
    combats_entered: list[int] = field(default_factory=list)
    prev_in_combat: list[bool] = field(default_factory=list)
    turns_resting: list[int] = field(default_factory=list)
    cached_batch: dict[str, Any] | None = None
    _initialized: bool = False

    def ensure_initialized(self, vec_env: Any) -> None:
        num_envs = int(vec_env.num_envs())
        if self._initialized:
            if len(self.seeds) != num_envs:
                raise ValueError(
                    f"EpisodeTracker initialized for {len(self.seeds)} envs, "
                    f"got vec_env with {num_envs}"
                )
            return
        current_seeds = vec_env.seeds()
        current_heroes = _vec_env_heroes(vec_env, num_envs)
        self.seeds = [int(current_seeds[i]) for i in range(num_envs)]
        self.heroes = list(current_heroes)
        self.action_indices = [[] for _ in range(num_envs)]
        self.reward_accumulators = [EpisodeRewardAccumulator() for _ in range(num_envs)]
        self.episode_rewards = [0.0] * num_envs
        self.combats_entered = [0] * num_envs
        self.prev_in_combat = [False] * num_envs
        self.turns_resting = [0] * num_envs
        self._initialized = True

    def reset_env(self, env_idx: int, *, new_seed: int, new_hero: str) -> None:
        """Reset per-episode tracking for one environment slot after completion/panic."""
        self.seeds[env_idx] = new_seed
        self.heroes[env_idx] = new_hero
        self.action_indices[env_idx] = []
        self.reward_accumulators[env_idx].reset()
        self.episode_rewards[env_idx] = 0.0
        self.combats_entered[env_idx] = 0
        self.prev_in_combat[env_idx] = False
        self.turns_resting[env_idx] = 0


@dataclass(frozen=True)
class RolloutPhaseTimings:
    """Wall-clock phase breakdown (in seconds) for a fixed-horizon rollout."""

    encode_s: float = 0.0
    choose_actions_s: float = 0.0
    step_s: float = 0.0
    bootstrap_s: float = 0.0
    reward_loop_s: float = 0.0
    record_step_s: float = 0.0
    final_value_s: float = 0.0
    total_s: float = 0.0


@dataclass
class CollectionResult:
    """Result from collect_fixed_horizon_rollout."""

    batch: RolloutBatch
    total_steps: int
    total_episodes: int
    panicked_episodes: int
    episode_metas: list[CompletedEpisodeMeta] = field(default_factory=list)
    failed_episode_metas: list[CompletedEpisodeMeta] = field(default_factory=list)
    phase_timings: RolloutPhaseTimings | None = None


def collect_fixed_horizon_rollout(
    vec_env: Any,
    policy: ReinforcePolicy,
    reward_config: RewardConfig,
    rollout_steps: int,
    tracker: EpisodeTracker | None = None,
    *,
    gamma_intra: float | None = None,
) -> CollectionResult:
    """Collect a fixed-horizon (T x N) CSR rollout across vectorized environments.

    Executes exactly ``rollout_steps`` batched environment steps across all
    ``N`` environments, caching the post-horizon encoded batch on ``tracker``
    so step 0 of the next rollout reuses it without a redundant Rust encode.
    """
    if rollout_steps < 1:
        raise ValueError(f"rollout_steps must be >= 1, got {rollout_steps}")
    if gamma_intra is not None and not (0.0 < gamma_intra <= 1.0):
        raise ValueError(f"gamma_intra must be in (0, 1], got {gamma_intra}")

    num_envs = int(vec_env.num_envs())
    if tracker is None:
        tracker = EpisodeTracker()
    tracker.ensure_initialized(vec_env)

    completed_metas: list[CompletedEpisodeMeta] = []
    failed_metas: list[CompletedEpisodeMeta] = []
    panicked_count = 0
    ep_start_in_rollout = [0] * num_envs
    builder: _RolloutBuilder | None = None

    rollout_t0 = time.perf_counter()
    encode_s = 0.0
    choose_actions_s = 0.0
    step_s = 0.0
    bootstrap_s = 0.0
    reward_loop_s = 0.0
    record_step_s = 0.0

    for t in range(rollout_steps):
        if t == 0 and tracker.cached_batch is not None:
            batch_dict = tracker.cached_batch
            tracker.cached_batch = None
        else:
            t_enc = time.perf_counter()
            batch_dict = vec_env.encode_batch()
            encode_s += time.perf_counter() - t_enc

        if builder is None:
            state_scalar_dim = int(batch_dict["state_scalars"].shape[1])
            builder = _RolloutBuilder(rollout_steps, num_envs, state_scalar_dim)

        if "action_counts" in batch_dict:
            zero_envs = np.flatnonzero(batch_dict["action_counts"] == 0)
            if zero_envs.size > 0:
                i = int(zero_envs[0])
                seed = tracker.seeds[i]
                step = len(tracker.action_indices[i])
                raise RuntimeError(
                    f"Engine bug: env {i} has 0 legal actions at step {step}. "
                    f"seed={seed}. Check training/crashes/crash_{seed}_*_actions.json "
                    f"for the full LegalAction replay sequence."
                )

        t_act = time.perf_counter()
        actions, log_probs, values = policy.choose_actions_batch(batch_dict)
        choose_actions_s += time.perf_counter() - t_act

        t_step = time.perf_counter()
        step_result = vec_env.step_batch(actions)
        step_s += time.perf_counter() - t_step

        dones = step_result["dones"]
        panicked = step_result["panicked"]
        truncated_flags = step_result["truncated"]

        t_boot = time.perf_counter()
        bootstrap_batch = step_result["bootstrap_batch"]
        expected_bootstrap = set(
            int(idx) for idx in np.flatnonzero(dones & truncated_flags & ~panicked)
        )
        if bootstrap_batch is not None:
            bootstrap_vals = policy.evaluate_values_batch(bootstrap_batch)
            bootstrap_indices = np.asarray(step_result["bootstrap_indices"], dtype=np.int64)
            covered = set(int(idx) for idx in bootstrap_indices.tolist())
            if not expected_bootstrap.issubset(covered):
                missing = sorted(expected_bootstrap - covered)
                raise ValueError(
                    f"truncated episode is missing its post-step bootstrap value for env(s): {missing}"
                )
            builder.bootstrap_values[t, bootstrap_indices] = bootstrap_vals
        elif expected_bootstrap:
            raise ValueError(
                "truncated episode is missing its post-step bootstrap value for env(s): "
                f"{sorted(expected_bootstrap)}"
            )
        bootstrap_s += time.perf_counter() - t_boot

        t_rew = time.perf_counter()

        fame_deltas = step_result["fame_deltas"]
        final_fames = step_result["fames"]
        termination_causes = step_result["termination_causes"]
        scenario_flags = step_result["scenario_end_triggered"]
        new_hexes = step_result["new_hexes"]
        wound_deltas = step_result["wound_deltas"]
        non_wound_hand_sizes = step_result["non_wound_hand_sizes"]
        new_tiles = step_result["new_tiles"]
        wasted_move_pts = step_result["wasted_move_points"]
        backtrack = step_result["backtrack_moves"]
        wound_counts = step_result["wound_counts"]
        total_card_counts = step_result["total_card_counts"]
        in_combat_flags = step_result["in_combat"]
        rested_turns_step = step_result["rested_turns"]
        achievement_deltas = step_result["achievement_deltas"]
        game_scores = step_result["game_scores"]
        achievement_categories = step_result["achievement_categories"]
        applied_actions = step_result["applied_actions"]
        is_turn_boundary = step_result.get("is_turn_boundary")
        cities_conquered = step_result.get("cities_conquered")
        game_score_deltas = step_result.get("game_score_deltas")
        objective_score_deltas = step_result.get("objective_score_deltas")

        has_done = bool(np.any(dones))
        new_seeds = vec_env.seeds() if has_done else None
        new_heroes = _vec_env_heroes(vec_env, num_envs) if has_done else None
        step_rewards = np.empty(num_envs, dtype=np.float32)

        for i in range(num_envs):
            acc = tracker.reward_accumulators[i]
            step_gamma = (
                policy.config.gamma
                if gamma_intra is None
                or is_turn_boundary is None
                or bool(is_turn_boundary[i])
                else gamma_intra
            )
            reward = acc.record_step(
                reward_config,
                step_gamma,
                StepRewardSignals(
                    fame_delta=int(fame_deltas[i]),
                    new_hexes=int(new_hexes[i]),
                    wound_delta=int(wound_deltas[i]),
                    wasted_move_points=int(wasted_move_pts[i]),
                    backtrack_moves=int(backtrack[i]),
                    full_deck_wound_count=int(wound_counts[i]),
                    full_deck_card_count=int(total_card_counts[i]),
                    achievement_delta=int(achievement_deltas[i]),
                    new_tiles=int(new_tiles[i]),
                    scenario_end_triggered=bool(scenario_flags[i]),
                    game_score_delta=(
                        int(game_score_deltas[i]) if game_score_deltas is not None else 0
                    ),
                    objective_score_delta=(
                        int(objective_score_deltas[i])
                        if objective_score_deltas is not None
                        else 0
                    ),
                ),
            )

            currently_in_combat = bool(in_combat_flags[i])
            if currently_in_combat and not tracker.prev_in_combat[i]:
                tracker.combats_entered[i] += 1
            tracker.prev_in_combat[i] = currently_in_combat

            if rested_turns_step[i] > 0:
                tracker.turns_resting[i] += int(rested_turns_step[i])

            tracker.action_indices[i].append(int(applied_actions[i]))
            tracker.episode_rewards[i] += reward

            if dones[i]:
                assert new_seeds is not None and new_heroes is not None
                termination_cause = termination_cause_name(int(termination_causes[i]))
                conquered = int(cities_conquered[i]) if cities_conquered is not None else 0
                if panicked[i]:
                    panicked_count += 1
                    builder.valid_mask[ep_start_in_rollout[i] : t + 1, i] = False
                    ep_start_in_rollout[i] = t + 1
                    step_rewards[i] = 0.0
                    failed_metas.append(CompletedEpisodeMeta(
                        seed=tracker.seeds[i],
                        action_indices=list(tracker.action_indices[i]),
                        truncated=False,
                        termination_cause=termination_cause,
                        hero=tracker.heroes[i],
                        cities_conquered=conquered,
                        steps=len(tracker.action_indices[i]),
                        total_reward=0.0,
                    ))
                    tracker.reset_env(
                        i,
                        new_seed=int(new_seeds[i]),
                        new_hero=new_heroes[i],
                    )
                    continue

                is_truncated = bool(truncated_flags[i])
                terminal = acc.record_terminal(
                    reward_config,
                    termination_cause,
                    final_fame=int(final_fames[i]),
                    non_wound_hand_size=int(non_wound_hand_sizes[i]),
                )
                reward += terminal
                tracker.episode_rewards[i] += terminal
                step_rewards[i] = reward
                ep_start_in_rollout[i] = t + 1

                completed_metas.append(CompletedEpisodeMeta(
                    seed=tracker.seeds[i],
                    action_indices=list(tracker.action_indices[i]),
                    truncated=is_truncated,
                    termination_cause=termination_cause,
                    scenario_end_triggered=acc.scenario_end_triggered,
                    total_fame_delta=acc.total_fame_delta,
                    tiles_explored=acc.tiles_explored,
                    reward_breakdown=acc.breakdown(),
                    total_wounds=acc.total_wounds,
                    combats_entered=tracker.combats_entered[i],
                    turns_resting=tracker.turns_resting[i],
                    total_achievement_delta=acc.total_achievement_delta,
                    game_score=int(game_scores[i]),
                    achievement_breakdown={
                        "knowledge": int(achievement_categories[i][0]),
                        "loot": int(achievement_categories[i][1]),
                        "leader": int(achievement_categories[i][2]),
                        "conqueror": int(achievement_categories[i][3]),
                        "adventurer": int(achievement_categories[i][4]),
                        "beating": int(achievement_categories[i][5]),
                    },
                    hero=tracker.heroes[i],
                    cities_conquered=conquered,
                    steps=len(tracker.action_indices[i]),
                    total_reward=tracker.episode_rewards[i],
                ))
                tracker.reset_env(
                    i,
                    new_seed=int(new_seeds[i]),
                    new_hero=new_heroes[i],
                )
            else:
                step_rewards[i] = reward
        reward_loop_s += time.perf_counter() - t_rew

        t_rec = time.perf_counter()
        builder.record_step(
            t,
            batch_dict,
            actions=actions,
            log_probs=log_probs,
            values=values,
            rewards=step_rewards,
            dones=dones,
            truncated=truncated_flags,
            panicked=panicked,
            is_turn_boundary=is_turn_boundary,
        )
        record_step_s += time.perf_counter() - t_rec

    assert builder is not None
    t_enc = time.perf_counter()
    final_batch = vec_env.encode_batch()
    encode_s += time.perf_counter() - t_enc

    t_fv = time.perf_counter()
    final_values = policy.evaluate_values_batch(final_batch)
    final_value_s = time.perf_counter() - t_fv
    tracker.cached_batch = final_batch

    t_rec = time.perf_counter()
    rollout_batch = builder.build(final_values)
    record_step_s += time.perf_counter() - t_rec

    total_s = time.perf_counter() - rollout_t0
    return CollectionResult(
        batch=rollout_batch,
        total_steps=rollout_steps * num_envs,
        total_episodes=len(completed_metas),
        panicked_episodes=panicked_count,
        episode_metas=completed_metas,
        failed_episode_metas=failed_metas,
        phase_timings=RolloutPhaseTimings(
            encode_s=encode_s,
            choose_actions_s=choose_actions_s,
            step_s=step_s,
            bootstrap_s=bootstrap_s,
            reward_loop_s=reward_loop_s,
            record_step_s=record_step_s,
            final_value_s=final_value_s,
            total_s=total_s,
        ),
    )


def compute_gae_matrix(
    batch: RolloutBatch,
    gamma: float,
    gae_lambda: float,
    *,
    rewards: np.ndarray | None = None,
    gamma_intra: float | None = None,
) -> tuple[np.ndarray, np.ndarray]:
    """Vectorized GAE over a (T, N) RolloutBatch with exact horizon & truncation semantics."""
    advantages, returns = compute_gae_arrays(
        rewards=batch.rewards if rewards is None else rewards,
        values=batch.values,
        dones=batch.dones,
        truncated=batch.truncated,
        panicked=batch.panicked,
        bootstrap_values=batch.bootstrap_values,
        final_values=batch.final_values,
        valid_mask=batch.valid_mask,
        gamma=gamma,
        gae_lambda=gae_lambda,
        is_turn_boundary=batch.is_turn_boundary if gamma_intra is not None else None,
        gamma_intra=gamma_intra,
    )
    return advantages.astype(np.float32), returns.astype(np.float32)
