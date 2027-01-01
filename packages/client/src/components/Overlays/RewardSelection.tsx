/**
 * RewardSelection - what you take home from a conquered site.
 *
 * - Artifacts: you drew one more than you may keep.
 * - Crystal: a gold roll lets you name the color.
 * - Spell or Advanced Action: your pick from the offer.
 *
 * Unit rewards (free recruit, command-limit disband+replace, and forfeit) are
 * routed exclusively to OfferView in mandatory reward mode.
 */

import { formatEntityName } from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import {
  extractArtifactSelectionOptions,
  extractCrystalRollColorOptions,
  extractRewardSelectionActions,
} from "../../rust/legalActionUtils";
import {
  PENDING_KIND_CRYSTAL_CHOICE,
  PENDING_KIND_SITE_REWARD_CHOICE,
  type LegalAction,
} from "../../rust/types";
import { ChoicePlates } from "../ChoicePlates";
import { PIECE_CARD, PiecePicker } from "../PiecePicker";
import { TableQuestion } from "../TableQuestion";

const PENDING_KIND_ARTIFACT_SELECTION = "artifact_selection";
const PENDING_KIND_CRYSTAL_ROLL_COLOR = "crystal_roll_color";
const DEFAULT_QUESTION = "Choose your reward";
const DEFAULT_CARD_REWARD_NOTE = "It goes on top of your Deed deck.";
const CRYSTAL_ROLL_NOTE = "You rolled gold, so the color is yours to name.";
const CRYSTAL_CHOICE_NOTE =
  "Choose a crystal color. If you already have 3 of that color, you gain a mana token instead.";

interface CardReward {
  readonly cardId: string;
  readonly action: LegalAction;
}

function CardRewardPicker({ question, note, rewards, onTake }: {
  readonly question: string;
  readonly note?: string;
  readonly rewards: readonly CardReward[];
  readonly onTake: (action: LegalAction) => void;
}) {
  return (
    <PiecePicker
      question={question}
      note={note ?? DEFAULT_CARD_REWARD_NOTE}
      groups={[{
        id: PIECE_CARD,
        pieces: rewards.map(({ cardId, action }, index) => ({
          id: `${cardId}-${index}`,
          kind: PIECE_CARD,
          artId: cardId,
          name: formatEntityName(cardId),
          onPick: () => onTake(action),
        })),
      }]}
    />
  );
}

export function RewardSelection() {
  const { sendAction, legalActions } = useGame();
  const player = useMyPlayer();

  const pending = player?.pending;
  if (!player || !pending) return null;
  const question = pending.label || DEFAULT_QUESTION;

  if (pending.kind === PENDING_KIND_ARTIFACT_SELECTION) {
    const artifacts = extractArtifactSelectionOptions(legalActions);
    if (artifacts.length === 0) return null;
    const artifactNote =
      pending.keepCount != null && pending.keepCount > 1
        ? `Choose ${pending.keepCount} of ${artifacts.length} — each goes on top of your Deed deck.`
        : DEFAULT_CARD_REWARD_NOTE;
    return (
      <CardRewardPicker
        question={question}
        note={artifactNote}
        rewards={artifacts}
        onTake={sendAction}
      />
    );
  }

  if (
    pending.kind === PENDING_KIND_CRYSTAL_ROLL_COLOR ||
    pending.kind === PENDING_KIND_CRYSTAL_CHOICE
  ) {
    const colors = extractCrystalRollColorOptions(legalActions);
    if (colors.length === 0) return null;
    const note =
      pending.kind === PENDING_KIND_CRYSTAL_CHOICE ? CRYSTAL_CHOICE_NOTE : CRYSTAL_ROLL_NOTE;
    return (
      <TableQuestion>
        <ChoicePlates
          question={question}
          note={note}
          plates={colors.map(({ color }) => ({ id: color, text: `${formatEntityName(color)} crystal` }))}
          onSelect={(id) => {
            const option = colors.find(({ color }) => color === id);
            if (option) sendAction(option.action);
          }}
        />
      </TableQuestion>
    );
  }

  if (pending.kind !== PENDING_KIND_SITE_REWARD_CHOICE) return null;

  const { cardOptions } = extractRewardSelectionActions(legalActions);
  const cards = cardOptions.filter(({ unitId }) => unitId === null);
  if (cards.length > 0) return <CardRewardPicker question={question} rewards={cards} onTake={sendAction} />;

  // Unit rewards are handled by OfferView in mandatory reward mode.
  return null;
}
