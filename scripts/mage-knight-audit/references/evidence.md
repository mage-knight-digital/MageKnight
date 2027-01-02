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

## Independent verification

Take one cause at a time. A second person or agent should start from the rule and fixture before reading the proposed fix. If you discovered it, save the candidate for another reviewer. A second run by the same author establishes repeatability.

1. **Identify the claim.** Use the [worksheet commands](../SKILL.md#verify-one-finding-before-proposing-an-issue). Each cited failure starts as `pending`. Merge the `checks` lists of failures that one correction would fix, then remove the extra entries. Use each failed name exactly once. If one assertion stops a test, split later predictions into independent checks in a new experiment. A related code smell needs its own witness.
2. **Try to disprove it.** In `rule`, cite the controlling text, including exceptions. In `counterevidence`, give the strongest justification for the observed result and what resolved it or remains uncertain. A nearby implementation or ticket can suggest a hypothesis. It cannot override the rule. See [scoring examples](first-rotation.md#scoring-first).
3. **Replay the evidence.** Run the [saved experiment](runner.md#useful-commands) at its recorded revision, then check the current target before proposing a fix. In `replay`, identify the revision, seed, players, actions, failure location and actual versus expected result. For `controls`, cite passing names from the same review that isolate the disputed variable. If no suitable control exists, run a fresh experiment with both checks and link it from the pending entry.
4. **Prove reachability.** Set `setup` to `from_setup` for ordinary setup followed only by legal actions. Use `injected` for edited hands, board, flags or other relevant state, even if the engine checked the last action. Upgrade to `legal_trace` only with a separately replayable legal sequence that establishes the relevant preconditions. Cite it in `replay`. Use `unknown` when unsure.
5. **Decide independently.** Fill `independent_reviewer` with a reviewer or session identifier, and `claim` with a short, falsifiable statement. Use `confirmed` for a rule violation with a legal path and passing control, `ambiguous` for conflicting interpretations, `rejected` for a disproved claim or `duplicate` for a cause already tracked elsewhere. Include the numeric `issue` whenever filed. A linked confirmed bug stays linked. Never open it again.
6. **Check novelty separately.** For a proposed new issue, document the search above in `tracker`, using a YYYY-MM-DD date for `checked_on`, and record per-cause queries and results in `root_cause_search`. Keep `complete` false if any scope was inaccessible, truncated or stale. A confirmed defect can remain on hold. Refresh this evidence before publishing.

The validator checks names, outcomes, provenance and required fields. The reviewer remains responsible for the rule, the legal path, independence and search quality. Return the checked worksheet path and the next unresolved question, including on read-only assignments.

## Report to the requester

Rank by consequence, reachability and confidence. For each verified new defect give an issue title, severity, affected scenarios, rule, outcome, minimal replay, file and line references, cause, corrective direction, regression coverage and distinction from known scope. Separate prior-ticket evidence, shared causes, suspicions, clean results and coverage limitations. Report the revision, seeds, caps and build failures. State whether the actual checkout stayed unchanged. Do not treat a mutation survivor as a gameplay finding.

A replay-only or method-development session need not repeat the live tracker review unless the user requests it or the agent is making a newness claim.
