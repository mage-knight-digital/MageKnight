import type { DebugFeedbackState } from "./debugReport";

interface DebugFeedbackBannerProps {
  readonly feedback: DebugFeedbackState | null;
  readonly testId: string;
}

export function DebugFeedbackBanner({ feedback, testId }: DebugFeedbackBannerProps) {
  if (!feedback) return null;
  return (
    <div
      className={`debug-panel__feedback ${
        feedback.isError ? "debug-panel__feedback--error" : "debug-panel__feedback--ok"
      }`}
      role={feedback.isError ? "alert" : "status"}
      data-testid={testId}
    >
      {feedback.message}
    </div>
  );
}
