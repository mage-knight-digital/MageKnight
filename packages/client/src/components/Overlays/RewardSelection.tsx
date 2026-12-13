/**
 * RewardSelection - what you take home from a conquered site.
 *
 * - Artifacts: you drew one more than you may keep.
 * - Crystal: a gold roll lets you name the color.
 * - Spell, Advanced Action or Unit: your pick from the offer. A Unit may first
 *   need room under your Command tokens.
 */

import { formatEntityName, getUnit } from "@mage-knight/shared";
import { useState } from "react";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import {
  extractArtifactSelectionOptions,
  extractCrystalRollColorOptions,
  extractRewardSelectionActions,
} from "../../rust/legalActionUtils";
import type { LegalAction } from "../../rust/types";
import { ChoicePlates } from "../ChoicePlates";
import { PIECE_CARD, PIECE_UNIT, PiecePicker, type PieceGroup } from "../PiecePicker";
import { TableQuestion } from "../TableQuestion";

const PENDING_KIND_ARTIFACT_SELECTION = "artifact_selection";
const PENDING_KIND_CRYSTAL_ROLL_COLOR = "crystal_roll_color";
const PENDING_KIND_SITE_REWARD_CHOICE = "site_reward_choice";
const DEFAULT_QUESTION = "Choose your reward";

interface CardReward {
  readonly cardId: string;
  readonly action: LegalAction;
}

function nameUnit(unitId: string): string {
  return getUnit(unitId)?.name ?? formatEntityName(unitId);
}

function CardRewardPicker({ question, rewards, onTake }: {
  readonly question: string;
  readonly rewards: readonly CardReward[];
  readonly onTake: (action: LegalAction) => void;
}) {
  return (
    <PiecePicker
      question={question}
      note="It goes on top of your Deed deck."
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

interface DisbandSelection {
  readonly unitInstanceId: string;
  readonly playerId: string;
  readonly epoch: number;
}

export function RewardSelection() {
  const { sendAction, legalActions, epoch } = useGame();
  const player = useMyPlayer();
  const [selection, setSelection] = useState<DisbandSelection | null>(null);

  const pending = player?.pending;
  if (!player || !pending) return null;
  const question = pending.label || DEFAULT_QUESTION;

  if (pending.kind === PENDING_KIND_ARTIFACT_SELECTION) {
    const artifacts = extractArtifactSelectionOptions(legalActions);
    if (artifacts.length === 0) return null;
    return <CardRewardPicker question={question} rewards={artifacts} onTake={sendAction} />;
  }

  if (pending.kind === PENDING_KIND_CRYSTAL_ROLL_COLOR) {
    const colors = extractCrystalRollColorOptions(legalActions);
    if (colors.length === 0) return null;
    return (
      <TableQuestion>
        <ChoicePlates
          question={question}
          note="You rolled gold, so the color is yours to name."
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

  const { cardOptions, disbandUnitOptions, forfeitUnitAction } = extractRewardSelectionActions(legalActions);
  const cards = cardOptions.filter(({ unitId }) => unitId === null);
  if (cards.length > 0) return <CardRewardPicker question={question} rewards={cards} onTake={sendAction} />;

  const freeUnits = cardOptions.flatMap(({ unitId, action }) => (unitId ? [{ unitId, action }] : []));
  if (freeUnits.length === 0 && disbandUnitOptions.length === 0 && !forfeitUnitAction) return null;

  const needsRoom = freeUnits.length === 0 && disbandUnitOptions.length > 0;
  const leavingUnits = player.units.filter(({ instanceId }) =>
    disbandUnitOptions.some(({ unitInstanceId }) => unitInstanceId === instanceId)
  );
  const selectedUnitId =
    selection && selection.epoch === epoch && selection.playerId === player.id
      ? selection.unitInstanceId
      : null;
  const leavingId = leavingUnits.find(({ instanceId }) => instanceId === selectedUnitId)?.instanceId;
  const offered = needsRoom
    ? Array.from(new Set(disbandUnitOptions.map(({ rewardUnitId }) => rewardUnitId)), (unitId) => ({
        unitId,
        action: disbandUnitOptions.find(
          ({ rewardUnitId, unitInstanceId }) => rewardUnitId === unitId && unitInstanceId === leavingId
        )?.action,
      }))
    : freeUnits;

  const groups: PieceGroup[] = [];
  if (needsRoom) {
    groups.push({
      id: "leaving",
      heading: "Who leaves to make room?",
      pieces: leavingUnits.map(({ instanceId, unitId }) => {
        const name = nameUnit(unitId);
        return {
          id: instanceId,
          kind: PIECE_UNIT,
          artId: unitId,
          name,
          caption: name,
          isPicked: instanceId === leavingId,
          onPick: () => setSelection({ unitInstanceId: instanceId, playerId: player.id, epoch }),
        };
      }),
    });
  }
  if (offered.length > 0) {
    groups.push({
      id: "offered",
      heading: needsRoom ? "Who joins you instead?" : undefined,
      pieces: offered.map(({ unitId, action }, index) => {
        const name = nameUnit(unitId);
        return {
          id: `${unitId}-${index}`,
          kind: PIECE_UNIT,
          artId: unitId,
          name,
          caption: name,
          // Waits, dimmed, until you have said who leaves.
          isPicked: needsRoom ? false : undefined,
          onPick: action
            ? () => {
                setSelection(null);
                sendAction(action);
              }
            : undefined,
        };
      }),
    });
  }

  return (
    <PiecePicker
      question="Recruit a Unit for free"
      note={needsRoom ? "All your Command tokens are in use." : undefined}
      groups={groups}
      decline={
        forfeitUnitAction && {
          label: "Take no Unit",
          onClick: () => {
            setSelection(null);
            sendAction(forfeitUnitAction);
          },
        }
      }
    />
  );
}
