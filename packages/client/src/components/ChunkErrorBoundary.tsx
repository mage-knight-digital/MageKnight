import { Component, type ErrorInfo, type ReactNode } from "react";

export interface ChunkErrorBoundaryProps {
  /** Human-readable name of the lazy surface that failed to load (e.g. "combat stage"). */
  readonly surfaceLabel: string;
  /** Optional navigation callback to escape back to the main menu. */
  readonly onReturnToMenu?: () => void;
  /** Optional dismiss callback for non-essential surfaces like the Debug Panel. */
  readonly onDismiss?: () => void;
  /** Optional notification invoked when an error is caught (e.g., to dismiss a covering launch curtain). */
  readonly onError?: () => void;
  /** Optional override for the reload button (defaults to `window.location.reload()`). */
  readonly onReload?: () => void;
  readonly children: ReactNode;
}

interface ChunkErrorBoundaryState {
  readonly hasError: boolean;
}

/**
 * Error boundary protecting `React.lazy` runtime chunks and shells.
 *
 * `Suspense` only handles pending imports; a rejected network chunk request
 * throws during render and would unmount the entire React tree without an
 * explicit recovery boundary.
 */
export class ChunkErrorBoundary extends Component<
  ChunkErrorBoundaryProps,
  ChunkErrorBoundaryState
> {
  override state: ChunkErrorBoundaryState = { hasError: false };

  static getDerivedStateFromError(): ChunkErrorBoundaryState {
    return { hasError: true };
  }

  override componentDidCatch(error: Error, info: ErrorInfo): void {
    console.error(`[ChunkErrorBoundary] Failed to render ${this.props.surfaceLabel}:`, error, info);
    this.props.onError?.();
  }

  private handleReload = () => {
    if (this.props.onReload) {
      this.props.onReload();
      return;
    }
    if (typeof window !== "undefined" && typeof window.location?.reload === "function") {
      window.location.reload();
    }
  };

  private handleReturnToMenu = () => {
    this.setState({ hasError: false });
    this.props.onReturnToMenu?.();
  };

  private handleDismiss = () => {
    this.setState({ hasError: false });
    this.props.onDismiss?.();
  };

  override render(): ReactNode {
    if (!this.state.hasError) {
      return this.props.children;
    }

    return (
      <div
        className="online-reconnect-overlay"
        role="alert"
        data-testid="chunk-error-boundary"
      >
        <div className="online-reconnect-overlay__card">
          <h3>Failed to load {this.props.surfaceLabel}</h3>
          <p className="error-message">
            A required game module could not be loaded. Reload the page to retry
            {this.props.onReturnToMenu ? " or return to the main menu." : "."}
          </p>
          <div className="online-reconnect-overlay__actions">
            <button
              type="button"
              className="setup-button setup-button--primary"
              data-testid="chunk-error-reload"
              onClick={this.handleReload}
            >
              Reload Page
            </button>
            {this.props.onReturnToMenu && (
              <button
                type="button"
                className="setup-button setup-button--ghost"
                data-testid="chunk-error-menu"
                onClick={this.handleReturnToMenu}
              >
                Return to Menu
              </button>
            )}
            {this.props.onDismiss && (
              <button
                type="button"
                className="setup-button setup-button--ghost"
                data-testid="chunk-error-dismiss"
                onClick={this.handleDismiss}
              >
                Dismiss
              </button>
            )}
          </div>
        </div>
      </div>
    );
  }
}
