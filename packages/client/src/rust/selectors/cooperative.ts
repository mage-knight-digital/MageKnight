import {
  ACTION_CANCEL_COOPERATIVE_PROPOSAL,
  ACTION_CANCEL_VOLKARE_COOP,
  ACTION_DECLINE_VOLKARE_COOP_DEFENSE,
  ACTION_PROPOSE_COOPERATIVE_ASSAULT,
  ACTION_PROPOSE_VOLKARE_COOP,
  ACTION_RESPOND_TO_COOPERATIVE_PROPOSAL,
  ACTION_RESPOND_TO_VOLKARE_COOP,
  VOLKARE_COOP_PHASE_AWAITING_ATTENTION,
  VOLKARE_COOP_PHASE_AWAITING_RESPONSES,
  VOLKARE_COOP_PHASE_IN_COMBAT,
  VOLKARE_COOP_PHASE_PRE_MOVE,
  VOLKARE_COOP_PHASE_PROPOSING,
  type ClientGameState,
  type LegalAction,
  type VolkareCoopDistributionEntry,
} from "../types";

export interface CooperativeProposalOption {
  readonly hexCoord: { readonly q: number; readonly r: number };
  readonly distribution: readonly (readonly [number, number])[];
  readonly action: LegalAction;
}

export interface CooperativeAssaultActions {
  readonly proposeOptions: readonly CooperativeProposalOption[];
  readonly acceptAction?: LegalAction;
  readonly declineAction?: LegalAction;
  readonly cancelAction?: LegalAction;
}

export interface VolkareCoopProposalOption {
  readonly invitedPlayerIdxs: readonly number[];
  readonly distribution: readonly VolkareCoopDistributionEntry[];
  readonly action: LegalAction;
}

export interface VolkareCoopActions {
  readonly proposeOptions: readonly VolkareCoopProposalOption[];
  readonly acceptAction?: LegalAction;
  readonly declineAction?: LegalAction;
  readonly cancelAction?: LegalAction;
  readonly declineDefenseAction?: LegalAction;
}

/**
 * Extract exact server-provided cooperative assault proposal, response, and
 * cancellation actions without synthesizing or mutating payloads.
 */
export function extractCooperativeAssaultActions(
  actions: readonly LegalAction[],
): CooperativeAssaultActions {
  const proposeOptions: CooperativeProposalOption[] = [];
  let acceptAction: LegalAction | undefined;
  let declineAction: LegalAction | undefined;
  let cancelAction: LegalAction | undefined;

  for (const action of actions) {
    if (action === ACTION_CANCEL_COOPERATIVE_PROPOSAL) {
      cancelAction = action;
      continue;
    }
    if (typeof action === "string") continue;

    if (ACTION_PROPOSE_COOPERATIVE_ASSAULT in action) {
      const { hex_coord, distribution } = action.ProposeCooperativeAssault;
      proposeOptions.push({ hexCoord: hex_coord, distribution, action });
    } else if (ACTION_RESPOND_TO_COOPERATIVE_PROPOSAL in action) {
      if (action.RespondToCooperativeProposal.accept) {
        acceptAction = action;
      } else {
        declineAction = action;
      }
    }
  }

  return {
    proposeOptions,
    acceptAction,
    declineAction,
    cancelAction,
  };
}

/**
 * Extract exact server-provided Volkare cooperative assault/defense proposal,
 * response, cancellation, and defense-decline actions without synthesizing or
 * mutating payloads.
 */
export function extractVolkareCoopActions(
  actions: readonly LegalAction[],
): VolkareCoopActions {
  const proposeOptions: VolkareCoopProposalOption[] = [];
  let acceptAction: LegalAction | undefined;
  let declineAction: LegalAction | undefined;
  let cancelAction: LegalAction | undefined;
  let declineDefenseAction: LegalAction | undefined;

  for (const action of actions) {
    if (action === ACTION_CANCEL_VOLKARE_COOP) {
      cancelAction = action;
      continue;
    }
    if (action === ACTION_DECLINE_VOLKARE_COOP_DEFENSE) {
      declineDefenseAction = action;
      continue;
    }
    if (typeof action === "string") continue;

    if (ACTION_PROPOSE_VOLKARE_COOP in action) {
      const { invited_player_idxs, distribution } = action.ProposeVolkareCoop;
      proposeOptions.push({
        invitedPlayerIdxs: invited_player_idxs,
        distribution,
        action,
      });
    } else if (ACTION_RESPOND_TO_VOLKARE_COOP in action) {
      if (action.RespondToVolkareCoop.accept) {
        acceptAction = action;
      } else {
        declineAction = action;
      }
    }
  }

  return {
    proposeOptions,
    acceptAction,
    declineAction,
    cancelAction,
    declineDefenseAction,
  };
}

/**
 * Return true when `playerId` matches `state.viewerPlayerId` (if set)
 * and no combat is active, allowing cooperative assault controls to render.
 */
export function isCooperativeAssaultViewerReady(
  state: ClientGameState | null,
  playerId: string | null | undefined,
): state is ClientGameState {
  if (!state || !playerId || state.combat != null) return false;
  if (state.viewerPlayerId && state.viewerPlayerId !== playerId) return false;
  return true;
}

/**
 * Return true when `playerId` is an unaccepted invitee of `proposal` and
 * `coopActions` includes a server response action.
 */
export function isCooperativeProposalResponder(
  proposal: ClientGameState["pendingCooperativeAssault"],
  playerId: string,
  coopActions: CooperativeAssaultActions,
): boolean {
  if (!proposal) return false;
  if (proposal.initiatorId === playerId) return false;
  if (!proposal.invitedPlayerIds.includes(playerId)) return false;
  if (proposal.acceptedPlayerIds.includes(playerId)) return false;
  return coopActions.acceptAction != null || coopActions.declineAction != null;
}

/**
 * Return true only when `playerId` is the active viewer of a pending
 * cooperative assault proposal, is an unaccepted invitee, and holds a server
 * response action.
 */
export function isCooperativeAssaultResponder(
  state: ClientGameState | null,
  playerId: string | null | undefined,
  actions: readonly LegalAction[],
): boolean {
  if (!playerId || !isCooperativeAssaultViewerReady(state, playerId)) {
    return false;
  }

  return isCooperativeProposalResponder(
    state.pendingCooperativeAssault,
    playerId,
    extractCooperativeAssaultActions(actions),
  );
}

/**
 * Return true when `playerId` is the active participant, responder, or coordinator
 * for a pending Volkare cooperative assault/defense state and holds server actions.
 */
export function isVolkareCoopActiveParticipant(
  state: ClientGameState | null,
  playerId: string | null | undefined,
  actions: readonly LegalAction[],
): boolean {
  const coop = state?.pendingVolkareCoop;
  if (!coop || !playerId || actions.length === 0) {
    return false;
  }
  if (state.viewerPlayerId && state.viewerPlayerId !== playerId) {
    return false;
  }
  if (coop.phase === VOLKARE_COOP_PHASE_PROPOSING) {
    return state.combat == null && coop.proposerId === playerId;
  }
  if (coop.phase === VOLKARE_COOP_PHASE_AWAITING_RESPONSES) {
    if (state.combat != null) return false;
    const isUnacceptedInvitee =
      coop.invitedPlayerIds.includes(playerId) &&
      !coop.acceptedPlayerIds.includes(playerId);
    if (!isUnacceptedInvitee) return false;
    return actions.some(
      (action) =>
        typeof action !== "string" && ACTION_RESPOND_TO_VOLKARE_COOP in action,
    );
  }
  if (
    coop.phase === VOLKARE_COOP_PHASE_AWAITING_ATTENTION ||
    coop.phase === VOLKARE_COOP_PHASE_PRE_MOVE ||
    coop.phase === VOLKARE_COOP_PHASE_IN_COMBAT
  ) {
    return coop.activeParticipantId === playerId;
  }
  return false;
}
