"""Feature types and dimension constants for RL encoding.

The actual encoding is performed by the Rust engine (mk-features crate).
These dataclasses are the Python-side representation of the encoded features.
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import Any

import numpy as np

# ---------------------------------------------------------------------------
# Embedding-based encoding constants
# ---------------------------------------------------------------------------

STATE_SCALAR_DIM = 99
ACTION_SCALAR_DIM = 34
SITE_SCALAR_DIM = 8   # per-site scalars for map pool
MAP_ENEMY_SCALAR_DIM = 11  # per-enemy scalars for map enemy pool
COMBAT_ENEMY_SCALAR_DIM = 20  # per-enemy scalars for combat pool
UNIT_SCALAR_DIM = 2  # per-unit scalars [is_ready, is_wounded]
HEX_SCALAR_DIM = 7   # per-hex scalars for revealed hex terrain pool

# v2 Unified Entity Transformer encoding constants (#1673, #1674)
STATE_SCALAR_DIM_V2 = 188
STATE_ID_COUNT_V2 = 5
ENTITY_ID_COUNT_V2 = 3
ENTITY_SCALAR_DIM_V2 = 64
NUM_ENTITY_TYPES_V2 = 11
ACTION_ID_COUNT = 6


# ============================================================================
# Structured feature types for embedding-based network
# ============================================================================


@dataclass(frozen=True)
class StateFeatures:
    """State features computed once per step (shared across all candidates)."""

    scalars: list[float]                    # STATE_SCALAR_DIM floats (99)
    mode_id: int                            # MODE_VOCAB index
    hand_card_ids: list[int]                # variable-length CARD_VOCAB indices
    deck_card_ids: list[int]                # CARD_VOCAB indices (draw pile)
    discard_card_ids: list[int]             # CARD_VOCAB indices (discard pile)
    unit_ids: list[int]                     # variable-length UNIT_VOCAB indices
    unit_scalars: list[list[float]]         # UNIT_SCALAR_DIM per unit [is_ready, is_wounded]
    current_terrain_id: int                 # TERRAIN_VOCAB index
    current_site_type_id: int               # SITE_VOCAB index
    combat_enemy_ids: list[int]             # ENEMY_VOCAB indices
    combat_enemy_scalars: list[list[float]] # COMBAT_ENEMY_SCALAR_DIM per enemy
    skill_ids: list[int]                    # SKILL_VOCAB indices
    # Full map visibility (variable-length, mean-pooled in network)
    visible_site_ids: list[int]             # SITE_VOCAB index per visible site
    visible_site_scalars: list[list[float]] # SITE_SCALAR_DIM floats per site
    map_enemy_ids: list[int]                # ENEMY_VOCAB indices per map enemy
    map_enemy_scalars: list[list[float]]    # MAP_ENEMY_SCALAR_DIM floats per map enemy
    # Revealed hex terrain pool (9th entity pool)
    revealed_hex_terrain_ids: list[int]     # TERRAIN_VOCAB indices per revealed hex
    revealed_hex_scalars: list[list[float]] # HEX_SCALAR_DIM floats per hex


@dataclass(frozen=True)
class ActionFeatures:
    """Per-candidate action features."""

    action_type_id: int        # ACTION_TYPE_VOCAB index
    source_id: int             # SOURCE_VOCAB index
    card_id: int               # CARD_VOCAB index (from cardId field, or 0)
    unit_id: int               # UNIT_VOCAB index (from unitId field, or 0)
    enemy_id: int              # ENEMY_VOCAB index (from enemyId/targetId, or 0)
    skill_id: int              # SKILL_VOCAB index (from skillId field, or 0)
    target_enemy_ids: list[int]  # ENEMY_VOCAB indices (from targetEnemyInstanceIds)
    scalars: list[float]       # ACTION_SCALAR_DIM floats (34)


@dataclass(frozen=True)
class EncodedStep:
    """Structured encoding for one decision step."""

    state: StateFeatures
    actions: list[ActionFeatures]


@dataclass(frozen=True)
class EncodedStepV2:
    """Array-backed v2 decision step matching ``PyEncodedStepV2``."""

    state_scalars: np.ndarray                 # (STATE_SCALAR_DIM_V2,) float32
    state_ids: np.ndarray                     # (STATE_ID_COUNT_V2,) int32
    entity_types: np.ndarray                  # (E,) int32
    entity_ids: np.ndarray                    # (E, ENTITY_ID_COUNT_V2) int32
    entity_scalars: np.ndarray                # (E, ENTITY_SCALAR_DIM_V2) float32
    action_ids: np.ndarray                    # (M, ACTION_ID_COUNT) int32
    action_scalars: np.ndarray                # (M, ACTION_SCALAR_DIM) float32
    action_target_entity_idx: np.ndarray      # (M,) int32
    action_secondary_entity_idx: np.ndarray   # (M,) int32
    action_target_offsets: np.ndarray         # (M + 1,) int32
    action_target_ids: np.ndarray             # (T_vocab,) int32
    action_target_entity_offsets: np.ndarray  # (M + 1,) int32
    action_target_entity_indices: np.ndarray  # (T_ent,) int32
    pool_offsets: np.ndarray | None = None    # (NUM_ENTITY_TYPES_V2 + 1,) int32
    fame: int = 0

    def entity_count(self) -> int:
        return int(self.entity_types.shape[0])

    def action_count(self) -> int:
        return int(self.action_ids.shape[0])

    @classmethod
    def from_py_encoded(cls, py_encoded: Any) -> EncodedStepV2:
        """Copy arrays from a ``PyEncodedStepV2`` into an immutable Python dataclass."""
        return cls(
            state_scalars=np.array(py_encoded.state_scalars(), dtype=np.float32, copy=True),
            state_ids=np.array(py_encoded.state_ids(), dtype=np.int32, copy=True),
            entity_types=np.array(py_encoded.entity_types(), dtype=np.int32, copy=True),
            entity_ids=np.array(py_encoded.entity_ids(), dtype=np.int32, copy=True),
            entity_scalars=np.array(py_encoded.entity_scalars(), dtype=np.float32, copy=True),
            action_ids=np.array(py_encoded.action_ids(), dtype=np.int32, copy=True),
            action_scalars=np.array(py_encoded.action_scalars(), dtype=np.float32, copy=True),
            action_target_entity_idx=np.array(
                py_encoded.action_target_entity_idx(), dtype=np.int32, copy=True,
            ),
            action_secondary_entity_idx=np.array(
                py_encoded.action_secondary_entity_idx(), dtype=np.int32, copy=True,
            ),
            action_target_offsets=np.array(
                py_encoded.action_target_offsets(), dtype=np.int32, copy=True,
            ),
            action_target_ids=np.array(
                py_encoded.action_target_ids(), dtype=np.int32, copy=True,
            ),
            action_target_entity_offsets=np.array(
                py_encoded.action_target_entity_offsets(), dtype=np.int32, copy=True,
            ),
            action_target_entity_indices=np.array(
                py_encoded.action_target_entity_indices(), dtype=np.int32, copy=True,
            ),
            pool_offsets=np.array(py_encoded.pool_offsets(), dtype=np.int32, copy=True),
            fame=int(py_encoded.fame()),
        )

    def slice_actions(self, count: int) -> EncodedStepV2:
        """Return a new ``EncodedStepV2`` keeping only the first ``count`` actions."""
        if count < 0 or count > self.action_count():
            raise ValueError(f"count={count} out of range for {self.action_count()} actions")
        v_end = int(self.action_target_offsets[count])
        e_end = int(self.action_target_entity_offsets[count])
        return EncodedStepV2(
            state_scalars=self.state_scalars,
            state_ids=self.state_ids,
            entity_types=self.entity_types,
            entity_ids=self.entity_ids,
            entity_scalars=self.entity_scalars,
            action_ids=self.action_ids[:count],
            action_scalars=self.action_scalars[:count],
            action_target_entity_idx=self.action_target_entity_idx[:count],
            action_secondary_entity_idx=self.action_secondary_entity_idx[:count],
            action_target_offsets=self.action_target_offsets[: count + 1],
            action_target_ids=self.action_target_ids[:v_end],
            action_target_entity_offsets=self.action_target_entity_offsets[: count + 1],
            action_target_entity_indices=self.action_target_entity_indices[:e_end],
            pool_offsets=self.pool_offsets,
            fame=self.fame,
        )
