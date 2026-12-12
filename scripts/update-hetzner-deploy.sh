#!/usr/bin/env bash
set -euo pipefail

if [ "$#" -ne 1 ] || [ -z "${1:-}" ]; then
  echo "Usage: $0 <ssh-target>" >&2
  exit 1
fi

SSH_TARGET="$1"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
COMPOSE_SRC="$REPO_ROOT/terraform/modules/hetzner_app/files/docker-compose.yml"
DEPLOY_SRC="$REPO_ROOT/terraform/modules/hetzner_app/files/mage-knight-deploy.sh"

if [ ! -f "$COMPOSE_SRC" ] || [ ! -f "$DEPLOY_SRC" ]; then
  echo "Missing Hetzner deploy module files under terraform/modules/hetzner_app/files/" >&2
  exit 1
fi

DEPLOY_DIR="${DEPLOY_DIR:-/opt/mage-knight}"
DEPLOY_BIN="${DEPLOY_BIN:-/usr/local/bin/mage-knight-deploy}"
SSH_CMD="${SSH_CMD:-ssh}"
SCP_CMD="${SCP_CMD:-scp}"

REMOTE_STAGE_DIR="$("$SSH_CMD" "$SSH_TARGET" "mktemp -d /tmp/mage-knight-migrate.XXXXXX")"
if [ -z "$REMOTE_STAGE_DIR" ]; then
  echo "Failed to create remote staging directory" >&2
  exit 1
fi
REMOTE_COMPOSE_STAGE="$REMOTE_STAGE_DIR/docker-compose.yml"
REMOTE_DEPLOY_STAGE="$REMOTE_STAGE_DIR/mage-knight-deploy.sh"

"$SCP_CMD" "$COMPOSE_SRC" "${SSH_TARGET}:${REMOTE_COMPOSE_STAGE}"
"$SCP_CMD" "$DEPLOY_SRC" "${SSH_TARGET}:${REMOTE_DEPLOY_STAGE}"

"$SSH_CMD" "$SSH_TARGET" "DEPLOY_DIR='$DEPLOY_DIR' DEPLOY_BIN='$DEPLOY_BIN' REMOTE_STAGE_DIR='$REMOTE_STAGE_DIR' REMOTE_COMPOSE_STAGE='$REMOTE_COMPOSE_STAGE' REMOTE_DEPLOY_STAGE='$REMOTE_DEPLOY_STAGE' bash -s" <<'REMOTE_EOF'
set -euo pipefail

cleanup() {
  rm -rf "$REMOTE_STAGE_DIR"
}
trap cleanup EXIT

ENV_FILE="$DEPLOY_DIR/.env"
COMPOSE_FILE="$DEPLOY_DIR/docker-compose.yml"

if [ ! -f "$ENV_FILE" ]; then
  echo "Missing existing env file: $ENV_FILE" >&2
  exit 1
fi

# Source without `set -a` so legacy values are not exported into mage-knight-deploy.
# shellcheck disable=SC1090
. "$ENV_FILE"

strip_image_tag() {
  local img="$1"
  local last_part="${img##*/}"
  if [[ "$last_part" == *:* ]]; then
    printf '%s\n' "${img%:*}"
  else
    printf '%s\n' "$img"
  fi
}

server_repo="${SERVER_REPO:-}"
if [ -z "$server_repo" ]; then
  if [ -n "${SERVER_IMAGE:-}" ]; then
    server_repo="$(strip_image_tag "$SERVER_IMAGE")"
  else
    server_repo="ghcr.io/mage-knight-digital/mk-server"
  fi
fi

client_repo="${CLIENT_REPO:-}"
if [ -z "$client_repo" ]; then
  if [ -n "${CLIENT_IMAGE:-}" ]; then
    client_repo="$(strip_image_tag "$CLIENT_IMAGE")"
  else
    client_repo="ghcr.io/mage-knight-digital/mk-client"
  fi
fi

ghcr_token="${GHCR_TOKEN:-}"
if [ -z "$ghcr_token" ] && [ -f "$DEPLOY_BIN" ]; then
  embedded_line="$(grep -E '^GHCR_TOKEN=' "$DEPLOY_BIN" | head -n 1 || true)"
  if [ -n "$embedded_line" ]; then
    ghcr_token="${embedded_line#GHCR_TOKEN=}"
    ghcr_token="${ghcr_token%\"}"
    ghcr_token="${ghcr_token#\"}"
    ghcr_token="${ghcr_token%\'}"
    ghcr_token="${ghcr_token#\'}"
  fi
fi

tmp_env="$(mktemp "$DEPLOY_DIR/.env.migrate.XXXXXX")"
chmod 600 "$tmp_env"
grep -v -E '^(SERVER_REPO|CLIENT_REPO|GHCR_TOKEN)=' "$ENV_FILE" >"$tmp_env" || true
{
  printf 'SERVER_REPO=%s\n' "$server_repo"
  printf 'CLIENT_REPO=%s\n' "$client_repo"
  if [ -n "$ghcr_token" ]; then
    printf 'GHCR_TOKEN=%s\n' "$ghcr_token"
  fi
} >>"$tmp_env"
mv "$tmp_env" "$ENV_FILE"

chmod 644 "$REMOTE_COMPOSE_STAGE"
mv "$REMOTE_COMPOSE_STAGE" "$COMPOSE_FILE"

chmod 755 "$REMOTE_DEPLOY_STAGE"
mv "$REMOTE_DEPLOY_STAGE" "$DEPLOY_BIN"

unset SERVER_IMAGE CLIENT_IMAGE DEPLOYED_SHA
DEPLOY_DIR="$DEPLOY_DIR" "$DEPLOY_BIN"
REMOTE_EOF
