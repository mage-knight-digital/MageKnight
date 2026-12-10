export type ClipboardWriteResult =
  | { readonly ok: true }
  | { readonly ok: false; readonly reason: string };

const FALLBACK_COPY_COMMAND = "copy" as const;

function copyTextFallback(text: string): boolean {
  if (typeof document === "undefined" || typeof document.execCommand !== "function") {
    return false;
  }
  try {
    const textarea = document.createElement("textarea");
    textarea.value = text;
    textarea.style.position = "fixed";
    textarea.style.opacity = "0";
    document.body.appendChild(textarea);
    textarea.focus();
    textarea.select();
    const ok = document.execCommand(FALLBACK_COPY_COMMAND);
    document.body.removeChild(textarea);
    return ok;
  } catch {
    return false;
  }
}

/**
 * Copy text using `navigator.clipboard.writeText`, falling back to `document.execCommand("copy")`.
 * Never throws or leaks unhandled rejections.
 */
export async function writeToClipboard(text: string): Promise<ClipboardWriteResult> {
  let writeErrorReason: string | undefined;

  if (typeof navigator !== "undefined" && typeof navigator.clipboard?.writeText === "function") {
    try {
      await navigator.clipboard.writeText(text);
      return { ok: true };
    } catch (err) {
      writeErrorReason = err instanceof Error && err.message ? err.message : "Clipboard write failed.";
    }
  }

  if (copyTextFallback(text)) {
    return { ok: true };
  }

  return {
    ok: false,
    reason: writeErrorReason ?? "Clipboard API is unavailable in this environment.",
  };
}
