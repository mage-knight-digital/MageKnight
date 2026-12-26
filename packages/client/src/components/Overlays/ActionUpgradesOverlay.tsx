/**
 * ActionUpgradesOverlay — end-of-Night "Action Upgrades" deck-building variant (#492).
 *
 * Displays the strength scoreboard (score, level, level bonus, fame, pick order),
 * the revealed Advanced Action cards, the active player's owned Action cards
 * (highlighting compatible throw-away targets during `select_throw_away_card`),
 * a Skip button during `select_new_aa`, and a Back (Undo) button during
 * `select_throw_away_card`.
 */

import { formatEntityName } from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { extractActionUpgradesActions } from "../../rust/legalActionUtils";
import {
  ACTION_UNDO,
  PENDING_KIND_ACTION_UPGRADES,
  type CardId,
  type ClientActionUpgradesData,
  type ClientActionUpgradesState,
  type LegalAction,
} from "../../rust/types";
import { getCardSpriteStyle } from "../../utils/cardAtlas";
import { TableQuestion } from "../TableQuestion";
import "./ActionUpgradesOverlay.css";

const UPGRADE_CARD_HEIGHT = 152;

export interface ActionUpgradesPanelProps {
  readonly actionUpgrades: ClientActionUpgradesState;
  readonly prompt: ClientActionUpgradesData;
  readonly viewerPlayerId: string;
  readonly legalActions: readonly LegalAction[];
  readonly onAction: (action: LegalAction) => void;
}

function UpgradeCardFace({ cardId }: { readonly cardId: CardId }) {
  const spriteStyle = getCardSpriteStyle(cardId, UPGRADE_CARD_HEIGHT);
  const label = formatEntityName(cardId);
  if (!spriteStyle) {
    return <span className="action-upgrades__name">{label}</span>;
  }
  return (
    <div
      className="action-upgrades__face"
      role="img"
      aria-label={label}
      title={label}
      style={spriteStyle}
    />
  );
}

export function ActionUpgradesPanel({
  actionUpgrades,
  prompt,
  viewerPlayerId,
  legalActions,
  onAction,
}: ActionUpgradesPanelProps) {
  const options = extractActionUpgradesActions([...legalActions]);
  const pickActions = new Map<number, LegalAction>();
  const throwAwayActions = new Map<number, LegalAction>();
  let skipAction: LegalAction | undefined;

  for (const entry of options) {
    const sub = entry.upgradeAction;
    if (sub.type === "pick_advanced_action") {
      pickActions.set(sub.aa_index, entry.action);
    } else if (sub.type === "throw_away_card") {
      throwAwayActions.set(sub.card_index, entry.action);
    } else if (sub.type === "skip") {
      skipAction = entry.action;
    }
  }

  const canUndo = legalActions.includes(ACTION_UNDO);
  const isSelectThrowAway = prompt.phase === "select_throw_away_card";
  const selectedAaId =
    prompt.selectedAaIndex !== undefined
      ? actionUpgrades.displayedAas[prompt.selectedAaIndex]
      : undefined;

  return (
    <TableQuestion testId="action-upgrades-overlay" isSpread>
      <div className="action-upgrades">
        <h2 className="action-upgrades__title">
          {isSelectThrowAway && selectedAaId
            ? `Action Upgrades — Throw Away a Card for ${formatEntityName(selectedAaId)}`
            : "Action Upgrades — Pick an Advanced Action or Skip"}
        </h2>

        <table className="action-upgrades__scoreboard" data-testid="action-upgrades-scoreboard">
          <thead>
            <tr>
              <th>Order</th>
              <th>Player</th>
              <th>Score</th>
              <th>Level</th>
              <th>Level Bonus</th>
              <th>Fame</th>
            </tr>
          </thead>
          <tbody>
            {actionUpgrades.scores.map((row, idx) => {
              const isCurrent = actionUpgrades.remainingPickOrder[0] === row.playerId;
              const isViewer = row.playerId === viewerPlayerId;
              return (
                <tr
                  key={row.playerId}
                  className={isCurrent ? "is-current" : undefined}
                >
                  <td>#{idx + 1}</td>
                  <td>
                    {formatEntityName(row.playerId)}
                    {isViewer ? " (You)" : ""}
                    {isCurrent ? " ★" : ""}
                  </td>
                  <td>{row.score}</td>
                  <td>{row.level}</td>
                  <td>+{row.levelBonus}</td>
                  <td>{row.fame}</td>
                </tr>
              );
            })}
          </tbody>
        </table>

        <section className="action-upgrades__section">
          <h3>Revealed Advanced Actions</h3>
          <div className="action-upgrades__grid">
            {actionUpgrades.displayedAas.map((aaId, aaIndex) => {
              const pickAction = pickActions.get(aaIndex);
              const isSelected = prompt.selectedAaIndex === aaIndex;
              return (
                <div
                  key={`${aaId}-${aaIndex}`}
                  className={`action-upgrades__item ${isSelected ? "is-selected" : ""} ${
                    !isSelectThrowAway && !pickAction ? "is-dimmed" : ""
                  }`}
                >
                  <UpgradeCardFace cardId={aaId} />
                  <span className="action-upgrades__name">{formatEntityName(aaId)}</span>
                  {!isSelectThrowAway && (
                    <button
                      type="button"
                      className="action-upgrades__btn"
                      disabled={!pickAction}
                      onClick={() => pickAction && onAction(pickAction)}
                      data-testid={`action-upgrades-pick-${aaIndex}`}
                    >
                      {pickAction ? "Pick" : "No Match"}
                    </button>
                  )}
                </div>
              );
            })}
          </div>
        </section>

        <section className="action-upgrades__section">
          <h3>
            {isSelectThrowAway
              ? "Your Action Cards (choose 1 matching card to remove permanently)"
              : "Your Action Cards"}
          </h3>
          <div className="action-upgrades__grid">
            {prompt.throwableCards.map((cardId, cardIndex) => {
              const throwAction = throwAwayActions.get(cardIndex);
              return (
                <div
                  key={`${cardId}-${cardIndex}`}
                  className={`action-upgrades__item ${
                    isSelectThrowAway ? (throwAction ? "is-match" : "is-dimmed") : ""
                  }`}
                >
                  <UpgradeCardFace cardId={cardId} />
                  <span className="action-upgrades__name">{formatEntityName(cardId)}</span>
                  {isSelectThrowAway && (
                    <button
                      type="button"
                      className="action-upgrades__btn"
                      disabled={!throwAction}
                      onClick={() => throwAction && onAction(throwAction)}
                      data-testid={`action-upgrades-throw-${cardIndex}`}
                    >
                      {throwAction ? "Throw Away" : "Not Eligible"}
                    </button>
                  )}
                </div>
              );
            })}
          </div>
        </section>

        <div className="action-upgrades__footer">
          {!isSelectThrowAway && skipAction && (
            <button
              type="button"
              className="action-upgrades__btn"
              onClick={() => onAction(skipAction)}
              data-testid="action-upgrades-skip"
            >
              Skip
            </button>
          )}
          {isSelectThrowAway && canUndo && (
            <button
              type="button"
              className="action-upgrades__btn"
              onClick={() => onAction(ACTION_UNDO)}
              data-testid="action-upgrades-back"
            >
              Back
            </button>
          )}
        </div>
      </div>
    </TableQuestion>
  );
}

export function ActionUpgradesOverlay() {
  const { state, legalActions, sendAction } = useGame();
  const myPlayer = useMyPlayer();

  if (
    !state?.actionUpgrades ||
    !myPlayer?.pending ||
    myPlayer.pending.kind !== PENDING_KIND_ACTION_UPGRADES ||
    !myPlayer.pending.actionUpgradesData
  ) {
    return null;
  }

  return (
    <ActionUpgradesPanel
      actionUpgrades={state.actionUpgrades}
      prompt={myPlayer.pending.actionUpgradesData}
      viewerPlayerId={myPlayer.id}
      legalActions={legalActions}
      onAction={sendAction}
    />
  );
}
