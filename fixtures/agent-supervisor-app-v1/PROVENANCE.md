# agent-supervisor-app-v1

Copied byte for byte from Prefrontal's `test-vectors/agent-supervisor-app-v1/` at tag
`agent-supervisor-app-v1` (a tag on commit `6fb19cf01169e6cdec04d87e72fe0d2f2e89b81e`).
The producer's `SHA256SUMS` verifies `samples.json` with `shasum -a 256 -c SHA256SUMS`;
`samples.json`'s SHA-256 is
`8e0971e2f6236f60b729dcc09fe9612b5f3bf2e9d016f84eabd7b8e431267d5b`, and `SHA256SUMS`'s is
`e8d42a8716b1d3a98d14e98c73d1c0c83d81bb601bf93dca9f1a2961951a4499`.

`README.md` is Prefrontal's own. The samples cover `agent.set_supervisor` as the desktop
app sends it: putting a head under a workspace head, back under the person, and each
refusal, including the person declining the computer's check. Success replies come
wrapped in `{"result": …}`; refusals are module errors.
