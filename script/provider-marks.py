#!/usr/bin/env python3
"""Writes src/provider_marks.rs from models.dev's logos, one
`provider-<id>.imageset` folder with an SVG for each, and the list of their
ids in crates/catalog/src/sign_ins/logos.rs, whose rules draw nothing.

    script/provider-marks.py <folder of provider-<id>.imageset folders>

Rune paints a square icon body in the text colour. Carry the source SVG's
paint to its children and centre its original viewport without stretching it.
Art that can't be drawn in one tint takes the app's letter mark instead.
"""

import json
import re
import struct
import sys
from decimal import Decimal
from pathlib import Path
from xml.etree import ElementTree as ET

SVG = "{http://www.w3.org/2000/svg}"
SHAPES = {"circle", "ellipse", "line", "path", "polygon", "polyline", "rect"}
ROOT_PAINT = {
    "clip-rule", "fill", "fill-opacity", "fill-rule", "opacity", "shape-rendering",
    "stroke", "stroke-linecap", "stroke-linejoin", "stroke-miterlimit", "stroke-width",
    "style", "{http://www.w3.org/XML/1998/namespace}space",
}
PAINTS = {"currentColor", "none"}
SOURCE_COMMIT = "9afe121d524c044965ab0442daac933d99edf010"


def local(tag):
    return tag.removeprefix(SVG)


def style_of(node):
    return dict(tuple(part.strip() for part in declaration.split(":", 1))
                for declaration in node.get("style", "").split(";") if ":" in declaration)


def incompatible(node, fill="black", stroke="none", clips=False):
    tag = local(node.tag)
    style = style_of(node)
    fill = style.get("fill", node.get("fill", fill))
    stroke = style.get("stroke", node.get("stroke", stroke))
    clips = clips or tag == "clipPath"
    reasons = set()
    if tag == "image":
        reasons.add("embedded image")
    if tag == "text":
        reasons.add("font-dependent text does not render in a Rune icon")
    if tag in SHAPES and not clips:
        for paint in (fill, stroke):
            if paint not in PAINTS:
                reasons.add("pattern or gradient paint" if paint.startswith("url(") else "fixed colour")
    for child in node:
        reasons.update(incompatible(child, fill, stroke, clips))
    return reasons


def shape(node):
    tag = local(node.tag)
    if tag.startswith("{") or tag in {"desc", "metadata", "title"}:
        return None
    copy = ET.Element(tag, {k: v for k, v in node.attrib.items() if k not in {"class", "role", "aria-label"}})
    copy.extend(child for n in node if (child := shape(n)) is not None)
    return copy


def viewport(root):
    if view := root.get("viewBox"):
        x, y, w, h = map(Decimal, re.split(r"[\s,]+", view.strip()))
    else:
        x = y = Decimal(0)
        w, h = (Decimal(root.attrib[k].removesuffix("px")) for k in ("width", "height"))
    if not all(value.is_finite() for value in (x, y, w, h)) or min(w, h) <= 0:
        raise ValueError("viewport must contain finite coordinates and positive sides")
    return x, y, w, h


def mark(root):
    x, y, w, h = viewport(root)
    side = max(w, h)
    dx, dy = (side - w) / 2 - x, (side - h) / 2 - y
    attrs = {k: v for k, v in root.attrib.items() if k in ROOT_PAINT}
    if dx or dy:
        attrs["transform"] = f"translate({dx:f} {dy:f})"
    group = body = ET.Element("g", attrs)
    if w != h:
        # The original SVG viewport clips its own art, including in the
        # space around a wide or tall logo when it is centred in a square.
        clip_id = "desktop-provider-viewport"
        clip = ET.SubElement(body, "clipPath", {"id": clip_id})
        ET.SubElement(clip, "rect", {"x": f"{x:f}", "y": f"{y:f}", "width": f"{w:f}", "height": f"{h:f}"})
        body = ET.SubElement(body, "g", {"clip-path": f"url(#{clip_id})"})
    body.extend(child for n in root if (child := shape(n)) is not None)
    return side, w != h or bool(x or y), ET.tostring(group, encoding="unicode")


def rust_raw(text):
    delimiter = "#"
    while '"' + delimiter in text:
        delimiter += "#"
    return f'r{delimiter}"{text}"{delimiter}'


def rust_view(value):
    # Icon.view is a 32-bit float. Emit the fewest digits that round to the
    # same value, without rounding the SVG's translation or clipping geometry.
    bits = struct.pack("!f", float(value))
    (value,) = struct.unpack("!f", bits)
    for digits in range(1, 10):
        literal = format(value, f".{digits}g")
        if struct.pack("!f", float(literal)) == bits:
            return literal if "." in literal or "e" in literal else literal + ".0"
    raise ValueError("cannot represent the icon side as a 32-bit float")


def generate(folder):
    def provider_id(source):
        return source.name.removeprefix("provider-").removesuffix(".imageset")

    sources = sorted(folder.glob("provider-*.imageset"), key=provider_id)
    if not sources:
        sys.exit(f"No provider image sets in {folder}")
    imported, skipped = [], []
    squares, centred = [], []
    for source in sources:
        provider = provider_id(source)
        root = ET.parse(source / "logo.svg").getroot()
        if local(root.tag) != "svg":
            sys.exit(f"{source}: logo.svg does not contain an SVG")
        if reasons := incompatible(root):
            skipped.append((provider, ", ".join(sorted(reasons))))
            continue
        side, shifted, body = mark(root)
        (centred if shifted else squares).append(provider)
        imported.append((provider, side, body))

    counts = (
        f"Imported square: {len(squares)}; imported centred: {len(centred)}; "
        f"letter fallback: {len(skipped)}."
    )
    out = [f"""//! Provider logos generated by `script/provider-marks.py` from models.dev,
//! commit `{SOURCE_COMMIT}` (MIT License).
//! Each logo remains its owner's mark; see `THIRD_PARTY_NOTICES.md`.
//! {counts}

use rune::Icon;

static MARKS: &[(&str, Icon)] = &[
"""]
    for provider, side, body in imported:
        out.append(f"""    (
        {json.dumps(provider)},
        Icon {{
            name: {json.dumps('provider-' + provider)},
            view: {rust_view(side)},
            body: {rust_raw(body)},
        }},
    ),
""")
    out.append(f"""];

/// The icon named by the raw provider id, if the app has one in one tint.
pub fn mark(id: &str) -> Option<&'static Icon> {{
    let at = MARKS
        .binary_search_by_key(&id, |(provider, _)| *provider)
        .ok()?;
    Some(&MARKS[at].1)
}}

#[cfg(test)]
mod tests {{
    use super::*;

    #[test]
    fn the_mark_table_has_the_documented_number_of_icons() {{
        assert_eq!(MARKS.len(), {len(squares)} + {len(centred)});
        assert!(MARKS.windows(2).all(|pair| pair[0].0 < pair[1].0));
        assert!(mark("anthropic").is_some());
        assert!(mark("openai").is_some());
        assert!(mark("sakana").is_none());
    }}

    /// The rules of Sign-ins & keys, which draw nothing, name the same ones.
    #[test]
    fn the_catalogs_list_names_every_mark() {{
        let ids: Vec<&str> = MARKS.iter().map(|(id, _)| *id).collect();
        assert_eq!(alfonso_core::sign_ins::LOGOS, ids);
    }}
}}
""")
    output = "".join(out)
    lines = output.count("\n")
    if lines >= 5000:
        sys.exit(f"src/provider_marks.rs would have {lines} lines; the limit is 5,000")
    destination = Path(__file__).resolve().parent.parent / "src" / "provider_marks.rs"
    destination.write_text(output, encoding="utf-8")
    write_ids(sorted(squares + centred))
    print(f"{counts} Wrote {lines} lines to {destination.name}.")
    print("  square: " + ", ".join(squares))
    print("  centred: " + ", ".join(centred))
    for provider, reason in skipped:
        print(f"  letter fallback: {provider}: {reason}")


def write_ids(ids):
    listed = "".join(f"    {json.dumps(provider)},\n" for provider in ids)
    text = f"""//! The providers whose logo the app carries, by id, generated by
//! `script/provider-marks.py` together with the app's `src/provider_marks.rs`.

/// The ids, sorted.
pub const LOGOS: &[&str] = &[
{listed}];

/// `id` as this list holds it, when the app has that provider's logo.
pub fn logo(id: &str) -> Option<&'static str> {{
    LOGOS.binary_search(&id).ok().map(|at| LOGOS[at])
}}
"""
    root = Path(__file__).resolve().parent.parent
    destination = root / "crates" / "catalog" / "src" / "sign_ins" / "logos.rs"
    destination.write_text(text, encoding="utf-8")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit("Usage: script/provider-marks.py <folder of provider-<id>.imageset folders>")
    generate(Path(sys.argv[1]))
