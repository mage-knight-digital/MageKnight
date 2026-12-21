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

export function normalizePlaywrightMode(setting: unknown): string {
  if (typeof setting === "string") return setting;
  if (setting && typeof setting === "object" && "mode" in setting) {
    const mode = (setting as { mode?: unknown }).mode;
    if (typeof mode === "string") return mode;
  }
  return "off";
}

export function isAutoTraceActive(setting: unknown, retry: number): boolean {
  const rawMode = normalizePlaywrightMode(setting);
  const mode = rawMode === "retry-with-trace" ? "on-first-retry" : rawMode;
  return (
    mode === "on" ||
    mode === "retain-on-failure" ||
    (mode === "on-first-retry" && retry === 1) ||
    (mode === "on-all-retries" && retry > 0) ||
    (mode === "retain-on-first-failure" && retry === 0)
  );
}

export function isVideoActiveForRun(setting: unknown, retry: number): boolean {
  const rawMode = normalizePlaywrightMode(setting);
  const mode = rawMode === "retry-with-video" ? "on-first-retry" : rawMode;
  return (
    mode === "on" ||
    mode === "retain-on-failure" ||
    (mode === "on-first-retry" && retry === 1)
  );
}

export function isVideoRetainedOnlyOnFailure(setting: unknown): boolean {
  const rawMode = normalizePlaywrightMode(setting);
  const mode = rawMode === "retry-with-video" ? "on-first-retry" : rawMode;
  return mode === "retain-on-failure" || mode === "on-first-retry";
}

/**
 * Closes contextB then contextA and disposes both observers. Errors are
 * collected rather than short-circuiting so both contexts close before
 * dependent fixture teardown stops mk-server and staticServer. When
 * `primaryError` is provided, teardown errors never mask it.
 */
export async function finalizeTwoPlayerSession(
  targets: TwoPlayerTeardownTargets,
  primaryError: unknown = null,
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
  if (errors.length === 0) return;

  if (primaryError != null) {
    const primaryMessage =
      primaryError instanceof Error ? primaryError.message : String(primaryError);
    throw new AggregateError(
      [primaryError, ...errors],
      `${primaryMessage} (plus ${errors.length} teardown error(s))`,
    );
  }
  if (errors.length === 1) {
    throw errors[0];
  }
  throw new AggregateError(errors, "Failed to close one or more browser contexts");
}
