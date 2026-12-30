"""
Antigravity run_workflow script for Wave 2 (Enemies, 512x512 -> 1024x1024 exact 1:1).

Always sources from untouched 512x512 scans in enemies-original/ / _local/sprites/enemies/.

Args:
  offset: int       (start index into Wave 2 items, default 0)
  limit: int        (max items in this chunk, default 24)
  chunk_name: str   (e.g. "chunk1" for contact sheet filename)
  brain_dir: str    (artifact directory for copying contact sheets)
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

OFFSET = int(args.get("offset", 0))
LIMIT = int(args.get("limit", 24))
CHUNK_NAME = str(args.get("chunk_name", f"chunk_{OFFSET}_{OFFSET + LIMIT}"))
BRAIN_DIR = Path(args.get("brain_dir", str(BRAIN_ROOT / CONVERSATION_ID)))
MAX_RETRIES = int(args.get("max_retries", 5))
BACKOFF_SECONDS = [35, 60, 90, 120, 150]

ENEMY_GLOSSARY = """Mage Knight Enemy Token Iconography Reference (preserve ONLY icons actually present in the source image):
- Circular shape: perfectly round token centered in exact 1:1 frame with its crisp thin solid black circular outer ring matching the exact diameter of the source.
- Outside the black circle (4 corner areas): PURE SOLID CLEAN WHITE (`#FFFFFF`) — NO checkerboard pattern, NO drop shadow, NO glow outside the circle!
- Art style: clean, rich hand-painted fantasy board game illustration brushwork (remove low-res blur, scan softness, and JPEG artifacts; do NOT add gritty charcoal/pencil noise or heavy paper grain).
- Top center — Armor: dark gunmetal spiked breastplate/cuirass icon with bold crisp white numeral (may have a small shield/elusive/double-armor variant if shown in source).
- Fortified / Double Fortified: grey stone castle battlement/tower silhouette behind or next to the armor icon (1 or 2 towers).
- Resistance pentagons (next to armor):
  * Physical Resistance: grey metallic pentagon with broken sword or grey fist/shield emblem.
  * Fire Resistance: crimson-red pentagon with bright orange-yellow flames inside.
  * Ice Resistance: icy-blue pentagon with frosty white-and-blue hanging icicle cluster (NEVER simplify into a triangle or folded paper wedge!).
- Left side — Attack(s) (may have 1, 2, or 3 stacked/grouped attacks, or Summoner portal):
  * Physical Attack: rocky grey/tan clenched fist with bold dark/white numeral.
  * Fire Attack: fiery orange-red flame circle with bold numeral.
  * Ice Attack: frosty icy-blue ring with hanging icicles and bold numeral.
  * Cold Fire Attack: circular badge with flames rising from top half and icy blue ring with dripping icicles on bottom half, bold numeral in center.
  * Summoner: swirling glowing purple/green/blue magical summoning portal vortex (no number).
- Right side — Special Abilities (preserve exact icons present):
  * Swift: winged golden/silver boot.
  * Brutal: menacing red-orange skull.
  * Poison: vivid green glowing droplet containing a dark skull.
  * Paralyze: pale grey marble/stone classical statue torso/bust of a bald figure.
  * Assassination: diagonal silver dagger dripping bright red blood along the blade.
  * Vampiric: dark red fanged bat/skull or bloody fangs icon.
  * Cumbersome: ball-and-chain / heavy grey weight icon.
  * Arcane Immunity: glowing purple/silver ward shield or rune symbol.
  * Defend: metallic shield icon with numeral.
- Bottom center — Fame reward: weathered crimson-red pentagonal/tattered banner with ornate golden numeral (plus optional green/red/white reputation or special icon beside it if present in source).
"""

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


async def process_enemy(item: dict) -> bool:
    src = MAIN_REPO / item["source_rel"]
    rel_staged = f"staged/{item['target_rel']}"
    dst = STAGED_ROOT / rel_staged
    enemy_name = item["id"].split("/", 1)[-1]
    extra_note = item.get("notes", "")
    gray_hint = ""
    if enemy_name.endswith("_gray"):
        gray_hint = (
            "\nSPECIAL VARIANT NOTE: This is the `_gray` Keep/Grey token variant of the enemy. "
            "Shift ONLY the circular interior token background tint to cool stone-grey (matching Mage Knight grey-tier Keep enemy tokens) "
            "while keeping the creature artwork, all icons, all numbers, and colors 100% faithful to the source!"
        )
    elif extra_note:
        gray_hint = f"\nNOTE: {extra_note}"

    prompt = f"""First read `{src}` at high resolution to inspect every creature detail, status icon, resistance pentagon, attack badge, armor value, and fame banner carefully.
Then edit and upscale `{src}` using `generate_image` with `AspectRatio: "1:1"` and `ImagePaths: ["{src}"]`.

Goal: True high-resolution 1:1 digital restoration and upscale of this blurry 512x512 scanned Mage Knight circular enemy token (`{enemy_name}`) into crisp 1024x1024 hand-painted fantasy board game artwork while staying 100% faithful to every icon, number, pose, face, and color.

Hard constraints:
- Exact `1:1` aspect ratio. Keep the circular token perfectly round, centered, with its crisp thin solid black circular outer border matching the exact diameter of the source.
- Outside the circular black border (the four corner areas): pure solid clean white (`#FFFFFF`) — NO checkerboard, NO drop shadow, NO glow outside the circle.
- Preserve EVERY gameplay number, resistance shield, attack type/count, special ability icon, fame banner, and creature pose with 100% accuracy.
- Efficiency rule: Inspect the first generated image against the source. If all icons, numbers, and borders are accurate and clean, accept it immediately (do NOT burn a second `generate_image` call unless there is a genuine icon/number/border error).{gray_hint}

{ENEMY_GLOSSARY}

If `generate_image` fails with HTTP 503 / no capacity available, do NOT retry inside this turn — call `finish` immediately with `ok=false, retryable_503=true, image_path=""`.
Otherwise call `finish` with `ok=true, retryable_503=false, image_path="<exact absolute path returned by generate_image>"` and a 1-sentence note.
"""

    for attempt in range(MAX_RETRIES + 1):
        try:
            a = agent(
                prompt,
                schema=SCHEMA,
                role=f"Enemy {enemy_name}" + (f" (retry {attempt})" if attempt else ""),
                type_name="image-generator",
            )
            res = await a
        except Exception as exc:
            err_s = str(exc)
            if "429" in err_s or "RESOURCE_EXHAUSTED" in err_s or "quota" in err_s.lower():
                log(f"  [QUOTA_429] {enemy_name}: {err_s[:200]}")
                return "quota_429"
            log(f"  [WARN] {enemy_name} attempt {attempt} raised: {err_s[:160]}")
            if attempt < MAX_RETRIES:
                wait = BACKOFF_SECONDS[min(attempt, len(BACKOFF_SECONDS) - 1)]
                await asyncio.sleep(wait)
                continue
            return False

        if res.get("ok"):
            out_file = resolve_output_file(res.get("image_path", ""), a.conversation_id)
            if out_file is not None:
                try:
                    dst.parent.mkdir(parents=True, exist_ok=True)
                    shutil.copy2(out_file, dst)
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
                    log(f"  [OK] {enemy_name} -> {dst.name}")
                    return True
                except Exception as exc:
                    log(f"  [FAIL] {enemy_name} postprocess/mark error: {str(exc)[:180]}")
                    return False
            log(f"  [WARN] {enemy_name}: ok=True but output file not found ({res.get('image_path')})")

        if res.get("retryable_503") and attempt < MAX_RETRIES:
            wait = BACKOFF_SECONDS[min(attempt, len(BACKOFF_SECONDS) - 1)]
            log(f"  [503] {enemy_name}: cooling down {wait}s before retry {attempt + 1}/{MAX_RETRIES}")
            await asyncio.sleep(wait)
            continue

        notes = res.get("notes", "")
        if "429" in notes or "RESOURCE_EXHAUSTED" in notes or "quota" in notes.lower():
            log(f"  [QUOTA_429] {enemy_name}: {notes[:200]}")
            return "quota_429"

        log(f"  [FAIL] {enemy_name}: {notes[:160]}")
        return False
    return False


manifest = json.loads(MANIFEST_PATH.read_text(encoding="utf-8"))
all_enemies = [it for it in manifest["items"] if it["wave"] == "wave2_enemies"]
slice_items = all_enemies[OFFSET : OFFSET + LIMIT]
pending = [it for it in slice_items if it["status"] == "pending"]

phase(f"Wave 2 — Enemies {CHUNK_NAME} ({len(pending)} pending of {len(slice_items)})")
summary = {"chunk": CHUNK_NAME, "succeeded": [], "failed": [], "quota_exhausted": False, "contact_sheet": ""}

for item in pending:
    outcome = await process_enemy(item)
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

cs_out = STAGED_ROOT / "contact-sheets" / f"wave2_enemies_{CHUNK_NAME}.png"
try:
    subprocess.run(
        [
            "python3",
            "scripts/upscale/contact_sheet.py",
            "--wave",
            "wave2_enemies",
            "--batch",
            "enemies",
            "--offset",
            str(OFFSET),
            "--limit",
            str(LIMIT),
            "--tile-width",
            "340",
            "--tile-height",
            "340",
            "--cols",
            "2",
            "--out",
            str(cs_out),
        ],
        cwd=str(WORKTREE),
        check=True,
    )
    if cs_out.exists():
        brain_copy = BRAIN_DIR / f"wave2_enemies_{CHUNK_NAME}_contact_sheet.png"
        shutil.copy2(cs_out, brain_copy)
        summary["contact_sheet"] = str(brain_copy)
        log(f"Built contact sheet: {brain_copy}")
except Exception as exc:
    log(f"Contact sheet failed for {CHUNK_NAME}: {exc}")

phase("Summary")
log(json.dumps(summary, indent=2))
print(json.dumps(summary))
