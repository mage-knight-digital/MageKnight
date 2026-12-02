import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import {
  CLIENT_MESSAGE_ACTION,
  NETWORK_PROTOCOL_VERSION,
  PROTOCOL_PARSE_ERROR_INVALID_PAYLOAD,
  PROTOCOL_PARSE_ERROR_UNSUPPORTED_VERSION,
  SERVER_MESSAGE_STATE_UPDATE,
  networkProtocolSchemasV1,
  parseClientMessage,
  parseServerMessage,
} from "../src/networkProtocol.js";
import { END_TURN_ACTION, RESOLVE_CARD_END_TURN_EFFECT_ACTION } from "../src/actions.js";

const TEST_DIR = dirname(fileURLToPath(import.meta.url));

describe("network protocol parser", () => {
  it("parses valid action messages", () => {
    const parsed = parseClientMessage({
      protocolVersion: NETWORK_PROTOCOL_VERSION,
      type: CLIENT_MESSAGE_ACTION,
      action: {
        type: END_TURN_ACTION,
      },
    });

    expect(parsed.ok).toBe(true);
  });

  it("rejects action messages with missing action type", () => {
    const parsed = parseClientMessage({
      protocolVersion: NETWORK_PROTOCOL_VERSION,
      type: CLIENT_MESSAGE_ACTION,
      action: {},
    });

    expect(parsed.ok).toBe(false);
    if (!parsed.ok) {
      expect(parsed.error.code).toBe(PROTOCOL_PARSE_ERROR_INVALID_PAYLOAD);
    }
  });

  it("rejects unknown action types", () => {
    const parsed = parseClientMessage({
      protocolVersion: NETWORK_PROTOCOL_VERSION,
      type: CLIENT_MESSAGE_ACTION,
      action: { type: "BOGUS_ACTION" },
    });

    expect(parsed.ok).toBe(false);
    if (!parsed.ok) {
      expect(parsed.error.code).toBe(PROTOCOL_PARSE_ERROR_INVALID_PAYLOAD);
      expect(parsed.error.message).toContain("Unknown action type");
    }
  });

  it("rejects unsupported protocol versions", () => {
    const parsed = parseClientMessage({
      protocolVersion: "9.9.9",
      type: CLIENT_MESSAGE_ACTION,
      action: { type: END_TURN_ACTION },
    });

    expect(parsed.ok).toBe(false);
    if (!parsed.ok) {
      expect(parsed.error.code).toBe(PROTOCOL_PARSE_ERROR_UNSUPPORTED_VERSION);
    }
  });

  it("parses valid server state updates", () => {
    const parsed = parseServerMessage({
      protocolVersion: NETWORK_PROTOCOL_VERSION,
      type: SERVER_MESSAGE_STATE_UPDATE,
      events: [],
      state: {},
    });

    expect(parsed.ok).toBe(true);
  });
});

describe("network protocol schemas", () => {
  it("matches committed generated schema artifacts", () => {
    const schemaDir = join(TEST_DIR, "..", "schemas", "network-protocol", "v1");
    const clientSchema = JSON.parse(
      readFileSync(join(schemaDir, "client-to-server.schema.json"), "utf8")
    ) as unknown;
    const serverSchema = JSON.parse(
      readFileSync(join(schemaDir, "server-to-client.schema.json"), "utf8")
    ) as unknown;

    expect(clientSchema).toEqual(networkProtocolSchemasV1.clientToServerSchema);
    expect(serverSchema).toEqual(networkProtocolSchemasV1.serverToClientSchema);
  });
});


describe("card end-turn protocol compatibility", () => {
  it("uses a new version and rejects the previous wire contract", () => {
    expect(NETWORK_PROTOCOL_VERSION).toBe("1.2.9");
    const action = { type: RESOLVE_CARD_END_TURN_EFFECT_ACTION, decision: { type: "accept" } };
    expect(parseClientMessage({ protocolVersion: NETWORK_PROTOCOL_VERSION, type: CLIENT_MESSAGE_ACTION, action }).ok).toBe(true);
    const old = parseClientMessage({ protocolVersion: "1.2.8", type: CLIENT_MESSAGE_ACTION, action });
    expect(old.ok).toBe(false);
    if (!old.ok) expect(old.error.code).toBe(PROTOCOL_PARSE_ERROR_UNSUPPORTED_VERSION);
  });
});
