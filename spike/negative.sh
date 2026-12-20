#!/usr/bin/env bash
set -euo pipefail
: "${ASSET_ROOT:?}" "${OUT:?}"
check_failure() {
  local name=$1 status=0
  shift
  "$@" >"$OUT/$name.log" 2>&1 || status=$?
  echo "$name exit=$status" >>"$OUT/$name.log"
  cat "$OUT/$name.log"
  [[ $status == 1 ]]
}

# Use a private copy to avoid poisoning the Actions cache.
bad=$(mktemp -d)
cp "$ASSET_ROOT/atlas.json" "$bad/"
printf X >>"$bad/atlas.json"
check_failure checksum node spike/assets.mjs verify "$bad"
grep -Fq 'atlas.json: SHA-256 checksum mismatch' "$OUT/checksum.log"

OMIT_ASSET=$(node -p 'const aa = require(require("node:path").resolve(process.env.ASSET_ROOT, "atlas.json")).sheets.advanced_actions; (aa.parts && aa.parts[0] ? aa.parts[0].file : aa.file)')
CLIENT_PORT=4174 OMIT_ASSET="$OMIT_ASSET" bun spike/serve.ts &
fault=$!
trap 'kill "$fault"' EXIT
curl -fsS --retry 8 --retry-connrefused --retry-delay 1 http://127.0.0.1:4174/ -o /dev/null
check_failure missing node spike/run.mjs missing
grep -Fq "HTTP 404 http://127.0.0.1:4174/assets/$OMIT_ASSET" "$OUT/missing.log"
grep -Fq 'Failed to warm sprite sheets:' "$OUT/missing.log"
check_failure gl node spike/run.mjs gl
grep -Fq 'error: 1281' "$OUT/gl.log"
grep -Eq 'WebGL: INVALID_VALUE|GL_INVALID_VALUE' "$OUT/gl.log"
grep -Fxq 'webglcontextlost' "$OUT/gl.log"
