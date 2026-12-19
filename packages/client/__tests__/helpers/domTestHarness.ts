import { expect } from "bun:test";
import { act, type ReactNode } from "react";
import { createRoot, type Root } from "react-dom/client";
import { Window } from "happy-dom";

export interface HappyDomSession {
  readonly happyWindow: Window;
  restore(): void;
}

export function installHappyDomGlobals(
  windowOptions?: ConstructorParameters<typeof Window>[0]
): HappyDomSession {
  const happyWindow = new Window(windowOptions);
  const globals: Record<string, unknown> = {
    window: happyWindow,
    document: happyWindow.document,
    navigator: happyWindow.navigator,
    HTMLElement: happyWindow.HTMLElement,
    HTMLInputElement: happyWindow.HTMLInputElement,
    HTMLTextAreaElement: happyWindow.HTMLTextAreaElement,
    HTMLSelectElement: happyWindow.HTMLSelectElement,
    HTMLAnchorElement: happyWindow.HTMLAnchorElement,
    Node: happyWindow.Node,
    Event: happyWindow.Event,
    KeyboardEvent: happyWindow.KeyboardEvent,
    Blob: happyWindow.Blob,
    URL: happyWindow.URL,
    requestAnimationFrame: (cb: FrameRequestCallback) => {
      cb(0);
      return 0;
    },
    IS_REACT_ACT_ENVIRONMENT: true,
  };
  const previousGlobals = Object.fromEntries(
    Object.keys(globals).map((key) => [key, Reflect.get(globalThis, key)])
  );
  Object.assign(globalThis, globals);

  return {
    happyWindow,
    restore() {
      try {
        void happyWindow.close();
      } finally {
        Object.assign(globalThis, previousGlobals);
      }
    },
  };
}

export function setClipboardMock(
  happyWindow: Window,
  impl: { writeText: (text: string) => Promise<void> } | undefined
): void {
  Object.defineProperty(happyWindow.navigator, "clipboard", {
    configurable: true,
    value: impl,
  });
  Object.defineProperty(globalThis.navigator, "clipboard", {
    configurable: true,
    value: impl,
  });
}

export interface MountedDom {
  readonly happyWindow: Window;
  readonly container: HTMLElement;
  render(node: ReactNode): void;
  query(selector: string): HTMLElement | null;
  queryAll(selector: string): HTMLElement[];
  queryButton(testId: string): HTMLButtonElement | null;
  clickButton(testId: string): void;
  clickSelector(selector: string): void;
  clickText(tag: string, text: string): void;
  setInputValue(selector: string, value: string): void;
  unmount(): void;
}

export function mountInDom(initialNode: ReactNode): MountedDom {
  const session = installHappyDomGlobals();
  const { happyWindow } = session;

  let root: Root | null = null;
  let container: ReturnType<Window["document"]["createElement"]>;
  try {
    container = happyWindow.document.createElement("div");
    happyWindow.document.body.appendChild(container);
    act(() => {
      root = createRoot(container as unknown as Element);
      root.render(initialNode);
    });
  } catch (err) {
    try {
      act(() => {
        root?.unmount();
      });
    } finally {
      session.restore();
    }
    throw err;
  }

  const queryButton = (testId: string): HTMLButtonElement | null => {
    const selector = `button[data-testid="${testId}"]`;
    // Search container first, then document.body for React portals (e.g. DamageAssignmentPanel).
    return (container.querySelector(selector) ??
      happyWindow.document.body.querySelector(selector)) as unknown as HTMLButtonElement | null;
  };

  return {
    happyWindow,
    container: container as unknown as HTMLElement,
    render(node: ReactNode) {
      act(() => {
        root?.render(node);
      });
    },
    query(selector: string): HTMLElement | null {
      return container.querySelector(selector) as unknown as HTMLElement | null;
    },
    queryAll(selector: string): HTMLElement[] {
      return Array.from(container.querySelectorAll(selector)) as unknown as HTMLElement[];
    },
    queryButton,
    clickButton(testId: string) {
      const btn = queryButton(testId);
      expect(btn).not.toBeNull();
      expect(btn?.disabled).toBe(false);
      act(() => {
        btn?.click();
      });
    },
    clickSelector(selector: string) {
      const btn = container.querySelector(selector) as unknown as HTMLButtonElement | null;
      expect(btn).not.toBeNull();
      act(() => {
        btn?.click();
      });
    },
    clickText(tag: string, text: string) {
      const els = Array.from(container.querySelectorAll(tag)) as unknown as HTMLElement[];
      const match = els.find((el) => el.textContent?.trim() === text);
      if (!match) {
        throw new Error(`Could not find <${tag}> with exact text "${text}"`);
      }
      act(() => {
        match.click();
      });
    },
    setInputValue(selector: string, value: string) {
      const input = container.querySelector(selector) as
        | (HTMLInputElement & { attachEvent?: () => void; detachEvent?: () => void })
        | null;
      if (!input) {
        throw new Error(`Could not find input "${selector}"`);
      }
      // React evaluates `isEventSupported("input")` at import time; when happy-dom is mounted
      // per-test after react-dom loads, React falls back to the focusin/keyup polyfill.
      input.attachEvent ??= () => {};
      input.detachEvent ??= () => {};
      const setter = Object.getOwnPropertyDescriptor(
        happyWindow.HTMLInputElement.prototype,
        "value"
      )?.set;
      act(() => {
        input.dispatchEvent(
          new happyWindow.Event("focusin", { bubbles: true }) as unknown as Event
        );
        setter?.call(input, value);
        input.dispatchEvent(
          new happyWindow.Event("input", { bubbles: true }) as unknown as Event
        );
        input.dispatchEvent(
          new happyWindow.Event("keyup", { bubbles: true }) as unknown as Event
        );
        input.dispatchEvent(
          new happyWindow.Event("focusout", { bubbles: true }) as unknown as Event
        );
      });
    },
    unmount() {
      try {
        act(() => {
          root?.unmount();
        });
      } finally {
        session.restore();
      }
    },
  };
}
