/**
 * Beat III — March Out.
 *
 * The party on the left, the land they are heading into on the right, and one
 * button to begin.
 */

import type {
  CustomMapConfig,
  DayNightSequenceConfig,
  EnvyAndPityVariant,
  ExpansionId,
  FriendlyGameVariants,
  HeroId,
  MagicalSealsVariant,
  RampageVariant,
  TeamId,
} from "@mage-knight/shared";
import {
  EXPANSION_DISPLAY_NAMES,
  RAMPAGE_VARIANT_DISPLAY_NAMES,
  RAMPAGE_VARIANT_NONE,
  TEAM_LABELS,
  VARIANT_LABEL_ACTION_UPGRADES,
  VARIANT_LABEL_AMBUSH_FULL,
  VARIANT_LABEL_AUCTION_HEROES,
  VARIANT_LABEL_CONTROL_OVER_OFFERS,
  VARIANT_LABEL_GHOSTLY_ATTACKS,
  VARIANT_LABEL_HIGHER_LEVEL_START,
  VARIANT_LABEL_DRAFT_AT_START,
  VARIANT_LABEL_ENVY_AND_PITY,
  VARIANT_LABEL_MAGICAL_SEALS,
  VARIANT_LABEL_MEGAPOLIS,
  DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL,
  VARIANT_LABEL_RANDOM_CITIES,
  VARIANT_LABEL_RANDOM_TILE_ORIENTATION,
  VARIANT_INTERACTIVE_COMBAT_LABEL,
  VARIANT_PURSUIT_LABEL,
  type MegapolisConfig,
  formatCustomMapSummary,
  formatDayNightSequenceSummary,
  formatEnvyAndPityLabel,
  formatFriendlyVariantLabels,
  formatMagicalSealsLabel,
  formatScenarioRounds,
  getNonStandardDayNightSequence,
  hasCustomMapOverride,
} from "@mage-knight/shared";
import { HeroHexFace, HeroTile } from "./HeroTile";
import {
  HERO_BASE_ARMOR,
  HERO_BASE_HAND_LIMIT,
  HERO_STARTING_DECK_SIZE,
  MANA_LABEL,
  metaFor,
} from "./heroMeta";
import type { ScenarioMapTile } from "../../rust/generated/scenarioMaps";
import { ScenarioMapPreview } from "./ScenarioMapPreview";
import type { SetupScenarioOption } from "./SetupScreen";
import { seatName } from "./seats";

interface MarchReviewProps {
  readonly scenario: SetupScenarioOption;
  readonly seats: readonly (HeroId | null)[];
  readonly teams?: readonly TeamId[];
  readonly mapTiles: readonly ScenarioMapTile[] | undefined;
  readonly enabledExpansions?: readonly ExpansionId[];
  readonly dayNightSequence?: DayNightSequenceConfig;
  readonly balancedDevelopment?: boolean;
  readonly justFameVariant?: boolean;
  readonly randomCities?: boolean;
  readonly randomTileOrientation?: boolean;
  readonly ambushVariant?: boolean;
  readonly pursuitVariant?: boolean;
  readonly actionUpgrades?: boolean;
  readonly interactiveCombatEnabled?: boolean;
  readonly rampageVariant?: RampageVariant;
  readonly controlOverOffers?: boolean;
  readonly higherLevelStart?: {
    readonly startingLevel: number;
    readonly influencePerLevel?: number;
  };
  readonly draftAtStart?: boolean;
  readonly magicalSeals?: MagicalSealsVariant;
  readonly ghostlyAttacks?: boolean;
  readonly envyAndPity?: EnvyAndPityVariant;
  readonly auctionHeroes?: boolean;
  readonly friendlyVariants?: FriendlyGameVariants;
  readonly megapolis?: MegapolisConfig;
  readonly cityLevel?: number;
  readonly customMap?: CustomMapConfig;
  readonly isLaunchable: boolean;
  readonly onBack: () => void;
  readonly onLaunch: () => void;
}

export function MarchReview({
  scenario,
  seats,
  teams,
  mapTiles,
  enabledExpansions = [],
  dayNightSequence,
  balancedDevelopment = false,
  justFameVariant = false,
  randomCities = false,
  randomTileOrientation = false,
  ambushVariant = false,
  pursuitVariant = false,
  actionUpgrades = false,
  interactiveCombatEnabled = false,
  rampageVariant = RAMPAGE_VARIANT_NONE,
  controlOverOffers = false,
  higherLevelStart,
  draftAtStart = false,
  magicalSeals,
  ghostlyAttacks = false,
  envyAndPity,
  auctionHeroes = false,
  friendlyVariants,
  megapolis,
  cityLevel,
  customMap,
  isLaunchable,
  onBack,
  onLaunch,
}: MarchReviewProps) {
  const party = seats.filter((seat): seat is HeroId => seat !== null);
  const nonStandardDayNight = getNonStandardDayNightSequence(dayNightSequence);
  const friendlyLabels = formatFriendlyVariantLabels(friendlyVariants);
  const soloHeroMeta = party.length === 1 && !auctionHeroes ? metaFor(party[0]!) : null;
  const startingLevel = higherLevelStart?.startingLevel ?? 1;
  const mapTileCount = mapTiles?.length ?? 0;

  return (
    <div className="setup-beat setup-beat--enter setup-march">
      <section className="setup-march__brief">
        <h1 className="setup-feature__title">{scenario.title}</h1>
        <dl className="setup-feature__facts">
          <div>
            <dt>Goal</dt>
            <dd>{scenario.objective}</dd>
          </div>
          <div>
            <dt>Length</dt>
            <dd>{formatScenarioRounds(scenario.rounds)}</dd>
          </div>
          {enabledExpansions.length > 0 && (
            <div>
              <dt>With</dt>
              <dd>{enabledExpansions.map((id) => EXPANSION_DISPLAY_NAMES[id]).join(", ")}</dd>
            </div>
          )}
          {nonStandardDayNight && (
            <div>
              <dt>Cycle</dt>
              <dd>{formatDayNightSequenceSummary(nonStandardDayNight)}</dd>
            </div>
          )}
          {balancedDevelopment && (
            <div>
              <dt>Variant</dt>
              <dd>Balanced Development</dd>
            </div>
          )}
          {justFameVariant && (
            <div>
              <dt>Variant</dt>
              <dd>Just Fame (no faction tokens)</dd>
            </div>
          )}
          {randomCities && (
            <div>
              <dt>Variant</dt>
              <dd>{VARIANT_LABEL_RANDOM_CITIES}</dd>
            </div>
          )}
          {randomTileOrientation && (
            <div>
              <dt>Variant</dt>
              <dd>{VARIANT_LABEL_RANDOM_TILE_ORIENTATION}</dd>
            </div>
          )}
          {ambushVariant && (
            <div>
              <dt>Variant</dt>
              <dd>{VARIANT_LABEL_AMBUSH_FULL}</dd>
            </div>
          )}
          {pursuitVariant && (
            <div>
              <dt>Variant</dt>
              <dd>{VARIANT_PURSUIT_LABEL}</dd>
            </div>
          )}
          {actionUpgrades && (
            <div>
              <dt>Variant</dt>
              <dd>{VARIANT_LABEL_ACTION_UPGRADES}</dd>
            </div>
          )}
          {interactiveCombatEnabled && (
            <div>
              <dt>Variant</dt>
              <dd>{VARIANT_INTERACTIVE_COMBAT_LABEL}</dd>
            </div>
          )}
          {rampageVariant !== RAMPAGE_VARIANT_NONE && (
            <div>
              <dt>Side Quest</dt>
              <dd>{RAMPAGE_VARIANT_DISPLAY_NAMES[rampageVariant]}</dd>
            </div>
          )}
          {controlOverOffers && (
            <div>
              <dt>Variant</dt>
              <dd>{VARIANT_LABEL_CONTROL_OVER_OFFERS}</dd>
            </div>
          )}
          {higherLevelStart && (
            <div>
              <dt>Variant</dt>
              <dd>
                {VARIANT_LABEL_HIGHER_LEVEL_START} (Level {higherLevelStart.startingLevel},{" "}
                {higherLevelStart.influencePerLevel ?? DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL}{" "}
                Inf/lvl)
              </dd>
            </div>
          )}
          {draftAtStart && (
            <div>
              <dt>Variant</dt>
              <dd>{VARIANT_LABEL_DRAFT_AT_START}</dd>
            </div>
          )}
          {magicalSeals && (
            <div>
              <dt>Variant</dt>
              <dd>
                {VARIANT_LABEL_MAGICAL_SEALS} ({formatMagicalSealsLabel(magicalSeals)})
              </dd>
            </div>
          )}
          {ghostlyAttacks && (
            <div>
              <dt>Variant</dt>
              <dd>{VARIANT_LABEL_GHOSTLY_ATTACKS}</dd>
            </div>
          )}
          {envyAndPity && (
            <div>
              <dt>Variant</dt>
              <dd>
                {VARIANT_LABEL_ENVY_AND_PITY} ({formatEnvyAndPityLabel(envyAndPity)})
              </dd>
            </div>
          )}
          {auctionHeroes && (
            <div>
              <dt>Variant</dt>
              <dd>{VARIANT_LABEL_AUCTION_HEROES}</dd>
            </div>
          )}
          {megapolis && (
            <div>
              <dt>{VARIANT_LABEL_MEGAPOLIS}</dt>
              <dd>
                {megapolis.count === 2 ? "Two Megapolises" : "1 Megapolis"} (Level {megapolis.level}
                {megapolis.count === 2 && megapolis.secondLevel !== undefined
                  ? ` / Level ${megapolis.secondLevel}`
                  : ""}
                )
              </dd>
            </div>
          )}
          {friendlyLabels.length > 0 && (
            <div>
              <dt>Friendly Rules</dt>
              <dd>{friendlyLabels.join(", ")}</dd>
            </div>
          )}
          {cityLevel !== undefined && (
            <div>
              <dt>Cities</dt>
              <dd>Level {cityLevel}</dd>
            </div>
          )}
          {hasCustomMapOverride(customMap) && (
            <div>
              <dt>Map</dt>
              <dd>{formatCustomMapSummary(customMap)}</dd>
            </div>
          )}
        </dl>
      </section>

      {auctionHeroes ? (
        <section className="setup-feature">
          <h2 className="setup-feature__title">{VARIANT_LABEL_AUCTION_HEROES}</h2>
          <p className="setup-feature__premise">
            Heroes will be selected and auctioned for Fame in random order after launch.
          </p>
        </section>
      ) : (
        <div className="setup-march__party">
          <HeroTile
            heroes={party}
            label="Your party"
            renderHero={(heroId, index, style) => (
              <div key={heroId} className="setup-hex is-seated" style={style}>
                <HeroHexFace
                  heroId={heroId}
                  note={
                    party.length > 1
                      ? teams?.[index]
                        ? `${seatName(index)} · ${TEAM_LABELS[teams[index]!]}`
                        : seatName(index)
                      : null
                  }
                />
              </div>
            )}
          />

          <section
            className="setup-march__expedition"
            aria-label="Expedition summary"
            data-testid="march-expedition-summary"
          >
            <h2 className="setup-march__expedition-title">Expedition summary</h2>
            <dl className="setup-march__expedition-grid">
              <div>
                <dt>{soloHeroMeta ? "Knight" : "Party"}</dt>
                <dd>
                  {soloHeroMeta
                    ? `${soloHeroMeta.name}, ${MANA_LABEL[soloHeroMeta.mana]}`
                    : `${party.length} Mage Knights`}
                </dd>
              </div>
              <div>
                <dt>Starting kit</dt>
                <dd>
                  {`Level ${startingLevel}, Armor ${HERO_BASE_ARMOR}, Hand limit ${HERO_BASE_HAND_LIMIT}, ${HERO_STARTING_DECK_SIZE} cards`}
                </dd>
              </div>
              {soloHeroMeta && (
                <div>
                  <dt>Signatures</dt>
                  <dd>{soloHeroMeta.signatureCards.map((c) => c.name).join(", ")}</dd>
                </div>
              )}
              {mapTileCount > 0 && (
                <div>
                  <dt>Map preview</dt>
                  <dd>{`${mapTileCount} tiles`}</dd>
                </div>
              )}
            </dl>
          </section>
        </div>
      )}

      <div className="setup-march__actions">
        <button
          type="button"
          className="setup-button setup-button--primary"
          disabled={!isLaunchable}
          onClick={onLaunch}
        >
          March out
        </button>
        <button type="button" className="setup-button setup-button--ghost" onClick={onBack}>
          {auctionHeroes ? "Change adventure" : "Change the party"}
        </button>
      </div>

      {mapTiles && <ScenarioMapPreview tiles={mapTiles} />}
    </div>
  );
}
