# Prefrontal's `import-run-app-v1` samples

- Producer: Agent Coordination, `test-vectors/import-run-app-v1/`, recorded from its
  real `import.*` handlers by `import_run_app::tests::real_handler_samples`.
- The files are those of the tag `import-run-app-v1.8` (commit `4b109eb509`,
  Agent Coordination 0.1.18). From `import-run-app-v1.6`, this adds three
  recordings of a stop and retries with another model, and structured causes
  alongside existing refusals.
- The SHA-256 of the producer's `SHA256SUMS` is
  `717058dd7c1f0bce857a72356a74e353eedb49ecf80c1a6d880529ac5f902b30`.
- The 81 samples and the README are byte-for-byte copies of the producer's
  files. `wire::import_run::tests` checks each against `SHA256SUMS`.

Each sample shows the request and Prefrontal's reply bodies as its handler
returns them. A unary reply reaches the app wrapped in `{"result": …}`, a
refusal as the module's error, and each `import.watch` frame bare, so the
tests wrap the unary payloads before decoding them.
