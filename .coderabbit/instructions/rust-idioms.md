---
id: rust-idioms
name: Rust Idiomatic Fit & Inline Tests
paths:
  - "packages/engine-rs/**/*.rs"
---
Check Rust code for idiomatic fit, ownership clarity, and inline test integrity:

1. **Idiomatic Fit & Language Friction**
   - Flag fighting the type system or borrow checker: gratuitous `.clone()`, stringly-typed comparisons where branded IDs, enums, or exported constants exist (No Magic Strings policy), `HashMap` where deterministic `BTreeMap` iteration matters, or tangled state ownership.
   - Flag literal translations from TypeScript/OOP patterns where standard Rust idioms (enums, `Option`/`Result` combinators, iterators, explicit borrows) are cleaner.

2. **Inline `#[cfg(test)]` Integrity**
   - Apply strict test-integrity scrutiny to `#[cfg(test)]` modules inside source files: flag tautological assertions (would stay green if the core logic broke), tests coupled to private implementation details instead of observable behavior, and fixtures where an earlier guard masks the validation or branch under test.
