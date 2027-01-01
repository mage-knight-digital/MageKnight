/**
 * TacticRow - the round's tactics, dealt side by side where the hand lies.
 *
 * Whole cards, so each one can be read before you pick. The map, the Source
 * and (by its tab) your hand stay in reach, since the choice depends on them.
 */

import { memo, useEffect, useId, useMemo, useRef, useState, type CSSProperties } from "react";
import {
  formatEntityName,
  HERO_NAMES,
  ROUND_PHASE_TACTIC_REMOVAL,
  TIME_OF_DAY_NIGHT,
  type HeroId,
} from "@mage-knight/shared";
import type { TacticId } from "../../rust/types";
import { useAnimationDispatcher } from "../../contexts/AnimationDispatcherContext";
import { useGameIntro } from "../../contexts/GameIntroContext";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { useViewport } from "../../hooks/useViewport";
import { useWarmedSpriteCanvas } from "../../hooks/useWarmedSpriteCanvas";
import { getWarmedSheetSource } from "../../utils/pixiTextureLoader";
import { extractTacticOptions, type TacticOption } from "../../rust/legalActionUtils";
import { playSound } from "../../utils/audioManager";
import { getTacticSpriteData, getTacticSpriteStyle } from "../../utils/cardAtlas";
import { CARD_FAN_BASE_SCALE, type CardFanViewMode } from "../../utils/cardFanLayout";
import { CARD_ASPECT } from "../CardInteraction/cardStageGeometry";
import { getTableMiddle } from "../../utils/tableLayout";
import { getTacticMetadata } from "./tacticCatalog";
import "./TacticRow.css";

const TACTIC_GAP = 10;
const FOCUS_HEIGHT_SHARE = 0.44;
const FOCUS_WIDTH_SHARE = 0.94;
/** The picked card stays up for a moment before the round goes on. */
const PICK_MS = 500;
const TACTIC_DECODE_TIMEOUT_MS = 1200;

const decodedTacticSheets = new Set<string>();
const retainedTacticImages = new Map<string, HTMLImageElement>();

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
  readonly height: number;
  readonly isPicked: boolean;
  readonly isInspected: boolean;
  readonly anyPicked: boolean;
  readonly detailPlateId: string;
  readonly onInspect: (tacticId: TacticId | null) => void;
  readonly onPick: () => void;
}

function TacticCardButton({
  tacticId,
  index,
  height,
  isPicked,
  isInspected,
  anyPicked,
  detailPlateId,
  onInspect,
  onPick,
}: TacticCardButtonProps) {
  const meta = getTacticMetadata(tacticId);
  const name = meta?.name ?? formatEntityName(tacticId);
  const spriteData = getTacticSpriteData(tacticId);
  const { useWarmedCanvas, spriteSrc, displayWidth, canvasRef } = useWarmedSpriteCanvas(
    spriteData,
    tacticId,
    height,
    CARD_ASPECT,
  );

  const cardStyle = {
    width: displayWidth,
    height,
    ...(useWarmedCanvas ? {} : getTacticSpriteStyle(tacticId, height)),
    "--deal-order": index,
  } as CSSProperties;

  return (
    <div className="tactic-row__slot" style={{ width: displayWidth }}>
      <button
        type="button"
        className={[
          "tactic-row__card",
          isPicked && "tactic-row__card--picked",
          isInspected && !isPicked && "tactic-row__card--inspected",
        ]
          .filter(Boolean)
          .join(" ")}
        style={cardStyle}
        aria-label={name}
        aria-pressed={isPicked}
        aria-describedby={isInspected ? detailPlateId : undefined}
        data-testid={`tactic-${tacticId}`}
        data-sprite-src={spriteSrc}
        onPointerEnter={() => {
          if (!anyPicked) {
            playSound("cardHover");
            onInspect(tacticId);
          }
        }}
        onPointerLeave={() => {
          if (!anyPicked) onInspect(null);
        }}
        onFocus={() => {
          if (!anyPicked) onInspect(tacticId);
        }}
        onBlur={() => {
          if (!anyPicked) onInspect(null);
        }}
        onClick={onPick}
      >
        {useWarmedCanvas && <canvas ref={canvasRef} className="tactic-row__canvas" />}
      </button>
      {meta && (
        <div className="tactic-row__meta" data-testid={`row-tactic-meta-${tacticId}`} aria-hidden="true">
          <span className="tactic-row__order">#{meta.order}</span>
          <span className="tactic-row__timing">{meta.shortTiming}</span>
        </div>
      )}
    </div>
  );
}

export const TacticRow = memo(function TacticRow({ viewMode, isActive }: TacticRowProps) {
  const { state, legalActions, epoch, sendAction } = useGame();
  const player = useMyPlayer();
  const viewport = useViewport();
  const { phase, shouldRevealUI } = useGameIntro();
  const { emit } = useAnimationDispatcher();
  const detailPlateId = useId();
  const options = useMemo(() => extractTacticOptions(legalActions), [legalActions]);
  const [pick, setPick] = useState<Pick | null>(null);
  const [hoveredTacticId, setHoveredTacticId] = useState<TacticId | null>(null);
  const [decodedSheetSrc, setDecodedSheetSrc] = useState<string | null>(null);
  const pickTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const firstTacticId = options[0]?.tacticId as TacticId | undefined;
  const tacticSheetSrc = firstTacticId ? (getTacticSpriteData(firstTacticId)?.src ?? null) : null;

  // Pre-decode the tactics sprite sheet during the board intro so cards never flash gray placeholders on deal-in.
  useEffect(() => {
    if (!tacticSheetSrc) return;
    if (decodedTacticSheets.has(tacticSheetSrc) || getWarmedSheetSource(tacticSheetSrc) !== null) {
      return;
    }
    let settled = false;
    const settle = (succeeded: boolean) => {
      if (settled) return;
      settled = true;
      if (succeeded) {
        decodedTacticSheets.add(tacticSheetSrc);
      } else {
        retainedTacticImages.delete(tacticSheetSrc);
      }
      setDecodedSheetSrc(tacticSheetSrc);
    };
    if (typeof Image === "undefined") {
      settle(true);
      return;
    }
    const safetyTimer = setTimeout(() => settle(false), TACTIC_DECODE_TIMEOUT_MS);
    let img = retainedTacticImages.get(tacticSheetSrc);
    if (!img) {
      // Bound retained DOM Image cache to 1 active sheet URL.
      retainedTacticImages.clear();
      img = new Image();
      img.decoding = "async";
      img.src = tacticSheetSrc;
      retainedTacticImages.set(tacticSheetSrc, img);
    }
    if (img.complete && img.naturalWidth > 0) {
      clearTimeout(safetyTimer);
      settle(true);
      return;
    }
    const handleSuccess = () => {
      clearTimeout(safetyTimer);
      settle(true);
    };
    const handleFailure = () => {
      clearTimeout(safetyTimer);
      settle(false);
    };
    if (typeof img.decode === "function") {
      void img.decode().then(handleSuccess, handleFailure);
    } else {
      img.addEventListener("load", handleSuccess, { once: true });
      img.addEventListener("error", handleFailure, { once: true });
    }
    return () => {
      settled = true;
      clearTimeout(safetyTimer);
      img?.removeEventListener("load", handleSuccess);
      img?.removeEventListener("error", handleFailure);
    };
  }, [tacticSheetSrc]);

  const isAwaitingTacticArt = Boolean(
    tacticSheetSrc &&
      !decodedTacticSheets.has(tacticSheetSrc) &&
      getWarmedSheetSource(tacticSheetSrc) === null &&
      decodedSheetSrc !== tacticSheetSrc,
  );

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
  const activeInspectedId =
    picked ??
    (hoveredTacticId && options.some((option) => option.tacticId === hoveredTacticId)
      ? hoveredTacticId
      : null);
  const inspectedMeta = getTacticMetadata(activeInspectedId);
  const dummyTacticMeta =
    !isRemoval && state?.dummyPlayer?.tacticId
      ? getTacticMetadata(state.dummyPlayer.tacticId)
      : null;
  const dummyHeroName = state?.dummyPlayer?.hero
    ? HERO_NAMES[state.dummyPlayer.hero as HeroId] ?? formatEntityName(state.dummyPlayer.hero)
    : "Dummy";
  const dummyComparison =
    inspectedMeta && dummyTacticMeta
      ? inspectedMeta.order < dummyTacticMeta.order
        ? `Plays before Dummy ${dummyHeroName} (#${dummyTacticMeta.order})`
        : `Plays after Dummy ${dummyHeroName} (#${dummyTacticMeta.order})`
      : null;

  const isFocus = viewMode === "focus";
  const tableLeft = isFocus ? 0 : getTableMiddle(viewport).left;
  const tableWidth = isFocus ? viewport.width * FOCUS_WIDTH_SHARE : viewport.width - tableLeft - TACTIC_GAP * 2;
  const widest = tableWidth / options.length - TACTIC_GAP;
  const tallest = viewport.height * (isFocus ? FOCUS_HEIGHT_SHARE : CARD_FAN_BASE_SCALE);
  const height = Math.round(Math.min(tallest, widest / CARD_ASPECT));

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
      {inspectedMeta && (
        <aside
          id={detailPlateId}
          className="tactic-row__detail"
          data-testid="row-tactic-detail-plate"
          aria-live="polite"
        >
          <div className="tactic-row__detail-header">
            <h3 className="tactic-row__detail-name">{inspectedMeta.name}</h3>
            <span className="tactic-row__detail-badge">
              Plays #{inspectedMeta.order} in turn order
            </span>
            <span className="tactic-row__detail-badge tactic-row__detail-badge--timing">
              {inspectedMeta.timingLabel}
            </span>
          </div>
          <p className="tactic-row__detail-summary">{inspectedMeta.summary}</p>
          {dummyComparison && (
            <p className="tactic-row__detail-dummy" data-testid="row-tactic-detail-dummy-order">
              {dummyComparison}
            </p>
          )}
        </aside>
      )}
      <header className="tactic-row__heading">
        <h2 className="tactic-row__title" id="tactic-row-title">
          {isRemoval
            ? "Remove a tactic from the game"
            : `Choose a tactic for the ${state?.timeOfDay === TIME_OF_DAY_NIGHT ? "night" : "day"}`}
        </h2>
        <p className="tactic-row__note">
          {isRemoval
            ? "Choose one tactic used by the team this round to remove permanently."
            : "The lowest number plays first this round. Hover or focus a card to inspect its rules."}
        </p>
      </header>
      <ul
        className={`tactic-row__cards${isAwaitingTacticArt ? " tactic-row__cards--awaiting-art" : ""}`}
        style={{ gap: TACTIC_GAP }}
      >
        {options.map((option, index) => {
          const isPicked = picked === option.tacticId;
          const isInspected = activeInspectedId === option.tacticId;
          return (
            <li key={option.tacticId} className={picked && !isPicked ? "tactic-row__place--left" : undefined}>
              <TacticCardButton
                tacticId={option.tacticId as TacticId}
                index={index}
                height={height}
                isPicked={isPicked}
                isInspected={isInspected}
                anyPicked={Boolean(picked)}
                detailPlateId={detailPlateId}
                onInspect={setHoveredTacticId}
                onPick={() => handlePick(option)}
              />
            </li>
          );
        })}
      </ul>
    </section>
  );
});
