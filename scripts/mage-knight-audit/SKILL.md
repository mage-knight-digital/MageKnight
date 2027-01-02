---
name: mage-knight-audit
description: Investigate Mage Knight Rust engine gameplay correctness, replay historical failures, or resume an adversarial rules audit from the last agent's evidence.
---

# Mage Knight engine audit

## Start a fresh chat

Open a MageKnight checkout and choose one role per chat. Codex and Antigravity discover the [repository skills](../../.agents/skills/) automatically. Agents without shortcut support can read the linked role directly.

| Codex | Antigravity | Role |
|---|---|---|
| [`$mage-knight-hunt`](../../.agents/skills/mage-knight-hunt/SKILL.md) | `/mage-knight-hunt` | Explore the next rotation and save evidence for a different reviewer. |
| [`$mage-knight-verify`](../../.agents/skills/mage-knight-verify/SKILL.md) | `/mage-knight-verify` | Replay findings, challenge the rules and record independent decisions. |
| [`$mage-knight-fix`](../../.agents/skills/mage-knight-fix/SKILL.md) | `/mage-knight-fix` | Check existing work and fix an independently confirmed open issue. |

Each role reads the shared history on `origin/main`. Merge the handoff PR before expecting another chat to see its results, or give the reviewer the unmerged PR number.

## Resume an investigation

From the repository root, read [AGENTS.md](../../AGENTS.md) and the [engine guide](../../packages/engine-rs/AGENTS.md). Run these commands with Python 3.10 or newer. No installation or previous chat is needed.

```bash
python3 scripts/mage-knight-audit/audit.py verify
python3 scripts/mage-knight-audit/audit.py next
```

Use `verify` to see which claims need a second look. Exit 1 means review is still needed. When continuing an audit, prioritize a high-impact pending claim you did not discover. For the first eight topics, see the [issue-by-issue review plan](references/first-rotation.md). If assigned discovery, use `next` and investigate a different interaction even when every topic has been visited.

Read the linked review and its nearby test. The last agent's follow-up continues that line of inquiry. The suggested topic rotates through [eight areas](assets/topics.json) to explore less-tested interactions. Choose one, unless the user specified a different scope. For the full history, run `python3 scripts/mage-knight-audit/audit.py status` and open the printed HTML path.

The runner reads committed `HEAD` by default. Use `--rev` to pin another local commit. It extracts the engine in a temporary directory and runs Cargo offline. You'll need Git, tar, Rust and cached dependencies for runs. Only run trusted code. Temporary copies isolate build files but do not sandbox execution.

## Replay previous checks

```bash
kit=scripts/mage-knight-audit
python3 "$kit/audit.py" run
```

Inspect the printed run folder's `summary.md`, `run.json` and logs. The [original baseline](history/20270101T151005Z-2f4979cc-lwuzthjj/run.json) at `2f4979cc` has **22 passes and 31 historical failures** across six suites. Several failures can share one cause. Exit 0 means no change was flagged. For a replay-only assignment, report the comparison and leave the rotation unchanged. See [runner commands](references/runner.md) for focused runs, sweeps, mutations and comparisons.

## Investigate one question

1. Read [prior findings and exclusions](references/previous-exclusions.md) and the [evidence standard](references/evidence.md). Before claiming a new bug, refresh tracker coverage and search again by underlying cause after reproducing it. If access is missing, label novelty unverified and continue local testing.
2. Choose a [test method](references/methods.md). Before inspecting implementation behavior, write down the rule, expected outcome, one variable to change and what would disprove your hypothesis. Check card, scenario and expansion exceptions.
3. Write a standalone Rust integration test outside the checkout. Prefer `apply_checked_action` from seeded setup. Check absent legal actions as well as executed actions. Pair a minimal failure with a passing control. Reproduce again from setup and distinguish injected state from reachable play.
4. Run your test with `--extra`, substituting its path for the [saved example](history/20270101T045933Z-2f4979cc-05vv0l7c/audit_experiment.rs) below. Check relevant implementation lines. Keep tooling failures and conflicting rules separate from gameplay defects.

```bash
kit=scripts/mage-knight-audit
python3 "$kit/audit.py" run --domain experiment \
  --extra "$kit/history/20270101T045933Z-2f4979cc-05vv0l7c/audit_experiment.rs"
```

## Leave a handoff

Use the exact run directory printed by the runner. Fill its `case.json` using keys from `run.json` and [this review](history/20270101T045933Z-2f4979cc-05vv0l7c/review.json) as a model. Record deliberate investigations even when clean. Give a specific next question.

```bash
kit=scripts/mage-knight-audit
run=/absolute/path/to/printed/run
python3 "$kit/audit.py" record "$run/case.json"
python3 "$kit/audit.py" next
```

**For a read-only audit**, leave the repository unchanged. Return the run path and review to the user. Local runs default to a temporary directory per checkout. To retain them elsewhere, pass the same external `--history DIR` to `run`, `next`, `verify` and `status`.

## Verify one finding before proposing an issue

Use a fresh reviewer. Read the printed rule and argue the strongest case for the current engine. Independently replay the failure and a matched control. Establish that legal play can reach the setup. Group failures by cause and leave unrelated checks pending. Follow the [verification checklist](references/evidence.md#independent-verification) to fill the worksheet.

```bash
kit=scripts/mage-knight-audit
run=/absolute/path/to/the/original/run
work=$(mktemp -d)
if test -f "$run/verification.json"; then
  cp "$run/verification.json" "$work/verification.json"
else
  python3 "$kit/audit.py" verify "$run/review.json" --template > "$work/verification.json"
fi
# Edit the working copy, then check it
python3 "$kit/audit.py" verify "$run/review.json" --file "$work/verification.json"
```

The command checks recorded evidence only. It never runs Rust or contacts GitHub. Only `READY FOR ISSUE REVIEW` supports proposing a new ticket. Report existing ticket numbers, unresolved rules and missing evidence separately. Publish only with explicit permission.

## Share evidence when requested

**When updating the repo's audit history**, inspect the review, run data and probe for private information. Then save the handoff and include the printed directory in the repository changes.

```bash
python3 "$kit/audit.py" share "$run/review.json"
python3 "$kit/audit.py" next
```

For a new run, place the checked worksheet beside the external `review.json` as `verification.json` before sharing. The optional worksheet can include pending findings. Only `share` writes to the kit. It adds a new folder under [history](history/) with the review, run data, optional worksheet and any custom Rust test. For an already shared run, submit only the worksheet change for review. Preserve previous decisions on other findings and leave the discovery files intact.

Report the revision, ranked findings, competing explanations, prior scope, limitations and evidence paths. Keep engine fixes, issue creation and pushes separate unless requested. Passing these checks cannot establish complete correctness.
