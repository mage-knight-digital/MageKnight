import { describe, expect, it } from "bun:test";
import {
  appendWsQueryParams,
  buildOnlineWsUrl,
  getRuntimeRustServerUrl,
  getRustServerHttpUrl,
} from "../src/runtime/rustServerUrl";

function locationFor(url: string): Location {
  return new URL(url) as unknown as Location;
}

describe("getRuntimeRustServerUrl", () => {
  it("uses localhost for local development", () => {
    expect(
      getRuntimeRustServerUrl(new URLSearchParams(), locationFor("http://localhost:5173"))
    ).toBe("ws://localhost:3030/ws");
  });

  it("uses the api subdomain for deployed play hosts", () => {
    expect(
      getRuntimeRustServerUrl(
        new URLSearchParams(),
        locationFor("https://play.mageknightdigital.app")
      )
    ).toBe("wss://api.mageknightdigital.app/ws");
  });

  it("keeps query param overrides for explicit testing", () => {
    expect(
      getRuntimeRustServerUrl(
        new URLSearchParams("serverUrl=ws%3A%2F%2Fexample.test%2Fws"),
        locationFor("https://play.mageknightdigital.app")
      )
    ).toBe("ws://example.test/ws");
  });

  it("reads MK_RUST_SERVER_URL from import.meta.env when no query override is present", () => {
    const previous = process.env["MK_RUST_SERVER_URL"];
    try {
      process.env["MK_RUST_SERVER_URL"] = "wss://env-override.example.test/ws";
      expect(
        getRuntimeRustServerUrl(new URLSearchParams(), locationFor("http://localhost:3000"))
      ).toBe("wss://env-override.example.test/ws");
    } finally {
      if (previous === undefined) {
        delete process.env["MK_RUST_SERVER_URL"];
      } else {
        process.env["MK_RUST_SERVER_URL"] = previous;
      }
    }
  });
});

describe("getRustServerHttpUrl", () => {
  it("converts local ws:// URLs to http:// base URLs", () => {
    expect(getRustServerHttpUrl("ws://localhost:3030/ws")).toBe("http://localhost:3030");
  });

  it("converts production wss:// URLs to https:// base URLs", () => {
    expect(getRustServerHttpUrl("wss://api.mageknightdigital.app/ws")).toBe(
      "https://api.mageknightdigital.app"
    );
  });

  it("strips trailing /ws even with nested prefix paths", () => {
    expect(getRustServerHttpUrl("wss://example.test/api/ws")).toBe("https://example.test/api");
  });
});

describe("buildOnlineWsUrl", () => {
  it("appends gameId and sessionToken query parameters", () => {
    expect(buildOnlineWsUrl("ws://localhost:3030/ws", "ABC123", "tok_xyz")).toBe(
      "ws://localhost:3030/ws?gameId=ABC123&sessionToken=tok_xyz"
    );
  });
});

describe("appendWsQueryParams", () => {
  it("merges query params onto absolute ws/wss URLs", () => {
    expect(
      appendWsQueryParams("wss://api.mageknightdigital.app/ws?gameId=ROOM1", {
        protocolVersion: "1",
      })
    ).toBe("wss://api.mageknightdigital.app/ws?gameId=ROOM1&protocolVersion=1");
  });

  it("resolves relative WebSocket URLs against globalThis.location.href", () => {
    const originalLocation = globalThis.location;
    try {
      Object.defineProperty(globalThis, "location", {
        value: { href: "https://play.mageknightdigital.app/game/ABC" },
        configurable: true,
      });
      expect(appendWsQueryParams("/ws?foo=bar", { protocolVersion: "1" })).toBe(
        "wss://play.mageknightdigital.app/ws?foo=bar&protocolVersion=1"
      );

      Object.defineProperty(globalThis, "location", {
        value: { href: "http://localhost:5173/" },
        configurable: true,
      });
      expect(appendWsQueryParams("/ws", { protocolVersion: "1" })).toBe(
        "ws://localhost:5173/ws?protocolVersion=1"
      );
    } finally {
      Object.defineProperty(globalThis, "location", {
        value: originalLocation,
        configurable: true,
      });
    }
  });
});
