//! Batched v2 output from VecEnv encoding — pre-padded arrays ready for zero-copy numpy export.

use mk_features::{
    EncodedStepV2, ACTION_ID_COUNT, ACTION_SCALAR_DIM, ENTITY_ID_COUNT_V2, ENTITY_SCALAR_DIM_V2,
    NUM_POOLS_V2, STATE_ID_COUNT_V2, STATE_SCALAR_DIM_V2,
};
use rayon::prelude::*;

/// Minimum batch size to parallelize `BatchOutputV2::pack` across Rayon workers.
const PARALLEL_PACK_THRESHOLD: usize = 8;

/// Pre-padded v2 batch output ready for zero-copy numpy export.
///
/// Variable-length entity and action axes are tail-padded at `E_i..max_entities`
/// and `M_i..max_actions` so every `0..E_i` entity pointer remains permanently
/// invariant across batching and minibatch shuffling.
#[derive(Debug, Clone, PartialEq)]
pub struct BatchOutputV2 {
    pub num_envs: usize,
    pub max_entities: usize,
    pub max_actions: usize,

    // ── State features ─────────────────────────────────────────────
    /// (N, STATE_SCALAR_DIM_V2) f32
    pub state_scalars: Vec<f32>,
    /// (N, 5) i32 — [mode_id, terrain_id, site_type_id, hero_id, active_tactic_card_id]
    pub state_ids: Vec<i32>,

    // ── Pre-unified entity sequence ────────────────────────────────
    /// (N, max_entities) i32 — canonical EntityType index, 0-padded on tail
    pub entity_types: Vec<i32>,
    /// (N, max_entities, 3) i32 — vocab_ids, 0-padded on tail
    pub entity_ids: Vec<i32>,
    /// (N, max_entities, ENTITY_SCALAR_DIM_V2) f32 — entity scalars, 0.0-padded on tail
    pub entity_scalars: Vec<f32>,
    /// (N,) i32 — E_i actual entity count per env
    pub entity_counts: Vec<i32>,
    /// (N, NUM_POOLS_V2 + 1) i32 — per-env pool prefix offsets into 0..E_i
    pub pool_offsets: Vec<i32>,

    // ── Action features & entity pointers ──────────────────────────
    /// (N * max_actions, 6) i32 — action vocab IDs, 0-padded on tail
    pub action_ids: Vec<i32>,
    /// (N * max_actions, ACTION_SCALAR_DIM) f32 — action scalars, 0.0-padded on tail
    pub action_scalars: Vec<f32>,
    /// (N * max_actions,) i32 — primary target entity index in 0..E_i, -1 if none / padded
    pub action_target_entity_idx: Vec<i32>,
    /// (N * max_actions,) i32 — secondary target entity index in 0..E_i, -1 if none / padded
    pub action_secondary_entity_idx: Vec<i32>,
    /// (N,) i32 — M_i actual legal action count per env
    pub action_counts: Vec<i32>,

    /// (N * (max_actions + 1),) i32 — per-env CSR offsets into action_target_ids
    pub action_target_offsets: Vec<i32>,
    /// (total_vocab_targets,) i32 — flat ENEMY_VOCAB target IDs
    pub action_target_ids: Vec<i32>,
    /// (N * (max_actions + 1),) i32 — per-env CSR offsets into action_target_entity_indices
    pub action_target_entity_offsets: Vec<i32>,
    /// (total_entity_targets,) i32 — flat 0..E_i entity pointers for multi-target actions
    pub action_target_entity_indices: Vec<i32>,

    /// (N,) i32 — player fame
    pub fames: Vec<i32>,
}

impl BatchOutputV2 {
    /// Pack N `EncodedStepV2`s into a tail-padded `BatchOutputV2`.
    pub fn pack(steps: &[EncodedStepV2], fames: &[i32]) -> Self {
        Self::pack_with_threshold(steps, fames, PARALLEL_PACK_THRESHOLD)
    }

    pub(crate) fn pack_with_threshold(
        steps: &[EncodedStepV2],
        fames: &[i32],
        parallel_threshold: usize,
    ) -> Self {
        assert_eq!(steps.len(), fames.len(), "steps and fames length mismatch");
        let n = steps.len();

        // ── Pass 1: compute per-batch max sizes and flat CSR prefix offsets ──
        let mut max_entities = 0usize;
        let mut max_actions = 0usize;
        let mut vocab_bases = Vec::with_capacity(n + 1);
        let mut entity_bases = Vec::with_capacity(n + 1);
        vocab_bases.push(0i32);
        entity_bases.push(0i32);

        for step in steps {
            let s = &step.state;
            assert_eq!(
                s.scalars.len(),
                STATE_SCALAR_DIM_V2,
                "unexpected v2 state scalar dimension"
            );
            let a = &step.actions;
            let na = a.action_ids.len();
            assert_eq!(a.action_scalars.len(), na, "action_scalars length mismatch");
            assert_eq!(
                a.target_entity_idx.len(),
                na,
                "target_entity_idx length mismatch"
            );
            assert_eq!(
                a.secondary_entity_idx.len(),
                na,
                "secondary_entity_idx length mismatch"
            );
            assert_eq!(
                a.action_target_offsets.len(),
                na + 1,
                "action_target_offsets length mismatch"
            );
            assert_eq!(
                a.target_entity_offsets.len(),
                na + 1,
                "target_entity_offsets length mismatch"
            );

            max_entities = max_entities.max(s.entities.len());
            max_actions = max_actions.max(na);
            let next_vocab = vocab_bases.last().copied().unwrap() + a.action_target_ids.len() as i32;
            let next_ent =
                entity_bases.last().copied().unwrap() + a.target_entity_indices.len() as i32;
            vocab_bases.push(next_vocab);
            entity_bases.push(next_ent);
        }
        let total_vocab_targets = *vocab_bases.last().unwrap() as usize;
        let total_entity_targets = *entity_bases.last().unwrap() as usize;

        // ── Pass 2: allocate and fill with tail-only padding ───────
        let mut state_scalars = vec![0.0f32; n * STATE_SCALAR_DIM_V2];
        let mut state_ids = vec![0i32; n * STATE_ID_COUNT_V2];

        let mut entity_types = vec![0i32; n * max_entities];
        let mut entity_ids = vec![0i32; n * max_entities * ENTITY_ID_COUNT_V2];
        let mut entity_scalars = vec![0.0f32; n * max_entities * ENTITY_SCALAR_DIM_V2];
        let mut entity_counts = Vec::with_capacity(n);
        let mut pool_offsets = vec![0i32; n * (NUM_POOLS_V2 + 1)];

        let mut action_ids = vec![0i32; n * max_actions * ACTION_ID_COUNT];
        let mut action_scalars = vec![0.0f32; n * max_actions * ACTION_SCALAR_DIM];
        let mut action_target_entity_idx = vec![-1i32; n * max_actions];
        let mut action_secondary_entity_idx = vec![-1i32; n * max_actions];
        let mut action_counts = Vec::with_capacity(n);

        let mut action_target_offsets = vec![0i32; n * (max_actions + 1)];
        let mut action_target_ids = Vec::with_capacity(total_vocab_targets);
        let mut action_target_entity_offsets = vec![0i32; n * (max_actions + 1)];
        let mut action_target_entity_indices = Vec::with_capacity(total_entity_targets);

        // Compact O(N) state metadata & sparse flat CSR payloads.
        for (i, step) in steps.iter().enumerate() {
            let s = &step.state;
            let ss_off = i * STATE_SCALAR_DIM_V2;
            state_scalars[ss_off..ss_off + STATE_SCALAR_DIM_V2].copy_from_slice(&s.scalars);

            let si_off = i * STATE_ID_COUNT_V2;
            for (k, &id) in s.ids.iter().enumerate() {
                state_ids[si_off + k] = id as i32;
            }
            entity_counts.push(s.entities.len() as i32);

            let po_off = i * (NUM_POOLS_V2 + 1);
            for (p, &off) in s.pool_offsets.iter().enumerate() {
                pool_offsets[po_off + p] = off as i32;
            }

            let a = &step.actions;
            action_counts.push(a.action_ids.len() as i32);
            action_target_ids.extend(a.action_target_ids.iter().map(|&id| id as i32));
            action_target_entity_indices.extend_from_slice(&a.target_entity_indices);
        }

        // Heavy dense entity arrays (parallelized across envs for N >= PARALLEL_PACK_THRESHOLD).
        let pack_entities = |step: &EncodedStepV2,
                             et_row: &mut [i32],
                             eid_row: &mut [i32],
                             esc_row: &mut [f32]| {
            for (j, entity) in step.state.entities.iter().enumerate() {
                et_row[j] = entity.entity_type.as_i32();
                let id_base = j * ENTITY_ID_COUNT_V2;
                for k in 0..ENTITY_ID_COUNT_V2 {
                    eid_row[id_base + k] = entity.vocab_ids[k] as i32;
                }
                let sc_base = j * ENTITY_SCALAR_DIM_V2;
                esc_row[sc_base..sc_base + ENTITY_SCALAR_DIM_V2].copy_from_slice(&entity.scalars);
            }
        };

        if max_entities > 0 {
            if n >= parallel_threshold {
                steps
                    .par_iter()
                    .zip(entity_types.par_chunks_exact_mut(max_entities))
                    .zip(entity_ids.par_chunks_exact_mut(max_entities * ENTITY_ID_COUNT_V2))
                    .zip(entity_scalars.par_chunks_exact_mut(max_entities * ENTITY_SCALAR_DIM_V2))
                    .for_each(|(((step, et_row), eid_row), esc_row)| {
                        pack_entities(step, et_row, eid_row, esc_row);
                    });
            } else {
                for (((step, et_row), eid_row), esc_row) in steps
                    .iter()
                    .zip(entity_types.chunks_exact_mut(max_entities))
                    .zip(entity_ids.chunks_exact_mut(max_entities * ENTITY_ID_COUNT_V2))
                    .zip(entity_scalars.chunks_exact_mut(max_entities * ENTITY_SCALAR_DIM_V2))
                {
                    pack_entities(step, et_row, eid_row, esc_row);
                }
            }
        }

        // Heavy dense action & CSR-offset arrays.
        let pack_actions = |i: usize,
                            step: &EncodedStepV2,
                            aid_row: &mut [i32],
                            asc_row: &mut [f32],
                            pri_row: &mut [i32],
                            sec_row: &mut [i32],
                            voff_row: &mut [i32],
                            eoff_row: &mut [i32]| {
            let a = &step.actions;
            let na = a.action_ids.len();
            for j in 0..na {
                let id_base = j * ACTION_ID_COUNT;
                for k in 0..ACTION_ID_COUNT {
                    aid_row[id_base + k] = a.action_ids[j][k] as i32;
                }
                let sc_base = j * ACTION_SCALAR_DIM;
                asc_row[sc_base..sc_base + ACTION_SCALAR_DIM].copy_from_slice(&a.action_scalars[j]);
                pri_row[j] = a.target_entity_idx[j];
                sec_row[j] = a.secondary_entity_idx[j];
            }

            let base_vocab = vocab_bases[i];
            let end_vocab = vocab_bases[i + 1];
            for (j, &off) in a.action_target_offsets.iter().enumerate() {
                voff_row[j] = base_vocab + off as i32;
            }
            voff_row[a.action_target_offsets.len()..].fill(end_vocab);

            let base_entity = entity_bases[i];
            let end_entity = entity_bases[i + 1];
            for (j, &off) in a.target_entity_offsets.iter().enumerate() {
                eoff_row[j] = base_entity + off as i32;
            }
            eoff_row[a.target_entity_offsets.len()..].fill(end_entity);
        };

        if max_actions > 0 {
            if n >= parallel_threshold {
                steps
                    .par_iter()
                    .enumerate()
                    .zip(action_ids.par_chunks_exact_mut(max_actions * ACTION_ID_COUNT))
                    .zip(action_scalars.par_chunks_exact_mut(max_actions * ACTION_SCALAR_DIM))
                    .zip(action_target_entity_idx.par_chunks_exact_mut(max_actions))
                    .zip(action_secondary_entity_idx.par_chunks_exact_mut(max_actions))
                    .zip(action_target_offsets.par_chunks_exact_mut(max_actions + 1))
                    .zip(action_target_entity_offsets.par_chunks_exact_mut(max_actions + 1))
                    .for_each(
                        |(((((((i, step), aid_row), asc_row), pri_row), sec_row), voff_row), eoff_row)| {
                            pack_actions(
                                i, step, aid_row, asc_row, pri_row, sec_row, voff_row, eoff_row,
                            );
                        },
                    );
            } else {
                for (((((((i, step), aid_row), asc_row), pri_row), sec_row), voff_row), eoff_row) in
                    steps
                        .iter()
                        .enumerate()
                        .zip(action_ids.chunks_exact_mut(max_actions * ACTION_ID_COUNT))
                        .zip(action_scalars.chunks_exact_mut(max_actions * ACTION_SCALAR_DIM))
                        .zip(action_target_entity_idx.chunks_exact_mut(max_actions))
                        .zip(action_secondary_entity_idx.chunks_exact_mut(max_actions))
                        .zip(action_target_offsets.chunks_exact_mut(max_actions + 1))
                        .zip(action_target_entity_offsets.chunks_exact_mut(max_actions + 1))
                {
                    pack_actions(
                        i, step, aid_row, asc_row, pri_row, sec_row, voff_row, eoff_row,
                    );
                }
            }
        } else {
            // max_actions == 0: action_target_offsets & action_target_entity_offsets still have
            // length N * 1 = N, filled with each env's 0-length base offset.
            action_target_offsets[..n].copy_from_slice(&vocab_bases[..n]);
            action_target_entity_offsets[..n].copy_from_slice(&entity_bases[..n]);
        }

        Self {
            num_envs: n,
            max_entities,
            max_actions,
            state_scalars,
            state_ids,
            entity_types,
            entity_ids,
            entity_scalars,
            entity_counts,
            pool_offsets,
            action_ids,
            action_scalars,
            action_target_entity_idx,
            action_secondary_entity_idx,
            action_counts,
            action_target_offsets,
            action_target_ids,
            action_target_entity_offsets,
            action_target_entity_indices,
            fames: fames.to_vec(),
        }
    }
}
