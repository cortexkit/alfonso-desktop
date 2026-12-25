"""Stage quick-session frames without re-encoding their PNGs.

Usage: python3 crates/design-check/stage_quick_personas.py <frames> <staged>
"""

import argparse
import json
import math
from pathlib import Path
import re
import shutil
import struct


BOARD = "quick-personas"
SCALE = 2
FRAME = re.compile(r"[a-z][a-z-]*-([1-9][0-9]*)\.png")
PNG_HEADER = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR"


def png_size(path):
    with path.open("rb") as png:
        header = png.read(24)
    if len(header) != 24 or not header.startswith(PNG_HEADER):
        raise ValueError(f"{path}: expected a PNG with an IHDR header")
    return struct.unpack(">II", header[16:])


def stage(frames, output):
    board = output / BOARD
    board.mkdir(parents=True, exist_ok=True)
    count = 0
    for png in sorted(frames.glob("*.png")):
        match = FRAME.fullmatch(png.name)
        if not match:
            continue
        width = int(match[1])
        pixel_width, pixel_height = png_size(png)
        if pixel_width != width * SCALE or not pixel_height or pixel_height % SCALE:
            raise ValueError(f"{png}: expected a {SCALE}× image for a {width}-point frame")
        boxes = []
        source = png.with_suffix(".json")
        for selector, rects in json.loads(source.read_text(encoding="utf-8"))["boxes"].items():
            for index, (x, y, w, h) in enumerate(rects):
                if not all(map(math.isfinite, (x, y, w, h))) or w < 0 or h < 0:
                    raise ValueError(f"{source}: invalid rectangle for {selector}#{index}")
                boxes.append(dict(id=f"{selector}#{index}", x=x, y=y, w=w, h=h))
        frame = dict(board=BOARD, state=png.stem, width=width,
                     height=pixel_height // SCALE, scale=SCALE, boxes=boxes)
        shutil.copyfile(png, board / png.name)
        (board / source.name).write_text(json.dumps(frame, indent=2) + "\n", encoding="utf-8")
        count += 1
    if not count:
        raise ValueError(f"{frames}: no quick-personas frames found")
    return count


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("frames", type=Path)
    parser.add_argument("staged", type=Path)
    args = parser.parse_args()
    try:
        count = stage(args.frames, args.staged)
    except (OSError, KeyError, TypeError, ValueError) as error:
        parser.exit(1, f"{error}\n")
    print(f"Staged {count} {BOARD} frames in {args.staged}")


if __name__ == "__main__":
    main()
