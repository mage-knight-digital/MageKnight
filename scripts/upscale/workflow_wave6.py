"""
Antigravity run_workflow script for Wave 6:
  - batch="tiles": 27 map tiles (550x529 RGBA -> dark-slate 550x550 1:1 pad -> Nano Banana 1024x1024
                   -> exact crop/align + re-applied original alpha mask -> 1024x985 RGBA PNG)
  - batch="ruins": 15 ruins tokens (435x500 -> black-padded 500x500 1:1 -> Nano Banana 1024x1024
                   -> trim black sidebars -> 891x1024 PNG)

Args:
  batch: "tiles" | "ruins"
  offset: int       (default 0)
  limit: int        (default 27)
  chunk_name: str
  brain_dir: str
  max_retries: int  (default 5)
"""

import asyncio
import json
import shutil
import subprocess
from pathlib import Path

def resolve_main_repo(worktree: Path) -> Path:
    try:
        out = subprocess.check_output(
            ["git", "-C", str(worktree), "worktree", "list", "--porcelain"],
            text=True,
        )
        for line in out.splitlines():
            if line.startswith("worktree "):
                return Path(line.split(" ", 1)[1].strip())
    except Exception:
        pass
    return worktree


WORKTREE = Path(WORKSPACES[0]) if WORKSPACES else Path.cwd()
MAIN_REPO = Path(args["main_repo"]) if args.get("main_repo") else resolve_main_repo(WORKTREE)
MANIFEST_PATH = WORKTREE / "scripts" / "upscale" / "manifest.json"
STAGED_ROOT = MAIN_REPO / "_local" / "asset-upscale"
BRAIN_ROOT = Path.home() / ".gemini" / "antigravity" / "brain"

BATCH = str(args["batch"])
OFFSET = int(args.get("offset", 0))
LIMIT = int(args.get("limit", 27))
CHUNK_NAME = str(args.get("chunk_name", f"{BATCH}_{OFFSET}_{OFFSET + LIMIT}"))
BRAIN_DIR = Path(args.get("brain_dir", str(BRAIN_ROOT / CONVERSATION_ID)))
MAX_RETRIES = int(args.get("max_retries", 5))
BACKOFF_SECONDS = [35, 60, 90, 120, 150]

TILE_PAD_COLOR = "#141920"  # Matches thin dark hex border & dark board bg (zero bright outer halo!)

SCHEMA = {
    "type": "object",
    "properties": {
        "ok": {"type": "boolean"},
        "image_path": {"type": "string"},
        "retryable_503": {"type": "boolean"},
        "notes": {"type": "string"},
    },
    "required": ["ok", "image_path", "retryable_503", "notes"],
}


def resolve_output_file(reported: str, conv_id: str | None) -> Path | None:
    if not reported:
        return None
    p = Path(reported)
    if p.exists():
        return p
    names = [p.name, p.name.replace("-", "_")]
    dirs = [p.parent, BRAIN_DIR]
    if conv_id:
        dirs.append(BRAIN_ROOT / conv_id)
    for d in dirs:
        for n in names:
            c = d / n
            if c.exists():
                return c
    return None


def prepare_tile_input(src: Path, name: str) -> tuple[Path, Path]:
    """Snapshot original tile backup, extract exact alpha mask, and composite onto 550x550 dark slate."""
    backup = STAGED_ROOT / "originals" / "tiles" / src.name
    backup.parent.mkdir(parents=True, exist_ok=True)
    if not backup.exists():
        shutil.copy2(src, backup)

    padded = STAGED_ROOT / "padded_1x1" / "tiles" / f"{name}.png"
    alpha = STAGED_ROOT / "alphas" / "tiles" / f"{name}.png"
    padded.parent.mkdir(parents=True, exist_ok=True)
    alpha.parent.mkdir(parents=True, exist_ok=True)

    subprocess.run(
        [
            "magick",
            str(backup),
            "-background",
            TILE_PAD_COLOR,
            "-alpha",
            "remove",
            "-alpha",
            "off",
            "-gravity",
            "center",
            "-extent",
            "550x550",
            str(padded),
        ],
        check=True,
    )
    subprocess.run(["magick", str(backup), "-alpha", "extract", str(alpha)], check=True)
    return padded, alpha


def postprocess_tile(raw_out: Path, alpha_mask: Path, dst: Path) -> None:
    """Crop exact 1024x985+0+19 (verified alignment inside 1024x1024 1:1) and re-apply exact alpha mask."""
    dst.parent.mkdir(parents=True, exist_ok=True)
    # Check trim box against dark slate; if within 4px of exact 1024x985+0+19, use trim; else exact mathematical crop!
    trim_info = subprocess.check_output(
        ["magick", str(raw_out), "-fuzz", "4%", "-format", "%@", "info:"], text=True
    ).strip()
    dims_part, *offset_parts = trim_info.split("+")
    tw, th = map(int, dims_part.split("x"))
    ox = int(offset_parts[0]) if len(offset_parts) >= 1 else 0
    oy = int(offset_parts[1]) if len(offset_parts) >= 2 else 0
    use_trim = abs(tw - 1024) <= 3 and abs(th - 985) <= 3 and abs(ox) <= 3 and abs(oy - 19) <= 4

    if use_trim:
        rgb_ops = ["(", str(raw_out), "-fuzz", "4%", "-trim", "+repage", "-filter", "Lanczos", "-resize", "1024x985!", ")"]
    else:
        # Normalize any square output resolution (e.g. 1024x1024 or 2048x2048) before exact mathematical crop.
        rgb_ops = ["(", str(raw_out), "-filter", "Lanczos", "-resize", "1024x1024!", "-crop", "1024x985+0+19", "+repage", ")"]

    subprocess.run(
        [
            "magick",
            *rgb_ops,
            "(",
            str(alpha_mask),
            "-filter",
            "Lanczos",
            "-resize",
            "1024x985!",
            ")",
            "-alpha",
            "off",
            "-compose",
            "CopyOpacity",
            "-composite",
            "-strip",
            str(dst),
        ],
        check=True,
    )


def prepare_ruin_input(src: Path, name: str) -> Path:
    backup = STAGED_ROOT / "originals" / "ruins" / src.name
    backup.parent.mkdir(parents=True, exist_ok=True)
    if not backup.exists():
        shutil.copy2(src, backup)

    dims = subprocess.check_output(["magick", "identify", "-format", "%wx%h", str(backup)], text=True).strip()
    if dims != "435x500":
        raise RuntimeError(f"Expected 435x500 front-face ruins token for {name}, got {dims} ({backup})")

    padded = STAGED_ROOT / "padded_1x1" / "ruins" / f"{name}.png"
    padded.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run(
        [
            "magick",
            str(backup),
            "-background",
            "#000000",
            "-gravity",
            "center",
            "-extent",
            "500x500",
            str(padded),
        ],
        check=True,
    )
    return padded


def postprocess_ruin(raw_out: Path, dst: Path) -> None:
    """Trim left/right pure-black sidebars from 1024x1024 output and resize to exact 891x1024 (435:500)."""
    dst.parent.mkdir(parents=True, exist_ok=True)
    trim_info = subprocess.check_output(
        ["magick", str(raw_out), "-fuzz", "8%", "-format", "%@", "info:"], text=True
    ).strip()
    dims_part = trim_info.split("+", 1)[0]
    tw, th = map(int, dims_part.split("x"))
    ratio = tw / th if th else 0.0
    if abs(ratio - 0.87) <= 0.03 and th >= 980:
        subprocess.run(
            [
                "magick",
                str(raw_out),
                "-fuzz",
                "8%",
                "-trim",
                "+repage",
                "-filter",
                "Lanczos",
                "-resize",
                "891x1024!",
                "-strip",
                str(dst),
            ],
            check=True,
        )
    else:
        subprocess.run(
            [
                "magick",
                str(raw_out),
                "-filter",
                "Lanczos",
                "-resize",
                "1024x1024!",
                "-gravity",
                "center",
                "-crop",
                "891x1024+0+0",
                "+repage",
                "-strip",
                str(dst),
            ],
            check=True,
        )


async def process_item(item: dict):
    name = item["id"].split("/", 1)[-1]
    src = MAIN_REPO / item["source_rel"]
    rel_staged = f"staged/{item['target_rel']}"
    dst = STAGED_ROOT / rel_staged

    if BATCH == "tiles":
        padded, alpha = prepare_tile_input(src, name)
        prompt = f"""First read `{padded}` at high resolution to inspect every hex terrain, site, city/keep/monastery/village/mine/ruin/glade/portal, coastline, river, mountain, and tiny gold edge marker/number carefully.
Then edit and upscale `{padded}` using `generate_image` with `AspectRatio: "1:1"` and `ImagePaths: ["{padded}"]`.

CRITICAL GEOMETRY & ALIGNMENT RULE:
- This is a 7-hex Mage Knight board game map tile (`{name}`) centered in a `550x550` (`1:1`) canvas on a solid dark-slate background (`{TILE_PAD_COLOR}`), with ~10px dark-slate padding at top and bottom.
- PRESERVE THE EXACT 7-HEX OUTER SILHOUETTE, EXACT INTERNAL DARK HAIRLINE HEX GRID LINES, EXACT POSITION, SCALE, AND ALIGNMENT TO THE PIXEL! Do NOT shift, zoom, rotate, crop, or stretch the hex cluster!
- Keep the background outside the 7-hex silhouette pure flat solid dark slate (`{TILE_PAD_COLOR}`) with NO glow, NO white border, and NO drop shadow outside the hexes.

Goal:
True ~2x high-resolution digital restoration and upscale of this blurry 550x529 top-down painted fantasy map tile into razor-sharp 1024x1024 publication-grade tabletop cartography while staying 100% faithful to every terrain type, structure, crystal mine color, city color, rampaging enemy symbol, and edge tile number/star/circle tab.

Hard constraints:
- Completely remove low-res pixelation, blur, and scan/compression artifacts while keeping the authentic top-down hand-painted fantasy board game art style.
- Preserve EVERY terrain, landmark, color (especially crystal mine colors and city wall colors!), gold half-star / half-circle alignment markers, and tiny bottom tile number/letter (`A`, `B`, `1`–`14`, `1`–`10`, etc.) accurately in their exact locations.
- Efficiency rule: Inspect the first generated image against `{padded}`. If hex alignment, terrain features, colors, and markers are accurate and sharp, accept it immediately (do NOT burn a second generation unless there is an alignment shift or feature error).

If `generate_image` fails with HTTP 503 / no capacity available, do NOT retry inside this turn — call `finish` immediately with `ok=false, retryable_503=true, image_path=""`.
Otherwise call `finish` with `ok=true, retryable_503=false, image_path="<exact absolute path returned by generate_image>"` and a 1-sentence note.
"""
    else:
        padded = prepare_ruin_input(src, name)
        alpha = None
        prompt = f"""First read `{padded}` at high resolution to inspect every enemy token icon, mana color, crystal, reward card/unit/spell/artifact icon, and altar text/number carefully.
Then edit and upscale `{padded}` using `generate_image` with `AspectRatio: "1:1"` and `ImagePaths: ["{padded}"]`.

CRITICAL FRAMING RULE:
- The input image is a `435x500` Mage Knight Ancient Ruins yellow hexagonal token padded on the left and right edges with thin solid pure-black vertical sidebars to make an exact `500x500` (`1:1`) canvas.
- PRESERVE THOSE EXACT PURE-BLACK VERTICAL SIDEBARS on the left and right untouched — do NOT stretch the token horizontally into the black sidebars, and do NOT crop or shift the token!

Goal:
True ~2x high-resolution digital restoration and upscale of this blurry, heavy linen-textured Mage Knight Ancient Ruins token (`{name}`) into crisp publication-grade digital fantasy board game graphic artwork while staying 100% faithful to every icon, color, and number.

Hard constraints:
- Completely eliminate the heavy physical cardboard linen crosshatch grid, halftone dots, white scuff specks, and blur across the warm golden-yellow textured hexagonal background and all icons.
- Preserve EVERY single element in its exact position, size, and color:
  - Thin dark hexagonal outline and warm golden-yellow painterly background (and outer golden-yellow corner bleed matching the source inside the black sidebars).
  - Enemy token discs (keep EXACT circle color: green orc, grey keep, brown dungeon, violet mage tower, red draconum — and exact creature/weapon icon on each disc!).
  - Mana icons / mana crystals / reward cards (artifact, spell, unit, fame banner `7`, etc.) and any altar sacrifice arrow/icons with 100% accuracy.
- Efficiency rule: Inspect the first generated image against `{padded}`. If all icons, colors, and black sidebars are accurate and clean, accept it immediately.

If `generate_image` fails with HTTP 503 / no capacity available, do NOT retry inside this turn — call `finish` immediately with `ok=false, retryable_503=true, image_path=""`.
Otherwise call `finish` with `ok=true, retryable_503=false, image_path="<exact absolute path returned by generate_image>"` and a 1-sentence note.
"""

    for attempt in range(MAX_RETRIES + 1):
        try:
            a = agent(
                prompt,
                schema=SCHEMA,
                role=f"{BATCH[:-1].title()} {name}" + (f" (retry {attempt})" if attempt else ""),
                type_name="image-generator",
            )
            res = await a
        except Exception as exc:
            err_s = str(exc)
            if "429" in err_s or "RESOURCE_EXHAUSTED" in err_s or "quota" in err_s.lower():
                log(f"  [QUOTA_429] {name}: {err_s[:200]}")
                return "quota_429"
            log(f"  [WARN] {name} attempt {attempt} raised: {err_s[:160]}")
            if attempt < MAX_RETRIES:
                await asyncio.sleep(BACKOFF_SECONDS[min(attempt, len(BACKOFF_SECONDS) - 1)])
                continue
            return False

        if res.get("ok"):
            out_file = resolve_output_file(res.get("image_path", ""), a.conversation_id)
            if out_file is not None:
                try:
                    if BATCH == "tiles":
                        postprocess_tile(out_file, alpha, dst)
                    else:
                        postprocess_ruin(out_file, dst)
                    subprocess.run(
                        [
                            "python3",
                            "scripts/upscale/manifest_cli.py",
                            "mark",
                            "--id",
                            item["id"],
                            "--status",
                            "generated",
                            "--staged-rel",
                            rel_staged,
                        ],
                        cwd=str(WORKTREE),
                        check=True,
                    )
                    log(f"  [OK] {name} -> {dst.name}")
                    return True
                except Exception as exc:
                    log(f"  [FAIL] {name} postprocess/mark error: {str(exc)[:180]}")
                    return False
            log(f"  [WARN] {name}: ok=True but output file not found ({res.get('image_path')})")

        if res.get("retryable_503") and attempt < MAX_RETRIES:
            wait = BACKOFF_SECONDS[min(attempt, len(BACKOFF_SECONDS) - 1)]
            log(f"  [503] {name}: cooling down {wait}s before retry {attempt + 1}/{MAX_RETRIES}")
            await asyncio.sleep(wait)
            continue

        notes = res.get("notes", "")
        if "429" in notes or "RESOURCE_EXHAUSTED" in notes or "quota" in notes.lower():
            log(f"  [QUOTA_429] {name}: {notes[:200]}")
            return "quota_429"

        log(f"  [FAIL] {name}: {notes[:160]}")
        return False
    return False


manifest = json.loads(MANIFEST_PATH.read_text(encoding="utf-8"))
batch_items = [it for it in manifest["items"] if it["wave"] == "wave6_tiles_and_ruins" and it["batch"] == BATCH]
slice_items = batch_items[OFFSET : OFFSET + LIMIT]
pending = [it for it in slice_items if it["status"] == "pending"]

phase(f"Wave 6 — {CHUNK_NAME} ({len(pending)} pending of {len(slice_items)})")
summary = {"batch": BATCH, "chunk": CHUNK_NAME, "succeeded": [], "failed": [], "quota_exhausted": False, "contact_sheet": ""}

for item in pending:
    try:
        outcome = await process_item(item)
    except Exception as exc:
        log(f"  [FAIL] {item['id']} preparation/processing error: {str(exc)[:180]}")
        outcome = False
    if outcome is True:
        summary["succeeded"].append(item["id"])
    elif outcome == "quota_429":
        summary["failed"].append(item["id"])
        summary["quota_exhausted"] = True
        log("Stopping chunk early due to HTTP 429 quota exhaustion.")
        break
    else:
        summary["failed"].append(item["id"])
    await asyncio.sleep(3)

cs_out = STAGED_ROOT / "contact-sheets" / f"wave6_{CHUNK_NAME}.png"
tile_w, tile_h = (360, 346) if BATCH == "tiles" else (320, 368)
try:
    subprocess.run(
        [
            "python3",
            "scripts/upscale/contact_sheet.py",
            "--wave",
            "wave6_tiles_and_ruins",
            "--batch",
            BATCH,
            "--offset",
            str(OFFSET),
            "--limit",
            str(LIMIT),
            "--tile-width",
            str(tile_w),
            "--tile-height",
            str(tile_h),
            "--cols",
            "2",
            "--out",
            str(cs_out),
        ],
        cwd=str(WORKTREE),
        check=True,
    )
    if cs_out.exists():
        brain_copy = BRAIN_DIR / f"wave6_{CHUNK_NAME}_contact_sheet.png"
        shutil.copy2(cs_out, brain_copy)
        summary["contact_sheet"] = str(brain_copy)
        log(f"Built contact sheet: {brain_copy}")
except Exception as exc:
    log(f"Contact sheet failed for {CHUNK_NAME}: {exc}")

phase("Summary")
log(json.dumps(summary, indent=2))
print(json.dumps(summary))
