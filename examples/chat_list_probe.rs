//! Follows real chats as one list and checks what Chat Views serves on this computer.
//! It only reads: `session.chat_watch` and `session.chat_read`.
//!
//! ```text
//! cargo run --example chat_list_probe -- broca/<session> [<harness>/<session> ...] [--seconds 60] [--back 400] [--out <folder>]
//! ```
//!
//! No chat text is printed or saved. On Unix, `--out` saves a diagnostic JSON
//! file per chat (including entry/message IDs), with mode 0600 and no overwrites.
//! Exits 0 on success, 1 for a list fault, or 2 if a chat could not be checked.
//!
//! Chat Views answers only an app that this computer trusts, so against the
//! running service the probe has to run inside such a build of Alfonso:
//! `alfonso-desktop --chat-probe <the same arguments>`, built with
//! `--features chat-probe`.

#[path = "chat_list_probe/run.rs"]
mod run;

fn main() -> std::process::ExitCode {
    run::run(std::env::args().skip(1)).into()
}
