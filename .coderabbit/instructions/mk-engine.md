---
id: mk-engine
name: Engine Core Invariants
paths:
  - "packages/engine-rs/crates/mk-engine/src/**"
---
Focus on core `mk-engine` invariants:

- Enumeration-vs-execution parity between legal action generation and action execution.
- Deterministic `BTreeMap` iteration order (never rely on `HashMap` iteration).
- Explicit `RngState` threading on all randomness.
- Validating transactions in full before mutating `GameState` or `UndoStack`.
- For scoped refactor PRs, respect existing rulebook and deck behavior pinned by existing tests rather than flagging pre-existing behavior outside the PR scope.
