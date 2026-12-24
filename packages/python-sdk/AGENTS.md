# Python SDK — AGENTS.md

Standalone Python package for RL training, simulation sweeps, and replay viewing backed by the native Rust engine via PyO3 (`mk_python`).

## Setup & Native Rebuild

Always activate `.venv` before running tests or CLIs:

```bash
cd packages/python-sdk
python3 -m venv .venv
source .venv/bin/activate
python3 -m pip install -e ".[dev,rl,viewer]"
```

If `mk_python` is missing or Rust engine code changed, rebuild with `maturin` (included in `dev` extra) while `.venv` is active:

```bash
cd ../engine-rs && maturin develop --release && cd ../python-sdk
```

## Commands

```bash
# Tests
python3 -m unittest discover -s tests -p 'test_*.py'
python3 -m unittest tests.test_rl_features
python3 -m unittest tests.test_rl_features.TestRlFeatures.test_some_method

# Training & simulation (after pip install -e ".[rl]")
mage-knight-train-rl --episodes 100 --hero arythea
mage-knight-train-rl --ppo --episodes 1000 --batch-episodes 16
mage-knight-train-rl --ppo --episodes 500 --resume training/runs/baseline/checkpoints/policy_final.pt
./scripts/train start baseline -- --episodes 10000    # Also: stop | status | list
mage-knight-run-native --seed 42 --hero arythea
mage-knight-run-native --start-seed 1 --count 100
./scripts/run-tensorboard                             # tensorboard --logdir training/runs
```

## Key Invariants & Gotchas

- **Rust-sourced encoding & vocabularies:** State/action encoding runs in Rust (`mk-features` via `mk_python.encode_step()`). All entity ID vocabularies live in `mk-features/src/vocab.rs` and are loaded eagerly by `sim/rl/vocabularies.py` via `mk_python.get_vocabularies()` — do not maintain duplicate Python ID lists.
- **Training run directory resolution:** Runs live under gitignored `training/runs/<name>/` (`run_config.json`, `training_log.ndjson`, `tensorboard/`, `checkpoints/`). Resolution priority: explicit `--checkpoint-dir` > `--resume` (walks up one level if checkpoint is inside `checkpoints/`) > auto-generated `training/runs/run-{YYYYMMDDTHHMMSS}`.
- **Optional extras:** RL dependencies live in `.[rl]` and the Flask artifact viewer lives in `.[viewer]`.
