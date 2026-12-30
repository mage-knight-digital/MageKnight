"""
Antigravity run_workflow script for Wave 1 (Skills, 450x300 -> 1248x832 exact 3:2).

Args:
  batches: list[str]  (e.g. ["braevalar", "norowas", "goldyx"])
  brain_dir: str      (artifact directory for copying contact sheets)
  max_retries: int    (default 5)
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

BATCHES = args.get("batches", [])
BRAIN_DIR = Path(args.get("brain_dir", str(BRAIN_ROOT / CONVERSATION_ID)))
MAX_RETRIES = int(args.get("max_retries", 5))
BACKOFF_SECONDS = [35, 60, 90, 120, 150]

SKILL_GLOSSARY = """Mage Knight Skill Token Iconography Reference (use ONLY icons actually present in the source image):
- Background: smooth painterly swirled hero color filling exact 3:2 edge-to-edge (remove ALL cardboard linen embossing grid, halftone dots, JPEG blockiness, and scan borders).
- Flip / once-per-round arrow: 3D curved orange-to-yellow ribbon arrow curving downward.
- Co-op / interactive ring: 3 curved yellow-gold arc arrows around a central flip arrow; white stylized mask/face icon for other players.
- Mana tokens (circular discs): Red (glowing red-and-white 3-petal trifoil flame), Blue (glowing light-blue 6-petal floral/snowflake), Green (vibrant green disc with pale leafy wolf/forest face), White (silver-grey disc with white 3-arm spiral vortex), Gold (radiant yellow-gold sun with rays), Black (dark charcoal beveled ring with silver-white crescent moon).
- Mana crystal: translucent faceted colored crystal shard tapering down.
- Wound card: dark mottled crimson-brown rounded card with glossy red teardrop blood drop.
- Deed card back: warm golden-amber glowing card showing dark silhouetted horned warrior holding a sword diagonally across with a small dark-grey/steel banner bar along the bottom edge.
- Influence icon: dark solid-black stylized theatrical face/profile silhouette framed by ornate swirling silvery-grey scroll filigree.
- Movement icon: angled dark leather medieval boot with horizontal speed streaks.
- Attack icons: crossed steel broadswords (Physical), flaming orange-red sword (Fire), frosty icy blue sword with dripping icicles (Ice), flaming+icy crossed swords (Cold Fire), bow/arrow (Ranged), wooden/iron medieval catapult (Siege).
- Shield / Block icons: metallic kite shield (Physical), flaming shield (Fire), frosty ice shield (Ice).
- Terrain hexes: forest (trees), hills (brown rocky hills), plains (green/tan grass), desert (sand dunes), swamp (dark murky water/reeds), wasteland (cracked dark earth), mountains (grey/snowy peaks), lake (blue water).
- Day / Night: radiant sun (Day), white crescent moon with dark shadow disc (Night).
- Level/armor/hand token: weathered tan octagon containing armor breastplate with white number, orange/dark card with white number, and small level range beneath.
- Keep authentic tactile hand-painted fantasy board game graphic style (rich contrast and subtle drop shadows, NOT flat sterile vector clip-art).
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
    candidates = [BRAIN_DIR / p.name]
    if conv_id:
        candidates.append(BRAIN_ROOT / conv_id / p.name)
    for c in candidates:
        if c.exists():
            return c
    return None


async def process_skill(item: dict) -> bool:
    src = MAIN_REPO / item["source_rel"]
    rel_staged = f"staged/{item['target_rel']}"
    dst = STAGED_ROOT / rel_staged
    skill_name = item["id"].split("/", 1)[-1]
    qa_hint = f"\nSPECIAL QA NOTE FOR REDO: {item['qa_notes']}" if item.get("qa_notes") else ""

    prompt = f"""First read `{src}` at high resolution to inspect every icon, numeral, symbol, and color carefully.
Then edit and upscale `{src}` using `generate_image` with `AspectRatio: "3:2"` and `ImagePaths: ["{src}"]`.

Goal: True high-resolution digital restoration and upscale of this blurry 450x300 scanned Mage Knight skill token (`{skill_name}`) into crisp, publication-grade digital fantasy board game graphic artwork while staying 100% faithful to every icon, number, position, proportion, and color.

Hard constraints:
- Exact `3:2` aspect ratio filled edge-to-edge identically to the source — NO added borders, NO cropping, NO shifting.
- Completely eliminate physical cardboard linen dot/grid embossing, halftone print dots, JPEG noise, and blur.
- Preserve every icon, number, arrow, terrain hex, symbol, dot count, and color 100% faithfully.
- Efficiency rule: Inspect the first generated image against the source. If it is faithful, clean, and free of icon/number errors, accept it immediately (do NOT run a second `generate_image` call unless there is a real icon/number defect or border artifact).{qa_hint}

{SKILL_GLOSSARY}

If `generate_image` fails with HTTP 503 / no capacity available, do NOT retry inside this turn — call `finish` immediately with `ok=false, retryable_503=true, image_path=""`.
Otherwise call `finish` with `ok=true, retryable_503=false, image_path="<exact absolute path returned by generate_image>"` and a 1-sentence note.
"""

    for attempt in range(MAX_RETRIES + 1):
        try:
            a = agent(
                prompt,
                schema=SCHEMA,
                role=f"Skill {skill_name}" + (f" (retry {attempt})" if attempt else ""),
                type_name="image-generator",
            )
            res = await a
        except Exception as exc:
            err_s = str(exc)
            if "429" in err_s or "RESOURCE_EXHAUSTED" in err_s or "quota" in err_s.lower():
                log(f"  [QUOTA_429] {skill_name}: {err_s[:200]}")
                return "quota_429"
            log(f"  [WARN] {skill_name} attempt {attempt} raised: {err_s[:160]}")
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
                    log(f"  [OK] {skill_name} -> {dst.name}")
                    return True
                except Exception as exc:
                    log(f"  [FAIL] {skill_name} postprocess/mark error: {str(exc)[:180]}")
                    return False
            log(f"  [WARN] {skill_name}: ok=True but output file not found ({res.get('image_path')})")

        if res.get("retryable_503") and attempt < MAX_RETRIES:
            wait = BACKOFF_SECONDS[min(attempt, len(BACKOFF_SECONDS) - 1)]
            log(f"  [503] {skill_name}: cooling down {wait}s before retry {attempt + 1}/{MAX_RETRIES}")
            await asyncio.sleep(wait)
            continue

        notes = res.get("notes", "")
        if "429" in notes or "RESOURCE_EXHAUSTED" in notes or "quota" in notes.lower():
            log(f"  [QUOTA_429] {skill_name}: {notes[:200]}")
            return "quota_429"

        log(f"  [FAIL] {skill_name}: {notes[:160]}")
        return False
    return False


manifest = json.loads(MANIFEST_PATH.read_text(encoding="utf-8"))
summary = {"succeeded": [], "failed": [], "quota_exhausted": False, "contact_sheets": []}

for batch in BATCHES:
    if summary["quota_exhausted"]:
        break
    phase(f"Wave 1 — {batch.title()} Skills")
    pending = [
        it
        for it in manifest["items"]
        if it["wave"] == "wave1_skills" and it["batch"] == batch and it["status"] == "pending"
    ]
    log(f"Batch `{batch}`: {len(pending)} pending skill(s)")
    for item in pending:
        outcome = await process_skill(item)
        if outcome is True:
            summary["succeeded"].append(item["id"])
        elif outcome == "quota_429":
            summary["failed"].append(item["id"])
            summary["quota_exhausted"] = True
            log("Stopping batch early due to HTTP 429 quota exhaustion.")
            break
        else:
            summary["failed"].append(item["id"])
        # Gentle 3s pacing between requests to stay under Nano Banana burst threshold
        await asyncio.sleep(3)

    # Refresh manifest and build contact sheet if any staged items exist
    cs_out = STAGED_ROOT / "contact-sheets" / f"wave1_skills_{batch}.png"
    try:
        subprocess.run(
            [
                "python3",
                "scripts/upscale/contact_sheet.py",
                "--wave",
                "wave1_skills",
                "--batch",
                batch,
                "--tile-width",
                "420",
                "--tile-height",
                "280",
            ],
            cwd=str(WORKTREE),
            check=True,
        )
        if cs_out.exists():
            brain_copy = BRAIN_DIR / f"wave1_skills_{batch}_contact_sheet.png"
            shutil.copy2(cs_out, brain_copy)
            summary["contact_sheets"].append(str(brain_copy))
            log(f"Built contact sheet: {brain_copy}")
    except Exception as exc:
        log(f"Contact sheet failed for {batch}: {exc}")

phase("Summary")
log(json.dumps(summary, indent=2))
print(json.dumps(summary))
