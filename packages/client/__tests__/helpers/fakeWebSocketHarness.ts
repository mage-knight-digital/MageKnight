import { act } from "react";
import type { ClientMessage, ServerMessage } from "../../src/rust";

export interface FakeSocketContext {
  readonly connectionIndex: number;
  readonly url: string;
  open(): void;
  deliver(msg: ServerMessage): void;
  deliverImmediate(msg: ServerMessage): void;
  closeFromServer(code?: number, reason?: string): void;
}

export interface FakeSocketInstance {
  readonly connectionIndex: number;
  readonly url: string;
  readonly ctx: FakeSocketContext;
  open(): void;
  closeFromServer(code?: number, reason?: string): void;
}

export function installFakeWebSocket(options: {
  readonly initialReadyState?: number;
  readonly onConnect?: (ctx: FakeSocketContext) => void;
  readonly onClientMessage?: (msg: ClientMessage, ctx: FakeSocketContext) => void;
}) {
  const sentFrames: ClientMessage[] = [];
  const sockets: FakeSocketInstance[] = [];
  let connectionSeq = 0;

  class FakeWebSocket {
    static readonly CONNECTING = 0;
    static readonly OPEN = 1;
    static readonly CLOSED = 3;

    readyState = options.initialReadyState ?? FakeWebSocket.CONNECTING;
    onopen: (() => void) | null = null;
    onmessage: ((event: { data: string }) => void) | null = null;
    onclose: ((event: { code: number; reason: string }) => void) | null = null;
    onerror: (() => void) | null = null;

    readonly connectionIndex: number;
    readonly url: string;
    readonly ctx: FakeSocketContext;

    constructor(url: string) {
      this.connectionIndex = ++connectionSeq;
      this.url = url;
      this.ctx = {
        connectionIndex: this.connectionIndex,
        url,
        open: () => this.open(),
        deliver: (msg: ServerMessage) => {
          act(() => {
            this.onmessage?.({ data: JSON.stringify(msg) });
          });
        },
        deliverImmediate: (msg: ServerMessage) => {
          this.onmessage?.({ data: JSON.stringify(msg) });
        },
        closeFromServer: (code = 1006, reason = "") => {
          if (this.readyState === FakeWebSocket.CLOSED) return;
          this.readyState = FakeWebSocket.CLOSED;
          act(() => {
            this.onclose?.({ code, reason });
          });
        },
      };
      sockets.push(this);
      options.onConnect?.(this.ctx);
    }

    open(): void {
      this.readyState = FakeWebSocket.OPEN;
      act(() => {
        this.onopen?.();
      });
    }

    closeFromServer(code = 1006, reason = ""): void {
      this.ctx.closeFromServer(code, reason);
    }

    send(raw: string): void {
      const parsed = JSON.parse(raw) as ClientMessage;
      sentFrames.push(parsed);
      options.onClientMessage?.(parsed, this.ctx);
    }

    close(): void {
      this.readyState = FakeWebSocket.CLOSED;
    }
  }

  const originalWebSocket = globalThis.WebSocket;
  (globalThis as unknown as { WebSocket: unknown }).WebSocket = FakeWebSocket;

  return {
    sockets,
    sentFrames,
    restore(): void {
      (globalThis as unknown as { WebSocket: unknown }).WebSocket = originalWebSocket;
    },
  };
}
