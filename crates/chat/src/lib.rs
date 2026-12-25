//! The rules of a Fonso's chat, with no connection, no files and no UI: what a
//! reply of the chat's reader means, what to ask it and when to ask again, how
//! live words become stored messages, which older messages are let go again,
//! how fast words appear, and which rows the chat's list has ([`rows`]).
//!
//! `alfonso-wire` sends the requests and holds the watches over the daemon
//! connection, and passes these modules on under its own paths. An app draws
//! the rows. A rule here must hold for every Alfonso app, on a phone as on a
//! computer.

/// A test vector from the repository's `fixtures` folder, by its path there.
#[cfg(test)]
macro_rules! fixture {
    ($path:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/",
            $path
        ))
    };
}

/// [`fixture!`] as bytes.
#[cfg(any(test, feature = "test-support"))]
#[allow(unused_macros)]
macro_rules! fixture_bytes {
    ($path:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/",
            $path
        ))
    };
}

// First, so every module after it can use `log_line!` unqualified.
#[macro_use]
pub mod log;
pub mod activity;
pub mod ask_calls;
pub mod chat_levels;
pub mod clock;
pub mod context;
pub mod files;
pub mod follow;
pub mod map_states;
pub mod media;
pub mod model_names;
pub mod module_names;
pub mod money;
pub mod notices;
pub mod opens;
pub mod partial_json;
pub mod quick_chat;
pub mod reply_text;
pub mod resumed;
pub mod reveal;
pub mod rows;
pub mod sign;
pub mod spend_pause;
pub mod summed;
pub mod tool_display;
pub mod tool_label;
pub mod transcript;
pub mod wake;
pub mod words;

/// A management surface's success body, `{"result": <reply>}`. Published test
/// vectors are the bare replies inside it.
#[derive(serde::Deserialize)]
struct Success<T> {
    result: T,
}

/// The reply inside a success body.
pub fn decode<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, serde_json::Error> {
    serde_json::from_slice::<Success<T>>(body).map(|success| success.result)
}
