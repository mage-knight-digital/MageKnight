---
id: test-integrity
name: Test Integrity (No Test Theater)
mode: error
paths:
  - "**/*.rs"
  - "**/*.ts"
  - "**/*.tsx"
  - "**/*.py"
  - "packages/python-sdk/src/**/*.json"
exclude:
  - "**/dist/**"
  - "**/node_modules/**"
  - "**/target/**"
  - "**/.venv/**"
---
Inspect tests added or modified in this PR alongside production code changes to verify real behavioral coverage rather than coverage padding.

Fail if:
1. Production behavior changes or bug fixes lack a behavioral test that would fail if the core change were reverted or broken.
2. Added or modified tests are test theater: tautological assertions, heavily mocked internals that bypass the logic under test, or fixtures where an earlier guard masks the target validation.

Pass if tests verify observable behavior cleanly, or if the PR is strictly non-behavioral (docs, config, formatting, or a refactor already covered by existing behavioral tests).

For any failure, cite exact `file:line` references and identify the specific untested invariant or masked path.

Evaluate strictly against the current PR diff and repository state. Never retain a prior FAIL when earlier assessment details are unavailable or no concrete current-state `file:line` violation exists.
