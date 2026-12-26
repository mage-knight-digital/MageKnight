/**
 * Pre-game Hero Auction view rendered during `GamePhase::Setup` (`#475`).
 * Reuses `HeroChoices`, `HeroIntro`, and `SeatList` from `HeroPicker.tsx`.
 */

import { useMemo, useState } from "react";
import { HERO_NAMES, type HeroId } from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import type {
  ClientGameState,
  ClientHeroAuctionState,
  LegalAction,
} from "../../rust/types";
import { HeroChoices, HeroIntro, SeatList } from "./HeroPicker";
import type { SeatRow } from "./seats";
import "./SetupScreen.css";
import "./HeroAuctionView.css";

interface HeroAuctionViewProps {
  readonly state: ClientGameState;
  readonly auction: ClientHeroAuctionState;
}

const RAISE_DELTAS = [0, 1, 2, 5] as const;

function extractLegalBids(legalActions: readonly LegalAction[]): number[] {
  const bids: number[] = [];
  for (const action of legalActions) {
    if (typeof action === "object" && action !== null && "BidHeroAuction" in action) {
      bids.push(action.BidHeroAuction.fame);
    }
  }
  return bids.sort((a, b) => a - b);
}

function hasPassAction(legalActions: readonly LegalAction[]): boolean {
  return legalActions.includes("PassHeroAuction");
}

function extractPickableHeroes(legalActions: readonly LegalAction[]): HeroId[] {
  const heroes: HeroId[] = [];
  for (const action of legalActions) {
    if (typeof action === "object" && action !== null && "PickAuctionHero" in action) {
      heroes.push(action.PickAuctionHero.hero);
    }
  }
  return heroes;
}

function formatSeatLabel(playerId: string): string {
  const match = /^player_(\d+)$/.exec(playerId);
  if (match) {
    return `Player ${Number(match[1]) + 1}`;
  }
  return playerId;
}

export function HeroAuctionView({ state, auction }: HeroAuctionViewProps) {
  const { legalActions, sendAction, myPlayerId } = useGame();
  const [pointedHeroId, setPointedHeroId] = useState<HeroId | null>(null);
  const [focusedHeroId, setFocusedHeroId] = useState<HeroId | null>(null);
  const [customBidDraft, setCustomBidDraft] = useState<{
    readonly key: string;
    readonly value: string;
  } | null>(null);

  const legalBids = useMemo(() => extractLegalBids(legalActions), [legalActions]);
  const pickableHeroes = useMemo(() => extractPickableHeroes(legalActions), [legalActions]);
  const canPass = useMemo(() => hasPassAction(legalActions), [legalActions]);
  const canAct = legalActions.length > 0;

  const isPicking = auction.subPhase === "picking";
  const isChallenge = auction.subPhase === "challengeCheck";
  const isBidding = auction.subPhase === "bidding";

  const minLegalBid = legalBids[0] ?? auction.minBid ?? null;
  const maxLegalBid = legalBids.length > 0 ? legalBids[legalBids.length - 1]! : null;
  const bidWindowKey = `${auction.subPhase}:${auction.nominatedHero ?? ""}:${minLegalBid ?? ""}:${maxLegalBid ?? ""}`;
  const rawDraftValue =
    customBidDraft && customBidDraft.key === bidWindowKey ? customBidDraft.value : null;
  const parsedDraftBid =
    rawDraftValue !== null && /^\d+$/.test(rawDraftValue.trim())
      ? Number.parseInt(rawDraftValue.trim(), 10)
      : null;
  const clampedCustomBid =
    minLegalBid !== null && maxLegalBid !== null
      ? Math.min(Math.max(parsedDraftBid ?? minLegalBid, minLegalBid), maxLegalBid)
      : null;
  const displayCustomBid =
    rawDraftValue !== null ? rawDraftValue : clampedCustomBid !== null ? String(clampedCustomBid) : "";
  const effectiveSubmitBid = rawDraftValue !== null ? parsedDraftBid : clampedCustomBid;
  const isCustomBidValid = effectiveSubmitBid !== null && legalBids.includes(effectiveSubmitBid);

  const assignmentByPlayer = useMemo(() => {
    const map = new Map<string, { hero: HeroId; famePaid: number }>();
    for (const entry of auction.assignments) {
      map.set(entry.playerId, { hero: entry.hero, famePaid: entry.famePaid });
    }
    return map;
  }, [auction.assignments]);

  const seats: readonly SeatRow[] = useMemo(
    () =>
      auction.selectionOrder.map((playerId, index) => {
        const assigned = assignmentByPlayer.get(playerId);
        const isCurrent = auction.currentActorId === playerId;
        const isYou = myPlayerId === playerId;
        const label = `${formatSeatLabel(playerId)}${isYou ? " (you)" : ""}`;
        const rankLabel = `Order #${index + 1}`;
        let note: string;
        if (assigned) {
          const heroName = HERO_NAMES[assigned.hero] ?? assigned.hero;
          note =
            assigned.famePaid > 0
              ? `${rankLabel} · Won ${heroName} (−${assigned.famePaid} Fame)`
              : `${rankLabel} · Won ${heroName} (0 Fame)`;
        } else if (isCurrent) {
          note = isPicking
            ? `${rankLabel} · Picking a hero…`
            : isChallenge
              ? `${rankLabel} · Agree or bid?`
              : `${rankLabel} · Responding to bid…`;
        } else {
          note = `${rankLabel} · Waiting`;
        }
        return {
          name: label,
          note,
          isActive: isCurrent,
        };
      }),
    [auction.currentActorId, auction.selectionOrder, assignmentByPlayer, isChallenge, isPicking, myPlayerId]
  );

  const heroSeatIds = useMemo(
    () =>
      auction.selectionOrder.map((playerId) => assignmentByPlayer.get(playerId)?.hero ?? null),
    [assignmentByPlayer, auction.selectionOrder]
  );

  const shownHeroId: HeroId | null =
    pointedHeroId ??
    focusedHeroId ??
    auction.nominatedHero ??
    auction.availableHeroes[0] ??
    null;

  const actorLabel = auction.currentActorId ? formatSeatLabel(auction.currentActorId) : "Waiting";
  const pickerLabel = formatSeatLabel(auction.pickerId);
  const highestBidderLabel = auction.highestBidder
    ? formatSeatLabel(auction.highestBidder)
    : null;
  const nominatedHeroName = auction.nominatedHero
    ? (HERO_NAMES[auction.nominatedHero] ?? auction.nominatedHero)
    : null;

  const quickBids = useMemo(() => {
    if (minLegalBid === null) return [];
    const legalSet = new Set(legalBids);
    const values: number[] = [];
    for (const delta of RAISE_DELTAS) {
      const candidate = minLegalBid + delta;
      if (legalSet.has(candidate) && !values.includes(candidate)) {
        values.push(candidate);
      }
    }
    return values;
  }, [legalBids, minLegalBid]);

  const handlePickHero = (heroId: HeroId) => {
    if (!canAct || !pickableHeroes.includes(heroId)) return;
    sendAction({ PickAuctionHero: { hero: heroId } });
  };

  const handleBid = (fame: number) => {
    if (!canAct || !legalBids.includes(fame)) return;
    setCustomBidDraft(null);
    sendAction({ BidHeroAuction: { fame } });
  };

  const handlePass = () => {
    if (!canAct || !canPass) return;
    setCustomBidDraft(null);
    sendAction("PassHeroAuction");
  };

  const phaseHeadline = isPicking
    ? `${actorLabel}: choose a Hero`
    : isChallenge
      ? `${pickerLabel} picked ${nominatedHeroName ?? "a Hero"}`
      : `${nominatedHeroName ?? "Hero"} Auction`;

  const remainingUnpicked = state.players.length - auction.assignments.length;

  return (
    <div className="setup-screen hero-auction" data-testid="hero-auction-view">
      <header className="setup-spine">
        <div className="setup-spine__context">
          <span className="setup-spine__context-value">Auctioning the Heroes</span>
          <span className="setup-spine__context-value">
            {remainingUnpicked} {remainingUnpicked === 1 ? "seat" : "seats"} left
          </span>
          {auction.highestBid > 0 && highestBidderLabel && (
            <span className="setup-spine__context-value" data-testid="auction-highest-bid">
              High bid: {auction.highestBid} Fame ({highestBidderLabel})
            </span>
          )}
        </div>
      </header>

      <main className="setup-beat setup-beat--enter setup-party setup-party--shared hero-auction__body">
        <SeatList seats={seats} />

        <div className="hero-auction__center">
          {shownHeroId && <HeroIntro heroId={shownHeroId} />}

          <section className="hero-auction__panel" aria-live="polite">
            <h2 className="hero-auction__headline">{phaseHeadline}</h2>

            {isPicking && (
              <p className="hero-auction__status">
                {canAct
                  ? remainingUnpicked === 1
                    ? "You are the last player remaining — your pick is yours for 0 Fame."
                    : "Select an available Hero to nominate."
                  : `Waiting for ${actorLabel} to pick a Hero…`}
              </p>
            )}

            {(isChallenge || isBidding) && (
              <>
                <p className="hero-auction__status">
                  {isChallenge
                    ? canAct
                      ? `${actorLabel}: agree to let ${pickerLabel} take ${nominatedHeroName} for 0 Fame, or bid at least 1 Fame.`
                      : `Waiting for ${actorLabel} to agree or challenge…`
                    : canAct
                      ? auction.canMatch && minLegalBid !== null
                        ? `${actorLabel}: you are earlier in selection order and may match ${minLegalBid} Fame, raise, or give up.`
                        : `${actorLabel}: bid at least ${minLegalBid ?? auction.highestBid + 1} Fame to stay in, or pass.`
                      : `Waiting for ${actorLabel} to respond…`}
                </p>

                {canAct && (
                  <div className="hero-auction__controls">
                    <button
                      type="button"
                      className="setup-button setup-button--ghost"
                      data-testid="auction-pass-button"
                      disabled={!canPass}
                      onClick={handlePass}
                    >
                      {isChallenge ? "Agree (Pass)" : "Give Up (Pass)"}
                    </button>

                    <div className="hero-auction__quick-bids">
                      {quickBids.map((bid) => {
                        const isMatch = isBidding && auction.canMatch && bid === auction.highestBid;
                        return (
                          <button
                            key={bid}
                            type="button"
                            className={`setup-button ${isMatch ? "setup-button--primary" : "setup-button--secondary"}`}
                            data-testid={isMatch ? "auction-match-button" : `auction-bid-${bid}`}
                            onClick={() => handleBid(bid)}
                          >
                            {isMatch ? `Match (${bid} Fame)` : `Bid ${bid} Fame`}
                          </button>
                        );
                      })}
                    </div>

                    {clampedCustomBid !== null && minLegalBid !== null && maxLegalBid !== null && (
                      <div className="hero-auction__stepper">
                        <button
                          type="button"
                          className="setup-toggle setup-toggle--compact"
                          aria-label="Decrease bid"
                          disabled={clampedCustomBid <= minLegalBid}
                          onClick={() =>
                            setCustomBidDraft({
                              key: bidWindowKey,
                              value: String(Math.max(minLegalBid, clampedCustomBid - 1)),
                            })
                          }
                        >
                          −
                        </button>
                        <input
                          type="number"
                          className="hero-auction__bid-input"
                          aria-label="Custom bid Fame"
                          data-testid="auction-bid-input"
                          min={minLegalBid}
                          max={maxLegalBid}
                          value={displayCustomBid}
                          onChange={(event) => {
                            setCustomBidDraft({ key: bidWindowKey, value: event.target.value });
                          }}
                          onBlur={() => {
                            setCustomBidDraft({
                              key: bidWindowKey,
                              value: String(clampedCustomBid),
                            });
                          }}
                        />
                        <button
                          type="button"
                          className="setup-toggle setup-toggle--compact"
                          aria-label="Increase bid"
                          disabled={clampedCustomBid >= maxLegalBid}
                          onClick={() =>
                            setCustomBidDraft({
                              key: bidWindowKey,
                              value: String(Math.min(maxLegalBid, clampedCustomBid + 1)),
                            })
                          }
                        >
                          +
                        </button>
                        <button
                          type="button"
                          className="setup-button setup-button--primary"
                          data-testid="auction-custom-bid-button"
                          disabled={!isCustomBidValid}
                          onClick={() => {
                            if (effectiveSubmitBid !== null && isCustomBidValid) {
                              handleBid(effectiveSubmitBid);
                            }
                          }}
                        >
                          {isCustomBidValid && effectiveSubmitBid !== null
                            ? `Submit ${effectiveSubmitBid} Fame`
                            : "Submit bid"}
                        </button>
                      </div>
                    )}
                  </div>
                )}
              </>
            )}
          </section>
        </div>

        <HeroChoices
          heroes={auction.availableHeroes}
          seats={heroSeatIds}
          mySeatIndex={-1}
          seatNote={(seat) => {
            const playerId = auction.selectionOrder[seat];
            return playerId ? formatSeatLabel(playerId) : null;
          }}
          shownHeroId={shownHeroId ?? undefined}
          disabled={!isPicking || !canAct}
          onPick={handlePickHero}
          onPointAt={setPointedHeroId}
          onFocusHero={setFocusedHeroId}
        />
      </main>
    </div>
  );
}
