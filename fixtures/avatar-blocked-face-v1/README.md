# Blocked faces

These are the 28 Blocked pictures at 256 pixels from the [avatar library](https://github.com/cortexkit/avatar) at `avatar-blocked-face-v1`, commit `0ca2145af1a0a7ef00561a1f656f6b278a0a12cb`.
The original `vectors/image/manifest.json`, the PNGs in that directory and the four genome files from `vectors/wild/` are copied without changes, by basename. The full manifest also lists pictures outside this set. `SHA256SUMS` records the bytes copied here.

The recorded pictures keep the ground shadow and use premultiplied alpha. Desktop drops the shadow and uses straight alpha. The test checks the recorded pictures first, then checks the app's rendering at its own settings.
