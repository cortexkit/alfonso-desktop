# Made-up samples: no module sent these

These files were written by hand on 26 December 2026, after the Local AI
Engine's wire contract v1. They show what its recorded sets
`../model-download-1205` and `../models-catalog-speech-v1-pretag` don't have.
Replace them with the engine's own recording once there is one.

- `status-*.json`: a `model.status` reply for each state of a download of
  Qwen3-ASR, whose replies also give `download_bytes`. The contract names the
  failures' codes and details, not where they stand inside `error`: here they
  stand as in a recorded refusal.
- `refused-*.json`: refusals of `models.remove`, `models.download` and
  `model.status`, in the envelope of the recorded ones.
