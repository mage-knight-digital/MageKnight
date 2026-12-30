"""
Antigravity run_workflow script for Wave 7 (final polish — 9 active remaining assets):
  - token_backs (5):
      * brown, green, red, white: 512x512 -> 1024x1024 PNG (1:1)
      * yellow (ruins back): 435x500 -> black-padded 500x500 (1:1) -> trim -> 891x1024 PNG
  - round_boards (2):
      * day_board, night_board: 2000x989 -> black-letterboxed 2000x1125 (16:9) -> trim -> 2000x989 PNG
  - site_overlays (2):
      * necropolis: 256x256 RGBA -> #141920 1:1 pad -> 1024x1024 + exact upscaled alpha mask
      * graveyard: 256x256 RGBA -> #FFFFFF 1:1 pad -> 1024x1024 + exact upscaled alpha mask

Args:
  brain_dir: str
  max_retries: int (default 5)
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

BRAIN_DIR = Path(args.get("brain_dir", str(BRAIN_ROOT / CONVERSATION_ID)))
MAX_RETRIES = int(args.get("max_retries", 5))
BACKOFF_SECONDS = [35, 60, 90, 120, 150]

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


def snapshot_original(src: Path, batch: str) -> Path:
    backup = STAGED_ROOT / "originals" / batch / src.name
    backup.parent.mkdir(parents=True, exist_ok=True)
    if not backup.exists():
        shutil.copy2(src, backup)
    return backup


def prepare_and_build_prompt(item: dict) -> tuple[Path, Path | None, str, str]:
    batch = item["batch"]
    name = item["id"].split("/", 1)[-1]
    src = MAIN_REPO / item["source_rel"]
    backup = snapshot_original(src, batch)

    if batch == "token_backs" and name == "yellow":
        dims = subprocess.check_output(["magick", "identify", "-format", "%wx%h", str(backup)], text=True).strip()
        if dims != "435x500":
            raise RuntimeError(f"Expected 435x500 for yellow.png, got {dims}")
        padded = STAGED_ROOT / "padded_1x1" / batch / f"{name}.png"
        padded.parent.mkdir(parents=True, exist_ok=True)
        subprocess.run(
            ["magick", str(backup), "-background", "#000000", "-gravity", "center", "-extent", "500x500", str(padded)],
            check=True,
        )
        prompt = f"""First read `{padded}` at high resolution carefully.
Then edit and upscale `{padded}` using `generate_image` with `AspectRatio: "1:1"` and `ImagePaths: ["{padded}"]`.

CRITICAL FRAMING RULE:
- Input is the `435x500` yellow Ancient Ruins token back centered in a `500x500` (`1:1`) canvas with pure-black vertical sidebars on the left and right edges.
- PRESERVE those exact pure-black left/right vertical sidebars untouched — do NOT stretch the token horizontally or shift/crop it!

Goal:
True ~2x high-resolution digital restoration of this blurry, heavy cardboard linen-textured Mage Knight Ancient Ruins token back into crisp publication-grade fantasy tabletop art matching the upscaled ruins front faces.

Hard constraints:
- Completely eliminate physical cardboard linen crosshatch grid, halftone grain, and white scan specks while keeping the warm golden-yellow painted hex surface and clean black hexagonal outline.
- Sharpen the central top-down ancient ruined stone temple/columns with crisp painted stone detail and shadows, keeping the exact composition, orientation, and proportions.
- Efficiency rule: Inspect the first result against `{padded}`. If crisp, faithful, and pure-black sidebars are preserved, accept immediately.

If `generate_image` fails with HTTP 503 / no capacity available, do NOT retry inside this turn — call `finish` immediately with `ok=false, retryable_503=true, image_path=""`.
Otherwise call `finish` with `ok=true, retryable_503=false, image_path="<exact absolute path returned by generate_image>"` and a 1-sentence note.
"""
        return padded, None, "1:1", prompt

    if batch == "token_backs":
        prompt = f"""First read `{backup}` at high resolution carefully.
Then edit and upscale `{backup}` using `generate_image` with `AspectRatio: "1:1"` and `ImagePaths: ["{backup}"]`.

Goal:
True 2x high-resolution digital restoration and upscale (`512x512` -> `1024x1024`) of this Mage Knight enemy token back (`{name}`) into crisp, publication-grade tabletop game art matching our high-res `1024x1024` grey keep and violet mage-tower token backs.

Hard constraints:
- Keep the EXACT square canvas solid background color, EXACT centered thin black circle ring at the exact same radius/position (smooth vector-clean circle, zero jagged pixels!), and EXACT central faction icon (`{name}`) in the exact same position, scale, and palette.
- Completely remove pixelation, JPEG blocking, and aliasing while elevating the central painted emblem (dungeon pit / orc scimitar / draconum dragon / white castle) with crisp, faithful painted detail.
- Do NOT add text, numbers, extra borders, or change colors/positions.
- Efficiency rule: Inspect the first result against `{backup}`. If sharp, centered, and faithful, accept immediately.

If `generate_image` fails with HTTP 503 / no capacity available, do NOT retry inside this turn — call `finish` immediately with `ok=false, retryable_503=true, image_path=""`.
Otherwise call `finish` with `ok=true, retryable_503=false, image_path="<exact absolute path returned by generate_image>"` and a 1-sentence note.
"""
        return backup, None, "1:1", prompt

    if batch == "round_boards":
        padded = STAGED_ROOT / "padded_16x9" / batch / f"{name}.png"
        padded.parent.mkdir(parents=True, exist_ok=True)
        subprocess.run(
            ["magick", str(backup), "-background", "#000000", "-gravity", "center", "-extent", "2000x1125", str(padded)],
            check=True,
        )
        prompt = f"""First read `{padded}` at high resolution to inspect every terrain hex, every movement cost number (`2`, `3`, `3`/`5`, `5`/`3`, `4`, `5`, `2`, red `X`, red `X`), and the painted fantasy castle landscape carefully.
Then edit and upscale `{padded}` using `generate_image` with `AspectRatio: "16:9"` and `ImagePaths: ["{padded}"]`.

CRITICAL FRAMING RULE:
- Input is the `2000x989` Mage Knight `{name}` banner letterboxed with pure-black horizontal bars at the top and bottom to form an exact `2000x1125` (`16:9`) canvas.
- PRESERVE those exact pure-black top and bottom letterbox bars untouched — do NOT stretch the banner vertically into the black bars and do NOT crop or shift the artwork!

Goal:
Publication-grade digital art restoration of this heavily scanned, cardboard-linen-textured Mage Knight Day/Night board banner (`{name}`), completely eliminating physical paper/linen crosshatch grain and print halftone dots while keeping the exact atmospheric painted castle landscape and terrain movement cost chart 100% faithful.

Hard constraints:
- Completely remove linen crosshatch texture, halftone dots, JPEG noise, and scan dust across the sky, mountains, castle, foliage, and terrain hexes.
- Preserve EVERY terrain hex on the left and EVERY single number / symbol (`2`, `3`, `3`+`5`, `5`+`3`, `4`, `5`, `2`, `X`, `X`) in its exact position, size, and color without altering a single digit.
- Keep the exact lighting mood and color palette of `{name}` (warm golden sunlit castle for `day_board`, moonlit cyan-blue nocturnal castle for `night_board`).
- Efficiency rule: Inspect the first result against `{padded}`. If clean, grain-free, all digits accurate, and black letterbox bars preserved, accept immediately.

If `generate_image` fails with HTTP 503 / no capacity available, do NOT retry inside this turn — call `finish` immediately with `ok=false, retryable_503=true, image_path=""`.
Otherwise call `finish` with `ok=true, retryable_503=false, image_path="<exact absolute path returned by generate_image>"` and a 1-sentence note.
"""
        return padded, None, "16:9", prompt

    # site_overlays: necropolis & graveyard (256x256 RGBA -> 1024x1024 RGBA)
    pad_bg = "#141920" if name == "necropolis" else "#FFFFFF"
    padded = STAGED_ROOT / "padded_1x1" / batch / f"{name}.png"
    alpha = STAGED_ROOT / "alphas" / batch / f"{name}.png"
    padded.parent.mkdir(parents=True, exist_ok=True)
    alpha.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run(
        ["magick", str(backup), "-background", pad_bg, "-alpha", "remove", "-alpha", "off", str(padded)],
        check=True,
    )
    subprocess.run(["magick", str(backup), "-alpha", "extract", str(alpha)], check=True)
    extra_note = (
        "Preserve the EXACT hexagonal silhouette, the three dark stone pyramids (top one with glowing fiery brazier), the bottom skull entrance, the crisp centered white `2` movement/level numeral, and the pure flat dark-slate `#141920` background outside the hex!"
        if name == "necropolis"
        else "Preserve the EXACT circular mossy green graveyard disc with stone headstones/graves, the soft surrounding mossy-green and pale-pink outer misty wreath, and the pure flat `#FFFFFF` white background outside the silhouette!"
    )
    prompt = f"""First read `{padded}` at high resolution carefully.
Then edit and upscale `{padded}` using `generate_image` with `AspectRatio: "1:1"` and `ImagePaths: ["{padded}"]`.

CRITICAL GEOMETRY & ALIGNMENT RULE:
- Input is a `256x256` (`1:1`) Mage Knight Shades of Tezla top-down map hex overlay (`{name}`) composited onto flat `{pad_bg}`.
- PRESERVE THE EXACT OUTER SILHOUETTE, POSITION, SCALE, AND ALIGNMENT TO THE PIXEL so the original alpha mask fits cleanly with zero shift! Do NOT zoom, shift, rotate, or crop!

Goal:
True 4x high-resolution digital restoration (`256x256` -> `1024x1024`) into razor-sharp top-down painted fantasy tabletop cartography matching our `1024x985` upscaled map tiles.

Hard constraints:
- {extra_note}
- Keep the background outside the silhouette pure flat `{pad_bg}` with NO extra shadows or glows outside the original boundary.
- Efficiency rule: Inspect the first result against `{padded}`. If alignment and details are sharp and faithful, accept immediately.

If `generate_image` fails with HTTP 503 / no capacity available, do NOT retry inside this turn — call `finish` immediately with `ok=false, retryable_503=true, image_path=""`.
Otherwise call `finish` with `ok=true, retryable_503=false, image_path="<exact absolute path returned by generate_image>"` and a 1-sentence note.
"""
    return padded, alpha, "1:1", prompt


def postprocess_item(item: dict, raw_out: Path, alpha_mask: Path | None, dst: Path) -> None:
    batch = item["batch"]
    name = item["id"].split("/", 1)[-1]
    dst.parent.mkdir(parents=True, exist_ok=True)

    if batch == "token_backs" and name == "yellow":
        trim_info = subprocess.check_output(
            ["magick", str(raw_out), "-fuzz", "8%", "-format", "%@", "info:"], text=True
        ).strip()
        tw, th = map(int, trim_info.split("+", 1)[0].split("x"))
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
        return

    if batch == "token_backs":
        subprocess.run(
            ["magick", str(raw_out), "-filter", "Lanczos", "-resize", "1024x1024!", "-strip", str(dst)],
            check=True,
        )
        return

    if batch == "round_boards":
        trim_info = subprocess.check_output(
            ["magick", str(raw_out), "-fuzz", "8%", "-format", "%@", "info:"], text=True
        ).strip()
        tw, th = map(int, trim_info.split("+", 1)[0].split("x"))
        ratio = tw / th if th else 0.0
        if abs(ratio - (2000 / 989)) <= 0.08:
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
                    "2000x989!",
                    "-strip",
                    str(dst),
                ],
                check=True,
            )
        else:
            # Exact mathematical vertical letterbox crop for 2000x989 inside 2000x1125 (height = 87.911% of 16:9 height)
            rw, rh = map(
                int,
                subprocess.check_output(["magick", "identify", "-format", "%wx%h", str(raw_out)], text=True).strip().split("x"),
            )
            crop_h = round(rh * (989 / 1125))
            subprocess.run(
                [
                    "magick",
                    str(raw_out),
                    "-gravity",
                    "center",
                    "-crop",
                    f"{rw}x{crop_h}+0+0",
                    "+repage",
                    "-filter",
                    "Lanczos",
                    "-resize",
                    "2000x989!",
                    "-strip",
                    str(dst),
                ],
                check=True,
            )
        return

    # site_overlays: resize RGB to 1024x1024 and apply upscaled original 256x256 alpha mask
    assert alpha_mask is not None
    subprocess.run(
        [
            "magick",
            "(",
            str(raw_out),
            "-filter",
            "Lanczos",
            "-resize",
            "1024x1024!",
            ")",
            "(",
            str(alpha_mask),
            "-filter",
            "Lanczos",
            "-resize",
            "1024x1024!",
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


async def process_item(item: dict):
    name = item["id"].split("/", 1)[-1]
    rel_staged = f"staged/{item['target_rel']}"
    dst = STAGED_ROOT / rel_staged
    padded, alpha, _ar, prompt = prepare_and_build_prompt(item)

    for attempt in range(MAX_RETRIES + 1):
        try:
            a = agent(
                prompt,
                schema=SCHEMA,
                role=f"Wave7 {name}" + (f" (retry {attempt})" if attempt else ""),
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
                    postprocess_item(item, out_file, alpha, dst)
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
                    log(f"  [OK] {item['id']} -> {dst.name}")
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
pending = [it for it in manifest["items"] if it["wave"] == "wave7_polish" and it["status"] == "pending"]

phase(f"Wave 7 Polish ({len(pending)} pending)")
summary = {"succeeded": [], "failed": [], "quota_exhausted": False, "contact_sheets": []}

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
        log("Stopping early due to HTTP 429 quota exhaustion.")
        break
    else:
        summary["failed"].append(item["id"])
    await asyncio.sleep(3)

for batch, tile_w, tile_h, cols in (
    ("token_backs", 340, 340, 2),
    ("round_boards", 560, 277, 1),
    ("site_overlays", 360, 360, 2),
):
    cs_out = STAGED_ROOT / "contact-sheets" / f"wave7_{batch}.png"
    try:
        subprocess.run(
            [
                "python3",
                "scripts/upscale/contact_sheet.py",
                "--wave",
                "wave7_polish",
                "--batch",
                batch,
                "--tile-width",
                str(tile_w),
                "--tile-height",
                str(tile_h),
                "--cols",
                str(cols),
                "--out",
                str(cs_out),
            ],
            cwd=str(WORKTREE),
            check=True,
        )
        if cs_out.exists():
            brain_copy = BRAIN_DIR / f"wave7_{batch}_contact_sheet.png"
            shutil.copy2(cs_out, brain_copy)
            summary["contact_sheets"].append(str(brain_copy))
            log(f"Built contact sheet: {brain_copy}")
    except Exception as exc:
        log(f"Contact sheet skipped/failed for {batch}: {exc}")

phase("Summary")
log(json.dumps(summary, indent=2))
print(json.dumps(summary))
