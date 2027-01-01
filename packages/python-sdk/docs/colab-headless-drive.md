# Headless Colab GPU & Pure-Python Google Drive v3 Runbook

Hands-free, Mac-orchestrated Google Colab GPU training and evaluation for Mage Knight RL:

- **Fast local SSD I/O:** Training runs on Colab `/content/mk_runs/<run_name>/` — **no** Google Drive FUSE (`drive.mount`) and **no** VM-side `rclone` installs.
- **Zero persisted VM credentials:** Only short-lived OAuth `access_token` payloads (<= 60 min TTL, `scope=drive.file`) are sent to the VM, immediately zero-overwritten, `fsync`'d, and unlinked before any HTTP request.
- **Stdlib-only Mac tooling:** Both `drive_sync.py` and `colab_headless.py` run directly on stock macOS `python3` without activating a virtualenv.
- **Browser workflow untouched:** `scripts/colab_train.py` and `notebooks/colab_train.ipynb` continue working unchanged.

---

## 1. One-Time Mac Setup

### A. Install & authenticate `colab` CLI
Verify the CLI is installed (`~/.local/bin/colab` or on `PATH`) and signed into your Colab Pro/Pro+ account:

```bash
colab usage
colab sessions
```

### B. Configure local `rclone` (`gdrive:`, `scope=drive.file`)
`rclone` runs **on your Mac only** to refresh the short-lived Google Drive OAuth `access_token`:

```bash
brew install rclone
rclone config
# Create remote named: gdrive
# Storage type: drive
# Scope: 3 (drive.file — access only to files created/opened by this app)
rclone about gdrive:
```

### C. Weekly OAuth refresh (Testing-mode OAuth apps)
If your Google Cloud OAuth client is in Testing mode, refresh tokens expire every 7 days (`invalid_grant`). Renew on your Mac in ~5 seconds:

```bash
rclone config reconnect gdrive:
rclone about gdrive:
```

---

## 2. Security Model (Ephemeral Tokens)

1. `drive_sync.py` refreshes `gdrive:` locally via `rclone about gdrive:` + `rclone config dump`, extracting **strictly** `access_token`, `token_type`, and `expiry` (`refresh_token` and `client_secret` are never copied or transmitted).
2. Local temporary token files are written with mode `0600` and zero-overwritten + unlinked in `finally:`.
3. On the Colab VM, `/tmp/.mk_drive_ephemeral_token.json` is read into memory, immediately overwritten with zero bytes, `fsync`'d, and unlinked **before** any Drive API v3 HTTP call, cleared in `finally:`, and checked by `audit_zero_credential_residue()` (verifying zero token files, zero `~/.config/rclone/rclone.conf`, and zero `RCLONE*`/`GDRIVE*` env vars).
4. `colab_headless.py` never passes tokens via `colab exec --env`, wraps every upload+sync in a Mac-side `finally:` remote scrub, and automatically re-mints + retries once if Drive returns HTTP `401` (exit code `42`).

---

## 3. Operational Guardrails & Caveats

- **VM watchdog vs CU billing (`--caffeinate`):** The detached VM supervisor enforces `--max-wall-hours` to stop GPU compute on the VM, while Mac-side `colab stop` stops **Compute Unit (CU) billing**. Keep your Mac awake during multi-hour runs by passing `--caffeinate` (runs `caffeinate -i -w <pid>`) and running inside `tmux`.
- **Graceful `SIGTERM` flush:** On `--cu-cap`, `--balance-floor`, `--max-wall-hours`, or `Ctrl-C`, `colab_headless.py` sends `SIGTERM` to `colab_train.py`'s PID (forwarded to `train_rl.py`), waits up to `--stop-grace-secs` (default `90s`) for atomic `policy_ep_{ep:06d}.pt` flush + `tb.close()`, runs a final full Drive push, and stops the VM in `finally:`.
- **Colab concurrency limits:** Standard Pro+ accounts allow at most **1 L4** session at a time (or **1 L4 + 1 T4/CPU** concurrently). Do not launch two concurrent L4 sessions.
- **Account-wide CU delta caveat:** `colab usage` reports an account-wide CU balance. If another Colab session runs concurrently on the same Google account, `ledger_delta` reflects combined spend across all sessions, so `cu_spent_est = max(ledger_delta, wall_hr * max(observed_rate, tier_min_rate))` is conservative.
- **Canonical local directories:**
  - Run logs, CU ledger, summary, and `--pull-to-mac` downloads: `packages/python-sdk/training/runs/<run_name>/`
  - Evaluation `--pull-to-mac` downloads: `packages/python-sdk/evaluation/results/<suite_id>/<eval_dir>/`

---

## 4. Issue #1676 Copy-Paste Commands

### Dry-Run Preflight ($0, no VM created)

```bash
python3 packages/python-sdk/scripts/colab_headless.py train \
  --run-name c2a-pure-neural-v3 \
  --gpu L4 \
  --curriculum pure_neural_skill \
  --scenario-id first_reconnaissance \
  --dry-run
```

### Stage C2a — `pure_neural_skill` (L4 GPU, 90k eps, constant LR)

Use constant LR (`3e-4`, default — omit `--lr-decay`) so the 65k short combat drill episodes do not consume the cosine LR budget before Phase 6 (`first_recon_full`, 25k eps).

```bash
python3 packages/python-sdk/scripts/colab_headless.py train \
  --run-name c2a-pure-neural-v3 \
  --gpu L4 \
  --curriculum pure_neural_skill \
  --scenario-id first_reconnaissance \
  --hero random \
  --num-envs 64 \
  --rollout-steps 128 \
  --checkpoint-every 500 \
  --cu-cap 30 \
  --balance-floor 100 \
  --max-wall-hours 4 \
  --sync-interval-secs 600 \
  --caffeinate
```

Re-running the exact same command automatically pulls `mage-knight-rl/runs/c2a-pure-neural-v3` from Drive and resumes from the latest `policy_ep_*.pt` / `policy_phase_*.pt` checkpoint.

### Stage C2c — `solo_conquest_ramp` Transfer from Stage C2a (L4 GPU, 200k eps)

Graduates along a single axis per phase: `starting_level` fades `L4 → L3 → L2 → L1` at `[2, 4]` cities, then cities ramp `[2, 4] → [3, 5] → [4, 6] → [5, 8]` at Level 1.

> **Metric reading across ramp phases:** `R=` (`game_score_delta`), `fame=` (`total_fame_delta`), and `cities=` track net progress earned during play and are apples-to-apples across phases. `score=` (`episode/game_score`) is absolute official score, so it naturally includes the starting higher-level loadout baseline (~+25 at L4) and steps down as `starting_level` fades to L1.

```bash
python3 packages/python-sdk/scripts/colab_headless.py train \
  --run-name c2c-solo-conquest-ramp-v1 \
  --gpu L4 \
  --curriculum solo_conquest_ramp \
  --scenario-id solo_conquest \
  --hero random \
  --num-envs 128 \
  --rollout-steps 128 \
  --checkpoint-every 500 \
  --init-weights-drive runs/c2a-pure-neural-v3/checkpoints/policy_final.pt \
  --cu-cap 30 \
  --balance-floor 100 \
  --max-wall-hours 4 \
  --sync-interval-secs 600 \
  --caffeinate \
  -- --lr-decay --lr-schedule cosine --min-lr-ratio 0.2
```

> If `c2c-solo-conquest-ramp-v1` is interrupted and re-run later, `--init-weights-drive` is automatically skipped once a `c2c-solo-conquest-ramp-v1` checkpoint exists on Drive.

### Standalone Frozen GPU Evaluation (`mk-solo-skill-v1` on T4)

```bash
python3 packages/python-sdk/scripts/colab_headless.py eval \
  --suite mk-solo-skill-v1 \
  --run-name c2c-solo-conquest-ramp-v1 \
  --gpu T4 \
  --cu-cap 10 \
  --max-wall-hours 1 \
  --pull-to-mac
```

Or pin an exact checkpoint in Drive:

```bash
python3 packages/python-sdk/scripts/colab_headless.py eval \
  --suite mk-solo-skill-v1 \
  --checkpoint-drive runs/c2a-pure-neural-v3/checkpoints/policy_final.pt \
  --eval-name c2a-final \
  --gpu T4 \
  --pull-to-mac
```

### Pull Run to Mac & Inspect TensorBoard

```bash
python3 packages/python-sdk/scripts/drive_sync.py pull \
  --artifact runs/c2a-pure-neural-v3 \
  --dest packages/python-sdk/training/runs/c2a-pure-neural-v3

python3 packages/python-sdk/scripts/drive_sync.py verify \
  --artifact runs/c2a-pure-neural-v3 \
  --local-dir packages/python-sdk/training/runs/c2a-pure-neural-v3

cd packages/python-sdk && ./scripts/run-tensorboard
```

### Session Status & Emergency Stop

```bash
python3 packages/python-sdk/scripts/colab_headless.py status --run-name c2a-pure-neural-v3
python3 packages/python-sdk/scripts/colab_headless.py stop --run-name c2a-pure-neural-v3
```
