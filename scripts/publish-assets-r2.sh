#!/usr/bin/env bash
set -euo pipefail

ASSETS_DIR="${ASSETS_DIR:-packages/client/public/assets}"
R2_BUCKET="${R2_BUCKET:-mageknight-assets-prod}"
R2_PREFIX="${R2_PREFIX:-mageknight/v3/assets}"
INCLUDE_MUSIC="${INCLUDE_MUSIC:-0}"
SUBPATH="${SUBPATH:-}"
CONCURRENCY="${CONCURRENCY:-1}"

if ! [[ "$CONCURRENCY" =~ ^[1-9][0-9]*$ ]]; then
  echo "CONCURRENCY must be a positive integer (got: $CONCURRENCY)" >&2
  exit 1
fi

export WRANGLER_HIDE_BANNER="${WRANGLER_HIDE_BANNER:-true}"

if [ ! -d "$ASSETS_DIR" ]; then
  echo "Assets directory not found: $ASSETS_DIR" >&2
  exit 1
fi

if [ -n "$SUBPATH" ]; then
  SUBPATH="${SUBPATH#/}"
  SUBPATH="${SUBPATH%/}"
  if [ -z "$SUBPATH" ] || [[ "$SUBPATH" == *"//"* ]] || [[ "/$SUBPATH/" == *"/./"* ]] || [[ "/$SUBPATH/" == *"/../"* ]]; then
    echo "Invalid SUBPATH (empty or dot segments are not allowed): $SUBPATH" >&2
    exit 1
  fi
  if [ "$SUBPATH" = "enemies-original" ] || [[ "$SUBPATH" == enemies-original/* ]]; then
    echo "SUBPATH targets excluded directory enemies-original: $SUBPATH" >&2
    exit 1
  fi
  if [ "$INCLUDE_MUSIC" != "1" ] && [ "$INCLUDE_MUSIC" != "true" ]; then
    if [ "$SUBPATH" = "audio/music" ] || [[ "$SUBPATH" == audio/music/* ]]; then
      echo "SUBPATH targets excluded directory audio/music (set INCLUDE_MUSIC=1 to include): $SUBPATH" >&2
      exit 1
    fi
  fi
  if [ ! -e "$ASSETS_DIR/$SUBPATH" ]; then
    echo "SUBPATH not found under $ASSETS_DIR: $SUBPATH" >&2
    exit 1
  fi
fi

if [ -z "${CLOUDFLARE_API_TOKEN:-}" ]; then
  echo "CLOUDFLARE_API_TOKEN is required" >&2
  exit 1
fi

ATLAS_MANIFEST_REL="atlas.json"
STATIC_CACHE_CONTROL="public, max-age=604800"
MANIFEST_CACHE_CONTROL="no-cache"

SEARCH_ROOT="$ASSETS_DIR"
if [ -n "$SUBPATH" ]; then
  SEARCH_ROOT="$ASSETS_DIR/$SUBPATH"
fi

find_non_manifest_assets() {
  if [ "$INCLUDE_MUSIC" = "1" ] || [ "$INCLUDE_MUSIC" = "true" ]; then
    find "$SEARCH_ROOT" \
      -path "$ASSETS_DIR/enemies-original" -prune \
      -o ! -path "$ASSETS_DIR/$ATLAS_MANIFEST_REL" \
      ! -name '*.tmp' \
      ! -name '*.tmp.[0-9]*' \
      ! -name '.DS_Store' \
      ! -name '.upscaled' \
      -type f -print0
  else
    find "$SEARCH_ROOT" \
      \( -path "$ASSETS_DIR/audio/music" -o -path "$ASSETS_DIR/enemies-original" \) -prune \
      -o ! -path "$ASSETS_DIR/$ATLAS_MANIFEST_REL" \
      ! -name '*.tmp' \
      ! -name '*.tmp.[0-9]*' \
      ! -name '.DS_Store' \
      ! -name '.upscaled' \
      -type f -print0
  fi
}

has_manifest=0
if { [ -z "$SUBPATH" ] || [ "$SUBPATH" = "$ATLAS_MANIFEST_REL" ]; } && [ -f "$ASSETS_DIR/$ATLAS_MANIFEST_REL" ]; then
  has_manifest=1
fi

non_manifest_total=$(find_non_manifest_assets | tr '\0' '\n' | wc -l | tr -d ' ')
total=$((non_manifest_total + has_manifest))
if [ "$INCLUDE_MUSIC" = "1" ] || [ "$INCLUDE_MUSIC" = "true" ]; then
  echo "Publishing assets from $ASSETS_DIR, including experimental music."
else
  echo "Publishing assets from $ASSETS_DIR, excluding experimental music in audio/music."
fi

count=0

if [ "$CONCURRENCY" -eq 1 ]; then
  while IFS= read -r -d '' file; do
    rel=${file#"$ASSETS_DIR"/}
    key="$R2_PREFIX/$rel"
    count=$((count + 1))
    printf '[%s/%s] %s\n' "$count" "$total" "$key"
    bunx wrangler r2 object put "$R2_BUCKET/$key" --file "$file" --cache-control "$STATIC_CACHE_CONTROL" --remote >/dev/null
  done < <(find_non_manifest_assets)
else
  if [ "$non_manifest_total" -gt 0 ]; then
    echo "Uploading $non_manifest_total non-manifest assets with CONCURRENCY=$CONCURRENCY..."
    export ASSETS_DIR R2_BUCKET R2_PREFIX STATIC_CACHE_CONTROL
    find_non_manifest_assets | xargs -0 -n 1 -P "$CONCURRENCY" bash -c '
      set -euo pipefail
      file="${1:-}"
      [ -n "$file" ] || exit 0
      rel=${file#"$ASSETS_DIR"/}
      key="$R2_PREFIX/$rel"
      printf "  -> %s\n" "$key"
      bunx wrangler r2 object put "$R2_BUCKET/$key" --file "$file" --cache-control "$STATIC_CACHE_CONTROL" --remote >/dev/null
    ' _
  fi
fi

if [ "$has_manifest" -eq 1 ]; then
  key="$R2_PREFIX/$ATLAS_MANIFEST_REL"
  printf '[manifest] %s\n' "$key"
  bunx wrangler r2 object put "$R2_BUCKET/$key" --file "$ASSETS_DIR/$ATLAS_MANIFEST_REL" --cache-control "$MANIFEST_CACHE_CONTROL" --remote >/dev/null
fi
