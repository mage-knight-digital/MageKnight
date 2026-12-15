# General Volkare Reference (The Lost Legion)

Source: Mage Knight: The Lost Legion Expansion Rulebook & General Volkare Clix Base.

## Clix Base Army Composition (Levels 4–15)

Volkare's army is configured by his Clix Base level (`VOLKARE_MIN_LEVEL = 4`, `VOLKARE_DIAL_MAX_LEVEL = 15`). Volkare is never lower than level `4`.

| Level | White (Lost Legion Elite) | Gray (Lost Legion Common) | Red (Draconum) | Green (Orc Khans) | Total |
|---:|---:|---:|---:|---:|---:|
| 4 | 0 | 1 | 1 | 2 | 4 |
| 5 | 1 | 0 | 1 | 2 | 4 |
| 6 | 1 | 0 | 1 | 3 | 5 |
| 7 | 1 | 0 | 2 | 2 | 5 |
| 8 | 1 | 1 | 2 | 2 | 6 |
| 9 | 1 | 1 | 2 | 3 | 7 |
| 10 | 1 | 1 | 2 | 5 | 9 |
| 11 | 2 | 0 | 2 | 5 | 9 |
| 12 | 2 | 0 | 2 | 6 | 10 |
| 13 | 2 | 0 | 2 | 7 | 11 |
| 14 | 2 | 0 | 3 | 6 | 11 |
| 15 | 2 | 1 | 3 | 6 | 12 |

## High-Level Scaling (`level > 15`)

For cooperative or higher-difficulty scenarios requiring a level above `15`, `mk_data::volkare_army::get_volkare_army_counts(level)` deterministically splits `level` into `k = ceil(level / 15)` balanced dial parts of sizes `base = level / k` and `base + 1`, summing `rem = level % k` copies of `dial(base + 1)` and `k - rem` copies of `dial(base)`.

- Every component lies in `8..=15` (never dropping below `VOLKARE_MIN_LEVEL = 4`, including odd levels such as `17 = 8 + 9`).
- Examples: Level `16 = 2 × dial(8) = (2W, 2G, 4R, 4Gr)`, Level `36 = 3 × dial(12) = (6W, 0G, 6R, 18Gr)`, Level `50 = 2 × dial(12) + 2 × dial(13) = (8W, 0G, 8R, 26Gr)`.

## Army Token Lifecycle

- **Draw order**: `mk_engine::volkare_army::create_volkare_army` draws tokens deterministically in canonical order `White → Gray → Red → Green` via `TokenPileStore::draw_token`. If a color's draw and discard piles are both empty, remaining draws for that color are skipped without panicking so subsequent colors still draw normally.
- **Visibility**: Tokens start face down (`is_revealed: false`) unless scenario rules specify `face_up: true`. `ClientVolkareArmy` redacts `token_id` to `None` while face down via `client_state::to_client_hex_enemy`.
- **Reinforcements & elimination**: `add_volkare_army_token` appends a drawn token; `eliminate_volkare_tokens` removes defeated tokens one-for-one by exact `EnemyTokenId` and discards them to their color discard pile.
- **Defeat condition**: `VolkareArmyState::is_defeated()` is `true` once `tokens` is empty (all troops protecting Volkare have been eliminated).
