# A rejected effort level

Each file contains the `lastRun` part of the chat entry as an open watch sees it (`live`) and as a new reader sees it (`reopened`). The run state, error, causes and model come from `thalamus-effort-unavailable-v1`, Thalamus's recording of a run that could not start with the chosen effort. The surrounding chat and `run_finished` notification are synthetic. These are the unchanged JSON files used in Desktop's `desk-effort-1229` trial (`f3f939d4e548310322dab8e9836eaa4c83e3291d`).

`confirmed.json` names the four rejected IDs in `lastRun.error.detail`. `missing.json` keeps the generic failure. Neither tells an app that the message can be sent again safely.
