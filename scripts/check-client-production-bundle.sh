#!/usr/bin/env bash
set -euo pipefail

bundle_dir="${1:-packages/client/dist}"

if [ ! -d "$bundle_dir" ]; then
  echo "Client bundle directory not found: $bundle_dir" >&2
  exit 1
fi

real_bundle_dir=$(cd "$bundle_dir" && pwd -P)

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
external_css_import_pattern='@import[[:space:]]*(url\([[:space:]]*["'\'']?|["'\''])(https?:)?//'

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

for file in "${css_and_html_files[@]}"; do
  if tr '\r\n' '  ' < "$file" | grep -iE "$external_css_import_pattern" >/dev/null; then
    echo "Production client bundle contains external CSS @import references ($file)." >&2
    tr '\r\n' '  ' < "$file" | grep -o -iE "$external_css_import_pattern" >&2
    exit 1
  fi
done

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

all_font_face_blocks=""
for css_file in "${css_files[@]}"; do
  css_dir=$(dirname "$css_file")
  while IFS= read -r block; do
    [ -z "$block" ] && continue
    all_font_face_blocks+="${block}"$'\n'

    face_urls=()
    while IFS= read -r raw_url; do
      [ -z "$raw_url" ] && continue
      face_urls+=("$raw_url")
    done < <(grep -Eo 'url\([^)]+\)' <<< "$block" || true)

    if [ "${#face_urls[@]}" -eq 0 ]; then
      echo "Production client bundle has @font-face without a local font src in $css_file." >&2
      exit 1
    fi

    for raw_url in "${face_urls[@]}"; do
      url=${raw_url#url(}
      url=${url%)}
      url=$(printf '%s' "$url" | sed -E 's/^[[:space:]"'\'']+//; s/[[:space:]"'\'']+$//')

      if [[ "$url" == data:font/woff2\;base64,* ]]; then
        payload=${url#data:font/woff2;base64,}
        if [ -z "$payload" ]; then
          echo "Production client bundle has empty inlined woff2 font payload in $css_file." >&2
          exit 1
        fi
      elif [[ "$url" == data:* ]]; then
        echo "Production client bundle has unsupported data URI in @font-face ($css_file)." >&2
        exit 1
      else
        clean_path=${url%%[?#]*}
        if [[ "$clean_path" == /* ]]; then
          target="$bundle_dir$clean_path"
        else
          target="$css_dir/$clean_path"
        fi
        if [ ! -f "$target" ]; then
          echo "Production client bundle references missing font file: $clean_path (from $css_file)" >&2
          exit 1
        fi
        real_target_dir=$(cd "$(dirname "$target")" && pwd -P)
        case "$real_target_dir" in
          "$real_bundle_dir"|"$real_bundle_dir"/*) ;;
          *)
            echo "Production client bundle font reference escapes bundle directory: $clean_path (from $css_file)" >&2
            exit 1
            ;;
        esac
      fi
    done
  done < <(tr '\n' ' ' < "$css_file" | grep -Eo '@font-face[[:space:]]*\{[^}]+\}' || true)
done

if [ -z "$all_font_face_blocks" ]; then
  echo "Production client bundle is missing local @font-face declarations." >&2
  exit 1
fi

for family in "IM Fell English SC" "JetBrains Mono" "Spectral"; do
  if ! grep -E "font-family:[[:space:]]*[\"']?${family}[\"']?[[:space:]]*(;|\\})" <<< "$all_font_face_blocks" >/dev/null; then
    echo "Production client bundle is missing local @font-face for: $family" >&2
    exit 1
  fi
done

if [ ! -f "$bundle_dir/THIRD_PARTY_NOTICES.txt" ]; then
  echo "Production client bundle is missing THIRD_PARTY_NOTICES.txt." >&2
  exit 1
fi
