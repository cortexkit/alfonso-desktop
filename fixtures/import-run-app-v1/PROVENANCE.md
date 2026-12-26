# Prefrontal's `import-run-app-v1` samples

- Producer: Prefrontal, `test-vectors/import-run-app-v1/`, recorded from its
  real `import.*` handlers by `import_run_app::tests::real_handler_samples`.
- The files are those of the tag `import-run-app-v1.6` (commit `7406063cb1`),
  which has the 71
  samples of the tag `import-run-app-v1.4` (commit `14ade0ec13`), three of
  which now say that a chat waits while its persona's package is installed, and
  seven more: one of such a wait, one of a persona that needs the person in the
  Catalog, two of a chat that is converted, and three starts that name old
  projects whose folder is gone.
- The SHA-256 of the producer's `SHA256SUMS` is
  `454ee315d21900cda87f347c8958bf22d8193cb328719dd1b85747cace0c6c23`.
- The 78 samples and the README are byte-for-byte copies of the producer's
  files. `wire::import_run::tests` checks each against `SHA256SUMS`.

Each sample shows the request and Prefrontal's reply bodies as its handler
returns them. A unary reply reaches the app wrapped in `{"result": …}`, a
refusal as the module's error, and each `import.watch` frame bare, so the
tests wrap the unary payloads before decoding them.
