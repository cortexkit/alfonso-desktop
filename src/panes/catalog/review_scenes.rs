//! Disconnected pictures of the review of a Catalog install or update, in
//! each state it can have. Every review is a recorded service reply
//! (`fixtures/catalog-review-v2`) read through the live decoder and checked
//! by core's rules; what's installed is the recorded `catalog.installed`
//! reply, or an empty list for a package not installed. The pictures of a
//! plugin's permissions set Service Connections' published plugin examples
//! into a recorded plugin review ([`permissions`]). A picture sends
//! nothing: an approval is taken as far as core's own state, and its answer
//! is the recorded one.

use alfonso_core::panes::catalog::review::{
    self as rules, Answered, Inventory, Noun, Now, Opening, Operation,
};
use alfonso_core::wire::Op;
use alfonso_core::wire::projects::review::{self as wire, Reply};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::review::Opened;
use crate::dialog::Dialog;
use crate::panes::sign_ins::connect_samples::{Accounts, Installed};
use crate::shown::Shown;
use crate::source::catalog_reads::reviews::HERE;
use crate::source::catalog_reads::{local_scene, review_facts};
use crate::state::App;

pub(crate) const CTO: &str = include_str!("../../../fixtures/catalog-review-v2/cto-pair.json");
pub(crate) const SKILL: &str = include_str!("../../../fixtures/catalog-review-v2/plain-skill.json");
pub(crate) const IN_USE: &str = include_str!("../../../fixtures/catalog-review-v2/in-use.json");
const SECTIONS: &str = include_str!("../../../fixtures/catalog-review-v2/sections.json");
pub(crate) const REFUSALS: &str = include_str!("../../../fixtures/catalog-review-v2/refusals.json");
const TITLES: &str = include_str!("../../../fixtures/catalog-review-v2/subject-titles.json");
pub(crate) const INCOMPLETE: &str =
    include_str!("../../../fixtures/catalog-review-v2/incomplete.json");
const PICKS_NOTE: &str =
    include_str!("../../../fixtures/catalog-review-v2/plugin-update-picks-note.json");

pub(crate) mod lasting;
pub(crate) mod linear_update;
pub(crate) mod many;
pub(crate) mod permissions;

pub(super) fn titled(s: &mut App, case: &str) {
    open(s, None, TITLES, case, Then::Read);
}

/// The review of an install or an update, in each state that has a
/// reference picture and in each recorded kind of package, from the
/// service's recorded reviews.
pub(crate) const SCENES: &[crate::Scene] = &[
    ("update-tab-changes", |s| many::update_tab(s, false)),
    ("update-tab-details", |s| many::update_tab(s, true)),
    ("catalog-linear-list", linear_list),
    ("catalog-linear-search", |s| linear_scene(s, true)),
    ("catalog-package-opening", opening),
    ("catalog-package-unavailable", unsupported),
    ("catalog-package-no-answer", no_answer),
    ("catalog-review-mcp-addresses", addresses),
    ("catalog-review-connect", connect),
    ("catalog-review-connect-waits", |s| {
        connect(s);
        crate::panes::sign_ins::scenes::goes_on::another(s);
    }),
    ("catalog-package-review", |s| recorded(s, Look::Persona)),
    ("catalog-update-more-access", |s| more_access(s, false)),
    ("catalog-update-more-access-allowed", |s| {
        more_access(s, true)
    }),
    ("catalog-package-fetch", |s| recorded(s, Look::Fetch)),
    ("catalog-package-failed", |s| recorded(s, Look::FetchFailed)),
    ("catalog-package-skill", |s| recorded(s, Look::Skill)),
    ("catalog-package-update", |s| recorded(s, Look::Update)),
    ("catalog-package-update-details", |s| {
        recorded(s, Look::Update);
        let Some(Dialog::CatalogReview(opened)) = s.windows.scene_mut().dialog.as_mut() else {
            panic!("the sample opens an update review");
        };
        opened.details_tab = Some(opened.dialog.reviewed().unwrap().review().review_id.clone());
    }),
    ("catalog-package-update-clipped", |s| {
        recorded(s, Look::UpdateClipped)
    }),
    ("catalog-package-pending", |s| recorded(s, Look::Pending)),
    ("catalog-package-lost", |s| recorded(s, Look::Lost)),
    ("catalog-package-changed", |s| recorded(s, Look::Changed)),
    ("catalog-package-ready", |s| recorded(s, Look::Ready)),
    ("catalog-package-plugin-reviewed-zero", |s| {
        recorded(s, Look::PluginReviewedZero)
    }),
    ("catalog-package-plugin-from-server", |s| {
        recorded(s, Look::PluginFromServer)
    }),
    ("catalog-package-plugin-update-url", |s| {
        recorded(s, Look::PluginUpdateUrl)
    }),
    ("catalog-package-ability", |s| recorded(s, Look::Ability)),
    ("catalog-package-unchecked-too-old", |s| {
        recorded(s, Look::UncheckedTooOld)
    }),
    ("catalog-package-unchecked-no-modules", |s| {
        recorded(s, Look::UncheckedNoModules)
    }),
    ("catalog-package-plugin-picks-note", |s| {
        recorded(s, Look::PluginPicksNote)
    }),
    ("catalog-package-memory-pack", |s| {
        recorded(s, Look::MemoryPack)
    }),
    ("catalog-package-install-with-picks", |s| {
        recorded(s, Look::InstallWithPicks)
    }),
    ("catalog-package-update-with-picks", |s| {
        recorded(s, Look::UpdateWithPicks)
    }),
    ("catalog-update-setup-required", |s| {
        let case = "app-update-with-picks";
        open_reply(
            s,
            None,
            SECTIONS,
            case,
            compared_update(SECTIONS, case),
            Then::CannotAsk,
        );
        crate::dialog::setup::scenes::service_setup_required(s);
    }),
    ("catalog-plugin-server-connect", |s| {
        server_sign_in_connect(s)
    }),
    ("catalog-plugin-permissions-first-install", |s| {
        permissions::show(s, permissions::FIRST_INSTALL)
    }),
    ("catalog-plugin-permissions-widened", |s| {
        permissions::show(s, permissions::WIDENED)
    }),
    ("catalog-plugin-permissions-narrowed", |s| {
        permissions::show(s, permissions::NARROWED)
    }),
    ("catalog-plugin-permissions-dropped", |s| {
        permissions::show(s, permissions::DROPPED)
    }),
    ("catalog-plugin-permissions-connector-dropped", |s| {
        permissions::show(s, permissions::CONNECTOR_DROPPED)
    }),
    ("catalog-plugin-permissions-action-removed", |s| {
        permissions::show(s, permissions::ACTION_REMOVED)
    }),
    ("catalog-plugin-permissions-slack", |s| {
        permissions::show(s, permissions::SLACK)
    }),
    ("catalog-plugin-sign-in-changed", |s| {
        permissions::show(s, permissions::SIGN_IN_CHANGED)
    }),
    ("catalog-plugin-sign-in-added", |s| {
        permissions::show(s, permissions::SIGN_IN_ADDED)
    }),
    ("catalog-plugin-connector-added", |s| {
        permissions::show(s, permissions::CONNECTOR_ADDED)
    }),
    ("catalog-plugin-action-rows", |s| {
        permissions::show(s, permissions::ACTION_ROWS)
    }),
    ("catalog-plugin-actions-open-approvals", |s| {
        permissions::action_approvals(s, "allow")
    }),
    ("catalog-plugin-actions-ask-first", |s| {
        permissions::action_approvals(s, "ask_first")
    }),
    ("catalog-plugin-action-rows-keeps-access", |s| {
        permissions::show(s, permissions::ACTION_ROWS_KEPT)
    }),
    ("catalog-plugin-permissions-long", permissions::lengthened),
    ("catalog-plugin-rescope-two", |s| {
        permissions::rescope(s, Accounts::Two)
    }),
    ("catalog-plugin-rescope-picked", |s| {
        permissions::rescope(s, Accounts::Picked)
    }),
    ("catalog-plugin-rescope-one", |s| {
        permissions::rescope(s, Accounts::One)
    }),
    ("catalog-plugin-rescope-changed", |s| {
        permissions::rescope(s, Accounts::Changed)
    }),
    ("catalog-plugin-rescope-long", |s| {
        permissions::rescope(s, Accounts::Long)
    }),
    ("catalog-plugin-rescope-added", |s| {
        permissions::rescope(s, Accounts::Added)
    }),
    ("catalog-plugin-rescope-other-account", |s| {
        permissions::rescope(s, Accounts::Other)
    }),
    ("catalog-review-lasting", lasting::show),
    ("catalog-review-setup-before", |s| lasting::setup(s, None)),
    ("catalog-review-setup", |s| {
        lasting::setup(
            s,
            Some(alfonso_core::approval_registration::LocalState::Off),
        );
    }),
    ("catalog-review-setup-running", |s| {
        lasting::setup(
            s,
            Some(alfonso_core::approval_registration::LocalState::SettingUp),
        );
    }),
    ("catalog-installed-permission-one", |s| {
        permissions::after_install(s, Installed::One)
    }),
    ("catalog-installed-permission-two", |s| {
        permissions::after_install(s, Installed::Two)
    }),
    ("catalog-installed-permission-signing", |s| {
        permissions::after_install(s, Installed::Signing)
    }),
    ("catalog-installed-permission-added", |s| {
        permissions::after_install(s, Installed::Added)
    }),
    ("catalog-installed-permission-signed-in", |s| {
        permissions::after_install(s, Installed::SignedIn)
    }),
    ("catalog-installed-permission-still-missing", |s| {
        permissions::after_install(s, Installed::StillMissing(permissions::GMAIL[1].0))
    }),
    ("catalog-installed-permission-refused", |s| {
        permissions::after_install(s, Installed::Refused(permissions::GMAIL[1].0))
    }),
    ("catalog-installed-permission-other-account", |s| {
        permissions::after_install(s, Installed::Other)
    }),
    ("catalog-installed-permission-long", |s| {
        permissions::after_install(s, Installed::Long)
    }),
    ("catalog-plugin-update-linear", linear_update::show),
    ("catalog-persona-update-many", many::persona),
    ("catalog-plugin-update-many", many::plugin),
    ("catalog-plugins-one-list", many::shared_list),
    (
        "catalog-plugin-update-linear-long",
        linear_update::lengthened,
    ),
];

/// Each state of the review's reference pictures, by the name its reference
/// pictures carry (`<state>-<width>.png` and `<state>-dialog-<width>.png`),
/// with the scene that draws that state. "unavailable" is the reference
/// picture of a review whose request got no answer, which offers Try again.
#[cfg(test)]
pub(crate) const STATES: [(&str, &str); 11] = [
    ("opening", "catalog-package-opening"),
    ("unavailable", "catalog-package-no-answer"),
    ("review", "catalog-package-review"),
    ("fetch", "catalog-package-fetch"),
    ("failed", "catalog-package-failed"),
    ("changed", "catalog-package-changed"),
    ("skill", "catalog-package-skill"),
    ("update", "catalog-package-update"),
    ("pending", "catalog-package-pending"),
    ("lost", "catalog-package-lost"),
    ("ready", "catalog-package-ready"),
];

/// The reference window sizes, in points.
#[cfg(test)]
pub(crate) const SIZES: [(f32, f32); 3] = [(980., 640.), (1280., 800.), (1728., 1080.)];

/// The row `case` of the recording `file`.
fn row(file: &str, case: &str) -> Value {
    let rows: Vec<Value> = serde_json::from_str(file).expect("a recording");
    rows.into_iter()
        .find(|row| row["case"] == case)
        .unwrap_or_else(|| panic!("no recorded case {case}"))
}

/// The reply bytes of the row `case` of `file`.
fn reply(file: &str, case: &str) -> Vec<u8> {
    row(file, case)["reply_bytes"]
        .as_str()
        .expect("reply bytes")
        .as_bytes()
        .to_vec()
}

/// The change the row `case` of `file` asked to review: its operation,
/// package and version.
fn change(file: &str, case: &str) -> (Operation, String, String) {
    let request: Value =
        serde_json::from_str(row(file, case)["request_bytes"].as_str().unwrap()).unwrap();
    let change = &request["params"]["change"];
    let (operation, target) = match (change.get("add"), change.get("update")) {
        (Some(add), _) => (Operation::Add, add),
        (_, Some(update)) => (Operation::Update, update),
        _ => panic!("no change in {case}"),
    };
    (
        operation,
        target["name"].as_str().unwrap().to_owned(),
        target["version"].as_str().unwrap().to_owned(),
    )
}

/// What's installed in a picture: nothing for an install, and for an
/// update the recorded list, with each package the review updates selected
/// at the version it moves from.
fn installed(operation: Operation, package: &str, from: Option<&str>) -> Vec<u8> {
    let mut list: Value = serde_json::from_slice(&reply(CTO, "installed-on-desktop")).unwrap();
    let rows = list["result"]["packages"].as_array_mut().unwrap();
    let mut shape = rows[0].clone();
    rows.clear();
    if let (Operation::Update, Some(from)) = (operation, from) {
        shape["name"] = json!(package);
        shape["version"] = json!(from);
        rows.push(shape);
    }
    serde_json::to_vec(&list).unwrap()
}

/// What a press is checked against in a picture.
fn now(s: &App) -> (Option<u64>, bool, u64) {
    review_facts(&s.data.cloud_catalog)
}

/// A step after the review answered.
#[derive(Clone, Copy)]
enum Then {
    /// The review as it reads.
    Read,
    /// The first script the review declares, opened and still being read.
    Reading,
    /// The first script the review declares, opened, its read answered by
    /// nothing: the read can be tried again.
    Unread,
    /// The approval went out and hasn't answered.
    Applying,
    /// The approval's answer was lost.
    Lost,
    /// The approval was refused with the recorded refusal `case` of the
    /// refusals' recording.
    Refused(&'static str),
    CannotAsk,
    /// The approval saved the choice.
    Saved,
}

/// Opens the review of the recorded case `case` of `file` over the window
/// `window`, takes it through `then`, and draws what's installed as the
/// recording says. Nothing is sent.
fn open(s: &mut App, window: Option<&str>, file: &str, case: &str, then: Then) {
    open_reply(s, window, file, case, reply(file, case), then);
}

/// A positive comparison for the sample windows that exercise approval.
/// The original recordings predate the comparison and must stay read-only.
pub(crate) fn compared_update(file: &str, case: &str) -> Vec<u8> {
    let mut body: Value = serde_json::from_slice(&reply(file, case)).unwrap();
    let update = &mut body["result"]["sections"][0]["facts"][0]["flow"]["update"];
    assert_eq!(update, &json!({"from_version":1,"rows":[],"changes":null}));
    update["access"] = json!({"wider":false,"growth":[],"clears_values":false});
    serde_json::to_vec(&body).unwrap()
}

/// A fleet longer than the dialog. Start with the sample creatures and
/// fill the rest with names the window has no creature for.
pub(super) fn linear_list(s: &mut App) {
    linear_scene(s, false);
}

/// The recorded review of installing Linear, with what its list of Fonsos
/// would offer to sign for the package that is reviewed. Without `certified`
/// the package is another publisher's. The list has `more` options, which give
/// no permission. Returns the review as it was served.
#[cfg(test)]
pub(super) fn linear_signed(
    s: &mut App,
    certified: bool,
    more: usize,
    offer: impl FnOnce(&str) -> Value,
) -> Value {
    let file = include_str!("../../../fixtures/catalog-review-v2/plugin-picks.json");
    let case = "published-linear-with-picks-prepare";
    let mut body: Value = serde_json::from_slice(&reply(file, case)).unwrap();
    let review = &mut body["result"];
    let package = review["packages"][0]["name"].as_str().unwrap().to_owned();
    let list = &mut review["picks"]["sections"][0];
    list["grant"] = offer(&package);
    let options = list["options"].as_array_mut().unwrap();
    options.extend(
        (0..more).map(|n| json!({"id": format!("more-{n}"), "label": format!("More {n}")})),
    );
    list["max"] = json!(options.len());
    if !certified {
        let publisher = review["packages"][0]["publisher"].as_object_mut().unwrap();
        publisher.remove("first_party");
    }
    let review = review.clone();
    let bytes = serde_json::to_vec(&body).unwrap();
    open_reply(s, None, file, case, bytes, Then::Read);
    review
}

fn linear_scene(s: &mut App, filtered: bool) {
    let file = include_str!("../../../fixtures/catalog-review-v2/plugin-picks.json");
    let case = "published-linear-with-picks-prepare";
    let mut body: Value = serde_json::from_slice(&reply(file, case)).unwrap();
    let mut choices = Vec::new();
    let mut agents = s.model.agents.iter().collect::<Vec<_>>();
    agents.sort_by_key(|a| a.name.to_lowercase());
    for a in agents.into_iter().take(45) {
        if !choices.iter().any(|v: &Value| v["label"] == a.name) {
            choices.push(json!({"id":a.id,"label":a.name}));
        }
    }
    for i in choices.len()..45 {
        choices
            .push(json!({"id":format!("agent_{:016}",i+1000),"label":format!("Sample {:02}",i+1)}));
    }
    let section = &mut body["result"]["picks"]["sections"][0];
    section["options"] = json!(choices);
    section["max"] = json!(45);
    section["label"] = json!("Which Fonsos may use Linear?");
    body["result"]["subject"]["summary"] = json!("Track issues and projects in Linear.");
    body["result"]["packages"][0]["summary"] = json!("Track issues and projects in Linear.");
    open_reply(
        s,
        None,
        file,
        case,
        serde_json::to_vec(&body).unwrap(),
        Then::Read,
    );
    if filtered && let Some(Dialog::CatalogReview(opened)) = s.windows.scene_mut().dialog.as_mut() {
        opened
            .queries
            .insert("alfonsos".into(), rune::TextEdit::new("ck"));
    }
}

/// As [`reading`], with the recorded reply changed by `edit` first: how a
/// test shows a review that lost a fact, or carries one no recording has.
#[cfg(test)]
pub(crate) fn reading_edited(s: &mut App, file: &str, case: &str, edit: impl FnOnce(&mut Value)) {
    let mut review: Value = serde_json::from_slice(&reply(file, case)).expect("a recorded review");
    edit(&mut review);
    let review = serde_json::to_vec(&review).expect("a review");
    open_reply(s, None, file, case, review, Then::Read);
}

/// The update of a persona whose flow may do more in its new version, with the
/// tick that allows it given or not.
pub(crate) fn more_access(s: &mut App, allowed: bool) {
    let review = include_bytes!("../../../fixtures/persona-update-more-access-1225/review.json");
    let change = (
        Operation::Update,
        "@cortexkit/persona-swe-head".to_owned(),
        "1.2.5".to_owned(),
    );
    open_change(s, None, change, review.to_vec(), Then::Read);
    if allowed && let Some(Dialog::CatalogReview(opened)) = s.windows.scene_mut().dialog.as_mut() {
        opened
            .dialog
            .toggle_access(MORE_ACCESS_FLOW, &rules::Attempts::default(), &mut || {
                "scene".into()
            });
    }
}

#[cfg(test)]
pub(crate) fn access_notes(s: &mut App) {
    let mut review: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/persona-update-more-access-1225/review.json"
    ))
    .unwrap();
    let mut names = std::collections::BTreeMap::new();
    let mut sample = s.model.agents.iter();
    for row in review["result"]["update"]["used_by"]
        .as_array_mut()
        .unwrap()
    {
        let id = row["user"]["id"].as_str().unwrap().to_owned();
        let name = names
            .entry(id)
            .or_insert_with(|| sample.next().map(|a| a.id.clone()));
        if let Some(name) = name {
            row["user"]["id"] = json!(name);
        }
    }
    for package in review["result"]["packages"].as_array_mut().unwrap() {
        let text = match package["name"].as_str().unwrap() {
            "@cortexkit/persona-swe-head" => {
                "Software Head can now ask for a second opinion on a design."
            }
            MORE_ACCESS_FLOW => {
                "When a repository is missing, the automation explains how to add it."
            }
            _ => continue,
        };
        package["changelog"] = json!({"source":"publisher","entries":[{"version":package["version"],"changes":[text]}],"earlier_missing":false});
    }
    open_change(
        s,
        None,
        (
            Operation::Update,
            "@cortexkit/persona-swe-head".into(),
            "1.2.5".into(),
        ),
        serde_json::to_vec(&review).unwrap(),
        Then::Read,
    );
}

/// The flow of [`more_access`] that gets more access.
pub(crate) const MORE_ACCESS_FLOW: &str = "@cortexkit/flow-github-repo-events";

/// As [`open`], with `review` as the answer to the recorded request.
fn open_reply(
    s: &mut App,
    window: Option<&str>,
    file: &str,
    case: &str,
    review: Vec<u8>,
    then: Then,
) {
    open_change(s, window, change(file, case), review, then);
}

/// Opens over the window `window` the review of `change` (its operation,
/// package and version), answered by `review`, and takes it through
/// `then`, with what's installed as the review's own rows say. Nothing is
/// sent.
fn open_change(
    s: &mut App,
    window: Option<&str>,
    change: (Operation, String, String),
    review: Vec<u8>,
    then: Then,
) {
    open_change_on(s, window, HERE, change, review, then);
}

fn open_change_on(
    s: &mut App,
    window: Option<&str>,
    route: &str,
    (operation, package, version): (Operation, String, String),
    review: Vec<u8>,
    then: Then,
) {
    let from = serde_json::from_slice::<Value>(&review)
        .ok()
        .and_then(|reply| {
            reply["result"]["packages"]
                .as_array()?
                .iter()
                .find(|row| row["name"] == json!(package))
                .and_then(|row| row["from_version"].as_str().map(str::to_owned))
        });
    local_scene(s, installed(operation, &package, from.as_deref()));
    super::scenes::story(s, alfonso_core::panes::catalog::Chip::All, None);
    // The scene's list stands in for this computer's: read before the
    // review, as a live window has it before anyone opens one.
    crate::source::catalog_reads::scene_settle(s);
    let id = Shown::quiet(&mut s.data.cloud_catalog)
        .reviews
        .next_opening();
    let opening = Opening {
        route: route.into(),
        operation,
        package,
        version,
        id,
    };
    let mut attempts =
        std::mem::take(&mut Shown::quiet(&mut s.data.cloud_catalog).reviews.attempts);
    let (mut dialog, asked) = rules::Opened::open(opening, Noun::Package, &attempts);
    let mut keys = || "scene-key".to_owned();
    let answered = Answered {
        route: route.into(),
        opening: id,
    };
    if let Some(asked) = asked {
        dialog.prepared(
            &answered,
            asked.ticket,
            wire::review_reply(Op::CatalogReviewPrepare, Ok(review)),
            &attempts,
            &mut keys,
        );
    }
    if let Then::Reading | Then::Unread = then {
        let first = dialog
            .reviewed()
            .and_then(|shown| shown.review().sources.first())
            .map(|source| source.source_ref.clone());
        let asked = first.and_then(|source| dialog.open_script(&source));
        if let (Then::Unread, Some(asked)) = (then, asked) {
            let lost = CallError::OutcomeUnknown("The answer was lost on its way.".into());
            dialog.script_answered(
                &answered,
                asked.ticket,
                wire::source_reply(Err(lost)),
                &mut keys,
            );
        }
    }
    if !matches!(then, Then::Read | Then::Reading | Then::Unread) {
        if matches!(then, Then::CannotAsk) {
            assert!(dialog.toggle_pick("calendar", "cal-personal", &attempts, &mut keys));
            assert!(dialog.toggle_pick("digest", "room-updates", &attempts, &mut keys));
        }
        let (connection, current, revision) = now(s);
        let installed = s.data.cloud_catalog.installed.clone();
        let now = Now {
            origin: None,
            connection,
            inventory: Inventory {
                answer: installed.as_ref(),
                current,
                revision,
            },
        };
        let drawn = dialog.drawn(&attempts, &now);
        // A picture's press is dispatched here and goes nowhere.
        if let Ok(sent) = dialog.dispatch(&drawn, &now, &mut attempts, |_| true) {
            let answer = match then {
                Then::Lost => Some(Reply::NoAnswer(CallError::OutcomeUnknown(
                    "The answer was lost on its way.".into(),
                ))),
                Then::Refused(refusal) => Some(wire::apply_reply(Err(module_error(refusal)))),
                Then::CannotAsk => Some(wire::apply_reply(Err(CallError::Module(
                    serde_json::from_value(json!({"code": "operator_presence_unavailable", "message": "No prompt available"})).unwrap(),
                )))),
                Then::Saved => Some(wire::apply_reply(Ok(reply(CTO, "apply")))),
                Then::Applying | Then::Read | Then::Reading | Then::Unread => None,
            };
            if let Some(answer) = answer {
                attempts.apply_answered(&sent.key, answer);
            }
            if matches!(then, Then::CannotAsk) {
                let _ = dialog.poll(&attempts, &now, &mut keys);
            }
            if matches!(then, Then::Saved) {
                // What this computer has ready once the choice is saved, as
                // the recorded list after the approval says.
                let rows = wire::readiness(&reply(CTO, "installed-on-desktop"));
                Shown::quiet(&mut s.data.cloud_catalog).readiness_here = Some(rows.map_err(|_| ()));
            }
        }
        if matches!(then, Then::CannotAsk) {
            assert!(dialog.can_resume_after_setup());
        }
    }
    Shown::quiet(&mut s.data.cloud_catalog).reviews.attempts = attempts;
    show(s, window, dialog);
}

/// Puts `dialog` over the window `window`, or over the scene's own window.
fn show(s: &mut App, window: Option<&str>, dialog: rules::Opened) {
    let opened = Some(Dialog::CatalogReview(Box::new(Opened::scene(dialog))));
    match window {
        Some(_) => *s.windows.get_mut(window).dialog = opened,
        None => *s.windows.scene_mut().dialog = opened,
    }
}

/// The recorded refusal `case`'s error, as the call returns it.
fn module_error(case: &str) -> CallError {
    let row = row(REFUSALS, case);
    let error = match row["reply_bytes"].as_str() {
        Some(bytes) => serde_json::from_str(bytes),
        None => serde_json::from_value(row["error"].clone()),
    };
    CallError::Module(error.expect("a module error"))
}

/// The opening of a review, while this computer checks it.
pub(crate) fn opening(s: &mut App) {
    let (operation, package, version) = change(CTO, "prepare-cto");
    local_scene(s, installed(operation, &package, None));
    super::scenes::story(s, alfonso_core::panes::catalog::Chip::All, None);
    let id = Shown::quiet(&mut s.data.cloud_catalog)
        .reviews
        .next_opening();
    let opening = Opening {
        route: HERE.into(),
        operation,
        package,
        version,
        id,
    };
    let (dialog, _) = rules::Opened::open(
        opening,
        Noun::Persona,
        &s.data.cloud_catalog.reviews.attempts,
    );
    *s.windows.scene_mut().dialog = Some(Dialog::CatalogReview(Box::new(Opened::scene(dialog))));
}

/// A computer whose Fonsos and Projects doesn't serve reviews yet.
pub(crate) fn unsupported(s: &mut App) {
    let unknown = CallError::Module(
        serde_json::from_value(json!({
            "code": "unknown_method",
            "message": "catalog.review_prepare",
        }))
        .unwrap(),
    );
    unanswered(s, SKILL, "phone-prepare-skill", Noun::Skill, unknown);
}

/// The persona's review asked for, with no answer from this computer: the
/// connection closed before one came.
pub(crate) fn no_answer(s: &mut App) {
    let lost = CallError::OutcomeUnknown("The connection closed before the answer came.".into());
    unanswered(s, CTO, "prepare-cto", Noun::Persona, lost);
}

/// The review of the change the recorded case `case` of `file` asked for,
/// as a `noun`, its request answered by `error`.
fn unanswered(s: &mut App, file: &str, case: &str, noun: Noun, error: CallError) {
    let (operation, package, version) = change(file, case);
    local_scene(s, installed(operation, &package, None));
    super::scenes::story(s, alfonso_core::panes::catalog::Chip::All, None);
    let id = Shown::quiet(&mut s.data.cloud_catalog)
        .reviews
        .next_opening();
    let opening = Opening {
        route: HERE.into(),
        operation,
        package,
        version,
        id,
    };
    let attempts = std::mem::take(&mut Shown::quiet(&mut s.data.cloud_catalog).reviews.attempts);
    let (mut dialog, asked) = rules::Opened::open(opening, noun, &attempts);
    if let Some(asked) = asked {
        dialog.prepared(
            &Answered {
                route: HERE.into(),
                opening: id,
            },
            asked.ticket,
            wire::review_reply(Op::CatalogReviewPrepare, Err(error)),
            &attempts,
            &mut || "scene-key".to_owned(),
        );
    }
    Shown::quiet(&mut s.data.cloud_catalog).reviews.attempts = attempts;
    *s.windows.scene_mut().dialog = Some(Dialog::CatalogReview(Box::new(Opened::scene(dialog))));
}

/// The recorded review of the skill `@example/hello-skill`, renamed to
/// `package` and moved to the review handle `scene`, whose sign-ins are
/// each address of `addresses` on one MCP server and Notion, all under one
/// handle: the shape a flow with one service reference records.
fn addressed(package: &str, scene: &str, addresses: &[&str]) -> Vec<u8> {
    let mut needs: Vec<(&str, Option<&str>)> = addresses
        .iter()
        .map(|address| ("mcp", Some(*address)))
        .collect();
    needs.push(("notion", None));
    needing(package, scene, &needs)
}

/// The recorded review of the skill `@example/hello-skill`, renamed to
/// `package` and moved to the review handle `scene`, whose sign-ins are
/// `needs`, each a provider and the address it signs in to, all under one
/// handle.
fn needing(package: &str, scene: &str, needs: &[(&str, Option<&str>)]) -> Vec<u8> {
    let bytes = reply(SKILL, "phone-prepare-skill");
    let text = String::from_utf8(bytes)
        .unwrap()
        .replace("@example/hello-skill", package)
        .replace("<review-1>", &format!("<review-{scene}>"));
    let mut review: Value = serde_json::from_str(&text).unwrap();
    let needs: Vec<Value> = needs
        .iter()
        .map(|(provider, resource)| {
            let mut need = json!({
                "connect_ref": ADDRESS_REF,
                "consumer": "prefrontal",
                "package": package,
                "provider": provider,
                "version": "1.0.0",
            });
            // A sign-in to no one address names none.
            if let Some(resource) = resource {
                need["resource"] = json!(resource);
            }
            need
        })
        .collect();
    review["result"]["needs"] = json!(needs);
    serde_json::to_vec(&review).unwrap()
}

/// The handle the addressed reviews keep their sign-ins under.
const ADDRESS_REF: &str = "11111111111111111111111111111111";

/// The recorded review of the Linear plugin needing its generic MCP
/// server, with that server's row showing a `discovery_unusable` refusal
/// and the panel's words. Set up in core with no route or effect runner,
/// and the window's gate look-only: nothing is sent.
pub(crate) fn server_sign_in_connect(s: &mut App) {
    if !s.sample() {
        return;
    }
    let file = crate::panes::sign_ins::connect_samples::SERVER_PLUGIN_REVIEW;
    open(s, None, file, "agent-plugin-server-prepare", Then::Read);
    crate::panes::sign_ins::connect_samples::server_sign_in_refused(s);
    s.windows.scene_mut().gate.look_only();
}

/// Opens over the window `window` the review of `package` naming each
/// address of `addresses` on one MCP server, and Notion, as sign-ins; its
/// handle is `scene`. Nothing is sent.
pub(crate) fn open_addressed(
    s: &mut App,
    window: Option<&str>,
    package: &str,
    scene: &str,
    addresses: &[&str],
) {
    let id = Shown::quiet(&mut s.data.cloud_catalog)
        .reviews
        .next_opening();
    let opening = Opening {
        route: HERE.into(),
        operation: Operation::Add,
        package: package.to_owned(),
        version: "1.0.0".into(),
        id,
    };
    let attempts = std::mem::take(&mut Shown::quiet(&mut s.data.cloud_catalog).reviews.attempts);
    let (mut dialog, asked) = rules::Opened::open(opening, Noun::Skill, &attempts);
    if let Some(asked) = asked {
        dialog.prepared(
            &Answered {
                route: HERE.into(),
                opening: id,
            },
            asked.ticket,
            wire::review_reply(
                Op::CatalogReviewPrepare,
                Ok(addressed(package, scene, addresses)),
            ),
            &attempts,
            &mut || format!("scene-key-{scene}"),
        );
    }
    Shown::quiet(&mut s.data.cloud_catalog).reviews.attempts = attempts;
    show(s, window, dialog);
}

/// A review whose package needs Google and Notion, with Google to sign in
/// to and Notion signed in.
pub(crate) fn connect(s: &mut App) {
    local_scene(s, installed(Operation::Add, "", None));
    super::scenes::story(s, alfonso_core::panes::catalog::Chip::All, None);
    // The list stands in for this computer's: read before the review, as a
    // live window has it before anyone opens one.
    crate::source::catalog_reads::scene_settle(s);
    let package = "@example/flow-with-services";
    let id = Shown::quiet(&mut s.data.cloud_catalog)
        .reviews
        .next_opening();
    let opening = Opening {
        route: HERE.into(),
        operation: Operation::Add,
        package: package.to_owned(),
        version: "1.0.0".into(),
        id,
    };
    let attempts = std::mem::take(&mut Shown::quiet(&mut s.data.cloud_catalog).reviews.attempts);
    let (mut dialog, asked) = rules::Opened::open(opening, Noun::Skill, &attempts);
    if let Some(asked) = asked {
        let review = needing(package, "connect", &[("google", None), ("notion", None)]);
        dialog.prepared(
            &Answered {
                route: HERE.into(),
                opening: id,
            },
            asked.ticket,
            wire::review_reply(Op::CatalogReviewPrepare, Ok(review)),
            &attempts,
            &mut || "scene-key".to_owned(),
        );
    }
    Shown::quiet(&mut s.data.cloud_catalog).reviews.attempts = attempts;
    show(s, None, dialog);
    crate::panes::sign_ins::connect_samples::review_rows(s);
}

/// The two-address review over the scene's window, with team A and Notion
/// connected and team B to sign in.
pub(crate) fn addresses(s: &mut App) {
    local_scene(s, installed(Operation::Add, "", None));
    super::scenes::story(s, alfonso_core::panes::catalog::Chip::All, None);
    // The list stands in for this computer's: read before the review, as a
    // live window has it before anyone opens one.
    crate::source::catalog_reads::scene_settle(s);
    open_addressed(
        s,
        None,
        "@example/flow-with-service",
        "scene",
        &[
            "https://Mcp.example.com/team-a",
            "https://Mcp.example.com/team-b",
        ],
    );
    let needs = match &*s.windows.scene_mut().dialog {
        Some(Dialog::CatalogReview(opened)) => opened
            .dialog
            .reviewed()
            .map(|shown| alfonso_core::connect::review_needs(&shown.assessment().connections))
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    crate::panes::sign_ins::connect_samples::server_rows(s, &needs);
}

/// A recorded review in one of its reference states.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Look {
    /// The CTO persona and its two flows.
    Persona,
    /// The persona's review with its first flow's script being read.
    Fetch,
    /// The persona's review with its first flow's script read unanswered.
    FetchFailed,
    /// A skill from another publisher, alone.
    Skill,
    /// An update of a flow two Alfonsos use.
    Update,
    /// The same update, used by more Alfonsos than its list shows.
    UpdateClipped,
    /// The skill's approval out, with no answer yet.
    Pending,
    /// The skill's approval, whose answer was lost.
    Lost,
    /// A flow's approval refused because the review changed.
    Changed,
    /// The persona's choice saved, with each computer's result.
    Ready,
    PluginReviewedZero,
    PluginFromServer,
    PluginUpdateUrl,
    Ability,
    MemoryPack,
    InstallWithPicks,
    UpdateWithPicks,
    /// A persona whose flow Automations here is too old to check.
    UncheckedTooOld,
    /// The CTO persona, when the daemon's list of modules couldn't be read.
    UncheckedNoModules,
    /// A plugin update whose list of Fonsos has a note under its question.
    PluginPicksNote,
}

/// The review `look` shows over the scene's window.
pub(crate) fn recorded(s: &mut App, look: Look) {
    let (file, case, then) = match look {
        Look::Persona => (CTO, "prepare-cto", Then::Read),
        Look::Fetch => (CTO, "prepare-cto", Then::Reading),
        Look::FetchFailed => (CTO, "prepare-cto", Then::Unread),
        Look::Skill => (SKILL, "phone-prepare-skill", Then::Read),
        Look::Update => (IN_USE, "app-prepare-two-users", Then::Read),
        Look::UpdateClipped => (IN_USE, "app-prepare-clipped-users", Then::Read),
        Look::Pending => (SKILL, "phone-prepare-skill", Then::Applying),
        Look::Lost => (SKILL, "phone-prepare-skill", Then::Lost),
        Look::Changed => (REFUSALS, "prepare-flow", Then::Refused("apply-changed")),
        Look::Ready => (CTO, "prepare-cto", Then::Saved),
        Look::PluginReviewedZero => (SECTIONS, "app-plugin-reviewed-zero", Then::Read),
        Look::PluginFromServer => (SECTIONS, "app-plugin-from-server", Then::Read),
        Look::PluginUpdateUrl => (SECTIONS, "app-plugin-update-url", Then::Read),
        Look::Ability => (SECTIONS, "app-ability", Then::Read),
        Look::MemoryPack => (SECTIONS, "app-memory-pack", Then::Read),
        Look::InstallWithPicks => (SECTIONS, "app-install-with-picks", Then::Read),
        Look::UpdateWithPicks => (SECTIONS, "app-update-with-picks", Then::Read),
        Look::UncheckedTooOld => (INCOMPLETE, "prepare-capability-missing", Then::Read),
        Look::UncheckedNoModules => (INCOMPLETE, "prepare-catalog-unavailable", Then::Read),
        Look::PluginPicksNote => (
            PICKS_NOTE,
            "phone-plugin-update-picks-note-prepare",
            Then::Read,
        ),
    };
    if matches!(
        look,
        Look::Update | Look::UpdateClipped | Look::UpdateWithPicks
    ) {
        open_reply(s, None, file, case, compared_update(file, case), then);
    } else {
        open(s, None, file, case, then);
    }
}

/// The recorded review `case` of the recording `file` over the scene's
/// window, as it reads, with what's installed as for [`recorded`]. Nothing
/// is sent.
#[cfg(test)]
pub(crate) fn reading(s: &mut App, file: &str, case: &str) {
    open(s, None, file, case, Then::Read);
}

/// Approving a release on this computer, in five states with reference
/// pictures: `computers` (the saved Install of the persona, whose flow this
/// computer must still approve), `review` , `standalone` , `changed` and
/// `saved` . Each is a Catalog window drawn with no screen, on a stand-in
/// for this computer's Fonsos and Projects that answers the recorded
/// replies and counts every request. Nothing reaches a service, and no
/// approval is pressed: a saved result is built the way the pictures above
/// build theirs.
///
/// The facts an approval rests on come from the window tests' stand-ins,
/// never from a production path: a simulated connection epoch, a verified
/// running Fonsos and Projects whose pin that epoch holds, a watch of
/// what's installed that has delivered its first cursor and run unbroken
/// since, and a complete directory whose `thisComputer` is Studio. The
/// window reads them with the app's own readers and checks them with the
/// app's own conditions, so without any one of them nothing opens.
#[cfg(test)]
pub(super) mod approve_here {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use alfonso_core::gate::Gate;
    use alfonso_core::panes::catalog::review::{
        self as rules, Answered, Inventory, Noun, Now, Opening,
    };
    use alfonso_core::wire::Op;
    use alfonso_core::wire::conn::PairedLink;
    use alfonso_core::wire::projects::review::{self as wire, PackageRef};
    use rune::Runtime;
    use serde_json::{Value, json};
    use subc_client_rs::CallError;

    use super::super::review::{self, Opened};
    use super::super::tests::{
        FLOW, Here, Host, PERSONA, SECOND, STUDIO, approve_button, approve_record, press, public,
        side_names, transition,
    };
    use super::{CTO, HERE};
    use crate::dialog::Dialog;
    use crate::screen_tests::{click, rect_of, settle, top_of, window_of};
    use crate::shown::Shown;
    use crate::source::catalog_reads::{
        approval_ready_for_test, publish_approval_pin_for_test, review_facts,
        suspend_approval_pin_for_test,
    };
    use crate::state::{App, FIRST};
    use crate::views::Component;
    use alfonso_core::panes::catalog::Pick;

    /// The skill the recorded standalone review approves.
    pub(in crate::panes::catalog) const SKILL: &str = "@example/hello-skill";
    /// The second flow the recorded Install of the persona brings.
    const REMINDER: &str = "@example/flow-remind-at";
    /// The supervised spawn of Fonsos and Projects the window tests' pin names;
    /// republishing it is the same service, not a replacement.
    const SPAWN: u64 = 7;

    /// The recorded installed lists of `fixtures/catalog-installed-v1/
    /// approval-here.json`, by what each still asks this computer to
    /// approve.
    const FLOW_ONLY: &str = "parent-approved-but-dependency-needs-approval";
    const NEITHER: &str = "release-and-dependency-approved";
    const LATER: &str = "later-version-needs-approval-again";

    /// Each reference picture's state, by the name its picture carries
    /// (`<state>-<width>.png`), with the window that draws it.
    pub(in crate::panes::catalog) const STATES: [(&str, Approval); 5] = [
        ("computers", Approval::Computers),
        ("review", Approval::Review),
        ("standalone", Approval::Standalone),
        ("changed", Approval::Changed),
        ("saved", Approval::Saved),
    ];

    /// One state with a reference picture.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(in crate::panes::catalog) enum Approval {
        /// The saved Install of the persona over three computers, this one
        /// still to approve the flow, with "Review and approve here".
        Computers,
        /// The persona's review: the flow it requires needs approval here,
        /// the persona itself does not. Approve for Studio can be pressed.
        Review,
        /// The review of a skill alone, marked on its own row.
        Standalone,
        /// The persona's review after the persona's selection moved on
        /// before Approve was pressed: out of date, Close alone.
        Changed,
        /// The flow's approval saved, with this computer's readiness read
        /// after it: the persona ready, the flow waiting for Automations.
        Saved,
    }

    /// One fact an approval here rests on.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(in crate::panes::catalog) enum Fact {
        /// The simulated connection epoch the other facts were read on is
        /// still the one the transport reports.
        Epoch,
        /// The complete directory whose `thisComputer` is Studio.
        Directory,
        /// The verified running Fonsos and Projects whose pin the epoch holds.
        Pin,
        /// The watch of what's installed, its first cursor delivered and
        /// unbroken since.
        Watch,
    }

    impl Fact {
        pub(in crate::panes::catalog) const ALL: [Self; 4] =
            [Self::Epoch, Self::Directory, Self::Pin, Self::Watch];
    }

    /// Which facts a window establishes.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(in crate::panes::catalog) struct Facts {
        epoch: bool,
        directory: bool,
        pin: bool,
        watch: bool,
    }

    impl Facts {
        /// Every fact: what the five states are drawn on.
        pub(in crate::panes::catalog) const ALL: Self = Self {
            epoch: true,
            directory: true,
            pin: true,
            watch: true,
        };

        /// Every fact but `fact`.
        pub(in crate::panes::catalog) fn without(self, fact: Fact) -> Self {
            let mut facts = self;
            match fact {
                Fact::Epoch => facts.epoch = false,
                Fact::Directory => facts.directory = false,
                Fact::Pin => facts.pin = false,
                Fact::Watch => facts.watch = false,
            }
            facts
        }
    }

    /// The exact release `name` at 1.0.0, the version every recorded row
    /// of these pictures has selected.
    pub(in crate::panes::catalog) fn release(name: &str) -> PackageRef {
        PackageRef {
            package: name.into(),
            version: "1.0.0".into(),
        }
    }

    /// The rows of an installed list.
    fn rows(list: &mut Value) -> &mut Vec<Value> {
        list["result"]["packages"]
            .as_array_mut()
            .expect("an installed list")
    }

    /// The row of `name` in the installed list `list`.
    fn row_of<'a>(list: &'a mut Value, name: &str) -> &'a mut Value {
        rows(list)
            .iter_mut()
            .find(|row| row["name"] == name)
            .unwrap_or_else(|| panic!("no recorded row of {name}"))
    }

    /// What this computer lists while the persona's review is drawn: the
    /// recorded list in which only the flow still needs approval here,
    /// with one field added. That recording gives the flow no
    /// `required_by`. The recorded review of the persona names the two
    /// personas that require the flow as its parents, so the flow's
    /// `required_by` is set to those two names. That link is what lets
    /// the unmarked persona offer the flow's approval. The marks stay as
    /// recorded: the flow marked, the persona not.
    pub(in crate::panes::catalog) fn linked() -> Value {
        let mut list = transition(FLOW_ONLY);
        row_of(&mut list, FLOW)["required_by"] = json!([PERSONA, SECOND]);
        list
    }

    /// What this computer lists while the skill's review is drawn: the
    /// recorded list in which neither the persona nor the flow needs
    /// approval, and one row more for the skill the recorded review
    /// approves. No recording lists that skill as installed, so its row is
    /// the recorded flow row with three fields changed: `name` to the
    /// skill's, `kind` to `skill`, and `approval_here` to `needed`.
    pub(in crate::panes::catalog) fn standalone_list() -> Value {
        let mut list = transition(NEITHER);
        let mut skill = row_of(&mut list, FLOW).clone();
        skill["name"] = json!(SKILL);
        skill["kind"] = json!("skill");
        skill["approval_here"] = json!("needed");
        rows(&mut list).push(skill);
        list
    }

    /// What this computer lists once the flow's approval is saved: the recorded
    /// list in which neither release needs approval any more, with the
    /// readiness once saved: the persona's `here` set to `active`, the flow's
    /// `here` to `waiting` and its `waiting_for` to Automations.
    pub(in crate::panes::catalog) fn approved_list() -> Value {
        let mut list = transition(NEITHER);
        row_of(&mut list, PERSONA)["here"] = json!("active");
        let flow = row_of(&mut list, FLOW);
        flow["here"] = json!("waiting");
        flow["waiting_for"] = json!(["automations"]);
        list
    }

    /// The paired computers of the `computers` state, by fingerprint, the box
    /// id of the daemon on each, and display name. The names are the reference
    /// picture's; the fingerprints and box ids are made up.
    const PAIRED: [(&str, &str, &str); 2] = [
        ("test-device-workshop", "box-workshop", "Workshop"),
        ("test-device-office", "box-office", "Office"),
    ];

    /// What the paired computer `fingerprint` lists after the persona was
    /// installed, for the `computers` state. Workshop has all three releases
    /// the Install brought ready; Office has the persona and the second flow
    /// ready and still has to approve the first flow.
    ///
    /// Each list starts from a recording: Workshop's from the one in which
    /// neither release needs approval, Office's from the one in which only the
    /// flow does. On both, `here` is set to `active` on every row but Office's
    /// marked flow. No recording lists the second flow, so its row is the
    /// unmarked recorded flow row with `name` changed to that flow's and `here`
    /// set to `active`.
    fn paired_list(fingerprint: &str) -> Value {
        let (case, ready_flow) = match fingerprint {
            "test-device-workshop" => (NEITHER, true),
            "test-device-office" => (FLOW_ONLY, false),
            other => panic!("{other} is never read"),
        };
        let mut reminder = row_of(&mut transition(NEITHER), FLOW).clone();
        reminder["name"] = json!(REMINDER);
        reminder["here"] = json!("active");
        let mut list = transition(case);
        row_of(&mut list, PERSONA)["here"] = json!("active");
        if ready_flow {
            row_of(&mut list, FLOW)["here"] = json!("active");
        }
        rows(&mut list).push(reminder);
        list
    }

    /// The persona's public listing, which the catalog's host returns after
    /// its recorded packages in the windows whose approval or Install is of
    /// the persona, so the persona has a row to pick. No recorded browse
    /// page lists the persona, so every field of this row is made up: the
    /// window tests' own public listing of the persona, at the version
    /// selected here. It is browse input only: the reviews and what's
    /// installed stay as recorded, and the approval's target comes from
    /// what's installed, never from this row.
    fn persona_listing() -> Vec<Value> {
        vec![public(PERSONA, "persona", "1.0.0")]
    }

    /// The recorded answer to the prepare asked for with `params`, when
    /// they are exactly what Alfonso Desktop sent in that recording, from
    /// the recordings of this computer's own prepares in
    /// `fixtures/catalog-review-v2/approve-here.json`. Any other request
    /// is refused, so a review drawn here proves the request shape too.
    fn prepared(params: &Value) -> Result<Vec<u8>, CallError> {
        let case = match params["change"]["approve_here"]["name"].as_str() {
            Some(PERSONA) => "phone-prepare",
            Some(FLOW) => "prepare-dependency-only",
            Some(SKILL) => "prepare-before-selection-change",
            _ => return Err(CallError::NotSent("no recorded review of that".into())),
        };
        let record = approve_record(case);
        let asked: Value = serde_json::from_str(record["request_bytes"].as_str().unwrap()).unwrap();
        if asked["params"] != *params {
            return Err(CallError::NotSent("not the recorded request".into()));
        }
        Ok(record["reply_bytes"].as_str().unwrap().as_bytes().to_vec())
    }

    /// Makes `here` this computer's Fonsos and Projects in the window: it
    /// answers its installed list as it holds it now and the recorded reviews,
    /// and keeps every request. An approval or a status read is never answered:
    /// no picture presses one.
    fn stand_in(s: &mut App, here: &Here) {
        let here = here.clone();
        Shown::quiet(&mut s.data.cloud_catalog).calls = Some(Arc::new(move |request| {
            here.sent
                .lock()
                .unwrap()
                .push((request.op(), request.params().clone()));
            match request.op() {
                Op::CatalogInstalled => {
                    Ok(serde_json::to_vec(&*here.installed.lock().unwrap()).unwrap())
                }
                Op::CatalogReviewPrepare => prepared(request.params()),
                Op::CatalogUsedBy => Ok(serde_json::to_vec(&json!({
                    "result": {"package": request.params()["package"], "users": []}
                }))
                .unwrap()),
                _ => Err(CallError::NotSent("not in this picture".into())),
            }
        }));
    }

    /// This computer's directory of computers: a complete reply made for
    /// these pictures, whose `thisComputer` is Studio's machine id and
    /// whose one computer is named Studio.
    fn directory() -> crate::source::projects::Calls {
        Arc::new(|_| {
            Ok(serde_json::to_vec(&json!({"result": {
                "generation": 1, "thisComputer": STUDIO, "projects": [],
                "workspaces": [{"workspaceId": "ws-studio",
                    "computers": [{"machine": STUDIO, "name": "Studio"}]}]
            }}))
            .unwrap())
        })
    }

    /// Pairs Workshop and Office with this computer, each connected over a
    /// link that sends nothing, their installed lists answered by
    /// [`paired_list`] through the app's own reader.
    fn pair(s: &mut App) {
        let devices: Vec<Value> = PAIRED
            .iter()
            .map(|(fingerprint, _, name)| {
                json!({
                    "fingerprint": fingerprint, "name": name,
                    "device_class": "computer", "tunnel": "established",
                })
            })
            .collect();
        let (inventory, errors) = alfonso_core::wire::computers::inventory(
            &serde_json::to_vec(&json!({"devices": devices})).unwrap(),
        )
        .unwrap();
        assert!(errors.is_empty());
        let links: Vec<(String, Arc<dyn PairedLink>)> = PAIRED
            .iter()
            .map(|(fingerprint, _, _)| {
                (
                    (*fingerprint).to_owned(),
                    crate::source::reach::scene_link(),
                )
            })
            .collect();
        let boxes: Vec<(&str, &str)> = PAIRED
            .iter()
            .map(|(fingerprint, box_id, _)| (*fingerprint, *box_id))
            .collect();
        // The account's pairings name each computer's link, so the app's
        // own sync of links to computers keeps them connected.
        s.data.links.stand_in(
            &boxes,
            links
                .iter()
                .map(|(fingerprint, link)| (fingerprint.clone(), Some(link.clone())))
                .collect::<Vec<_>>(),
        );
        s.data.computers.inventory = Some(inventory);
        Shown::apply(&mut s.data.computer_bindings, |held| {
            !held.resolve(links).is_empty()
        });
        Shown::quiet(&mut s.data.cloud_catalog).paired_calls = Some(Arc::new(|computer| {
            Ok(serde_json::to_vec(&paired_list(computer)).unwrap())
        }));
    }

    /// Catalog in a window of `size` , this computer's Fonsos and Projects
    /// holding `installed` , the catalog's host listing `listed` after its
    /// recorded packages, with the facts `facts` names established, and the
    /// stand-in that counts what the window asks. The window has been in front
    /// long enough for a press to count, so nothing but a missing fact keeps an
    /// approval from opening.
    pub(in crate::panes::catalog) fn here_window(
        size: (f32, f32),
        installed: Value,
        listed: Vec<Value>,
        facts: Facts,
    ) -> (Runtime<App>, Here) {
        let here = Here::new(installed);
        let mut rt = window_of(size);
        let (host, serving) = (Host::default(), here.clone());
        host.extra.lock().unwrap().extend(listed);
        rt.update(move |s, _| {
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
            host.install(s);
            stand_in(s, &serving);
            // The simulated connection: epoch 1 of an offline runtime that
            // reaches no daemon.
            s.data.sign_ins_transport_epoch = Some(1);
            *s.live = Some(crate::source::Live::for_avatar_benchmark(Arc::new(|| {})));
            if facts.directory {
                Shown::quiet(&mut s.data.project_computers).calls = Some(directory());
            }
            s.show_view_keyed(alfonso_core::panes::catalog::TITLE);
        });
        settle(&mut rt, 2);
        rt.update(move |s, _| match (facts.pin, facts.watch) {
            // A verified running Fonsos and Projects, pinned on epoch 1, and its
            // watch's first cursor.
            (true, true) => approval_ready_for_test(s),
            // The pin alone: the watch has delivered no cursor.
            (true, false) => publish_approval_pin_for_test(s, SPAWN),
            // The watch's cursor, with the pin paused since.
            (false, true) => {
                approval_ready_for_test(s);
                suspend_approval_pin_for_test(s);
            }
            (false, false) => {}
        });
        if !facts.epoch {
            // A reconnect the transport reports, with nothing published on
            // the new epoch: the pin and the watch were of the old one.
            rt.update(|s, _| s.data.sign_ins_transport_epoch = Some(2));
        }
        settle(&mut rt, 2);
        (rt, here)
    }

    /// Fonsos and Projects tells the window what it holds changed, on the same
    /// watch and the same pin, as its next notice does: the window reads the
    /// list again.
    fn notice(rt: &mut Runtime<App>) {
        rt.update(|s, _| approval_ready_for_test(s));
    }

    /// The Catalog's side pane, which a review opened from it gives the
    /// keyboard back to.
    fn side_pane(rt: &Runtime<App>) -> u64 {
        rt.state
            .view_of(FIRST)
            .root
            .panes()
            .into_iter()
            .find(|(_, kind)| *kind == Component::Package)
            .expect("Catalog's side pane")
            .0
    }

    /// The row of `name` at 1.0.0 to pick in the list: the persona's public
    /// row (see [`persona_listing`]), or a marked release's row of its own.
    pub(in crate::panes::catalog) fn pick_of(name: &str) -> Pick {
        if name == PERSONA {
            Pick::Package(name.into())
        } else {
            Pick::LocalOnly {
                name: name.into(),
                version: "1.0.0".into(),
            }
        }
    }

    /// Picks `name`'s row, so the side shows it with its approval, as a
    /// click on the row does. The row may stand out of sight below the
    /// list's others, so the pick is made as the arrows would make it.
    pub(in crate::panes::catalog) fn pick(rt: &mut Runtime<App>, name: &str) {
        let picked = pick_of(name);
        rt.update(move |s, _| s.windows.first_mut().panes.catalog.pick = Some(picked));
        until(rt, "the side showing the release", |rt| {
            side_names(rt, name)
        });
    }

    /// Picks `name`'s row and presses the side's "Review and approve here"
    /// once it can be pressed, opening the review of approving `name` at
    /// 1.0.0 here.
    pub(in crate::panes::catalog) fn open_here(rt: &mut Runtime<App>, name: &str) {
        pick(rt, name);
        until_enabled(rt);
        until(rt, "Review and approve here ready to press", |rt| {
            approve_button(rt, name).is_some_and(|(_, enabled)| enabled)
        });
        let (button, _) = approve_button(rt, name).expect("the side's button");
        rt.frame(1.);
        press(rt, &button);
    }

    /// Draws frames until `ready`, or fails naming `what` it waited for.
    pub(in crate::panes::catalog) fn until(
        rt: &mut Runtime<App>,
        what: &str,
        ready: impl Fn(&Runtime<App>) -> bool,
    ) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !ready(rt) {
            assert!(Instant::now() < deadline, "the window never drew {what}");
            rt.frame(0.01);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Whether an approval here can be opened from the window now.
    pub(in crate::panes::catalog) fn enabled(rt: &Runtime<App>) -> bool {
        super::super::approval_enabled(&rt.state, FIRST)
    }

    /// Waits until an approval here can be opened from the window, or
    /// fails naming each fact it rests on as the window holds it.
    fn until_enabled(rt: &mut Runtime<App>) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !enabled(rt) {
            if Instant::now() >= deadline {
                let s = &rt.state;
                let held = &s.data.cloud_catalog;
                panic!(
                    "no approval can be opened: offers current {}, pin {:?}, stamp {}, \
                     directory {}, origin {:?}, list current {}",
                    s.windows.first().panes.catalog.offers.current(),
                    held.approval_pin(),
                    held.approval_read_stamp().is_some(),
                    s.data.project_computers.current_directory().is_some(),
                    crate::source::project_computers::approval_origin(&s.data),
                    review_facts(held).1,
                );
            }
            rt.frame(0.01);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Approve, and whether it can be pressed, while it is drawn.
    pub(in crate::panes::catalog) fn approve(rt: &Runtime<App>) -> Option<bool> {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(review::INSTALL))
            .map(|e| !e.disabled)
    }

    /// The review open over the window, if one is.
    pub(in crate::panes::catalog) fn opened(rt: &Runtime<App>) -> Option<&Opened> {
        review::opened(&rt.state, rt.state.windows.id_of(FIRST))
    }

    /// How many requests of `op` the window asked of this computer.
    pub(in crate::panes::catalog) fn count(here: &Here, op: Op) -> usize {
        here.sent(op).len()
    }

    /// The window that draws `state` at `size`, with the stand-in that
    /// counts what it asked. Every state is drawn on all the facts.
    pub(in crate::panes::catalog) fn scene(
        state: Approval,
        size: (f32, f32),
    ) -> (Runtime<App>, Here) {
        match state {
            Approval::Computers => computers(size),
            Approval::Review => persona_review(size),
            Approval::Standalone => standalone(size),
            Approval::Changed => changed(size),
            Approval::Saved => saved(size),
        }
    }

    /// The persona's review, opened from the window on [`linked`], once
    /// Approve for Studio can be pressed.
    fn persona_review(size: (f32, f32)) -> (Runtime<App>, Here) {
        let (mut rt, here) = here_window(size, linked(), persona_listing(), Facts::ALL);
        open_here(&mut rt, PERSONA);
        until(&mut rt, "Approve ready to press", |rt| {
            approve(rt) == Some(true)
        });
        (rt, here)
    }

    /// The skill's review, opened from its own row in the window on
    /// [`standalone_list`], once Approve for Studio can be pressed.
    fn standalone(size: (f32, f32)) -> (Runtime<App>, Here) {
        let (mut rt, here) = here_window(size, standalone_list(), Vec::new(), Facts::ALL);
        open_here(&mut rt, SKILL);
        until(&mut rt, "Approve ready to press", |rt| {
            approve(rt) == Some(true)
        });
        (rt, here)
    }

    /// The persona's review after its selection moved on: Fonsos and Projects
    /// now lists the recorded later version of the persona as the one selected,
    /// and its notice makes the window read that list. The review's own checks
    /// end it as out of date before any press.
    fn changed(size: (f32, f32)) -> (Runtime<App>, Here) {
        let (mut rt, here) = persona_review(size);
        *here.installed.lock().unwrap() = transition(LATER);
        notice(&mut rt);
        until(&mut rt, "the review out of date", |rt| {
            top_of(rt, "This review is out of date.").is_some() && approve(rt).is_none()
        });
        (rt, here)
    }

    /// The flow's approval saved. The persona's review is approved the way the
    /// scenes above approve theirs: the frame drawn is dispatched in core with
    /// `allows` answering true, nothing is sent, and the recorded answer to
    /// that review's approval is taken as its answer. The receipt is confirmed
    /// as a confirmed success is, and Fonsos and Projects' notice makes the
    /// window read [`approved_list`], from which the receipt reads this
    /// computer's readiness.
    fn saved(size: (f32, f32)) -> (Runtime<App>, Here) {
        let (mut rt, here) = persona_review(size);
        rt.update(|s, _| approval_saved(s));
        *here.installed.lock().unwrap() = approved_list();
        notice(&mut rt);
        until(
            &mut rt,
            "this computer's readiness after the approval",
            |rt| top_of(rt, "Waiting for Automations.").is_some(),
        );
        (rt, here)
    }

    /// Takes the persona's review over the window to its saved approval,
    /// sending nothing; see [`saved`].
    fn approval_saved(s: &mut App) {
        let window = s.windows.id_of(FIRST);
        let shown = review::opened(s, window).expect("the persona's review");
        let origin = review::shown_origin(s, &shown.dialog);
        let Some(Dialog::CatalogReview(mut opened)) = s.windows.first_mut().dialog.take() else {
            unreachable!("the review was just found");
        };
        let mut attempts =
            std::mem::take(&mut Shown::quiet(&mut s.data.cloud_catalog).reviews.attempts);
        let catalog = &s.data.cloud_catalog;
        let (connection, current, revision) = review_facts(catalog);
        let now = Now {
            origin: origin.as_ref(),
            connection,
            inventory: Inventory {
                answer: catalog.installed.as_ref(),
                current,
                revision,
            },
        };
        let drawn = opened.dialog.drawn(&attempts, &now);
        // A picture's press is dispatched here and goes nowhere.
        let sent = opened
            .dialog
            .dispatch(&drawn, &now, &mut attempts, |_| true)
            .unwrap_or_else(|held| panic!("the review could not be approved: {held:?}"));
        let applied = approve_record("phone-apply")["reply_bytes"]
            .as_str()
            .unwrap()
            .as_bytes()
            .to_vec();
        assert!(attempts.apply_answered(&sent.key, wire::apply_reply(Ok(applied))));
        let current = catalog.approval_origin().expect("the connection's proof");
        let name = attempts
            .get(&sent.key)
            .and_then(|attempt| attempt.computer_name.clone());
        assert!(attempts.confirm_receipt(&sent.key, &current, name, revision));
        Shown::apply(&mut s.data.cloud_catalog, |held| {
            held.reviews.attempts = attempts;
            true
        });
        *s.windows.first_mut().dialog = Some(Dialog::CatalogReview(opened));
    }

    /// The saved Install of the persona as the recorded review in
    /// `cto-pair.json` has it: the persona and both its flows. It is saved the
    /// way the pictures above save theirs, over the recorded empty list this
    /// computer had before, with the persona's row picked as it was for the
    /// Install. Then Fonsos and Projects' notice makes the window read
    /// [`linked`], in which this computer must still approve the first flow,
    /// and Workshop and Office answer theirs.
    fn computers(size: (f32, f32)) -> (Runtime<App>, Here) {
        let (operation, package, _) = super::change(CTO, "prepare-cto");
        let (mut rt, here) = here_window(
            size,
            json_of(&super::installed(operation, &package, None)),
            persona_listing(),
            Facts::ALL,
        );
        rt.update(|s, _| pair(s));
        until(&mut rt, "the list this computer had before", |rt| {
            review_facts(&rt.state.data.cloud_catalog).1
        });
        pick(&mut rt, PERSONA);
        let pane = side_pane(&rt);
        rt.update(move |s, _| install_saved(s, pane));
        *here.installed.lock().unwrap() = linked();
        notice(&mut rt);
        until(
            &mut rt,
            "every computer and this computer's Review\u{2026}",
            |rt| {
                rect_of(rt, "catalog-review-computer-2").is_some()
                    && rt.elements().iter().any(|e| {
                        !e.exiting
                            && e.key.as_deref() == Some(review::results::review_key(0).as_str())
                            && !e.disabled
                    })
            },
        );
        (rt, here)
    }

    fn json_of(bytes: &[u8]) -> Value {
        serde_json::from_slice(bytes).expect("a recorded list")
    }

    /// Saves the recorded Install of the persona over the window, sending
    /// nothing; see [`computers`]. The review gives the keyboard back to
    /// the side pane `pane` once it closes.
    fn install_saved(s: &mut App, pane: u64) {
        let (operation, package, version) = super::change(CTO, "prepare-cto");
        let id = Shown::quiet(&mut s.data.cloud_catalog)
            .reviews
            .next_opening();
        let opening = Opening {
            route: HERE.into(),
            operation,
            package,
            version,
            id,
        };
        let mut attempts =
            std::mem::take(&mut Shown::quiet(&mut s.data.cloud_catalog).reviews.attempts);
        let (mut dialog, asked) = rules::Opened::open(opening, Noun::Persona, &attempts);
        let asked = asked.expect("an install's review is asked for");
        dialog.prepared(
            &Answered {
                route: HERE.into(),
                opening: id,
            },
            asked.ticket,
            wire::review_reply(
                Op::CatalogReviewPrepare,
                Ok(super::reply(CTO, "prepare-cto")),
            ),
            &attempts,
            &mut || "scene-install-key".to_owned(),
        );
        let origin = crate::source::project_computers::approval_origin(&s.data);
        let catalog = &s.data.cloud_catalog;
        let (connection, current, revision) = review_facts(catalog);
        let now = Now {
            origin: origin.as_ref(),
            connection,
            inventory: Inventory {
                answer: catalog.installed.as_ref(),
                current,
                revision,
            },
        };
        let drawn = dialog.drawn(&attempts, &now);
        // A picture's press is dispatched here and goes nowhere.
        let sent = dialog
            .dispatch(&drawn, &now, &mut attempts, |_| true)
            .unwrap_or_else(|held| panic!("the Install could not be approved: {held:?}"));
        assert_eq!(sent.request.op(), Op::CatalogReviewApply);
        assert!(
            attempts.apply_answered(&sent.key, wire::apply_reply(Ok(super::reply(CTO, "apply"))))
        );
        Shown::apply(&mut s.data.cloud_catalog, |held| {
            held.reviews.attempts = attempts;
            true
        });
        let mut opened = Opened::scene(dialog);
        opened.pane = pane;
        *s.windows.first_mut().dialog = Some(Dialog::CatalogReview(Box::new(opened)));
    }

    mod tests {
        use alfonso_core::panes::catalog::approval;

        use super::*;
        use crate::source::catalog_reads::ApprovalPinState;

        fn shows(rt: &Runtime<App>, words: &str) -> bool {
            top_of(rt, words).is_some()
        }

        fn spoken(rt: &Runtime<App>, label: &str) -> bool {
            rt.elements()
                .iter()
                .any(|e| !e.exiting && e.label.as_deref() == Some(label))
        }

        /// What the screen reader says of each computer's row, top to bottom.
        fn computer_rows(rt: &Runtime<App>) -> Vec<String> {
            (0..)
                .map_while(|at| {
                    let key = format!("catalog-review-computer-{at}");
                    rt.elements()
                        .into_iter()
                        .find(|e| !e.exiting && e.key.as_deref() == Some(key.as_str()))
                        .and_then(|e| e.label)
                })
                .collect()
        }

        /// The releases this computer's last list marks as needing approval
        /// here.
        fn marked(rt: &Runtime<App>) -> Vec<String> {
            rt.state
                .data
                .cloud_catalog
                .installed
                .as_ref()
                .and_then(|answer| answer.read())
                .into_iter()
                .flatten()
                .filter(|row| row.selection.approval_here.is_some())
                .map(|row| format!("{} {}", row.name, row.version))
                .collect()
        }

        /// The one prepare the window asked for is exactly the recorded
        /// request of `case`.
        fn prepared_as(here: &Here, case: &str) {
            let asked = here.sent(Op::CatalogReviewPrepare);
            let recorded: Value =
                serde_json::from_str(approve_record(case)["request_bytes"].as_str().unwrap())
                    .unwrap();
            assert_eq!(asked, [recorded["params"].clone()]);
        }

        /// Each reference state at the sizes its reference picture was made at says
        /// what that reference picture says, and none sent an approval or a status
        /// read: only the installed list, the uses of a picked package and, for a
        /// review, the one recorded prepare.
        #[test]
        fn each_approval_state_says_its_words_at_each_size() {
            for (name, state) in STATES {
                for size in super::super::SIZES {
                    let (rt, here) = scene(state, size);
                    let at = format!("{name} at {size:?}");
                    match state {
                        Approval::Computers => {
                            assert_eq!(
                                computer_rows(&rt),
                                [
                                    "Studio · This computer: Needs approval",
                                    "Office: Needs approval",
                                    "Workshop: Ready to use",
                                ],
                                "{at}"
                            );
                            assert!(shows(&rt, "@example/flow-board-tidy \u{b7} 1.0.0"));
                            assert!(shows(&rt, "All listed versions are ready."), "{at}");
                            assert!(shows(&rt, approval::EACH_COMPUTER), "{at}");
                            let saved = rt
                                .state
                                .data
                                .cloud_catalog
                                .reviews
                                .attempts
                                .saved_fleet(HERE, PERSONA)
                                .expect("the saved Install");
                            let mut releases = saved.releases();
                            releases.sort_by(|a, b| a.package.cmp(&b.package));
                            assert_eq!(
                                releases,
                                [release(FLOW), release(REMINDER), release(PERSONA)],
                                "{at}"
                            );
                            assert_eq!(marked(&rt), [format!("{FLOW} 1.0.0")], "{at}");
                            assert_eq!(count(&here, Op::CatalogReviewPrepare), 0, "{at}");
                        }
                        Approval::Review => {
                            assert!(shows(&rt, "Review for Studio"), "{at}");
                            assert!(spoken(&rt, "No approval needed on Studio"), "{at}");
                            assert!(spoken(&rt, "Needs approval on Studio"), "{at}");
                            assert!(shows(&rt, "@example/flow-board-tidy \u{b7} Version 1.0.0"));
                            assert!(shows(
                                &rt,
                                "Only version 1.0.0 of this automation will be approved for Studio."
                            ));
                            assert!(spoken(&rt, "Approve for Studio"), "{at}");
                            assert_eq!(approve(&rt), Some(true), "{at}");
                            prepared_as(&here, "phone-prepare");
                        }
                        Approval::Standalone => {
                            assert!(shows(&rt, "Review for Studio"), "{at}");
                            assert!(shows(&rt, approval::ALREADY_SELECTED), "{at}");
                            assert!(spoken(&rt, "Needs approval on Studio"), "{at}");
                            assert!(!spoken(&rt, "No approval needed on Studio"), "{at}");
                            assert!(shows(
                                &rt,
                                "This approval covers only the listed version on Studio."
                            ));
                            assert_eq!(approve(&rt), Some(true), "{at}");
                            prepared_as(&here, "prepare-before-selection-change");
                        }
                        Approval::Changed => {
                            assert!(shows(&rt, "Review for Studio"), "{at}");
                            assert!(shows(&rt, "This review is out of date."), "{at}");
                            assert!(shows(&rt, "Close"), "{at}");
                            assert_eq!(approve(&rt), None, "{at}");
                            prepared_as(&here, "phone-prepare");
                        }
                        Approval::Saved => {
                            assert!(shows(&rt, "Approval for Studio"), "{at}");
                            assert!(shows(
                                &rt,
                                "Approved @example/flow-board-tidy 1.0.0 for Studio."
                            ));
                            assert_eq!(
                                computer_rows(&rt),
                                ["Studio · This computer: Not ready yet"],
                                "{at}"
                            );
                            assert!(shows(&rt, "Waiting for Automations."), "{at}");
                            prepared_as(&here, "phone-prepare");
                        }
                    }
                    for op in [Op::CatalogReviewApply, Op::CatalogReviewStatus] {
                        assert_eq!(count(&here, op), 0, "{at}: {op:?}");
                    }
                }
            }
        }

        /// With every fact, picking the persona and pressing the side's
        /// "Review and approve here" opens its approval and asks for its one
        /// review, of the exact release selected here, whose marked
        /// dependency is the one what's installed says. Without any one of
        /// the facts, though the installed list itself was read and the
        /// persona is picked, the window says the approval can't be opened,
        /// and the same press asks for nothing and opens nothing.
        #[test]
        fn a_missing_fact_opens_no_approval_on_the_same_path() {
            let (mut rt, here) =
                here_window((1280., 800.), linked(), persona_listing(), Facts::ALL);
            open_here(&mut rt, PERSONA);
            until(&mut rt, "Approve ready to press", |rt| {
                approve(rt) == Some(true)
            });
            prepared_as(&here, "phone-prepare");
            let catalog = &rt.state.data.cloud_catalog;
            let (_, current, revision) = review_facts(catalog);
            let inventory = Inventory {
                answer: catalog.installed.as_ref(),
                current,
                revision,
            };
            let affected = inventory
                .affected_approval(&release(PERSONA))
                .expect("the persona offers its flow's approval");
            assert_eq!(affected.marked(), [release(FLOW)]);

            for fact in Fact::ALL {
                let (mut rt, here) = here_window(
                    (1280., 800.),
                    linked(),
                    persona_listing(),
                    Facts::ALL.without(fact),
                );
                until(&mut rt, "the installed list read", |rt| {
                    review_facts(&rt.state.data.cloud_catalog).1
                });
                pick(&mut rt, PERSONA);
                settle(&mut rt, 5);
                assert!(!enabled(&rt), "{fact:?}");
                let s = &rt.state;
                let held = &s.data.cloud_catalog;
                let origin = crate::source::project_computers::approval_origin(&s.data);
                let missing = match fact {
                    Fact::Epoch | Fact::Pin => {
                        !matches!(held.approval_pin(), ApprovalPinState::Ready(_))
                    }
                    Fact::Watch => origin
                        .as_ref()
                        .is_none_or(|origin| origin.service.is_none()),
                    Fact::Directory => origin
                        .as_ref()
                        .is_none_or(|origin| origin.computer.is_none()),
                };
                assert!(
                    missing,
                    "{fact:?}: pin {:?}, origin {origin:?}",
                    held.approval_pin()
                );
                // The side's button, if it is drawn at all, can't be
                // pressed; a click on it anyway opens nothing.
                if let Some((button, enabled)) = approve_button(&rt, PERSONA) {
                    assert!(!enabled, "{fact:?}");
                    rt.frame(1.);
                    if let Some(at) = rect_of(&rt, &button) {
                        click(&mut rt, at);
                    }
                }
                settle(&mut rt, 5);
                assert!(opened(&rt).is_none(), "{fact:?}");
                assert_eq!(count(&here, Op::CatalogReviewPrepare), 0, "{fact:?}");
            }
        }

        // The extra browse row in the picture gives the persona a place
        // to open from. Its latest version cannot pick the release to approve.
        #[test]
        fn a_newer_public_persona_opens_only_the_installed_flows_review() {
            let (mut rt, here) = here_window(
                (1280., 800.),
                linked(),
                vec![public(PERSONA, "persona", "2.0.0")],
                Facts::ALL,
            );
            open_here(&mut rt, PERSONA);
            until(&mut rt, "the installed flow review", |rt| {
                approve(rt) == Some(true)
            });
            let packages = rt.state.data.cloud_catalog.packages.as_ref().unwrap();
            assert!(
                packages
                    .iter()
                    .any(|row| row.name == PERSONA && row.version == "2.0.0")
            );
            prepared_as(&here, "phone-prepare");
            assert_eq!(marked(&rt), [format!("{FLOW} 1.0.0")]);
            assert!(shows(&rt, "@example/flow-board-tidy · Version 1.0.0"));
            assert!(shows(
                &rt,
                "Only version 1.0.0 of this automation will be approved for Studio."
            ));
            assert_eq!(count(&here, Op::CatalogReviewApply), 0);
            assert_eq!(count(&here, Op::CatalogReviewStatus), 0);
        }

        /// Once the persona's review is drawn, a pin that isn't current
        /// holds Approve: the review stays in sight, the frame carries
        /// nothing a press could send, and only the same pin coming back
        /// lets Approve be pressed again.
        #[test]
        fn a_missing_current_pin_cannot_enable_approve() {
            let (mut rt, here) = scene(Approval::Review, (1280., 800.));
            rt.update(|s, _| suspend_approval_pin_for_test(s));
            until(&mut rt, "Approve held", |rt| approve(rt) == Some(false));
            assert!(shows(&rt, "@example/flow-board-tidy \u{b7} Version 1.0.0"));
            let shown = opened(&rt).expect("the review stays");
            assert!(review::shown_origin(&rt.state, &shown.dialog).is_none());
            assert!(
                shown
                    .drawn
                    .as_ref()
                    .is_some_and(|drawn| drawn.tuple().is_none())
            );

            rt.update(|s, _| publish_approval_pin_for_test(s, SPAWN));
            until(&mut rt, "Approve ready again", |rt| {
                approve(rt) == Some(true)
            });
            assert_eq!(count(&here, Op::CatalogReviewPrepare), 1);
            assert_eq!(count(&here, Op::CatalogReviewApply), 0);
        }
    }
}
