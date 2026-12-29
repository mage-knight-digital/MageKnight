"""Tests for scripts/audit_encodings.py v2 duplicate signature logic."""
from __future__ import annotations

import importlib.util
from pathlib import Path
from types import ModuleType
import unittest

import numpy as np

from mage_knight_sdk.sim.rl.features import (
    ACTION_ID_COUNT,
    ACTION_SCALAR_DIM,
    ENTITY_ID_COUNT_V2,
    ENTITY_SCALAR_DIM_V2,
    STATE_ID_COUNT_V2,
    STATE_SCALAR_DIM_V2,
    EncodedStepV2,
)


def _load_audit_encodings_module() -> ModuleType:
    script_path = Path(__file__).resolve().parent.parent / "scripts" / "audit_encodings.py"
    spec = importlib.util.spec_from_file_location("audit_encodings", script_path)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def _build_step(
    *,
    primary: list[int],
    secondary: list[int],
    target_id_lists: list[list[int]],
    target_ent_lists: list[list[int]],
) -> EncodedStepV2:
    n = len(primary)
    v_offsets = [0]
    v_ids: list[int] = []
    for xs in target_id_lists:
        v_ids.extend(xs)
        v_offsets.append(len(v_ids))
    e_offsets = [0]
    e_indices: list[int] = []
    for xs in target_ent_lists:
        e_indices.extend(xs)
        e_offsets.append(len(e_indices))

    return EncodedStepV2(
        state_scalars=np.zeros(STATE_SCALAR_DIM_V2, dtype=np.float32),
        state_ids=np.zeros(STATE_ID_COUNT_V2, dtype=np.int32),
        entity_types=np.zeros(4, dtype=np.int32),
        entity_ids=np.zeros((4, ENTITY_ID_COUNT_V2), dtype=np.int32),
        entity_scalars=np.zeros((4, ENTITY_SCALAR_DIM_V2), dtype=np.float32),
        action_ids=np.tile(np.array([1, 2, 0, 0, 0, 0], dtype=np.int32), (n, 1)).reshape(n, ACTION_ID_COUNT),
        action_scalars=np.zeros((n, ACTION_SCALAR_DIM), dtype=np.float32),
        action_target_entity_idx=np.array(primary, dtype=np.int32),
        action_secondary_entity_idx=np.array(secondary, dtype=np.int32),
        action_target_offsets=np.array(v_offsets, dtype=np.int32),
        action_target_ids=np.array(v_ids, dtype=np.int32),
        action_target_entity_offsets=np.array(e_offsets, dtype=np.int32),
        action_target_entity_indices=np.array(e_indices, dtype=np.int32),
    )


class TestAuditEncodingsSignatures(unittest.TestCase):
    def test_pointer_and_csr_target_differences_are_not_grouped_as_duplicates(self) -> None:
        audit_encodings = _load_audit_encodings_module()
        step = _build_step(
            primary=[0, 1, 0, 0, 0],
            secondary=[-1, -1, 2, -1, -1],
            target_id_lists=[[], [], [], [7, 8], []],
            target_ent_lists=[[], [], [], [], [1, 2]],
        )
        groups = audit_encodings.group_duplicate_actions(step)
        self.assertEqual(len(groups), 5)
        self.assertTrue(all(len(idxs) == 1 for idxs in groups.values()))

    def test_genuinely_identical_actions_including_pointers_and_csr_are_grouped(self) -> None:
        audit_encodings = _load_audit_encodings_module()
        step = _build_step(
            primary=[2, 2, 1],
            secondary=[3, 3, 3],
            target_id_lists=[[5, 9], [5, 9], [5, 9]],
            target_ent_lists=[[0, 2], [0, 2], [0, 2]],
        )
        groups = audit_encodings.group_duplicate_actions(step)
        dup_lists = sorted(idxs for idxs in groups.values() if len(idxs) > 1)
        self.assertEqual(dup_lists, [[0, 1]])
