import { formatEntityName, getFactionTokenInfo } from "@mage-knight/shared";
import { extractFactionTokenActions } from "../../rust/legalActionUtils";
import type { ClientFactionToken, FactionTokenId, LegalAction } from "../../rust/types";

export interface FactionTokenControlsProps {
  readonly factionTokens?: readonly ClientFactionToken[];
  readonly legalActions: readonly LegalAction[];
  readonly isMyTurn?: boolean;
  readonly epoch: number;
  readonly onDispatch: (action: LegalAction, epoch: number) => void;
}

interface GroupedFactionToken {
  readonly tokenId: FactionTokenId;
  totalCount: number;
  newCount: number;
}

function groupFactionTokens(
  factionTokens: readonly ClientFactionToken[] | undefined,
  actionTokenIds: Iterable<FactionTokenId>
): GroupedFactionToken[] {
  const groups = new Map<FactionTokenId, GroupedFactionToken>();

  for (const token of factionTokens ?? []) {
    const existing = groups.get(token.tokenId);
    if (existing) {
      existing.totalCount += 1;
      if (token.acquiredThisTurn) existing.newCount += 1;
    } else {
      groups.set(token.tokenId, {
        tokenId: token.tokenId,
        totalCount: 1,
        newCount: token.acquiredThisTurn ? 1 : 0,
      });
    }
  }

  for (const tokenId of actionTokenIds) {
    if (!groups.has(tokenId)) {
      groups.set(tokenId, { tokenId, totalCount: 1, newCount: 0 });
    }
  }

  return [...groups.values()];
}

function buildTokenTooltip(
  name: string,
  description: string | undefined,
  factionLabel: string | undefined,
  allNew: boolean,
  isMyTurn: boolean,
  canUse: boolean
): string {
  const parts: string[] = [factionLabel ? `${name} (${factionLabel})` : name];
  if (description) parts.push(description);
  if (allNew) {
    parts.push("Acquired this turn — usable starting next turn.");
  } else if (!isMyTurn) {
    parts.push("Usable on your turn.");
  } else if (!canUse) {
    parts.push("Not usable right now.");
  }
  return parts.join(" — ");
}

/** Inline free-action controls displaying owned Shades of Tezla faction tokens and legal actions. */
export function FactionTokenControls({
  factionTokens,
  legalActions,
  isMyTurn = true,
  epoch,
  onDispatch,
}: FactionTokenControlsProps) {
  const actions = extractFactionTokenActions(legalActions);
  const grouped = groupFactionTokens(factionTokens, [
    ...actions.usable.keys(),
    ...actions.discardForFame.keys(),
    ...actions.discardForInfluence.keys(),
  ]);
  if (grouped.length === 0) return null;

  return (
    <div className="turn-plate__moves" data-testid="faction-token-controls" aria-label="Faction tokens">
      {grouped.map(({ tokenId, totalCount, newCount }) => {
        const info = getFactionTokenInfo(tokenId);
        const name = info?.name ?? formatEntityName(tokenId);
        const factionLabel = info ? formatEntityName(info.faction) : undefined;
        const useAction = isMyTurn ? actions.usable.get(tokenId) : undefined;
        const fameAction = isMyTurn ? actions.discardForFame.get(tokenId) : undefined;
        const influenceAction = isMyTurn ? actions.discardForInfluence.get(tokenId) : undefined;
        const allNew = newCount >= totalCount;
        const countSuffix = totalCount > 1 ? ` ×${totalCount}` : "";
        const newSuffix = allNew ? " (New)" : newCount > 0 ? ` (${newCount} new)` : "";
        const tooltip = buildTokenTooltip(
          name,
          info?.description,
          factionLabel,
          allNew,
          isMyTurn,
          useAction != null
        );

        return (
          <div key={tokenId} className="turn-plate__token-row" data-testid={`faction-token-${tokenId}`}>
            <button
              className="turn-plate__btn turn-plate__token-main"
              type="button"
              disabled={!useAction}
              data-testid={`use-faction-token-${tokenId}`}
              title={tooltip}
              onClick={() => useAction && onDispatch(useAction, epoch)}
            >
              <span>{`${name}${countSuffix}${newSuffix}`}</span>
              {useAction && <span className="turn-plate__token-tag">Use</span>}
            </button>
            {fameAction && (
              <button
                className="turn-plate__btn turn-plate__token-bonus"
                type="button"
                data-testid={`discard-faction-token-fame-${tokenId}`}
                title={`Discard ${name} for +1 Fame`}
                onClick={() => onDispatch(fameAction, epoch)}
              >
                +1 Fame
              </button>
            )}
            {influenceAction && (
              <button
                className="turn-plate__btn turn-plate__token-bonus"
                type="button"
                data-testid={`discard-faction-token-influence-${tokenId}`}
                title={`Discard ${name} for +3 Influence`}
                onClick={() => onDispatch(influenceAction, epoch)}
              >
                +3 Infl
              </button>
            )}
          </div>
        );
      })}
    </div>
  );
}
