//! Pictures of the review with Save program and of the page after the save,
//! in the states a press leaves them. Core's own presses bring each state
//! about, from answers in the shape Subconscious and the vault give them;
//! nothing is sent.

use alfonso_core::panes::catalog::add_server::stdio::install::WAIT;
use alfonso_core::panes::catalog::add_server::stdio::save::{Approval, Saves, Step};
use alfonso_core::panes::settings::safety::{Answer, Planned, Request};
use alfonso_core::wire::connections::add_mcp::{Outcome, Refusal};
use alfonso_core::wire::login::create::KeyText;
use alfonso_core::wire::settings::{PlanView, decode_plan};

use super::super::Install;
use super::*;
use crate::dialog::add_server::{opened, opened_mut};
use crate::source::connections::add_server::stdio::saves_for_picture;

const PLAN: &[u8] =
    include_bytes!("../../../../../fixtures/config-settings-v1/pending-edit-plan.json");
const SLUG: &str = "notes-index";
/// The Alfonsos the sample picks.
const PICKED: [&str; 2] = ["Clio", "Alma"];
/// The daemon link a picture's press is made on, though a picture has none.
const LINK: u64 = 1;

/// The review of `stdio`.
pub(super) fn review(mut stdio: Stdio) -> Stdio {
    stdio.show(Page::Review);
    stdio
}

/// How far a picture's press goes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Until {
    /// This computer asks the person to confirm.
    Asking,
    /// The person declined.
    Declined,
    /// No answer to the apply came, and the settings don't tell.
    Unsure,
}

/// The review of `stdio` after Save program was pressed.
pub(super) fn pressed(s: &mut App, stdio: Stdio, until: Until) {
    show(s, review(stdio));
    let window = s.windows.first_id();
    let now = crate::gate::now(s);
    let mut saves = Saves::default();
    let dialog = opened_mut(s, window).expect("the picture's dialog");
    let opening = dialog.core.opening();
    let stdio = &mut dialog.stdio;
    let approval = stdio.shows(opening, Some(LINK)).expect("nothing stops it");
    let keys = stdio
        .fields
        .iter()
        .filter(|fields| fields.secret)
        .map(|fields| (fields.row, KeyText::new(fields.value.text.clone())))
        .collect();
    let (attempt, step) = saves.start(&approval, keys).expect("the first press");
    stdio.pressed(attempt);
    let steps = go(&mut saves, attempt, step, &approval, until);
    for step in steps {
        if let Step::Report(report) = step {
            // The page has the settings already, so it reads nothing.
            let _ = stdio.report(&report, now, None);
        }
    }
    if until == Until::Declined {
        let asked = stdio.ask_vault();
        stdio
            .variables_mut()
            .vault_answered(asked, Ok(&vault(&approval)));
    }
    *saves_for_picture(s) = saves;
}

/// Answers each step of the press, up to `until`.
fn go(
    saves: &mut Saves,
    attempt: u64,
    first: Step,
    approval: &Approval,
    until: Until,
) -> Vec<Step> {
    let mut step = first;
    loop {
        let next = match step {
            Step::Create { .. } => {
                let id = &keys_of(approval)[0];
                let reply = json!({ "result": { "id": id, "incarnation": "a".repeat(32) } });
                let reply = serde_json::to_vec(&reply).expect("a reply encodes");
                saves.created(attempt, Ok(&reply), None, Some(approval))
            }
            Step::Settings(Request::UndoPlan { ref edits, .. }) => {
                let alfonso_core::wire::settings::EditAction::Set(entry) = &edits[0].action else {
                    unreachable!("a new entry is set");
                };
                let plan = Planned::Plans(vec![plan(entry)]);
                saves.planned(attempt, plan, Some(approval))
            }
            Step::Settings(Request::Apply { digest, .. }) => match until {
                Until::Asking => return Vec::new(),
                Until::Declined => {
                    return saves.applied(attempt, &digest, Answer::Declined);
                }
                Until::Unsure => saves.applied(attempt, &digest, Answer::Lost),
            },
            Step::Settings(Request::Shows { serial, .. }) => {
                return saves.shown(serial, &Err(String::new()));
            }
            other => return vec![other],
        };
        step = next.into_iter().next().expect("the press goes on");
    }
}

/// The vault's ids of the approval's keys.
fn keys_of(approval: &Approval) -> Vec<String> {
    approval
        .reviewed
        .variables
        .iter()
        .filter(|variable| approval.reviewed.new_keys().any(|row| row == variable.row))
        .map(|variable| format!("apikey:mcp-env-{SLUG}:{}", variable.name))
        .collect()
}

/// The vault's list with those keys.
fn vault(approval: &Approval) -> Vec<u8> {
    let rows: Vec<Value> = keys_of(approval)
        .into_iter()
        .map(|id| {
            json!({ "groups": [], "id": id, "incarnation": "a".repeat(32), "kind": "api_key",
                "name": id, "permissions": [], "setup": [], "status": { "state": "ok" } })
        })
        .collect();
    serde_json::to_vec(&json!({ "result": { "rows": rows } })).expect("a list encodes")
}

/// The recorded edit plan, with a row for each member of `entry` in place of
/// its own.
fn plan(entry: &Value) -> PlanView {
    let sample: Value = serde_json::from_slice(PLAN).expect("a recorded plan");
    let mut view = sample["reply"]["view"].clone();
    let rows: Vec<Value> = entry
        .as_object()
        .expect("an entry")
        .iter()
        .flat_map(|(member, value)| match value.as_object() {
            Some(inner) => inner
                .iter()
                .flat_map(|(name, held)| {
                    let (kind, value) = held
                        .as_object()
                        .and_then(|held| held.iter().next())
                        .expect("a variable");
                    [(format!("{member}/{name}/{kind}"), value.clone())]
                })
                .collect(),
            None => vec![(member.clone(), value.clone())],
        })
        .map(|(path, value)| {
            json!({ "apply": "live", "module_id": "mcp-stdio-adapter",
                "new": { "kind": "value", "value": value }, "new_source": "user",
                "old": { "kind": "value", "value": null }, "old_source": "default",
                "path": format!("/servers/{SLUG}/{path}"), "project_id": null, "reasons": [] })
        })
        .collect();
    let changes = &mut view["plan"]["changeset"];
    changes["fields"] = json!(rows);
    changes["apply_plan"]["edit_plan"]["write_back"][0]["module_id"] = json!("mcp-stdio-adapter");
    let reply = json!({ "op": "config.plan", "view": view });
    decode_plan(&serde_json::to_vec(&reply).expect("a plan encodes")).expect("a plan reads")
}

/// Where a picture of the page after the save stands.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum After {
    /// This computer hasn't loaded the program yet.
    Waiting,
    /// It hadn't when the wait ended.
    NotLoaded,
    /// It has, and two Alfonsos are picked.
    Ready,
    /// The settings hold another program than the one saved.
    Changed,
    /// Service Connections is too old to install servers.
    TooOld,
}

/// The page after `stdio`'s program was saved.
pub(super) fn installing(s: &mut App, stdio: Stdio, after: After) {
    show(s, review(stdio));
    let window = s.windows.first_id();
    let now = crate::gate::now(s);
    let dialog = opened_mut(s, window).expect("the picture's dialog");
    let opening = dialog.core.opening();
    let stdio = &mut dialog.stdio;
    let approval = stdio.shows(opening, Some(LINK)).expect("nothing stops it");
    let checked = &approval.reviewed.checked;
    let (entry, slug) = (checked.entry.clone(), checked.slug.as_str());
    let mut held = entry.value();
    if after == After::Changed {
        held["command"] = json!("another-program");
    }
    let mut list: Value = serde_json::from_slice(LIST).expect("a recorded list");
    if after != After::Waiting {
        let row = json!({ "id": format!("mcp:{slug}"), "kind": "mcp_server", "transport": "local",
            "category": "other", "name": slug, "status": { "state": "ready" },
            "settings": { "module": "mcp-stdio-adapter", "path": format!("/servers/{slug}") },
            "access": { "effective": entry.access.word(), "folders": entry.folders } });
        list["rows"].as_array_mut().expect("rows").push(row);
    }
    let mut install = Install::new(opening, &checked.name, slug, entry, now);
    let reads = install.reads();
    let show = settings_with(&json!({ slug: held }));
    let list = decode_list(&serde_json::to_vec(&list).expect("a list encodes")).expect("a list");
    if after == After::NotLoaded {
        install.expire(now + WAIT);
    } else {
        install.settings_answered(reads.settings.expect("a read"), Some(&show));
        install.list_answered(reads.list.expect("a read"), Some(&list));
    }
    stdio.install = Some(install);
    stdio.show(Page::Install);
    if !matches!(after, After::Ready | After::TooOld) {
        return;
    }
    let dialog = opened(s, window).expect("the picture's dialog");
    let candidates = crate::dialog::add_server::offered(s, dialog);
    let picked: Vec<String> = candidates
        .iter()
        .filter(|one| PICKED.contains(&one.name.as_str()))
        .map(|one| one.id.clone())
        .collect();
    let install = opened_mut(s, window)
        .and_then(|opened| opened.stdio.install_mut())
        .expect("the page after the save");
    for id in &picked {
        install.toggle_pick(id, &candidates);
    }
    if after == After::TooOld {
        install.pressed(1);
        install.report(1, &Outcome::Refused(Refusal::TooOld));
    }
}
