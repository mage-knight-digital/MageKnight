# Evidence and deduplication

## Before investigating

Use current repository instructions, the rulebook, card or scenario references, prior reports, GitHub issue history and open pull requests. [Earlier exclusions](previous-exclusions.md) are a dated starting point. Use an authorized GitHub connector or read-only GitHub CLI. The runner works offline and cannot certify novelty.

For an audit claiming new defects, collect all open issues with bodies and comments. Follow every page including nested comments and sub-issues. Check parent links, Project cards including drafts, open PR descriptions and review discussions, and recently closed bugs. Search historical issues and PRs for related words, action types, modifiers, code paths and the behavior after discovery. Record when, what scope, and which records were not accessible. Reading public metadata never implies permission to publish.

Group tracker evidence by mechanical cause, affected behavior and intended corrective change. A new card reproducing the same cause normally extends the existing ticket. If the cited ticket's full intended fix would still leave the counterexample, explain exactly why. A closed feature ticket explicitly requiring the failed behavior deserves a regression note. An unavailable tracker leaves a candidate unverified. Limit quotations and keep private payloads out of portable reports.

## Evidence per case

A case in the shared history points to exact tests. Fill the JSON fields produced by a run. Include a short rationale in each text field. The recorder verifies the existence of the cited checks and test sources. It cannot decide whether the rule interpretation is correct.

- **Rule and scope** — Cite the document and exact lines, exceptions, affected scenario and the pre-action invariant. Document contradictions independently.
- **Replay** — State revision, seed, configuration, minimal checked sequence and whether any setup was injected. Include a failing test and a passing control when available.
- **Observation** — State the expected and actual result with quantities or legal menu differences. Distinguish a panic in a setup helper from failure of the gameplay assertion. Give the most serious attempted disproof.
- **Tracker** — Record related issue or PR IDs, the search date and scope. Explain what would remain after their fixes. Do not promote an uncertain duplicate.
- **Next question** — Identify an untested boundary, extension, or direct falsification.

## Report to the requester

Rank by consequence, reachability and confidence. For each verified new defect give an issue title, severity, affected scenarios, rule, outcome, minimal replay, file and line references, cause, corrective direction, regression coverage and distinction from known scope. Separate prior-ticket evidence, shared causes, suspicions, clean results and coverage limitations. Report the revision, seeds, caps and build failures. State whether the actual checkout stayed unchanged. Do not treat a mutation survivor as a gameplay finding.

A replay-only or method-development session need not repeat the live tracker review unless the user requests it or the agent is making a newness claim.
