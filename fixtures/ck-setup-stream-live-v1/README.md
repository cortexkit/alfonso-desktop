# A live setup run on a clean Mac

`clean-mac-21-parts.jsonl` is the stdout of a real `ck setup --stream`, as
the app read it, copied byte for byte.

- Source: a run of `ck setup --stream` (Subconscious's `ck`, core 0.24.115)
  on a clean macOS virtual machine.
- Contract: `ck.setup.event/v1` (see `../ck-setup-stream-v1/README.md`).
- 200 lines, two runs one after the other, each opening with its own `start`
  and plan of 21 parts:
  - Lines 1 to 37: the first run. Four parts are set up, then Credential
    Vault's download fails on the network and setup ends with exit code 1.
  - Lines 38 to 200: Try again. The parts already set up are configured or
    kept, the rest install in turn, the search models download, and setup
    ends with exit code 0.
- 184 part events, 5 questions and two ends in all.

The app's tests slice a run out of the file where they need one; the file
stays whole. Its paths are the virtual machine's.
`SHA256SUMS` lists the recording; this note is ours.
