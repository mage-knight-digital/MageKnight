# RL Training Performance Audit & Optimization Plan

**Audited commits:** `1d1db1751` (local `main`) / `68670e027` (`origin/main`)  
**Target hardware:** Google Colab GPUs (T4, L4, A100) — live profiling conducted on **NVIDIA L4 (23 GiB GDDR6, 12 vCPUs / 6 physical Xeon cores @ 2.20 GHz, 52 GiB RAM, PyTorch `2.14.1+cu130`)**.

---

## 1. Executive Summary

- **Architecture:** `EntityTransformerNetwork` (`1,853,730` default params: `d_model=192, n_heads=6, n_layers=3, ffn_mult=4, emb_dim=32`), 65-bin symlog `DistributionalValueHead`, `PointerActionHead`, trained via PPO (`N=64, T=128, mini_batch_size=256, ppo_epochs=4, gamma=0.99, gamma_intra=1.0`, `target_kl=0.02` via `colab_train.py`, `None` in `train_rl.py`).
- **Real bottleneck split (measured live on Colab L4, `first_reconnaissance`, `colab_train.py` defaults):**
  - **PPO `fwd_bwd_step` is 52.5% of total wall-clock time** (`3,420 ms` in BF16; `5,633 ms` / 64.8% in FP32). Each minibatch processes `256 × ~66 entities = ~16.9K tokens` + `256 × ~16 actions = ~4.1K actions` through 3 Transformer blocks + cross-attention + backward (128 times per rollout). BF16 gives a genuine **1.65× speedup** on PPO `fwd_bwd_step` and **1.34× end-to-end**.
  - **Rollout `choose_actions` is 18.8%** (`1,225 ms`, `9.55 ms/step`) and *is* kernel-launch/overhead-bound at `B=64` (doubling `N=64 → 128` increases `choose_actions` by only 8% to `10.31 ms/step`, and BF16 is ~4% slower than FP32 during `B=64` inference).
  - **Rust `encode_batch` is 10.6%** (`689 ms`, `5.24 ms/step`) — **nearly 3× slower than `step_batch`** (`234 ms`, 3.6%, `p50=1.83 ms, p99=2.47 ms`).
  - **CPU `RolloutBatch.slice_minibatch` + unpinned H2D is 9.5%** (`619 ms`).
  - **`record_step` + Python reward loop combined are only 2.4%** (`106 ms + 52 ms`).
  - **Oracle stragglers:** `colab_train.py` passes `--no-combat-oracle --no-commerce-oracle` by default, so `step_batch` has zero straggler tail (`p99=2.47 ms`). When oracles are enabled (direct `train_rl.py` default on built-in `--curriculum`), `step_batch` explodes to **76.8% of wall time** (`p95=411 ms, p99=471 ms`, dropping throughput from `1,258` to `335 steps/s`).

---

## 2. Live NVIDIA L4 Baseline Benchmarks (`colabq-l4-5e1f2de7`)

| Config (`T=128` unless noted) | Total ms/iter | Steps/s | Rollout ms | PPO ms | `encode` | `choose_act` | `step` (p50/p99 ms) | `slice_mb` | `fwd_bwd_step` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| **Baseline (`N=64, mb=256, BF16`)** | 6,513 | **1,258** | 2,373 | 4,139 | 689 (10.6%) | 1,225 (18.8%) | 234 (1.83 / 2.47) | 619 (9.5%) | 3,420 (52.5%) |
| `N=64, mb=256, FP32` (`allow_tf32=False`) | 8,697 | 942 | 2,318 | 6,379 | 686 (7.9%) | 1,174 (13.5%) | 236 (1.82 / 2.51) | 637 (7.3%) | 5,633 (64.8%) |
| `N=64, mb=256, TF32` (`allow_tf32=True`) | 7,717 | 1,062 | 2,243 | 5,473 | 666 (8.6%) | 1,112 (14.4%) | 241 (1.87 / 2.53) | 612 (7.9%) | 4,755 (61.6%) |
| `N=128, mb=256, BF16` | 11,465 | 1,429 | 3,249 | 8,216 | 1,148 (10.0%) | 1,323 (11.5%) | 415 (3.19 / 4.08) | 1,204 (10.5%) | 6,813 (59.4%) |
| **`N=128, mb=512, BF16`** | 10,375 | **1,579** | 3,275 | 7,099 | 1,158 (11.2%) | 1,325 (12.8%) | 426 (3.23 / 4.43) | 977 (9.4%) | 6,011 (57.9%) |
| `N=256, mb=1024, BF16` | 20,413 | 1,605 | 5,116 | 15,296 | 1,973 (9.7%) | 1,719 (8.4%) | 786 (6.10 / 7.31) | 1,951 (9.6%) | 13,201 (64.7%) |
| `N=64, T=32, mb=256, BF16` **Oracles ON** | 6,106 | **335** | 5,152 | 954 | 126 (2.1%) | 280 (4.6%) | **4,692 (7.96 / 470.6)** | 131 (2.1%) | 797 (13.1%) |

**Sub-component microbenchmark (`B=256, E=51, A=17`, pre-on-GPU, BF16 inference):**
- Full `forward_batch_raw`: `7.150 ms`
- `_encode_entity_vocab_ids`: **`1.626 ms` (22.7%)** → `0.152 ms` (**10.7× faster**) under `torch.compile(dynamic=True)`
- `3× PreLNTransformerBlock`: `2.692 ms` (37.7%) → `1.45× faster` under `torch.compile(dynamic=True)`
- `PointerActionHead`: `1.322 ms` (18.5%) → `1.73× faster` under `torch.compile(dynamic=True)`
- `torch.cuda.set_sync_debug_mode(1)` detected **2 hidden CUDA sync warnings** inside `forward_batch_raw` when multi-target actions are present (`expand_csr_gather_indices` calling `torch.repeat_interleave` without `output_size`).

---

## 2b. Live NVIDIA A100-SXM4-80GB Verification Benchmarks (`colabq-a100-345ea92b`)

Apples-to-apples benchmark on the same Colab **NVIDIA A100-SXM4-80GB** (12 vCPUs / 6 Xeon cores @ 2.20 GHz, PyTorch `2.14.1+cu130`, `first_reconnaissance`, `arythea`, `T=128`, BF16, fixed 4 PPO epochs, `target_kl=None`, steady-state average of iters 1–5 after iter 0 warmup):

| Build / Config (`T=128`, BF16, 4 PPO epochs) | Steps/s | vs. A100 Base | Total ms | Rollout ms | PPO ms | `encode` | `choose` | `step` | `slice_mb` | `fwd_bwd` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| **Baseline (`d46713966`)** `N=64, mb=256` | 1,168.9 | 1.00× | 7,008 | 2,595 | 4,411 | 740 | 1,329 | 256 | 701 | 3,710 |
| **Phase 1 (`5a5943911`)** `N=64, mb=256` | 1,285.7 | +10.0% | 6,372 | 2,622 | 3,747 | 741 | 1,430 | 170 | **322** | 3,425 |
| **Phase 2 eager (`7524697cf`)** `N=64, mb=256` | 1,389.7 | +18.9% | 5,895 | 2,409 | 3,484 | 698 | 1,302 | 155 | 302 | 3,182 |
| **Baseline (`d46713966`)** `N=128, mb=512` | 1,894.3 | 1.00× | 8,649 | 3,614 | 5,032 | 1,263 | 1,452 | 461 | 1,155 | 3,877 |
| **Phase 1 (`5a5943911`)** `N=128, mb=512` | 2,308.1 | +21.8% | 7,099 | 3,276 | 3,819 | 1,162 | 1,447 | **254** | **350** | 3,469 |
| **Phase 2 eager (`7524697cf`)** `N=128, mb=512` | 2,326.8 | +22.8% | 7,041 | 3,255 | 3,784 | 1,167 | 1,425 | 244 | 351 | 3,434 |
| **Phase 2 universal `--compile`** `N=128, mb=512` | **2,999.9** | **+58.4%** | **5,462** | **2,788** | **2,670** | — | — | — | — | — |

**Key A100 discoveries that shaped the final Phase 2 `--compile` design:**
1. **Why naive dense-only `torch.compile` failed on PPO:** In shuffled `mb=512` PPO minibatches, **32/32 minibatches (100%)** contained at least one multi-target CSR action (`(1 - 0.02)^512 ≈ 0.003%` chance of zero), so the original `if num_vocab_targets == 0 and num_multi_targets == 0:` gate bypassed `torch.compile` on 100% of PPO updates (`dynamo frames: {}`).
2. **Universal split-graph fix (`_compiled_encode` + `_compiled_score` + `maybe_mark_dynamic`):** Keeping sparse CSR pre-pooling (`flat_targets`, `multi_ctx`, `has_multi_mask`) outside the compiled graphs routes **100% of rollout steps and 100% of shuffled PPO minibatches** through Inductor with zero mid-training recompiles after iter 0 (`iter 0` warmup: `81.9s` one-time; `iters 1–5`: `3,052 / 2,961 / 3,077 / 2,972 / 2,941 sps`; `unique_graphs=5`).
3. **Standalone `_encode_tokens` A100 microbenchmark (`B=512, E=59`, BF16, fwd+bwd):** Eager `12.63 ms` (`5.27 + 7.36`) → `compile(default, dynamic=True)` **`7.60 ms` (1.66×)** → `compile(reduce-overhead, static)` **`6.43 ms` (1.97×)**.
4. **A100 batch scaling:** On A100, `N=64, mb=256` is launch-bound (`fwd_bwd` takes `3,425 ms` vs. `3,469 ms` at `N=128, mb=512` — 2× the transitions for +1.3% GPU time). Pairing `--num-envs 128 --mini-batch-size 512 --bf16 --compile` reaches **3,000 steps/s** (**+58.4%** over A100 baseline, **2.38×** over L4 `N=64` baseline).

---

## 3. Root-Cause Findings & Safety Constraints

### Rust Engine & PyO3 (`packages/engine-rs/`)
1. **Unnecessary `UndoStack` snapshot clones in RL & search:** `mk-env/src/lib.rs` (`SingleEnv::try_new`, `SingleEnv::reset`, `step_search_state`), `mk-env/src/training_scenario.rs` (`auto_resolve_higher_level_setup`), `mk-engine/src/combat_search.rs` (`step`, `step_checked`), and `mk-engine/src/commerce_search.rs` (`step`) previously used `UndoStack::new()` (`track_snapshots: true`), cloning the full `GameState` on every reversible action even though RL strips `LegalAction::Undo` and search nodes already own cloned states. Switching those RL/search sites to `UndoStack::new_checkpoint_tracker()` (while keeping `UndoStack::new()` in the shared `training_scenario.rs` setup helpers used by interactive `mk-server` drills) is 100% safe and preserves interactive Undo.
2. **Full `GameState::clone()` on ~100% of `encode_batch_v2` calls:** `mk-features/src/v2/state_encoder.rs` (`redact_hidden_info_for_viewer`) clones the entire `GameState` whenever *any* map hex has an unrevealed enemy or ruins token. All direct encoder reads already gate on `is_revealed`; the only helper that reads unrevealed hex enemy tokens is `movement::find_provoked_rampaging_enemies` (which only checks hexes where `!hex.rampaging_enemies.is_empty()`). Narrowing `needs_hex_token_redaction` to `!h.rampaging_enemies.is_empty() && h.enemies.iter().any(|e| !e.is_revealed)` drops full-state clones from ~100% to 0% in standard games while keeping all hidden-info regression tests bit-exact.
3. **Double `calculate_solo_live_score` per step:** `VecEnv::step_batch` computes `live_before` and `live_after` every step even though `live_before` of step `t` equals `live_after` of step `t-1`. Caching `last_live_score: SoloLiveScore` on `SingleEnv` halves calls with zero reward or TensorBoard logging regressions (`acc.total_achievement_delta` remains intact).
4. **No release LTO:** `packages/engine-rs/Cargo.toml` and `.github/workflows/mk-python-wheel.yml` do not set LTO, preventing cross-crate inlining across the 6 engine crates. Adding `[profile.release] lto = "thin"` enables cross-crate inlining for wheels and benchmarks.
5. **PyO3 / encoding follow-ups (medium refactor):** `EntityIndexMap` allocates `BTreeMap<String, usize>` heap strings per env per step; `BatchOutputV2::pack` runs single-threaded; `PyVecEnv::step_batch` exports ~15 eval-only arrays unused by `vec_env_runner.py`.

### PyTorch / GPU Hot Path (`packages/python-sdk/`)
1. **`_encode_entity_vocab_ids` kernel storm:** Runs 9 separate `nn.Embedding` tables + ~25 boolean masks over all `(B, max_E)` slots (22.7% of `forward_batch_raw`).
   - *Safety constraint:* Inactive entity slots must resolve to exact `0.0` vectors, **not** index `0` (`<UNK>`, which is a learned non-zero vector), and all 7 `*_emb.weight` parameters must remain individually present in `state_dict()` for checkpoint compatibility (`_EXPECTED_EMBEDDING_VOCABS`) and weight sharing with `[CLS]` and actions.
   - *Safe solution:* Prepend a non-persistent zero row (`register_buffer("_zero_emb", ..., persistent=False)`), dynamically concatenate `[zero_row, terrain, card, unit, skill, enemy, hero, site]` (~45 KB), and perform one `F.embedding(unified_ids, unified_w)`.
2. **CUDA-unsafe NaN guard in `choose_actions_batch` (`policy_gradient.py:474`):** `if torch.isnan(probs).any() or torch.isinf(probs).any() or (probs < 0).any():` triggers up to 3 CUDA syncs/step.
   - *Safety constraint:* Do **not** replace with `try: torch.multinomial(...) except RuntimeError:` — on CUDA, `torch.multinomial` uses `CUDA_KERNEL_ASSERT` (device-side assert), which runs asynchronously and permanently poisons the CUDA context so subsequent debug reads crash.
   - *Safe solution:* Compute `bad_rows` on GPU, mask `safe_probs` so `multinomial` never trips a device-side assert, piggyback the tiny `bad_rows` D2H transfer onto the existing per-step `.cpu()` transfer, and raise with full debug logging on CPU if `bad_rows_np.any()`.
3. **Hidden syncs in `expand_csr_gather_indices` & `optimize_ppo_batch`:**
   - Pass `output_size` into `torch.repeat_interleave` and drop data-dependent `if slot_idx.numel() == 0` / `> 0` branches.
   - Move `ent_coef` floor calculation to GPU tensors (eliminates the mid-step `b_entropy.detach().item()` before `loss.backward()`).
   - Accumulate PPO metrics (`loss`, `critic`, `entropy`, `epoch_kl`, `clipped`) on GPU tensors, syncing only once per epoch (for `target_kl`) and once at the end of `optimize_ppo_batch` (cuts ~768 syncs/rollout to ~5).
   - Enable `torch.backends.cuda.matmul.allow_tf32 = True` and `Adam(..., fused=True)` on CUDA.
4. **Hybrid GPU-resident `RolloutBatch` (`vec_env_runner.py`):**
   - Plain NumPy `torch.from_numpy` tensors are pageable, so `.to(device, non_blocking=True)` blocks on driver staging copies (`619 ms`, 9.5%).
   - Full rollout payload size is `~127 MB` (`N=64, E=50, A=6`) to `~556 MB` (`N=128, E=100, A=20`), fitting easily in L4 (23 GB) / A100 (40/80 GB) VRAM.
   - *Safety constraint:* Keep the tiny CSR offset tensors (`~1–2 MB`) on **CPU** so `max_e`, `max_m`, and `total_mb` compute with zero CUDA syncs; move only the large payload arrays to GPU once per rollout and gather directly on GPU.

### RL Sample Efficiency & Scaling Notes
- **Colab vCPU limits:** L4/A100 VMs have **12 vCPUs (6 physical cores)**; Free T4 has **2 vCPUs** (High-RAM T4: 8). On L4, `--num-envs 128 --mini-batch-size 512` gives **+25.5% steps/s** (`1,258 → 1,579`) while preserving 32 gradient steps/epoch, whereas `N=256, mb=1024` adds only +1.6% (`1,605 sps`) while halving policy updates per hour. Always validate **score/fame vs. wall-clock hours**, not just steps/sec.
- **`pure_neural_skill_curriculum` reward-scale shift:** Phases 1–7 use `fame_delta_scale=5.0` while Phase 8 switches to `_official_score_reward()` (`game_score_delta_scale=1.0`), causing a critic target-scale shift at Phase 8 (already avoided in `solo_conquest_mixed_curriculum`).
- **Distributional critic & optimizer:** `value_symlog_max=6.5` (`±664`) leaves ~25–30 of 65 bins in rarely visited tails; `Adam(eps=1e-8)` and `--entropy-floor 0.0` are candidates for future RL tuning experiments.

---

## 4. Prioritized Optimization Roadmap

### Phase 1 — Quick Wins (Zero Behavioral / Learning Risk)
- [x] Document audit findings & live L4 baselines in `docs/plans/rl-training-performance-audit.md`
- [x] **Rust:** `UndoStack::new_checkpoint_tracker()` in `SingleEnv::try_new`/`reset`, `auto_resolve_higher_level_setup`, `step_search_state`, `combat_search.rs`, `commerce_search.rs` (keeping `UndoStack::new()` in shared `training_scenario.rs` helpers for interactive `mk-server` drills)
- [x] **Rust:** Narrow `redact_hidden_info_for_viewer` hex-token check to unrevealed rampaging enemies (zero-clone solo encode)
- [x] **Rust:** Cache `last_live_score` on `SingleEnv` (halves `calculate_solo_live_score` calls)
- [x] **Rust:** Enable `lto = "thin"` in `packages/engine-rs/Cargo.toml` `[profile.release]`
- [x] **PyTorch:** Checkpoint-compatible dynamic unified embedding lookup in `_encode_entity_vocab_ids`
- [x] **PyTorch:** CUDA-safe zero-extra-sync NaN guard in `choose_actions_batch`
- [x] **PyTorch:** Pass `output_size` to `repeat_interleave` & remove `numel()` branches in `_pool_masked_csr`
- [x] **PyTorch:** GPU tensor accumulation in `optimize_ppo_batch`, GPU `ent_coef` floor, CUDA `Adam(fused=True)`, `allow_tf32=True`, vectorized `evaluate_search_batch` masked softmax
- [x] **PyTorch:** Hybrid CPU-offsets / GPU-payloads `RolloutBatch` for zero-copy per-minibatch GPU slicing
- [x] **Observability:** Lightweight phase-timing logging (`--profile-phases` + TensorBoard `perf/*` scalars in `train_rl.py` / `vec_env_runner.py`)

### Phase 2 — Medium Refactors
- [x] Bucket-pad `max_entities` & `max_actions` (multiples of 16) + opt-in `torch.compile(dynamic=True)` over the pure-tensor GPU dense core (`--compile` / `--no-compile` in `train_rl.py`)
- [x] Replace `EntityIndexMap`'s `BTreeMap<String, usize>` on the hot `encode_step_v2` path with zero-allocation `BorrowedEntityIndexMap` & parallelize `BatchOutputV2::pack` with Rayon
- [x] Skip exporting ~15 eval-only NumPy arrays from `PyVecEnv::step_batch(..., include_eval_stats=False)` during RL training rollouts

### Phase 3 — Bigger Refactors
- 2-pool double-buffered rollout pipelining (overlap CPU Rust `encode_batch`/`step_batch` for pool A with GPU `choose_actions` for pool B — zero policy lag)
- Optional 1-step-lagged async rollout/PPO overlap (Sample Factory / PufferLib pattern)
