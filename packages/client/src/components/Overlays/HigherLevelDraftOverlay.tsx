/**
 * HigherLevelDraftOverlay — Shades of Tezla "Starting at a Higher Level" pre-game draft.
 *
 * Displays the player's personal drafting pool (Advanced Actions, Units, Spells, Artifacts)
 * with full card/unit sprite faces and unit Influence costs, crystal purchase options,
 * remaining Influence / Free AAs / command slots, a visible Undo button when undoable,
 * and the Finish button (with a +1 Fame leftover Influence hint when any Influence remains).
 */

import { UNIT_MAGIC_FAMILIARS, formatEntityName } from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { extractHigherLevelDraftActions } from "../../rust/legalActionUtils";
import {
  ACTION_UNDO,
  getEffectiveCommandSlots,
  PENDING_KIND_HIGHER_LEVEL_DRAFT,
  type CardId,
  type ClientHigherLevelDraftData,
  type ClientPlayer,
  type HigherLevelDraftAction,
  type LegalAction,
  type UnitId,
} from "../../rust/types";
import { getCardSpriteStyle, getUnitSpriteStyle } from "../../utils/cardAtlas";
import { TableQuestion } from "../TableQuestion";
import "./HigherLevelDraftOverlay.css";

const CRYSTAL_COLORS = ["red", "blue", "green", "white"] as const;
type BasicCrystalColor = (typeof CRYSTAL_COLORS)[number];

const AA_COST = 6;
const SPELL_COST = 9;
const SPELL_CRYSTAL_COST = 7;
const ARTIFACT_COST = 12;
const CRYSTAL_COST = 3;
const DRAFT_CARD_HEIGHT = 156;
const DRAFT_UNIT_HEIGHT = 132;

export interface HigherLevelDraftPanelProps {
  readonly draft: ClientHigherLevelDraftData;
  readonly player: ClientPlayer;
  readonly legalActions: readonly LegalAction[];
  readonly onAction: (action: LegalAction) => void;
}

function findAction(
  options: ReturnType<typeof extractHigherLevelDraftActions>,
  predicate: (sub: HigherLevelDraftAction) => boolean
): LegalAction | undefined {
  return options.find((entry) => predicate(entry.draftAction))?.action;
}

function DraftCardFace({ cardId }: { readonly cardId: CardId }) {
  const spriteStyle = getCardSpriteStyle(cardId, DRAFT_CARD_HEIGHT);
  const label = formatEntityName(cardId);
  if (!spriteStyle) {
    return <span className="higher-level-draft__name">{label}</span>;
  }
  return (
    <div
      className="higher-level-draft__face"
      role="img"
      aria-label={label}
      title={label}
      style={spriteStyle}
    />
  );
}

function DraftUnitFace({ unitId }: { readonly unitId: UnitId }) {
  const spriteStyle = getUnitSpriteStyle(unitId, DRAFT_UNIT_HEIGHT);
  const label = formatEntityName(unitId);
  if (!spriteStyle) {
    return <span className="higher-level-draft__name">{label}</span>;
  }
  return (
    <div
      className="higher-level-draft__face"
      role="img"
      aria-label={label}
      title={label}
      style={spriteStyle}
    />
  );
}

export function HigherLevelDraftPanel({
  draft,
  player,
  legalActions,
  onAction,
}: HigherLevelDraftPanelProps) {
  const options = extractHigherLevelDraftActions([...legalActions]);
  const finishAction = findAction(options, (sub) => sub.type === "finish");
  const canUndo = legalActions.includes(ACTION_UNDO);
  const leftoverFameHint = draft.influenceRemaining > 0;

  return (
    <TableQuestion testId="higher-level-draft-overlay" isSpread>
      <div className="higher-level-draft">
        <h2 className="higher-level-draft__title">
          Higher-Level Start Draft (Level {draft.startingLevel})
        </h2>
        <div className="higher-level-draft__summary" role="status">
          <span data-testid="draft-influence">
            Influence: <strong>{draft.influenceRemaining}</strong>
          </span>
          <span data-testid="draft-free-aas">
            Free AAs: <strong>{draft.freeAasRemaining}</strong>
          </span>
          <span data-testid="draft-command-slots">
            Units:{" "}
            <strong>
              {player.units.length} / {getEffectiveCommandSlots(player)}
            </strong>
          </span>
          <span data-testid="draft-crystals">
            Crystals:{" "}
            <strong>
              R{player.crystals.red} B{player.crystals.blue} G{player.crystals.green} W
              {player.crystals.white}
            </strong>
          </span>
        </div>

        <div className="higher-level-draft__sections">
          <section className="higher-level-draft__section" aria-label="Advanced Actions">
            <h3>
              Advanced Actions ({draft.freeAasRemaining > 0 ? "Free" : `${AA_COST} Influence`})
            </h3>
            <div className="higher-level-draft__grid">
              {draft.drawnAas.length === 0 && (
                <p className="higher-level-draft__empty">None left</p>
              )}
              {draft.drawnAas.map((cardId, index) => {
                const freeAction = findAction(
                  options,
                  (sub) => sub.type === "claim_free_advanced_action" && sub.index === index
                );
                const buyAction = findAction(
                  options,
                  (sub) => sub.type === "buy_advanced_action" && sub.index === index
                );
                const activeAction = freeAction ?? buyAction;
                const cardName = formatEntityName(cardId);
                const buttonLabel = freeAction ? "Claim Free" : `Buy (${AA_COST})`;
                return (
                  <div key={`${cardId}-${index}`} className="higher-level-draft__item">
                    <DraftCardFace cardId={cardId} />
                    <button
                      type="button"
                      className="higher-level-draft__btn"
                      aria-label={`${buttonLabel} — ${cardName}`}
                      disabled={!activeAction}
                      onClick={() => activeAction && onAction(activeAction)}
                    >
                      {buttonLabel}
                    </button>
                  </div>
                );
              })}
            </div>
          </section>

          <section className="higher-level-draft__section" aria-label="Units">
            <h3>Units</h3>
            <div className="higher-level-draft__grid">
              {draft.drawnUnits.length === 0 && (
                <p className="higher-level-draft__empty">None left</p>
              )}
              {draft.drawnUnits.map((unitId, index) => {
                const unitActions = options.filter(
                  (entry) => entry.draftAction.type === "buy_unit" && entry.draftAction.index === index,
                );
                const cost = draft.drawnUnitCosts?.[index];
                const unitName = formatEntityName(unitId);
                const manaActions = unitActions.filter(
                  (entry) =>
                    entry.draftAction.type === "buy_unit" &&
                    entry.draftAction.mana_color !== undefined,
                );
                const requiresCrystal = manaActions.length > 0 || unitId === UNIT_MAGIC_FAMILIARS;

                if (requiresCrystal) {
                  const disabledLabel =
                    cost !== undefined && cost > 0
                      ? `Recruit (${cost} + crystal)`
                      : "Recruit (+ crystal)";
                  return (
                    <div key={`${unitId}-${index}`} className="higher-level-draft__item">
                      <DraftUnitFace unitId={unitId} />
                      <div className="higher-level-draft__actions">
                        {manaActions.length > 0 ? (
                          manaActions.map((entry) => {
                            const color =
                              entry.draftAction.type === "buy_unit"
                                ? entry.draftAction.mana_color
                                : undefined;
                            const colorLabel = color ? formatEntityName(color) : "crystal";
                            const btnLabel =
                              cost !== undefined && cost > 0
                                ? `Recruit (${cost} + ${colorLabel})`
                                : `Recruit (+ ${colorLabel})`;
                            return (
                              <button
                                key={color ?? "crystal"}
                                type="button"
                                className="higher-level-draft__btn"
                                aria-label={`${btnLabel} — ${unitName}`}
                                onClick={() => onAction(entry.action)}
                              >
                                {btnLabel}
                              </button>
                            );
                          })
                        ) : (
                          <button
                            type="button"
                            className="higher-level-draft__btn"
                            aria-label={`${disabledLabel} — ${unitName}`}
                            disabled
                          >
                            {disabledLabel}
                          </button>
                        )}
                      </div>
                    </div>
                  );
                }

                const buyAction = unitActions[0]?.action;
                const recruitLabel =
                  cost !== undefined && cost > 0 ? `Recruit (${cost})` : "Recruit";
                return (
                  <div key={`${unitId}-${index}`} className="higher-level-draft__item">
                    <DraftUnitFace unitId={unitId} />
                    <button
                      type="button"
                      className="higher-level-draft__btn"
                      aria-label={`${recruitLabel} — ${unitName}`}
                      disabled={!buyAction}
                      onClick={() => buyAction && onAction(buyAction)}
                    >
                      {recruitLabel}
                    </button>
                  </div>
                );
              })}
            </div>
          </section>

          <section className="higher-level-draft__section" aria-label="Spells">
            <h3>
              Spells ({SPELL_COST} or {SPELL_CRYSTAL_COST} + matching crystal)
            </h3>
            <div className="higher-level-draft__grid">
              {draft.drawnSpells.length === 0 && (
                <p className="higher-level-draft__empty">None left</p>
              )}
              {draft.drawnSpells.map((cardId, index) => {
                const fullAction = findAction(
                  options,
                  (sub) => sub.type === "buy_spell" && sub.index === index && !sub.use_crystal
                );
                const crystalAction = findAction(
                  options,
                  (sub) => sub.type === "buy_spell" && sub.index === index && sub.use_crystal
                );
                const spellName = formatEntityName(cardId);
                return (
                  <div key={`${cardId}-${index}`} className="higher-level-draft__item">
                    <DraftCardFace cardId={cardId} />
                    <div className="higher-level-draft__actions">
                      <button
                        type="button"
                        className="higher-level-draft__btn"
                        aria-label={`Buy (${SPELL_COST}) — ${spellName}`}
                        disabled={!fullAction}
                        onClick={() => fullAction && onAction(fullAction)}
                      >
                        Buy ({SPELL_COST})
                      </button>
                      <button
                        type="button"
                        className="higher-level-draft__btn"
                        aria-label={`Buy (${SPELL_CRYSTAL_COST} + crystal) — ${spellName}`}
                        disabled={!crystalAction}
                        onClick={() => crystalAction && onAction(crystalAction)}
                      >
                        Buy ({SPELL_CRYSTAL_COST} + crystal)
                      </button>
                    </div>
                  </div>
                );
              })}
            </div>
          </section>

          <section className="higher-level-draft__section" aria-label="Artifacts">
            <h3>Artifacts ({ARTIFACT_COST} Influence)</h3>
            <div className="higher-level-draft__grid">
              {draft.drawnArtifacts.length === 0 && (
                <p className="higher-level-draft__empty">None left</p>
              )}
              {draft.drawnArtifacts.map((cardId, index) => {
                const buyAction = findAction(
                  options,
                  (sub) => sub.type === "buy_artifact" && sub.index === index
                );
                const artifactName = formatEntityName(cardId);
                return (
                  <div key={`${cardId}-${index}`} className="higher-level-draft__item">
                    <DraftCardFace cardId={cardId} />
                    <button
                      type="button"
                      className="higher-level-draft__btn"
                      aria-label={`Buy (${ARTIFACT_COST}) — ${artifactName}`}
                      disabled={!buyAction}
                      onClick={() => buyAction && onAction(buyAction)}
                    >
                      Buy ({ARTIFACT_COST})
                    </button>
                  </div>
                );
              })}
            </div>
          </section>

          <section className="higher-level-draft__section" aria-label="Crystals">
            <h3>Crystals ({CRYSTAL_COST} Influence)</h3>
            <div className="higher-level-draft__crystals">
              {CRYSTAL_COLORS.map((color: BasicCrystalColor) => {
                const buyAction = findAction(
                  options,
                  (sub) => sub.type === "buy_crystal" && sub.color === color
                );
                return (
                  <button
                    key={color}
                    type="button"
                    className="higher-level-draft__btn"
                    disabled={!buyAction}
                    onClick={() => buyAction && onAction(buyAction)}
                  >
                    {formatEntityName(color)} ({CRYSTAL_COST})
                  </button>
                );
              })}
            </div>
          </section>
        </div>

        <footer className="higher-level-draft__footer">
          {leftoverFameHint && (
            <p className="higher-level-draft__hint" data-testid="draft-leftover-fame-hint">
              Finishing with unspent Influence grants +1 Fame.
            </p>
          )}
          <div className="higher-level-draft__footer-actions">
            {canUndo && (
              <button
                type="button"
                className="higher-level-draft__btn"
                data-testid="draft-undo-btn"
                onClick={() => onAction(ACTION_UNDO)}
              >
                Undo
              </button>
            )}
            <button
              type="button"
              className="higher-level-draft__finish"
              data-testid="draft-finish-btn"
              disabled={!finishAction}
              onClick={() => finishAction && onAction(finishAction)}
            >
              Finish Draft
            </button>
          </div>
        </footer>
      </div>
    </TableQuestion>
  );
}

export function HigherLevelDraftOverlay() {
  const { legalActions, sendAction } = useGame();
  const player = useMyPlayer();
  const draft =
    player?.pending?.kind === PENDING_KIND_HIGHER_LEVEL_DRAFT
      ? player.pending.higherLevelDraftData
      : undefined;
  if (!player || !draft) return null;

  return (
    <HigherLevelDraftPanel
      draft={draft}
      player={player}
      legalActions={legalActions}
      onAction={sendAction}
    />
  );
}
