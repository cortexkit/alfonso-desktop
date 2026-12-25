# Core’s fleet-status-watch vectors

Copied unchanged from prefrontal’s `test-vectors/phone-watch-v1/` at tag
`fleet-status-vectors-v1.3` (tag object `0f45c9b00e320b237e6b251852f0c24699abcc7b`,
commit `fb2ec9e522e65f26e60eb7c0a1f9fc73e9a7bd35`). Each file was verified against the tag’s
`SHA256SUMS`, whose SHA-256 is
`50c60cbaf0b29f978b6d69f71c44480173183f85f9c65ba9a8d793abd3ed97ad`.

This folder keeps only the fleet watch notices the app already uses, not
`fleet.status_watch/pending-ask-without-residence.json` or the other operations
listed in Prefrontal's `test-vectors/phone-watch-v1/SHA256SUMS`.

    05333eb10afec1c072cfe76d40ffc1384c96d4355ee9863063aa3defdd94c915  changes.json
    6d11171863ad2be1c34b1fa72c409098a430332b188f740c6bea0e3c808b544e  degraded-changes.json
    ef44662f4766f90fc9476feb5cebf49b644a895b89398ca06f5e78f9baeb5bf6  degraded-resync.json
    44772262d76f3a8f03223f4d2f7e4f071aada3e549045311852ff9e65e637114  dnd-clear.json
    3bfad79870bd7934202100db3cd972a4859ed64b3af1ccb7e61a5614f203f69e  dnd-full-expiry.json
    6b49f995fa6cece3918f85a8a1e1bd73ed88ee3598f59094123e4fefe14b51db  dnd-move-hold-clear.json
    e7cc91d8c56d6975ce8875e9ac09ee51fe3d376928638c569c9246900a377209  dnd-move-hold-set.json
    98c922551094ffb890b9d4595e69fae7cdb0e15a7188353d2ddadf79cbe2643d  dnd-partial-expiry.json
    4f48d7b2b1c0f596bc891127605a6cc0b6401388123970be08bd3064e1de1b17  dnd-set.json
    5a6ab6034a39279679780a6014305e6b882dd62db1d143abf05160614fe068ad  recovered-changes.json
    82f877d8c5a044d16d98bff65c15d1854790997ca97cbf15c0ea8c062e75c88c  removed.json
    099cb92622003a6989b86cb28df2ee8981c55578c875beaea9295295c656f6db  resync.json
    cb02fc7d035fdce0da6b0ed0b2aae7de099bf92cb6a873349ec20f9aa3ed4bfa  split.json

Source paths (local names retain the app’s existing names):

- `changes.json`: `fleet.status_watch/changes.json`.
- `degraded-changes.json`: `fleet.status_watch/degraded-changes.json`.
- `degraded-resync.json`: `fleet.status_watch/degraded-resync.json`.
- `dnd-clear.json`: `fleet.status_watch/dnd-clear.json`.
- `dnd-full-expiry.json`: `fleet.status_watch/dnd-full-expiry.json`.
- `dnd-move-hold-clear.json`: `fleet.status_watch/dnd-move-hold-clear.json`.
- `dnd-move-hold-set.json`: `fleet.status_watch/dnd-move-hold-set.json`.
- `dnd-partial-expiry.json`: `fleet.status_watch/dnd-partial-expiry.json`.
- `dnd-set.json`: `fleet.status_watch/dnd-set.json`.
- `recovered-changes.json`: `fleet.status_watch/recovered-changes.json`.
- `removed.json`: `fleet.status_watch/removed.json`.
- `resync.json`: `fleet.status_watch/resync.json`.
- `split.json`: `fleet.status_watch/split.json`.

`split.json` splits its 800 rows between two parts of 679 and 121 rows.

`resync.json`, `changes.json` and `removed.json` each hold one
`fleet.status_watch` notice as core serves it: a `resync` with every row, a
`changes` notice patching one row, and a `changes` notice removing that
patched Alfonso. The resync was captured for a different Alfonso.
`split.json` holds, as an array, the parts of one batch too large
for one notice. Every notice carries the cursor
`<process epoch>:<view version>` and `final`, which only a batch's last part
sets.

`degraded-resync.json`, `degraded-changes.json` and `recovered-changes.json`
are rows core couldn't read whole. Core names the parts it couldn't read in
`unavailableGroups` and leaves their fields out of a whole row, or sends them
as `null` in a patch; `recovered-changes.json` sends them again with
`unavailableGroups: null`. The app keeps the last value read for those
fields.

The four `dnd-*.json` files are `changes` notices for one Alfonso's
do-not-disturb state: `dnd_layers` lists each hold in force as
`{layer, until_ms}` (`user_fleet`, `user_agent` or `agent_self`), and
`dnd_until_ms` is the latest of them. `dnd-set.json` adds a hold;
`dnd-partial-expiry.json` patches only the layers, leaving `dnd_until_ms`
as it was; `dnd-clear.json` and `dnd-full-expiry.json` remove both fields
with null.

`dnd-move-hold-set.json` and `dnd-move-hold-clear.json` show a `move_hold`
layer with a timed `held_by` claim, then the hold lifted with null.
