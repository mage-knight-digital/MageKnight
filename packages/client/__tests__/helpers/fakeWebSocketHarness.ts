import { act } from "react";
import {
  PROTOCOL_VERSION,
  SERVER_MSG_HELLO,
  type ClientMessage,
  type ServerMessage,
} from "../../src/rust";

export interface FakeSocketContext {
  readonly connectionIndex: number;
  readonly url: string;
  open(): void;
  deliver(msg: ServerMessage): void;
  deliverImmediate(msg: ServerMessage): void;
  deliverRaw(data: unknown): void;
  closeFromServer(code?: number, reason?: string): void;
}

export function installFakeWebSocket(options: {
  readonly initialReadyState?: number;
  readonly autoHello?: boolean;
  readonly onConnect?: (ctx: FakeSocketContext) => void;
  readonly onClientMessage?: (msg: ClientMessage, ctx: FakeSocketContext) => void;
}) {
  const sentFrames: ClientMessage[] = [];
  const sentRawFrames: string[] = [];
  const sockets: FakeSocketContext[] = [];
  let connectionSeq = 0;

  class FakeWebSocket {
    static readonly CONNECTING = 0;
    static readonly OPEN = 1;
    static readonly CLOSED = 3;

    readyState = options.initialReadyState ?? FakeWebSocket.CONNECTING;
    onopen: (() => void) | null = null;
    onmessage: ((event: { data: unknown }) => void) | null = null;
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
        deliverRaw: (data: unknown) => {
          this.onmessage?.({ data });
        },
        closeFromServer: (code = 1006, reason = "") => {
          if (this.readyState === FakeWebSocket.CLOSED) return;
          this.readyState = FakeWebSocket.CLOSED;
          act(() => {
            this.onclose?.({ code, reason });
          });
        },
      };
      sockets.push(this.ctx);
      options.onConnect?.(this.ctx);
    }

    open(): void {
      this.readyState = FakeWebSocket.OPEN;
      act(() => {
        this.onopen?.();
        if (options.autoHello !== false) {
          this.onmessage?.({
            data: JSON.stringify({
              type: SERVER_MSG_HELLO,
              protocolVersion: PROTOCOL_VERSION,
            }),
          });
        }
      });
    }

    closeFromServer(code = 1006, reason = ""): void {
      this.ctx.closeFromServer(code, reason);
    }

    send(raw: string): void {
      sentRawFrames.push(raw);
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
    sentRawFrames,
    restore(): void {
      (globalThis as unknown as { WebSocket: unknown }).WebSocket = originalWebSocket;
    },
  };
}
