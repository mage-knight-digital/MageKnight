import { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { HERO_NAMES } from "@mage-knight/shared";
import { useRegisterOverlay } from "../../contexts/OverlayContext";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import {
  extractVolkareCoopActions,
  isCooperativeAssaultViewerReady,
} from "../../rust/legalActionUtils";
import {
  SESSION_MODE_REPLAY,
  VOLKARE_COOP_MODE_ASSAULT,
  VOLKARE_COOP_PHASE_AWAITING_RESPONSES,
  VOLKARE_COOP_PHASE_PROPOSING,
  type ClientGameState,
  type ClientPlayer,
  type LegalAction,
  type VolkareCoopDistributionEntry,
  type VolkareCoopMode,
} from "../../rust/types";
import { formatAction } from "../../utils/formatAction";
import { ChoicePlates, type ChoicePlate } from "../ChoicePlates";
import { TableQuestion } from "../TableQuestion";
import "../TableQuestion/TableQuestion.css";
import "./CooperativeAssaultOverlay.css";

interface VolkareCoopDistributionChoice {
  readonly key: string;
  readonly summary: string;
  readonly action: LegalAction;
}

interface VolkareCoopInviteeGroup {
  readonly groupKey: string;
  readonly invitedHeroes: readonly string[];
  readonly eliteTotal: number;
  readonly commonTotal: number;
  readonly distributions: readonly VolkareCoopDistributionChoice[];
}

interface VolkareCoopDefenseOption {
  readonly id: string;
  readonly text: string;
  readonly detail: string;
  readonly action: LegalAction;
}

export type VolkareCoopViewModel =
  | { readonly mode: "hidden" }
  | {
      readonly mode: "propose_assault";
      readonly inviteeGroups: readonly VolkareCoopInviteeGroup[];
    }
  | {
      readonly mode: "propose_defense";
      readonly options: readonly VolkareCoopDefenseOption[];
      readonly declineAction?: LegalAction;
    }
  | {
      readonly mode: "awaiting_responses";
      readonly coopMode: VolkareCoopMode;
      readonly summary: string;
      readonly cancelAction?: LegalAction;
      readonly acceptAction?: LegalAction;
      readonly declineAction?: LegalAction;
    };

const HIDDEN_MODEL: VolkareCoopViewModel = { mode: "hidden" };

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

function formatPlayerLabel(
  players: readonly ClientPlayer[],
  playerIdx: number,
  selfPlayerId?: string,
): string {
  const player = players[playerIdx];
  if (!player) return `Player ${playerIdx + 1}`;
  const heroName = HERO_NAMES[player.hero];
  return selfPlayerId && player.id === selfPlayerId ? `${heroName} (You)` : heroName;
}

function formatDistributionSummary(
  players: readonly ClientPlayer[],
  distribution: readonly VolkareCoopDistributionEntry[],
  selfPlayerId?: string,
): string {
  return distribution
    .map(
      (entry) =>
        `${formatPlayerLabel(players, entry.playerIdx, selfPlayerId)}: ${entry.eliteCount}E / ${entry.commonCount}C`,
    )
    .join(" · ");
}

/**
 * Derive the Volkare cooperative assault & defense UI model strictly from the
 * authoritative `ClientGameState`, displayed `player`, and exact server `legalActions`.
 */
export function buildVolkareCoopModel(
  state: ClientGameState | null,
  player: ClientPlayer | null,
  legalActions: readonly LegalAction[],
): VolkareCoopViewModel {
  if (!player || !isCooperativeAssaultViewerReady(state, player.id)) {
    return HIDDEN_MODEL;
  }

  const volkareActions = extractVolkareCoopActions(legalActions);
  const coop = state.pendingVolkareCoop;

  if (coop) {
    if (coop.phase === VOLKARE_COOP_PHASE_PROPOSING && coop.proposerId === player.id) {
      const options: VolkareCoopDefenseOption[] = volkareActions.proposeOptions.map(
        (opt, index) => ({
          id: `propose-${index}`,
          text: formatDistributionSummary(state.players, opt.distribution),
          detail:
            opt.invitedPlayerIdxs.length === 0
              ? "Fight all troops yourself without waiting for responses."
              : "Propose this Elite/Common split to the assigned defenders.",
          action: opt.action,
        }),
      );
      if (options.length === 0 && !volkareActions.declineDefenseAction) {
        return HIDDEN_MODEL;
      }
      return {
        mode: "propose_defense",
        options,
        declineAction: volkareActions.declineDefenseAction,
      };
    }

    if (coop.phase === VOLKARE_COOP_PHASE_AWAITING_RESPONSES) {
      if (
        !volkareActions.cancelAction &&
        !volkareActions.acceptAction &&
        !volkareActions.declineAction
      ) {
        return HIDDEN_MODEL;
      }
      return {
        mode: "awaiting_responses",
        coopMode: coop.mode,
        summary: formatDistributionSummary(state.players, coop.distribution),
        cancelAction: volkareActions.cancelAction,
        acceptAction: volkareActions.acceptAction,
        declineAction: volkareActions.declineAction,
      };
    }

    return HIDDEN_MODEL;
  }

  if (
    state.currentPlayerId !== player.id ||
    player.pending != null ||
    volkareActions.proposeOptions.length === 0
  ) {
    return HIDDEN_MODEL;
  }

  const groupMap = new Map<
    string,
    {
      invitedHeroes: string[];
      eliteTotal: number;
      commonTotal: number;
      distributions: VolkareCoopDistributionChoice[];
    }
  >();

  for (const opt of volkareActions.proposeOptions) {
    if (opt.invitedPlayerIdxs.length === 0) continue;
    const sortedInvitees = [...opt.invitedPlayerIdxs].sort((a, b) => a - b);
    const hasInvalidPlayer =
      sortedInvitees.some((idx) => state.players[idx] == null) ||
      opt.distribution.some((entry) => state.players[entry.playerIdx] == null);
    if (hasInvalidPlayer) continue;

    const groupKey = sortedInvitees.join(",");
    let group = groupMap.get(groupKey);
    if (!group) {
      group = {
        invitedHeroes: sortedInvitees.map((idx) => formatPlayerLabel(state.players, idx)),
        eliteTotal: opt.distribution.reduce((sum, entry) => sum + entry.eliteCount, 0),
        commonTotal: opt.distribution.reduce((sum, entry) => sum + entry.commonCount, 0),
        distributions: [],
      };
      groupMap.set(groupKey, group);
    }

    const summary = formatDistributionSummary(state.players, opt.distribution, player.id);
    const distKey = `${opt.distribution.map((e) => `${e.playerIdx}:${e.eliteCount}e${e.commonCount}c`).join(",")}#${group.distributions.length}`;
    group.distributions.push({
      key: distKey,
      summary,
      action: opt.action,
    });
  }

  if (groupMap.size === 0) {
    return HIDDEN_MODEL;
  }

  const inviteeGroups: VolkareCoopInviteeGroup[] = Array.from(groupMap.entries()).map(
    ([groupKey, group]) => ({
      groupKey,
      ...group,
    }),
  );

  return {
    mode: "propose_assault",
    inviteeGroups,
  };
}

interface VolkareCoopOverlayProps {
  /**
   * Where the button that opens an assault proposal goes: a slot on the turn plate, null
   * until the plate is laid out. Left out, the button stays where this is rendered.
   */
  readonly launcherHost?: HTMLElement | null;
}

/**
 * Modal overlay and turn-plate launcher for Volkare Cooperative Assault & Defense
 * proposals, responses, and coordinator cancellation/decline (#491).
 *
 * Attention-to-Combat choices (`ResolveVolkareAttack`) reuse `VolkareAttackOverlay`.
 */
export const VolkareCoopOverlay = memo(function VolkareCoopOverlay({
  launcherHost,
}: VolkareCoopOverlayProps = {}) {
  const { state, legalActions, sendAction, epoch, sessionMode } = useGame();
  const myPlayer = useMyPlayer();
  const [openAtEpoch, setOpenAtEpoch] = useState<number | null>(null);
  const [selectedGroupKey, setSelectedGroupKey] = useState<string | null>(null);
  const [selectedDistKey, setSelectedDistKey] = useState<string | null>(null);
  const dialogRef = useRef<HTMLDivElement | null>(null);
  const launcherRef = useRef<HTMLButtonElement | null>(null);
  const wasAssaultModalOpenRef = useRef(false);
  const previousFocusedElementRef = useRef<HTMLElement | null>(null);

  const model = useMemo(
    () => buildVolkareCoopModel(state, myPlayer, legalActions),
    [state, myPlayer, legalActions],
  );

  const isProposeModalOpen =
    model.mode === "propose_assault" && openAtEpoch === epoch;
  const containFocus = sessionMode !== SESSION_MODE_REPLAY;

  useRegisterOverlay(isProposeModalOpen);

  const updateProposeModalOpen = useCallback(
    (next: boolean) => {
      setSelectedGroupKey(null);
      setSelectedDistKey(null);
      setOpenAtEpoch(next ? epoch : null);
    },
    [epoch],
  );

  useEffect(() => {
    if (!containFocus) {
      return;
    }
    const dialog = dialogRef.current;
    if (isProposeModalOpen && dialog) {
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
    } else if (wasAssaultModalOpenRef.current) {
      if (model.mode === "propose_assault" && launcherRef.current) {
        launcherRef.current.focus();
      } else if (previousFocusedElementRef.current?.isConnected) {
        previousFocusedElementRef.current.focus();
      }
      previousFocusedElementRef.current = null;
    } else {
      previousFocusedElementRef.current = null;
    }

    wasAssaultModalOpenRef.current = isProposeModalOpen;
  }, [containFocus, epoch, isProposeModalOpen, model]);

  useEffect(() => {
    if (!isProposeModalOpen) {
      return;
    }
    const handleKeyDown = (event: KeyboardEvent) => {
      const dialog = dialogRef.current;
      if (!dialog || !isTopmostDialog(dialog)) {
        return;
      }
      if (event.key === "Escape") {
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
  }, [containFocus, isProposeModalOpen, updateProposeModalOpen]);

  if (model.mode === "hidden") {
    return null;
  }

  if (model.mode === "propose_defense") {
    const plates: (ChoicePlate & { readonly action: LegalAction })[] = model.options.map(
      (opt, idx) => ({
        id: opt.id,
        text: opt.text,
        detail: opt.detail,
        testId: `volkare-coop-defense-propose-${idx}`,
        action: opt.action,
      }),
    );
    if (model.declineAction) {
      plates.push({
        id: "decline",
        text: formatAction(model.declineAction),
        detail: "Fail cooperative defense and report to the scenario.",
        testId: "volkare-coop-defense-decline-btn",
        action: model.declineAction,
      });
    }
    return (
      <TableQuestion testId="volkare-coop-defense-overlay">
        <ChoicePlates
          question="Volkare attacks! Choose how to divide his Elite and Common troops."
          plates={plates}
          onSelect={(id) => {
            const match = plates.find((plate) => plate.id === id);
            if (match) sendAction(match.action, epoch);
          }}
        />
      </TableQuestion>
    );
  }

  if (model.mode === "awaiting_responses") {
    const isAssault = model.coopMode === VOLKARE_COOP_MODE_ASSAULT;
    const plates: (ChoicePlate & { readonly action: LegalAction })[] = [];
    if (model.cancelAction) {
      plates.push({
        id: "cancel",
        text: formatAction(model.cancelAction),
        detail: "Withdraw your cooperative assault proposal.",
        testId: "volkare-coop-cancel-btn",
        action: model.cancelAction,
      });
    }
    if (model.acceptAction) {
      plates.push({
        id: "accept",
        text: formatAction(model.acceptAction),
        detail: isAssault
          ? "Flip your Round Order token and join the assault on Volkare."
          : "Accept this troop split for cooperative defense.",
        testId: "volkare-coop-accept-btn",
        action: model.acceptAction,
      });
    }
    if (model.declineAction) {
      plates.push({
        id: "decline",
        text: formatAction(model.declineAction),
        detail: isAssault
          ? "Cancel the cooperative assault proposal."
          : "Return to the coordinator to propose another split.",
        testId: "volkare-coop-decline-btn",
        action: model.declineAction,
      });
    }
    const title = isAssault
      ? `Volkare Cooperative Assault (${model.summary})`
      : `Volkare Cooperative Defense (${model.summary})`;
    return (
      <TableQuestion testId="volkare-coop-response-overlay">
        <ChoicePlates
          question={title}
          plates={plates}
          onSelect={(id) => {
            const match = plates.find((plate) => plate.id === id);
            if (match) sendAction(match.action, epoch);
          }}
        />
      </TableQuestion>
    );
  }

  // model.mode === "propose_assault"
  const activeGroup =
    model.inviteeGroups.find((g) => g.groupKey === selectedGroupKey) ??
    model.inviteeGroups[0];
  if (!activeGroup) {
    return null;
  }

  const activeDistribution =
    activeGroup.distributions.find((d) => d.key === selectedDistKey) ??
    activeGroup.distributions[0];
  if (!activeDistribution) {
    return null;
  }

  if (!isProposeModalOpen) {
    const launcher = (
      <button
        ref={launcherRef}
        type="button"
        className="turn-plate__btn"
        data-testid="volkare-coop-propose-open-btn"
        onClick={() => updateProposeModalOpen(true)}
        title="Propose a cooperative assault on Volkare with adjacent allies"
      >
        Assault Volkare with allies
      </button>
    );
    if (launcherHost === undefined) return launcher;
    return launcherHost && createPortal(launcher, launcherHost);
  }

  return (
    <div
      key="volkare-coop-propose"
      ref={dialogRef}
      className="table-question"
      data-testid="volkare-coop-propose-overlay"
      role="dialog"
      aria-modal="true"
      aria-labelledby="volkare-coop-propose-title"
      tabIndex={-1}
      onClick={() => updateProposeModalOpen(false)}
    >
      <div
        className="coop-assault-panel"
        onClick={(e) => e.stopPropagation()}
      >
        <div>
          <h2 id="volkare-coop-propose-title" className="coop-assault-panel__title">
            Propose Assault: Volkare
          </h2>
          <p className="coop-assault-panel__subtitle">
            Choose how Volkare&apos;s Elite and Common troops will be split among participants.
          </p>
        </div>

        {model.inviteeGroups.length > 1 && (
          <div className="coop-assault-panel__section">
            <span className="coop-assault-panel__section-title">Which allies</span>
            <div className="coop-assault-panel__city-tabs">
              {model.inviteeGroups.map((group) => (
                <button
                  key={group.groupKey}
                  type="button"
                  className="coop-assault-panel__city-tab"
                  data-testid={`volkare-coop-group-option-${group.groupKey}`}
                  aria-pressed={group.groupKey === activeGroup.groupKey}
                  onClick={() => {
                    setSelectedGroupKey(group.groupKey);
                    setSelectedDistKey(group.distributions[0]?.key ?? null);
                  }}
                >
                  {group.invitedHeroes.join(", ")}
                </button>
              ))}
            </div>
          </div>
        )}

        <div className="coop-assault-panel__meta">
          <span>
            <span className="coop-assault-panel__meta-label">Volkare&apos;s army:</span>
            {activeGroup.eliteTotal} Elite, {activeGroup.commonTotal} Common
          </span>
          <span>
            <span className="coop-assault-panel__meta-label">Invited:</span>
            {activeGroup.invitedHeroes.join(", ")}
          </span>
        </div>

        <div className="coop-assault-panel__section">
          <span className="coop-assault-panel__section-title">
            Who fights which troops
          </span>
          <div className="coop-assault-panel__distributions">
            {activeGroup.distributions.map((dist, idx) => {
              const isSelected = dist.key === activeDistribution.key;
              return (
                <button
                  key={dist.key}
                  type="button"
                  className="coop-assault-panel__dist-option"
                  data-testid={`volkare-coop-distribution-option-${idx}`}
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
            data-testid="volkare-coop-propose-close-btn"
            onClick={() => updateProposeModalOpen(false)}
          >
            Not yet
          </button>
          <button
            type="button"
            className="coop-assault-panel__btn coop-assault-panel__btn--primary"
            data-testid="volkare-coop-propose-submit-btn"
            onClick={() => sendAction(activeDistribution.action, epoch)}
          >
            Send proposal
          </button>
        </div>
      </div>
    </div>
  );
});
