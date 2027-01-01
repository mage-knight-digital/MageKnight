# Choosing the next test

Choose one independently checkable statement. Start with the rule and the most likely way the proposed counterexample could be legal. Both a clean result and a counterexample should help the next investigator.

| Method | Operational question | Example or next extension |
|---|---|---|
| Adversarial rule check | Can the player do what the rule allows, and only that? | Derive units eligible for Heal 1 before inspecting the menu. Verify both outcome and missing choices. See [effects](../assets/probes/audit_effects.rs). |
| Differential | Do the checked action, independent evaluator and observation agree on the same position? | Compare attack success to the printed total and Armor, then inspect both encoders in [features](../assets/probes/audit_features.rs). Shared helpers are one source of evidence. |
| Property-based | What should hold for every member of a bounded input family? | [Combat](../assets/probes/audit_combat.rs) checks 625 elemental pools against eight masks and four incoming elements. Extend dimensions selectively. Save any failing tuple, including the smallest values on each side of the threshold. |
| Metamorphic | Which change should preserve a selected outcome? | [Reverse two sideways plays](../history/20270101T045933Z-2f4979cc-05vv0l7c/audit_experiment.rs). Compare remaining cards and Move. Require the play area to change order. An order-sensitive trigger can invalidate the symmetry. |
| Interaction | Does a combination fail when both components work alone? | Build a four-case table with neither modifier, each alone and both. Try origin by card, skill and Unit where the printed rule is identical. Check eligibility before totaling. |
| State machine | Can a sequence lose an effect, hand off to the wrong player or loop? | Run forced versus explicit choices, then interrupt one with another pending. Log owner, active player, pending type, next choices and grant counts. See [multiplayer](../assets/probes/audit_multiplayer.rs). A repeated state needs a progress analysis. Undo loops and voluntary passes are legitimate. |
| Conservation | Which resources move, appear or disappear by rule? | [Conservation](../assets/probes/audit_conservation.rs) checks exact transfers and replay. For artifacts include temporary reveal, selection, destruction and return-to-bottom zones. For wounds include supply, unit poison and discard effects. |
| Mutation | Would a plausible wrong implementation escape the check? | Run the two rounding mutations. For another rule, choose a passing control, alter one boundary only in an isolated archive, require compilation and failure at the intended assertion, restore and rerun the control. |

## Minimize a failure

1. Fix the revision, scenario, seed, hero order and variant options. Log checked actions and relevant choices. Include the action that should exist if enumeration is wrong.
2. Shorten the trace while keeping all prerequisites legal. Recalculate dynamic indices from stable IDs. Reject reductions that fail earlier or for another reason.
3. Fork the last common legal state. Toggle one factor that should change the result or preserve it according to the rule. Confirm the failure is independent of incidental ordering.
4. Start a second run from setup. A short fixture helps isolate causation. A complete checked replay establishes reachability. Keep the two pieces of evidence distinct.
5. Save a narrow assertion at the wrong outcome and a control aimed at the strongest alternative explanation. When code changes, verify the same branch still executes before concluding a fix.

For a future extension, choose gaps from [the topic list](../assets/topics.json) or the records under the shared history. Those files contain hypotheses, not bug claims.
