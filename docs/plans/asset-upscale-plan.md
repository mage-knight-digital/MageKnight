# Asset Upscale & `v2` CDN Cutover Plan

Resumable workflow for restoring and upscaling Mage Knight game assets with Nano Banana, visually verifying every batch via Before | After contact sheets, and cutting production Cloudflare R2 over cleanly from `mageknight/v1/assets` to `mageknight/v2/assets`.

## Safety Net & Storage Layout

| Location | Purpose | Tracked in Git? |
|---|---|---|
| Google Drive `Games/MageKnight-Backups/` (`1MwCpN4AzJxKgUzwZJkfzQe6zO33wAZD-`) | Compressed archive backups: `mageknight-originals-sprites-2026-12-28.tar.gz` (`1zeOx-YX5Z7Qr5QibB_szBNmxJ2coDrKI`, 671.6 MB) and `mageknight-v1-public-assets-2026-12-28.tar.gz` (`1MV4Hg86ShwXIvaTkhhf-gxFi-8Py9oft`, 753.7 MB) | No |
| `<main-repo>/_local/sprites/` | Local untouched original scans | No (`_local/` gitignored) |
| `<main-repo>/_local/asset-upscale/staged/` | Upscaled outputs awaiting contact-sheet QA | No |
| `<main-repo>/_local/asset-upscale/contact-sheets/` | Numbered Before \| After QA grids per batch | No |
| `scripts/upscale/manifest.json` | Machine-readable per-asset status (`pending` → `generated` → `verified` → `installed` → `published_r2`) | Yes |
| `packages/client/public/assets/` | Active local assets (symlinked into worktrees) | No (gitignored) |

## Wave Order (368 Assets — All Installed Locally)

1. **Wave 1 — Skills (`80 / 80` installed)**: 8 hero batches of 10 (`arythea`, `braevalar`, `goldyx`, `krang`, `norowas`, `tovak`, `wolfhawk`, `ymirgh`). Native `3:2` (`450×300` → `1248×832`).
2. **Wave 2 — Enemies (`72 / 72` installed)**: Sourced from untouched `512×512` originals (`enemies-original/` / `_local/sprites/enemies/`), NOT the earlier `gpt-image-1.5` upscales. Native `1:1` (`512×512` → `1024×1024`).
3. **Wave 3 — Tactics & Misc Cards (`14 / 14` installed)**: 12 tactics repacked into `tactics_spritesheet.png` (`6000×2800`) + `wound.jpg` + `card_back.jpg` (`1000×1400`).
4. **Wave 4 — Basic Actions (`28 / 28`) & Spells (`24 / 24` installed)**: Repacked into `basic_actions.jpg` (`7000×5600`) and `spells.jpg` (`6000×5600`) via the exact `3:4` pad-before / trim-after `5:7` pipeline.
5. **Wave 5 — Units (`30 / 30`), Artifacts (`25 / 25`), Advanced Actions (`44 / 44` installed)**: Repacked into `units_regular.jpg` (`4000×5600`), `units_elite.jpg` (`4000×5600`), `artifacts.jpg` (`5000×7000`), and `advanced_actions.jpg` (`8000×8400`) + lossless split into `advanced_actions_1.jpg` / `advanced_actions_2.jpg` (`AE=0`).
6. **Wave 6 — Map Tiles (`27 / 27`) & Ancient Ruins Tokens (`15 / 15` installed)**: All 27 7-hex map tiles (`550×529` → `1024×985` RGBA via `#141920` dark-slate `1:1` pad + exact original alpha mask re-application for zero edge halo) and all 15 front-face Ancient Ruins tokens (`435×500` → `891×1024` sRGB via black-sidebar `500×500` `1:1` pad + trim). Hero portrait tokens (`heroes/*_card.png`, `648×648` RGBA) were inspected and skipped as already crisp digital art.
7. **Wave 7 — Final Polish (`9 / 9` installed)**: 5 enemy/ruins token backs (`brown`, `green`, `red`, `white` `512×512` → `1024×1024` PNG + `yellow` ruins back `435×500` → `891×1024` PNG), 2 Day/Night round header boards (`day_board.png`, `night_board.png` `2000×989` clean restoration via `16:9` letterbox pad + trim), and 2 Shades of Tezla hex overlays (`necropolis.png`, `graveyard.png` `256×256` → `1024×1024` RGBA with exact original alpha masks).

## Per-Batch Commands

```bash
# Check live progress across waves and batches
python3 scripts/upscale/manifest_cli.py status

# Build a numbered Before | After contact sheet for visual review
python3 scripts/upscale/contact_sheet.py --wave wave1_skills --batch arythea

# Mark an approved batch verified (optionally excluding items to redo)
python3 scripts/upscale/manifest_cli.py mark --wave wave1_skills --batch arythea --status verified

# Install verified files into packages/client/public/assets/
python3 scripts/upscale/manifest_cli.py install --wave wave1_skills --batch arythea
```

## Final `v2` Cloudflare CDN Cutover

`mageknight/v1/assets/` remains untouched on R2 for zero-downtime transition and rollback while all 319 upgraded assets are published under `mageknight/v2/assets/`:

1. Published the upgraded asset tree (`368 / 368` upscaled items across Waves 1–7, `atlas.json` uploaded last) to `mageknight/v2/assets` on Cloudflare R2:
   ```bash
   CONCURRENCY=6 R2_PREFIX=mageknight/v2/assets ./scripts/publish-assets-r2.sh
   ```
2. Updated the cutover PR across all active consumers:
   - `workers/assets-worker/src/index.ts` (and tests/README): serves `/mageknight/v2/assets/` as primary prefix while keeping `/mageknight/v1/assets/` readable during transition
   - `packages/client/Caddyfile`: rewrites `/assets/*` to `/mageknight/v2/assets/*`
   - `scripts/publish-assets-r2.sh`: defaults `R2_PREFIX` to `mageknight/v2/assets` and adds optional `CONCURRENCY`
   - `e2e/assets-manifest.json` & `e2e/src/assets.ts`: updated `sourceBaseUrl` to `https://assets.mageknightdigital.app/mageknight/v2/assets`, added `atlas/factions/faction_leaders.png` (12 warmed sheets), and refreshed all 53 SHA-256/byte hashes (verified via live `bun e2e/src/assets.ts fetch`)
3. Deployed `workers/assets-worker` and verified live `/healthz`, `v2`, and legacy `v1` responses before opening the cutover PR.
