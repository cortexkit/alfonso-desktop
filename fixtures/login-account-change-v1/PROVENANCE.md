# Where these come from

Samples from the vault (Claustrum, the credentials module) of signing in again
with another account, recorded from its own handlers on 23 December 2026: the
tag `login-account-change-v1`, commit `b81d0ee5`. The accounts are invented. The
files are the vault's, byte for byte, checked against its `SHA256SUMS`.

The app replays all six cases: the `login.start` its own state builds, every
frame and connector row read, and the page that asks before the account changes.
The app's sign-in again names a saved sign-in by its id alone, as it did before
these samples, so the `provider` the samples send beside the id is left out of
that comparison.
