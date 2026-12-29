/**
 * Contextual parchment Rulebook Ledger anchored inside `.setup-adventure__map-frame`.
 *
 * Appears on row hover, keyboard focus, or Rules pin click and unmounts completely
 * when nothing is inspected so the ScenarioMapPreview stays 100% pristine.
 */

import type { VariantCatalogEntry } from "./variantCatalog";

interface VariantDetailCardProps {
  readonly entry: VariantCatalogEntry;
  readonly isPinned: boolean;
  readonly contextNote?: string;
  readonly onClose: () => void;
  readonly onMouseEnter?: () => void;
  readonly onMouseLeave?: () => void;
}

export function VariantDetailCard({
  entry,
  isPinned,
  contextNote,
  onClose,
  onMouseEnter,
  onMouseLeave,
}: VariantDetailCardProps) {
  return (
    <aside
      className={`setup-variant-ledger ${isPinned ? "is-pinned" : ""}`}
      role="region"
      aria-label={`${entry.title} rules`}
      data-testid="variant-detail-card"
      data-variant-id={entry.id}
      data-pinned={isPinned ? "true" : undefined}
      onMouseEnter={onMouseEnter}
      onMouseLeave={onMouseLeave}
    >
      <div className="setup-variant-ledger__head">
        <div className="setup-variant-ledger__title-block">
          <h2 className="setup-variant-ledger__title">{entry.title}</h2>
          <div className="setup-variant-ledger__tags">
            {entry.sourceLabel && (
              <span className="setup-variant-ledger__tag setup-variant-ledger__tag--source">
                {entry.sourceLabel}
              </span>
            )}
            <span className="setup-variant-ledger__tag">{entry.scopeLabel}</span>
            <span className="setup-variant-ledger__tag setup-variant-ledger__tag--impact">
              {entry.impactTag}
            </span>
            {isPinned && (
              <span className="setup-variant-ledger__tag setup-variant-ledger__tag--pinned">
                Pinned
              </span>
            )}
          </div>
        </div>
        {isPinned && (
          <button
            type="button"
            className="setup-variant-ledger__close"
            onClick={onClose}
            aria-label={`Close ${entry.title} rules`}
            data-testid="variant-detail-close"
          >
            <span aria-hidden="true">×</span>
            <span>Close</span>
          </button>
        )}
      </div>

      {contextNote && (
        <p className="setup-variant-ledger__context" data-testid="variant-detail-context">
          {contextNote}
        </p>
      )}

      <p className="setup-variant-ledger__summary">{entry.ledgerSummary}</p>

      {entry.comparisonMatrix && (
        <table
          className="setup-variant-ledger__matrix"
          data-testid="variant-detail-comparison-matrix"
        >
          <thead>
            <tr>
              <th scope="col">{entry.comparisonMatrix.columns[0]}</th>
              <th scope="col">{entry.comparisonMatrix.columns[1]}</th>
              <th scope="col">{entry.comparisonMatrix.columns[2]}</th>
            </tr>
          </thead>
          <tbody>
            {entry.comparisonMatrix.rows.map((row) => (
              <tr key={row.metric}>
                <th scope="row">{row.metric}</th>
                <td>{row.values[0]}</td>
                <td>{row.values[1]}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}

      {entry.tierComparisonRows && entry.tierComparisonRows.length > 0 && (
        <dl className="setup-variant-ledger__tiers" data-testid="variant-detail-tiers">
          {entry.tierComparisonRows.map((row) => (
            <div key={row.optionLabel} className="setup-variant-ledger__tier">
              <dt>{row.optionLabel}</dt>
              <dd>{row.summary}</dd>
            </div>
          ))}
        </dl>
      )}

      {((entry.conflictNotes && entry.conflictNotes.length > 0) || entry.balanceHint) && (
        <div className="setup-variant-ledger__notes">
          {entry.conflictNotes?.map((note) => (
            <p key={note} className="setup-variant-ledger__note">
              {note}
            </p>
          ))}
          {entry.balanceHint && (
            <p className="setup-variant-ledger__note setup-variant-ledger__note--tip">
              {entry.balanceHint}
            </p>
          )}
        </div>
      )}
    </aside>
  );
}
