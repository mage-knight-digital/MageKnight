/**
 * LevelUpRewardSelection - what you gain on an even level.
 *
 * First a Skill: one of the two you drew, or one the others left in the common
 * pool. Then an Advanced Action from the offer, unless the Skill came from the
 * pool: that takes the lowest one by itself.
 */

import { useEffect, useRef } from "react";
import { ROUND_PHASE_TACTICS_SELECTION, formatEntityName } from "@mage-knight/shared";
import { UI_ART } from "../../assets/ui";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { extractLevelUpAAOptions, extractLevelUpSkillOptions } from "../../rust/legalActionUtils";
import type { SkillId } from "../../rust/types";
import { getSkillDescription } from "../../rust/generated/skillDescriptions";
import { playSound } from "../../utils/audioManager";
import { PIECE_CARD, PIECE_SKILL, PiecePicker, type PieceGroup } from "../PiecePicker";

const PENDING_KIND_LEVEL_UP_REWARD = "level_up_reward";

export function LevelUpRewardSelection() {
  const { state, legalActions, sendAction } = useGame();
  const player = useMyPlayer();

  const levelUp = player?.pending?.kind === PENDING_KIND_LEVEL_UP_REWARD ? player.pending.levelUpData : undefined;
  const announcedLevelRef = useRef<number | null>(null);
  const activeLevel = levelUp?.level ?? null;

  useEffect(() => {
    if (activeLevel === null) {
      announcedLevelRef.current = null;
      return;
    }
    if (announcedLevelRef.current !== activeLevel) {
      announcedLevelRef.current = activeLevel;
      playSound("levelUp");
    }
  }, [activeLevel]);

  if (!levelUp) return null;

  const actionOptions = extractLevelUpAAOptions(legalActions);
  if (actionOptions.length > 0) {
    return (
      <PiecePicker
        emblemSrc={UI_ART.victoryCrestEmblem}
        celebrateEmblem
        question={`Level ${levelUp.level}, step 2 of 2: choose an Advanced Action`}
        note="It goes on top of your Deed deck."
        groups={[{
          id: PIECE_CARD,
          pieces: actionOptions.map(({ advancedActionId, action }) => ({
            id: advancedActionId,
            kind: PIECE_CARD,
            artId: advancedActionId,
            name: formatEntityName(advancedActionId),
            onPick: () => sendAction(action),
          })),
        }]}
      />
    );
  }

  const skillOptions = extractLevelUpSkillOptions(legalActions);
  const toPieces = (skillIds: readonly SkillId[], fromCommonPool: boolean) =>
    skillIds.map((skillId, index) => {
      const option = skillOptions.find(
        (entry) => entry.skillIndex === index && entry.fromCommonPool === fromCommonPool
      );
      const name = formatEntityName(skillId);
      return {
        id: skillId,
        kind: PIECE_SKILL,
        artId: skillId,
        name,
        caption: name,
        detail: getSkillDescription(skillId),
        onPick: option ? () => sendAction(option.action) : undefined,
      };
    });

  const { drawnSkills, commonPoolSkills } = levelUp;
  const groups: PieceGroup[] = [];
  if (drawnSkills.length > 0) groups.push({ id: "drawn", pieces: toPieces(drawnSkills, false) });
  const isHigherLevelDraft = Boolean(
    state?.higherLevelDraft &&
      state.round === 1 &&
      state.roundPhase === ROUND_PHASE_TACTICS_SELECTION
  );
  if (commonPoolSkills.length > 0) {
    groups.push({
      id: "common",
      heading: "Or take one from the common pool",
      note: isHigherLevelDraft
        ? "Both of yours go into the pool. You will draft Advanced Actions separately next."
        : "Both of yours go into the pool, and you get the lowest Advanced Action instead of choosing one.",
      pieces: toPieces(commonPoolSkills, true),
    });
  }

  return (
    <PiecePicker
      emblemSrc={UI_ART.victoryCrestEmblem}
      celebrateEmblem
      question={
        isHigherLevelDraft
          ? `Level ${levelUp.level}: choose a Skill`
          : `Level ${levelUp.level}, step 1 of 2: choose a Skill`
      }
      note={
        isHigherLevelDraft
          ? undefined
          : "Next you will choose an Advanced Action from the offer (unless picking from the common pool, which grants the lowest one automatically)."
      }
      groups={groups}
    />
  );
}
