#!/usr/bin/env python3
"""
Build a numbered Before | After contact sheet for rapid visual QA of a batch.

Example:
  python3 scripts/upscale/contact_sheet.py --wave wave1_skills --batch arythea
"""

from __future__ import annotations

import argparse
import shutil
import subprocess
import tempfile
from pathlib import Path

from manifest_cli import get_repo_roots, load_manifest, staging_root

FONT_CANDIDATES = (
    "/System/Library/Fonts/Helvetica.ttc",
    "/System/Library/Fonts/Supplemental/Arial.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
)


def detect_font() -> list[str]:
    for candidate in FONT_CANDIDATES:
        if Path(candidate).exists():
            return ["-font", candidate]
    return []


def build_contact_sheet(
    wave: str,
    batch: str,
    out_path: Path | None = None,
    tile_w: int = 480,
    tile_h: int = 320,
    cols: int = 2,
    offset: int = 0,
    limit: int | None = None,
) -> Path:
    worktree, main_repo = get_repo_roots()
    data = load_manifest(worktree)
    sroot = staging_root(main_repo)

    batch_items = [
        it
        for it in data["items"]
        if it["wave"] == wave and it["batch"] == batch
    ]
    if limit is not None:
        batch_items = batch_items[offset : offset + limit]
    elif offset > 0:
        batch_items = batch_items[offset:]
    items = [it for it in batch_items if it.get("staged_rel")]
    if not items:
        raise SystemExit(f"No staged items found for wave={wave} batch={batch} offset={offset}")

    if out_path is None:
        out_path = sroot / "contact-sheets" / f"{wave}_{batch}.png"
    out_path.parent.mkdir(parents=True, exist_ok=True)

    with tempfile.TemporaryDirectory() as td:
        tdir = Path(td)
        pair_paths: list[Path] = []
        for idx, it in enumerate(items, start=offset + 1):
            if it.get("kind") == "atlas_cell":
                card_id = it["id"].split("/", 1)[-1]
                src = sroot / "slices" / it["sheet"] / f"{card_id}.png"
            else:
                orig_backup = sroot / "originals" / it["batch"] / Path(it["target_rel"]).name
                src = orig_backup if orig_backup.exists() else (main_repo / it["source_rel"])
            staged = sroot / it["staged_rel"]
            if not src.exists():
                raise SystemExit(f"Missing source: {src}")
            if not staged.exists():
                raise SystemExit(f"Missing staged file: {staged}")

            label = f"#{idx:02d}  {it['id'].split('/', 1)[-1]}  [{it['status']}]"
            pair_png = tdir / f"pair_{idx:03d}.png"
            pair_w = tile_w * 2 + 10
            font_args = detect_font()
            subprocess.run(
                [
                    "magick",
                    "(",
                    "-size",
                    f"{pair_w}x34",
                    "xc:#18181b",
                    *font_args,
                    "-fill",
                    "#f4f4f5",
                    "-pointsize",
                    "18",
                    "-gravity",
                    "West",
                    "-annotate",
                    "+12+0",
                    label,
                    ")",
                    "(",
                    "(",
                    str(src),
                    "-background",
                    "#1b212e",
                    "-alpha",
                    "remove",
                    "-alpha",
                    "off",
                    "-resize",
                    f"{tile_w}x{tile_h}!",
                    ")",
                    "(",
                    "-size",
                    f"10x{tile_h}",
                    "xc:#18181b",
                    ")",
                    "(",
                    str(staged),
                    "-background",
                    "#1b212e",
                    "-alpha",
                    "remove",
                    "-alpha",
                    "off",
                    "-resize",
                    f"{tile_w}x{tile_h}!",
                    ")",
                    "+append",
                    ")",
                    "-append",
                    "-bordercolor",
                    "#27272a",
                    "-border",
                    "4",
                    str(pair_png),
                ],
                check=True,
            )
            pair_paths.append(pair_png)

        rows: list[Path] = []
        for r_idx in range(0, len(pair_paths), cols):
            chunk = pair_paths[r_idx : r_idx + cols]
            row_png = tdir / f"row_{r_idx:03d}.png"
            cmd = ["magick"]
            for ci, cp in enumerate(chunk):
                if ci > 0:
                    cmd += ["(", "-size", "16x1", "xc:#09090b", ")"]
                cmd.append(str(cp))
            cmd += ["-background", "#09090b", "+append", str(row_png)]
            subprocess.run(cmd, check=True)
            rows.append(row_png)

        cmd = ["magick"]
        for ri, rp in enumerate(rows):
            if ri > 0:
                cmd += ["(", "-size", "1x16", "xc:#09090b", ")"]
            cmd.append(str(rp))
        cmd += [
            "-background",
            "#09090b",
            "-append",
            "-bordercolor",
            "#09090b",
            "-border",
            "16",
            str(out_path),
        ]
        subprocess.run(cmd, check=True)

    return out_path


def main() -> None:
    p = argparse.ArgumentParser(description="Build Before | After QA contact sheet")
    p.add_argument("--wave", required=True)
    p.add_argument("--batch", required=True)
    p.add_argument("--out", type=Path, help="Optional output PNG path")
    p.add_argument("--tile-width", type=int, default=480)
    p.add_argument("--tile-height", type=int, default=320)
    p.add_argument("--cols", type=int, default=2)
    p.add_argument("--offset", type=int, default=0)
    p.add_argument("--limit", type=int, default=None)
    args = p.parse_args()
    out = build_contact_sheet(
        args.wave,
        args.batch,
        out_path=args.out,
        tile_w=args.tile_width,
        tile_h=args.tile_height,
        cols=args.cols,
        offset=args.offset,
        limit=args.limit,
    )
    print(f"Contact sheet written to: {out}")


if __name__ == "__main__":
    main()
