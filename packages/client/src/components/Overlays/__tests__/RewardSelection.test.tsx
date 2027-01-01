import { describe, expect, it } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { formatEntityName } from "@mage-knight/shared";
import {
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
} from "../../../../__tests__/helpers/clientStateFixtures";
import { GameContext } from "../../../contexts/GameContext";
import { OverlayProvider } from "../../../contexts/OverlayContext";
import { PENDING_KIND_SITE_REWARD_CHOICE, type LegalAction } from "../../../rust/types";
import { RewardSelection } from "../RewardSelection";

function renderRewardSelection(
  pending: {
    kind: string;
    label: string;
    options: string[];
    keepCount?: number;
  },
  legalActions: LegalAction[],
): string {
  const player = createMinimalPlayer({ pending });
  return renderToStaticMarkup(
    <OverlayProvider>
      <GameContext.Provider
        value={createMockGameContext(createMinimalState({ players: [player] }), legalActions)}
      >
        <RewardSelection />
      </GameContext.Provider>
    </OverlayProvider>,
  );
}

describe("RewardSelection", () => {
  it("shows keep count copy for a 2-of-3 artifact draft", () => {
    const html = renderRewardSelection(
      {
        kind: "artifact_selection",
        label: "Select 2 artifacts to keep",
        options: [],
        keepCount: 2,
      },
      [
        { SelectArtifact: { card_id: "banner_of_command" } },
        { SelectArtifact: { card_id: "golden_grail" } },
        { SelectArtifact: { card_id: "ruby_ring" } },
      ],
    );

    expect(html).toContain("Select 2 artifacts to keep");
    expect(html).toContain("Choose 2 of 3 — each goes on top of your Deed deck.");
    expect(html).toContain(formatEntityName("banner_of_command"));
    expect(html).toContain(formatEntityName("golden_grail"));
    expect(html).toContain(formatEntityName("ruby_ring"));
  });

  it("uses singular note for a 1-of-2 artifact selection", () => {
    const html = renderRewardSelection(
      {
        kind: "artifact_selection",
        label: "Select artifact to keep",
        options: [],
        keepCount: 1,
      },
      [
        { SelectArtifact: { card_id: "golden_grail" } },
        { SelectArtifact: { card_id: "ruby_ring" } },
      ],
    );

    expect(html).toContain("Select artifact to keep");
    expect(html).toContain("It goes on top of your Deed deck.");
  });

  it("uses singular note for a non-artifact site reward choice", () => {
    const html = renderRewardSelection(
      {
        kind: PENDING_KIND_SITE_REWARD_CHOICE,
        label: "Select a spell from the offer",
        options: [],
      },
      [
        {
          SelectReward: {
            card_id: "fireball",
            reward_index: 0,
            unit_id: null,
          },
        },
      ],
    );

    expect(html).toContain("Select a spell from the offer");
    expect(html).toContain("It goes on top of your Deed deck.");
  });
});
