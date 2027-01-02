# Operating the audit kit

The scripts use only Python's standard library. They archive `packages/engine-rs` from the requested Git revision into a temporary directory, copy in probes, set separate Cargo output directories and run locked and offline. The runner never fetches branches. Uncommitted changes are excluded and reported. Trusted Rust tests and build scripts execute locally. Build scratch is cleared on normal exit, including a test failure. A history directory retains short, self-contained run records.

## Useful commands

Run from the repository root. To audit a separate local clone, add `--repo /path/to/clone` to `run`. See the [playbook](../SKILL.md) for the complete workflow.

```bash
kit=scripts/mage-knight-audit
prior=/absolute/path/to/a/previous/run

# Compare a revision to the bundled historical observations
python3 "$kit/audit.py" run --rev HEAD

# Compare against a later, reviewed run after fixes have landed
python3 "$kit/audit.py" run \
  --against "$prior/run.json"

# Focused property and mutation checks, plus one scenario walk
python3 "$kit/audit.py" run \
  --domain combat --mutate --sweep first_reconnaissance:110

# All probes and a broad scenario sweep
python3 "$kit/audit.py" run --sweep all

# Add an independent integration test to the full run
python3 "$kit/audit.py" run --extra /absolute/path/to/probe.rs

# Reproduce only an earlier agent's custom integration test
python3 "$kit/audit.py" run \
  --rev COMMIT --domain experiment --extra "$prior/audit_experiment.rs"
```

Domains are `combat`, `conservation`, `effects`, `features`, `multiplayer`, `progression` and `experiment`. Features runs in mk-features. Other tests run in mk-engine. Additional files are copied to a fixed test name and must be standalone. Use stable, unique function names. A replay of a custom test uses the same comparison key. Supply the same experiment when comparing custom runs. Without `--against`, the bundled baseline has no history for a new experiment.

## Reading run results

| Exit | Meaning | What to do |
|---|---|---|
| 0 | All selected checks pass or match known failure signatures. Requested walk and mutation checks raised no alerts. | Read counts. Historical failures may remain. |
| 1 | A new, changed, previously passing or newly green check, an unexpected walk result or a surviving mutation needs review. | Inspect the log and verify the gameplay consequence. |
| 2 | Incomplete run, missing tests, tooling failure, mutation site drift, skipped walks or invalid input. | Repair the harness or environment. Do not claim a gameplay bug from a build or setup error. |

The comparison uses the name, file digest and panic signature, including assertion values where available. A menu change may change the signature without changing the underlying defect. A repeated failure may mask a new cause. Inspect both logs. A newly green result can reflect a fix, setup drift or an expectation that no longer reaches its target. Verify before treating it as fixed. The bundled baseline is immutable. After verifying a fix, prefer an explicit later comparison using `--against` so its recurrence is visible. Tests absent from that reference use the original baseline. Replays do not change approvals or mark findings resolved.

For example, replaying the 53 checks on `0f8b7446` produced 24 newly passing checks and 19 unchanged passes. Three old controls failed, six failures changed and one failure matched. The old Mysterious Box control expects the offer used before #1862. Some Tome of All Spells and reward probes try to select actions that #1865 and #1868 removed or deferred. Inspect the first rejected step before filing a regression. To reproduce the historical comparison point itself, run with `--rev 2f4979cc`.

A passing test whose source differs from its reference is marked `changed probe`. Use identical source bytes to check whether a previously failing test now passes.

`--sweep all` runs four seeds (110–113) per registered scenario. On the original revision this is 348 walks. A walk is capped at 1,100 actions. Limits are reported separately. A capped walk cannot prove termination. Review the earliest suspect step with a single scenario and a focused probe. The weighted policy does not choose Undo for progress. The conservation suite explicitly exercises Undo.

`--mutate` first requires a passing elemental property test. It changes floor to ceiling for inefficient attack and block separately inside an extracted copy, tests each change, restores the source and reruns the control. The result concerns the independent property test alone. A surviving mutation is a test gap, never direct proof of a bug in the submitted revision.

## History

Each run creates a unique folder with commit, toolchain, test copies, logs, results and a blank case. Enter check names as a JSON array. Choose one of the keys from [topics.json](../assets/topics.json). Choose `no mismatch`, `candidate`, `existing` or `ambiguous` for disposition. Tracker limitations may be entered explicitly. A recorded case never automatically becomes a new issue. The recorder checks that evidence exists, source digests match and the disposition agrees with the result. It writes one review per run and refuses an overwrite.

The runner merges the [repository history](../history/) with local runs. The default local path lives under the OS temporary directory and depends on the kit path. Use `--history DIR` on `run`, `next`, `verify` and `status` for persistent local storage outside the worktree. The recorder and handoff commands take exact file paths. They do not need that flag.

`next` prints the newest review, its follow-up and the topic with the fewest reviews. Ties go to the oldest review, then catalog order. Earlier candidates and ambiguous cases stay visible. The rotation measures effort and cannot estimate rule coverage. `status` uses the same rotation to build an offline HTML report with links to the evidence.

`verify` lists findings from recorded reviews that cite failures. The shared copy takes precedence. For a specific run, use `verify PATH/review.json`. It reads an adjacent `verification.json`, defaulting to pending for each cited failure. Use `--template` for blank JSON or `--file PATH` to check a working copy. See [independent verification](evidence.md#independent-verification). No files are written and the topic rotation stays unchanged.

| Verification exit | Meaning |
|---|---|
| 0 | Template printed, no cited failures, or all selected findings have decisions. Read the individual labels before acting. |
| 1 | At least one finding is pending, ambiguous or on hold. |
| 2 | Invalid input or evidence. Check source files, run identity and worksheet fields. |

`share` rechecks the original probe digests and copies an entire reviewed run, including any validated `verification.json`, into a new history folder, excluding raw logs, scratch files and the case template. It refuses to replace an earlier handoff. A shared run keeps its original directory name so it counts once even when the local copy is still available. Keep the folder name intact. When sharing a new experiment use `--domain experiment` for a compact record. Use a separate run for broad sweeps.

To check changes to the harness without Rust or network access, run `python3 -B scripts/mage-knight-audit/test_runner.py` from the repository root.
