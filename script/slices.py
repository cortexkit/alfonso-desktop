#!/usr/bin/env python3
"""Cuts a tall picture of one chat pane into pieces short enough to read.

Needs Pillow.

    script/slices.py out/alone-work.png [points per piece]

A picture from `try.sh` of an `alone-*` scene in a tall window is too tall to
look at whole: shown at a readable size, only its top fits. This takes the
pane's inside out of the picture (everything but the rail, the title bar,
the pane's header and the status bar), drops the empty sheet above the chat,
and writes what is left as `out/<name>-1.png`, `-2.png`, ..., each at most
the given height (900 points unless said). It prints their names.
The picture is taken at two pixels a point.
"""

import os
import sys

from PIL import Image, ImageChops

# What stands around the pane's inside in an `alone-*` scene, in points: the
# collapsed rail and the pane's edge, the view's right edge, the title bar
# with the pane's header, and the status bar.
LEFT, RIGHT, TOP, BOTTOM = 70, 12, 82, 34


def main() -> None:
    path = sys.argv[1]
    per = int(sys.argv[2]) * 2 if len(sys.argv) > 2 else 1800
    picture = Image.open(path).convert("RGB")
    width, height = picture.size
    inside = picture.crop((LEFT * 2, TOP * 2, width - RIGHT * 2, height - BOTTOM * 2))
    # The chat keeps clear of the pane's sides, so the sheet's own colour is
    # what is a few points in from the left, whatever the chat holds.
    sheet = inside.getpixel((8, inside.size[1] // 2))
    box = ImageChops.difference(inside, Image.new("RGB", inside.size, sheet)).getbbox()
    if box is None:
        print("the pane is empty")
        return
    name = os.path.splitext(path)[0]
    top, bottom = max(box[1] - 24, 0), inside.size[1]
    at = 0
    while top < bottom:
        at += 1
        piece = inside.crop((0, top, inside.size[0], min(top + per, bottom)))
        piece.save(f"{name}-{at}.png")
        print(f"{name}-{at}.png", piece.size)
        top += per


if __name__ == "__main__":
    main()
