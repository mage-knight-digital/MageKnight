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
1. Introduces a duplicate helper or divergent pattern for a problem already solved elsewhere in the repository (cite both the new PR path and the existing repo counterpart).
2. Adds hollow abstractions: single-implementation traits/interfaces, pass-through wrapper layers or factories with no real indirection need, or defensive boilerplate for states prevented by the type system or upstream invariants.
3. Leaves dead code, orphaned files, or half-migrated patterns behind from a refactor.

Pass if abstractions earn their keep and changes align with existing repository patterns.

Never fail for formatting, style preferences, or speculative suggestions. For any failure, cite exact `file:line` references, state the concrete failure mode or maintenance cost, and describe the minimal clean fix.

Evaluate strictly against the current PR diff and repository state. Never retain a prior FAIL when earlier assessment details are unavailable or no concrete current-state `file:line` violation exists.
