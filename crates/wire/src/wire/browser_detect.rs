//! Whether Browser and Computer Use (the cerebellum module) finds the stable
//! version of Google Chrome on this computer, for the Fonso browser setting
//! on its Settings page:
//!
//! - `browser.detect {}` on the module's management surface answers
//!   `{"result": {"status": …}}`, with `product` beside a `detected` status.
//!
//! The module answers from the settings it runs with now: a changed Fonso
//! browser setting applies only after the module restarts, so the answer can
//! say `off` while the setting already says Automatic, or the other way
//! round. The module never starts Chrome to answer. Pinned by
//! `fixtures/cerebellum-browser-detect-v1`.

use serde::Deserialize;
use subc_client_rs::{CallError, SubcConsumer};

use super::{Op, Request, call_options, decode, out_of_reach, read_refusal, request};

/// The module that answers, by its id.
pub const MODULE_ID: &str = "cerebellum";

/// What the read is, in a failed read's words for the log.
const WHAT: &str = "its browser check";

/// The read: it takes no parameters.
pub fn detect() -> Request {
    request(Op::BrowserDetect, &serde_json::json!({}))
}

/// What the module found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// The stable version of Google Chrome is installed and verified.
    Detected,
    /// Every place the stable version can be installed was checked, and it
    /// is in none of them. A Beta or Unstable Chrome alone answers this.
    NotInstalled,
    /// The module runs with the Fonso browser off, so it didn't look.
    Off,
    /// This build of the module can't look for installations on this
    /// computer. It says nothing about whether Chrome is there.
    Unsupported,
    /// The module looked but couldn't establish either way.
    Unverified,
    /// A status newer than this app, or none given: the page says nothing
    /// for it rather than guess what it means.
    #[default]
    #[serde(other)]
    Unknown,
}

/// The module's answer.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Detection {
    /// Absent reads as [`Status::Unknown`], as an unknown status does: the
    /// rest of a reply never stands in for it.
    #[serde(default)]
    pub status: Status,
    /// The product found, given only with `detected`. Absent otherwise; the
    /// page's words always name Google Chrome, the one browser the module
    /// looks for, so nothing depends on it.
    #[serde(default)]
    pub product: Option<String>,
}

/// The answer in a reply body, wrapped in `{"result": …}` as the management
/// surface sends it. Public so a test can play a recorded reply through the
/// same decoder.
pub fn decode_detection(bytes: &[u8]) -> Result<Detection, String> {
    decode(bytes).map_err(|error| format!("an unreadable browser check: {error}"))
}

/// Asks the module on this computer. The error is for the log: the page
/// says the same for every failed read.
pub async fn read(consumer: &SubcConsumer) -> Result<Detection, String> {
    let (target, identity, body) = detect();
    let bytes = super::call(consumer, target, identity, body, call_options())
        .await
        .map_err(|error| describe(&error))?;
    decode_detection(&bytes)
}

fn describe(error: &CallError) -> String {
    match error {
        CallError::Module(refusal) => read_refusal(
            MODULE_ID,
            WHAT,
            &refusal.code,
            &refusal.message,
            false,
            None,
        ),
        other => out_of_reach(MODULE_ID, other),
    }
}

#[cfg(test)]
mod tests;
