#!/usr/bin/env bash
set -euo pipefail

bundle_dir="${1:-packages/client/dist}"

if [ ! -d "$bundle_dir" ]; then
  echo "Client bundle directory not found: $bundle_dir" >&2
  exit 1
fi

bundle_files=()
while IFS= read -r -d '' file; do
  bundle_files+=("$file")
done < <(find "$bundle_dir" -type f \( -name '*.html' -o -name '*.js' -o -name '*.css' \) -print0)

if [ "${#bundle_files[@]}" -eq 0 ]; then
  echo "No HTML, JS, or CSS files found in client bundle: $bundle_dir" >&2
  exit 1
fi

if grep -E 'ws://localhost|wss://localhost|http://localhost|127\.0\.0\.1:3030' "${bundle_files[@]}" >/dev/null; then
  echo "Production client bundle contains localhost server references." >&2
  grep -n -E 'ws://localhost|wss://localhost|http://localhost|127\.0\.0\.1:3030' "${bundle_files[@]}" >&2
  exit 1
fi

if grep -E 'Download the React DevTools for a better development experience|react[.-]development|react-dom[.-]development' "${bundle_files[@]}" >/dev/null; then
  echo "Production client bundle contains React development-mode references." >&2
  grep -n -E 'Download the React DevTools for a better development experience|react[.-]development|react-dom[.-]development' "${bundle_files[@]}" >&2
  exit 1
fi

external_font_cdn_pattern='fonts\.googleapis\.com|fonts\.gstatic\.com|use\.typekit\.net|fonts\.bunny\.net|fast\.fonts\.net|cdn\.jsdelivr\.net/npm/@fontsource|unpkg\.com/@fontsource'
external_font_url_pattern='(https?:)?//[^"'\''()[:space:]]+\.(woff2?|ttf|otf|eot)([?#"'\'')[:space:]]|$)'
external_css_import_pattern='@import[[:space:]]+(url\([[:space:]]*)?["'\'']?(https?:)?//'

if grep -iE "$external_font_cdn_pattern" "${bundle_files[@]}" >/dev/null; then
  echo "Production client bundle contains external font CDN references." >&2
  grep -n -iE "$external_font_cdn_pattern" "${bundle_files[@]}" >&2
  exit 1
fi

if grep -iE "$external_font_url_pattern" "${bundle_files[@]}" >/dev/null; then
  echo "Production client bundle contains external font file URLs." >&2
  grep -n -iE "$external_font_url_pattern" "${bundle_files[@]}" >&2
  exit 1
fi

css_and_html_files=()
while IFS= read -r -d '' file; do
  css_and_html_files+=("$file")
done < <(find "$bundle_dir" -type f \( -name '*.html' -o -name '*.css' \) -print0)

if [ "${#css_and_html_files[@]}" -gt 0 ] && grep -iE "$external_css_import_pattern" "${css_and_html_files[@]}" >/dev/null; then
  echo "Production client bundle contains external CSS @import references." >&2
  grep -n -iE "$external_css_import_pattern" "${css_and_html_files[@]}" >&2
  exit 1
fi

if ! grep 'wss://api.mageknightdigital.app/ws' "${bundle_files[@]}" >/dev/null; then
  echo "Production client bundle does not contain the expected API WebSocket URL." >&2
  exit 1
fi

css_files=()
while IFS= read -r -d '' file; do
  css_files+=("$file")
done < <(find "$bundle_dir" -type f -name '*.css' -print0)

if [ "${#css_files[@]}" -eq 0 ]; then
  echo "Production client bundle is missing CSS stylesheets." >&2
  exit 1
fi

font_face_blocks=$(tr '\n' ' ' < <(cat "${css_files[@]}") | grep -Eo '@font-face[[:space:]]*\{[^}]+\}' || true)
if [ -z "$font_face_blocks" ]; then
  echo "Production client bundle is missing local @font-face declarations." >&2
  exit 1
fi

for family in "IM Fell English SC" "JetBrains Mono" "Spectral"; do
  if ! grep -E "font-family:[[:space:]]*[\"']?${family}[\"']?[[:space:]]*(;|\\})" <<< "$font_face_blocks" >/dev/null; then
    echo "Production client bundle is missing local @font-face for: $family" >&2
    exit 1
  fi
done

woff2_files=()
while IFS= read -r -d '' file; do
  woff2_files+=("$file")
done < <(find "$bundle_dir" -type f -name '*.woff2' -print0)

if [ "${#woff2_files[@]}" -eq 0 ] && ! grep -F 'data:font/woff2;base64,' <<< "$font_face_blocks" >/dev/null; then
  echo "Production client bundle is missing local woff2 font payloads." >&2
  exit 1
fi

if [ ! -f "$bundle_dir/THIRD_PARTY_NOTICES.txt" ]; then
  echo "Production client bundle is missing THIRD_PARTY_NOTICES.txt." >&2
  exit 1
fi
