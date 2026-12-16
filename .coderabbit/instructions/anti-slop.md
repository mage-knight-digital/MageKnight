---
id: anti-slop
name: Anti-AI-Slop Filter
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
Review this diff as a skeptical Staff Engineer filtering out locally plausible code that hurts global coherence, idiomatic fit, or maintainability. Ignore formatting, minor naming preferences, and anything already caught by `cargo clippy`, `oxlint`, or `tsc`.

Focus on these dimensions:

1. **Global Coherence & Pattern Drift**
   - Flag code that introduces a second, inconsistent way to solve non-trivial already-solved logic (error handling, config parsing, logging, serialization, state derivation, multi-step domain helpers) instead of reusing the existing repo pattern. Cite the existing pattern or counterpart.
   - Flag near-duplicate non-trivial helpers, dead code, or orphaned files left behind from a partial refactor (skip trivial field checks and optional micro-refactors).
   - Do not demand extracting trivial single-expression predicates, field checks, or short iterator filters into one-line wrappers.

2. **Hollow Abstractions & Over-Engineering**
   - Flag single-implementation traits/interfaces, pass-through facade/adapter layers, speculative factories, and unused test-only public API wrappers that add indirection without a real caller or extensibility need.
   - Flag defensive boilerplate handling states already prevented by the type system or upstream invariants.
   - Do not flag small named domain predicates or thin module/crate-boundary delegation helpers that clarify a domain rule or keep call sites cohesive.

3. **Signal-to-Noise Ratio ("AI Voice")**
   - Flag comments or docstrings that merely restate what the code obviously does.
   - Flag bloated docblocks explaining *what* instead of *why*, and stale comments that contradict the implementation.

4. **Evidence Gate**
   - Before commenting, verify the issue is real in context and not an intentional trade-off.
   - State the concrete failure mode or maintenance cost, then give the minimal clean fix. Omit speculative suggestions.
