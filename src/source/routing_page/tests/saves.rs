//! A save's calls, from the press through the input gate to the read that
//! follows it, and the settings it is checked against.

use std::collections::BTreeMap;

use alfonso_core::gate::Gate;
use alfonso_core::panes::settings::levels::{self, Half};
use alfonso_core::panes::settings::routing_page::save::{NotSaved, Says, TakesEffect};
use alfonso_core::wire::settings::{PlanView, decode_plan, decode_schema};

use super::*;
use crate::screen_tests::window_of;
use crate::source::settings_reads::{
    Demand, Request as SettingsRequest, take_registry, take_shows,
};

pub(super) const STRATEGY: &str = "/accounts/strategy";
/// The two paths the sample's draft writes.
const SCALE: &str = "/quality_at_100";
const TERRA: &str = "/models/openai~1gpt-6.1-terra/not_for";

/// This computer's own routing settings before the save.
fn own() -> Value {
    json!({
        "accounts": {"strategy": "hybrid"},
        "models": {"openai/gpt-6.1-terra": {"not_for": ["example.untitled"]}}
    })
}

/// The same with the sample's two edits.
fn own_after() -> Value {
    let mut own = own();
    own["quality_at_100"] = json!(2189);
    own["models"]["openai/gpt-6.1-terra"]["not_for"] = json!([DELEGATED]);
    own
}

/// `config.show` of the module, with `own` as this computer's document.
fn show(through: Option<&str>, own: Option<Value>, effective: Value, sources: Value) -> Show {
    let layers: Vec<_> = own
        .into_iter()
        .map(|own| json!({"layer": "user", "document": own}))
        .collect();
    serde_json::from_value(json!({
        "module_id": "striatum", "project_id": null, "through": through,
        "base_generation": 17, "effective": effective, "sources": sources,
        "stamped": true, "layers": layers
    }))
    .unwrap()
}

/// What Settings' own driver asks for at a poll while no window shows any
/// of its pages.
fn settings_asked(s: &mut App) -> Vec<SettingsRequest> {
    let driver = Shown::quiet(&mut s.settings_reads);
    driver.calls = Some(Vec::new());
    driver.poll(None, &mut s.data, Demand::of(Vec::new()));
    driver.calls.take().unwrap()
}

/// Settings reads the module for the page and has its answers.
pub(crate) fn settings_read(s: &mut App) {
    settings_read_as(s, own());
}

/// The same with `own` as this computer's settings of the module.
pub(crate) fn settings_read_as(s: &mut App, own: Value) {
    let mut served = sample(include_str!(
        "../../../../fixtures/route-settings-schema-v1.2/served.json"
    ));
    served["properties"]["quality_at_100"] =
        json!({"type": "number", "title": "Quality at 100", "x-ck-layers": ["user"]});
    let schema = json!({"module_id": "striatum", "schema_digest": "served", "schema": served});
    let schema = decode_schema(schema.to_string().as_bytes()).unwrap();
    s.data
        .settings
        .schemas
        .insert("striatum".into(), Ok(schema));
    let read = settings_shows(settings_asked(s));
    let through = |half| read.target(half).through;
    let sources = json!({STRATEGY: "user", TERRA: "user"});
    let shown = show(through(Half::Shown), Some(own.clone()), own, sources);
    let above = show(
        through(Half::Above),
        None,
        json!({"accounts": {"strategy": "sticky"}, "models": {}}),
        json!({STRATEGY: "default", "/models": "default"}),
    );
    take_shows(&mut s.data, &read, Some(shown), Some(above));
}

#[track_caller]
fn settings_shows(requests: Vec<SettingsRequest>) -> levels::Read {
    let read = requests.into_iter().find_map(|request| match request {
        SettingsRequest::Shows(read) if *read.key() == key() => Some(read),
        _ => None,
    });
    read.expect("Settings reads the page's module")
}

/// The plan for the sample's draft, made from a pinned reply.
pub(crate) fn plan() -> PlanView {
    let row = |path: &str, old: (Value, &str), new: Value| {
        json!({
            "module_id": "striatum", "project_id": null, "path": path,
            "old": {"kind": "value", "value": old.0}, "old_source": old.1,
            "new": {"kind": "value", "value": new}, "new_source": "user",
            "apply": "live", "reasons": []
        })
    };
    let mut pinned = sample(include_str!(
        "../../../../fixtures/config-settings-v1/plan-edit.json"
    ));
    let reply = &mut pinned["reply"];
    let changes = &mut reply["view"]["plan"]["changeset"];
    changes["apply_plan"]["edit_plan"]["write_back"][0]["module_id"] = json!("striatum");
    changes["fields"] = json!([
        row(SCALE, (Value::Null, "default"), json!(2189)),
        row(
            TERRA,
            (json!(["example.untitled"]), "user"),
            json!([DELEGATED])
        ),
    ]);
    decode_plan(reply.to_string().as_bytes()).unwrap()
}

/// The save's one call.
#[track_caller]
pub(crate) fn step(requests: Vec<Request>) -> save::Request {
    let [Request::Save(request)] = &requests[..] else {
        panic!("expected one call of the save, not {requests:?}");
    };
    request.clone()
}

fn says(s: &App) -> Option<&Says> {
    let page = &s.data.routing_page;
    page.save().says(page.draft())
}

/// A window that shows the sample's draft, with Settings' reads answered
/// and its gate open.
fn ready(s: &mut App) -> WindowId {
    serve(s);
    let window = open(s, &sample(PAGE));
    settings_read(s);
    change(s, window);
    let now = crate::gate::now(s);
    *s.windows.get_mut(window).gate = Gate::settled(now);
    window
}

fn press_save(s: &mut App, tx: &rune::Tx) {
    presses::press_save(s, "routing-page-save", tx);
}

/// The save up to its apply, which is handed to the connection.
fn applying(s: &mut App, tx: &rune::Tx) -> StepId {
    press_save(s, tx);
    let save::Request::Plan { id, .. } = step(calls(s)) else {
        panic!("the plan comes first");
    };
    let answer = PlanAnswer::Plan(Box::new(plan()));
    take(&mut s.data, Answer::Planned(id, answer));
    let save::Request::Check { id, .. } = step(sent(s)) else {
        panic!("the check read follows the plan");
    };
    let same = decoded(&sample(PAGE_CHANGE));
    take(&mut s.data, Answer::Checked(id, Ok(same)));
    let save::Request::Apply { id, digest } = step(sent(s)) else {
        panic!("the apply follows the check read");
    };
    assert_eq!(digest, plan().digest);
    id
}

#[test]
fn one_press_makes_a_saves_calls_in_their_order() {
    window_of((900., 600.)).update(|s, tx| {
        let window = ready(s);
        let job = |iq: u32| Sight {
            order: None,
            job: Some(Job::Simulated {
                task: DELEGATED.into(),
                iq: iq.into(),
                eq: Number::from(20),
                out_of_quota: Vec::new(),
            }),
            tab: None,
        };
        let operation = presses::save_operation(&s.data).expect("the draft can be saved");

        let now = crate::gate::now(s);
        *s.windows.get_mut(window).gate = Gate::just_activated(now);
        press_save(s, tx);
        assert_eq!(sent(s), [], "the gate refuses a press this early");
        *s.windows.get_mut(window).gate = Gate::settled(now);
        crate::gate::take_authorized();
        press_save(s, tx);
        assert_eq!(crate::gate::take_authorized(), [operation]);
        let save::Request::Plan { id, bases, edits } = step(calls(s)) else {
            panic!("the plan comes first");
        };
        let held = sample(PAGE_CHANGE);
        assert_eq!(bases, BTreeMap::from([("striatum".to_owned(), 17)]));
        let edits: Vec<_> = edits.iter().map(Edit::config_edit).collect();
        assert_eq!(body(&edits), held["edits"]);

        // A second press, a job, a minute and a watch all wait for the end.
        press_save(s, tx);
        look(s, window, Some(job(70)));
        later(s, 61);
        settings_changed(&mut s.data, None);
        assert_eq!(sent(s), []);
        assert_eq!(says(s), Some(&Says::Saving));

        let answer = PlanAnswer::Plan(Box::new(plan()));
        take(&mut s.data, Answer::Planned(id, answer));
        let save::Request::Check { id, query } = step(sent(s)) else {
            panic!("the check read follows the plan");
        };
        assert_eq!(body(&query), draft_of(&held));
        take(&mut s.data, Answer::Checked(id, Ok(decoded(&held))));
        let save::Request::Apply { id, digest } = step(sent(s)) else {
            panic!("the apply follows the check read");
        };
        assert_eq!(digest, plan().digest);
        take(&mut s.data, Answer::Applied(id, ApplyAnswer::Applied));

        // The page is read as saved, and until then no job is asked about.
        let (read, query) = page_asked(sent(s));
        assert_eq!(query, json!({}));
        assert_eq!(says(s), Some(&Says::Saved(TakesEffect::AtOnce)));
        look(s, window, Some(job(80)));
        assert_eq!(sent(s), []);
        answer_page(s, read, &with(PAGE, "/base", newer_base()));
        let requests = sent(s);
        let [Request::Simulation { query, .. }] = &requests[..] else {
            panic!("the job is asked about now, not {requests:?}");
        };
        assert_eq!(body(query)["base"], newer_base());
        // What the save said stands until the next press.
        assert_eq!(says(s), Some(&Says::Saved(TakesEffect::AtOnce)));
        presses::pressed(s, window);
        assert_eq!(says(s), None);
    });
}

/// The connection ends after the apply was handed over, so it may have
/// taken effect. One read of the settings over the next connection tells,
/// also when routing isn't there any more.
#[test]
fn a_lost_apply_is_settled_over_the_next_connection_of_this_computer() {
    window_of((900., 600.)).update(|s, tx| {
        ready(s);
        let apply = applying(s, tx);
        connection_reported(&mut s.data, ConnectionState::Dropped);
        for _ in 0..2 {
            assert_eq!(sent(s), []);
            assert_eq!(says(s), Some(&Says::Uncertain));
        }
        connect(s, 2);
        s.data.apply_module_names(names(Vec::new()));
        let save::Request::Show { id, module_id } = step(sent(s)) else {
            panic!("the settings are read");
        };
        assert_eq!(module_id, "striatum");
        // An answer to the apply over the old connection doesn't count.
        take(&mut s.data, Answer::Applied(apply, ApplyAnswer::Applied));
        assert_eq!(sent(s), []);
        let held = show(None, Some(own_after()), json!({}), json!({}));
        take(&mut s.data, Answer::Shown(id, Some(Box::new(held))));
        assert_eq!(says(s), Some(&Says::Saved(TakesEffect::AtOnce)));
        assert_eq!(sent(s), [], "routing isn't there to be asked");
    });
}

#[test]
fn a_plan_that_wont_be_applied_is_given_back_once() {
    window_of((900., 600.)).update(|s, tx| {
        ready(s);
        press_save(s, tx);
        let save::Request::Plan { id, .. } = step(calls(s)) else {
            panic!("the plan comes first");
        };
        let answer = PlanAnswer::Plan(Box::new(plan()));
        take(&mut s.data, Answer::Planned(id, answer));
        let save::Request::Check { id, .. } = step(sent(s)) else {
            panic!("the check read follows the plan");
        };
        take(&mut s.data, Answer::Checked(id, Err(Failure::Unreachable)));
        let digest = plan().digest;
        assert_eq!(step(sent(s)), save::Request::Discard { digest });
        assert_eq!(says(s), Some(&Says::NotSaved(NotSaved::Unchecked)));
        assert_eq!(sent(s), []);
    });
}

/// A save is checked against Settings' own reads of the module, also while
/// no window shows any of Settings' own pages. A plan on a computer with a
/// release build names the projects it reaches, so with edits the list of
/// projects is read too.
#[test]
fn settings_reads_what_a_save_is_checked_against() {
    let (mut s, window) = opened();
    let asked = settings_asked(&mut s);
    assert!(!asked.contains(&SettingsRequest::Registry));
    settings_shows(asked);

    change(&mut s, window);
    let asked = settings_asked(&mut s);
    assert!(asked.contains(&SettingsRequest::Registry), "{asked:?}");

    // After a failure only the next press of Save changes asks again.
    take_registry(&mut s.data, None);
    let asked = settings_asked(&mut s);
    assert!(!asked.contains(&SettingsRequest::Registry), "{asked:?}");
    Shown::quiet(&mut s.data.settings_reads).list_projects_again();
    let asked = settings_asked(&mut s);
    assert!(asked.contains(&SettingsRequest::Registry), "{asked:?}");

    let mut s = served();
    let asked = settings_asked(&mut s);
    assert!(
        !asked
            .iter()
            .any(|request| matches!(request, SettingsRequest::Shows(_))),
        "nothing is read for a page no window shows: {asked:?}"
    );
}
