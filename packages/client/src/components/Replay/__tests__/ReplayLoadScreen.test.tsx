import { describe, expect, it } from "bun:test";
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { createMinimalState } from "../../../../__tests__/helpers/clientStateFixtures";
import {
  installHappyDomGlobals,
  mountInDom,
} from "../../../../__tests__/helpers/domTestHarness";
import { ReplayLoadScreen } from "../ReplayLoadScreen";

function createDeferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

const VALID_ARTIFACT_PAYLOAD = {
  artifact_version: 2,
  run: { seed: 42, steps: 1, outcome: "finished" },
  messageLog: [
    {
      player_id: "player_0",
      message_type: "state_update",
      payload: {
        state: createMinimalState(),
      },
    },
  ],
};

describe("ReplayLoadScreen war-table archive & Main Menu navigation (Wave 1)", () => {
  it("invokes onBackToMenu when clicking Main Menu", async () => {
    const originalFetch = globalThis.fetch;
    globalThis.fetch = (async () =>
      new Response(JSON.stringify([]), { status: 200 })) as unknown as typeof fetch;

    let backClicks = 0;
    const mounted = mountInDom(
      <ReplayLoadScreen
        onLoad={() => {}}
        onBackToMenu={() => {
          backClicks += 1;
        }}
      />,
    );
    try {
      await act(async () => {
        await Promise.resolve();
        await Promise.resolve();
      });
      const btn = mounted.query(".replay-load-screen__back-button") as HTMLButtonElement | null;
      expect(btn).not.toBeNull();
      expect(btn?.textContent?.trim()).toBe("Main Menu");
      mounted.clickSelector(".replay-load-screen__back-button");
      expect(backClicks).toBe(1);
    } finally {
      mounted.unmount();
      globalThis.fetch = originalFetch;
    }
  });

  it("invalidates a pending server artifact load when resetting the selected artifact", async () => {
    const originalFetch = globalThis.fetch;
    const deferredArtifact = createDeferred<Response>();

    globalThis.fetch = ((input: RequestInfo | URL) => {
      const url = String(input);
      if (url === "/__artifacts") {
        return Promise.resolve(
          new Response(
            JSON.stringify([
              {
                path: "run.json",
                name: "run.json",
                dir: 0,
                size: 128,
                mtime: "2026-01-01T00:00:00Z",
              },
            ]),
            { status: 200 },
          ),
        );
      }
      return deferredArtifact.promise;
    }) as unknown as typeof fetch;

    const mounted = mountInDom(<ReplayLoadScreen onLoad={() => {}} onBackToMenu={() => {}} />);
    try {
      await act(async () => {
        await Promise.resolve();
        await Promise.resolve();
      });

      // Trigger server load (stays pending)
      mounted.clickSelector(".replay-load-screen__load-button");
      expect(mounted.query(".replay-load-screen__load-button")?.textContent).toContain("Loading");

      // Load a local artifact synchronously via FileReader mock while server request is in flight
      const originalFileReader = globalThis.FileReader;
      class MockFileReader {
        result: string | null = null;
        onload: (() => void) | null = null;
        readAsText() {
          this.result = JSON.stringify(VALID_ARTIFACT_PAYLOAD);
          this.onload?.();
        }
      }
      globalThis.FileReader = MockFileReader as unknown as typeof FileReader;
      try {
        const input = mounted.query(".replay-load-screen__file-input") as HTMLInputElement;
        expect(input).not.toBeNull();
        Object.defineProperty(input, "files", {
          configurable: true,
          value: [{ name: "local.json" }],
        });
        act(() => {
          input.dispatchEvent(
            new mounted.happyWindow.Event("change", { bubbles: true }) as unknown as Event,
          );
        });
      } finally {
        globalThis.FileReader = originalFileReader;
      }

      // Reset artifact while earlier server request is still pending
      expect(mounted.query(".replay-load-screen__secondary-button")).not.toBeNull();
      mounted.clickSelector(".replay-load-screen__secondary-button");
      expect(mounted.query(".replay-load-screen__metadata")).toBeNull();

      // Now resolve the stale server request — reset state must remain cleared
      await act(async () => {
        deferredArtifact.resolve(
          new Response(JSON.stringify(VALID_ARTIFACT_PAYLOAD), { status: 200 }),
        );
        await Promise.resolve();
        await Promise.resolve();
      });

      expect(mounted.query(".replay-load-screen__metadata")).toBeNull();
      expect(mounted.query(".replay-load-screen__file-input")).not.toBeNull();
    } finally {
      mounted.unmount();
      globalThis.fetch = originalFetch;
    }
  });

  it("exits Replay mode in App, strips mode=replay while preserving serverUrl, and returns to Main Menu", async () => {
    const originalFetch = globalThis.fetch;
    globalThis.fetch = (async () =>
      new Response(JSON.stringify([]), { status: 200 })) as unknown as typeof fetch;

    const session = installHappyDomGlobals({
      url: "http://localhost/?serverUrl=ws%3A%2F%2Flocalhost%3A3031%2Fws&mode=replay",
    });
    let root: Root | null = null;
    try {
      const container = session.happyWindow.document.createElement("div");
      session.happyWindow.document.body.appendChild(container);
      const { App } = await import("../../../App");
      act(() => {
        root = createRoot(container as unknown as Element);
        root.render(<App />);
      });
      await act(async () => {
        // App mounts ReplayModeShell behind React.lazy; await the dynamic import
        // explicitly so Suspense never races React's act() flush on cold/slow I/O.
        await import("../ReplayModeShell");
        await Promise.resolve();
        await Promise.resolve();
      });

      const backBtn = container.querySelector(
        ".replay-load-screen__back-button",
      ) as HTMLButtonElement | null;
      expect(backBtn).not.toBeNull();

      act(() => {
        backBtn?.click();
      });

      expect(session.happyWindow.location.search).toBe(
        "?serverUrl=ws%3A%2F%2Flocalhost%3A3031%2Fws",
      );
      expect(container.querySelector(".replay-load-screen")).toBeNull();
      expect(container.querySelector(".setup-menu")).not.toBeNull();
    } finally {
      act(() => {
        root?.unmount();
      });
      session.restore();
      globalThis.fetch = originalFetch;
    }
  });
});
