"""Fixed-horizon vectorized rollout collector with flat CSR tensor storage.

Runs N parallel games for a fixed horizon of T steps via PyVecEnv, packing
variable-length entity pools and legal actions into contiguous CSR arrays
(zero per-env Python extraction loops, zero `.tolist()` conversions) and
computing vectorized horizon-bootstrapped GAE.
"""

from __future__ import annotations

from dataclasses import dataclass, field
import logging
from typing import Any

import numpy as np
import torch

from ... import termination_codes
from .features import (
    ACTION_SCALAR_DIM,
    COMBAT_ENEMY_SCALAR_DIM,
    HEX_SCALAR_DIM,
    MAP_ENEMY_SCALAR_DIM,
    SITE_SCALAR_DIM,
    STATE_SCALAR_DIM,
    UNIT_SCALAR_DIM,
)
from .policy_gradient import ReinforcePolicy, Transition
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


@dataclass(frozen=True)
class _PoolSpec:
    name: str
    ids_key: str
    counts_key: str
    scalars_key: str | None
    scalar_dim: int
    sf_ids_attr: str
    sf_scalars_attr: str | None


_POOL_SPECS: tuple[_PoolSpec, ...] = (
    _PoolSpec("hand", "hand_card_ids", "hand_counts", None, 0, "hand_card_ids", None),
    _PoolSpec("deck", "deck_card_ids", "deck_counts", None, 0, "deck_card_ids", None),
    _PoolSpec("discard", "discard_card_ids", "discard_counts", None, 0, "discard_card_ids", None),
    _PoolSpec(
        "unit", "unit_ids", "unit_counts", "unit_scalars",
        UNIT_SCALAR_DIM, "unit_ids", "unit_scalars",
    ),
    _PoolSpec(
        "combat_enemy", "combat_enemy_ids", "combat_enemy_counts", "combat_enemy_scalars",
        COMBAT_ENEMY_SCALAR_DIM, "combat_enemy_ids", "combat_enemy_scalars",
    ),
    _PoolSpec("skill", "skill_ids", "skill_counts", None, 0, "skill_ids", None),
    _PoolSpec(
        "visible_site", "visible_site_ids", "visible_site_counts", "visible_site_scalars",
        SITE_SCALAR_DIM, "visible_site_ids", "visible_site_scalars",
    ),
    _PoolSpec(
        "map_enemy", "map_enemy_ids", "map_enemy_counts", "map_enemy_scalars",
        MAP_ENEMY_SCALAR_DIM, "map_enemy_ids", "map_enemy_scalars",
    ),
    _PoolSpec(
        "revealed_hex", "revealed_hex_terrain_ids", "revealed_hex_counts", "revealed_hex_scalars",
        HEX_SCALAR_DIM, "revealed_hex_terrain_ids", "revealed_hex_scalars",
    ),
)


@dataclass
class CsrPool:
    """Contiguous CSR storage for one variable-length entity pool."""

    ids: np.ndarray  # (Total,) int32
    offsets: np.ndarray  # (B + 1,) int64
    scalars: np.ndarray | None = None  # (Total, D) float32 or None
    scalar_dim: int = 0

    def __post_init__(self) -> None:
        self.ids = np.ascontiguousarray(self.ids, dtype=np.int32)
        self.offsets = np.ascontiguousarray(self.offsets, dtype=np.int64)
        if self.scalars is not None:
            self.scalars = np.ascontiguousarray(self.scalars, dtype=np.float32)

    @property
    def nbytes(self) -> int:
        total = self.ids.nbytes + self.offsets.nbytes
        if self.scalars is not None:
            total += self.scalars.nbytes
        return total


def _gather_csr_pool(
    flat_ids: torch.Tensor,
    flat_scalars: torch.Tensor | None,
    offsets: torch.Tensor,
    indices: torch.Tensor,
    scalar_dim: int,
    device: torch.device,
) -> tuple[torch.Tensor, torch.Tensor, torch.Tensor | None]:
    """Gather a dense mini-batch from flat CSR arrays via pure vectorized indexing."""
    bs = int(indices.shape[0])
    starts = offsets[indices]
    ends = offsets[indices + 1]
    counts = ends - starts
    max_l = int(counts.max().item()) if bs > 0 else 0

    if max_l == 0:
        padded_ids = torch.zeros((bs, 1), dtype=torch.long, device=device)
        counts_dev = torch.zeros((bs,), dtype=torch.long, device=device)
        padded_sc = (
            torch.zeros((bs, 1, scalar_dim), dtype=torch.float32, device=device)
            if flat_scalars is not None
            else None
        )
        return padded_ids, counts_dev, padded_sc

    col = torch.arange(max_l, dtype=torch.long)
    valid = col.unsqueeze(0) < counts.unsqueeze(1)
    # Clamp padded indices into [0, len(flat_ids) - 1] before masking to zero;
    # max_l > 0 guarantees flat_ids.shape[0] >= 1.
    gather_idx = (starts.unsqueeze(1) + col.unsqueeze(0)).clamp(max=flat_ids.shape[0] - 1)

    gathered_ids = flat_ids[gather_idx].to(dtype=torch.long).masked_fill(~valid, 0)
    padded_sc: torch.Tensor | None = None
    if flat_scalars is not None:
        gathered_sc = flat_scalars[gather_idx].masked_fill(~valid.unsqueeze(-1), 0.0)
        padded_sc = gathered_sc.to(device=device, non_blocking=True)

    return (
        gathered_ids.to(device=device, non_blocking=True),
        counts.to(device=device, non_blocking=True),
        padded_sc,
    )


@dataclass
class RolloutBatch:
    """Fixed-horizon (T, N) rollout storage with flat CSR entity & action pools.

    WHY: Worst-case Mage Knight branching factors (>150 actions) are ~10x the mean
    (~18). Packing variable-length entity pools and legal actions into contiguous
    CSR arrays keeps a 128x128 Solo Conquest rollout around ~100 MB instead of
    800+ MB of dense padding, while allowing vectorized mini-batch gather into
    the exact dict schema expected by ``forward_batch``.
    """

    num_steps: int
    num_envs: int

    # Fixed-shape contiguous (T, N, ...) arrays
    state_scalars: np.ndarray     # (T, N, STATE_SCALAR_DIM) float32
    state_ids: np.ndarray         # (T, N, 3) int32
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

    # Variable-length CSR entity pools (all 9 pools keyed by _PoolSpec.name)
    pools: dict[str, CsrPool]

    # Variable-length legal actions + nested multi-target enemy IDs (2-level CSR)
    action_ids: np.ndarray             # (TotalActions, 6) int32
    action_scalars: np.ndarray         # (TotalActions, ACTION_SCALAR_DIM) float32
    action_offsets: np.ndarray         # (B + 1,) int64
    action_target_ids: np.ndarray      # (TotalTargets,) int32
    action_target_offsets: np.ndarray  # (TotalActions + 1,) int64

    # Optional precomputed GAE outputs (e.g. from from_transitions)
    advantages: np.ndarray | None = None
    returns: np.ndarray | None = None

    # Cached zero-copy CPU tensor views for fast repeated mini-batch slicing
    _state_scalars_t: torch.Tensor = field(init=False, repr=False)
    _state_ids_t: torch.Tensor = field(init=False, repr=False)
    _pool_tensors: dict[str, tuple[torch.Tensor, torch.Tensor, torch.Tensor | None]] = field(
        init=False, repr=False,
    )
    _action_ids_t: torch.Tensor = field(init=False, repr=False)
    _action_scalars_t: torch.Tensor = field(init=False, repr=False)
    _action_offsets_t: torch.Tensor = field(init=False, repr=False)
    _action_target_ids_t: torch.Tensor = field(init=False, repr=False)
    _action_target_offsets_t: torch.Tensor = field(init=False, repr=False)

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
        self.action_ids = np.ascontiguousarray(self.action_ids, dtype=np.int32)
        self.action_scalars = np.ascontiguousarray(self.action_scalars, dtype=np.float32)
        self.action_offsets = np.ascontiguousarray(self.action_offsets, dtype=np.int64)
        self.action_target_ids = np.ascontiguousarray(self.action_target_ids, dtype=np.int32)
        self.action_target_offsets = np.ascontiguousarray(self.action_target_offsets, dtype=np.int64)
        if self.advantages is not None:
            self.advantages = np.ascontiguousarray(self.advantages, dtype=np.float32)
        if self.returns is not None:
            self.returns = np.ascontiguousarray(self.returns, dtype=np.float32)

        b = self.num_steps * self.num_envs
        scalar_dim = self.state_scalars.shape[-1] if self.state_scalars.ndim >= 1 else STATE_SCALAR_DIM
        self._state_scalars_t = torch.from_numpy(self.state_scalars.reshape(b, scalar_dim))
        self._state_ids_t = torch.from_numpy(self.state_ids.reshape(b, 3))
        self._pool_tensors = {
            spec.name: (
                torch.from_numpy(self.pools[spec.name].ids),
                torch.from_numpy(self.pools[spec.name].offsets),
                (
                    torch.from_numpy(self.pools[spec.name].scalars)
                    if self.pools[spec.name].scalars is not None
                    else None
                ),
            )
            for spec in _POOL_SPECS
        }
        self._action_ids_t = torch.from_numpy(self.action_ids)
        self._action_scalars_t = torch.from_numpy(self.action_scalars)
        self._action_offsets_t = torch.from_numpy(self.action_offsets)
        self._action_target_ids_t = torch.from_numpy(self.action_target_ids)
        self._action_target_offsets_t = torch.from_numpy(self.action_target_offsets)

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
            + self.action_ids.nbytes
            + self.action_scalars.nbytes
            + self.action_offsets.nbytes
            + self.action_target_ids.nbytes
            + self.action_target_offsets.nbytes
            + sum(pool.nbytes for pool in self.pools.values())
        )
        if self.advantages is not None:
            total += self.advantages.nbytes
        if self.returns is not None:
            total += self.returns.nbytes
        return total

    def slice_minibatch(
        self,
        indices: torch.Tensor,
        device: torch.device,
    ) -> dict[str, Any]:
        """Gather a dense mini-batch dict matching ``forward_batch``'s exact schema."""
        idx = indices.detach().to(device="cpu", dtype=torch.long)
        bs = int(idx.shape[0])

        batch: dict[str, Any] = {
            "state_scalars": self._state_scalars_t[idx].to(
                device=device, dtype=torch.float32, non_blocking=True,
            ),
            "state_ids": self._state_ids_t[idx].to(
                device=device, dtype=torch.long, non_blocking=True,
            ),
        }

        for spec in _POOL_SPECS:
            flat_ids, offsets, flat_scalars = self._pool_tensors[spec.name]
            ids_dev, counts_dev, scalars_dev = _gather_csr_pool(
                flat_ids, flat_scalars, offsets, idx, spec.scalar_dim, device,
            )
            batch[spec.ids_key] = ids_dev
            batch[spec.counts_key] = counts_dev
            if spec.scalars_key is not None:
                assert scalars_dev is not None
                batch[spec.scalars_key] = scalars_dev.reshape(
                    bs * ids_dev.shape[1], spec.scalar_dim,
                )

        # Gather legal actions + nested action_target_ids
        a_starts = self._action_offsets_t[idx]
        a_ends = self._action_offsets_t[idx + 1]
        a_counts = a_ends - a_starts
        max_m = int(a_counts.max().item()) if bs > 0 else 0

        if max_m == 0:
            batch["action_ids"] = torch.zeros((bs, 6), dtype=torch.long, device=device)
            batch["action_scalars"] = torch.zeros(
                (bs, ACTION_SCALAR_DIM), dtype=torch.float32, device=device,
            )
            batch["action_counts"] = torch.zeros((bs,), dtype=torch.long, device=device)
            batch["action_target_offsets"] = torch.zeros(
                (bs * 2,), dtype=torch.long, device=device,
            )
            batch["action_target_ids"] = torch.empty((0,), dtype=torch.long, device=device)
            batch["max_actions"] = 1
            return batch

        col = torch.arange(max_m, dtype=torch.long)
        a_valid = col.unsqueeze(0) < a_counts.unsqueeze(1)
        a_gather = (a_starts.unsqueeze(1) + col.unsqueeze(0)).clamp(
            max=self._action_ids_t.shape[0] - 1,
        )

        mb_action_ids = (
            self._action_ids_t[a_gather]
            .to(dtype=torch.long)
            .masked_fill(~a_valid.unsqueeze(-1), 0)
            .reshape(bs * max_m, 6)
        )
        mb_action_scalars = (
            self._action_scalars_t[a_gather]
            .masked_fill(~a_valid.unsqueeze(-1), 0.0)
            .reshape(bs * max_m, ACTION_SCALAR_DIM)
        )

        if self._action_target_ids_t.numel() == 0:
            mb_target_offsets = torch.zeros(
                (bs * (max_m + 1),), dtype=torch.long, device=device,
            )
            mb_target_ids = torch.empty((0,), dtype=torch.long, device=device)
        else:
            t_starts = self._action_target_offsets_t[a_gather]
            t_ends = self._action_target_offsets_t[a_gather + 1]
            t_counts = torch.where(a_valid, t_ends - t_starts, torch.zeros_like(t_starts))
            t_counts_flat = t_counts.reshape(-1)
            total_mb_targets = int(t_counts_flat.sum().item())
            if total_mb_targets == 0:
                mb_target_offsets = torch.zeros(
                    (bs * (max_m + 1),), dtype=torch.long, device=device,
                )
                mb_target_ids = torch.empty((0,), dtype=torch.long, device=device)
            else:
                cum_flat = t_counts_flat.cumsum(0)
                start_flat = cum_flat - t_counts_flat
                start_2d = start_flat.view(bs, max_m)
                end_2d = cum_flat.view(bs, max_m)
                mb_target_offsets_2d = torch.cat([start_2d, end_2d[:, -1:]], dim=1)

                slot_idx = torch.repeat_interleave(
                    torch.arange(bs * max_m, dtype=torch.long),
                    t_counts_flat,
                )
                local_pos = torch.arange(total_mb_targets, dtype=torch.long) - start_flat[slot_idx]
                src_starts = t_starts.reshape(-1)[slot_idx]
                mb_target_ids_cpu = self._action_target_ids_t[src_starts + local_pos].to(
                    dtype=torch.long,
                )
                mb_target_offsets = mb_target_offsets_2d.reshape(-1).to(
                    device=device, non_blocking=True,
                )
                mb_target_ids = mb_target_ids_cpu.to(device=device, non_blocking=True)

        batch["action_ids"] = mb_action_ids.to(device=device, non_blocking=True)
        batch["action_scalars"] = mb_action_scalars.to(device=device, non_blocking=True)
        batch["action_counts"] = a_counts.to(device=device, non_blocking=True)
        batch["action_target_offsets"] = mb_target_offsets
        batch["action_target_ids"] = mb_target_ids
        batch["max_actions"] = max_m
        return batch

    @classmethod
    def from_transitions(
        cls,
        transitions: list[Transition],
        advantages: list[float] | np.ndarray,
        returns: list[float] | np.ndarray,
    ) -> RolloutBatch:
        """Pack legacy ``list[Transition]`` into a (T, 1) CSR ``RolloutBatch``."""
        t_len = len(transitions)
        adv_arr = np.asarray(advantages, dtype=np.float32).reshape(t_len, 1)
        ret_arr = np.asarray(returns, dtype=np.float32).reshape(t_len, 1)

        if t_len == 0:
            empty_pools = {
                spec.name: CsrPool(
                    ids=np.empty(0, dtype=np.int32),
                    offsets=np.zeros(1, dtype=np.int64),
                    scalars=(
                        np.empty((0, spec.scalar_dim), dtype=np.float32)
                        if spec.scalars_key is not None
                        else None
                    ),
                    scalar_dim=spec.scalar_dim,
                )
                for spec in _POOL_SPECS
            }
            return cls(
                num_steps=0,
                num_envs=1,
                state_scalars=np.empty((0, 1, STATE_SCALAR_DIM), dtype=np.float32),
                state_ids=np.empty((0, 1, 3), dtype=np.int32),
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
                pools=empty_pools,
                action_ids=np.empty((0, 6), dtype=np.int32),
                action_scalars=np.empty((0, ACTION_SCALAR_DIM), dtype=np.float32),
                action_offsets=np.zeros(1, dtype=np.int64),
                action_target_ids=np.empty(0, dtype=np.int32),
                action_target_offsets=np.zeros(1, dtype=np.int64),
                advantages=adv_arr,
                returns=ret_arr,
            )

        state_scalars = np.asarray(
            [tr.encoded_step.state.scalars for tr in transitions], dtype=np.float32,
        ).reshape(t_len, 1, -1)
        state_ids = np.asarray(
            [
                [
                    tr.encoded_step.state.mode_id,
                    tr.encoded_step.state.current_terrain_id,
                    tr.encoded_step.state.current_site_type_id,
                ]
                for tr in transitions
            ],
            dtype=np.int32,
        ).reshape(t_len, 1, 3)

        pools: dict[str, CsrPool] = {}
        for spec in _POOL_SPECS:
            ids_list: list[int] = []
            scalars_list: list[list[float]] = []
            offsets = np.empty(t_len + 1, dtype=np.int64)
            offsets[0] = 0
            cursor = 0
            for idx, tr in enumerate(transitions):
                sf = tr.encoded_step.state
                item_ids = getattr(sf, spec.sf_ids_attr)
                if item_ids:
                    ids_list.extend(item_ids)
                    if spec.sf_scalars_attr is not None:
                        scalars_list.extend(getattr(sf, spec.sf_scalars_attr))
                    cursor += len(item_ids)
                offsets[idx + 1] = cursor
            ids_arr = np.asarray(ids_list, dtype=np.int32) if ids_list else np.empty(0, dtype=np.int32)
            if spec.scalars_key is not None:
                sc_arr = (
                    np.asarray(scalars_list, dtype=np.float32).reshape(-1, spec.scalar_dim)
                    if scalars_list
                    else np.empty((0, spec.scalar_dim), dtype=np.float32)
                )
            else:
                sc_arr = None
            pools[spec.name] = CsrPool(
                ids=ids_arr, offsets=offsets, scalars=sc_arr, scalar_dim=spec.scalar_dim,
            )

        action_ids_list: list[list[int]] = []
        action_scalars_list: list[list[float]] = []
        action_offsets = np.empty(t_len + 1, dtype=np.int64)
        action_offsets[0] = 0
        target_ids_list: list[int] = []
        target_counts_list: list[int] = []
        action_cursor = 0
        for idx, tr in enumerate(transitions):
            for a in tr.encoded_step.actions:
                action_ids_list.append([
                    a.action_type_id, a.source_id, a.card_id,
                    a.unit_id, a.enemy_id, a.skill_id,
                ])
                action_scalars_list.append(a.scalars)
                if a.target_enemy_ids:
                    target_ids_list.extend(a.target_enemy_ids)
                    target_counts_list.append(len(a.target_enemy_ids))
                else:
                    target_counts_list.append(0)
            action_cursor += len(tr.encoded_step.actions)
            action_offsets[idx + 1] = action_cursor

        action_ids_arr = (
            np.asarray(action_ids_list, dtype=np.int32).reshape(-1, 6)
            if action_ids_list
            else np.empty((0, 6), dtype=np.int32)
        )
        action_scalars_arr = (
            np.asarray(action_scalars_list, dtype=np.float32).reshape(-1, ACTION_SCALAR_DIM)
            if action_scalars_list
            else np.empty((0, ACTION_SCALAR_DIM), dtype=np.float32)
        )
        action_target_ids_arr = (
            np.asarray(target_ids_list, dtype=np.int32)
            if target_ids_list
            else np.empty(0, dtype=np.int32)
        )
        action_target_offsets_arr = np.empty(action_cursor + 1, dtype=np.int64)
        action_target_offsets_arr[0] = 0
        if action_cursor > 0:
            np.cumsum(
                np.asarray(target_counts_list, dtype=np.int64),
                out=action_target_offsets_arr[1:],
            )

        return cls(
            num_steps=t_len,
            num_envs=1,
            state_scalars=state_scalars,
            state_ids=state_ids,
            actions=np.asarray([tr.action_index for tr in transitions], dtype=np.int64).reshape(t_len, 1),
            log_probs=np.asarray([tr.log_prob for tr in transitions], dtype=np.float32).reshape(t_len, 1),
            values=np.asarray([tr.value for tr in transitions], dtype=np.float32).reshape(t_len, 1),
            rewards=np.asarray([tr.reward for tr in transitions], dtype=np.float32).reshape(t_len, 1),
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
            pools=pools,
            action_ids=action_ids_arr,
            action_scalars=action_scalars_arr,
            action_offsets=action_offsets,
            action_target_ids=action_target_ids_arr,
            action_target_offsets=action_target_offsets_arr,
            advantages=adv_arr,
            returns=ret_arr,
        )


class _RolloutBuilder:
    """Step-wise vectorized CSR accumulator for a single (T, N) rollout."""

    def __init__(self, num_steps: int, num_envs: int, state_scalar_dim: int) -> None:
        self.num_steps = num_steps
        self.num_envs = num_envs

        self.state_scalars = np.empty((num_steps, num_envs, state_scalar_dim), dtype=np.float32)
        self.state_ids = np.empty((num_steps, num_envs, 3), dtype=np.int32)
        self.actions = np.empty((num_steps, num_envs), dtype=np.int64)
        self.log_probs = np.empty((num_steps, num_envs), dtype=np.float32)
        self.values = np.empty((num_steps, num_envs), dtype=np.float32)
        self.rewards = np.empty((num_steps, num_envs), dtype=np.float32)
        self.dones = np.empty((num_steps, num_envs), dtype=np.bool_)
        self.truncated = np.empty((num_steps, num_envs), dtype=np.bool_)
        self.panicked = np.empty((num_steps, num_envs), dtype=np.bool_)
        self.bootstrap_values = np.zeros((num_steps, num_envs), dtype=np.float32)
        self.is_turn_boundary = np.zeros((num_steps, num_envs), dtype=np.bool_)
        self.valid_mask = np.ones((num_steps, num_envs), dtype=np.bool_)

        self._pool_counts: dict[str, np.ndarray] = {
            spec.name: np.empty((num_steps, num_envs), dtype=np.int32)
            for spec in _POOL_SPECS
        }
        self._pool_id_chunks: dict[str, list[np.ndarray]] = {
            spec.name: [] for spec in _POOL_SPECS
        }
        self._pool_scalar_chunks: dict[str, list[np.ndarray]] = {
            spec.name: [] for spec in _POOL_SPECS if spec.scalars_key is not None
        }

        self._action_counts = np.empty((num_steps, num_envs), dtype=np.int32)
        self._action_id_chunks: list[np.ndarray] = []
        self._action_scalar_chunks: list[np.ndarray] = []
        self._target_count_chunks: list[np.ndarray] = []
        self._target_id_chunks: list[np.ndarray] = []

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
        if is_turn_boundary is not None:
            self.is_turn_boundary[t] = is_turn_boundary

        # Compact all 9 entity pools via vectorized NumPy boolean masking
        for spec in _POOL_SPECS:
            ids = batch_dict[spec.ids_key]
            counts = batch_dict[spec.counts_key]
            self._pool_counts[spec.name][t] = counts
            max_l = ids.shape[1]
            mask = np.arange(max_l, dtype=np.int32)[None, :] < counts[:, None]
            compact_ids = ids[mask]
            if compact_ids.size > 0:
                self._pool_id_chunks[spec.name].append(compact_ids.astype(np.int32, copy=False))
                if spec.scalars_key is not None:
                    sc_3d = batch_dict[spec.scalars_key].reshape(n, max_l, spec.scalar_dim)
                    self._pool_scalar_chunks[spec.name].append(
                        sc_3d[mask].astype(np.float32, copy=False),
                    )

        # Compact legal actions + nested multi-target enemy IDs
        ac = batch_dict["action_counts"]
        self._action_counts[t] = ac
        max_m = int(batch_dict.get("max_actions", ac.max()))
        a_mask = np.arange(max_m, dtype=np.int32)[None, :] < ac[:, None]
        compact_a_ids = batch_dict["action_ids"].reshape(n, max_m, 6)[a_mask]
        compact_a_sc = batch_dict["action_scalars"].reshape(n, max_m, ACTION_SCALAR_DIM)[a_mask]
        k_act = int(compact_a_ids.shape[0])
        if k_act > 0:
            self._action_id_chunks.append(compact_a_ids.astype(np.int32, copy=False))
            self._action_scalar_chunks.append(compact_a_sc.astype(np.float32, copy=False))

        target_ids_step = batch_dict.get("action_target_ids")
        target_offsets_step = batch_dict.get("action_target_offsets")
        if (
            target_ids_step is None
            or target_offsets_step is None
            or target_ids_step.size == 0
            or k_act == 0
        ):
            if k_act > 0:
                self._target_count_chunks.append(np.zeros(k_act, dtype=np.int32))
        else:
            to_2d = target_offsets_step.reshape(n, max_m + 1)
            t_starts = to_2d[:, :-1][a_mask]
            t_ends = to_2d[:, 1:][a_mask]
            compact_t_counts = np.maximum(t_ends - t_starts, 0).astype(np.int32, copy=False)
            self._target_count_chunks.append(compact_t_counts)
            total_t = int(compact_t_counts.sum())
            if total_t > 0:
                slot_idx = np.repeat(np.arange(k_act, dtype=np.int64), compact_t_counts)
                slot_base = np.cumsum(compact_t_counts, dtype=np.int64) - compact_t_counts
                local_pos = np.arange(total_t, dtype=np.int64) - slot_base[slot_idx]
                self._target_id_chunks.append(
                    target_ids_step[t_starts[slot_idx] + local_pos].astype(np.int32, copy=False),
                )

    def build(self, final_values: np.ndarray) -> RolloutBatch:
        b = self.num_steps * self.num_envs
        pools: dict[str, CsrPool] = {}
        for spec in _POOL_SPECS:
            offsets = np.empty(b + 1, dtype=np.int64)
            offsets[0] = 0
            np.cumsum(self._pool_counts[spec.name].reshape(-1), dtype=np.int64, out=offsets[1:])
            id_chunks = self._pool_id_chunks[spec.name]
            flat_ids = np.concatenate(id_chunks) if id_chunks else np.empty(0, dtype=np.int32)
            if spec.scalars_key is not None:
                sc_chunks = self._pool_scalar_chunks[spec.name]
                flat_scalars = (
                    np.concatenate(sc_chunks, axis=0)
                    if sc_chunks
                    else np.empty((0, spec.scalar_dim), dtype=np.float32)
                )
            else:
                flat_scalars = None
            pools[spec.name] = CsrPool(
                ids=flat_ids, offsets=offsets, scalars=flat_scalars, scalar_dim=spec.scalar_dim,
            )

        action_offsets = np.empty(b + 1, dtype=np.int64)
        action_offsets[0] = 0
        np.cumsum(self._action_counts.reshape(-1), dtype=np.int64, out=action_offsets[1:])
        total_actions = int(action_offsets[-1])

        flat_action_ids = (
            np.concatenate(self._action_id_chunks, axis=0)
            if self._action_id_chunks
            else np.empty((0, 6), dtype=np.int32)
        )
        flat_action_scalars = (
            np.concatenate(self._action_scalar_chunks, axis=0)
            if self._action_scalar_chunks
            else np.empty((0, ACTION_SCALAR_DIM), dtype=np.float32)
        )
        flat_target_ids = (
            np.concatenate(self._target_id_chunks)
            if self._target_id_chunks
            else np.empty(0, dtype=np.int32)
        )
        action_target_offsets = np.empty(total_actions + 1, dtype=np.int64)
        action_target_offsets[0] = 0
        if total_actions > 0:
            all_t_counts = np.concatenate(self._target_count_chunks)
            np.cumsum(all_t_counts, dtype=np.int64, out=action_target_offsets[1:])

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
            pools=pools,
            action_ids=flat_action_ids,
            action_scalars=flat_action_scalars,
            action_offsets=action_offsets,
            action_target_ids=flat_target_ids,
            action_target_offsets=action_target_offsets,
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


@dataclass
class CollectionResult:
    """Result from collect_fixed_horizon_rollout."""

    batch: RolloutBatch
    total_steps: int
    total_episodes: int
    panicked_episodes: int
    episode_metas: list[CompletedEpisodeMeta] = field(default_factory=list)
    failed_episode_metas: list[CompletedEpisodeMeta] = field(default_factory=list)


def collect_fixed_horizon_rollout(
    vec_env: Any,
    policy: ReinforcePolicy,
    reward_config: RewardConfig,
    rollout_steps: int,
    tracker: EpisodeTracker | None = None,
) -> CollectionResult:
    """Collect a fixed-horizon (T x N) CSR rollout across vectorized environments.

    Executes exactly ``rollout_steps`` batched environment steps across all
    ``N`` environments, caching the post-horizon encoded batch on ``tracker``
    so step 0 of the next rollout reuses it without a redundant Rust encode.
    """
    if rollout_steps < 1:
        raise ValueError(f"rollout_steps must be >= 1, got {rollout_steps}")

    num_envs = int(vec_env.num_envs())
    if tracker is None:
        tracker = EpisodeTracker()
    tracker.ensure_initialized(vec_env)

    completed_metas: list[CompletedEpisodeMeta] = []
    failed_metas: list[CompletedEpisodeMeta] = []
    panicked_count = 0
    ep_start_in_rollout = [0] * num_envs
    builder: _RolloutBuilder | None = None

    for t in range(rollout_steps):
        if t == 0 and tracker.cached_batch is not None:
            batch_dict = tracker.cached_batch
            tracker.cached_batch = None
        else:
            batch_dict = vec_env.encode_batch()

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

        actions, log_probs, values = policy.choose_actions_batch(batch_dict)
        step_result = vec_env.step_batch(actions)

        dones = step_result["dones"]
        panicked = step_result["panicked"]
        truncated_flags = step_result["truncated"]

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

        has_done = bool(np.any(dones))
        new_seeds = vec_env.seeds() if has_done else None
        new_heroes = _vec_env_heroes(vec_env, num_envs) if has_done else None
        step_rewards = np.empty(num_envs, dtype=np.float32)

        for i in range(num_envs):
            acc = tracker.reward_accumulators[i]
            reward = acc.record_step(
                reward_config,
                policy.config.gamma,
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

    assert builder is not None
    final_batch = vec_env.encode_batch()
    final_values = policy.evaluate_values_batch(final_batch)
    tracker.cached_batch = final_batch

    rollout_batch = builder.build(final_values)
    return CollectionResult(
        batch=rollout_batch,
        total_steps=rollout_steps * num_envs,
        total_episodes=len(completed_metas),
        panicked_episodes=panicked_count,
        episode_metas=completed_metas,
        failed_episode_metas=failed_metas,
    )


def compute_gae_matrix(
    batch: RolloutBatch,
    gamma: float,
    gae_lambda: float,
    *,
    rewards: np.ndarray | None = None,
) -> tuple[np.ndarray, np.ndarray]:
    """Vectorized GAE over a (T, N) RolloutBatch with exact horizon & truncation semantics.

    At step ``t`` for env ``i``:
    - Natural end (``done & ~truncated & ~panicked``): ``next_value = 0.0``, ``next_nonterminal = 0.0``.
    - Artificial truncation (``done & truncated & ~panicked``):
      ``next_value = bootstrap_values[t, i]`` (pre-reset state, even at ``t == T - 1``),
      ``next_nonterminal = 0.0``.
    - Panicked (``panicked``): ``next_value = 0.0``, ``next_nonterminal = 0.0``,
      and crashed episode segment is zeroed out via ``valid_mask``.
    - Ongoing (``~done``): ``next_value = values[t + 1, i]`` if ``t < T - 1`` else
      ``final_values[i]``, ``next_nonterminal = 1.0``.
    """
    rew = np.asarray(batch.rewards if rewards is None else rewards, dtype=np.float64)
    vals = batch.values.astype(np.float64, copy=False)
    dones = batch.dones
    truncated = batch.truncated
    panicked = batch.panicked
    bootstraps = batch.bootstrap_values.astype(np.float64, copy=False)
    final_vals = batch.final_values.astype(np.float64, copy=False)

    t_steps, n_envs = rew.shape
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

        delta = rew[t] + gamma * next_value - vals[t]
        gae = delta + gamma * gae_lambda * next_nonterminal * gae
        advantages[t] = gae

    returns = advantages + vals
    valid_mask = batch.valid_mask
    advantages = np.where(valid_mask, advantages, 0.0)
    returns = np.where(valid_mask, returns, 0.0)
    return advantages.astype(np.float32), returns.astype(np.float32)
