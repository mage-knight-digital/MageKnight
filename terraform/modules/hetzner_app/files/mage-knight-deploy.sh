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

# Source without `set -a` and clear compose-interpolated vars from the shell
# environment so Docker Compose always reads the updated values from --env-file.
unset SERVER_IMAGE CLIENT_IMAGE DEPLOYED_SHA
# shellcheck disable=SC1090
. "$ENV_FILE"
unset SERVER_IMAGE CLIENT_IMAGE

: "${SERVER_REPO:?SERVER_REPO must be set in $ENV_FILE}"
: "${CLIENT_REPO:?CLIENT_REPO must be set in $ENV_FILE}"

write_env_file() {
  local strip_pattern="$1"
  shift
  local tmp_env
  tmp_env="$(mktemp "$DEPLOY_DIR/.env.tmp.XXXXXX")"
  chmod 600 "$tmp_env"
  grep -v -E "$strip_pattern" "$ENV_FILE" >"$tmp_env" || true
  if [ "$#" -gt 0 ]; then
    printf '%s\n' "$@" >>"$tmp_env"
  fi
  mv "$tmp_env" "$ENV_FILE"
}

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
  unset DEPLOYED_SHA
  running_services="$(docker compose -f "$COMPOSE_FILE" --env-file "$ENV_FILE" ps --status running --services 2>/dev/null || true)"
  if printf '%s\n' "$running_services" | grep -qx 'mk-server' && \
     printf '%s\n' "$running_services" | grep -qx 'mk-client'; then
    exit 0
  fi
fi
unset DEPLOYED_SHA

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

write_env_file '^(SERVER_IMAGE|CLIENT_IMAGE|DEPLOYED_SHA)=' \
  "SERVER_IMAGE=${target_server_image}" \
  "CLIENT_IMAGE=${target_client_image}"

docker compose -f "$COMPOSE_FILE" --env-file "$ENV_FILE" up -d --remove-orphans

write_env_file '^DEPLOYED_SHA=' "DEPLOYED_SHA=${rev}"
mkdir -p "$(dirname "$LOG")"
echo "$(date -u +%FT%TZ) deployed $rev" >>"$LOG"
