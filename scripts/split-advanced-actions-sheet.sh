#!/usr/bin/env bash
set -euo pipefail

ASSETS_DIR="${ASSETS_DIR:-packages/client/public/assets}"
SRC_SHEET="$ASSETS_DIR/atlas/cards/advanced_actions.jpg"
PART1_REL="atlas/cards/advanced_actions_1.jpg"
PART2_REL="atlas/cards/advanced_actions_2.jpg"
PART1_OUT="$ASSETS_DIR/$PART1_REL"
PART2_OUT="$ASSETS_DIR/$PART2_REL"
ATLAS_JSON="$ASSETS_DIR/atlas.json"

SHEET_WIDTH=8000
SHEET_HEIGHT=8400
PART_HEIGHT=4200
GRID_COLS=8
GRID_ROWS=6
PART_ROWS=3
CARD_WIDTH=1000
CARD_HEIGHT=1400

for tool in jpegtran magick python3; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    echo "Required tool not found: $tool" >&2
    exit 1
  fi
done

if [ ! -f "$SRC_SHEET" ]; then
  echo "Source sheet not found: $SRC_SHEET" >&2
  exit 1
fi

if [ ! -f "$ATLAS_JSON" ]; then
  echo "Atlas metadata not found: $ATLAS_JSON" >&2
  exit 1
fi

src_dims="$(magick identify -format "%wx%h" "$SRC_SHEET")"
if [ "$src_dims" != "${SHEET_WIDTH}x${SHEET_HEIGHT}" ]; then
  echo "Expected $SRC_SHEET to be ${SHEET_WIDTH}x${SHEET_HEIGHT}, got $src_dims" >&2
  exit 1
fi

python3 - "$ATLAS_JSON" "$SHEET_WIDTH" "$SHEET_HEIGHT" "$GRID_COLS" "$GRID_ROWS" "$CARD_WIDTH" "$CARD_HEIGHT" <<'PY'
import json
import sys

atlas_path = sys.argv[1]
sheet_w, sheet_h, cols, rows, card_w, card_h = map(int, sys.argv[2:])

with open(atlas_path, "r", encoding="utf-8") as f:
    atlas = json.load(f)

aa_sheet = atlas.get("sheets", {}).get("advanced_actions")
if not isinstance(aa_sheet, dict):
    raise SystemExit("atlas.json is missing sheets.advanced_actions")

expected = {
    "file": "atlas/cards/advanced_actions.jpg",
    "width": sheet_w,
    "height": sheet_h,
    "cols": cols,
    "rows": rows,
    "cardWidth": card_w,
    "cardHeight": card_h,
}
for key, value in expected.items():
    if aa_sheet.get(key) != value:
        raise SystemExit(f"sheets.advanced_actions.{key} expected {value!r}, got {aa_sheet.get(key)!r}")

aa_cards = atlas.get("cards", {}).get("advanced_actions")
if not isinstance(aa_cards, dict):
    raise SystemExit("atlas.json is missing cards.advanced_actions object")
for card_id, pos in aa_cards.items():
    if card_id.startswith("_"):
        continue
    if not isinstance(pos, dict):
        raise SystemExit(f"Invalid card entry for {card_id!r}")
    col, row = pos.get("col"), pos.get("row")
    if not (type(col) is int and 0 <= col < cols and type(row) is int and 0 <= row < rows):
        raise SystemExit(f"Card {card_id!r} out of bounds: col={col!r}, row={row!r}")
PY

tmp_dir="$(mktemp -d)"
active_tmp=""
cleanup() {
  rm -rf "$tmp_dir"
  if [ -n "$active_tmp" ]; then
    rm -f "$active_tmp"
  fi
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

tmp_part1="$tmp_dir/advanced_actions_1.jpg"
tmp_part2="$tmp_dir/advanced_actions_2.jpg"
tmp_ref1="$tmp_dir/ref_1.ppm"
tmp_ref2="$tmp_dir/ref_2.ppm"

echo "Splitting $SRC_SHEET losslessly into ${SHEET_WIDTH}x${PART_HEIGHT} halves..."
jpegtran -perfect -copy icc -crop "${SHEET_WIDTH}x${PART_HEIGHT}+0+0" -outfile "$tmp_part1" "$SRC_SHEET"
jpegtran -perfect -copy icc -crop "${SHEET_WIDTH}x${PART_HEIGHT}+0+${PART_HEIGHT}" -outfile "$tmp_part2" "$SRC_SHEET"

for part_file in "$tmp_part1" "$tmp_part2"; do
  dims="$(magick identify -format "%wx%h" "$part_file")"
  if [ "$dims" != "${SHEET_WIDTH}x${PART_HEIGHT}" ]; then
    echo "Expected $part_file to be ${SHEET_WIDTH}x${PART_HEIGHT}, got $dims" >&2
    exit 1
  fi
done

echo "Verifying zero pixel diff against source halves..."
magick "$SRC_SHEET" -crop "${SHEET_WIDTH}x${PART_HEIGHT}+0+0" +repage "$tmp_ref1"
magick "$SRC_SHEET" -crop "${SHEET_WIDTH}x${PART_HEIGHT}+0+${PART_HEIGHT}" +repage "$tmp_ref2"

compare_zero_diff() {
  local label="$1"
  local ref_file="$2"
  local part_file="$3"
  local metric
  metric="$(magick compare -metric AE "$ref_file" "$part_file" null: 2>&1)" || {
    echo "Pixel diff check failed for $label (AE=$metric)" >&2
    exit 1
  }
  case "$metric" in
    0 | "0 (0)")
      echo "Verified $label: ${SHEET_WIDTH}x${PART_HEIGHT}, AE=$metric"
      ;;
    *)
      echo "Non-zero pixel diff for $label: AE=$metric" >&2
      exit 1
      ;;
  esac
}

compare_zero_diff "$PART1_REL" "$tmp_ref1" "$tmp_part1"
compare_zero_diff "$PART2_REL" "$tmp_ref2" "$tmp_part2"

install_if_changed() {
  local src="$1"
  local dst="$2"
  if [ -f "$dst" ] && cmp -s "$src" "$dst"; then
    echo "Unchanged: $dst"
    return
  fi
  local dst_tmp="${dst}.tmp.$$"
  active_tmp="$dst_tmp"
  install -m 644 "$src" "$dst_tmp"
  mv "$dst_tmp" "$dst"
  active_tmp=""
  echo "Wrote: $dst"
}

install_if_changed "$tmp_part1" "$PART1_OUT"
install_if_changed "$tmp_part2" "$PART2_OUT"

tmp_atlas="$tmp_dir/atlas.json"
python3 - "$ATLAS_JSON" "$tmp_atlas" "$PART1_REL" "$PART2_REL" "$SHEET_WIDTH" "$PART_HEIGHT" "$GRID_COLS" "$PART_ROWS" <<'PY'
import json
import sys

atlas_path, out_path, part1_rel, part2_rel = sys.argv[1:5]
width, height, cols, rows = map(int, sys.argv[5:9])

with open(atlas_path, "r", encoding="utf-8") as f:
    original_text = f.read()

atlas = json.loads(original_text)
atlas["sheets"]["advanced_actions"]["parts"] = [
    {
        "file": part1_rel,
        "width": width,
        "height": height,
        "cols": cols,
        "rows": rows,
        "rowStart": 0,
    },
    {
        "file": part2_rel,
        "width": width,
        "height": height,
        "cols": cols,
        "rows": rows,
        "rowStart": rows,
    },
]

trailing_newline = "\n" if original_text.endswith("\n") else ""
updated_text = json.dumps(atlas, indent=2) + trailing_newline

with open(out_path, "w", encoding="utf-8") as f:
    f.write(updated_text)
PY

if cmp -s "$tmp_atlas" "$ATLAS_JSON"; then
  echo "Unchanged: $ATLAS_JSON"
else
  atlas_tmp="${ATLAS_JSON}.tmp.$$"
  active_tmp="$atlas_tmp"
  install -m 644 "$tmp_atlas" "$atlas_tmp"
  mv "$atlas_tmp" "$ATLAS_JSON"
  active_tmp=""
  echo "Updated: $ATLAS_JSON"
fi

echo "Done. Original $SRC_SHEET left intact for legacy clients."
