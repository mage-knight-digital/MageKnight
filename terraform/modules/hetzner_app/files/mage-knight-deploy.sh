#!/usr/bin/env bash
set -euo pipefail

DEPLOY_DIR="${DEPLOY_DIR:-/opt/mage-knight}"
LOCK="${LOCK:-/run/mage-knight-deploy.lock}"
LOG="${LOG:-/var/log/mage-knight-deploy.log}"
ENV_FILE="$DEPLOY_DIR/.env"
COMPOSE_FILE="$DEPLOY_DIR/docker-compose.yml"

if command -v flock >/dev/null 2>&1; then
  exec 200>"$LOCK"
  flock -n 200 || exit 0
fi

if [ ! -f "$ENV_FILE" ]; then
  echo "Missing env file: $ENV_FILE" >&2
  exit 1
fi

set -a
# shellcheck disable=SC1090
. "$ENV_FILE"
set +a

: "${SERVER_REPO:?SERVER_REPO must be set in $ENV_FILE}"
: "${CLIENT_REPO:?CLIENT_REPO must be set in $ENV_FILE}"

if [ -n "${GHCR_TOKEN:-}" ]; then
  printf '%s\n' "$GHCR_TOKEN" | docker login ghcr.io -u mage-knight-digital --password-stdin
fi

docker pull "${SERVER_REPO}:latest" >/dev/null
rev="$(docker image inspect -f '{{index .Config.Labels "org.opencontainers.image.revision"}}' "${SERVER_REPO}:latest" || true)"
if [ -z "$rev" ] || [ "$rev" = "<no value>" ]; then
  echo "Missing org.opencontainers.image.revision label on ${SERVER_REPO}:latest" >&2
  exit 1
fi

if [ "${DEPLOYED_SHA:-}" = "$rev" ]; then
  running_services="$(docker compose -f "$COMPOSE_FILE" --env-file "$ENV_FILE" ps --status running --services 2>/dev/null || true)"
  if printf '%s\n' "$running_services" | grep -qx 'mk-server' && \
     printf '%s\n' "$running_services" | grep -qx 'mk-client'; then
    exit 0
  fi
fi

target_server_image="${SERVER_REPO}:${rev}"
target_client_image="${CLIENT_REPO}:${rev}"

docker pull "$target_server_image" >/dev/null
docker pull "$target_client_image" >/dev/null

server_rev="$(docker image inspect -f '{{index .Config.Labels "org.opencontainers.image.revision"}}' "$target_server_image" || true)"
client_rev="$(docker image inspect -f '{{index .Config.Labels "org.opencontainers.image.revision"}}' "$target_client_image" || true)"
if [ "$server_rev" != "$rev" ] || [ "$client_rev" != "$rev" ]; then
  echo "Revision mismatch for ${rev}: server=${server_rev} client=${client_rev}" >&2
  exit 1
fi

tmp_env="$(mktemp "$DEPLOY_DIR/.env.tmp.XXXXXX")"
chmod 600 "$tmp_env"
grep -v -E '^(SERVER_IMAGE|CLIENT_IMAGE|DEPLOYED_SHA)=' "$ENV_FILE" >"$tmp_env" || true
{
  printf 'SERVER_IMAGE=%s\n' "$target_server_image"
  printf 'CLIENT_IMAGE=%s\n' "$target_client_image"
  printf 'DEPLOYED_SHA=%s\n' "$rev"
} >>"$tmp_env"
mv "$tmp_env" "$ENV_FILE"

docker compose -f "$COMPOSE_FILE" --env-file "$ENV_FILE" up -d --remove-orphans
mkdir -p "$(dirname "$LOG")"
echo "$(date -u +%FT%TZ) deployed $rev" >>"$LOG"
