#!/usr/bin/env python3
"""
Atlas slice, 3:4 pad/trim post-processing, and lossless sheet repacking helpers
for Waves 3-5 (1000x1400 5:7 cards, tactics, and units).

Subcommands:
  extract --sheet <name>          Slice all cards from an atlas sheet + build 1050x1400 3:4 padded inputs
  postprocess --in <raw> --out <final_1000x1400>   Trim black sidebars, verify ~5:7 ratio, Lanczos resize to 1000x1400
  repack --sheet <name> [--install]                Stitch verified 1000x1400 slices back into a full atlas sheet
"""

from __future__ import annotations

import argparse
import os
import shutil
import subprocess
import tempfile
from pathlib import Path

from manifest_cli import (
    get_repo_roots,
    image_dims,
    load_manifest,
    manifest_lock,
    save_manifest,
    sha256_file,
    staging_root,
)

CARD_W = 1000
CARD_H = 1400
PADDED_W = 1050  # Exact 3:4 at height 1400 (25px black bars left & right)
TARGET_RATIO = CARD_W / CARD_H  # 0.7142857


def slice_paths(main_repo: Path, sheet: str, card_id: str) -> tuple[Path, Path]:
    sroot = staging_root(main_repo)
    orig_slice = sroot / "slices" / sheet / f"{card_id}.png"
    padded_slice = sroot / "padded_3x4" / sheet / f"{card_id}.png"
    return orig_slice, padded_slice


def cmd_extract(args: argparse.Namespace) -> None:
    worktree, main_repo = get_repo_roots()
    data = load_manifest(worktree)
    assets_dir = main_repo / "packages" / "client" / "public" / "assets"
    orig_sprites = main_repo / "_local" / "sprites"

    items = [
        it
        for it in data["items"]
        if it.get("kind") == "atlas_cell" and it.get("sheet") == args.sheet
    ]
    if not items:
        raise SystemExit(f"No atlas_cell entries found for sheet={args.sheet!r}")

    target_rel = items[0]["target_rel"]
    # Prefer untouched original sheet in _local/sprites if dimensions match the live sheet
    src_sheet = assets_dir / target_rel
    orig_candidate = orig_sprites / Path(target_rel).relative_to("atlas") if target_rel.startswith("atlas/") else None
    if orig_candidate and orig_candidate.exists():
        if not src_sheet.exists() or image_dims(orig_candidate) == image_dims(src_sheet):
            src_sheet = orig_candidate
    if not src_sheet.exists():
        raise SystemExit(f"Source sheet not found: {src_sheet}")

    extracted = 0
    for it in items:
        card_id = it["id"].split("/", 1)[-1]
        # Both standard sheets (cardHeight=1400, rowSpan=1) and even/odd sheets
        # (cardHeight=700, rowSpan=2 in cardAtlas.ts) index full 1000x1400 card cells at row * 1400.
        col, row = int(it["col"]), int(it["row"])
        x = col * CARD_W
        y = row * CARD_H
        orig_slice, padded_slice = slice_paths(main_repo, args.sheet, card_id)
        orig_slice.parent.mkdir(parents=True, exist_ok=True)
        padded_slice.parent.mkdir(parents=True, exist_ok=True)

        if args.force or not orig_slice.exists():
            subprocess.run(
                [
                    "magick",
                    str(src_sheet),
                    "-crop",
                    f"{CARD_W}x{CARD_H}+{x}+{y}",
                    "+repage",
                    str(orig_slice),
                ],
                check=True,
            )
        if args.force or not padded_slice.exists():
            subprocess.run(
                [
                    "magick",
                    str(orig_slice),
                    "-background",
                    "#000000",
                    "-gravity",
                    "center",
                    "-extent",
                    f"{PADDED_W}x{CARD_H}",
                    str(padded_slice),
                ],
                check=True,
            )
        extracted += 1
    print(f"Extracted and padded {extracted} card(s) from {src_sheet}")


def postprocess_card(raw_path: Path, out_path: Path, max_ratio_drift: float = 0.025) -> tuple[int, int, float]:
    """Trim black sidebars from 3:4 Nano Banana output, verify ~5:7 ratio, resize to 1000x1400."""
    out_path.parent.mkdir(parents=True, exist_ok=True)
    # Inspect trim geometry first
    trim_info = subprocess.check_output(
        ["magick", str(raw_path), "-fuzz", "8%", "-format", "%@", "info:"],
        text=True,
    ).strip()
    # Format: WxH+X+Y
    dims_part = trim_info.split("+", 1)[0]
    tw, th = map(int, dims_part.split("x"))
    ratio = tw / th if th else 0.0
    drift = abs(ratio - TARGET_RATIO) / TARGET_RATIO

    if drift <= max_ratio_drift and th >= 1000:
        # Clean sidebar trim matches 5:7!
        subprocess.run(
            [
                "magick",
                str(raw_path),
                "-fuzz",
                "8%",
                "-trim",
                "+repage",
                "-filter",
                "Lanczos",
                "-resize",
                f"{CARD_W}x{CARD_H}!",
                "-quality",
                "95",
                str(out_path),
            ],
            check=True,
        )
    else:
        # Fallback: exact mathematical center crop (1000/1050 of width) so ratio is guaranteed 5:7
        raw_dims = subprocess.check_output(
            ["magick", "identify", "-format", "%wx%h", str(raw_path)],
            text=True,
        ).strip()
        rw, rh = map(int, raw_dims.split("x"))
        cw = round(rw * (CARD_W / PADDED_W))
        tw, th = cw, rh
        ratio = tw / th
        subprocess.run(
            [
                "magick",
                str(raw_path),
                "-gravity",
                "center",
                "-crop",
                f"{cw}x{rh}+0+0",
                "+repage",
                "-filter",
                "Lanczos",
                "-resize",
                f"{CARD_W}x{CARD_H}!",
                "-quality",
                "95",
                str(out_path),
            ],
            check=True,
        )
    return tw, th, ratio


def cmd_postprocess(args: argparse.Namespace) -> None:
    tw, th, ratio = postprocess_card(Path(args.input), Path(args.output))
    print(f"Postprocessed {args.input} -> {args.output} (trimmed {tw}x{th}, ratio={ratio:.4f})")


def cmd_repack(args: argparse.Namespace) -> None:
    """Repack all verified/generated cards into a full atlas sheet preserving untouched cells."""
    worktree, main_repo = get_repo_roots()
    sroot = staging_root(main_repo)
    assets_dir = main_repo / "packages" / "client" / "public" / "assets"

    with manifest_lock(worktree):
        data = load_manifest(worktree)
        items = [
            it
            for it in data["items"]
            if it.get("kind") == "atlas_cell" and it.get("sheet") == args.sheet
        ]
        if not items:
            raise SystemExit(f"No atlas_cell entries found for sheet={args.sheet!r}")

        target_rel = items[0]["target_rel"]
        base_sheet = assets_dir / target_rel
        if not base_sheet.exists():
            raise SystemExit(f"Base sheet not found: {base_sheet}")

        staged_sheet = sroot / "repacked" / target_rel
        staged_sheet.parent.mkdir(parents=True, exist_ok=True)

        # Enforce verification gate whenever --install is requested; generated cards remain preview-only.
        require_verified = args.verified_only or args.install
        allowed = {"verified", "installed"} if require_verified else {"generated", "verified", "installed"}
        to_paste = [it for it in items if it["status"] in allowed and it.get("staged_rel")]
        if not to_paste:
            raise SystemExit(f"No staged cards ready to repack for sheet={args.sheet!r}")

        with tempfile.TemporaryDirectory() as td:
            # Use a lossless PNG intermediate across composite batches so JPEG sheets are encoded only once.
            work_sheet = Path(td) / "sheet.png"
            subprocess.run(["magick", str(base_sheet), str(work_sheet)], check=True)
            # Composite cards in batches of 16 to keep ImageMagick memory modest
            for i in range(0, len(to_paste), 16):
                batch = to_paste[i : i + 16]
                cmd = ["magick", str(work_sheet)]
                for it in batch:
                    card_img = sroot / it["staged_rel"]
                    if not card_img.exists():
                        raise SystemExit(f"Missing staged card: {card_img}")
                    expected_sha = it.get("output_sha256")
                    if require_verified and expected_sha and sha256_file(card_img) != expected_sha:
                        raise SystemExit(
                            f"Digest mismatch for {it['id']}: staged card bytes no longer match verified output_sha256."
                        )
                    x = int(it["col"]) * CARD_W
                    y = int(it["row"]) * CARD_H
                    cmd += [str(card_img), "-geometry", f"+{x}+{y}", "-composite"]
                cmd.append(str(work_sheet))
                subprocess.run(cmd, check=True)

            final_cmd = ["magick", str(work_sheet)]
            if base_sheet.suffix.lower() in (".jpg", ".jpeg"):
                final_cmd += ["-quality", "94"]
            final_cmd += ["-strip", str(staged_sheet)]
            subprocess.run(final_cmd, check=True)

        print(f"Repacked {len(to_paste)}/{len(items)} card(s) into {staged_sheet}")

        if args.install:
            dst = assets_dir / target_rel
            tmp = dst.with_suffix(dst.suffix + f".tmp.{os.getpid()}")
            shutil.copy2(staged_sheet, tmp)
            tmp.replace(dst)
            print(f"Installed repacked sheet -> {dst}")
            if args.sheet == "advanced_actions":
                subprocess.run(["./scripts/split-advanced-actions-sheet.sh"], cwd=worktree, check=True)
            pasted_ids = {it["id"] for it in to_paste}
            for it in data["items"]:
                if it["id"] in pasted_ids and it["status"] == "verified":
                    it["status"] = "installed"
            save_manifest(worktree, data)


def main() -> None:
    p = argparse.ArgumentParser(description="Atlas slice, pad/trim, and repack helper")
    sub = p.add_subparsers(dest="cmd", required=True)

    p_ex = sub.add_parser("extract")
    p_ex.add_argument("--sheet", required=True)
    p_ex.add_argument("--force", action="store_true")

    p_pp = sub.add_parser("postprocess")
    p_pp.add_argument("--input", required=True)
    p_pp.add_argument("--output", required=True)

    p_rp = sub.add_parser("repack")
    p_rp.add_argument("--sheet", required=True)
    p_rp.add_argument("--verified-only", action="store_true")
    p_rp.add_argument("--install", action="store_true")

    args = p.parse_args()
    if args.cmd == "extract":
        cmd_extract(args)
    elif args.cmd == "postprocess":
        cmd_postprocess(args)
    elif args.cmd == "repack":
        cmd_repack(args)


if __name__ == "__main__":
    main()
