import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  HERO_NAMES,
  hexKey,
  type BasicManaColor,
  type ClientGameState,
  type ClientPlayer,
  type HexCoord,
} from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { useRegisterOverlay } from "../../contexts/OverlayContext";
import {
  extractCooperativeAssaultActions,
  isCooperativeAssaultResponder,
} from "../../rust/legalActionUtils";
import type { LegalAction } from "../../rust/types";
import "./CooperativeAssaultOverlay.css";

export type CooperativeParticipantStatus = "initiator" | "accepted" | "pending";

export interface CooperativeParticipantDisplay {
  readonly playerId: string;
  readonly playerIdx: number;
  readonly heroName: string;
  readonly enemyCount: number;
  readonly isInitiator: boolean;
  readonly isSelf: boolean;
  readonly status: CooperativeParticipantStatus;
}

export interface CooperativeDistributionChoice {
  readonly key: string;
  readonly summary: string;
  readonly participants: readonly CooperativeParticipantDisplay[];
  readonly action: LegalAction;
}

export interface CooperativeCityProposalGroup {
  readonly hexKey: string;
  readonly hexCoord: HexCoord;
  readonly cityName: string;
  readonly garrisonCount: number;
  readonly invitedHeroes: readonly string[];
  readonly distributions: readonly CooperativeDistributionChoice[];
}

export type CooperativeAssaultViewModel =
  | { readonly mode: "hidden" }
  | {
      readonly mode: "propose_available";
      readonly cityGroups: readonly CooperativeCityProposalGroup[];
    }
  | {
      readonly mode: "waiting_initiator";
      readonly cityName: string;
      readonly hexCoord: HexCoord;
      readonly participants: readonly CooperativeParticipantDisplay[];
      readonly cancelAction?: LegalAction;
    }
  | {
      readonly mode: "respond";
      readonly cityName: string;
      readonly hexCoord: HexCoord;
      readonly initiatorHeroName: string;
      readonly participants: readonly CooperativeParticipantDisplay[];
      readonly acceptAction?: LegalAction;
      readonly declineAction?: LegalAction;
    };

const HIDDEN_MODEL: CooperativeAssaultViewModel = { mode: "hidden" };

function resolvePlayerInfo(
  players: readonly ClientPlayer[],
  idxOrId: number | string,
): { playerId: string; heroName: string } {
  const player =
    typeof idxOrId === "number"
      ? players[idxOrId]
      : players.find((p) => p.id === idxOrId);
  if (!player) {
    return {
      playerId: typeof idxOrId === "string" ? idxOrId : `player_${idxOrId}`,
      heroName: typeof idxOrId === "string" ? idxOrId : `Player ${idxOrId + 1}`,
    };
  }
  return {
    playerId: player.id,
    heroName: HERO_NAMES[player.hero] ?? player.hero,
  };
}

function formatCityName(
  coord: HexCoord,
  cityColor?: BasicManaColor | string,
): string {
  const prefix = cityColor
    ? `${cityColor.charAt(0).toUpperCase() + cityColor.slice(1)} City`
    : "City";
  return `${prefix} (${coord.q}, ${coord.r})`;
}

function formatEnemyCount(count: number): string {
  return count === 1 ? "1 enemy" : `${count} enemies`;
}

function formatParticipantStatus(status: CooperativeParticipantStatus): string {
  switch (status) {
    case "initiator":
      return "Initiator";
    case "accepted":
      return "Accepted";
    case "pending":
      return "Awaiting response";
  }
}

function buildPendingParticipants(
  state: ClientGameState,
  selfPlayerId: string,
): CooperativeParticipantDisplay[] {
  const proposal = state.pendingCooperativeAssault;
  if (!proposal) return [];

  return proposal.distribution.map((entry) => {
    const info = resolvePlayerInfo(state.players, entry.playerId);
    const isInitiator = entry.playerId === proposal.initiatorId;
    const status: CooperativeParticipantStatus = isInitiator
      ? "initiator"
      : proposal.acceptedPlayerIds.includes(entry.playerId)
        ? "accepted"
        : "pending";
    return {
      playerId: info.playerId,
      playerIdx: entry.playerIdx,
      heroName: info.heroName,
      enemyCount: entry.enemyCount,
      isInitiator,
      isSelf: info.playerId === selfPlayerId,
      status,
    };
  });
}

/**
 * Derive the cooperative assault UI model strictly from the authoritative
 * `ClientGameState`, displayed `player`, and exact server `legalActions`.
 */
export function buildCooperativeAssaultModel(
  state: ClientGameState | null,
  player: ClientPlayer | null,
  legalActions: readonly LegalAction[],
): CooperativeAssaultViewModel {
  if (!state || !player || state.combat != null) {
    return HIDDEN_MODEL;
  }
  if (state.viewerPlayerId && state.viewerPlayerId !== player.id) {
    return HIDDEN_MODEL;
  }

  const coopActions = extractCooperativeAssaultActions(legalActions);
  const proposal = state.pendingCooperativeAssault;

  if (proposal) {
    const cityColor =
      proposal.cityColor ??
      state.map.hexes[hexKey(proposal.hexCoord)]?.site?.cityColor;
    const cityName = formatCityName(proposal.hexCoord, cityColor);
    const participants = buildPendingParticipants(state, player.id);

    if (isCooperativeAssaultResponder(state, player.id, legalActions)) {
      const initiatorInfo = resolvePlayerInfo(state.players, proposal.initiatorId);
      return {
        mode: "respond",
        cityName,
        hexCoord: proposal.hexCoord,
        initiatorHeroName: initiatorInfo.heroName,
        participants,
        acceptAction: coopActions.acceptAction,
        declineAction: coopActions.declineAction,
      };
    }

    if (
      proposal.initiatorId === player.id &&
      state.currentPlayerId === player.id
    ) {
      return {
        mode: "waiting_initiator",
        cityName,
        hexCoord: proposal.hexCoord,
        participants,
        cancelAction: coopActions.cancelAction,
      };
    }

    return HIDDEN_MODEL;
  }

  if (
    state.currentPlayerId !== player.id ||
    player.pending != null ||
    coopActions.proposeOptions.length === 0
  ) {
    return HIDDEN_MODEL;
  }

  const groupMap = new Map<
    string,
    {
      hexCoord: HexCoord;
      cityName: string;
      garrisonCount: number;
      invitedHeroes: string[];
      distributions: CooperativeDistributionChoice[];
    }
  >();

  for (const opt of coopActions.proposeOptions) {
    const key = hexKey(opt.hexCoord);
    let group = groupMap.get(key);
    if (!group) {
      const siteColor = state.map.hexes[key]?.site?.cityColor;
      const garrisonCount = opt.distribution.reduce(
        (sum, [, count]) => sum + count,
        0,
      );
      const invitedHeroes = opt.invitedPlayerIdxs.map(
        (idx) => resolvePlayerInfo(state.players, idx).heroName,
      );
      group = {
        hexCoord: opt.hexCoord,
        cityName: formatCityName(opt.hexCoord, siteColor),
        garrisonCount,
        invitedHeroes,
        distributions: [],
      };
      groupMap.set(key, group);
    }

    const participants: CooperativeParticipantDisplay[] = opt.distribution.map(
      ([playerIdx, enemyCount]) => {
        const info = resolvePlayerInfo(state.players, playerIdx);
        const isInitiator = info.playerId === player.id;
        return {
          playerId: info.playerId,
          playerIdx,
          heroName: info.heroName,
          enemyCount,
          isInitiator,
          isSelf: isInitiator,
          status: isInitiator ? "initiator" : "pending",
        };
      },
    );

    const summary = participants
      .map(
        (p) =>
          `${p.heroName}${p.isSelf ? " (You)" : ""}: ${formatEnemyCount(p.enemyCount)}`,
      )
      .join(" · ");

    const distKey = `${opt.distribution.map(([idx, count]) => `${idx}:${count}`).join(",")}#${group.distributions.length}`;
    group.distributions.push({
      key: distKey,
      summary,
      participants,
      action: opt.action,
    });
  }

  const cityGroups: CooperativeCityProposalGroup[] = Array.from(
    groupMap.entries(),
  ).map(([key, group]) => ({
    hexKey: key,
    ...group,
  }));

  return {
    mode: "propose_available",
    cityGroups,
  };
}

function ParticipantStatusList({
  participants,
}: {
  readonly participants: readonly CooperativeParticipantDisplay[];
}) {
  return (
    <div className="coop-assault-panel__participants">
      {participants.map((participant) => (
        <div
          key={participant.playerId}
          className="coop-assault-panel__participant"
          data-testid={`coop-participant-${participant.playerId}`}
        >
          <span className="coop-assault-panel__participant-name">
            {participant.heroName}
            {participant.isSelf ? " (You)" : ""}
          </span>
          <span className="coop-assault-panel__participant-detail">
            <span>{formatEnemyCount(participant.enemyCount)}</span>
            <span
              className={[
                "coop-assault-panel__badge",
                participant.status === "accepted" &&
                  "coop-assault-panel__badge--accepted",
              ]
                .filter(Boolean)
                .join(" ")}
            >
              {formatParticipantStatus(participant.status)}
            </span>
          </span>
        </div>
      ))}
    </div>
  );
}

const FOCUSABLE_ELEMENT_SELECTOR =
  'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

function getFocusableElements(container: HTMLElement): HTMLElement[] {
  const nodes = container.querySelectorAll<HTMLElement>(FOCUSABLE_ELEMENT_SELECTOR);
  return Array.from(nodes).filter(
    (el) => !el.hasAttribute("disabled") && el.tabIndex !== -1,
  );
}

function isTopmostDialog(dialog: HTMLElement): boolean {
  if (document.querySelector(".online-reconnect-overlay") !== null) {
    return false;
  }
  const modals = document.querySelectorAll('[aria-modal="true"]');
  return modals.length > 0 && modals[modals.length - 1] === dialog;
}

export interface CooperativeAssaultViewProps {
  readonly model: CooperativeAssaultViewModel;
  readonly epoch: number;
  readonly onDispatch: (action: LegalAction, actionEpoch: number) => void;
  readonly isProposeModalOpen: boolean;
  readonly onProposeModalOpenChange: (isOpen: boolean) => void;
}

export function CooperativeAssaultView({
  model,
  epoch,
  onDispatch,
  isProposeModalOpen: proposeModalRequestedOpen,
  onProposeModalOpenChange,
}: CooperativeAssaultViewProps) {
  const [selectedCityKey, setSelectedCityKey] = useState<string | null>(null);
  const [selectedDistKey, setSelectedDistKey] = useState<string | null>(null);
  const dialogRef = useRef<HTMLDivElement | null>(null);
  const launcherRef = useRef<HTMLButtonElement | null>(null);
  const wasAnyModalOpenRef = useRef(false);
  const previousFocusedElementRef = useRef<HTMLElement | null>(null);

  const isProposeModalOpen =
    model.mode === "propose_available" && proposeModalRequestedOpen;

  const activeModalKind =
    model.mode === "respond" || model.mode === "waiting_initiator"
      ? model.mode
      : isProposeModalOpen
        ? "propose"
        : null;

  const updateProposeModalOpen = useCallback(
    (next: boolean) => {
      setSelectedCityKey(null);
      setSelectedDistKey(null);
      onProposeModalOpenChange(next);
    },
    [onProposeModalOpenChange],
  );

  // Move focus into the active dialog on open (unless covered by handoff/reconnect modal),
  // and restore focus on close. Re-checks on epoch so dismissal of HotseatPassScreen into
  // another player's dialog moves focus in cleanly.
  useEffect(() => {
    const dialog = dialogRef.current;
    if (activeModalKind !== null && dialog) {
      if (!isTopmostDialog(dialog)) {
        return;
      }
      if (
        previousFocusedElementRef.current === null &&
        document.activeElement instanceof HTMLElement &&
        !dialog.contains(document.activeElement)
      ) {
        previousFocusedElementRef.current = document.activeElement;
      }

      if (
        !(document.activeElement instanceof HTMLElement) ||
        !dialog.contains(document.activeElement)
      ) {
        const focusables = getFocusableElements(dialog);
        (focusables[0] ?? dialog).focus();
      }
    } else if (wasAnyModalOpenRef.current) {
      if (model.mode === "propose_available" && launcherRef.current) {
        launcherRef.current.focus();
      } else if (previousFocusedElementRef.current?.isConnected) {
        previousFocusedElementRef.current.focus();
      }
      previousFocusedElementRef.current = null;
    } else {
      previousFocusedElementRef.current = null;
    }

    wasAnyModalOpenRef.current = activeModalKind !== null;
  }, [activeModalKind, epoch, model.mode]);

  // Trap Tab navigation while this dialog is topmost; suspend during HotseatPassScreen handoff
  useEffect(() => {
    if (activeModalKind === null) {
      return;
    }
    const handleKeyDown = (event: KeyboardEvent) => {
      const dialog = dialogRef.current;
      if (!dialog || !isTopmostDialog(dialog)) {
        return;
      }
      if (event.key === "Escape" && activeModalKind === "propose") {
        event.preventDefault();
        updateProposeModalOpen(false);
        return;
      }
      if (event.key !== "Tab") {
        return;
      }
      const focusables = getFocusableElements(dialog);
      if (focusables.length === 0) {
        event.preventDefault();
        dialog.focus();
        return;
      }
      const first = focusables[0];
      const last = focusables[focusables.length - 1];
      if (!first || !last) {
        return;
      }
      const active = document.activeElement;
      if (!(active instanceof HTMLElement) || !dialog.contains(active) || active === dialog) {
        event.preventDefault();
        (event.shiftKey ? last : first).focus();
        return;
      }
      if (event.shiftKey && active === first) {
        event.preventDefault();
        last.focus();
      } else if (!event.shiftKey && active === last) {
        event.preventDefault();
        first.focus();
      }
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [activeModalKind, updateProposeModalOpen]);

  if (model.mode === "hidden") {
    return null;
  }

  if (model.mode === "respond") {
    return (
      <div
        key="coop-respond"
        ref={dialogRef}
        className="overlay"
        data-testid="cooperative-assault-response-overlay"
        role="dialog"
        aria-modal="true"
        aria-labelledby="coop-response-title"
        tabIndex={-1}
      >
        <div className="overlay__content coop-assault-panel">
          <div className="coop-assault-panel__header">
            <span className="coop-assault-panel__eyebrow">
              Cooperative City Assault
            </span>
            <h2 id="coop-response-title" className="coop-assault-panel__title">
              Assault Invitation: {model.cityName}
            </h2>
            <p className="coop-assault-panel__subtitle">
              {model.initiatorHeroName} proposes a joint assault on {model.cityName}.
            </p>
          </div>

          <div className="coop-assault-panel__section">
            <span className="coop-assault-panel__section-title">
              Proposed Enemy Split
            </span>
            <ParticipantStatusList participants={model.participants} />
          </div>

          <p className="coop-assault-panel__note">
            Accepting flips your Round Order token and skips your next turn.
          </p>

          <div className="coop-assault-panel__actions">
            {model.declineAction && (
              <button
                type="button"
                className="coop-assault-panel__btn coop-assault-panel__btn--secondary"
                data-testid="coop-decline-btn"
                onClick={() => {
                  if (model.declineAction) {
                    onDispatch(model.declineAction, epoch);
                  }
                }}
              >
                Decline
              </button>
            )}
            {model.acceptAction && (
              <button
                type="button"
                className="coop-assault-panel__btn coop-assault-panel__btn--primary"
                data-testid="coop-accept-btn"
                onClick={() => {
                  if (model.acceptAction) {
                    onDispatch(model.acceptAction, epoch);
                  }
                }}
              >
                Accept Assault
              </button>
            )}
          </div>
        </div>
      </div>
    );
  }

  if (model.mode === "waiting_initiator") {
    return (
      <div
        key="coop-waiting"
        ref={dialogRef}
        className="overlay"
        data-testid="cooperative-assault-pending-overlay"
        role="dialog"
        aria-modal="true"
        aria-labelledby="coop-pending-title"
        tabIndex={-1}
      >
        <div className="overlay__content coop-assault-panel">
          <div className="coop-assault-panel__header">
            <span className="coop-assault-panel__eyebrow">
              Cooperative City Assault
            </span>
            <h2 id="coop-pending-title" className="coop-assault-panel__title">
              Proposal Pending: {model.cityName}
            </h2>
            <p className="coop-assault-panel__subtitle">
              Waiting for invited allies to accept or decline your assault proposal.
            </p>
          </div>

          <div className="coop-assault-panel__section">
            <span className="coop-assault-panel__section-title">
              Participant Status
            </span>
            <ParticipantStatusList participants={model.participants} />
          </div>

          {model.cancelAction && (
            <div className="coop-assault-panel__actions">
              <button
                type="button"
                className="coop-assault-panel__btn coop-assault-panel__btn--danger"
                data-testid="coop-cancel-btn"
                onClick={() => {
                  if (model.cancelAction) {
                    onDispatch(model.cancelAction, epoch);
                  }
                }}
              >
                Cancel Proposal
              </button>
            </div>
          )}
        </div>
      </div>
    );
  }

  // model.mode === "propose_available"
  const activeCity =
    model.cityGroups.find((g) => g.hexKey === selectedCityKey) ??
    model.cityGroups[0];
  if (!activeCity) {
    return null;
  }

  const activeDistribution =
    activeCity.distributions.find((d) => d.key === selectedDistKey) ??
    activeCity.distributions[0];
  if (!activeDistribution) {
    return null;
  }

  if (!isProposeModalOpen) {
    return (
      <button
        ref={launcherRef}
        type="button"
        className="coop-assault-launcher"
        data-testid="coop-propose-open-btn"
        onClick={() => updateProposeModalOpen(true)}
        title="Propose a cooperative city assault with adjacent allies"
      >
        Co-op Assault
      </button>
    );
  }

  return (
    <div
      key="coop-propose"
      ref={dialogRef}
      className="overlay"
      data-testid="cooperative-assault-propose-overlay"
      role="dialog"
      aria-modal="true"
      aria-labelledby="coop-propose-title"
      tabIndex={-1}
      onClick={() => updateProposeModalOpen(false)}
    >
      <div
        className="overlay__content coop-assault-panel"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="coop-assault-panel__header">
          <span className="coop-assault-panel__eyebrow">
            Cooperative City Assault
          </span>
          <h2 id="coop-propose-title" className="coop-assault-panel__title">
            Propose Assault: {activeCity.cityName}
          </h2>
          <p className="coop-assault-panel__subtitle">
            Choose how the garrison enemies will be split among participants.
          </p>
        </div>

        {model.cityGroups.length > 1 && (
          <div className="coop-assault-panel__section">
            <span className="coop-assault-panel__section-title">Target City</span>
            <div className="coop-assault-panel__city-tabs">
              {model.cityGroups.map((group) => (
                <button
                  key={group.hexKey}
                  type="button"
                  className="coop-assault-panel__city-tab"
                  data-testid={`coop-city-option-${group.hexKey}`}
                  aria-pressed={group.hexKey === activeCity.hexKey}
                  onClick={() => {
                    setSelectedCityKey(group.hexKey);
                    setSelectedDistKey(group.distributions[0]?.key ?? null);
                  }}
                >
                  {group.cityName}
                </button>
              ))}
            </div>
          </div>
        )}

        <div className="coop-assault-panel__meta">
          <span>
            <span className="coop-assault-panel__meta-label">Garrison:</span>
            {formatEnemyCount(activeCity.garrisonCount)}
          </span>
          <span>
            <span className="coop-assault-panel__meta-label">Invited:</span>
            {activeCity.invitedHeroes.join(", ")}
          </span>
        </div>

        <div className="coop-assault-panel__section">
          <span className="coop-assault-panel__section-title">
            Enemy Distribution
          </span>
          <div className="coop-assault-panel__distributions">
            {activeCity.distributions.map((dist, idx) => {
              const isSelected = dist.key === activeDistribution.key;
              return (
                <button
                  key={dist.key}
                  type="button"
                  className="coop-assault-panel__dist-option"
                  data-testid={`coop-distribution-option-${idx}`}
                  aria-pressed={isSelected}
                  onClick={() => setSelectedDistKey(dist.key)}
                >
                  <span>{dist.summary}</span>
                </button>
              );
            })}
          </div>
        </div>

        <div className="coop-assault-panel__actions">
          <button
            type="button"
            className="coop-assault-panel__btn coop-assault-panel__btn--secondary"
            data-testid="coop-propose-close-btn"
            onClick={() => updateProposeModalOpen(false)}
          >
            Close
          </button>
          <button
            type="button"
            className="coop-assault-panel__btn coop-assault-panel__btn--primary"
            data-testid="coop-propose-submit-btn"
            onClick={() => onDispatch(activeDistribution.action, epoch)}
          >
            Send Proposal
          </button>
        </div>
      </div>
    </div>
  );
}

export function CooperativeAssaultOverlay() {
  const { state, legalActions, sendAction, epoch } = useGame();
  const player = useMyPlayer();
  const [openAtEpoch, setOpenAtEpoch] = useState<number | null>(null);

  const model = useMemo(
    () => buildCooperativeAssaultModel(state, player, legalActions),
    [state, player, legalActions],
  );

  const isProposeModalOpen =
    model.mode === "propose_available" && openAtEpoch === epoch;

  const isOverlayBlocking =
    model.mode === "respond" ||
    model.mode === "waiting_initiator" ||
    isProposeModalOpen;

  useRegisterOverlay(isOverlayBlocking);

  const handleDispatch = useCallback(
    (action: LegalAction, actionEpoch: number) => {
      sendAction(action, actionEpoch);
    },
    [sendAction],
  );

  const handleProposeModalOpenChange = useCallback(
    (isOpen: boolean) => {
      setOpenAtEpoch(isOpen ? epoch : null);
    },
    [epoch],
  );

  return (
    <CooperativeAssaultView
      model={model}
      epoch={epoch}
      onDispatch={handleDispatch}
      isProposeModalOpen={isProposeModalOpen}
      onProposeModalOpenChange={handleProposeModalOpenChange}
    />
  );
}
