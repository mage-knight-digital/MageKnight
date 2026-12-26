# Mage Knight Site Description Cards Reference

Source: Card images extracted to `docs/sprites/sites/individual/`

This document contains the text from all Site Description Cards in Mage Knight Ultimate Edition.

**Total: 20+ Site Cards** (base game + Lost Legion expansion)

## Table of Contents

- [Inhabited Sites](#inhabited-sites)
  - [Village](#village)
  - [Monastery](#monastery)
  - [Keep](#keep)
  - [Mage Tower](#mage-tower)
- [Adventure Sites](#adventure-sites)
  - [Dungeon](#dungeon)
  - [Tomb](#tomb)
  - [Monster Den](#monster-den)
  - [Spawning Grounds](#spawning-grounds)
  - [Ancient Ruins](#ancient-ruins)
  - [Maze](#maze)
  - [Labyrinth](#labyrinth)
- [Rampaging Enemies](#rampaging-enemies)
  - [Marauding Orcs](#marauding-orcs)
  - [Draconum](#draconum)
- [Special Sites](#special-sites)
  - [Crystal Mines](#crystal-mines)
  - [Liberate Location](#liberate-location)
  - [Magical Glade](#magical-glade)
  - [Deep Mines](#deep-mines)
  - [Refugee Camp](#refugee-camp)
  - [Necropolis / Graveyard](#necropolis--graveyard)
  - [Hidden Valley](#hidden-valley)
  - [Walls](#walls)
- [Fortified Sites](#fortified-sites)
  - [City](#city)
  - [Volkare's Camp](#volkares-camp)

---

## Inhabited Sites

### Village

**Site Type:** Inhabited (safe)

**Recruiting:** Units with the village icon can be recruited here.

**Healing:** You can buy 1 point of Healing for 3 Influence here.

**Plundering:** You can plunder a village during another player's turn. You can only plunder a village once between each of your turns. If you do, draw two cards and you get Reputation -1.

---

### Monastery

**Site Type:** Inhabited (safe)

**Recruiting:** Units with the monastery icon can be recruited here.

**Healing:** You can buy 1 point of Healing for 2 Influence here.

**Training:** When a monastery is revealed, put the top card of the Advanced Actions deck face up in the Units offer. Advanced Actions in the Units offer can be bought at any monastery for 6 Influence.

**Burning a Monastery:** You can try to burn a monastery as your action for the turn. If you do, you get Reputation -3. Draw a random violet enemy token to fight. **Your Units cannot be used in this combat.** If you defeat the enemy, mark the space with a Shield token and get an Artifact as your reward. The monastery is now destroyed. Whether you defeat the enemy or not, discard it afterwards (next time, a new token will be drawn).

---

### Keep

**Site Type:** Fortified

**When Revealed:** Place a grey enemy token face down on this space. This token is revealed during the Day if a player is adjacent to it.

**Unconquered Keep:** Can be assaulted and you get Reputation -1. **The defending enemies are fortified.** If successfully assaulted, mark it with a Shield token. You now own that keep.

**Other Player's Keeps:** Can be assaulted and you get Reputation -1. If the owner is not present, draw a random grey enemy token as the defenders. They are fortified. If successful, you get half Fame (rounded up) for defeating the defenders and you replace the owner's Shield token with one of your own.

**Your Keep:** You can recruit Units with the keep icon here. If you end your turn on or adjacent to a keep you own, your Hand limit is 1 higher for each Keep you own.

---

### Mage Tower

**Site Type:** Fortified

**When Revealed:** Place a violet enemy token face down on this space. The token is revealed during the Day if a player is adjacent to it.

**While Unconquered:** Can be assaulted and you get Reputation -1. **The defending enemy is fortified.** If successfully assaulted, mark it with a Shield token and gain a Spell as your reward.

**While Conquered:** Any player can recruit Units and buy Spells here. Spells can be bought for 7 Influence plus a mana that is the same color as the Spell being bought.

**Conquer and Hold Variations (`#465`):**
- **No Reputation Loss:** Assaulting Keeps or Mage Towers incurs `0` Reputation loss (`no_rep_loss_for_keeps_and_towers`).
- **Ownable Mage Towers:** Conquering a Mage Tower grants no Spell reward (`mage_tower_no_conquest_spell`) and assigns ownership to the conqueror (`mage_towers_are_ownable`). Rivals may assault an unoccupied owned Mage Tower against Violet garrison token(s) (`OtherPlayerFortifiedSite`).
- **Scaled Rival Garrisons:** Assaulting a rival-owned Keep (Gray) or Mage Tower (Violet) draws `1` token in Rounds 1–2, `2` in Rounds 3–4, and `3` in Rounds 5–6 (`scale_owned_site_garrison_by_round`). Total defeated garrison Fame is halved (rounded up) on both full victory and partial-defeat retreat; provoked rampaging Fame stays unhalved.
- **Start-of-Turn Mage Tower Mana:** Starting a turn on or adjacent to a self-owned Mage Tower grants 1 Gold (Day) or Black (Night) mana token per self-owned Mage Tower on the map (`mage_tower_turn_start_mana`), stacking independently with Keep hand-limit bonuses and Magical Glade mana. Forfeiting a turn grants no mana.
- **Cross-Recruitment:** Village units may also be recruited at Keeps, and Monastery units at Mage Towers (`cross_recruit_keep_village_and_tower_monastery`).

---

## Adventure Sites

### Dungeon

**Site Type:** Adventure

**While Unconquered:** You can enter a dungeon as your action for the turn. If you do, reveal a brown enemy token and fight it. **Night rules apply for this combat and Units cannot be used.** If you defeat the enemy, mark the space with a Shield token and roll a mana die to determine your reward. For gold or black, gain a Spell; otherwise, gain an Artifact. Whether you defeat the enemy or not, discard it afterwards (next time, a new token will be drawn).

**While Conquered:** You can enter a conquered dungeon to fight a random brown enemy token with the same limitations (Night and no Units). If you defeat it, you get no reward (other than the Fame) and you do not mark the space with a Shield token.

> **Dungeon Lords Scenario Override:** When `ScenarioConfig::forbid_conquered_dungeon_reentry` is enabled, conquered Dungeons cannot be re-entered; instead, conquered Dungeons and Tombs form an Underground Travel Network (`cost = 2 + (edges - 1)` over revealed non-Lake/non-Swamp hexes, no surface provocation). Villages revealed on tiles spawn Secret Dungeon Entrances (`Site.is_secret = true`) with a pre-drawn face-down Brown enemy token replaced on failed entry.

---

### Tomb

**Site Type:** Adventure

**While Unconquered:** You can enter a tomb as your action for the turn. If you do, draw a red Draconum enemy token to fight. **Night rules apply for this combat, and Units cannot be used.** If you defeat the enemy, mark the tomb with a Shield token and gain one Spell and one Artifact as your reward. Whether you defeat the enemy or not, discard it afterwards (next time, a new token will be drawn).

**While Conquered:** You can enter a conquered tomb to fight a random red enemy token with the same limitations (Night and no Units). If you defeat it, you get no reward (other than the Fame) and you do not mark the space with a Shield token.

> **Dungeon Lords Scenario Override:** When `ScenarioConfig::forbid_conquered_dungeon_reentry` is enabled, conquered Tombs cannot be re-entered and connect to the Underground Travel Network with conquered Dungeons. Monasteries revealed on tiles spawn Secret Tombs (`Site.is_secret = true`) with a pre-drawn face-down Red enemy token replaced on failed entry.

---

### Monster Den

**Site Type:** Adventure

**While Unconquered:** You may enter a monster den as your action for the turn. If you do, draw a brown enemy token to fight. If you fail to defeat it, leave the enemy token face up on the space. Next time a player chooses to enter the den, they fight this token.

**Reward:** If you defeat the enemy, mark the space as conquered with your Shield token and get two random mana crystals as your reward. Roll a mana die two times to determine their color. If gold is rolled, you choose the color you gain, if black is rolled you get Fame +1 instead of a crystal.

---

### Spawning Grounds

**Site Type:** Adventure

**While Unconquered:** You may enter the spawning grounds as your action for the turn. If you do, draw two brown enemy tokens and fight them. If you fail to defeat them both, any undefeated tokens remain face up on the space and any defeated enemies are replaced with a new face down brown enemy token - next time a player chooses to enter the grounds, they reveal and fight these tokens.

**Reward:** If you defeat both enemies, mark the space as conquered with your Shield token and gain an Artifact and three random mana crystals as your reward. Roll a mana die three times to determine their color. If gold is rolled, you choose the color you gain, if black is rolled you get Fame +1 instead of a crystal.

---

### Ancient Ruins

**Site Type:** Adventure

**When Revealed:** Place a yellow token here face up if it is Day, face down if it is Night. A face down token is revealed at the start of the next Day Round, or if someone enters the space.

**While Unconquered:** You can enter the ancient ruins as your action for the turn. There will either be an altar there, or enemies to fight.

**Altar:** You can pay 3 mana of the color shown on the yellow token as tribute to the altar. If you do, mark the space with a Shield token and gain 7 Fame as your reward.

**Enemies:** Draw the enemies depicted on the yellow token and fight them. Any undefeated enemies remain on the space and can be fought later. If you defeat the last enemy here, mark the space with a Shield token and get the reward depicted on the yellow token.

---

### Maze

**Site Type:** Adventure (Lost Legion expansion)

**Entering:** You may enter a maze as your action. If you do so, you may choose one ready unwounded Unit to accompany you. **You cannot use any Unit other than the chosen one during the entire action.** Then choose a path and fight.

**Choosing path:** Pay Move 2, 4, or 6. (Move points left from the Move phase cannot be used for this.)

**Combat:** Draw and fight a brown enemy token. Whether you defeat it or not, discard it afterwards (next time, a new token will be drawn).

**Reward:** If you defeat it, claim your reward according to the amount of Move points you have paid: Two crystals of your choice, a Spell, or an Artifact. Put your Shield on the corresponding spot on the map to mark this path as conquered.

**Partially conquered:** Another player may enter the maze, but will have to choose another path. No player may successfully conquer the same maze twice, and each path may be conquered only once.

---

### Labyrinth

**Site Type:** Adventure (Lost Legion expansion)

**Entering:** You may enter a labyrinth as your action. If you do so, you may choose one ready unwounded Unit to accompany you. **You cannot use any Unit other than the chosen one during the entire action.** Then choose a path and fight.

**Choosing path:** Pay 2, 4, or 6 Move. (Move points left from the Move phase cannot be used for this.)

**Combat:** Draw and fight a red Draconum enemy token. Whether you defeat it or not, discard it afterwards (next time, a new token will be drawn).

**Reward:** If you defeat it, claim your reward according to the amount of Move points you have paid: Two crystals of your choice, a Spell, or an Artifact. In all three cases, you also gain an Advanced Action. Put your Shield token on the corresponding spot on the map to mark this path as conquered.

**Partially conquered:** Another player may enter the labyrinth, but will have to choose another path. No player may successfully conquer the same labyrinth twice, and each path may be conquered only once.

---

## Rampaging Enemies

### Marauding Orcs

**When Revealed:** Place a green orc enemy token face up on this space. Draconum, if any, are placed behind the orcs and stay on the space. Orcs can be replaced by new orcs at the end of each Round in some scenarios.

**Movement:** You are not allowed to enter a space occupied by a rampaging enemy until they are defeated.

**Provoking:** If you move directly from a space adjacent to their token to another space adjacent to the same token, you are attacked by that enemy and your movement immediately ends.

**Challenging:** If you are standing adjacent to a rampaging enemy token, you can challenge it to combat.

**Reward:** If you defeat rampaging orc marauders, remove their token from the board. You gain Reputation +1.

---

### Draconum

**When Revealed:** Place a red Draconum enemy token face up on this space. Draconum are placed behind any orcs and stay on the space.

**Movement:** You are not allowed to enter a space occupied by a rampaging enemy until they are defeated.

**Provoking:** If you move directly from a space adjacent to their token to another space adjacent to the same token, you are attacked by that enemy and your movement immediately ends.

**Challenging:** If you are standing adjacent to a rampaging enemy token, you can challenge it to combat.

**Reward:** If you defeat a rampaging draconum, remove their token from the board. You gain Reputation +2.

---

## Special Sites

### Crystal Mines

**Mining:** If you end your turn on a mine, gain one mana crystal of the color that the mine produces to your Inventory.

**Mine Liberation Scenario Override (`mines_require_liberation`):**
- **Occupied State:** Revealed mines spawn 1 face-up guardian (Green on Countryside tiles, Red on Core tiles) and 1 face-down Brown guardian (or a `substitute_brown` placeholder if the brown piles are empty, resolved via live draw upon entry). Unliberated mines produce no crystals.
- **Liberation Combat (`EnterSite`):** Entering an occupied mine as your action (not blocked by -7 Reputation) starts combat under Night mana rules with Units allowed. Undefeated guardians remain revealed on the hex across partial victories.
- **Liberation Reward:** Defeating the final guardian marks the mine conquered, places the liberator's shield, grants +1 Reputation (+2 on Core tiles, clamped at +7), and enables standard end-of-turn crystal production (so the liberator gains 1 crystal at the end of that turn).
- **Day/Night Remote Production:** At the start of each Day and Night (`end_round`), every player gains 1 crystal (up to the 3-crystal cap) from each mine they liberated anywhere on the map.

---

### Liberate Location

A Shades of Tezla scenario can mark a printed location or overlay for liberation. Move onto the space at its usual cost. To fight, use **Enter Site** as your action while standing there, even at −7 Reputation. Units may participate. Reveal all guards and fight them together with any undefeated faction leader present. Surviving guards stay face up for another attempt on a later turn.

| Location | Effects locked until liberation | Default reward |
|---|---|---|
| Magical Glade or Hidden Valley | Turn-start mana, end-of-turn Wound removal, Beguile’s glade bonus and recruitment | Draw two Artifacts and keep one |
| Graveyard or Necropolis | The black mana token at the start of a Night turn | Choose one Spell from the offer |

Night mana rules apply in a Graveyard or Necropolis even during the Day, including before liberation and in combat. Hidden Valley and Necropolis still cost 2 Move. The other locations retain the underlying terrain cost.

Defeat all guards and any participating faction leader to unlock the location for everyone. The liberator places a Shield, gains 1 Reputation and collects the reward. A glade can remove a Wound at the end of that same turn. Scenarios may change or omit the reward, Reputation and Shield. Unmarked locations work normally.

---

### Magical Glade

**Healing Essence:** If you end your turn on a magical glade, you can throw away one Wound card from your hand or discard pile. This is not the same as Healing and the effect cannot be combined with other Healing effects.

**Imbued With Magic:** If you start your turn on a magical glade during the Day, you gain a gold mana token. If you start your turn on a magical glade during the Night, you gain a black mana token.

---

### Deep Mines

**Mining:** If you end your turn on a mine, choose and gain one mana crystal of one of the colors that the mine produces to your Inventory.

---

### Refugee Camp

**Site Type:** Inhabited (Lost Legion expansion)

**Recruiting:** You can interact to recruit Units here. For purposes of recruiting, you may consider this to be any of the depicted sites. Units that require more advanced sites for recruitment have their cost increased.

For Units that can be recruited on multiple sites, choose the cheapest option.

---

### Necropolis / Graveyard

**Site Type:** Special terrain

**Imbued With Dark Magic:**
- **Necropolis:** Night mana rules apply while you occupy a necropolis during the day. If you start your turn on a necropolis during the night, you gain a black mana token.
- **Graveyard:** During the day, night rules apply while you are in a graveyard (whether you started your turn there or moved onto it mid-turn, ending immediately if you leave). At night, if you start your turn in a graveyard, you gain a black mana token.

**Move Cost:**
- **Necropolis:** The move cost of the necropolis space is fixed at `2`.
- **Graveyard:** Inherits the move cost of the underlying terrain (unaffected by night-rules-during-day, so entering a Graveyard on a Forest during the day still costs `3`, not `5`).

---

### Hidden Valley

**Site Type:** Special terrain (Shades of Tezla expansion)

**Healing Essence:** If you end your turn on the hidden valley, you can throw away one Wound card from your hand or discard pile. This is not the same as Healing and the effect cannot be combined with other Healing effects.

**Imbued With Magic:** If you start your turn on the hidden valley during the Day, you gain a gold mana token. If you start your turn on the hidden valley during the Night, you gain a black mana token.

**Movement:** The move cost of the hidden valley space is 2.

---

### Walls

**Tile Inventory (Lost Legion):** Walls sit strictly on interior hex edges of Lost Legion tiles:
- **Countryside 12** (3 walls), **Countryside 13** (2 walls), **Countryside 14** (1 wall)
- **Core 9** (5 walls), **Core Volkare** (3 walls)
- **Core 10** and all base-game tiles have no walls.

**Movement:** To cross a wall on the map, you have to pay 1 extra Move point. Terrain discounts cannot negate this extra cost. Walls have no effect on movement invoked directly by an effect (`Underground Travel`, `Underground Attack`, `Wings of Wind`, `Druidic Staff`, `Flight`, `Temporal Portal`) or when `Space Bending` is active.

**Combat:** When challenging rampaging enemies across a wall, consider the enemies to be fortified (walls count as site fortifications, without treating the combat as a fortified-site assault for `Heroes`). When attacking another player or Volkare across a wall, consider the target to be fortified (player-initiated assaults on Volkare incur no Reputation loss, whether across a wall or at a fortified site). When assaulting a fortified site across a wall, consider the garrison to be double fortified—or **triple fortified** if a defender also has the printed `Fortified` ability (so stripping printed `Fortified` alone via `Know Your Prey` still leaves double fortification, whereas `Expose` removes all fortification and `Underground Attack`/`Demolish` suppress site + wall).

**Provoking:** Your move does not provoke rampaging enemies if the target space of that move is separated from the enemy by a wall (i.e. rampaging enemies never attack you across a wall). Starting behind a wall and moving to a space not separated from them by a wall provokes normally.

---

## Fortified Sites

### City

**Site Type:** Fortified

**When Revealed:** Draw enemy tokens according to the city level and place them face down on the City card. Tokens are revealed during the Day if a player is adjacent to the city.

**City Garrison by Level:**

| Level | Garrison |
|-------|----------|
| 1 | 1 white citizen |
| 2 | 2 violet mages |
| 3 | 1 violet mage, 1 white citizen |
| 4 | 2 violet mages, 1 white citizen |
| 5 | 1 violet mage, 2 white citizens |
| 6 | 2 violet mages, 2 white citizens |
| 7 | 2 violet mages, 2 white citizens |
| 8 | 3 violet mages, 2 white citizens |
| 9 | 2 violet mages, 3 white citizens |
| 10 | 3 violet mages, 3 white citizens |
| 11 | 3 violet mages, 3 white citizens |

**Assault:** Can be assaulted and you get Reputation -1. **All defending enemies are fortified.**

**City Bonuses (by color):**
- **White City:** All defenders get +1 Armor
- **Blue City:** Defenders get +2 Attack if Ice or Fire attack, +1 Attack if ColdFire attack
- **Red City:** Defenders with physical attack gain Brutal
- **Green City:** Defenders with physical attack gain Poison

**Conquest Reward:** Spells can be bought at the corresponding Mage Tower color bonus. The conquering player becomes the city leader.

**Random Cities Variant (`#478`):** When `ScenarioConfig::random_cities` is enabled, `TileDeck::city_colors` stores a shuffled pool of the 4 `BasicManaColor` values (leaving standard-mode RNG bit-identical when disabled). Each revealed city tile pops a color from `city_colors` via `movement::resolve_revealed_city_color()` (falling back to `city_color_for_tile()` only if the pool is already exhausted), and both `Site.city_color` and `CityState.color` receive that drawn color regardless of the tile's printed color. On the Pixi map, `cityMarkers` overlays `assets/sites/city_<color>.png` only when `site.cityColor` differs from the tile PNG's baked-in color.

---

### Volkare's Camp

**Site Type:** Volkare's Camp (Lost Legion expansion); `SiteType::VolkaresCamp` has `fortified: false` and grants no site fortification (troops with printed `Fortified` remain fortified, and assaulting across one of the tile's wall edges adds wall fortification per `#490`).

**Movement & Reveal:** Moving onto `VolkaresCamp` costs `2` Move (`VOLKARE_CAMP_MOVE_COST`) both Day and Night (plus `+1` when crossing an interior wall edge on a live camp; ruined camps in `lost_relic_coop_4p` have `destroyed_cities: true` and do not pay the wall surcharge or spawn live Volkare). In live city-replacement modes (`ScenarioConfig::is_live_volkare_camp_city_replacement`), revealing `TileId::CoreVolkare` spawns static Volkare on the rotated camp coordinate with a face-down army sized by the next `city_levels` slot clamped to `VOLKARE_MIN_LEVEL = 4`, and moving adjacent reveals `volkare.army.tokens` both Day and Night.

**Assault Shields & Conquest:** Assaulting Volkare at a live unconquered camp awards camp shields on `camp_hex.shield_tokens` equal to `red + white + floor((gray + green) / 2)` defeated troops. When the final troop is defeated, the camp becomes conquered, its owner (`site.owner`) is set via `resolve_city_leader(&camp_hex.shield_tokens)`, Volkare is removed from the map, and `CityConquered` end-of-game triggers are checked.

**Conquered Camp Benefits (at Camp or adjacent hexes):**
- **Hand Limit:** Holding at least one camp shield grants `owned_keeps + (is_camp_leader ? 1 : 0)` (adjacent Keeps are not double-counted; in cooperative/team modes, takes the max of Keep, City, and Camp bonuses).
- **Recruiting & Influence:** `BeginInteraction` is available on the camp and adjacent hexes (including empty hexes and the SE Village, preserving Village healing) unless Reputation is `-7`. Each camp shield grants `+1` Influence during interaction. Keep and Village units can be recruited with no Refugee Camp surcharge.
- **Silver Unit Action:** During interaction at/adjacent to a conquered camp, players may spend `1` Influence (`VOLKARE_CAMP_REGULAR_UNIT_COST`) via `AddRegularUnitToOffer` (Checkpoint, does not consume the turn action) to flip the top unit of `unit_deck` into the offer.
- **Hunting Stragglers:** Before taking a turn action (even at Reputation `-7`), if a hex at/adjacent to the conquered camp has not yet been pursued (`VolkareCampState::pursued_hexes`), a player may spend their action via `PursueStragglers { target: Green | Red | Both }` to fight unfortified `EncounterOnly` enemy tokens (0 Reputation change, `Heroes` free). Tokens always return to discard; defeating at least one non-summoned enemy records the hex in `pursued_hexes` (never touching `camp_hex.shield_tokens`) for `+1` toward Greatest Conqueror.

**Scoring:** Conquered live camps count toward `conquered_city_count`, `OBJECTIVE_CITIES_CONQUERED`, and `CityConquest` scoring (`+7` leader / `+4` non-leader shield holder). Each entry in `pursued_hexes` grants `+1` toward Greatest Conqueror.

**Tile:** `TileId::CoreVolkare` contains `SiteType::VolkaresCamp`. Scenario configuration supports `Excluded`, `RequiredInCoreDeck`, `CityReplacementGuaranteed`, `CityReplacementFinalChallenge`, and `CityReplacementRandom`.

---

## Enemy Token Colors Summary

| Token Color | Enemy Type | Found At |
|-------------|------------|----------|
| **Green** | Orcs | Rampaging on map |
| **Brown** | Underworld creatures | Dungeon, Monster Den, Spawning Grounds, Maze |
| **Grey** | Guardians/Citizens | Keep garrison |
| **Red** | Draconum | Rampaging on map, Tomb, Labyrinth |
| **Violet** | Mages | Mage Tower, Monastery (burned), City |
| **White** | Citizens | City garrison |

---

## Notes

- File images are in `docs/sprites/sites/individual/`
- Sprite sheet source: TTS Mod "Mage Knight Plus (Highly Scripted)"
- Some cards contain multiple sites (e.g., Crystal Mines + Magical Glade on one card)
