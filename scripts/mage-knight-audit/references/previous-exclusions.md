# Exclusion index at 2f4979cc

Historical notes from 1 January 2027 UTC. Refresh the live tracker before making claims about current coverage. The records below also describe behavior that may have changed.

|Mechanic|Defect to exclude|Intended change|IDs|
|---|---|---|---|
|Combat|Kept summoner attack uses placeholder|Draw summoned token from correct pile|1482|
|Sites|Multi-enemy ruins ignores aggregate pile availability|Aggregate and prevalidate draws|1642 / PR 1738|
|Combat|Paralyze on hero discards at phase end|Discard upon wound|1643|
|Units|Sorcerers bundled ranged attack bypasses modifiers|Apply transformations, siege and physical bonuses|1644|
|Combat|Shield Bash vs Swift excess threshold ambiguous|Resolve formula before changing|1651|
|Setup|Auction and draft overlap|Defer initial tiles, monastery offer, Dungeon Lords secret prompt|1646|
|Multiplayer|Eliminated actor can return interactive skills|Exclude eliminated recipients|1649|
|Level-up|Duplicate hero, common skill can duplicate owned skill|Reject duplicates|1714|
|Offers|Learning missing discounted purchase|Implement both prices and destinations|1750|
|Spells|Flame Wave constant|Scale with enemies|1764|
|Combat|One With The Land pruning, terrain block and boost attribution|Correct legality, terrain and source|1766|
|Card costs|Ritual Attack sacrifice and playability|Remove sacrificed card, enforce eligible choices|1768|
|Crystals|Power of Crystals color gate, bundled sets and boost|Unowned colors, split choices, apply boosts|1769,1781|
|Interaction|Noble Manners and InInteraction condition|Gate fame and reputation correctly|1770|
|Card data|Cold Toughness basic|Physical attack|1773|
|Reclaim|Crystal Joy powered cost, inverted transfer, visibility|Blue cost and correct hand/play area|1774|
|Colors|Four dual-color cards|Identity, matching and choice on discard|1780|
|Combat|Dodge and Weave, Swift Reflexes placeholder|Attack reductions, bonuses, pruning|1783,1784|
|Movement|Tirelessness and movement card bonus|Apply next or all Move bonuses|1785|
|Movement|Savage Harvesting placeholder|Offer discard for crystal on moving|1786|
|Recruitment|Ruthless Coercion placeholder|Optional rep discount and ready loop|1787|
|Scenario|Team One to Return|Add secret Chosen One variant|1372|
|Training|Single-player adapters and future search|Multi-agent routing, training and league support|107,1667,1668,1676,1678,1679|
|UI and infrastructure|Replay, save compatibility, external contact, naming, map presentation|Separate from engine adjudication|962,1136,1330,1713,1652,1653, PRs 1811–14 and 1820|
|Prior audit, turn and modifiers|Last-card cutoff, announce timing, Into the Heat, Learning, Charm, Heroic Tale|Turn start state and consume each installed effect|previous findings 1–3|
|Prior audit, acquisition|Offer order and deck end, Call to Glory replacement, Book of Wisdom zones and automatic crystal|Unify taking cards and selection paths|previous 4,6|
|Prior audit, competitive|Mana Meltdown/Radiance and Mind Read/Steal|Opponent targeting, eligibility, resolve effects|previous 5|
|Prior audit, training|Played cards omitted from owned counts|Count all owned zones|previous 7|

## Closed exclusions by mechanic and fix

- Round timing and depletion, forced retreats and Wound hands → change eligibility, ordering and forfeit #1640 #1650 #1745 #1746.
- Acquisition and economy → offer order #1645, FreeRecruit #1751, slot assignment #1480 #1788, Book #1754, Charm #1748 and Heroic Tale #1749.
- Mana → enforce immediate Invocation #1481, Source Opening #1483, overrides #1758, dual powering #1779, pouch rerolls #1772.
- Opponent interaction → resolve competitive spells #1752 #1753 #1760 #1761, hide tactic draws #1647.
- Combat → Into the Heat absorption #1747, Rush wound draws #1759, defeat bonuses/armor #1782, Ruins crystals #1641, Circlet owned skills #1648.
- Artifact scope and choices → Banner buffs, readiness and fear #1765 #1767 #1778, Horn risk #1771, Sword/Bow #1775 #1776, Staff #1777, sideways and blank plays #1789.
- Training → owned zones #1755, accumulator and encoding #1671, search/visibility #1673 #1677 #1724 #1725.
- Include historical specifications and closed bug reports, including acceptance criteria, non-goals and paginated child lists such as #237.

## Second pass and scope decisions

The table records the initial investigation, including issues closed while the audit was underway. The two later checks agree on 21 open issues, 789 closed issues, 7 open PRs, 280 personal Project items and zero organization Project items. PR #1828 covers the client. Closure alone does not establish a fix.

| Existing scope | Treatment |
|---|---|
| #235 expressly forbids healing through Tome during combat | Cure is a concrete counterexample to the original contract. Keep it with that issue. |
| #202 and PR #859 describe distance-two movement and exploration, and setting aside Magic Talent | Attach the unlimited reach, lost exploration and wrong return zone evidence to the same history. Do not split out a PvP ticket. |
| #236 specifies reveal from the Artifact deck, #1283 covers queue resumption | The Box reads a different zone even with a populated deck. Keep the card-specific failure with #236. |
| #174 next draw-up, #42 dummy skill pool | Keep with prior feature requests. Dummy Skills were described as optional. |
| #713, #708–710, #1776 and #1671 | Group target declaration, Bow transformations, features consuming engine values. Dropping the ordinary played card after declaration requires a different correction. Count both encoders as impact only. |
| #1507, #278, #1316 and PR #1575 | Native Siege double-increment, general ability implementation, borrowing and PvP pooling. Conversion of native Ranged into overlapping PvE buckets survives all four. |
| #534 / PR #1562, #546 / PR #1581 | Lazy setup for marked sites and higher starts. An empty default deck is previously documented. Normal reward loss outside those variants has no corresponding remediation. |
| #83 / PR #1191 | Site Influence allocation and spending accumulated Healing. Generic gain consumes the points before either the unit menu or the player can allocate them. |
| #505 | Ghostly Attacks preserves mid-turn trigger information. A same-turn change to the actual Armor used in combat is separate. |
| #1761 / PR #1809 | Extra-turn language concerns rival Curse wounds. The caster's sustained income skips a new turn entirely. |
| #1714, #1648 | Duplicate ownership and Circlet. A unique own-hero rejection is ineligible as a standard common selection even without any duplicate. |
| #59, #965, #1788, #1244 | Recruitment slot handling, presentation and interrupted level-ups do not implement postponement of a combat reward. Early draws share the same timing root. |
| #1641, #1642 / PR #1738 | Color rewards and enemy piles do not aggregate the number of Artifacts to keep. |

## Previously reported gameplay defects

The historical audit grouped these by cause. Map a failing test back to its group before calling it new, and check the current issue and fix status.

| Root | Primary reproduction |
|---|---|
| Final PvE Attack discards ranged and siege points, including in the encoders | combat::attack_phase_swiftness |
| Level-1 games silently skip ordinary Artifact awards | effects::seed_5_monastery_reward_no_edits |
| Healing points are automatically consumed on the hero | effects::seed_31_peasants_without_injected_state |
| Exploration Fame gives Armor too early | progression::explore_natural |
| Combat reward timing denies a new Command slot or permits same-turn draw | progression::natural_unit_reward |
| Altem conversion double-counts Ranged in the combined opening pool | combat::natural_altem_mages |
| Sustained Mana Claim misses immediate bonus turns | multiplayer::sustained_claim_from_draft |
| Ordinary skill selection allows the player's own rejected token | progression::no_personal_repick_at_level_four |
| Two-Artifact Ruins award is split into two one-card drafts | progression::natural_double_artifact |

## Open questions from that audit

- **Knockout from self-inflicted combat Wounds** — Rulebook lines 756–758 and #146 appear to conflict with the exception in #1783 citing #1759. Clarify the applicable rule before calling this a defect. Compare a card cost and an enemy hit one Wound short of knockout, including the fate of the remaining hand and the card already being resolved.
- **Site promotions and undo** — Trace a Banner of Fear use that crosses a Fame threshold. Which choices appear before combat ends, and what survives undo? An early stat increase alone belongs to the existing premature promotion finding. No independent information leak was established.

The original broader sweep tried 87 scenarios with four seeds each. Of 348 walks, 262 ended and 86 reached the 1,100-action cap. No sampled replay or stale-epoch mismatch was observed. The saved baseline includes a smaller single-seed smoke run. Use `--sweep all` to repeat the broad sampling.
