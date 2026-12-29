import { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import {
  HERO_NAMES,
  hexKey,
  type HexCoord,
} from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { useRegisterOverlay } from "../../contexts/OverlayContext";
import {
  extractCooperativeAssaultActions,
  isCooperativeAssaultViewerReady,
  isCooperativeProposalResponder,
} from "../../rust/legalActionUtils";
import {
  SESSION_MODE_REPLAY,
  type ClientGameState,
  type ClientPlayer,
  type LegalAction,
} from "../../rust/types";
import { formatCityName } from "../../utils/formatCityName";
import "../TableQuestion/TableQuestion.css";
import "./CooperativeAssaultOverlay.css";

type CooperativeParticipantStatus = "initiator" | "accepted" | "pending";

interface CooperativeParticipantDisplay {
  readonly playerId: string;
  readonly heroName: string;
  readonly enemyCount: number;
  readonly isSelf: boolean;
  readonly status: CooperativeParticipantStatus;
}

interface CooperativeDistributionChoice {
  readonly key: string;
  readonly summary: string;
  readonly action: LegalAction;
}

interface CooperativeCityProposalGroup {
  readonly hexKey: string;
  readonly cityName: string;
  readonly garrisonCount: number;
  readonly invitedHeroes: readonly string[];
  readonly distributions: readonly CooperativeDistributionChoice[];
}

type CooperativeAssaultViewModel =
  | { readonly mode: "hidden" }
  | {
      readonly mode: "propose_available";
      readonly cityGroups: readonly CooperativeCityProposalGroup[];
    }
  | {
      readonly mode: "waiting_initiator";
      readonly cityName: string;
      readonly participants: readonly CooperativeParticipantDisplay[];
      readonly cancelAction?: LegalAction;
    }
  | {
      readonly mode: "respond";
      readonly cityName: string;
      readonly initiatorHeroName: string;
      readonly participants: readonly CooperativeParticipantDisplay[];
      readonly acceptAction?: LegalAction;
      readonly declineAction?: LegalAction;
    };

const HIDDEN_MODEL: CooperativeAssaultViewModel = { mode: "hidden" };

/** There is one city of each color, so the color(s) identify a city or Megapolis. */
function formatCityLabel(
  coord: HexCoord,
  cityColor: string | null | undefined,
  secondaryCityColor?: string | null | undefined,
): string {
  if (cityColor && secondaryCityColor) {
    const cap = (s: string) => `${s.charAt(0).toUpperCase()}${s.slice(1)}`;
    return `Megapolis (${cap(cityColor)} / ${cap(secondaryCityColor)})`;
  }
  return cityColor ? formatCityName(cityColor) : `City (${coord.q}, ${coord.r})`;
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

/**
 * Describe each participant's share of the garrison, or return null when the split names a
 * player who is not in the game. `mk-server` never sends that, but an imported replay can.
 */
function buildParticipants(
  players: readonly ClientPlayer[],
  split: readonly (readonly [playerIdx: number, enemyCount: number])[],
  initiatorId: string,
  acceptedPlayerIds: readonly string[],
  selfPlayerId: string,
): CooperativeParticipantDisplay[] | null {
  const participants: CooperativeParticipantDisplay[] = [];
  for (const [playerIdx, enemyCount] of split) {
    const player = players[playerIdx];
    if (!player) return null;
    participants.push({
      playerId: player.id,
      heroName: HERO_NAMES[player.hero],
      enemyCount,
      isSelf: player.id === selfPlayerId,
      status:
        player.id === initiatorId
          ? "initiator"
          : acceptedPlayerIds.includes(player.id)
            ? "accepted"
            : "pending",
    });
  }
  return participants;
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
  if (!player || !isCooperativeAssaultViewerReady(state, player.id)) {
    return HIDDEN_MODEL;
  }

  const coopActions = extractCooperativeAssaultActions(legalActions);
  const proposal = state.pendingCooperativeAssault;

  if (proposal) {
    const cityName = formatCityLabel(
      proposal.hexCoord,
      proposal.cityColor,
      proposal.secondaryCityColor,
    );
    const initiator = state.players[proposal.initiatorIdx];
    const participants = buildParticipants(
      state.players,
      proposal.distribution.map((entry) => [entry.playerIdx, entry.enemyCount]),
      proposal.initiatorId,
      proposal.acceptedPlayerIds,
      player.id,
    );
    if (!initiator || !participants) {
      return HIDDEN_MODEL;
    }

    if (isCooperativeProposalResponder(proposal, player.id, coopActions)) {
      return {
        mode: "respond",
        cityName,
        initiatorHeroName: HERO_NAMES[initiator.hero],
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
      cityName: string;
      garrisonCount: number;
      invitedHeroes: string[];
      distributions: CooperativeDistributionChoice[];
    }
  >();

  for (const opt of coopActions.proposeOptions) {
    const participants = buildParticipants(
      state.players,
      opt.distribution,
      player.id,
      [],
      player.id,
    );
    if (!participants) continue;

    const key = hexKey(opt.hexCoord);
    let group = groupMap.get(key);
    if (!group) {
      group = {
        cityName: formatCityLabel(
          opt.hexCoord,
          state.map.hexes[key]?.site?.cityColor,
          state.map.hexes[key]?.site?.partnerCityColor,
        ),
        garrisonCount: participants.reduce((sum, p) => sum + p.enemyCount, 0),
        invitedHeroes: participants.filter((p) => !p.isSelf).map((p) => p.heroName),
        distributions: [],
      };
      groupMap.set(key, group);
    }

    const summary = participants
      .map(
        (p) =>
          `${p.heroName}${p.isSelf ? " (You)" : ""}: ${formatEnemyCount(p.enemyCount)}`,
      )
      .join(", ");

    const distKey = `${opt.distribution.map(([idx, count]) => `${idx}:${count}`).join(",")}#${group.distributions.length}`;
    group.distributions.push({
      key: distKey,
      summary,
      action: opt.action,
    });
  }

  if (groupMap.size === 0) {
    return HIDDEN_MODEL;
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

interface CooperativeAssaultViewProps {
  readonly model: CooperativeAssaultViewModel;
  readonly epoch: number;
  /** Hold keyboard focus inside the open dialog. Off in replays, which are driven from outside it. */
  readonly containFocus: boolean;
  readonly onDispatch: (action: LegalAction, actionEpoch: number) => void;
  readonly isProposeModalOpen: boolean;
  readonly onProposeModalOpenChange: (isOpen: boolean) => void;
  readonly launcherHost?: HTMLElement | null;
}

function CooperativeAssaultView({
  model,
  epoch,
  containFocus,
  onDispatch,
  isProposeModalOpen: proposeModalRequestedOpen,
  onProposeModalOpenChange,
  launcherHost,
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
  // and restore focus on close. Re-checks on every snapshot so that dismissing the handoff screen
  // or finishing a reconnect, which can repeat the same epoch, moves focus back in.
  useEffect(() => {
    if (!containFocus) {
      return;
    }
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
  }, [activeModalKind, containFocus, epoch, model]);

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
      if (event.key !== "Tab" || !containFocus) {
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
  }, [activeModalKind, containFocus, updateProposeModalOpen]);

  if (model.mode === "hidden") {
    return null;
  }

  if (model.mode === "respond") {
    return (
      <div
        key="coop-respond"
        ref={dialogRef}
        className="table-question"
        data-testid="cooperative-assault-response-overlay"
        role="dialog"
        aria-modal="true"
        aria-labelledby="coop-response-title"
        tabIndex={-1}
      >
        <div className="coop-assault-panel">
          <div>
            <h2 id="coop-response-title" className="coop-assault-panel__title">
              Assault Invitation: {model.cityName}
            </h2>
            <p className="coop-assault-panel__subtitle">
              {model.initiatorHeroName} proposes a joint assault on {model.cityName}.
            </p>
          </div>

          <div className="coop-assault-panel__section">
            <span className="coop-assault-panel__section-title">
              How the enemies are split
            </span>
            <ParticipantStatusList participants={model.participants} />
          </div>

          <p className="coop-assault-panel__note">
            If all invitees accept, your Round Order token flips and you skip your next turn.
          </p>

          <div className="coop-assault-panel__actions">
            {model.declineAction && (
              <button
                type="button"
                className="coop-assault-panel__btn"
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
                Accept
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
        className="table-question"
        data-testid="cooperative-assault-pending-overlay"
        role="dialog"
        aria-modal="true"
        aria-labelledby="coop-pending-title"
        tabIndex={-1}
      >
        <div className="coop-assault-panel">
          <div>
            <h2 id="coop-pending-title" className="coop-assault-panel__title">
              Proposal Pending: {model.cityName}
            </h2>
            <p className="coop-assault-panel__subtitle">
              Waiting for invited allies to accept or decline your assault proposal.
            </p>
          </div>

          <div className="coop-assault-panel__section">
            <span className="coop-assault-panel__section-title">
              Who has answered
            </span>
            <ParticipantStatusList participants={model.participants} />
          </div>

          {model.cancelAction && (
            <div className="coop-assault-panel__actions">
              <button
                type="button"
                className="coop-assault-panel__btn"
                data-testid="coop-cancel-btn"
                onClick={() => {
                  if (model.cancelAction) {
                    onDispatch(model.cancelAction, epoch);
                  }
                }}
              >
                Call it off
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
    const launcher = (
      <button
        ref={launcherRef}
        type="button"
        className="turn-plate__btn"
        data-testid="coop-propose-open-btn"
        onClick={() => updateProposeModalOpen(true)}
        title="Propose a cooperative city assault with adjacent allies"
      >
        Assault a city with allies
      </button>
    );
    if (launcherHost === undefined) return launcher;
    return launcherHost && createPortal(launcher, launcherHost);
  }

  return (
    <div
      key="coop-propose"
      ref={dialogRef}
      className="table-question"
      data-testid="cooperative-assault-propose-overlay"
      role="dialog"
      aria-modal="true"
      aria-labelledby="coop-propose-title"
      tabIndex={-1}
      onClick={() => updateProposeModalOpen(false)}
    >
      <div
        className="coop-assault-panel"
        onClick={(e) => e.stopPropagation()}
      >
        <div>
          <h2 id="coop-propose-title" className="coop-assault-panel__title">
            Propose Assault: {activeCity.cityName}
          </h2>
          <p className="coop-assault-panel__subtitle">
            Choose how the garrison enemies will be split among participants.
          </p>
        </div>

        {model.cityGroups.length > 1 && (
          <div className="coop-assault-panel__section">
            <span className="coop-assault-panel__section-title">Which city</span>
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
            Who fights how many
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
            className="coop-assault-panel__btn"
            data-testid="coop-propose-close-btn"
            onClick={() => updateProposeModalOpen(false)}
          >
            Not yet
          </button>
          <button
            type="button"
            className="coop-assault-panel__btn coop-assault-panel__btn--primary"
            data-testid="coop-propose-submit-btn"
            onClick={() => onDispatch(activeDistribution.action, epoch)}
          >
            Send proposal
          </button>
        </div>
      </div>
    </div>
  );
}

interface CooperativeAssaultOverlayProps {
  /**
   * Where the button that opens a proposal goes: a slot on the turn plate, null
   * until the plate is laid out. Left out, the button stays where this is rendered.
   */
  readonly launcherHost?: HTMLElement | null;
}

export const CooperativeAssaultOverlay = memo(function CooperativeAssaultOverlay({
  launcherHost,
}: CooperativeAssaultOverlayProps = {}) {
  const { state, legalActions, sendAction, epoch, sessionMode } = useGame();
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
      containFocus={sessionMode !== SESSION_MODE_REPLAY}
      onDispatch={handleDispatch}
      isProposeModalOpen={isProposeModalOpen}
      onProposeModalOpenChange={handleProposeModalOpenChange}
      launcherHost={launcherHost}
    />
  );
});
