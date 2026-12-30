"""
Antigravity run_workflow script for Waves 3-5 (1000x1400 5:7 cards, tactics, units).

Uses the exact pad-to-3:4 (1050x1400) -> Nano Banana -> trim + Lanczos 1000x1400 pipeline.

Args:
  wave: str         (e.g. "wave3_tactics_misc", "wave4_basic_and_spells")
  batch: str        (e.g. "tactics", "misc_cards", "basic_actions", "spells")
  offset: int       (default 0)
  limit: int        (default 16)
  chunk_name: str   (optional label for contact sheet)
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

WAVE = str(args["wave"])
BATCH = str(args["batch"])
OFFSET = int(args.get("offset", 0))
LIMIT = int(args.get("limit", 16))
CHUNK_NAME = str(args.get("chunk_name", f"{BATCH}_{OFFSET}_{OFFSET + LIMIT}"))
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


def ensure_padded_input(item: dict) -> Path:
    card_id = item["id"].split("/", 1)[-1]
    if item["kind"] == "atlas_cell":
        sheet = item["sheet"]
        padded = STAGED_ROOT / "padded_3x4" / sheet / f"{card_id}.png"
        if not padded.exists():
            subprocess.run(
                ["python3", "scripts/upscale/atlas_ops.py", "extract", "--sheet", sheet],
                cwd=str(WORKTREE),
                check=True,
            )
        return padded
    else:
        src = MAIN_REPO / item["source_rel"]
        padded = STAGED_ROOT / "padded_3x4" / "misc_cards" / f"{card_id}.png"
        padded.parent.mkdir(parents=True, exist_ok=True)
        if not padded.exists():
            subprocess.run(
                [
                    "magick",
                    str(src),
                    "-background",
                    "#000000",
                    "-gravity",
                    "center",
                    "-extent",
                    "1050x1400",
                    str(padded),
                ],
                check=True,
            )
        return padded


async def process_card(item: dict) -> bool:
    card_id = item["id"].split("/", 1)[-1]
    padded_src = ensure_padded_input(item)
    if item["kind"] == "atlas_cell":
        rel_staged = f"staged/atlas/{item['sheet']}/{card_id}.png"
    else:
        rel_staged = f"staged/{item['target_rel']}"
    dst = STAGED_ROOT / rel_staged

    prompt = f"""First read `{padded_src}` at high resolution to inspect ALL artwork, icons, mana symbols, numbers, borders, and EVERY SINGLE WORD and punctuation mark of card text.
Then edit and upscale `{padded_src}` using `generate_image` with `AspectRatio: "3:4"` and `ImagePaths: ["{padded_src}"]`.

CRITICAL FRAMING RULE:
- The input image is ALREADY padded to exact `3:4` (`1050x1400`) with thin pure-black vertical sidebars on the far left and far right edges so that the `5:7` card sits centered inside without distortion.
- PRESERVE THOSE EXACT THIN PURE-BLACK VERTICAL SIDEBARS on the left and right edges untouched — do NOT stretch the card horizontally into the black sidebars, do NOT crop, zoom, or shift the card!

Goal:
High-resolution digital restoration and de-screening of this scanned Mage Knight board game card (`{card_id}`), completely removing physical cardstock linen crosshatch embossing, halftone print dots, scan grain, and compression softness while remaining 100% faithful to the original artwork, layout, colors, icons, and text.

Hard constraints:
- Preserve ALL text 100% VERBATIM with razor-sharp, clean serif typography matching the original font, weight, line breaks, capitalization, numbers, punctuation, parentheses, colons, and tiny corner card number (`XX/377`) — ZERO typos, ZERO garbled letters!
- Preserve all hand-painted fantasy artwork, portraits, ornate scrollwork borders, mana emblems, cost/attack/block/move/influence icons, level/influence/armor badges, and subtle parchment/watercolor box textures cleanly and sharply without redesign or added/removed elements.
- Efficiency rule: Inspect the generated image against `{padded_src}` carefully (especially every line of text and all numbers/icons!). If text, icons, artwork, and black sidebars are all clean and accurate, accept it immediately without running a second generation. If there is a typo, garbled symbol, or stretched/missing sidebar, regenerate once to fix it.

If `generate_image` fails with HTTP 503 / no capacity available, do NOT retry inside this turn — call `finish` immediately with `ok=false, retryable_503=true, image_path=""`.
Otherwise call `finish` with `ok=true, retryable_503=false, image_path="<exact absolute path returned by generate_image>"` and a 1-sentence note confirming text/icon accuracy.
"""

    for attempt in range(MAX_RETRIES + 1):
        try:
            a = agent(
                prompt,
                schema=SCHEMA,
                role=f"Card {card_id}" + (f" (retry {attempt})" if attempt else ""),
                type_name="image-generator",
            )
            res = await a
        except Exception as exc:
            err_s = str(exc)
            if "429" in err_s or "RESOURCE_EXHAUSTED" in err_s or "quota" in err_s.lower():
                log(f"  [QUOTA_429] {card_id}: {err_s[:200]}")
                return "quota_429"
            log(f"  [WARN] {card_id} attempt {attempt} raised: {err_s[:160]}")
            if attempt < MAX_RETRIES:
                wait = BACKOFF_SECONDS[min(attempt, len(BACKOFF_SECONDS) - 1)]
                await asyncio.sleep(wait)
                continue
            return False

        if res.get("ok"):
            out_file = resolve_output_file(res.get("image_path", ""), a.conversation_id)
            if out_file is not None:
                try:
                    subprocess.run(
                        [
                            "python3",
                            "scripts/upscale/atlas_ops.py",
                            "postprocess",
                            "--input",
                            str(out_file),
                            "--output",
                            str(dst),
                        ],
                        cwd=str(WORKTREE),
                        check=True,
                    )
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
                    log(f"  [OK] {card_id} -> {dst.name}")
                    return True
                except Exception as exc:
                    log(f"  [FAIL] {card_id} postprocess/mark error: {str(exc)[:180]}")
                    return False
            log(f"  [WARN] {card_id}: ok=True but output file not found ({res.get('image_path')})")

        if res.get("retryable_503") and attempt < MAX_RETRIES:
            wait = BACKOFF_SECONDS[min(attempt, len(BACKOFF_SECONDS) - 1)]
            log(f"  [503] {card_id}: cooling down {wait}s before retry {attempt + 1}/{MAX_RETRIES}")
            await asyncio.sleep(wait)
            continue

        notes = res.get("notes", "")
        if "429" in notes or "RESOURCE_EXHAUSTED" in notes or "quota" in notes.lower():
            log(f"  [QUOTA_429] {card_id}: {notes[:200]}")
            return "quota_429"

        log(f"  [FAIL] {card_id}: {notes[:160]}")
        return False
    return False


manifest = json.loads(MANIFEST_PATH.read_text(encoding="utf-8"))
batch_items = [it for it in manifest["items"] if it["wave"] == WAVE and it["batch"] == BATCH]
slice_items = batch_items[OFFSET : OFFSET + LIMIT]
pending = [it for it in slice_items if it["status"] == "pending"]

phase(f"{WAVE} — {CHUNK_NAME} ({len(pending)} pending of {len(slice_items)})")
summary = {"wave": WAVE, "batch": BATCH, "chunk": CHUNK_NAME, "succeeded": [], "failed": [], "quota_exhausted": False, "contact_sheet": ""}

for item in pending:
    outcome = await process_card(item)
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

cs_out = STAGED_ROOT / "contact-sheets" / f"{WAVE}_{CHUNK_NAME}.png"
try:
    subprocess.run(
        [
            "python3",
            "scripts/upscale/contact_sheet.py",
            "--wave",
            WAVE,
            "--batch",
            BATCH,
            "--offset",
            str(OFFSET),
            "--limit",
            str(LIMIT),
            "--tile-width",
            "350",
            "--tile-height",
            "490",
            "--cols",
            "2",
            "--out",
            str(cs_out),
        ],
        cwd=str(WORKTREE),
        check=True,
    )
    if cs_out.exists():
        brain_copy = BRAIN_DIR / f"{WAVE}_{CHUNK_NAME}_contact_sheet.png"
        shutil.copy2(cs_out, brain_copy)
        summary["contact_sheet"] = str(brain_copy)
        log(f"Built contact sheet: {brain_copy}")
except Exception as exc:
    log(f"Contact sheet failed for {CHUNK_NAME}: {exc}")

phase("Summary")
log(json.dumps(summary, indent=2))
print(json.dumps(summary))
