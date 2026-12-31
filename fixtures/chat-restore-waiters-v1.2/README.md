# Chats after restore and undo

`thal-waiters-v1.2-468628ae.json` records Chat Views at `468628ae`: full and
simple lists of the held and queued chats after restore and after undo.

The upstream inputs are the version 1.2 restore outcomes from the private
development version of Third-Party Harnesses 0.1.7 (`thalamus-harness-module`),
with the runner and store exchange at `e76a99b9b7d6047e25d8b432e87c32a42808ad98`
and the `llm-runner` contract crate 0.10.117. Desktop receives the Chat Views
lists, not the runner's raw receipts.

The list recording is copied byte for byte and pinned in
`crates/core/tests/pin_checksums/chat.rs`. The message text is synthetic.
