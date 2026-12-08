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
   - Flag code that introduces a second, inconsistent way to solve an already-solved problem (error handling, config parsing, logging, serialization, domain helpers) instead of reusing the existing repo pattern. Cite the existing pattern or counterpart.
   - Flag near-duplicate helpers, dead code, or orphaned files left behind from a partial refactor.

2. **Hollow Abstractions & Over-Engineering**
   - Flag single-implementation traits/interfaces, pass-through wrapper layers, and factories that add indirection without a real caller or extensibility need.
   - Flag defensive boilerplate handling states already prevented by the type system or upstream invariants.

3. **Signal-to-Noise Ratio ("AI Voice")**
   - Flag comments or docstrings that merely restate what the code obviously does.
   - Flag bloated docblocks explaining *what* instead of *why*, and stale comments that contradict the implementation.

4. **Evidence Gate**
   - Before commenting, verify the issue is real in context and not an intentional trade-off.
   - State the concrete failure mode or maintenance cost, then give the minimal clean fix. Omit speculative suggestions.
