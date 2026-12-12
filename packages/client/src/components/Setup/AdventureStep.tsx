/**
 * Beat I — Choose the Adventure.
 *
 * Scenarios on the left, the selected one's details beside them, and an example
 * of its map filling the rest. The player chooser lives HERE, bound to the
 * selected scenario's min/max, so picking the adventure and sizing the table
 * are one logical moment that flows into taking seats.
 */

import type { ExpansionId } from "@mage-knight/shared";
import { ALL_EXPANSIONS, EXPANSION_DISPLAY_NAMES } from "@mage-knight/shared";
import type { ScenarioMapTile } from "../../rust/generated/scenarioMaps";
import { ScenarioMapPreview } from "./ScenarioMapPreview";
import type { SetupScenarioKey, SetupScenarioOption } from "./SetupScreen";

interface AdventureStepProps {
  readonly scenarios: readonly SetupScenarioOption[];
  readonly categoryLabels: Record<string, string>;
  readonly selectedScenarioKey: SetupScenarioKey;
  readonly scenario: SetupScenarioOption;
  readonly playerCount: number;
  readonly mapTiles?: readonly ScenarioMapTile[];
  readonly isLaunchable: boolean;
  readonly nextLabel?: string;
  readonly enabledExpansions?: readonly ExpansionId[];
  readonly onToggleExpansion?: (expansionId: ExpansionId) => void;
  readonly onSelectScenario: (key: SetupScenarioKey) => void;
  readonly onPlayerCountChange: (count: number) => void;
  readonly onNext: () => void;
}

export function AdventureStep({
  scenarios,
  categoryLabels,
  selectedScenarioKey,
  scenario,
  playerCount,
  mapTiles,
  isLaunchable,
  nextLabel = "Take your seats",
  enabledExpansions,
  onToggleExpansion,
  onSelectScenario,
  onPlayerCountChange,
  onNext,
}: AdventureStepProps) {
  // Preserve catalog order while grouping by category.
  const groups: { category: string; items: SetupScenarioOption[] }[] = [];
  for (const option of scenarios) {
    let group = groups.find((g) => g.category === option.category);
    if (!group) {
      group = { category: option.category, items: [] };
      groups.push(group);
    }
    group.items.push(option);
  }

  const playerCounts = Array.from(
    { length: scenario.maxPlayers - scenario.minPlayers + 1 },
    (_, index) => scenario.minPlayers + index
  );
  const facts = [
    { term: "Goal", value: scenario.objective },
    { term: "Length", value: scenario.rounds },
    { term: "Time", value: scenario.tableLength },
  ];

  return (
    <main className="setup-beat setup-adventure">
      {mapTiles && <ScenarioMapPreview tiles={mapTiles} />}

      <nav className="setup-adventure__list" aria-label="Scenarios">
        {groups.map((group) => {
          const label = categoryLabels[group.category] ?? group.category;
          return (
            <div
              className="setup-adventure__group"
              key={group.category}
              role="group"
              aria-label={label}
            >
              {groups.length > 1 && <p className="setup-adventure__group-label">{label}</p>}
              {group.items.map((option) => {
                const isSelected = option.key === selectedScenarioKey;
                return (
                  <button
                    key={option.key}
                    type="button"
                    className={`setup-choice ${isSelected ? "is-selected" : ""}`}
                    onClick={() => onSelectScenario(option.key)}
                    aria-pressed={isSelected}
                  >
                    <span className="setup-choice__name">{option.title}</span>
                    <span className="setup-choice__note">{option.tagline}</span>
                  </button>
                );
              })}
            </div>
          );
        })}
      </nav>

      <section className="setup-feature" aria-label="Scenario detail">
        <h1 className="setup-feature__title">{scenario.title}</h1>
        <p className="setup-feature__premise">{scenario.premise}</p>

        <dl className="setup-feature__facts">
          {facts.map(({ term, value }) => (
            <div key={term}>
              <dt>{term}</dt>
              <dd>{value}</dd>
            </div>
          ))}
        </dl>

        {playerCounts.length > 1 && (
          <div className="setup-feature__option" role="group" aria-label="Number of players">
            <span className="setup-feature__option-label">Players</span>
            {playerCounts.map((count) => (
              <button
                key={`count-${count}`}
                type="button"
                className={`setup-toggle setup-toggle--count ${playerCount === count ? "is-on" : ""}`}
                onClick={() => onPlayerCountChange(count)}
                aria-pressed={playerCount === count}
                aria-label={`${count} players`}
              >
                {count}
              </button>
            ))}
          </div>
        )}

        {enabledExpansions && onToggleExpansion && (
          <div className="setup-feature__option" role="group" aria-label="Expansions">
            <span className="setup-feature__option-label">Expansions</span>
            {ALL_EXPANSIONS.map((expansionId) => {
              const enabled = enabledExpansions.includes(expansionId);
              return (
                <button
                  key={expansionId}
                  type="button"
                  className={`setup-toggle ${enabled ? "is-on" : ""}`}
                  onClick={() => onToggleExpansion(expansionId)}
                  aria-pressed={enabled}
                >
                  {EXPANSION_DISPLAY_NAMES[expansionId]}
                </button>
              );
            })}
          </div>
        )}
      </section>

      <button
        type="button"
        className="setup-button setup-button--primary setup-adventure__next"
        disabled={!isLaunchable}
        onClick={onNext}
      >
        {nextLabel}
      </button>
    </main>
  );
}
