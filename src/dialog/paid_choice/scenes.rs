//! The question about a paid key for pictures, wherever it shows: routing's
//! recorded replies (`fixtures/route-settings-page-v1.1/paid-choice.json`)
//! with the names of real companies in the place of the invented ones.

use alfonso_core::wire::routing_page::{Page, page_reply};
use serde_json::{Value, json};

use super::{open_on, said_yes};
use crate::source::routing_page::paid::{self, Stage};
use crate::state::{App, SCENE};

/// The plan every scene asks about, and the vault's id of its key.
pub(crate) const PLAN: &str = "openai-platform";
pub(crate) const KEY: &str = "apikey:openai";
/// The second plan, where there is one.
pub(crate) const SECOND: &str = "anthropic-platform";

/// Which keys the computer has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Keys {
    /// One paid key and nothing else, so no task can run by itself.
    One,
    /// Two of them.
    Two,
    /// One that nobody decided about, on a computer whose tasks can run.
    Another,
}

/// Routing's page for a computer with `keys`.
pub(crate) fn page(keys: Keys) -> Page {
    page_reply(reply(keys).to_string().as_bytes()).expect("the reply is whole")
}

pub(crate) fn reply(keys: Keys) -> Value {
    const CASES: &str = include_str!("../../../fixtures/route-settings-page-v1.1/paid-choice.json");
    let named = CASES
        .replace("account-example-ai", KEY)
        .replace("example-ai", PLAN)
        .replace("account-example-lab", "apikey:anthropic")
        .replace("example-lab", SECOND);
    let cases: Value = serde_json::from_str(&named).expect("the sample is JSON");
    let case = match keys {
        Keys::One | Keys::Another => "open",
        Keys::Two => "second-key-after-a-saved-yes",
    };
    let mut page = cases[case]["reply"]["result"].clone();
    if keys == Keys::Two {
        let plans = [SECOND, PLAN].map(|id| json!({"id": id, "locked": null}));
        page["paid_choice"] = json!({"plans": plans, "jobs_refused": true});
    }
    if keys == Keys::Another {
        page["paid_choice"]["jobs_refused"] = json!(false);
    }
    page
}

/// Holds the question for the places that show it, without a dialog.
pub(crate) fn hold(s: &mut App, keys: Keys) {
    paid::sample(&mut s.data, &page(keys), PLAN, Stage::Asked);
}

/// The dialog over what the scene's window shows, with an answer as far as
/// `stage`.
pub(crate) fn dialog(s: &mut App, keys: Keys, stage: Stage) {
    hold(s, keys);
    open_on(s, SCENE, PLAN, None);
    if stage != Stage::Asked {
        paid::sample(&mut s.data, &page(keys), PLAN, stage);
    }
}

/// The dialog's last page, after a yes. The question is no longer open then,
/// so no other place asks it.
pub(crate) fn last_page(s: &mut App) {
    open_on(s, SCENE, PLAN, None);
    let window = s.windows.id_of(SCENE);
    said_yes(s, window);
}
