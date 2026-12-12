type RuntimeImportMeta = ImportMeta & {
  env?: {
    VITE_RUST_SERVER_URL?: string;
  };
};

function isLocalHostname(hostname: string): boolean {
  return hostname === "localhost" || hostname === "127.0.0.1" || hostname === "::1";
}

function httpToWsProtocol(protocol: string): string {
  if (protocol === "https:") return "wss:";
  if (protocol === "http:") return "ws:";
  return protocol;
}

function parseWsUrl(wsServerUrl: string): URL {
  try {
    const parsed = new URL(wsServerUrl);
    parsed.protocol = httpToWsProtocol(parsed.protocol);
    return parsed;
  } catch (err) {
    const baseHref = globalThis.location?.href;
    if (!baseHref) {
      throw err;
    }
    const parsed = new URL(wsServerUrl, baseHref);
    parsed.protocol = httpToWsProtocol(parsed.protocol);
    return parsed;
  }
}

function appendWsQueryParams(
  wsServerUrl: string,
  params: Readonly<Record<string, string>>
): string {
  const parsed = parseWsUrl(wsServerUrl);
  for (const [key, value] of Object.entries(params)) {
    parsed.searchParams.set(key, value);
  }
  return parsed.toString();
}

function getDefaultRustServerUrl(location: Location): string {
  if (isLocalHostname(location.hostname)) {
    return `ws://${location.hostname}:3030/ws`;
  }

  const websocketProtocol = httpToWsProtocol(location.protocol);
  const apiHostname = location.hostname.startsWith("play.")
    ? `api.${location.hostname.slice("play.".length)}`
    : location.hostname;

  return `${websocketProtocol}//${apiHostname}/ws`;
}

export function getRuntimeRustServerUrl(searchParams: URLSearchParams, location: Location = window.location): string {
  const queryOverride = searchParams.get("serverUrl");
  if (queryOverride) return queryOverride;

  const envOverride = (import.meta as RuntimeImportMeta).env?.VITE_RUST_SERVER_URL?.trim();
  if (envOverride) return envOverride;

  return getDefaultRustServerUrl(location);
}

/**
 * Convert a WebSocket `mk-server` URL (e.g. `ws://localhost:3030/ws`) into its
 * base HTTP URL (e.g. `http://localhost:3030`) for room bootstrap endpoints.
 */
export function getRustServerHttpUrl(wsServerUrl: string): string {
  const parsed = new URL(wsServerUrl);
  if (parsed.protocol === "wss:") {
    parsed.protocol = "https:";
  } else if (parsed.protocol === "ws:") {
    parsed.protocol = "http:";
  }
  parsed.search = "";
  parsed.hash = "";
  const strippedPath = parsed.pathname.replace(/\/ws\/?$/, "");
  parsed.pathname = strippedPath || "/";
  const formatted = parsed.toString();
  return formatted.endsWith("/") ? formatted.slice(0, -1) : formatted;
}

/**
 * Append `gameId` and `sessionToken` query parameters to a WebSocket URL for
 * automatic room attachment on connect.
 */
export function buildOnlineWsUrl(wsServerUrl: string, gameId: string, sessionToken: string): string {
  return appendWsQueryParams(wsServerUrl, { gameId, sessionToken });
}

/**
 * Resolve absolute or relative WebSocket URLs and append the `protocolVersion`
 * query parameter for `mk-server` handshake validation.
 */
export function buildVersionedWsUrl(
  wsServerUrl: string,
  queryParam: string,
  protocolVersion: number
): string {
  return appendWsQueryParams(wsServerUrl, { [queryParam]: String(protocolVersion) });
}
