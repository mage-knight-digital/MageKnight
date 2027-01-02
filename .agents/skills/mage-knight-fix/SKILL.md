---
name: mage-knight-fix
description: Implement independently confirmed Mage Knight audit fixes. Use to resume the fix queue or work on a verified issue, preserving existing branches and PRs.
---

# Fix verified gameplay bugs

Use only in the MageKnight repo. Fetch `origin/main` and inspect its audit history in a clean worktree. Preserve existing work. Read `AGENTS.md`, `packages/engine-rs/AGENTS.md` and `scripts/mage-knight-audit/SKILL.md`.

```sh
python3 scripts/mage-knight-audit/audit.py verify
```

1. Inspect individual findings in `scripts/mage-knight-audit/history/*/verification.json`. Exit 1 may concern unrelated findings. Exit 2 needs investigation. Use decisions on main or an independent handoff explicitly supplied by the user.
2. Select the requested issue or the highest-impact open issue with a `confirmed` verdict for that exact behavior. Check GitHub and current main for earlier fixes and active PRs. Reconcile overlapping worksheets by cause and scope. Hold disputed or unconfirmed behavior. Keep unfiled `READY FOR ISSUE REVIEW` items in the proposal queue until linked to an issue.
3. If nothing qualifies, report the missing evidence or pending handoff and stop. Otherwise reuse the existing fix branch when appropriate, or start a dedicated branch from current main. Avoid duplicate PRs and preserve unrelated edits.
4. Follow the repo's red-green-refactor workflow. Confirm the problem still exists on main. Reproduce on the unfixed base, make the smallest correction, and run regression tests and matched controls. Keep the independent verdict intact.
5. Prepare one focused fix PR against `main` at a time. Follow repository checks before publishing or updating a PR when requested. Report the issue, evidence, regression result, PR or branch and remaining queue. Leave issue filing and merging to explicit user requests.
