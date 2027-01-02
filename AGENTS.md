# AGENTS.md

Shared instructions for coding agents working in this repository.
**Maintenance rule:** Keep this file concise (<150 lines). Only add repo-wide commands, cross-cutting invariants, or recurring agent footguns — never append per-feature specs, enum counts, or file inventories (put domain specs in `docs/reference/` or code docstrings).

## Git, Worktrees & PRs

- **PRs always target `main`.**
- **Worktrees:** Commit to the worktree branch (temporary; `main` is source of truth). When asked to merge to `main`, commit on the worktree branch first, then merge into `main` from the main repo.
- **Worktree binary assets:** `packages/client/public/` is gitignored and auto-symlinked by `.githooks/post-checkout`. If missing in a worktree, run:
  ```bash
  MAIN_REPO="$(git worktree list --porcelain | head -1 | sed 's/worktree //')"
  ln -s "$MAIN_REPO/packages/client/public" packages/client/public
  ```
- **Commits & Issues:** Tracked in [GitHub Projects](https://github.com/users/eshaffer321/projects/1). Use conventional commits with issue refs (`feat: implement mandatory card play (#32)`) and `Closes #XX` in the PR body.

## Build, Test & Verification Commands

`.githooks/pre-push` enforces `cargo clippy --workspace --exclude mk-python -- -D warnings`, `bun run lint`, and `bun run test:fast`.

```bash
# Rust engine (excludes mk-python cdylib, which requires .venv + maturin)
bun run test:fast                                                                                      # Fast workspace tests (dev-opt)
bun run test                                                                                           # Full workspace tests (matches CI)
cargo test --manifest-path packages/engine-rs/Cargo.toml -p mk-engine <filter>                         # Targeted crate/test run
cargo clippy --manifest-path packages/engine-rs/Cargo.toml --workspace --exclude mk-python -- -D warnings

# Client, shared & type generation
bun run build                                             # Build all JS/TS packages
bun run typecheck                                         # Build shared + typecheck shared & client
bun run lint                                              # oxlint --deny-warnings
bun run generate:rust-types                               # Regenerate TS types from mk-server

# Local dev, CLI & Playwright E2E
bun run dev                                               # Rust WebSocket server + React client
bun run cli                                               # CLI game runner (release)
bun run test:e2e                                          # Playwright E2E (see e2e/AGENTS.md for build prereqs)
```

## Engineering Policies

### Red-Green-Refactor for Bug Fixes
1. **RED:** Write a single failing test reproducing the bug; run it and confirm it fails. Do not mix already-passing tests into the RED step.
2. **GREEN:** Implement the minimal fix; confirm the test passes.
3. **REFACTOR:** Clean up and add regression tests for related edge cases.

### No Magic Strings
Use exported constants for domain/wire identifiers — never raw string literals in comparisons, match arms, struct literals, or Rust tests.
- Rust entity IDs live in `mk_data::{cards::CARD_*, enemies::ENEMY_*, scenarios::SCENARIO_*, skills::SKILL_*, tactics::TACTIC_*, units::UNIT_*}` (and `*_IDS` collections).
- Inline UI-only labels (`Container.label`, CSS classes, `data-testid`) are exempt.

### Lint Error Policy
Fix root causes — never suppress with `#[allow(...)]`, `// eslint-disable`, `@ts-ignore`, `@ts-expect-error`, or weaken linter configs. Only bypass for a genuine external edge case (e.g., broken upstream types or framework conflict) with an inline comment justifying why.

## Pre-PR CodeRabbit Review

Before opening a PR (or pushing fixes to one), commit your changes and run CodeRabbit locally from the repo root. `--committed` ignores uncommitted edits; pass `.coderabbit.yaml` and `.coderabbit/instructions/*.md` via `-c` (using `-c` overrides `.coderabbit.yaml` auto-discovery and skips PR-wide `.coderabbit/pre-merge-checks/*.md`):

```bash
coderabbit review --agent --deep --committed --base origin/main -c .coderabbit.yaml .coderabbit/instructions/*.md
```

- Fix real bugs and missing/weak tests, commit fixes, rerun verification commands, then rerun CodeRabbit **once** with `--fresh` (`--deep --committed --fresh`) so it doesn't reuse the prior checkpoint.
- Stop after that second run; ticket structural/tech-debt items instead of chasing nits.
- Write or update the PR body *before* pushing (editing while CodeRabbit runs makes checks inconclusive).

## Repository Map & Scoped Guides

Read the relevant scoped guide when working inside a subsystem:

| Path | Scope & Guide |
|---|---|
| `packages/engine-rs/` | Primary Rust game engine, `mk-server`, `mk-cli`, RL env → **[packages/engine-rs/AGENTS.md](packages/engine-rs/AGENTS.md)** |
| [Engine correctness audits](scripts/mage-knight-audit/SKILL.md) | Use [the role shortcuts](scripts/mage-knight-audit/SKILL.md#start-a-fresh-chat) `$mage-knight-hunt`, `$mage-knight-verify` or `$mage-knight-fix`. Run `python3 scripts/mage-knight-audit/audit.py next` or `verify` to resume. Require independent verification per cause before proposing a ticket or fix. |
| `packages/client/` | React + PixiJS frontend |
| `packages/shared/` | Shared UI types, hex/terrain utils, Rust event narration |
| `packages/python-sdk/` | Python/PyO3 RL training & replay viewer → **[packages/python-sdk/AGENTS.md](packages/python-sdk/AGENTS.md)** |
| `e2e/` | Playwright end-to-end suite → **[e2e/AGENTS.md](e2e/AGENTS.md)** |
| `docs/README.md` | Board-game rules (`docs/rules/`), expansion/mechanic specs (`docs/reference/`), and design notes (`docs/design/`) |
| `.coderabbit/instructions/` | Path-scoped review invariants (`mk-engine`, `rust-idioms`, `client-and-shared`, `test-integrity`, `anti-slop`) |
