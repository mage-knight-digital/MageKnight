import { memo, useCallback, useEffect, useId, useMemo, useRef, useState, type ReactNode } from "react";
import {
  formatEntityName,
  HERO_NAMES,
  MANA_BLUE,
  MANA_GREEN,
  MANA_RED,
  MANA_WHITE,
  type HeroId,
} from "@mage-knight/shared";
import { assetUrl, getHeroTokenUrl } from "../../assets/assetPaths";
import { MANA_CRYSTAL_ART, UI_ART } from "../../assets/ui";
import { UI_REVEAL_TIMING } from "../../contexts/GameIntroContext";
import { useGame } from "../../hooks/useGame";
import { REVEAL_HIDDEN, REVEAL_REVEALING, useIntroReveal } from "../../hooks/useIntroReveal";
import { useIsMyTurn } from "../../hooks/useIsMyTurn";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { useRollingNumber } from "../../hooks/useRollingNumber";
import { useViewport } from "../../hooks/useViewport";
import { useWarmedSpriteCanvas } from "../../hooks/useWarmedSpriteCanvas";
import { extractManaSearchOptions, extractTurnOptions } from "../../rust/legalActionUtils";
import type { ClientPlayer, ClientStolenDie, LegalAction, TacticId } from "../../rust/types";
import { playSound } from "../../utils/audioManager";
import {
  DEV_WORLD_VFX_LEVEL_UP,
  subscribeDevWorldVfxPreview,
} from "../../utils/devWorldVfxPreview";
import { getTacticSpriteData, getTacticSpriteStyle } from "../../utils/cardAtlas";
import { CARD_ASPECT } from "../CardInteraction/cardStageGeometry";
import { getTacticMetadata, resolveHeldTacticStatus } from "../Hand/tacticCatalog";
import { PENDING_KIND_TACTIC_DECISION } from "../Overlays/tacticDecision";
import { skillImagePath } from "../../utils/skillImagePath";
import { getSkillDescription } from "../../rust/generated/skillDescriptions";
import { X_SPACE_REPUTATION } from "../../rust/generated/siteRules";
import { getCornerPlateUnit } from "../../utils/tableLayout";
import {
  extractBorrowedUsableSkills,
  extractSkillActions,
  getLevelProgressionInfo,
  getNextLevelFame,
} from "./heroMatData";
import "./HeroMat.css";

const CRYSTAL_COLORS = [MANA_RED, MANA_BLUE, MANA_GREEN, MANA_WHITE] as const;
const CRYSTAL_SLOTS = [1, 2, 3] as const;
/** In table units, like everything on the mat. */
const TACTIC_HEIGHT_UNITS = 7;
/** Large enough to read its rules. */
const TACTIC_CLOSE_UP_SCALE = 2.6;

const FAME_BANNER_URL = assetUrl("icons/fame.png");
const ARMOR_URL = assetUrl("icons/armor.png");

function getSkillMonogram(skillName: string): string {
  const words = skillName.trim().split(/\s+/).filter(Boolean);
  if (words.length >= 2) {
    return `${words[0]?.[0] ?? ""}${words[1]?.[0] ?? ""}`.toUpperCase();
  }
  return skillName.trim().slice(0, 2).toUpperCase();
}

interface SkillTokenProps {
  readonly skillId: string;
  readonly action: LegalAction | undefined;
  readonly label: string;
  readonly onUse: (action: LegalAction) => void;
}

/** The token can always be pointed at to read what it does, even when it can't be used. */
const SkillToken = memo(function SkillToken({ skillId, action, label, onUse }: SkillTokenProps) {
  const textId = useId();
  const src = skillImagePath(skillId);
  const [failedSrc, setFailedSrc] = useState<string | null>(null);
  const shortName = formatEntityName(skillId);
  return (
    <span>
      <button
        type="button"
        className="hero-mat__skill"
        aria-label={failedSrc === src ? label : undefined}
        aria-disabled={!action}
        aria-describedby={textId}
        onClick={() => action && onUse(action)}
      >
        {failedSrc === src ? (
          <span className="hero-mat__skill-fallback" aria-hidden="true" title={label}>
            <span className="hero-mat__skill-monogram">{getSkillMonogram(shortName)}</span>
          </span>
        ) : (
          <img src={src} alt={label} onError={() => setFailedSrc(src)} />
        )}
      </button>
      <span className="hero-mat__closer" role="tooltip" id={textId}>
        <strong className="hero-mat__closer-name">{label}</strong>
        {getSkillDescription(skillId)}
      </span>
    </span>
  );
});

interface TacticCardProps {
  readonly tacticId: TacticId;
  readonly isFlipped: boolean;
  readonly stolenManaDie: ClientStolenDie | null | undefined;
  readonly isPendingPickEffect: boolean;
  readonly height: number;
  readonly closeUpScale: number;
  readonly action: LegalAction | undefined;
  readonly onUse: (action: LegalAction) => void;
}

const TacticCard = memo(function TacticCard({
  tacticId,
  isFlipped,
  stolenManaDie,
  isPendingPickEffect,
  height,
  closeUpScale,
  action,
  onUse,
}: TacticCardProps) {
  const meta = getTacticMetadata(tacticId);
  const name = meta?.name ?? formatEntityName(tacticId);
  const status = resolveHeldTacticStatus({
    tacticId,
    tacticFlipped: isFlipped,
    stolenManaDie,
    canActivateNow: Boolean(action),
    isPendingPickEffect,
  });
  const spriteData = getTacticSpriteData(tacticId);
  const closeUpHeight = height * closeUpScale;
  const thumb = useWarmedSpriteCanvas(spriteData, `tactic:${tacticId}`, height, CARD_ASPECT, true, false);
  const closeUp = useWarmedSpriteCanvas(
    spriteData,
    `tactic-close:${tacticId}`,
    closeUpHeight,
    CARD_ASPECT,
    true,
    false,
  );
  const spriteStyle = thumb.useWarmedCanvas || thumb.isAwaitingSheet
    ? { width: `${thumb.displayWidth}px`, height: `${height}px` }
    : getTacticSpriteStyle(tacticId, height);
  const closeUpStyle = closeUp.useWarmedCanvas || closeUp.isAwaitingSheet
    ? { width: `${closeUp.displayWidth}px`, height: `${closeUpHeight}px` }
    : getTacticSpriteStyle(tacticId, closeUpHeight);
  const className = status.isSpent ? "hero-mat__tactic hero-mat__tactic--spent" : "hero-mat__tactic";
  return (
    <>
      <button
        type="button"
        className={className}
        aria-disabled={!action}
        aria-label={action ? `Use ${name}` : `Your tactic: ${name} (${status.label})`}
        onClick={() => action && onUse(action)}
      >
        {spriteStyle && (
          <span className="hero-mat__tactic-art" style={spriteStyle} data-sprite-src={thumb.spriteSrc}>
            {thumb.useWarmedCanvas && (
              <canvas ref={thumb.canvasRef} style={{ display: "block", width: "100%", height: "100%" }} />
            )}
          </span>
        )}
        <span
          className={[
            "hero-mat__tactic-status",
            status.isActionable && "hero-mat__tactic-status--ready",
            status.isSpent && "hero-mat__tactic-status--spent",
          ]
            .filter(Boolean)
            .join(" ")}
          data-testid="hero-mat-tactic-status"
        >
          {status.label}
        </span>
      </button>
      {(closeUpStyle || meta) && (
        <span className="hero-mat__closer hero-mat__closer--card" aria-hidden="true">
          {closeUpStyle && (
            <span className="hero-mat__tactic-art" style={closeUpStyle} data-sprite-src={closeUp.spriteSrc}>
              {closeUp.useWarmedCanvas && (
                <canvas ref={closeUp.canvasRef} style={{ display: "block", width: "100%", height: "100%" }} />
              )}
            </span>
          )}
          {meta && (
            <span className="hero-mat__closer-caption" data-testid="hero-mat-tactic-closer-caption">
              <strong className="hero-mat__closer-caption-title">
                #{meta.order} {meta.name}
              </strong>
              <span className="hero-mat__closer-caption-meta">{meta.timingLabel}</span>
              <span className="hero-mat__closer-caption-rules">{meta.summary}</span>
              <span className="hero-mat__closer-caption-status">{status.detail}</span>
            </span>
          )}
        </span>
      )}
    </>
  );
});

interface HeroMatProps {
  /** Index tabs that stick up from the mat's top edge. */
  readonly tabs?: ReactNode;
  /** Optional player override used when spectating an active opponent's turn read-only. */
  readonly playerOverride?: ClientPlayer | null;
  /** True when rendering another player's read-only HeroMat in Spectator mode. */
  readonly isSpectating?: boolean;
}

/** Your own pieces (or an active opponent's read-only mat while spectating): hero, armor, fame, crystals, skills and tactic. */
export const HeroMat = memo(function HeroMat({
  tabs,
  playerOverride = null,
  isSpectating = false,
}: HeroMatProps) {
  const { state, legalActions, sendAction, epoch } = useGame();
  const myPlayer = useMyPlayer();
  const player = playerOverride ?? myPlayer;
  const isMyTurn = useIsMyTurn();
  const viewport = useViewport();
  const unit = getCornerPlateUnit(viewport);
  const tacticHeightUnits = viewport.height <= 720 ? 6.1 : TACTIC_HEIGHT_UNITS;
  const tacticCloseUpScale = viewport.height <= 640 ? 2.1 : TACTIC_CLOSE_UP_SCALE;
  const revealState = useIntroReveal(UI_REVEAL_TIMING.heroMat);

  const skillActions = useMemo(() => extractSkillActions(legalActions), [legalActions]);
  const tacticAction = useMemo(
    () =>
      isSpectating
        ? undefined
        : (extractTurnOptions(legalActions).activateTacticAction ??
          extractManaSearchOptions(legalActions).initiateAction),
    [isSpectating, legalActions],
  );

  // Track spent crystal slots via render-time comparison for a subtle tactile socket pulse.
  // Reset baseline whenever the displayed player changes (e.g. Watching <-> My Hand switch)
  // so comparing two different players' crystal inventories never triggers a false spend pulse.
  const currentPlayerId = player?.id;
  const currentCrystals = player?.crystals;
  const [prevCrystalSnapshot, setPrevCrystalSnapshot] = useState({
    playerId: currentPlayerId,
    crystals: currentCrystals,
  });
  const [spentSlots, setSpentSlots] = useState<ReadonlySet<string>>(() => new Set());
  const [lastSpentColor, setLastSpentColor] = useState<
    (typeof CRYSTAL_COLORS)[number] | undefined
  >(undefined);
  if (
    currentPlayerId !== prevCrystalSnapshot.playerId ||
    currentCrystals !== prevCrystalSnapshot.crystals
  ) {
    const isSamePlayer = currentPlayerId === prevCrystalSnapshot.playerId;
    const newlySpent = new Set<string>();
    let firstSpentColor: (typeof CRYSTAL_COLORS)[number] | undefined;
    if (isSamePlayer && prevCrystalSnapshot.crystals && currentCrystals) {
      for (const color of CRYSTAL_COLORS) {
        const before = prevCrystalSnapshot.crystals[color];
        const after = currentCrystals[color];
        if (after < before) {
          if (firstSpentColor === undefined) firstSpentColor = color;
          for (let slot = after + 1; slot <= before; slot++) {
            newlySpent.add(`${color}-${slot}`);
          }
        }
      }
    }
    setPrevCrystalSnapshot({ playerId: currentPlayerId, crystals: currentCrystals });
    if (!isSamePlayer) {
      if (spentSlots.size > 0) setSpentSlots(new Set());
      setLastSpentColor(undefined);
    } else if (newlySpent.size > 0) {
      setSpentSlots(newlySpent);
      setLastSpentColor(firstSpentColor);
    }
  }

  useEffect(() => {
    if (spentSlots.size === 0) return;
    if (!isSpectating) {
      playSound("manaInfuse", lastSpentColor ? { manaColor: lastSpentColor } : undefined);
    }
    const timeout = setTimeout(() => setSpentSlots(new Set()), 420);
    return () => clearTimeout(timeout);
  }, [spentSlots, isSpectating, lastSpentColor]);

  // Track same-player level-up increments for portrait golden aura, fame bar celebration shimmer & fanfare.
  const currentLevel = player?.level;
  const [prevLevelSnapshot, setPrevLevelSnapshot] = useState({
    playerId: currentPlayerId,
    level: currentLevel,
  });
  const [levelUpPulseKey, setLevelUpPulseKey] = useState(0);
  const [isCelebratingLevelUp, setIsCelebratingLevelUp] = useState(false);
  if (
    currentPlayerId !== prevLevelSnapshot.playerId ||
    currentLevel !== prevLevelSnapshot.level
  ) {
    const isSamePlayer = currentPlayerId === prevLevelSnapshot.playerId;
    const didLevelUp =
      isSamePlayer &&
      !isSpectating &&
      prevLevelSnapshot.level !== undefined &&
      currentLevel !== undefined &&
      currentLevel > prevLevelSnapshot.level;
    setPrevLevelSnapshot({ playerId: currentPlayerId, level: currentLevel });
    if (!isSamePlayer) {
      if (isCelebratingLevelUp) setIsCelebratingLevelUp(false);
    } else if (didLevelUp) {
      setLevelUpPulseKey((k) => k + 1);
      setIsCelebratingLevelUp(true);
    }
  }

  useEffect(() => {
    return subscribeDevWorldVfxPreview((kind) => {
      if (kind !== DEV_WORLD_VFX_LEVEL_UP) return;
      setLevelUpPulseKey((k) => k + 1);
      setIsCelebratingLevelUp(true);
    });
  }, []);

  useEffect(() => {
    if (levelUpPulseKey === 0) return;
    playSound("levelUp");
    const timeout = setTimeout(() => setIsCelebratingLevelUp(false), 520);
    return () => clearTimeout(timeout);
  }, [levelUpPulseKey]);

  const rolledFame = useRollingNumber(player?.fame ?? 0, { resetKey: currentPlayerId });
  const rolledReputation = useRollingNumber(player?.reputation ?? 0, { resetKey: currentPlayerId });

  // Online multiplayer lets non-active players return interactive skills while waiting.
  const isOwner = !isSpectating && (!state?.viewerPlayerId || state.viewerPlayerId === player?.id);
  const epochRef = useRef(epoch);
  useEffect(() => {
    epochRef.current = epoch;
  }, [epoch]);
  const handleUse = useCallback(
    (action: LegalAction) => {
      if (isMyTurn && !isSpectating) sendAction(action, epochRef.current);
    },
    [isMyTurn, isSpectating, sendAction],
  );
  const handleReturn = useCallback(
    (action: LegalAction) => {
      if (isOwner) sendAction(action, epochRef.current);
    },
    [isOwner, sendAction],
  );

  if (!player || revealState === REVEAL_HIDDEN) return null;

  const heroName = HERO_NAMES[player.hero as HeroId];
  const nextLevelFame = getNextLevelFame(player.level, player.fame);
  const progression = getLevelProgressionInfo(player.level, player.fame);
  const displayedReputation =
    rolledReputation.value > 0 ? `+${rolledReputation.value}` : `${rolledReputation.value}`;
  const isXSpaceReputation = player.reputation === X_SPACE_REPUTATION;
  const reputationClassName = [
    "hero-mat__rep-value",
    rolledReputation.pulseKey > 0 &&
      rolledReputation.direction === "up" &&
      "hero-mat__rep-value--up",
    rolledReputation.pulseKey > 0 &&
      rolledReputation.direction === "down" &&
      "hero-mat__rep-value--down",
  ]
    .filter(Boolean)
    .join(" ");
  const fameValueClassName = [
    "hero-mat__fame-value",
    rolledFame.pulseKey > 0 && rolledFame.direction === "up" && "hero-mat__fame-value--up",
    rolledFame.pulseKey > 0 && rolledFame.direction === "down" && "hero-mat__fame-value--down",
  ]
    .filter(Boolean)
    .join(" ");
  const borrowedUsableSkills = isSpectating
    ? []
    : extractBorrowedUsableSkills(skillActions.usable, player.skills);
  const returnableSkills = isSpectating ? [] : [...skillActions.returnable];
  const totalSkillCount =
    player.skills.length + borrowedUsableSkills.length + returnableSkills.length;
  const hasSkills = totalSkillCount > 0;
  const isCompactSkills = totalSkillCount >= 5;
  const matClassName = [
    "hero-mat",
    revealState === REVEAL_REVEALING && "hero-mat--arriving",
    isSpectating && "hero-mat--spectating",
  ]
    .filter(Boolean)
    .join(" ");

  return (
    <section
      className={matClassName}
      data-spectating={isSpectating ? "true" : undefined}
      aria-label={isSpectating ? `Spectating ${heroName}'s mat` : `${heroName}'s mat`}
    >
      {tabs && <div className="hero-mat__tabs">{tabs}</div>}

      {isSpectating && (
        <div className="hero-mat__spectating-ribbon" data-testid="hero-mat-spectating-ribbon">
          {`Spectating · ${heroName}`}
        </div>
      )}

      {hasSkills && (
        <div
          className={isCompactSkills ? "hero-mat__skills hero-mat__skills--compact" : "hero-mat__skills"}
          data-skill-count={totalSkillCount}
        >
          {player.skills.map((skillId) => {
            const flipAction = isSpectating ? undefined : skillActions.flippable.get(skillId);
            const useAction = isSpectating ? undefined : (skillActions.usable.get(skillId) ?? flipAction);
            return (
              <SkillToken
                key={skillId}
                skillId={skillId}
                action={useAction}
                label={flipAction ? `Flip ${formatEntityName(skillId)} back` : formatEntityName(skillId)}
                onUse={handleUse}
              />
            );
          })}
          {borrowedUsableSkills.map(([skillId, action]) => (
            <SkillToken
              key={`borrowed-${skillId}`}
              skillId={skillId}
              action={action}
              label={formatEntityName(skillId)}
              onUse={handleUse}
            />
          ))}
          {returnableSkills.map(([skillId, action]) => (
            <SkillToken
              key={`return-${skillId}`}
              skillId={skillId}
              action={isOwner ? action : undefined}
              label={`Return ${formatEntityName(skillId)}`}
              onUse={handleReturn}
            />
          ))}
        </div>
      )}

      <div className="hero-mat__body">
        <div
          className={
            isCelebratingLevelUp
              ? "hero-mat__portrait hero-mat__portrait--levelup"
              : "hero-mat__portrait"
          }
        >
          <img src={getHeroTokenUrl(player.hero as HeroId)} alt="" />
          <img className="hero-mat__bezel" src={UI_ART.heroHexBezel} alt="" aria-hidden="true" />
        </div>

        <div className="hero-mat__facts">
          <h2 className="hero-mat__name">{heroName}</h2>
          <p
            className="hero-mat__level"
            title={
              isXSpaceReputation
                ? `Reputation ${X_SPACE_REPUTATION} (X): normally blocks site interaction unless reputation is ignored. Defeat rampaging enemies or raise reputation to interact again.`
                : undefined
            }
          >
            Level {player.level}, reputation{" "}
            <span key={rolledReputation.pulseKey} className={reputationClassName}>
              {isXSpaceReputation ? `${displayedReputation} (X)` : displayedReputation}
            </span>
            <span
              className="hero-mat__hand-limit"
              data-testid="hero-mat-hand-limit"
              title={`Hand limit ${player.handLimit}. Draw back up to ${player.handLimit} cards at end of turn.`}
            >
              {`Hand limit ${player.handLimit}`}
            </span>
            {isXSpaceReputation && (
              <span className="hero-mat__rep-x" data-testid="hero-mat-rep-x">
                {player.siteInteractionBlockedByReputation ? "No interaction" : "Normally blocks interaction"}
              </span>
            )}
          </p>
          <div className="hero-mat__pieces">
            <span
              className="hero-mat__piece"
              style={{ backgroundImage: `url("${ARMOR_URL}")` }}
              title={`Armor ${player.armor}. Enemy damage is divided by your Armor (rounded up) to determine Wounds.`}
            >
              <span className="visually-hidden">Armor </span>
              {player.armor}
            </span>
            <span
              className={[
                "hero-mat__piece",
                "hero-mat__piece--fame",
                player.fame < 0 && "hero-mat__piece--negative",
              ]
                .filter(Boolean)
                .join(" ")}
              style={{ backgroundImage: `url("${FAME_BANNER_URL}")` }}
              title={
                player.fame < 0
                  ? `Fame ${player.fame} (track space ${120 + player.fame}). Next level at ${nextLevelFame ?? 3} Fame.`
                  : nextLevelFame === null
                    ? `Fame ${player.fame}. Maximum level reached.`
                    : `Fame ${player.fame}. Next level at ${nextLevelFame} Fame to gain a Skill or Command token.`
              }
            >
              <span className="visually-hidden">Fame </span>
              <span key={rolledFame.pulseKey} className={fameValueClassName}>
                {rolledFame.value}
              </span>
            </span>
            {nextLevelFame !== null && (
              <span className="hero-mat__next">
                Next level
                <br />
                at {nextLevelFame} fame
              </span>
            )}
          </div>
          {progression.nextLevel !== null && (
            <div className="hero-mat__progress">
              <div
                className={
                  isCelebratingLevelUp
                    ? "hero-mat__fame-bar hero-mat__fame-bar--celebrate"
                    : "hero-mat__fame-bar"
                }
                data-testid="hero-mat-fame-bar"
                role="progressbar"
                aria-label="Fame toward next level"
                aria-valuemin={progression.currentFloor}
                aria-valuemax={progression.nextThreshold ?? progression.currentFloor}
                aria-valuenow={Math.max(
                  progression.currentFloor,
                  Math.min(player.fame, progression.nextThreshold ?? player.fame),
                )}
              >
                <span
                  className={
                    progression.pendingLevelUps > 0
                      ? "hero-mat__fame-fill hero-mat__fame-fill--ready"
                      : "hero-mat__fame-fill"
                  }
                  style={{ width: `${Math.round(progression.progressFraction * 100)}%` }}
                />
              </div>
              <p
                className={
                  progression.pendingLevelUps > 0
                    ? "hero-mat__level-forecast hero-mat__level-forecast--ready"
                    : "hero-mat__level-forecast"
                }
                data-testid="hero-mat-level-forecast"
              >
                {progression.pendingLevelUps > 0
                  ? progression.pendingLevelUps === 1
                    ? `Level ${progression.nextLevel} ready at end of turn`
                    : `${progression.pendingLevelUps} levels ready at end of turn`
                  : progression.nextUnlockLabel
                    ? `Lv ${progression.nextLevel}: ${progression.nextUnlockLabel}`
                    : null}
              </p>
            </div>
          )}
        </div>

        {player.selectedTactic && (
          <TacticCard
            tacticId={player.selectedTactic as TacticId}
            isFlipped={player.tacticFlipped}
            stolenManaDie={player.stolenManaDie}
            isPendingPickEffect={player.pending?.kind === PENDING_KIND_TACTIC_DECISION}
            height={unit * tacticHeightUnits}
            closeUpScale={tacticCloseUpScale}
            action={tacticAction}
            onUse={handleUse}
          />
        )}
      </div>

      <ul className="hero-mat__crystals" aria-label="Crystals">
        {CRYSTAL_COLORS.map((color) => {
          const count = player.crystals[color];
          return (
            <li key={color} data-color={color} title={`${count} of 3 ${color} crystals`}>
              <span className="visually-hidden">{`${color}: ${count}`}</span>
              {CRYSTAL_SLOTS.map((slot) => {
                const isFilled = slot <= count;
                const wasJustSpent = !isFilled && spentSlots.has(`${color}-${slot}`);
                return (
                  <span
                    key={slot}
                    className={[
                      "hero-mat__crystal-slot",
                      isFilled ? "hero-mat__crystal-slot--filled" : "hero-mat__crystal-slot--empty",
                      wasJustSpent && "hero-mat__crystal-slot--spent",
                    ]
                      .filter(Boolean)
                      .join(" ")}
                    data-filled={isFilled ? "true" : "false"}
                    aria-hidden="true"
                  >
                    <img
                      className="hero-mat__crystal-socket"
                      src={UI_ART.crystalSocketHex}
                      alt=""
                      aria-hidden="true"
                    />
                    {isFilled && (
                      <img
                        className="hero-mat__crystal"
                        src={MANA_CRYSTAL_ART[color]}
                        alt=""
                        aria-hidden="true"
                      />
                    )}
                  </span>
                );
              })}
            </li>
          );
        })}
      </ul>
    </section>
  );
});
