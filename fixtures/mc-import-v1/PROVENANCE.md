# Magic Context's `mc-import/v1` samples

- Producer: Magic Context, `crates/mc-module/testdata/mc-import-v1/`
  at tag `mc-import-samples-v1` (tag object `f3d7a089dca19dc9aa7619ffc249c81c5e43d06a`,
  commit `3ea708f7320c1abfc02058d239d4661258003084`).
- SHA-256 of the producer's `SHA256SUMS` file:
  `ae3f9413aee53cec1f218a6c7b1752d4b1c7a38183d4ee28bef1e3c946bb0fbc`
- Every file, including the producer's `README.md`, is copied byte for byte.
  All 60 files listed in `SHA256SUMS` match it.

The app calls only `import.scan`, the listing of what the old 0.49 store and
each harness hold, which the import sheet shows. `import.check`,
`import.project` and `import.run` are Prefrontal's to call during an import
run; their samples are pinned with the rest so the set stays whole.
