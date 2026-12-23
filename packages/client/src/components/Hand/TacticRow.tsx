/**
 * TacticRow - the round's tactics, dealt side by side where the hand lies.
 *
 * Whole cards, so each one can be read before you pick. The map, the Source
 * and (by its tab) your hand stay in reach, since the choice depends on them.
 */

import { useCallback, useEffect, useMemo, useRef, useState, type CSSProperties } from "react";
import { formatEntityName, ROUND_PHASE_TACTIC_REMOVAL, TIME_OF_DAY_NIGHT } from "@mage-knight/shared";
import type { TacticId } from "../../rust/types";
import { useAnimationDispatcher } from "../../contexts/AnimationDispatcherContext";
import { useGameIntro } from "../../contexts/GameIntroContext";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { useViewport } from "../../hooks/useViewport";
import { extractTacticOptions, type TacticOption } from "../../rust/legalActionUtils";
import { playSound } from "../../utils/audioManager";
import {
  getInsetSpriteSourceRect,
  getTacticSpriteData,
  getTacticSpriteStyle,
} from "../../utils/cardAtlas";
import { getWarmedSheetSource } from "../../utils/pixiTextureLoader";
import { drawWarmedSprite } from "../../utils/warmedSpriteCanvas";
import { CARD_FAN_BASE_SCALE, type CardFanViewMode } from "../../utils/cardFanLayout";
import { CARD_ASPECT } from "../CardInteraction/cardStageGeometry";
import { getTableMiddle } from "../../utils/tableLayout";
import "./TacticRow.css";

const TACTIC_GAP = 10;
const FOCUS_HEIGHT_SHARE = 0.46;
const FOCUS_WIDTH_SHARE = 0.94;
const RAISED_HEIGHT_SHARE = 0.46;
/** The picked card stays up for a moment before the round goes on. */
const PICK_MS = 500;

interface TacticRowProps {
  readonly viewMode: CardFanViewMode;
  /** Whether the tactics are on show, not the hand, units or offers. */
  readonly isActive: boolean;
}

interface Pick {
  /** The deal it was picked from. A new round deals a new list. */
  readonly options: readonly TacticOption[];
  readonly tacticId: string;
}

interface TacticCardButtonProps {
  readonly tacticId: TacticId;
  readonly index: number;
  readonly total: number;
  readonly height: number;
  readonly raiseBy: number;
  readonly isPicked: boolean;
  readonly anyPicked: boolean;
  readonly onPick: () => void;
}

function TacticCardButton({
  tacticId,
  index,
  total,
  height,
  raiseBy,
  isPicked,
  anyPicked,
  onPick,
}: TacticCardButtonProps) {
  const name = formatEntityName(tacticId);
  const spriteData = getTacticSpriteData(tacticId);
  const warmedSource = spriteData ? getWarmedSheetSource(spriteData.src) : null;
  const insetRect = spriteData ? getInsetSpriteSourceRect(spriteData) : null;
  const drawKey = spriteData ? `${tacticId}:${spriteData.src}` : null;
  const [failedDraw, setFailedDraw] = useState<{
    readonly key: string;
    readonly source: CanvasImageSource;
  } | null>(null);

  const hasDrawFailure =
    drawKey !== null &&
    warmedSource !== null &&
    failedDraw?.key === drawKey &&
    failedDraw.source === warmedSource;
  const useWarmedCanvas =
    spriteData !== null && warmedSource !== null && insetRect !== null && !hasDrawFailure;

  const sx = insetRect?.sx ?? 0;
  const sy = insetRect?.sy ?? 0;
  const sw = insetRect?.sw ?? 0;
  const sh = insetRect?.sh ?? 0;
  const aspectRatio = insetRect?.aspectRatio ?? CARD_ASPECT;
  const displayWidth = Math.round(height * aspectRatio);

  const canvasRef = useCallback(
    (canvas: HTMLCanvasElement | null) => {
      if (!canvas || !useWarmedCanvas || !warmedSource || !drawKey) return;
      const drawn = drawWarmedSprite(
        canvas,
        warmedSource,
        sx,
        sy,
        sw,
        sh,
        displayWidth,
        height,
      );
      if (!drawn) {
        setFailedDraw({ key: drawKey, source: warmedSource });
      }
    },
    [useWarmedCanvas, warmedSource, drawKey, sx, sy, sw, sh, displayWidth, height],
  );

  const style = {
    width: displayWidth,
    height,
    ...(useWarmedCanvas ? {} : getTacticSpriteStyle(tacticId, height)),
    "--deal-order": index,
    "--raise-by": raiseBy,
    // A raised card grows towards the middle, so the outer ones stay in the window.
    "--raise-from": total > 1 ? `${(index / (total - 1)) * 100}%` : "50%",
  } as CSSProperties;

  return (
    <button
      type="button"
      className={isPicked ? "tactic-row__card tactic-row__card--picked" : "tactic-row__card"}
      style={style}
      aria-label={name}
      aria-pressed={isPicked}
      data-testid={`tactic-${tacticId}`}
      data-sprite-src={useWarmedCanvas && spriteData ? spriteData.src : undefined}
      onPointerEnter={() => !anyPicked && playSound("cardHover")}
      onClick={onPick}
    >
      {useWarmedCanvas && <canvas ref={canvasRef} className="tactic-row__canvas" />}
    </button>
  );
}

export function TacticRow({ viewMode, isActive }: TacticRowProps) {
  const { state, legalActions, epoch, sendAction } = useGame();
  const player = useMyPlayer();
  const viewport = useViewport();
  const { phase, shouldRevealUI } = useGameIntro();
  const { emit } = useAnimationDispatcher();
  const options = useMemo(() => extractTacticOptions(legalActions), [legalActions]);
  const [pick, setPick] = useState<Pick | null>(null);
  const pickTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => () => {
    if (pickTimerRef.current) {
      clearTimeout(pickTimerRef.current);
      pickTimerRef.current = null;
    }
  }, [options, epoch]);

  // The opening goes on once a tactic is picked, or when there is none to pick.
  const hasOptions = options.length > 0;
  const isRemoval =
    hasOptions &&
    (state?.roundPhase === ROUND_PHASE_TACTIC_REMOVAL ||
      options.some((option) => option.kind === "remove"));
  useEffect(() => {
    if (phase === "tactics" && !hasOptions) emit("tactics-complete");
  }, [phase, hasOptions, emit]);

  if (
    !isActive ||
    viewMode === "board" ||
    !shouldRevealUI ||
    !hasOptions ||
    !player ||
    (!isRemoval && player.selectedTactic !== null)
  ) {
    return null;
  }

  const picked = pick?.options === options ? pick.tacticId : null;
  const isFocus = viewMode === "focus";
  const tableLeft = isFocus ? 0 : getTableMiddle(viewport).left;
  const tableWidth = isFocus ? viewport.width * FOCUS_WIDTH_SHARE : viewport.width - tableLeft - TACTIC_GAP * 2;
  const widest = tableWidth / options.length - TACTIC_GAP;
  const tallest = viewport.height * (isFocus ? FOCUS_HEIGHT_SHARE : CARD_FAN_BASE_SCALE);
  const height = Math.round(Math.min(tallest, widest / CARD_ASPECT));
  const raiseBy = Math.max(1, (viewport.height * RAISED_HEIGHT_SHARE) / height);

  const handlePick = (option: TacticOption) => {
    if (picked) return;
    const pickedEpoch = epoch;
    setPick({ options, tacticId: option.tacticId });
    playSound("cardPlay");
    if (pickTimerRef.current) clearTimeout(pickTimerRef.current);
    pickTimerRef.current = setTimeout(() => {
      pickTimerRef.current = null;
      if (sendAction(option.action, pickedEpoch) === false) {
        setPick(null);
      }
    }, PICK_MS);
  };

  return (
    <section
      className={`tactic-row ${isFocus ? "tactic-row--focus" : ""}`}
      style={{ left: tableLeft }}
      aria-labelledby="tactic-row-title"
    >
      <header className="tactic-row__heading">
        <h2 className="tactic-row__title" id="tactic-row-title">
          {isRemoval
            ? "Remove a tactic from the game"
            : `Choose a tactic for the ${state?.timeOfDay === TIME_OF_DAY_NIGHT ? "night" : "day"}`}
        </h2>
        <p className="tactic-row__note">
          {isRemoval
            ? "Choose one tactic used by the team this round to remove permanently."
            : "The lowest number plays first this round."}
        </p>
      </header>
      <ul className="tactic-row__cards" style={{ gap: TACTIC_GAP }}>
        {options.map((option, index) => {
          const isPicked = picked === option.tacticId;
          return (
            <li key={option.tacticId} className={picked && !isPicked ? "tactic-row__place--left" : undefined}>
              <TacticCardButton
                tacticId={option.tacticId as TacticId}
                index={index}
                total={options.length}
                height={height}
                raiseBy={raiseBy}
                isPicked={isPicked}
                anyPicked={Boolean(picked)}
                onPick={() => handlePick(option)}
              />
            </li>
          );
        })}
      </ul>
    </section>
  );
}
