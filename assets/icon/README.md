# The app's icon

Alfonso's head on a colored ground, drawn by CortexKit's design work in December
2026: butter, and night where macOS shows dark icons. The files come finished from
there and are kept byte for byte: below 32 pixels the head fills more of the ground
and the eyes are larger, so none of them is made again from a larger picture here.
The source files aren't in this repository.

- `Alfonso.icns`: the macOS bundle, for systems before macOS 26 (`script/bundle.sh`
  copies it in).
- `macos/Assets.car`: the layered icon for macOS 26 and later, light and dark, which
  `script/bundle.sh` copies in too. Xcode's `actool` made it from `macos/Alfonso.icon`;
  two runs give different bytes, so the finished file is kept here.
- `macos/colors/`: the icon in each color a person can pick, with a note of their own.
- `Alfonso.ico`: Windows.
- `linux/`: the PNG sizes a Linux desktop entry names.
- `windows/colors/` and `linux/colors/`: the finished color icons,
  kept byte for byte with their `SHA256SUMS`. Each program embeds only its own
  set: 513,046 bytes of Windows ICOs or 206,220 bytes of Linux 256-pixel PNGs.
  The ICOs include the separately drawn Windows small sizes.
- `alfonso.svg`: the source of the light icon.
- `colors/`: the small pictures of the icon's colors that Settings shows, with a note of
  their own.

To change the icon, replace all of them with a new set and rebuild.
