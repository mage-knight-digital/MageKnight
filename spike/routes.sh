#!/usr/bin/env bash
set -euo pipefail

base="http://127.0.0.1:${CLIENT_PORT:-4173}"
check_route() {
  local result
  result=$(curl --path-as-is --silent --show-error --max-time 5 --output /dev/null \
    --write-out '%{http_code} %{content_type}' "$base$1")
  echo "GET $1 -> $result"
  [[ $result =~ ^($2)\ $3 ]]
}

check_route / 200 text/html
check_route /game/TEST123 200 text/html
check_route /assets/atlas.json 200 application/json
check_route /assets/nonexistent.jpg 404 text/plain
check_route /assets/../index.html '403|404' text/plain
check_route /assets/%2e%2e/game/TEST123 '403|404' text/plain
check_route /assets/..%2Findex.html '403|404' text/plain
