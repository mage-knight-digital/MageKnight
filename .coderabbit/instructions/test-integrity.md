---
id: test-integrity
name: Test Integrity (Real vs. Theater)
paths:
  - "packages/engine-rs/**/tests/**"
  - "packages/client/__tests__/**"
  - "packages/shared/__tests__/**"
  - "packages/python-sdk/tests/**"
  - "**/*.test.ts"
  - "**/*.test.tsx"
  - "**/*.spec.ts"
  - "**/*.spec.tsx"
---
Audit tests for real behavioral verification rather than coverage padding:

1. **No Test Theater**
   - Flag tests that heavily mock the system under test, assert on internal implementation details instead of observable behavior, or are tautological (would still pass if the core logic broke).

2. **Isolation & Assertion Strength**
   - Flag fixtures where an earlier guard masks the validation or failure path under test.
   - Flag weak assertions (e.g., checking non-empty/truthy or only checking no-error when a concrete state transition or invariant should be asserted).

3. **Coverage of Critical Paths**
   - Flag new critical logic, state transitions, or bug fixes in the PR that lack a behavioral test exercising the actual failure mode.

4. **No Magic Strings**
   - Enforce exported or local ID constants instead of raw string literals in Rust tests.
