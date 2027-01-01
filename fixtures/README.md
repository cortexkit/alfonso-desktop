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

[`astrocyte-report-worker-folders-v1-pretag`](astrocyte-report-worker-folders-v1-pretag/) preserves Spending Tracker 0.1.10's untagged `report-worker-folders-v1` recordings, README and `SHA256SUMS`; no producer commit was supplied.

## Giving a recovery key to another computer

Approvals (cingulate) published the [served cards](vault-recovery-transfer-served-v1/),
[signed statements](vault-recovery-transfer-statements-v1/) and [vault-side reads](vault-recovery-transfer-owner-v1/)
under `test-vectors/` at tag `v0.96.0`, commit `2a978227fd331e704cfe77555f0a85cb3a805abd`.
Each directory preserves the producer’s samples, README and `SHA256SUMS`.
The [rollback recording](vault-recovery-transfer-undo-1229/) was supplied separately:
it covers Approvals 0.95.0, 0.94.0, then 0.95.0 again on the same database.
The [local check recordings](recovery-transfer-allow-v1/) are Credential Vault’s
tag `recovery-transfer-allow-v1` of version 0.11.0. That directory preserves the producer’s cases, README and manifest unchanged.

## Browser and Computer Use approval cards

[`cerebellum-calm-cards-v1-pretag`](cerebellum-calm-cards-v1-pretag/) preserves the
80 untagged card recordings and producer checksums from commit
`02d4a5d5a8c29a6f826445f910ea70910bb973bd`. `filed-email.json` preserves the eight
unchanged Mac-only email cards from commit `4c8e9df659dc24eefcac880253cf728eeb80ade8`.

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

| Producer | Tag | Commit | Vendored files |
| --- | --- | --- | --- |
| `ck account` 0.1.14 | `login-pair-earlier-work-v1-pretag` (untagged handoff) | Not supplied | [Both earlier-work recordings, README and SHA256SUMS](login-pair-earlier-work-v1-pretag/) |
| Fonsos and Projects 0.1.189 | `mail-assignments-v1-page-all-pretag` (untagged handoff) | Not supplied | [The read and the watch without a Fonso, and the watch with one](mail-assignments-v1-page-all-pretag/) |
| Backup and Restore 0.1.11 | `engram-own-account-v1-pretag` (untagged handoff) | Not supplied | [The page of a computer that left the account of its backups](engram-own-account-v1-pretag/) |
| Agent Coordination 0.1.23 | `agent-persona-v1.5` | `c9bd9da168ab7ce973f40924100935bbcab08284` | [A Fonso whose new shared instructions wait](agent-persona-v1.5/) |
| Agent Coordination 0.1.23 | `agent-configuration-v1.16` | `c9bd9da168ab7ce973f40924100935bbcab08284` | [The tools every Fonso has, before and in a chat, and one missing there](agent-configuration-v1.16/) |
| Fonsos and Projects 0.1.190 | `catalog-installed-many-pretag` (untagged handoff) | Not supplied | [300 installed packages of every kind](catalog-installed-many-pretag/) |

## Approving another computer by its code

[`computer-add-ops-v1`](computer-add-ops-v1/) is Connected
Devices' (Callosum) `test-vectors/computer-add-ops-v1` at its tag
`computer-add-ops-vectors-v1.0`, commit `2ff3d8585`, byte for byte.
The `SHA256SUMS` digest is
`94b9f0d6fb8b482c74a05bfaf3291e062d07f0f17a107069388f543296f233ea`.

[`own-alfonso-v1`](own-alfonso-v1/) keeps Connected Devices' authorization,
pairing and device inventory examples, producer README and `SHA256SUMS`
byte for byte. The manifest's SHA-256 is
`b7a5232376e26d57afb71b050ce479676593d0766905d9bb44e52c3adeb295b3`.

[`own-app-state-v1`](own-app-state-v1/) is Connected Devices 0.1.20's
`own-app-state-vectors-v1.0`, including the three states of `self.own_app`.
It preserves the producer’s samples, README and `SHA256SUMS` byte for byte.
The manifest's SHA-256 is
`569defb450492e73297bd5ba6bfe45eec9dcfa661e3f0b84cbc5daf821a0ac13`.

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

[`secret-copies-v1`](secret-copies-v1/) is Credential Vault’s
tag of the same name (version 0.11.0) for the keys and passwords checklist. It
preserves the producer’s README and every reply. The manifest came with the
handoff before the tag, which leaves it out; its digest starts with `09994d75`.
