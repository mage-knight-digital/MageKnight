# mage-knight-sdk

Python SDK for Mage Knight RL training and game simulation, powered by a native Rust engine via PyO3.

## Features

- Native Rust game engine (no server required) exposed to Python via PyO3.
- REINFORCE and PPO policy gradient training with TensorBoard logging.
- Rust-side feature encoding for high-throughput training.
- Random-policy game runner for smoke testing and seed sweeps.
- Organized training artifact layout with auto-naming and smart resume.
- Frozen held-out skill evaluation, checkpoint leaderboard, and adaptive curricula.

## Install

```bash
cd packages/python-sdk
python3 -m venv .venv
source .venv/bin/activate
python3 -m pip install -e ".[dev,rl]"
```

The `dev` extra installs `maturin` for building the native Rust engine (`mk_python`):

```bash
cd ../engine-rs
maturin develop --release
cd ../python-sdk
```

## Quick Start

### Run a single game (random policy)

```bash
mage-knight-run-native --seed 42 --hero arythea
```

### Run a seed sweep

```bash
mage-knight-run-native --start-seed 1 --count 100
```

### Programmatic usage

```python
from mage_knight_sdk import run_native_game, RunResult

result: RunResult = run_native_game(seed=42, hero="arythea", max_steps=5000)
print(f"Outcome: {result.outcome}, Steps: {result.steps}, Game ID: {result.game_id}")
```

## RL Training

Train a policy gradient agent against the native Rust engine. Supports both REINFORCE (per-episode updates) and PPO (batched updates with GAE).

**Install RL extras:**

```bash
pip install -e ".[rl]"
```

**Train:**

```bash
# Direct CLI (auto-generates run directory under training/runs/)
mage-knight-train-rl --episodes 100 --hero arythea

# PPO training
mage-knight-train-rl --ppo --episodes 1000 --batch-episodes 16

# Resume from checkpoint
mage-knight-train-rl --ppo --episodes 500 --resume training/runs/baseline/checkpoints/policy_final.pt

# Named run via session manager (detaches, survives shell exit)
./scripts/train start baseline -- --episodes 10000
./scripts/train stop
./scripts/train status
./scripts/train list
```

### Training Directory Layout

```
training/
  runs/
    baseline/                    ← one directory per experiment
      run_config.json            ← frozen config at training start
      training_log.ndjson        ← per-episode metrics (appended)
      tensorboard/               ← TensorBoard events
      checkpoints/               ← model snapshots
        policy_ep_000100.pt
        policy_final.pt
      train.log                  ← stdout/stderr (scripts/train only)
    run-20260223T093000/         ← auto-generated name (direct CLI)
```

- Checkpoints and logs are separated — checkpoints in `checkpoints/`, everything else at run root.
- `run_config.json` records policy/reward config and CLI args for reproducibility.
- **Resume** derives the run directory from the checkpoint path automatically.
- Rewards are configurable: fame deltas (dense), step penalty, and terminal bonuses/penalties. See `sim/rl/rewards.py`.

#### PPO distributional critic & reward-normalization units

By default (`--reward-norm none`), PPO disables `RunningMeanStd` reward scaling
and trains a symlog two-hot distributional critic (`DistributionalValueHead` with
65 symmetric bins over `[-664, +664]` in linear game-score space) via
cross-entropy loss directly against unscaled returns. `value_head.expected_value`
returns exact linear-space expectations `sum_k softmax(logits)_k * c_k` at
inference, GAE, and MCTS boundaries with zero clipping on `350+` Solo Conquest
scores and sub-point resolution on low-score drills. Opt-in uncentered RMS
reward scaling (`sqrt(var + mean^2)`, without mean subtraction) remains
available via `--reward-norm rms`; `--resume` automatically restores `"rms"`
mode when the checkpoint contains saved RMS state unless `--reward-norm none`
is explicitly passed.
`reward_breakdown/terminal_fame_raw` records the additive terminal-fame reward
in environment units, while `reward_breakdown/terminal_fame_normalized` records
its post-scaling contribution (`raw` when `--reward-norm none`, or `raw / rms`
when `--reward-norm rms`).
Time-limit bootstrap values are evaluated from the actual post-step state before
the Rust vector environment resets; natural game endings bootstrap with zero.
Run the bounded end-to-end check (including one PPO update, NDJSON/TensorBoard
comparison, and checkpoint round trip) with:

```bash
python scripts/smoke_terminal_reward.py --num-envs 8 --episodes 256
```

### Hypothetical Search Rollouts

The Rust vector environment exposes isolated fork/step/encode handles for future tree-search rollouts. **MCTS safety requirement:** the cheap combat resolver has a confirmed deterministic pessimistic bias—not zero-mean noise—against long-horizon combat lines involving card preservation and multi-contribution blocks in the 40-fixture Oracle diagnostic. MCTS visits cannot average this bias away, so search results that traverse cheap combat must use occasional full-Oracle calibration or a validated leaf-value correction before they are trusted; this mitigation is tracked in [issue #1123](https://github.com/mage-knight-digital/MageKnight/issues/1123).

Standalone PUCT search is implemented by `BatchedMCTS` in `sim/rl/mcts.py`. It batches leaf inference and hypothetical child stepping across independent roots, supports optional root Dirichlet noise and subtree reuse, and is intentionally not connected to PPO rollout collection yet. Run the real-engine timing/demo harness with:

```bash
python scripts/benchmark_mcts.py --num-envs 4 --budgets 16 32 64
```

### TensorBoard

Training automatically logs to TensorBoard when installed (included in `.[rl]` extras).

```bash
# Compare all runs side-by-side:
./scripts/run-tensorboard
# Or manually:
tensorboard --logdir training/runs
```

## Artifact Viewer

Flask web app for inspecting simulation artifacts (action traces, game state snapshots).

```bash
pip install -e ".[viewer]"
mage-knight-viewer
# Open http://127.0.0.1:8765
```

## Skill evaluation and adaptive curriculum

The versioned `mk-solo-skill-v1` (4-round First Reconnaissance) and
`mk-solo-conquest-v1` (6-round Solo Conquest across all 7 heroes + L5/L8 city
assault drills) suites evaluate checkpoints on held-out full games and diagnostic
drills. They record official game score, city conquests, rounds remaining, and
terminal efficiency/resources (including spells, advanced actions, and artifacts),
build offline paired-case leaderboards, and can produce 40-70%-target adaptive
curriculum plans for the normal PPO loop.

```bash
mage-knight-evaluate verify-suite --suite mk-solo-conquest-v1
mage-knight-evaluate run --suite mk-solo-conquest-v1 --checkpoint training/runs/example/checkpoints/policy_final.pt --name example
mage-knight-evaluate adaptive-plan evaluation/results/mk-solo-conquest-v1/example \
  --suite mk-solo-conquest-v1 --episodes 50000 --output evaluation/adaptive/next.json
mage-knight-train-rl --ppo --curriculum-plan evaluation/adaptive/next.json
```

See [evaluation/README.md](evaluation/README.md) for the frozen contract,
promotion gate, baseline registry, and canonical initial results.

## Tests

```bash
source .venv/bin/activate
python3 -m unittest discover -s tests -p 'test_*.py'
```
