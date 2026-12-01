type RuntimeImportMeta = ImportMeta & {
  env?: {
    VITE_RUST_SERVER_URL?: string;
  };
};

function isLocalHostname(hostname: string): boolean {
  return hostname === "localhost" || hostname === "127.0.0.1" || hostname === "::1";
}

function getDefaultRustServerUrl(location: Location): string {
  if (isLocalHostname(location.hostname)) {
    return `ws://${location.hostname}:3030/ws`;
  }

  const websocketProtocol = location.protocol === "https:" ? "wss:" : "ws:";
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
  const parsed = new URL(wsServerUrl);
  parsed.searchParams.set("gameId", gameId);
  parsed.searchParams.set("sessionToken", sessionToken);
  return parsed.toString();
}
