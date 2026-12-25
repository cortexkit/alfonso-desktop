# The icon in the colors a person can pick, for macOS

One icon for each color in `../../colors/colors.json`, in the shape and with the
margins of a macOS app icon. `script/bundle.sh` puts them into the Dock plug-in's
bundle, where the plug-in and the running app both read them.

They come from version 1.2 of the logo files by CortexKit's design work, December
2026. Each `<id>.icns` is that set's
`alfonso/app-icon/colors/<id>/macos/Alfonso-<id>.icns` without its largest pictures
and its doubles: it keeps those of 16, 32, 64, 128 and 256 pixels, each byte for
byte. The Dock's largest tile is 128 points, so 256 pixels on a sharp screen. This
makes the set 0.5 MB, not 3.2 MB.

To make them again, with Python alone:

```python
import json
import struct
from pathlib import Path

src = Path("alfonso/app-icon/colors")
# 16 and 32 pixels, their doubles for sharp screens (32 and 64), 128 and 256.
KEEP = {b"ic04", b"ic05", b"ic11", b"ic12", b"ic07", b"ic08"}
for color in json.loads((src / "colors.json").read_text())["colors"]:
    data = (src / color["id"] / "macos" / f"Alfonso-{color['id']}.icns").read_bytes()
    at, kept = 8, b""
    while at < len(data):
        kind, size = data[at:at + 4], struct.unpack(">I", data[at + 4:at + 8])[0]
        if kind in KEEP:
            kept += data[at:at + size]
        at += size
    Path(f"{color['id']}.icns").write_bytes(b"icns" + struct.pack(">I", 8 + len(kept)) + kept)
```

`SHA256SUMS` has the checksums of the files here. Those of the files they were
made from:

```text
051179c774e0dd61b284113a49cba4ac4213c9a4648854d2ffe0f6b25c2e2194  black/macos/Alfonso-black.icns
4cb6ee9c87530f535bf352affb13c69e93acb65a7d88d71ffabb5e78637abae4  butter/macos/Alfonso-butter.icns
bf7b0b5dc36d6a2ffa333eb819a886c4559324afe0c2e883f63cb4a0ac0f2b80  coral/macos/Alfonso-coral.icns
03fba559f416d5834c72f98b1a9c668fac1f93448b5357155de0d8bb8c78690c  cream/macos/Alfonso-cream.icns
6c1e7b9772418bb9f8cf0b09122b78f111fe70fb44cc9c06a5e79b3d3132c83e  dawn/macos/Alfonso-dawn.icns
14d7d5013a9b1adb5eb19b7ef2f6e126b82129991a53f04c408bb979366135d7  grey/macos/Alfonso-grey.icns
e96e34ac7e13508e1deeac885da7ce2953a59301d1f232280ffbd949794636fc  lagoon/macos/Alfonso-lagoon.icns
dcc88f603f82586f4b788a1b512f98080c7332597fd0573050cee990e1e276d0  lilac/macos/Alfonso-lilac.icns
2d51848b7417b116b7dc9ebf79c857849d9784e855d9c901985532383d074784  lime/macos/Alfonso-lime.icns
dfd7aad223dcc7e7dded3d23470b038143dfe18fb93c1c68f4a4dc8c3cfd7788  mint/macos/Alfonso-mint.icns
d353630755e81789edbf1eaebc6bfe0a41118a331fe9920460ce31360a0fa433  night/macos/Alfonso-night.icns
fec28fd91276cecfb74090fc10cf43ea7129c76e698b4c687c99d6dc12d0ed93  peach/macos/Alfonso-peach.icns
f2656f185bc72637fdb47064ce31b6c6c23e63b9f634c5206dc75f51e46474b3  pink/macos/Alfonso-pink.icns
dfbab97a5fe09d135065c38041ac8530ae6ce08d269057c3f1b82c6ec068ae58  plum/macos/Alfonso-plum.icns
06763d614524b3b1aeb3592aadbb7d34921f1390fcb9cd543c4446310075d145  sand/macos/Alfonso-sand.icns
94b96404438fcb0cd92b76694e2bd7e38e3cfebaa9e7a8218435ba9eac2ed667  sky/macos/Alfonso-sky.icns
8ea2b8c5fb4442400d1b53e115e33b54595725eb08609ada9ba85c0ab731922f  sunrise/macos/Alfonso-sunrise.icns
9916ae822c3c16d6ce1b7ee305ff6a92d342c7bc753624c720c26c9803464df2  yellow/macos/Alfonso-yellow.icns
```
