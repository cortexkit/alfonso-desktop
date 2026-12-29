# Made-up samples: no module sent these

These files were written by hand on 23 December 2026. They show four members
of Third-Party Harnesses' `harness.status` rows that its recorded set
`../thalamus-harness-install-v1` doesn't have, and the two refusals of a chat
message over its program. Replace them with the producer's own recording once
there is one.

- `sign_ins`: the vault ids a program serves, or their beginnings. A sign-in
  needs the program when its vault id is that text, or begins with it and a
  colon.
- `download_bytes`: how large the download is, on a row that isn't installed,
  when known.
- `reason_code`: why an installation failed, beside `reason`:
  `download_failed`, `checksum_mismatch`, `disk_full`, `doesnt_start`,
  `unsafe_path` or `internal`. `failed-a-newer-code` holds a code the app
  doesn't know.
- `can_install`: whether CortexKit can install the program on this computer.
  Only the `status-opencode-*` files, added on 24 December 2026, have it: how
  OpenCode 2 stands when CortexKit can install it, and in
  `status-opencode-not-offered` when it can't.
- `send-refused-*`: Occipital's refusal of a chat message whose program isn't
  installed, or doesn't work.
- `refusal-cannot-ask`: an installation that needs the person's yes on a
  computer that can't ask for it, written on 26 December 2026 after what a
  Linux computer answered.

A reader must treat each of the four members as optional.
