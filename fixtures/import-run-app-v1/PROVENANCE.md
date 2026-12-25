# Prefrontal's `import-run-app-v1` samples

- Producer: Prefrontal, `test-vectors/import-run-app-v1/`, recorded from its
  real `import.*` handlers by `import_run_app::tests::real_handler_samples`.
- The files are those of the tag `import-run-app-v1.4`, commit
  `14ade0ec13`. The set has the 61 samples of
  tag `import-run-app-v1.3` (commit
  `5423f4526333210c7013fc655d837d03291307a7`), 22 of which now say under
  `brought` what a finished project holds, and ten more for a project that
  comes with its memories and notes and no chat.
- The SHA-256 of the producer's `SHA256SUMS` is
  `720fdf780fa6d4a56c487ea92d0791a8daf369ad228142c7d507c9e23e5d7f83`.
- The 71 samples and the README are byte-for-byte copies of the producer's
  files. `wire::import_run::tests` checks each against `SHA256SUMS`.

Each sample shows the request and Prefrontal's reply bodies as its handler
returns them. A unary reply reaches the app wrapped in `{"result": …}`, a
refusal as the module's error, and each `import.watch` frame bare, so the
tests wrap the unary payloads before decoding them.
