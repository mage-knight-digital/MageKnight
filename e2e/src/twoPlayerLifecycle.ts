export interface ClosableContext {
  close(): Promise<void>;
}

export interface DisposableObserver {
  dispose(): void;
}

export interface TwoPlayerTeardownTargets {
  readonly contextA: ClosableContext | null;
  readonly contextB: ClosableContext | null;
  readonly observerA: DisposableObserver | null;
  readonly observerB: DisposableObserver | null;
}

/**
 * Closes contextB then contextA and disposes both observers. Errors are
 * collected rather than short-circuiting so both contexts close before
 * dependent fixture teardown stops mk-server and staticServer.
 */
export async function finalizeTwoPlayerSession(
  targets: TwoPlayerTeardownTargets,
): Promise<void> {
  const errors: unknown[] = [];
  for (const ctx of [targets.contextB, targets.contextA]) {
    if (!ctx) continue;
    try {
      await ctx.close();
    } catch (err) {
      errors.push(err);
    }
  }
  for (const observer of [targets.observerB, targets.observerA]) {
    observer?.dispose();
  }
  if (errors.length === 1) {
    throw errors[0];
  }
  if (errors.length > 1) {
    throw new AggregateError(errors, "Failed to close one or more browser contexts");
  }
}
