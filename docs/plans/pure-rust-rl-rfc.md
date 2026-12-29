# RFC: one vector environment and a separately evaluated Rust trainer

Status: Decision 1 completed (#1669 retired `rl-core` and `mk-adapter`; `mk-env::VecEnv` is the sole canonical runtime). Decision 2 (Rust trainer) remains deferred. Related: #1221, #1222, #1247, #1253, #1665, #1669.

## Decisions proposed

1. Retain `mk-env::VecEnv` as the canonical runtime (do not remove
   `rl-core` / `mk-adapter` in this RFC PR itself). **Executed in #1669:**
   because `rl-core` and `mk-adapter` had zero production callers and
   `mk-env::VecEnv` was retained unchanged without extracting code from them,
   both unused crates have been retired from the workspace. This decision does
   not require a new model framework.
2. Keep the Python/PyTorch trainer in production. A small Candle experiment
   tests whether a Rust candidate can express attention and PPO gradients; it
   does not establish full-model parity or an end-to-end speedup. Revisit a
   trainer migration only after the larger experiment and workflow gates below.

## Runtime boundary and ownership

`mk-python` wraps `mk-env::VecEnv` for Python rollout, evaluation and MCTS;
`mk-server` and `mk-combat-search` also use `mk-env` scenario setup. The
`rl-core` generic runtime has no production caller in this workspace;
`mk-adapter` implements and tests it. Its `BatchOutput` is a separate copy of
the production packer. The production runtime already owns auto-reset,
pre-reset bootstrap, search state handles, reward/evaluation signals and the
expansion-aware scenario setup used by the server.

Each live environment owns its game, RNG, legal action set, undo and history.
Rayon may step independent environments through exclusive mutable borrows;
encoding through shared borrows requires the underlying data to be `Sync`.
The generic runtime's `unsafe impl Sync` for associated types requiring only
`Send` is unsound: separate environments do not prevent concurrent shared
borrows of the same environment. Do not reuse it. If a generic runtime is ever
needed, require sound `Sync` bounds for shared access or use an exclusive
ownership design, and remove the unsafe implementation.

Keep `mk-env` responsible for game stepping and a typed `StepResult` / batch;
convert to Python's named NumPy arrays only at the binding boundary. Group
game-specific reward and evaluation signals in typed Rust structures rather
than string-keyed generic maps. Preserve existing names and dtypes at the
Python boundary until callers migrate. A generic core would need associated
typed observation and signal types, not a hardcoded `fames` key. Introduce it
only if a second game or runtime is a real consumer. Search is optional: expose
fork/step/encode/drop as a separate capability or trait so ordinary rollout is
not coupled to it. Preserve the current owned, isolated search states and
document their omniscient access to hidden game information.

Extending `mk-env` avoids migrating working consumers and their contracts.
Adapting `rl-core` first would require implementing the same reset, search,
scenario and schema behavior plus fixing its thread-safety boundary; replacing
both would add a third implementation before the parity proof exists. Shared
pure helpers can be extracted where tests establish identical behavior.

## Removal gates (historical / future runtime replacement)

> **Resolution (#1669):** `rl-core` and `mk-adapter` had zero production
> callers and were retired without migrating any production consumer,
> extracting code from them, or modifying `mk-env::VecEnv` / `mk-python`. The
> differential parity matrix below remains the required gate before any future
> change replaces or rewrites `mk-env::VecEnv` or its Python contract.

Before retiring or replacing a production runtime, add differential fixtures against the
current production runtime and cover every consumer, including the Python
extension built from the same source. Compare values, array names, dtypes,
shapes, counts, padding and ordering, not just lengths:

| Case | Required observation |
| --- | --- |
| Seeded scenarios | Full game and each training scenario, multiple heroes and seeds, expansion enabled and disabled where supported; initial game and legal action order match. |
| Steps and reset | Replay identical legal action indices, including oracle settings; compare applied actions, state, observations, signals, auto-reset seeds and subsequent trajectories. |
| Endings | Distinguish ongoing, natural end, early-zero-fame and hard-limit truncations, and engine failure; retain their existing cause codes and flags. |
| Bootstrap | For mixed live/natural/truncated/failure batches, check `bootstrap_indices` map to the true pre-reset truncated observations, not reset states; verify value targets and failure handling. |
| Search | Fork roots and repeated parents, step branches with each combat mode, encode and drop handles; parent/live state, RNG, other branches, handle lifetime and errors stay isolated. |
| Contract | Compare all `BatchOutput` fields, nine pools and counts, scalars, action IDs and target CSR offsets, terminal reward/evaluation signals, and live/search/bootstrap Python dictionaries. Exercise rollout, evaluation and replay. |

`mk-env` marks caught action errors and panics as `game_ended`, reports
`truncated=false`, and records the separate engine-failure cause. Preserve
these observable flags until an independently reviewed contract change
specifies otherwise; the parity gate must distinguish failure from natural end.

## Model framework options

The production baseline is `policy_gradient.py`: nine entity pools, masked
self-attention and action cross-attention, PPO/GAE, checkpoints, evaluation,
MCTS and TensorBoard. Its PyTorch dependency already supports the project's
existing checkpoint and tooling. The candidate below is intentionally smaller
than this architecture.

| Option | Benefits | Costs and unknowns |
| --- | --- | --- |
| Python/PyTorch | Current behavior, mature autograd and working workflows; reference for parity. | Python orchestration and native boundary may cost throughput; measure end-to-end first. |
| [Burn](https://burn.dev/docs/burn/) | Rust-first training and interchangeable backends with autodiff. | New checkpoint/tooling path and backend-specific operator/gradient parity and performance need proof. |
| [tch-rs](https://github.com/LaurentMazare/tch-rs) | Thin libtorch bindings, close to current PyTorch operations. | Native libtorch distribution/version coupling and checkpoint interoperability need verification; Rust wrapper does not remove the C++ runtime. |
| [Candle](https://github.com/huggingface/candle) | Native Rust tensors and autodiff; small candidate tested below. | Operator, gradient, accelerator and full-network support must be validated; Python workflow parity is not automatic. |

## Experiment and results

See `experiments/rl-attention-prototype/` for fixed inputs and weights, a
single-head masked self/cross-attention model, PPO clipped policy loss, critic
loss and entropy, and a PyTorch comparison of logits, values, loss and every
weight gradient. The batch contains different entity/action counts and an empty
pool. It is a kernel feasibility experiment, not the real policy: there are no
entity embeddings, nine-pool architecture, transformer layers, GAE, optimizer
state or full training loop. Reproduction commands and the exact fixture are in
the experiment README.

Four samples on Apple M4 Pro, macOS 26.7.3, Rust 1.95.0, Candle 0.11.0 and
PyTorch 2.10.0 used 20 warmups per framework and sample and one CPU thread
(`RAYON_NUM_THREADS=1`, PyTorch threads 1). The GPU measurement used Candle
Metal and PyTorch MPS; both synchronize before and after the timed loop. Timings
include fixture and autograd graph creation and exclude optimizer steps and
engine interaction. Raw seconds are shown in execution order:

| Device | Iterations per sample | Order | Candle seconds | PyTorch seconds |
| --- | ---: | --- | ---: | ---: |
| CPU | 1,000 | Candle, PyTorch | 0.085519500 | 0.204274166 |
| CPU | 1,000 | PyTorch, Candle | 0.087915542 | 0.199247417 |
| CPU | 1,000 | Candle, PyTorch | 0.087247916 | 0.206022458 |
| CPU | 1,000 | PyTorch, Candle | 0.087434042 | 0.202277250 |
| Apple GPU | 200 | Candle, PyTorch | 1.403621833 | 0.584333666 |
| Apple GPU | 200 | PyTorch, Candle | 1.367043959 | 0.574371583 |
| Apple GPU | 200 | Candle, PyTorch | 1.382547375 | 0.577653833 |
| Apple GPU | 200 | PyTorch, Candle | 1.345766708 | 0.533792208 |

Maximum absolute errors for logits, values, loss and gradient were respectively
7.46e-9, 7.46e-9, 1.50e-8 and 1.87e-9 on CPU; 7.46e-9, 1.50e-8,
1.50e-8 and 3.73e-9 on GPU. These are short samples at a very small shape, with
no statistical confidence interval. CPU and GPU results are separate, not a framework ranking. Both
implementations met the fixture's `atol=2e-6`, `rtol=1e-4` comparison; the
Candle gradient was finite and nonzero and padded-input perturbations did not
change outputs. The experiment does not establish parity or throughput for the
production network or its training workload.

## Phases and operational gates

1. Review this RFC with the maintainer; file only approved implementation
   phases. Keep #1247 and #1222 independent of this work.
2. **Completed (#1669):** `rl-core` and `mk-adapter` have been retired from the
   workspace with zero modifications to `mk-env::VecEnv` or `mk-python`
   (`mk-env::VecEnv` is retained as the sole canonical runtime; no code was
   extracted from the retired crates). No trainer migration is needed for this
   phase.
3. Extend the experiment to actual encoded batches, the full network and
   representative action/pool shapes; compare fixed weights, forward outputs,
   losses, gradients, optimizer updates and multi-step trajectories. Benchmark
   CPU and deployment accelerator with warmup, synchronized timing, versions,
   thread counts and representative end-to-end transitions/second. Establish
   acceptable numerical tolerance and performance goals with the maintainer.
4. Before any production switch, define versioned checkpoint conversion and
   resume including optimizer and RNG state; verify existing `.pt` checkpoints,
   vocabulary versions and seeded continuation. Preserve TensorBoard metric
   names, run configuration and NDJSON, or document a tested compatible
   exporter. Run the existing frozen evaluation suite and MCTS against both
   candidates, compare decisions and reports, and replay recorded seeds and
   applied legal actions. Require an explicit rollback path retaining Python.

The small experiment alone does not authorize a framework migration, delete
code, change a checkpoint format, or establish an accelerator speedup.
