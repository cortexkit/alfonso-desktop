# Source Serif 4 for an ask's question

`source_serif.ttf` is Source Serif 4, set for the question of an ask on Windows and
Linux, where New York is not installed and a plain system often falls back to DejaVu
Serif. macOS sets questions in New York and does not compile this file in.

- Typeface: Source Serif 4 (Roman), SIL Open Font License 1.1 (`LICENSE`, also
  `licenses/source-serif-4.txt` for the app's license notices).
- Version: 4.004 (`Version 4.004;hotconv 1.0.116;makeotfexe 2.5.65601` in the name
  table).
- Upstream source: `ofl/sourceserif4/SourceSerif4%5Bopsz,wght%5D.ttf` and
  `ofl/sourceserif4/OFL.txt` in google/fonts at commit
  `ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9`
  (https://github.com/google/fonts/tree/ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9/ofl/sourceserif4).
- Upstream full font SHA-256 (1,209,508 bytes):
  `97b2d4da6e3cb494b5a1e66ae176914d852ccabef49e0c02c0df25f3e39aca0b`
- This file's SHA-256 (331,072 bytes):
  `a6dae7463c9337d83148e3479e5806078716d1731f1482ef1a857130fecd8062`

The file is the whole typeface cut only by optical size and weight: optical size
pinned to 20, weight kept variable over 400 to 600 (what questions use, from regular
to semibold), every glyph kept, and layout features kept to `kern,liga,mark,mkmk,ccmp,locl,lnum,tnum`.
Its family name stays `Source Serif 4`, and both instancing and subsetting keep the
source timestamp so two runs give the same bytes.

## Making the file again

From this repository's root, with `curl`, `uv` and `shasum` (uses `fonttools==4.60.1`
through `uv`):

```sh
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
curl -fsSL -g -o "$work/full.ttf" \
  'https://github.com/google/fonts/raw/ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9/ofl/sourceserif4/SourceSerif4%5Bopsz,wght%5D.ttf'
echo "97b2d4da6e3cb494b5a1e66ae176914d852ccabef49e0c02c0df25f3e39aca0b  $work/full.ttf" \
  | shasum -a 256 -c -
fonttools() { uv run --quiet --with fonttools==4.60.1 "$@"; }
fonttools fonttools varLib.instancer -q --no-recalc-timestamp "$work/full.ttf" \
  opsz=20 wght=400:600 -o "$work/axes.ttf"
fonttools pyftsubset "$work/axes.ttf" --unicodes=U+0000-10FFFF \
  --layout-features=kern,liga,mark,mkmk,ccmp,locl,lnum,tnum \
  --no-recalc-timestamp --output-file=assets/fonts/source_serif.ttf
shasum -a 256 assets/fonts/source_serif.ttf
```

OFL 1.1 condition 2 asks that a bundled copy carry the copyright notice and license;
they are in `LICENSE` beside the font and in `licenses/source-serif-4.txt`, which
`licenses/components.json` names for the release's `THIRD-PARTY-NOTICES.md`. The
instancing and subsetting above keep the font's name and copyright metadata. (This
file keeps every glyph Source Serif 4 has so that arrows, math signs and fractions
are there. Characters Source Serif 4 itself
lacks — such as `↔` U+2194, non-breaking hyphen `‑` U+2011, Sámi `Ŧ` U+0166, or Chinese,
Japanese or Korean characters and emoji — fall back per character to the system
serif names after `Source Serif 4` in the question's family list.)
