---
id: anti-slop-architecture
name: Anti-Slop Architecture & Drift
mode: error
paths:
  - "**/*.rs"
  - "**/*.ts"
  - "**/*.tsx"
  - "**/*.py"
exclude:
  - "**/dist/**"
  - "**/node_modules/**"
  - "**/target/**"
  - "**/.venv/**"
---
Evaluate the PR as a whole for locally plausible changes that degrade global codebase coherence or add unnecessary complexity.

Fail if the PR:
1. Introduces a duplicate helper or divergent pattern for non-trivial logic already solved elsewhere in the repository — such as multi-step business rules, state derivation, serialization, or error/config handling (cite both the new PR path and the existing repo counterpart). Do not fail on trivial single-expression predicates, field checks, or short iterator filters that are clearer inline.
2. Adds hollow abstractions: single-implementation traits/interfaces, pass-through facade/adapter layers, speculative factories or test-only public API wrappers with no real indirection need, or defensive boilerplate for states prevented by the type system or upstream invariants. Do not fail on small named domain predicates or thin module/crate-boundary delegation helpers that clarify a domain rule or keep call sites cohesive.
3. Leaves dead code, orphaned files, or half-migrated patterns behind from a refactor.

Pass if abstractions earn their keep and changes align with existing repository patterns.

Never fail for formatting, style preferences, optional cleanups, speculative suggestions, or micro-refactors (such as extracting vs. inlining a single-line predicate). For any failure, cite exact `file:line` references, state the concrete failure mode or maintenance cost, and describe the minimal clean fix.

Evaluate strictly against the current PR diff and repository state. Never retain a prior FAIL when earlier assessment details are unavailable or no concrete current-state `file:line` violation exists.
