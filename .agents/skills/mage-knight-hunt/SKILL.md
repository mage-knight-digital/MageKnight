---
name: mage-knight-hunt
description: Discover new Mage Knight engine bugs. Use for a fresh gameplay audit or another rotation of adversarial experiments. Leave verdicts and fixes to separate reviewers.
---

# Hunt for gameplay bugs

Use only in the MageKnight repo. Fetch `origin/main` and start from it in a clean worktree, preserving any ongoing work. Read `AGENTS.md`, `packages/engine-rs/AGENTS.md` and `scripts/mage-knight-audit/SKILL.md`. Use discovery mode.

```sh
kit=scripts/mage-knight-audit
python3 "$kit/audit.py" next
```

- Unless given a narrower target, cover each topic in the kit’s `assets/topics.json` once this rotation. Resume an unfinished rotation from its saved handoff. Check open evidence PRs for overlap. Use `next` to order the remaining topics and vary the interaction, rule exception or boundary each time. Keep a separate list of completed topics because verification experiments also affect the rotation.
- Read the relevant prior experiments. Write down the rule and what would disprove the hypothesis. Pair the smallest witness with a passing control. Prefer legal play from setup. Name any injected state and distinguish tested cases from inferred variants.
- Follow the kit's `run --extra`, `record` and `share` steps. Save clean investigations too. Leave new failures pending for another reviewer. Count failed checks separately from suspected causes. Do not certify novelty, file tickets, change engine code or merge.
- Prepare an evidence-only PR against `main` following the repository checks. Publish when requested. Report the revision, completed and remaining topics, evidence paths or PR, and the next question. Stop after this rotation.
