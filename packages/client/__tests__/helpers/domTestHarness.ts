import { expect } from "bun:test";
import { act, type ReactNode } from "react";
import { createRoot, type Root } from "react-dom/client";
import { Window } from "happy-dom";

export interface MountedDom {
  readonly happyWindow: Window;
  readonly container: HTMLElement;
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
  const happyWindow = new Window();
  const prevGlobals = {
    window: globalThis.window,
    document: globalThis.document,
    navigator: globalThis.navigator,
    HTMLElement: globalThis.HTMLElement,
    HTMLInputElement: globalThis.HTMLInputElement,
    HTMLAnchorElement: globalThis.HTMLAnchorElement,
    Node: globalThis.Node,
    Event: globalThis.Event,
    KeyboardEvent: globalThis.KeyboardEvent,
    Blob: globalThis.Blob,
    URL: globalThis.URL,
    IS_REACT_ACT_ENVIRONMENT: (globalThis as Record<string, unknown>)["IS_REACT_ACT_ENVIRONMENT"],
  };

  Object.assign(globalThis, {
    window: happyWindow,
    document: happyWindow.document,
    navigator: happyWindow.navigator,
    HTMLElement: happyWindow.HTMLElement,
    HTMLInputElement: happyWindow.HTMLInputElement,
    HTMLAnchorElement: happyWindow.HTMLAnchorElement,
    Node: happyWindow.Node,
    Event: happyWindow.Event,
    KeyboardEvent: happyWindow.KeyboardEvent,
    Blob: happyWindow.Blob,
    URL: happyWindow.URL,
    IS_REACT_ACT_ENVIRONMENT: true,
  });

  const restoreGlobals = (): void => {
    try {
      void happyWindow.close();
    } finally {
      Object.assign(globalThis, prevGlobals);
    }
  };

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
      restoreGlobals();
    }
    throw err;
  }

  return {
    happyWindow,
    container: container as unknown as HTMLElement,
    query(selector: string): HTMLElement | null {
      return container.querySelector(selector) as unknown as HTMLElement | null;
    },
    queryAll(selector: string): HTMLElement[] {
      return Array.from(container.querySelectorAll(selector)) as unknown as HTMLElement[];
    },
    queryButton(testId: string): HTMLButtonElement | null {
      return container.querySelector(
        `button[data-testid="${testId}"]`
      ) as unknown as HTMLButtonElement | null;
    },
    clickButton(testId: string) {
      const btn = container.querySelector(
        `button[data-testid="${testId}"]`
      ) as unknown as HTMLButtonElement | null;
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
        restoreGlobals();
      }
    },
  };
}
