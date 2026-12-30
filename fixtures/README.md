# Sample replies

The tests read these. Most folders are copies of the sample replies that
CortexKit's modules publish with their code; the note in each says from which
repository, tag and commit. A copy is never edited: `SHA256SUMS` (or the note
beside it) lists its bytes. A folder ending in `-pretag` was copied before the
module tagged it.

Links and commands in a copied `README.md` belong to the module's own
repository and don't work here.

Agent Coordination's `ask-open-again-v1.1`, `persona-authoring-v1.7`, and
`causes-prefrontal-v1.2` samples are from commit `960048603b`. The causes
manifest does not name its JSON file; its provenance records the Git blob and
an independently computed digest instead.

Names in file names and links stand for these names in the app:

| In file names and links | In the app |
| --- | --- |
| Subconscious, `subc`, "the daemon" | CortexKit's daemon |
| Prefrontal, "core" | Agent Coordination |
| Cingulate | Approvals |
| Claustrum, "the vault" | Credential Vault |
| Callosum | Connected Devices |
| Entorhinal | Agents and Projects |
| Occipital | Chat Views |
| Basal | Automations |
| Plexus | Service Connections |
| Striatum, "routing" | AI Model Routing |
| Astrocyte | Spending Tracker |
| Fusiform | Model Catalog |
| Insula | Usage Limits |
| Cerebellum | Browser and Computer Use |
| Colliculus | Voice and Media |
| Thalamus | Third-Party Harnesses |
| Engram | Backup and Restore |

## Giving a recovery key to another computer

Approvals (cingulate) published the [served cards](vault-recovery-transfer-served-v1/),
[signed statements](vault-recovery-transfer-statements-v1/) and [vault-side reads](vault-recovery-transfer-owner-v1/)
under `test-vectors/` at tag `v0.96.0`, commit `2a978227fd331e704cfe77555f0a85cb3a805abd`.
Each directory preserves the producer’s samples, README and `SHA256SUMS`.
The [rollback recording](vault-recovery-transfer-undo-1229/) was supplied separately:
it covers Approvals 0.95.0, 0.94.0, then 0.95.0 again on the same database.
The Credential Vault’s owner provided the [local check recordings](recovery-transfer-allow-v1-pretag/)
on 30 December 2026 as a preview of the version after 0.10.0, before a Git ref was available.
That directory preserves the producer’s cases, README and manifest unchanged.

## Operator review sets

| Producer | Tag | Commit | Vendored files |
| --- | --- | --- | --- |
| Subconscious (`vectors/operator-review-v1/`) | `operator-review-v1-v1.2` | `9a48e2df0b0358ed9bf2443429734fb8ecb2a26e` | [Daemon-side vectors](operator-review-v1/) |
| Connected Devices | `presence-review-vectors-v1.0` | `65ffda19` | [Device-side vectors](presence-review-vectors-v1.0/) |

These two sets contain only synthetic examples. Each directory preserves the
producer's README, JSON samples, and `SHA256SUMS` byte for byte. The
`operator_review_vectors` integration tests pin the checksum manifests and
verify every file they list. Vendor a new tag instead of editing these files.

## Automations pause and resume

[`flows-phone-v1.13-pretag`](flows-phone-v1.13-pretag/) is the untagged
Automations (Basal) handoff for `flows-phone-v1.13`, manifest SHA-256
`b61f800323460440c0f893dce6705ea7b5444d468ec6b41f8fadedb23782ab36`.
It preserves the producer's README, manifest, and all 60 JSON samples.

## A Fonso's paused turn

[`fleet-paused-0115-pretag`](fleet-paused-0115-pretag/) is the untagged Agent
Coordination 0.1.15 `fleet.status` handoff. No producer tag or commit was
supplied. The JSON, producer's README and `SHA256SUMS` are unchanged.

## Adding a computer with an emailed code

[`login-email-json-v1`](login-email-json-v1/) holds the recordings of
`ck account login` from `cortexkit-account` at its tag `v0.1.5`, commit
`2b774a006c20`, `crates/account-cli/tests/fixtures/login-email-json-v1`. It
keeps the synthetic recordings, the producer’s README, and `SHA256SUMS` byte
for byte.

## History of answers

[`answer-history-v1.1`](answer-history-v1.1/) is Approvals'
(Cingulate) `test-vectors/answer-history-v1` at its tag `answer-history-v1.1`,
commit `92d351ebe3b3`. The manifest's SHA-256 is
`ab32f9756ee155d16137060d19f6ed39f4b0b13542c023e56cecf3c99a6128d3`.
It keeps all of it byte for byte: the pages of `consent.history`, its rarer
members, permissions given and denials lifted without a request, removed
permissions, deleting the history, an empty one and every refusal. The reader
of them is `crates/wire/src/wire/answer_history.rs`.

## Removing another device from the account

[`desktop-device-removal-v1`](desktop-device-removal-v1/) holds the recordings
of `device-removal-other/v1` from Connected Devices' tag
`desktop-device-removal-vectors-v1.0` (0.1.13), with their contract and
checksum. The operation identities and browser links are invented examples.

[`secret-copies-v1-pretag`](secret-copies-v1-pretag/) is the untagged Credential
Vault handoff for the keys and passwords checklist. It preserves the producer’s
README, manifest and every reply. The manifest’s digest starts with `09994d75`.
