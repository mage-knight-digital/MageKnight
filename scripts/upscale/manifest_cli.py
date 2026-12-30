#!/usr/bin/env python3
"""
Resumable asset-upscale manifest and batch helper.

Tracks every Mage Knight asset slated for Nano Banana restoration across waves:
  pending -> generated -> verified -> installed -> published_r2

Binary staged outputs and contact sheets live outside git and outside
packages/client/public/assets/ at:
  <main-repo>/_local/asset-upscale/
"""

from __future__ import annotations

import argparse
import fcntl
import hashlib
import json
import os
import shutil
import subprocess
import tempfile
from collections import Counter, defaultdict
from collections.abc import Iterator
from contextlib import contextmanager
from pathlib import Path
from typing import Any

VALID_STATUSES = ("pending", "generated", "verified", "installed", "published_r2")

# Known filename differences between packages/client/public/assets/enemies/
# and the untouched 512x512 scans in enemies-original/ / _local/sprites/enemies/.
ENEMY_ORIGINAL_ALIASES: dict[str, str] = {
    "corrupted_priests.jpg": "corruped_priests.jpg",
    "elemental_priests.jpg": "elemental_priestesses.jpg",
    "grim_legionnaries.jpg": "grim_legionnaires.jpg",
    "orc_skirmishers.jpg": "ork_skirmishers.jpg",
    "orc_stonethrowers.jpg": "ork_stonethrower.jpg",
    "orc_tracker.jpg": "ork_tracker.jpg",
    "orc_war_beasts.jpg": "ork_war_beasts.jpg",
    "shocktroops_gray.jpg": "shocktroops.jpg",
    "thugs_gray.jpg": "thugs.jpg",
}


def get_repo_roots() -> tuple[Path, Path]:
    """Return (current_worktree_root, main_repo_root)."""
    worktree = Path(
        subprocess.check_output(
            ["git", "rev-parse", "--show-toplevel"], text=True
        ).strip()
    )
    porcelain = subprocess.check_output(
        ["git", "worktree", "list", "--porcelain"], text=True
    )
    main_repo = worktree
    for line in porcelain.splitlines():
        if line.startswith("worktree "):
            main_repo = Path(line.removeprefix("worktree ").strip())
            break
    return worktree, main_repo


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def image_dims(path: Path) -> str:
    out = subprocess.check_output(
        ["magick", "identify", "-format", "%wx%h", str(path)], text=True
    ).strip()
    return out


def manifest_path(worktree: Path) -> Path:
    return worktree / "scripts" / "upscale" / "manifest.json"


def staging_root(main_repo: Path) -> Path:
    return main_repo / "_local" / "asset-upscale"


def load_manifest(worktree: Path) -> dict[str, Any]:
    path = manifest_path(worktree)
    if not path.exists():
        raise SystemExit(f"Manifest not found: {path}. Run `init` first.")
    return json.loads(path.read_text(encoding="utf-8"))


@contextmanager
def manifest_lock(worktree: Path) -> Iterator[None]:
    """Serialize read-modify-write operations on manifest.json across concurrent workflows."""
    key = hashlib.sha256(str(manifest_path(worktree).resolve()).encode("utf-8")).hexdigest()[:12]
    lock_path = Path(tempfile.gettempdir()) / f"mk-upscale-manifest-{key}.lock"
    with lock_path.open("a+", encoding="utf-8") as lock_file:
        fcntl.flock(lock_file.fileno(), fcntl.LOCK_EX)
        try:
            yield
        finally:
            fcntl.flock(lock_file.fileno(), fcntl.LOCK_UN)


def save_manifest(worktree: Path, data: dict[str, Any]) -> None:
    path = manifest_path(worktree)
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_name(f".{path.name}.{os.getpid()}.tmp")
    tmp.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")
    tmp.replace(path)


def discover_items(main_repo: Path) -> list[dict[str, Any]]:
    """Build the ordered catalog of all upscale targets across Waves 1-5."""
    assets_dir = main_repo / "packages" / "client" / "public" / "assets"
    orig_sprites = main_repo / "_local" / "sprites"
    atlas_json = json.loads((assets_dir / "atlas.json").read_text(encoding="utf-8"))
    items: list[dict[str, Any]] = []

    # Wave 1: Skills (80 files, 8 heroes x 10, exact 3:2)
    skills_dir = assets_dir / "skills"
    for p in sorted(skills_dir.glob("*.jpg")):
        hero = p.stem.split("_", 1)[0]
        orig = orig_sprites / "skills" / p.name
        src = orig if orig.exists() else p
        items.append(
            {
                "id": f"skills/{p.stem}",
                "wave": "wave1_skills",
                "batch": hero,
                "kind": "file",
                "target_rel": f"skills/{p.name}",
                "source_rel": str(src.relative_to(main_repo)),
                "source_dims": "450x300",
                "target_dims": "1248x832",
                "aspect_ratio": "3:2",
                "pad_to_3x4": False,
                "status": "pending",
            }
        )

    # Wave 2: Enemies (from untouched 512x512 originals, exact 1:1)
    enemies_dir = assets_dir / "enemies"
    enemies_orig = assets_dir / "enemies-original"
    for p in sorted(enemies_dir.glob("*.jpg")):
        orig_name = ENEMY_ORIGINAL_ALIASES.get(p.name, p.name)
        src_candidates = [
            enemies_orig / orig_name,
            orig_sprites / "enemies" / orig_name,
        ]
        src = next((c for c in src_candidates if c.exists()), None)
        if src is None:
            raise SystemExit(
                f"Untouched 512x512 enemy original not found for {p.name} "
                f"(checked {[str(c) for c in src_candidates]}). "
                "Refusing to fall back to active enemy asset."
            )
        items.append(
            {
                "id": f"enemies/{p.stem}",
                "wave": "wave2_enemies",
                "batch": "enemies",
                "kind": "file",
                "target_rel": f"enemies/{p.name}",
                "source_rel": str(src.relative_to(main_repo)),
                "source_dims": "512x512",
                "target_dims": "1024x1024",
                "aspect_ratio": "1:1",
                "pad_to_3x4": False,
                "status": "pending",
                "notes": (
                    f"Gray variant of {orig_name}; keep gray background"
                    if p.stem.endswith("_gray")
                    else ""
                ),
            }
        )

    # Wave 3: Tactics (12) + Wound (1) + Card Back (1)
    tactics = atlas_json["cards"].get("tactics", {})
    for card_id, pos in tactics.items():
        if card_id.startswith("_") or not isinstance(pos, dict):
            continue
        items.append(
            {
                "id": f"tactics/{card_id}",
                "wave": "wave3_tactics_misc",
                "batch": "tactics",
                "kind": "atlas_cell",
                "sheet": "tactics",
                "target_rel": "atlas/tactics/tactics_spritesheet.png",
                "col": pos["col"],
                "row": pos["row"],
                "source_dims": "1000x1400",
                "target_dims": "1000x1400",
                "aspect_ratio": "3:4",
                "pad_to_3x4": True,
                "status": "pending",
            }
        )
    for name in ("wound.jpg", "card_back.jpg"):
        p = assets_dir / "atlas" / "cards" / name
        if p.exists():
            items.append(
                {
                    "id": f"cards/{p.stem}",
                    "wave": "wave3_tactics_misc",
                    "batch": "misc_cards",
                    "kind": "file",
                    "target_rel": f"atlas/cards/{name}",
                    "source_rel": str(p.relative_to(main_repo)),
                    "source_dims": "1000x1400",
                    "target_dims": "1000x1400",
                    "aspect_ratio": "3:4",
                    "pad_to_3x4": True,
                    "status": "pending",
                }
            )

    # Wave 4: Basic Actions (28) + Spells (24)
    for cat in ("basic_actions", "spells"):
        sheet_info = atlas_json["sheets"][cat]
        for card_id, pos in atlas_json["cards"][cat].items():
            if card_id.startswith("_") or not isinstance(pos, dict):
                continue
            items.append(
                {
                    "id": f"{cat}/{card_id}",
                    "wave": "wave4_basic_and_spells",
                    "batch": cat,
                    "kind": "atlas_cell",
                    "sheet": cat,
                    "target_rel": sheet_info["file"],
                    "col": pos["col"],
                    "row": pos["row"],
                    "source_dims": "1000x1400",
                    "target_dims": "1000x1400",
                    "aspect_ratio": "3:4",
                    "pad_to_3x4": True,
                    "status": "pending",
                }
            )

    # Wave 5: Units (30), Artifacts (25), Advanced Actions (44)
    for unit_tier, sheet_key in (("regular", "units_regular"), ("elite", "units_elite")):
        sheet_info = atlas_json["sheets"][sheet_key]
        for unit_id, pos in atlas_json["units"][unit_tier].items():
            if unit_id.startswith("_") or not isinstance(pos, dict):
                continue
            items.append(
                {
                    "id": f"{sheet_key}/{unit_id}",
                    "wave": "wave5_units_artifacts_advanced",
                    "batch": sheet_key,
                    "kind": "atlas_cell",
                    "sheet": sheet_key,
                    "target_rel": sheet_info["file"],
                    "col": pos["col"],
                    "row": pos["row"],
                    "even_odd": True,
                    "source_dims": "1000x1400",
                    "target_dims": "1000x1400",
                    "aspect_ratio": "3:4",
                    "pad_to_3x4": True,
                    "status": "pending",
                }
            )

    for cat in ("artifacts", "advanced_actions"):
        sheet_info = atlas_json["sheets"][cat]
        for card_id, pos in atlas_json["cards"][cat].items():
            if card_id.startswith("_") or not isinstance(pos, dict):
                continue
            items.append(
                {
                    "id": f"{cat}/{card_id}",
                    "wave": "wave5_units_artifacts_advanced",
                    "batch": cat,
                    "kind": "atlas_cell",
                    "sheet": cat,
                    "target_rel": sheet_info["file"],
                    "col": pos["col"],
                    "row": pos["row"],
                    "even_odd": bool(sheet_info.get("hasEvenOddLayout", False)),
                    "source_dims": "1000x1400",
                    "target_dims": "1000x1400",
                    "aspect_ratio": "3:4",
                    "pad_to_3x4": True,
                    "status": "pending",
                }
            )

    # Wave 6: Map Tiles (27, 550x529 RGBA -> 1024x985 RGBA) & Ruins Tokens (15, 435x500 -> 891x1024)
    tiles_dir = assets_dir / "tiles"
    for p in sorted(tiles_dir.glob("*.png")):
        items.append(
            {
                "id": f"tiles/{p.stem}",
                "wave": "wave6_tiles_and_ruins",
                "batch": "tiles",
                "kind": "file",
                "target_rel": f"tiles/{p.name}",
                "source_rel": str(p.relative_to(main_repo)),
                "source_dims": "550x529",
                "target_dims": "1024x985",
                "aspect_ratio": "1:1",
                "pad_to_3x4": False,
                "status": "pending",
            }
        )

    ruins_dir = assets_dir / "sites" / "ruins"
    for p in sorted(ruins_dir.glob("*.png")):
        items.append(
            {
                "id": f"ruins/{p.stem}",
                "wave": "wave6_tiles_and_ruins",
                "batch": "ruins",
                "kind": "file",
                "target_rel": f"sites/ruins/{p.name}",
                "source_rel": str(p.relative_to(main_repo)),
                "source_dims": "435x500",
                "target_dims": "891x1024",
                "aspect_ratio": "1:1",
                "pad_to_3x4": False,
                "status": "pending",
            }
        )

    # Wave 7: Final polish — 5 token backs, 2 day/night round boards, 2 Shades of Tezla hex overlays
    for color, src_dims, tgt_dims in (
        ("brown", "512x512", "1024x1024"),
        ("green", "512x512", "1024x1024"),
        ("red", "512x512", "1024x1024"),
        ("white", "512x512", "1024x1024"),
        ("yellow", "435x500", "891x1024"),
    ):
        p = assets_dir / "enemies" / "backs" / f"{color}.png"
        if p.exists():
            items.append(
                {
                    "id": f"token_backs/{color}",
                    "wave": "wave7_polish",
                    "batch": "token_backs",
                    "kind": "file",
                    "target_rel": f"enemies/backs/{color}.png",
                    "source_rel": str(p.relative_to(main_repo)),
                    "source_dims": src_dims,
                    "target_dims": tgt_dims,
                    "aspect_ratio": "1:1",
                    "pad_to_3x4": False,
                    "status": "pending",
                }
            )

    for board in ("day_board", "night_board"):
        p = assets_dir / "heroes" / f"{board}.png"
        if p.exists():
            items.append(
                {
                    "id": f"round_boards/{board}",
                    "wave": "wave7_polish",
                    "batch": "round_boards",
                    "kind": "file",
                    "target_rel": f"heroes/{board}.png",
                    "source_rel": str(p.relative_to(main_repo)),
                    "source_dims": "2000x989",
                    "target_dims": "2000x989",
                    "aspect_ratio": "16:9",
                    "pad_to_3x4": False,
                    "status": "pending",
                }
            )

    for overlay in ("necropolis", "graveyard"):
        p = assets_dir / "sites" / f"{overlay}.png"
        if p.exists():
            items.append(
                {
                    "id": f"site_overlays/{overlay}",
                    "wave": "wave7_polish",
                    "batch": "site_overlays",
                    "kind": "file",
                    "target_rel": f"sites/{overlay}.png",
                    "source_rel": str(p.relative_to(main_repo)),
                    "source_dims": "256x256",
                    "target_dims": "1024x1024",
                    "aspect_ratio": "1:1",
                    "pad_to_3x4": False,
                    "status": "pending",
                }
            )

    return items


def cmd_init(args: argparse.Namespace) -> None:
    worktree, main_repo = get_repo_roots()
    mpath = manifest_path(worktree)
    with manifest_lock(worktree):
        existing_by_id: dict[str, dict[str, Any]] = {}
        existing_meta: dict[str, Any] = {}
        if mpath.exists():
            old = json.loads(mpath.read_text(encoding="utf-8"))
            existing_meta = {k: v for k, v in old.items() if k != "items"}
            existing_by_id = {it["id"]: it for it in old.get("items", [])}

        fresh = discover_items(main_repo)
        merged: list[dict[str, Any]] = []
        for item in fresh:
            prev = existing_by_id.get(item["id"])
            if prev:
                for keep in ("status", "staged_rel", "output_dims", "output_sha256", "qa_notes"):
                    if keep in prev:
                        item[keep] = prev[keep]
            merged.append(item)

        data = {
            "schema_version": 1,
            "target_cdn_prefix": existing_meta.get("target_cdn_prefix", "mageknight/v2/assets"),
            "gdrive_backup_folder_id": existing_meta.get("gdrive_backup_folder_id", ""),
            "gdrive_backups": existing_meta.get("gdrive_backups", []),
            "items": merged,
        }
        save_manifest(worktree, data)
    (staging_root(main_repo) / "staged").mkdir(parents=True, exist_ok=True)
    (staging_root(main_repo) / "contact-sheets").mkdir(parents=True, exist_ok=True)
    print(f"Initialized {mpath} with {len(merged)} items.")


def cmd_status(args: argparse.Namespace) -> None:
    worktree, _ = get_repo_roots()
    data = load_manifest(worktree)
    by_wave: dict[str, Counter[str]] = defaultdict(Counter)
    by_batch: dict[tuple[str, str], Counter[str]] = defaultdict(Counter)
    for it in data["items"]:
        if args.wave and it["wave"] != args.wave:
            continue
        by_wave[it["wave"]][it["status"]] += 1
        by_batch[(it["wave"], it["batch"])][it["status"]] += 1

    header = f"{'Wave / Batch':36s} {'Total':>5s} {'Pend':>5s} {'Gen':>5s} {'Ver':>5s} {'Inst':>5s} {'R2':>5s}"
    print(header)
    print("-" * len(header))
    for wave in sorted(by_wave):
        c = by_wave[wave]
        tot = sum(c.values())
        print(
            f"{wave:36s} {tot:5d} {c['pending']:5d} {c['generated']:5d} "
            f"{c['verified']:5d} {c['installed']:5d} {c['published_r2']:5d}"
        )
        for (w, batch) in sorted(k for k in by_batch if k[0] == wave):
            bc = by_batch[(w, batch)]
            btot = sum(bc.values())
            print(
                f"  - {batch:32s} {btot:5d} {bc['pending']:5d} {bc['generated']:5d} "
                f"{bc['verified']:5d} {bc['installed']:5d} {bc['published_r2']:5d}"
            )


def cmd_mark(args: argparse.Namespace) -> None:
    worktree, main_repo = get_repo_roots()
    if args.status not in VALID_STATUSES:
        raise SystemExit(f"Invalid status {args.status!r}; expected one of {VALID_STATUSES}")
    sroot = staging_root(main_repo)
    with manifest_lock(worktree):
        data = load_manifest(worktree)
        matched = 0
        for it in data["items"]:
            if args.id and it["id"] != args.id:
                continue
            if args.wave and it["wave"] != args.wave:
                continue
            if args.batch and it["batch"] != args.batch:
                continue
            if args.exclude and it["id"] in args.exclude:
                continue
            it["status"] = args.status
            if args.staged_rel:
                it["staged_rel"] = args.staged_rel
            if args.qa_notes is not None:
                it["qa_notes"] = args.qa_notes
            if it.get("staged_rel"):
                sp = sroot / it["staged_rel"]
                if sp.exists():
                    it["output_dims"] = image_dims(sp)
                    it["output_sha256"] = sha256_file(sp)
            matched += 1
        if matched == 0:
            raise SystemExit("No manifest entries matched the filter.")
        save_manifest(worktree, data)
    print(f"Updated {matched} item(s) -> {args.status}")


def cmd_install(args: argparse.Namespace) -> None:
    """Install verified file-based assets (skills/enemies/tiles/ruins/polish) into public/assets/."""
    worktree, main_repo = get_repo_roots()
    sroot = staging_root(main_repo)
    assets_dir = main_repo / "packages" / "client" / "public" / "assets"
    with manifest_lock(worktree):
        data = load_manifest(worktree)
        installed = 0
        for it in data["items"]:
            if it["wave"] != args.wave:
                continue
            if args.batch and it["batch"] != args.batch:
                continue
            if it["kind"] != "file":
                continue
            if it["status"] != "verified":
                continue
            staged_rel = it.get("staged_rel")
            if not staged_rel:
                raise SystemExit(f"Item {it['id']} is verified but has no staged_rel.")
            src = sroot / staged_rel
            if not src.exists():
                raise SystemExit(f"Staged file missing: {src}")
            dst = assets_dir / it["target_rel"]
            # Preserve untouched in-place source scans before first replacement so contact sheets stay accurate.
            orig_src = main_repo / it["source_rel"] if it.get("source_rel") else None
            if orig_src is not None and orig_src.resolve() == dst.resolve() and dst.exists():
                backup = sroot / "originals" / it["batch"] / dst.name
                backup.parent.mkdir(parents=True, exist_ok=True)
                if not backup.exists():
                    shutil.copy2(dst, backup)
            dst.parent.mkdir(parents=True, exist_ok=True)
            tmp = dst.with_suffix(dst.suffix + f".tmp.{os.getpid()}")
            shutil.copy2(src, tmp)
            expected_sha = it.get("output_sha256")
            if expected_sha and sha256_file(tmp) != expected_sha:
                tmp.unlink(missing_ok=True)
                raise SystemExit(
                    f"Digest mismatch for {it['id']}: staged bytes no longer match verified output_sha256."
                )
            tmp.replace(dst)
            it["status"] = "installed"
            installed += 1
        save_manifest(worktree, data)
    print(f"Installed {installed} verified file(s) into {assets_dir}")


def main() -> None:
    parser = argparse.ArgumentParser(description="Mage Knight asset upscale manifest CLI")
    sub = parser.add_subparsers(dest="cmd", required=True)

    sub.add_parser("init", help="Initialize or refresh scripts/upscale/manifest.json")

    p_st = sub.add_parser("status", help="Show per-wave and per-batch status counts")
    p_st.add_argument("--wave", help="Filter to a single wave")

    p_mk = sub.add_parser("mark", help="Update status for an item or batch")
    p_mk.add_argument("--id", help="Exact item id (e.g. skills/arythea_burning_power)")
    p_mk.add_argument("--wave", help="Filter by wave")
    p_mk.add_argument("--batch", help="Filter by batch")
    p_mk.add_argument("--exclude", nargs="*", help="Item IDs to exclude")
    p_mk.add_argument("--status", required=True, choices=VALID_STATUSES)
    p_mk.add_argument("--staged-rel", help="Path relative to _local/asset-upscale/")
    p_mk.add_argument("--qa-notes", help="Optional QA note")

    p_in = sub.add_parser("install", help="Install verified file items into public/assets/")
    p_in.add_argument("--wave", required=True)
    p_in.add_argument("--batch", help="Optional single batch")

    args = parser.parse_args()
    if args.cmd == "init":
        cmd_init(args)
    elif args.cmd == "status":
        cmd_status(args)
    elif args.cmd == "mark":
        cmd_mark(args)
    elif args.cmd == "install":
        cmd_install(args)


if __name__ == "__main__":
    main()
