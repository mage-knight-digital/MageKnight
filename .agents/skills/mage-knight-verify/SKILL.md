---
name: mage-knight-verify
description: Independently verify Mage Knight audit findings. Use to challenge pending or disputed claims, replay evidence and record verdicts before implementation.
---

# Verify audit findings

Use only in the MageKnight repo. Fetch `origin/main` and start from it in a clean worktree, preserving any ongoing work. Read `AGENTS.md`, `packages/engine-rs/AGENTS.md`, `scripts/mage-knight-audit/SKILL.md` and its `references/evidence.md`.

```sh
kit=scripts/mage-knight-audit
python3 "$kit/audit.py" verify
```

Exit 1 means some decisions remain open. Exit 2 means invalid or missing evidence. The command checks records only. Replay the experiments yourself. Count distinct causes rather than treating each pending check as a new bug.

- Review the requested batch or work through outstanding findings, starting with high-impact cases and fixes already in review. Check open verification PRs for work in progress. If the user names an unmerged evidence PR, inspect its exact revision separately. Do not review your own discoveries or fixes.
- Group failures by cause. Read the rule and exceptions before judging a proposed fix. Try to prove the engine right. Replay the witness and a matched control at the recorded revision and against current main. Require a legal path for confirmation. Distinguish injected state, untested variants and assertions never reached.
- Use the existing worksheet or generate a template only when missing. Preserve original evidence and unrelated decisions. Record each verdict, issue number if known and remaining uncertainty. Check novelty separately. Follow up with a new experiment when needed.
- Validate the worksheet with `verify`, then run `python3 -B scripts/mage-knight-audit/test_runner.py`. Prepare a verification-only PR against `main` and publish when requested. Report confirmed open issues suitable for fixes, possible new tickets, blocked cases and the next checkpoint separately. Leave engine code, tickets, fix PRs and merging alone.
