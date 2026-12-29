# Local AI Engine model download: live replies (5 Dec 2026)

These bodies were recorded from the live module on the development Mac (`ck-synapse` `49a434b5`) with `subc_call`. The requests are shown below. The contract text is `docs/wire-contract-v1.md` in cortexkit/synapse, sections `models.catalog`, `models.download` and `model.status`.

## models.catalog (query)

Request: `{}`, or `{query?, task?}` filters. Unknown params are refused.

Reply: `{catalog_revision, models[]}`. Each row has `{id, task, name, description, default_for_task, upstream {hf_repo, revision}, manifest_digest, download_bytes, install_state, backends[]}`.

- `install_state` is one of `not_installed`, `installed` or `stale`. Only `installed` means installed. `stale` means an older install that needs `models.download` again.
- `download_bytes` is the size to fetch for this computer's runnable backends. It doesn't change after install.
- Each `backends[]` row is `{backend, lane_id, fingerprint, runnable, reason, installed, self_check}`. Offer a model only if some backend has `runnable: true`. When it isn't runnable, `reason` is `not_supported_on_platform`, `device_missing`, `device_below_floor` or `worker_missing`.

Files: `models-catalog-installed.json` (`{"query":"qwen3-embedding"}`) and `models-catalog-not-installed.json` (`{"query":"gte-modernbert-base"}`).

## models.download (mutate)

Request: `{catalog_id, request_key?}`. `catalog_id` is the row's `id`, for example `qwen3-embedding-0.6b`. A lane id such as `qwen3-embedding-0.6b-ane` is refused with `invalid_request`. Omit `request_key`; the default key makes repeated calls attach to the same job.

Reply: a flat status, `{job_id, state}`, starting at `queued` or `downloading`. Calling it for a model that's already installed is safe: the job goes straight from `queued` to `committed` and fetches nothing.

Files: `models-download-installed.json`, `models-download-queued.json`, `models-download-lane-id-refused.json` and `models-download-unknown.json` (`unknown_model`). Errors arrive inside `result.error`, with `class`, `code`, `details` and `safe_to_retry_same_request`.

## model.status (query)

Request: `{job_id}`. Reply: the same flat status with `kind: "models.download"` added.

- **States:** `queued`, `downloading` (`bytes_done` and `bytes_total`, both always present in this state), `verifying`, then one of three terminal states: `committed` (installed), `failed` (with `error`), or `cancelled`.
- `bytes_done` and `bytes_total` appear only in `downloading`; `bytes_total` is known from the catalog pins before the first byte.
- `failed` codes include `download_failed {file, reason: network | http_status | storage_full, http_status}`, `artifact_invalid` and `module_restarted`. A download fails after 60 s with no body bytes.
- **Cancel:** `models.download.cancel {job_id}` cancels the download for every caller attached to it.

These recordings don't include a real `downloading` or `verifying` body, because the files were already on disk. The shapes are `{"job_id": "…", "state": "downloading", "bytes_done": 123, "bytes_total": 456}` and `{"job_id": "…", "state": "verifying"}`.

File: `model-status-committed.json`.

## The command a person types

`ck-synapse` has no download verb; it serves only the daemon. The person-facing command is `ck-synapse-opctl models download qwen3-embedding-0.6b` from the managed bin folder. It prints progress lines on stderr (`queued`, `downloading (<done>/<total> bytes)`, `verifying`) and ends with `qwen3-embedding-0.6b is installed; lanes: …`, exit 0. Ctrl-C stops watching without cancelling.

`models-remove.json` is the cleanup after the recording.
