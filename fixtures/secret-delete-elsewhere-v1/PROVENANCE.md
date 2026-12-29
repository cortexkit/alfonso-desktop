# Source

Copied byte for byte from the verified `cortexkit/claustrum` v0.8.0 handover,
commit `23970ee4`, `crates/credentials-module/tests/fixtures/secret-delete-elsewhere-v1`.
The samples record the vault listing and deleting a synced sudo password kept
for another computer, including local confirmation when that computer is
unreachable or unpaired. The vaults, identities and keys are synthetic.

Checked `inputs.json` and `samples.json` against the producer's `SHA256SUMS`.
The desktop's checksum test pins that manifest and the producer's `README.md`
separately.
