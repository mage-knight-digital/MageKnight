/**
 * The parts shared by every screen where heroes are picked: the setup step,
 * joining a room, and the lobby.
 */

import {
  memo,
  useCallback,
  useEffect,
  useRef,
  useState,
  useSyncExternalStore,
  type CSSProperties,
  type FocusEvent,
} from "react";
import { createPortal } from "react-dom";
import { useHeldKeyboard } from "../../hooks/useHeldKeyboard";
import type { HeroId, TeamId } from "@mage-knight/shared";
import { TEAM_A, TEAM_B, TEAM_LABELS } from "@mage-knight/shared";
import { getManaIconUrl } from "../../assets/assetPaths";
import { useWarmedSpriteCanvas } from "../../hooks/useWarmedSpriteCanvas";
import type { CardId } from "../../rust/types";
import {
  getCardSpriteData,
  getCardSpriteStyle,
  getInsetSpriteSourceRect,
  isAtlasLoaded,
  loadAtlas,
  subscribeAtlasLoaded,
} from "../../utils/cardAtlas";
import { observeElementsResize } from "../../utils/observeResize";
import { loadWarmedSheetSource } from "../../utils/pixiTextureLoader";
import { requestCroppedSprite } from "../../utils/warmedSpriteCanvas";
import { CARD_ASPECT } from "../CardInteraction/cardStageGeometry";
import { HeroHexFace, HeroTile } from "./HeroTile";
import {
  HERO_PROFILE,
  MANA_LABEL,
  metaFor,
  openingSentences,
  type HeroSignatureCard,
} from "./heroMeta";
import type { SeatRow } from "./seats";

const LORE_LENGTH = 185;
const SIGNATURE_THUMB_RENDER_HEIGHT = 112;
const SIGNATURE_ZOOM_HEIGHT = 340;
export const HERO_SCROLL_CUE_SHOW_THRESHOLD_PX = 16;
export const HERO_SCROLL_CUE_HIDE_THRESHOLD_PX = 4;

/**
 * Politely pre-crop all hero signature card 112px thumbnails off the main thread
 * once Beat II mounts and the basic_actions sheet is decoded, so hovering or
 * switching between any of the 7 heroes blits synchronously on frame 0.
 */
export function prewarmHeroSignatureThumbnails(): void {
  if (!isAtlasLoaded()) return;
  const spritesBySrc = new Map<string, ReturnType<typeof getCardSpriteData>[]>();
  const seenCardIds = new Set<CardId>();
  for (const profile of Object.values(HERO_PROFILE)) {
    for (const card of profile.signatureCards) {
      if (seenCardIds.has(card.cardId)) continue;
      seenCardIds.add(card.cardId);
      const sprite = getCardSpriteData(card.cardId);
      if (!sprite?.src) continue;
      const list = spritesBySrc.get(sprite.src);
      if (list) list.push(sprite);
      else spritesBySrc.set(sprite.src, [sprite]);
    }
  }
  for (const [src, sprites] of spritesBySrc) {
    void loadWarmedSheetSource(src).then((source) => {
      if (!source) return;
      for (const sprite of sprites) {
        if (!sprite) continue;
        const inset = getInsetSpriteSourceRect(sprite);
        const displayWidth = Math.round(SIGNATURE_THUMB_RENDER_HEIGHT * (inset.aspectRatio || CARD_ASPECT));
        void requestCroppedSprite(
          source,
          inset.sx,
          inset.sy,
          inset.sw,
          inset.sh,
          displayWidth,
          SIGNATURE_THUMB_RENDER_HEIGHT,
        );
      }
    });
  }
}

/** A click focuses a button too, but then the pointer already says what to show. */
function isKeyboardFocus(event: FocusEvent<HTMLElement>): boolean {
  return event.currentTarget.matches(":focus-visible");
}

function subscribeServerAtlas(): boolean {
  return false;
}

interface SignatureCardArtProps {
  readonly cardId: CardId;
  readonly name: string;
  readonly renderHeight: number;
  readonly keyPrefix: string;
  readonly atlasReady: boolean;
  readonly className: string;
  readonly fitContainer?: boolean;
}

const SignatureCardArt = memo(function SignatureCardArt({
  cardId,
  name,
  renderHeight,
  keyPrefix,
  atlasReady,
  className,
  fitContainer = false,
}: SignatureCardArtProps) {
  const spriteData = atlasReady ? getCardSpriteData(cardId) : null;
  const { useWarmedCanvas, isAwaitingSheet, spriteSrc, displayWidth, canvasRef } =
    useWarmedSpriteCanvas(spriteData, `${keyPrefix}:${cardId}`, renderHeight, CARD_ASPECT, true, true);
  const fallbackSpriteStyle =
    atlasReady && !useWarmedCanvas && !isAwaitingSheet
      ? getCardSpriteStyle(cardId, renderHeight)
      : null;
  const isLoading = !atlasReady || isAwaitingSheet;

  let artStyle: CSSProperties | undefined;
  if (fallbackSpriteStyle) {
    artStyle = fallbackSpriteStyle;
  } else if (!fitContainer) {
    artStyle = { width: `${displayWidth}px`, height: `${renderHeight}px` };
  }

  return (
    <span
      className={`${className}${isLoading ? " is-loading" : ""}`}
      style={artStyle}
      role="img"
      aria-label={name}
      aria-busy={isLoading || undefined}
      data-sprite-src={spriteSrc}
      data-card-art={cardId}
    >
      {useWarmedCanvas && (
        <canvas ref={canvasRef} className="setup-sig-card__canvas" />
      )}
    </span>
  );
});

interface SignatureCardZoomModalProps {
  readonly card: HeroSignatureCard;
  readonly isExpansionInactive: boolean;
  readonly atlasReady: boolean;
  readonly onClose: () => void;
}

function SignatureCardZoomModal({
  card,
  isExpansionInactive,
  atlasReady,
  onClose,
}: SignatureCardZoomModalProps) {
  const held = useHeldKeyboard('[data-testid="signature-card-zoom-close"]');

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.stopPropagation();
        onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [onClose]);

  const modal = (
    <div
      {...held}
      className="setup-sig-zoom-backdrop"
      data-testid="signature-card-zoom"
      role="dialog"
      aria-modal="true"
      aria-label={`${card.name} card details`}
      onClick={(event) => {
        if (event.target === event.currentTarget) {
          onClose();
        }
      }}
    >
      <div className="setup-sig-zoom">
        <div className="setup-sig-zoom__art-wrap">
          <SignatureCardArt
            cardId={card.cardId}
            name={card.name}
            renderHeight={SIGNATURE_ZOOM_HEIGHT}
            keyPrefix="sig-zoom"
            atlasReady={atlasReady}
            className="setup-sig-zoom__art"
          />
        </div>

        <div className="setup-sig-zoom__details">
          <div className="setup-sig-zoom__head">
            <div className="setup-sig-zoom__title-row">
              <img
                className="setup-sig-card__mana"
                src={getManaIconUrl(card.manaColor, "glossy")}
                alt=""
                aria-hidden="true"
              />
              <h2 className="setup-sig-zoom__title">{card.name}</h2>
            </div>
            <button
              type="button"
              className="setup-variant-ledger__close"
              data-testid="signature-card-zoom-close"
              aria-label={`Close ${card.name} preview`}
              onClick={onClose}
            >
              <span aria-hidden="true">×</span>
              <span>Close</span>
            </button>
          </div>

          <div className="setup-sig-zoom__meta">
            <span className="setup-sig-card__replaces">{card.replacesLabel}</span>
            {card.expansionNote && (
              <span className="setup-hero-profile__card-note">
                {isExpansionInactive ? `${card.expansionNote} off` : card.expansionNote}
              </span>
            )}
          </div>

          <dl className="setup-sig-zoom__effects">
            <div>
              <dt className="setup-sig-card__tier">Basic</dt>
              <dd>{card.basicSummary}</dd>
            </div>
            <div>
              <dt className={`setup-sig-card__tier setup-sig-card__tier--${card.manaColor}`}>
                Powered
              </dt>
              <dd>{card.poweredSummary}</dd>
            </div>
          </dl>

          {isExpansionInactive && (
            <p className="setup-sig-zoom__inactive-note">
              Enable The Lost Legion expansion in Adventure setup to include this card in your
              starting deck.
            </p>
          )}
        </div>
      </div>
    </div>
  );

  if (typeof document !== "undefined") {
    return createPortal(modal, document.body);
  }
  return modal;
}

interface HeroIntroProps {
  readonly heroId: HeroId;
  /** True when this hero is currently seated for the active player. */
  readonly isSeated?: boolean;
  /** True when another player has already claimed this hero. */
  readonly isTaken?: boolean;
  /** True when the player is previewing an unseated hero before committing. */
  readonly showSelectionState?: boolean;
  /** Optional handler to confirm choosing the previewed hero directly from the dossier. */
  readonly onChooseHero?: (heroId: HeroId) => void;
  /** Disables the inline choose button while submitting. */
  readonly disabled?: boolean;
  /** Whether The Lost Legion expansion is active (dims Lost Legion signature card chips when false). */
  readonly isLostLegionEnabled?: boolean;
}

/** Who the hero is, with mechanical profile, visual signature cards, and selection status. */
export const HeroIntro = memo(function HeroIntro({
  heroId,
  isSeated = false,
  isTaken = false,
  showSelectionState = false,
  onChooseHero,
  disabled = false,
  isLostLegionEnabled = true,
}: HeroIntroProps) {
  const hero = metaFor(heroId);
  const featureRef = useRef<HTMLElement>(null);
  const featureBodyRef = useRef<HTMLDivElement>(null);
  const [canScrollDown, setCanScrollDown] = useState(false);
  const atlasReady = useSyncExternalStore(
    subscribeAtlasLoaded,
    isAtlasLoaded,
    subscribeServerAtlas,
  );
  const [zoomState, setZoomState] = useState<{
    readonly heroId: HeroId;
    readonly cardId: CardId;
  } | null>(null);

  useEffect(() => {
    void loadAtlas().catch(() => {
      // Offline/headless fallback keeps the framed signature card placeholder visible.
    });
  }, []);

  // Pre-crop all 7 heroes' 112px signature thumbnails once off the main thread so
  // switching between heroes hits the synchronous ImageBitmap cache on frame 0.
  useEffect(() => {
    if (!atlasReady) return;
    prewarmHeroSignatureThumbnails();
  }, [atlasReady]);

  const syncScrollCue = useCallback(() => {
    const el = featureRef.current;
    if (!el) return;
    const remaining = el.scrollHeight - el.clientHeight - el.scrollTop;
    setCanScrollDown((prev) =>
      prev
        ? remaining > HERO_SCROLL_CUE_HIDE_THRESHOLD_PX
        : remaining > HERO_SCROLL_CUE_SHOW_THRESHOLD_PX,
    );
  }, []);

  // Keep a single ResizeObserver + scroll listener for the lifetime of HeroIntro
  // instead of tearing down and recreating observers on every hero hover switch.
  useEffect(() => {
    const el = featureRef.current;
    if (!el) return;
    const bodyEl = featureBodyRef.current;
    syncScrollCue();
    el.addEventListener("scroll", syncScrollCue, { passive: true });
    window.addEventListener("resize", syncScrollCue, { passive: true });
    const targets: Element[] = bodyEl ? [el, bodyEl] : [el];
    const stopObserving = observeElementsResize(targets, syncScrollCue);
    return () => {
      el.removeEventListener("scroll", syncScrollCue);
      window.removeEventListener("resize", syncScrollCue);
      stopObserving();
    };
  }, [syncScrollCue]);

  useEffect(() => {
    const el = featureRef.current;
    if (el && el.scrollTop !== 0) {
      el.scrollTop = 0;
    }
    syncScrollCue();
  }, [heroId, isLostLegionEnabled, showSelectionState, isSeated, isTaken, syncScrollCue]);

  const zoomedCard =
    zoomState?.heroId === heroId
      ? hero.signatureCards.find((card) => card.cardId === zoomState.cardId) ?? null
      : null;

  return (
    <div
      className="setup-feature-wrap setup-feature-wrap--hero"
      data-can-scroll-down={canScrollDown ? "true" : undefined}
    >
      <section
        ref={featureRef}
        className="setup-feature setup-feature--hero"
        aria-label={`${hero.name} profile`}
      >
        <div className="setup-feature__body" ref={featureBodyRef}>
          <div className="setup-hero__head">
        {showSelectionState && (
          <div className="setup-hero__status-row">
            {isSeated ? (
              <p
                className="setup-hero__state is-chosen"
                data-testid="hero-selection-state"
                role="status"
              >
                <svg className="setup-hero__check-icon" viewBox="0 0 16 16" aria-hidden="true">
                  <path
                    d="M3.2 8.4 6.5 11.7 13 4.8"
                    fill="none"
                    stroke="currentColor"
                    strokeWidth="2.3"
                    strokeLinecap="round"
                    strokeLinejoin="round"
                  />
                </svg>
                {`Selected: ${hero.name}`}
              </p>
            ) : isTaken ? (
              <p
                className="setup-hero__state is-taken"
                data-testid="hero-selection-state"
              >
                Taken by another player
              </p>
            ) : (
              <>
                <p
                  className="setup-hero__state is-preview"
                  data-testid="hero-selection-state"
                >
                  {onChooseHero
                    ? "Previewing — click portrait or button to choose"
                    : "Previewing. Click portrait to choose."}
                </p>
                {onChooseHero && (
                  <button
                    type="button"
                    className="setup-button setup-button--primary setup-hero__choose-btn"
                    data-testid="hero-choose-inline-btn"
                    disabled={disabled}
                    onClick={() => onChooseHero(heroId)}
                  >
                    {`Choose ${hero.name}`}
                  </button>
                )}
              </>
            )}
          </div>
        )}
        <h1 className="setup-feature__title">{hero.name}</h1>
        <p className="setup-party__title">{hero.title}</p>
      </div>

      <div className="setup-hero-profile" data-testid="hero-profile-strip">
        <dl className="setup-hero-profile__stats">
          <div className="setup-hero-profile__stat">
            <dt>Base armor</dt>
            <dd>{hero.baseArmor}</dd>
          </div>
          <div className="setup-hero-profile__stat">
            <dt>Hand limit</dt>
            <dd>{hero.handLimit}</dd>
          </div>
          <div className="setup-hero-profile__stat setup-hero-profile__stat--affinity">
            <dt>Affinity</dt>
            <dd className="setup-party__mana">
              <img src={getManaIconUrl(hero.mana, "glossy")} alt="" />
              <span>{MANA_LABEL[hero.mana]}</span>
            </dd>
          </div>
        </dl>

        <div className="setup-hero-profile__cards">
          <div className="setup-hero-profile__cards-head">
            <span className="setup-hero-profile__label">Signature cards</span>
            <span className="setup-hero-profile__cards-hint">Click a card to enlarge</span>
          </div>
          <ul
            className="setup-hero-profile__card-list"
            data-card-count={hero.signatureCards.length}
          >
            {hero.signatureCards.map((card) => {
              const isExpansionInactive = Boolean(card.expansionNote) && !isLostLegionEnabled;
              return (
                <li key={card.cardId} className="setup-hero-profile__card-item">
                  <button
                    type="button"
                    className={`setup-sig-card${isExpansionInactive ? " setup-sig-card--inactive" : ""}`}
                    data-card-id={card.cardId}
                    data-testid={
                      isExpansionInactive
                        ? "signature-card-inactive"
                        : `signature-card-${card.cardId}`
                    }
                    aria-label={`Inspect ${card.name} signature card`}
                    title={
                      isExpansionInactive
                        ? `${card.name} is inactive — enable The Lost Legion expansion in Adventure setup to include this card.`
                        : `Click to view full ${card.name} card`
                    }
                    onMouseEnter={() => {
                      if (!atlasReady) return;
                      const sprite = getCardSpriteData(card.cardId);
                      if (!sprite?.src) return;
                      void loadWarmedSheetSource(sprite.src).then((source) => {
                        if (!source) return;
                        const inset = getInsetSpriteSourceRect(sprite);
                        const zoomW = Math.round(SIGNATURE_ZOOM_HEIGHT * (inset.aspectRatio || CARD_ASPECT));
                        void requestCroppedSprite(
                          source,
                          inset.sx,
                          inset.sy,
                          inset.sw,
                          inset.sh,
                          zoomW,
                          SIGNATURE_ZOOM_HEIGHT,
                        );
                      });
                    }}
                    onClick={() => setZoomState({ heroId, cardId: card.cardId })}
                  >
                    <span className="setup-sig-card__thumb-wrap">
                      <SignatureCardArt
                        cardId={card.cardId}
                        name={card.name}
                        renderHeight={SIGNATURE_THUMB_RENDER_HEIGHT}
                        keyPrefix="sig-thumb"
                        atlasReady={atlasReady}
                        className="setup-sig-card__thumb"
                        fitContainer
                      />
                    </span>

                    <span className="setup-sig-card__body">
                      <span className="setup-sig-card__head">
                        <span className="setup-sig-card__name">{card.name}</span>
                        <img
                          className="setup-sig-card__mana"
                          src={getManaIconUrl(card.manaColor, "glossy")}
                          alt=""
                          aria-hidden="true"
                        />
                        <span className="setup-sig-card__replaces">{card.replacesLabel}</span>
                        {card.expansionNote && (
                          <span className="setup-hero-profile__card-note">
                            {isExpansionInactive ? `${card.expansionNote} off` : card.expansionNote}
                          </span>
                        )}
                      </span>
                      <span className="setup-sig-card__effect">
                        <span className="setup-sig-card__tier">Basic</span>
                        <span className="setup-sig-card__text">{card.basicSummary}</span>
                      </span>
                      <span className="setup-sig-card__effect setup-sig-card__effect--powered">
                        <span className={`setup-sig-card__tier setup-sig-card__tier--${card.manaColor}`}>
                          Powered
                        </span>
                        <span className="setup-sig-card__text">{card.poweredSummary}</span>
                      </span>
                    </span>
                  </button>
                </li>
              );
            })}
          </ul>
        </div>

        <p className="setup-hero-profile__playstyle">{hero.playstyle}</p>
      </div>

      <p className="setup-feature__premise">{openingSentences(hero.flavor, LORE_LENGTH)}</p>
        </div>
      </section>

      <div
        className="setup-feature__scroll-cue"
        data-testid="hero-profile-scroll-cue"
        data-visible={canScrollDown ? "true" : "false"}
        aria-hidden="true"
      >
        <span>Scroll for more</span>
      </div>

      {zoomedCard && (
        <SignatureCardZoomModal
          card={zoomedCard}
          isExpansionInactive={Boolean(zoomedCard.expansionNote) && !isLostLegionEnabled}
          atlasReady={atlasReady}
          onClose={() => setZoomState(null)}
        />
      )}
    </div>
  );
});

interface SeatListProps {
  readonly seats: readonly SeatRow[];
  readonly onPointAway?: () => void;
  /** Called when the keyboard leaves a seat. */
  readonly onBlur?: () => void;
}

export const SeatList = memo(function SeatList({ seats, onPointAway, onBlur }: SeatListProps) {
  return (
    <ul className="setup-party__seats" aria-label="Players" onMouseLeave={onPointAway}>
      {seats.map(({ name, note, isActive, team, onSelect, onSelectTeam, onPointAt, onFocus, onClear }) => {
        const className = `setup-choice ${isActive ? "is-selected" : ""}`;
        const current = isActive ? "true" : undefined;
        const text = (
          <>
            <span className="setup-choice__name">{name}</span>
            <span className="setup-choice__note">{note}</span>
          </>
        );
        return (
          <li className="setup-party__seat" key={name}>
            <div className="setup-party__seat-row">
              {onSelect ? (
                <button
                  type="button"
                  className={className}
                  aria-current={current}
                  onClick={onSelect}
                  onMouseEnter={onPointAt}
                  onFocus={(event) => {
                    if (isKeyboardFocus(event)) onFocus?.();
                  }}
                  onBlur={onBlur}
                >
                  {text}
                </button>
              ) : (
                <div className={className} aria-current={current}>
                  {text}
                </div>
              )}
              {onClear && (
                <button
                  type="button"
                  className="setup-button setup-button--ghost setup-party__clear"
                  aria-label={`Clear ${name}'s hero`}
                  onClick={(event) => {
                    // This button goes away with the hero, so hand its focus to the seat.
                    event.currentTarget.parentElement?.querySelector("button")?.focus();
                    onClear();
                  }}
                >
                  Clear
                </button>
              )}
            </div>
            {team && onSelectTeam && (
              <div className="setup-party__team-toggle" role="group" aria-label={`Team for ${name}`}>
                {([TEAM_A, TEAM_B] as const).map((option: TeamId) => (
                  <button
                    key={option}
                    type="button"
                    className={`setup-toggle setup-toggle--compact ${team === option ? "is-selected" : ""}`}
                    aria-pressed={team === option}
                    onClick={() => onSelectTeam(option)}
                  >
                    {TEAM_LABELS[option]}
                  </button>
                ))}
              </div>
            )}
          </li>
        );
      })}
    </ul>
  );
});

interface HeroChoicesProps {
  readonly heroes: readonly HeroId[];
  /** The hero in each seat, in seat order. */
  readonly seats: readonly (string | null)[];
  /** The seat a click fills. Heroes in any other seat are taken. */
  readonly mySeatIndex: number;
  /** Nameplate line for a seated hero. */
  readonly seatNote: (seatIndex: number) => string | null;
  /** The hero actively hovered or keyboard-focused (null when resting). */
  readonly shownHeroId?: HeroId | null;
  readonly disabled?: boolean;
  readonly onPick: (heroId: HeroId) => void;
  /** The hero under the pointer, or null once it has left. */
  readonly onPointAt?: (heroId: HeroId | null) => void;
  /** The hero the keyboard is on, or null once it has moved away. */
  readonly onFocusHero?: (heroId: HeroId | null) => void;
}

export const HeroChoices = memo(function HeroChoices({
  heroes,
  seats,
  mySeatIndex,
  seatNote,
  shownHeroId,
  disabled = false,
  onPick,
  onPointAt,
  onFocusHero,
}: HeroChoicesProps) {
  return (
    <HeroTile
      heroes={heroes}
      label="Heroes"
      renderHero={(heroId, _index, style) => {
        const seat = seats.indexOf(heroId);
        const isSeated = seat >= 0;
        const isTaken = isSeated && seat !== mySeatIndex;
        const isPreviewed = Boolean(shownHeroId && heroId === shownHeroId && !isSeated);
        const state = [
          isPreviewed ? "is-shown" : "",
          isSeated ? "is-seated" : "",
          isTaken ? "is-taken" : "",
        ]
          .filter(Boolean)
          .join(" ");
        return (
          <button
            key={heroId}
            type="button"
            className={`setup-hex ${state}`}
            style={style}
            disabled={disabled}
            aria-pressed={isSeated}
            aria-disabled={isTaken || undefined}
            onClick={() => {
              if (!isTaken) onPick(heroId);
            }}
            onMouseEnter={() => onPointAt?.(heroId)}
            onMouseLeave={() => onPointAt?.(null)}
            onFocus={(event) => {
              if (isKeyboardFocus(event)) onFocusHero?.(heroId);
            }}
            onBlur={() => onFocusHero?.(null)}
          >
            <HeroHexFace
              heroId={heroId}
              note={isSeated ? seatNote(seat) : null}
              isSelected={isSeated && !isTaken}
            />
          </button>
        );
      }}
    />
  );
});
