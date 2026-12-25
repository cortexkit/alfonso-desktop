# Core’s phone-watch-v1.3 vectors

Copied unchanged from prefrontal’s `test-vectors/phone-watch-v1/` at tag
`phone-watch-v1.11` (tag object `e543c8bc38ff44f634527c370dd5e7cad4a490ab`, commit
`021e2fc34204e3fc318dd6f15985e861ebf0e8cb`). Each file was verified against the tag’s
`SHA256SUMS`, whose SHA-256 is
`4ee046038fa39ec3f9283c566560d40d81c83e1519e0cc1c1356ed808d908ae3`.

    370943a0a38aa35cc50748ff60c53f412a795f9c388bad2debccc036be35502d  asks-changes.json
    ca70c80e9c460e4dbd4ec4ed31e47eb0c0a176024c20d7b730e16af9b99e13d1  asks-desktop-delivery.json
    d5cbf89bb9a834e613295e18c77e0dfb7b00e5a1f3152c953cf4b975aecbfa4d  asks-resync.json
    5ac614ce41d9c5731e00e78ef91ca6d44bf215ab6cef136fbb51a752bc8d6907  asks-terminal.json
    44b73792d5d6aa0c78ded69b57fb549f4d7fd28b15bf8a42f18046db48c89b53  display-baseline.json
    602a5fb9b20b79043f231927fd8d93f358105920eb859e6df970b47ce85a7e59  display-expired-oversize.json
    6a12e364e906795f930f7abe7bd97d60aaa915b0f283a6a6e6f26744fb45eb15  display-incremental.json
    010f8e05b1f5ffb85a65d2e9e89a4e686e86406d26fef5d7039fe35618563e45  rooms-changes.json
    4176f2cb3f41db05e794b9216487575f420fe90917606011290df7c637eac259  rooms-removed.json

Source paths (local names retain the app’s existing names):

- `asks-changes.json`: `ask.watch_pending_for_user/changes.json`.
- `asks-desktop-delivery.json`: `ask.watch_pending_for_user/desktop-delivery.json`.
- `asks-resync.json`: `ask.watch_pending_for_user/resync.json`.
- `asks-terminal.json`: `ask.watch_pending_for_user/terminal.json`.
- `display-baseline.json`: `session.display_watch/baseline.json`.
- `display-expired-oversize.json`: `session.display_watch/expired-oversize.json`.
- `display-incremental.json`: `session.display_watch/incremental.json`.
- `rooms-changes.json`: `rooms.watch_for_user/changes.json`.
- `rooms-removed.json`: `rooms.watch_for_user/removed.json`.

An ask that arrived with `deliver: "desktop"`, the destination core chose for
it from the person's presence: the app raises a system notification only for
an ask core sent to the desktop.
