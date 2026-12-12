#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
DEPLOY_SCRIPT="$REPO_ROOT/terraform/modules/hetzner_app/files/mage-knight-deploy.sh"
UPDATE_SCRIPT="$REPO_ROOT/scripts/update-hetzner-deploy.sh"

TMP_ROOT="$(mktemp -d)"
trap 'rm -rf "$TMP_ROOT"' EXIT

setup_mock_docker() {
  local case_dir="$1"
  mkdir -p "$case_dir/bin" "$case_dir/deploy"
  cat >"$case_dir/bin/docker" <<'MOCK_DOCKER'
#!/usr/bin/env bash
set -euo pipefail
printf '%s\n' "$*" >>"$MOCK_DOCKER_LOG"

cmd="${1:-}"
shift || true

case "$cmd" in
  login)
    cat >/dev/null || true
    exit 0
    ;;
  pull)
    img="${1:-}"
    if [ "${MOCK_FAIL_PULL_IMAGE:-}" = "$img" ]; then
      echo "mock pull failure for $img" >&2
      exit 1
    fi
    exit 0
    ;;
  image)
    sub="${1:-}"
    shift || true
    if [ "$sub" = "inspect" ]; then
      shift 2 # -f <format>
      img="${1:-}"
      case "$img" in
        "${MOCK_SERVER_REPO}:latest")
          printf '%s\n' "${MOCK_LATEST_REV:-}"
          ;;
        "${MOCK_SERVER_REPO}:"*)
          printf '%s\n' "${MOCK_SERVER_TAG_REV:-}"
          ;;
        "${MOCK_CLIENT_REPO}:"*)
          printf '%s\n' "${MOCK_CLIENT_TAG_REV:-}"
          ;;
        *)
          exit 1
          ;;
      esac
      exit 0
    fi
    ;;
  compose)
    env_file=""
    while [ "$#" -gt 0 ]; do
      case "$1" in
        -f) shift 2 ;;
        --env-file) env_file="$2"; shift 2 ;;
        *) break ;;
      esac
    done
    sub="${1:-}"
    if [ "$sub" = "ps" ]; then
      printf '%s' "${MOCK_RUNNING_SERVICES:-}"
      exit 0
    fi
    if [ "$sub" = "up" ]; then
      # F1 guard: stale SERVER_IMAGE / CLIENT_IMAGE / DEPLOYED_SHA must NEVER be exported into compose up.
      if [ -n "${SERVER_IMAGE:-}" ] || [ -n "${CLIENT_IMAGE:-}" ] || [ -n "${DEPLOYED_SHA:-}" ]; then
        echo "FAIL: compose up received exported env vars: SERVER_IMAGE=${SERVER_IMAGE:-} CLIENT_IMAGE=${CLIENT_IMAGE:-} DEPLOYED_SHA=${DEPLOYED_SHA:-}" >&2
        exit 1
      fi
      if [ -n "$env_file" ] && [ -f "$env_file" ]; then
        grep -E '^(SERVER_IMAGE|CLIENT_IMAGE)=' "$env_file" >>"$MOCK_DOCKER_LOG" || true
      fi
      if [ "${MOCK_FAIL_COMPOSE_UP:-0}" = "1" ]; then
        echo "mock compose up failure" >&2
        exit 1
      fi
      exit 0
    fi
    ;;
esac
echo "unexpected mock docker invocation: $cmd $*" >&2
exit 1
MOCK_DOCKER
  chmod +x "$case_dir/bin/docker"
}

write_base_env() {
  local deploy_dir="$1"
  local extra="${2:-}"
  cat >"$deploy_dir/.env" <<EOF
APP_DOMAIN=play.mageknightdigital.app
API_DOMAIN=api.mageknightdigital.app
SERVER_REPO=ghcr.io/mage-knight-digital/mk-server
CLIENT_REPO=ghcr.io/mage-knight-digital/mk-client
SERVER_IMAGE=ghcr.io/mage-knight-digital/mk-server:oldsha
CLIENT_IMAGE=ghcr.io/mage-knight-digital/mk-client:oldsha
${extra}
EOF
  cp "$REPO_ROOT/terraform/modules/hetzner_app/files/docker-compose.yml" "$deploy_dir/docker-compose.yml"
}

assert_no_compose_up() {
  local log_file="$1"
  if grep -q 'compose .* up ' "$log_file"; then
    echo "FAIL: docker compose up was called unexpectedly" >&2
    cat "$log_file" >&2
    exit 1
  fi
}

# 1. Edge case 5a: mk-client:<rev> pull fails -> non-zero exit, zero compose up, .env unchanged
case1="$TMP_ROOT/case1"
setup_mock_docker "$case1"
write_base_env "$case1/deploy"
: >"$case1/docker.log"
if PATH="$case1/bin:$PATH" \
  DEPLOY_DIR="$case1/deploy" \
  LOCK="$case1/deploy.lock" \
  LOG="$case1/deploy.log" \
  MOCK_DOCKER_LOG="$case1/docker.log" \
  MOCK_SERVER_REPO="ghcr.io/mage-knight-digital/mk-server" \
  MOCK_CLIENT_REPO="ghcr.io/mage-knight-digital/mk-client" \
  MOCK_LATEST_REV="sha111" \
  MOCK_SERVER_TAG_REV="sha111" \
  MOCK_CLIENT_TAG_REV="sha111" \
  MOCK_FAIL_PULL_IMAGE="ghcr.io/mage-knight-digital/mk-client:sha111" \
  bash "$DEPLOY_SCRIPT" 2>/dev/null; then
  echo "FAIL: expected failure when client pull fails" >&2
  exit 1
fi
assert_no_compose_up "$case1/docker.log"
grep -q '^SERVER_IMAGE=ghcr.io/mage-knight-digital/mk-server:oldsha$' "$case1/deploy/.env"

# 2. Edge case 5b: mk-client:<rev> carries mismatched revision label -> non-zero exit, zero compose up
case2="$TMP_ROOT/case2"
setup_mock_docker "$case2"
write_base_env "$case2/deploy"
: >"$case2/docker.log"
if PATH="$case2/bin:$PATH" \
  DEPLOY_DIR="$case2/deploy" \
  LOCK="$case2/deploy.lock" \
  LOG="$case2/deploy.log" \
  MOCK_DOCKER_LOG="$case2/docker.log" \
  MOCK_SERVER_REPO="ghcr.io/mage-knight-digital/mk-server" \
  MOCK_CLIENT_REPO="ghcr.io/mage-knight-digital/mk-client" \
  MOCK_LATEST_REV="sha222" \
  MOCK_SERVER_TAG_REV="sha222" \
  MOCK_CLIENT_TAG_REV="sha999" \
  bash "$DEPLOY_SCRIPT" 2>/dev/null; then
  echo "FAIL: expected failure when client revision label mismatches" >&2
  exit 1
fi
assert_no_compose_up "$case2/docker.log"
grep -q '^CLIENT_IMAGE=ghcr.io/mage-knight-digital/mk-client:oldsha$' "$case2/deploy/.env"

# 3. Missing revision label on :latest -> non-zero exit, zero compose up
case3="$TMP_ROOT/case3"
setup_mock_docker "$case3"
write_base_env "$case3/deploy"
: >"$case3/docker.log"
if PATH="$case3/bin:$PATH" \
  DEPLOY_DIR="$case3/deploy" \
  LOCK="$case3/deploy.lock" \
  LOG="$case3/deploy.log" \
  MOCK_DOCKER_LOG="$case3/docker.log" \
  MOCK_SERVER_REPO="ghcr.io/mage-knight-digital/mk-server" \
  MOCK_CLIENT_REPO="ghcr.io/mage-knight-digital/mk-client" \
  MOCK_LATEST_REV="" \
  bash "$DEPLOY_SCRIPT" 2>/dev/null; then
  echo "FAIL: expected failure when :latest revision label is empty" >&2
  exit 1
fi
assert_no_compose_up "$case3/docker.log"

# 4. Happy path -> does not export stale env vars, writes pinned images, runs compose up, then writes DEPLOYED_SHA
case4="$TMP_ROOT/case4"
setup_mock_docker "$case4"
write_base_env "$case4/deploy" "GHCR_TOKEN=tok_abc"
: >"$case4/docker.log"
SERVER_IMAGE="stale_exported_server" \
CLIENT_IMAGE="stale_exported_client" \
DEPLOYED_SHA="stale_exported_sha" \
PATH="$case4/bin:$PATH" \
  DEPLOY_DIR="$case4/deploy" \
  LOCK="$case4/deploy.lock" \
  LOG="$case4/deploy.log" \
  MOCK_DOCKER_LOG="$case4/docker.log" \
  MOCK_SERVER_REPO="ghcr.io/mage-knight-digital/mk-server" \
  MOCK_CLIENT_REPO="ghcr.io/mage-knight-digital/mk-client" \
  MOCK_LATEST_REV="sha444" \
  MOCK_SERVER_TAG_REV="sha444" \
  MOCK_CLIENT_TAG_REV="sha444" \
  bash "$DEPLOY_SCRIPT"

grep -q '^APP_DOMAIN=play.mageknightdigital.app$' "$case4/deploy/.env"
grep -q '^API_DOMAIN=api.mageknightdigital.app$' "$case4/deploy/.env"
grep -q '^GHCR_TOKEN=tok_abc$' "$case4/deploy/.env"
grep -q '^SERVER_IMAGE=ghcr.io/mage-knight-digital/mk-server:sha444$' "$case4/deploy/.env"
grep -q '^CLIENT_IMAGE=ghcr.io/mage-knight-digital/mk-client:sha444$' "$case4/deploy/.env"
grep -q '^DEPLOYED_SHA=sha444$' "$case4/deploy/.env"
grep -q 'compose .* up -d --remove-orphans' "$case4/docker.log"
grep -q '^SERVER_IMAGE=ghcr.io/mage-knight-digital/mk-server:sha444$' "$case4/docker.log"
grep -q '^CLIENT_IMAGE=ghcr.io/mage-knight-digital/mk-client:sha444$' "$case4/docker.log"

# 5. Idempotent no-op when DEPLOYED_SHA == rev and both services are running
: >"$case4/docker.log"
PATH="$case4/bin:$PATH" \
  DEPLOY_DIR="$case4/deploy" \
  LOCK="$case4/deploy.lock" \
  LOG="$case4/deploy.log" \
  MOCK_DOCKER_LOG="$case4/docker.log" \
  MOCK_SERVER_REPO="ghcr.io/mage-knight-digital/mk-server" \
  MOCK_CLIENT_REPO="ghcr.io/mage-knight-digital/mk-client" \
  MOCK_LATEST_REV="sha444" \
  MOCK_RUNNING_SERVICES=$'mk-server\nmk-client\n' \
  bash "$DEPLOY_SCRIPT"

assert_no_compose_up "$case4/docker.log"
if grep -q 'pull ghcr.io/mage-knight-digital/mk-server:sha444' "$case4/docker.log"; then
  echo "FAIL: should not pull immutable sha when already deployed and running" >&2
  exit 1
fi

# 6. F2: Failed compose up does NOT write DEPLOYED_SHA, and subsequent run retries compose up
case_f2="$TMP_ROOT/case_f2"
setup_mock_docker "$case_f2"
write_base_env "$case_f2/deploy" "DEPLOYED_SHA=oldsha"
: >"$case_f2/docker.log"
if PATH="$case_f2/bin:$PATH" \
  DEPLOY_DIR="$case_f2/deploy" \
  LOCK="$case_f2/deploy.lock" \
  LOG="$case_f2/deploy.log" \
  MOCK_DOCKER_LOG="$case_f2/docker.log" \
  MOCK_SERVER_REPO="ghcr.io/mage-knight-digital/mk-server" \
  MOCK_CLIENT_REPO="ghcr.io/mage-knight-digital/mk-client" \
  MOCK_LATEST_REV="sha555" \
  MOCK_SERVER_TAG_REV="sha555" \
  MOCK_CLIENT_TAG_REV="sha555" \
  MOCK_RUNNING_SERVICES=$'mk-server\nmk-client\n' \
  MOCK_FAIL_COMPOSE_UP=1 \
  bash "$DEPLOY_SCRIPT" 2>/dev/null; then
  echo "FAIL: expected failure when compose up fails" >&2
  exit 1
fi
if grep -q '^DEPLOYED_SHA=sha555$' "$case_f2/deploy/.env"; then
  echo "FAIL: DEPLOYED_SHA must not be recorded when compose up fails" >&2
  exit 1
fi

: >"$case_f2/docker.log"
PATH="$case_f2/bin:$PATH" \
  DEPLOY_DIR="$case_f2/deploy" \
  LOCK="$case_f2/deploy.lock" \
  LOG="$case_f2/deploy.log" \
  MOCK_DOCKER_LOG="$case_f2/docker.log" \
  MOCK_SERVER_REPO="ghcr.io/mage-knight-digital/mk-server" \
  MOCK_CLIENT_REPO="ghcr.io/mage-knight-digital/mk-client" \
  MOCK_LATEST_REV="sha555" \
  MOCK_SERVER_TAG_REV="sha555" \
  MOCK_CLIENT_TAG_REV="sha555" \
  MOCK_RUNNING_SERVICES=$'mk-server\nmk-client\n' \
  bash "$DEPLOY_SCRIPT"

grep -q 'compose .* up -d --remove-orphans' "$case_f2/docker.log"
grep -q '^DEPLOYED_SHA=sha555$' "$case_f2/deploy/.env"

# 7. Existing-VM migration script uses atomic mktemp staging, migrates .env without stale exports, and runs deploy
case6="$TMP_ROOT/case6"
setup_mock_docker "$case6"
mkdir -p "$case6/remote_bin"
cat >"$case6/deploy/.env" <<'EOF'
APP_DOMAIN=play.mageknightdigital.app
API_DOMAIN=api.mageknightdigital.app
SERVER_IMAGE=ghcr.io/mage-knight-digital/mk-server:latest
CLIENT_IMAGE=ghcr.io/mage-knight-digital/mk-client:latest
EOF
cat >"$case6/remote_bin/mage-knight-deploy" <<'EOF'
#!/usr/bin/env bash
GHCR_TOKEN="ghp_legacy_embedded"
echo "legacy deploy"
EOF
chmod +x "$case6/remote_bin/mage-knight-deploy"

cat >"$case6/bin/scp" <<'MOCK_SCP'
#!/usr/bin/env bash
set -euo pipefail
src="$1"
dest="${2#*:}"
cp "$src" "$dest"
MOCK_SCP
cat >"$case6/bin/ssh" <<'MOCK_SSH'
#!/usr/bin/env bash
set -euo pipefail
shift # target
cmd="$1"
printf '%s\n' "$cmd" >>"$MOCK_SSH_LOG"
bash -c "$cmd"
MOCK_SSH
chmod +x "$case6/bin/scp" "$case6/bin/ssh"
: >"$case6/docker.log"
: >"$case6/ssh.log"

PATH="$case6/bin:$PATH" \
  DEPLOY_DIR="$case6/deploy" \
  DEPLOY_BIN="$case6/remote_bin/mage-knight-deploy" \
  LOCK="$case6/deploy.lock" \
  LOG="$case6/deploy.log" \
  MOCK_DOCKER_LOG="$case6/docker.log" \
  MOCK_SSH_LOG="$case6/ssh.log" \
  MOCK_SERVER_REPO="ghcr.io/mage-knight-digital/mk-server" \
  MOCK_CLIENT_REPO="ghcr.io/mage-knight-digital/mk-client" \
  MOCK_LATEST_REV="sha666" \
  MOCK_SERVER_TAG_REV="sha666" \
  MOCK_CLIENT_TAG_REV="sha666" \
  bash "$UPDATE_SCRIPT" root@mock-vm

grep -q 'mktemp -d /tmp/mage-knight-migrate.XXXXXX' "$case6/ssh.log"
grep -q '^APP_DOMAIN=play.mageknightdigital.app$' "$case6/deploy/.env"
grep -q '^API_DOMAIN=api.mageknightdigital.app$' "$case6/deploy/.env"
grep -q '^SERVER_REPO=ghcr.io/mage-knight-digital/mk-server$' "$case6/deploy/.env"
grep -q '^CLIENT_REPO=ghcr.io/mage-knight-digital/mk-client$' "$case6/deploy/.env"
grep -q '^GHCR_TOKEN=ghp_legacy_embedded$' "$case6/deploy/.env"
grep -q '^SERVER_IMAGE=ghcr.io/mage-knight-digital/mk-server:sha666$' "$case6/deploy/.env"
grep -q '^CLIENT_IMAGE=ghcr.io/mage-knight-digital/mk-client:sha666$' "$case6/deploy/.env"
grep -q '^DEPLOYED_SHA=sha666$' "$case6/deploy/.env"
grep -q 'image: \${SERVER_IMAGE}' "$case6/deploy/docker-compose.yml"
grep -q 'compose .* up -d --remove-orphans' "$case6/docker.log"

echo "PASS: all Hetzner deploy and migration tests passed."
