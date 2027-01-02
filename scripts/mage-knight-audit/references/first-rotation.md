# First rotation review plan

[PR #1897](https://github.com/mage-knight-digital/MageKnight/pull/1897) records seven experiments at `1d1db1751` after the earlier conservation review. The seven runs contain 52 checks, including 31 failures. The [worksheets](../history/) group these failures under 18 of the 20 tickets. Run `python3 scripts/mage-knight-audit/audit.py verify` from the repository root to see the current decisions. This is a starting plan for [independent review](evidence.md#independent-verification). Check current issue status and target revision before acting.

## Scoring first

| Ticket | What would change the decision |
|---|---|
| [#1895](https://github.com/mage-knight-digital/MageKnight/issues/1895) · Full Cooperation | **Hold the proposed +5 fix.** With empty hand and deck at turn start, [the general rule](../../../docs/rules/rulebook.md#L380-L388) requires an announcement if none was made. [Scoring](../../../docs/rules/rulebook.md#L1665-L1668) awards +5 only when unannounced. The saved test explicitly announces, then expects 81 instead of 76. Look for an explicit final-turn exception. Compare starting empty with running out of cards during the turn. |
| [#1893](https://github.com/mage-knight-digital/MageKnight/issues/1893) · Zero ties | **Resolve the rule first.** [Knowledge and Beating](../../../docs/rules/rulebook.md#L1245-L1262) expressly exclude zero ties. Four other categories say “1 if tied.” Check the interpretation used by [PR #1903](https://github.com/mage-knight-digital/MageKnight/pull/1903) against a source extending the exception. The original loop stops at Loot, so review each category and Dungeon Lords separately. |
| [#1894](https://github.com/mage-knight-digital/MageKnight/issues/1894) · Last turn | [First Reconnaissance](../../../docs/rules/rulebook.md#L1449-L1450) explicitly includes the revealer. Trace a legal reveal in solo and two-player games, count the remaining turns for each seat and test a round ending early. The saved case covers two players. |
| [#1896](https://github.com/mage-knight-digital/MageKnight/issues/1896) · Solo defeat | Reach the round limit without revealing a city. Compare the winner and outcome fields against a successful reveal and check the solo victory contract. The saved fixture forces the terminal condition. |

## Two tickets without dedicated failures in the original runs

The saved failure names for these topics cover other claims. Check the ticket for any newer evidence before writing another test.

- [#1876](https://github.com/mage-knight-digital/MageKnight/issues/1876) · **Nested choice.** Reproduce one missed Krang Mana Enhancement trigger against a known working basic mana spend. Check other spend paths individually before extending the scope.
- [#1880](https://github.com/mage-knight-digital/MageKnight/issues/1880) · **Combat order.** Review [PR #1899](https://github.com/mage-knight-digital/MageKnight/pull/1899) for evidence on Force of Nature, Rush of Adrenaline and Energy Flow separately. For each, pair a state with a useful legal effect with one where pruning is justified.

## Remaining checks by cause

These are suggested groupings. Split a group if one correction would leave a separate failure.

| Topic | Ticket and next check |
|---|---|
| Nested choice | [#1877](https://github.com/mage-knight-digital/MageKnight/issues/1877) · Recheck the three forced Magic Talent continuations against explicit payment. |
| Combat order | [#1878](https://github.com/mage-knight-digital/MageKnight/issues/1878) · Reverse enemy order with poison, damage reduction and Rush of Adrenaline. Show the legal choice changes wounds. |
| Combat order | [#1879](https://github.com/mage-knight-digital/MageKnight/issues/1879) · Compare Veil of Mist against one and multiple wounds from the same PvE attack. |
| Mana | [#1881](https://github.com/mage-knight-digital/MageKnight/issues/1881) · Check whether one spending priority explains all four Invocation and Endless Mana cases, including repeat spending. |
| Mana | [#1882](https://github.com/mage-knight-digital/MageKnight/issues/1882) · Compare a black substitution and an ordinary basic payment under Mana Curse. |
| Multiplayer | [#1883](https://github.com/mage-knight-digital/MageKnight/issues/1883) · Swap proposer and invitee with the same Move card. |
| Multiplayer | [#1884](https://github.com/mage-knight-digital/MageKnight/issues/1884) · Trace the invitee's start effects and skipped slot in both initiative orders. Decide whether one fix covers both. |
| Multiplayer | [#1885](https://github.com/mage-knight-digital/MageKnight/issues/1885) · Contrast an active participant and a bystander returning Nature's Vengeance in normal and cooperative combat. |
| Multiplayer | [#1886](https://github.com/mage-knight-digital/MageKnight/issues/1886) · Check Mana Search and Activate Tactic separately against the pre-move restrictions. |
| Progression | [#1888](https://github.com/mage-knight-digital/MageKnight/issues/1888) · Compare single and split keep attacks under Magical Seals. Establish when rounding applies. |
| Progression | [#1889](https://github.com/mage-knight-digital/MageKnight/issues/1889) · Trace a Blitz defender crossing a Fame line with and without a subsequent turn. |
| Progression | [#1890](https://github.com/mage-knight-digital/MageKnight/issues/1890) · Establish whether higher-level starts and Magical Seals can legally coexist. Check both seal strengths. |
| Progression | [#1891](https://github.com/mage-knight-digital/MageKnight/issues/1891) · Compare Master of Chaos acquired at setup and during level-up. Establish which previous turn counts. |
| Information | [#1892](https://github.com/mage-knight-digital/MageKnight/issues/1892) · The four failures probe a hidden red die. Test blue independently and compare observations before and after reveal. |

Save the worksheet with issue numbers. Report unresolved questions separately. A complete rotation means every topic received attention. Continue with a new interaction when resuming discovery.
