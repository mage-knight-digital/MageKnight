import { useContext, type ReactNode } from "react";
import type { GameConfig } from "@mage-knight/shared";
import { GameContext, type GameContextValue } from "../../src/contexts/GameContext";
import { GameProvider, type OnlineSessionParams } from "../../src/contexts/GameProvider";
import type { ClientMessage } from "../../src/rust";
import { mountInDom, type MountedDom } from "./domTestHarness";
import { installFakeWebSocket, type FakeSocketContext } from "./fakeWebSocketHarness";

export interface GameProviderHarnessOptions {
  readonly gameConfig?: GameConfig;
  readonly onlineSession?: OnlineSessionParams;
  readonly seed?: number;
  readonly reconnectBaseDelayMs?: number;
  readonly onExitLocal?: () => void;
  readonly onInvalidOnlineSession?: (gameId: string) => void;
  readonly devEnabled?: boolean;
  readonly initialReadyState?: number;
  readonly autoHello?: boolean;
  readonly onConnect?: (ctx: FakeSocketContext) => void;
  readonly onClientMessage?: (msg: ClientMessage, ctx: FakeSocketContext) => void;
  readonly children: ReactNode;
}

export function mountGameProviderHarness(options: GameProviderHarnessOptions) {
  let latestCtx: GameContextValue | null = null;

  function ContextSpy({ children }: { readonly children: ReactNode }) {
    latestCtx = useContext(GameContext);
    return <>{children}</>;
  }

  const wsHarness = installFakeWebSocket({
    initialReadyState: options.initialReadyState,
    autoHello: options.autoHello,
    onConnect: options.onConnect,
    onClientMessage: options.onClientMessage,
  });

  let dom: MountedDom | null = null;
  const dispose = (): void => {
    try {
      dom?.unmount();
    } finally {
      wsHarness.restore();
    }
  };

  try {
    dom = mountInDom(
      <GameProvider
        serverUrl="ws://localhost:3030/ws"
        gameConfig={options.gameConfig}
        onlineSession={options.onlineSession}
        seed={options.seed}
        reconnectBaseDelayMs={options.reconnectBaseDelayMs ?? 1}
        onExitLocal={options.onExitLocal}
        onInvalidOnlineSession={options.onInvalidOnlineSession}
        devEnabled={options.devEnabled}
      >
        <ContextSpy>{options.children}</ContextSpy>
      </GameProvider>
    );
  } catch (err) {
    dispose();
    throw err;
  }

  return {
    dom,
    sockets: wsHarness.sockets,
    sentFrames: wsHarness.sentFrames,
    getCtx: () => latestCtx,
    dispose,
  };
}
