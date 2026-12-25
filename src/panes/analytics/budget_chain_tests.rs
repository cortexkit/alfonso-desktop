//! Apply on a Budgets review that starts a new one-off media amount, driven
//! through the app with its settings calls recorded, not sent. The press
//! authorizes the reviewed approval at its window's gate without using it
//! and asks for one fresh plan with the press's time as each new amount's
//! start; when that plan answers, the window that pressed checks it, uses
//! the authorization and sends one apply of the fresh plan's own digest.
//! Anything the press stood on going first sends no apply, keeps the draft
//! and closes the review. The settings and clock are the test's own.

use std::time::Instant;

use alfonso_core::gate::{Gate, Operation};
use alfonso_core::panes::settings::review::{ApplyAnswer, PlanAnswer, PlanId};
use alfonso_core::panes::settings::words as settings_words;
use alfonso_core::panes::spending::media::editor::{AmountField, Choices, Done, ModeChoice};
use alfonso_core::panes::spending::media::{Covers, MediaKind, PATH, Roster, RuleTarget};
use alfonso_core::panes::spending::{Named, Scope, settings as limits};
use alfonso_core::wire::Link;
use alfonso_core::wire::settings::{PlanView, Schema, Show, decode_plan, decode_schema};
use rune::{Runtime, Tx};
use serde_json::{Value, json};
use subc_client_rs::{ConfigEdit, ConfigEditAction, ConnectionState};

use super::*;
use crate::panes::settings::{SpendingPicture, spending_scene};
use crate::screen_tests::{settle, window_of};
use crate::source::settings_reads::{Request, take_level_apply, take_level_plan};

/// 10:00 on 5 January 2026, UTC: the rules are confirmed and reviewed.
const REVIEWED: i64 = 1_767_607_200_000;
/// 10:05:00: Apply is pressed.
const PRESSED: i64 = REVIEWED + 5 * 60_000;
/// 10:05:01: the fresh plan answers.
const ANSWERED: i64 = PRESSED + 1_000;
/// The start the published one-off amount (`agent-videos`) was saved with.
const SAVED_START: i64 = 1_767_340_800_000;
const MONTH: &str = "/spend_limits/overall/month_usd";
/// The reviewed plan's digest, and fresh plans' digests.
const R: &str = "sha256:1111111111111111111111111111111111111111111111111111111111111111";
const F: &str = "sha256:2222222222222222222222222222222222222222222222222222222222222222";
const G: &str = "sha256:3333333333333333333333333333333333333333333333333333333333333333";

/// The published rules: a one-off amount, a monthly and a daily allowance,
/// and three rules that ask (`fixtures/budget-media-v1.5`).
fn published() -> Value {
    let settings: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/budget-media-v1.5/settings.json"
    ))
    .unwrap();
    settings["spend_limits"]["media"].clone()
}

/// The Spending Tracker's published declaration, which takes the media
/// list (`fixtures/settings-declaration-v2`).
fn declared() -> Schema {
    let schema: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/settings-declaration-v2/schema.json"
    ))
    .unwrap();
    decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": limits::MODULE,
            "schema_digest": "sha256:settings-declaration-v2",
            "schema": schema
        }))
        .unwrap(),
    )
    .unwrap()
}

/// Budgets' settings as this computer's user settings hold them: an
/// overall monthly limit of $100 and, unless `media` is none, that list.
fn install(s: &mut App, media: Option<&Value>) {
    let mut user = json!({"spend_limits": {"overall": {"month_usd": 100}}});
    let mut sources = json!({ MONTH: "user" });
    if let Some(media) = media {
        user["spend_limits"]["media"] = media.clone();
        sources[PATH] = json!("user");
    }
    let show = |effective: &Value, sources: Value, layers: Value| -> Show {
        serde_json::from_value(json!({
            "module_id": limits::MODULE, "base_generation": 1, "stamped": true,
            "effective": effective, "sources": sources, "layers": layers
        }))
        .unwrap()
    };
    let default = json!({"layer": "default", "document": {}});
    let shown = show(
        &user,
        sources,
        json!([default, {"layer": "user", "document": user}]),
    );
    let mut above = show(&json!({}), json!({}), json!([default]));
    above.through = Some("fleet".into());
    s.data
        .settings
        .schemas
        .insert(limits::MODULE.into(), Ok(declared()));
    crate::source::settings_reads::Driver::sample_shows(&mut s.data, &limits::key(), shown, above);
}

/// One plan row of the Spending Tracker's settings.
fn row(path: &str, old: (Value, &str), new: Value) -> Value {
    json!({
        "module_id": limits::MODULE, "project_id": null, "path": path,
        "old": {"kind": "value", "value": old.0}, "old_source": old.1,
        "new": {"kind": "value", "value": new}, "new_source": "user",
        "apply": "live", "reasons": []
    })
}

/// The daemon's plan with these rows, under `digest`, from its pinned
/// Everywhere sample (`plan-edit.json`) made over to the Spending Tracker.
fn plan_of(rows: Value, digest: &str) -> PlanView {
    let mut body: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/config-settings-v1/plan-edit.json"
    ))
    .unwrap();
    let changeset = &mut body["reply"]["view"]["plan"]["changeset"];
    changeset["apply_plan"]["edit_plan"]["write_back"][0]["module_id"] = json!(limits::MODULE);
    changeset["fields"] = rows;
    let mut plan = decode_plan(&serde_json::to_vec(&body["reply"]).unwrap()).unwrap();
    plan.digest = digest.into();
    plan
}

/// The window, or two, on Budgets over those settings, whose gates let a
/// real press through and whose settings calls are recorded.
struct Bench {
    rt: Runtime<App>,
    /// The key the app knows the second window by, when there is one.
    b: Option<String>,
    /// The list saved before the change.
    saved: Option<Value>,
}

fn bench(saved: Option<Value>, second: bool) -> Bench {
    let _ = crate::gate::take_authorized();
    let mut rt = window_of((1440., 900.));
    rt.update(|s, _| {
        s.settings_reads.calls = Some(Vec::new());
        s.settings_reads.now = Some(Instant::now());
        *s.data.link = Link::Connected {
            modules: 5,
            ready: 5,
        };
        spending_scene(s, SpendingPicture::Set);
    });
    settle(&mut rt, 2);
    let b = second.then(|| {
        crate::windows::let_tests_open_windows();
        rt.update(crate::windows::new_window);
        settle(&mut rt, 2);
        rt.shared_window_keys()[0].to_owned()
    });
    let mut bench = Bench { rt, b, saved };
    if bench.b.is_some() {
        bench.in_b(|s, tx| s.open_view("Analytics", tx));
    }
    bench.rt.update(|s, _| {
        let now = crate::gate::now(s);
        for window in s.windows.iter_mut() {
            *window.gate = Gate::settled(now);
        }
    });
    bench.all();
    let saved = bench.saved.clone();
    bench.rt.update(move |s, _| {
        spending_scene(s, SpendingPicture::Set);
        install(s, saved.as_ref());
    });
    bench.all();
    bench
        .rt
        .update(|s, _| s.settings_reads.calls.as_mut().unwrap().clear());
    bench
}

impl Bench {
    fn in_a<R>(&mut self, act: impl FnOnce(&mut App, &mut Tx) -> R) -> R {
        let mut out = None;
        self.rt.update(|s, tx| out = Some(act(s, tx)));
        out.expect("the handler ran")
    }

    fn in_b<R>(&mut self, act: impl FnOnce(&mut App, &mut Tx) -> R) -> R {
        let b = self.b.clone().expect("a second window");
        self.rt
            .with_window(&b, |window| {
                let mut out = None;
                window.update(|s, tx| out = Some(act(s, tx)));
                out.expect("the handler ran")
            })
            .expect("B is open")
    }

    /// Lets every window poll and draw.
    fn all(&mut self) {
        settle(&mut self.rt, 3);
        if let Some(b) = self.b.clone() {
            self.rt.with_window(&b, |window| settle(window, 3));
        }
    }

    fn a(&self) -> WindowId {
        self.rt.state.windows.first_id()
    }

    fn calls(&self) -> &[Request] {
        self.rt.state.settings_reads.calls.as_deref().unwrap()
    }

    /// The plans asked for so far, with their edits.
    fn plans(&self) -> Vec<(PlanId, Vec<ConfigEdit>)> {
        self.calls()
            .iter()
            .filter_map(|call| match call {
                Request::LevelPlan { id, edits, .. } => Some((id.clone(), edits.clone())),
                _ => None,
            })
            .collect()
    }

    /// The approvals sent so far.
    fn applies(&self) -> Vec<Operation> {
        self.calls()
            .iter()
            .filter_map(|call| match call {
                Request::LevelApply { operation, .. } => Some(operation.clone()),
                _ => None,
            })
            .collect()
    }

    fn discards(&self) -> Vec<String> {
        let mut given_back: Vec<String> = self
            .calls()
            .iter()
            .filter_map(|call| match call {
                Request::Discard(digest) => Some(digest.clone()),
                _ => None,
            })
            .collect();
        given_back.sort();
        given_back
    }

    fn held(&self) -> Value {
        let draft = &self.rt.state.data.settings.drafts[&limits::key()];
        let edit = draft.held().iter().find(|edit| edit.path == PATH).unwrap();
        match &edit.action {
            alfonso_core::wire::settings::EditAction::Set(list) => list.clone(),
            alfonso_core::wire::settings::EditAction::Remove => panic!("set whole"),
        }
    }

    fn has_draft(&self) -> bool {
        self.rt
            .state
            .data
            .settings
            .drafts
            .contains_key(&limits::key())
    }

    fn set_aside(&self) -> Option<&'static str> {
        Driver::level_review(&self.rt.state.data).set_aside(&limits::key())
    }

    /// The plan's rows for the list `media` and, when it changed, the
    /// overall monthly limit at `month`.
    fn rows(&self, media: &Value, month: Option<i64>) -> Value {
        let old = match &self.saved {
            Some(list) => (list.clone(), "user"),
            None => (Value::Null, "default"),
        };
        let mut rows = vec![row(PATH, old, media.clone())];
        if let Some(month) = month {
            rows.insert(0, row(MONTH, (json!(100), "user"), json!(month)));
        }
        Value::Array(rows)
    }

    /// Review… in window A, or B: its plan request.
    fn review(&mut self, in_b: bool) -> PlanId {
        let act = |s: &mut App, tx: &mut Tx| {
            let window = s.windows.id_of(tx.window_key());
            let pane = pane_of(s, window).expect("Analytics is shown");
            review(s, pane, tx);
        };
        if in_b {
            self.in_b(act)
        } else {
            self.in_a(act)
        }
        self.all();
        self.plans().last().expect("a plan is asked for").0.clone()
    }

    fn answer(&mut self, id: &PlanId, answer: PlanAnswer) {
        let id = id.clone();
        self.rt
            .update(move |s, _| take_level_plan(&mut s.data, &id, answer));
        self.all();
    }

    /// Review…, answered with the plan of the draft as it stands under `R`.
    fn reviewed(&mut self, in_b: bool, month: Option<i64>) -> PlanId {
        let id = self.review(in_b);
        let plan = plan_of(self.rows(&self.held(), month), R);
        self.answer(&id, PlanAnswer::Plan(plan));
        id
    }

    /// Apply in the review of `plan` in A, or B, with the clock at `at`.
    fn press(&mut self, in_b: bool, plan: &PlanId, at: i64) {
        let plan = plan.clone();
        let act = move |s: &mut App, tx: &mut Tx| {
            s.clock.pin_sample_at(at);
            apply(s, &plan, crate::dialog::budget::APPLY, tx);
        };
        if in_b { self.in_b(act) } else { self.in_a(act) }
    }

    /// The fresh plan's request, asked for by the press.
    fn fresh(&self) -> (PlanId, Value) {
        let (id, edits) = self.plans().last().cloned().expect("a fresh plan");
        let edit = edits.iter().find(|edit| edit.path == PATH).unwrap();
        let ConfigEditAction::Set { set } = &edit.action else {
            panic!("the list is set whole")
        };
        (id, set.clone())
    }

    /// The fresh plan answers `seconds` after the press on the window's
    /// clock, at `ANSWERED` on the wall clock, with `plan`.
    fn later(&mut self, seconds: f64, id: &PlanId, plan: PlanView) {
        // The gate reads the window's own clock, which only frames move.
        self.rt.frame(seconds);
        self.rt.update(|s, _| s.clock.pin_sample_at(ANSWERED));
        self.answer(id, PlanAnswer::Plan(plan));
    }
}

/// The people the published rules name.
fn people() -> [Vec<Named>; 3] {
    let named = |id: &str, name: &str| Named {
        id: id.into(),
        name: name.into(),
        about: None,
        provider: None,
    };
    [
        vec![
            named("example-agent", "CMO"),
            named("other-agent", "Writer"),
        ],
        vec![named("example-project", "Launch")],
        vec![named("example-workspace", "Marketing")],
    ]
}

/// The media dialog's Done in A, opened on `rule` or on a new rule once
/// `pick` has made its choices, at the time the rules are confirmed.
fn done(bench: &mut Bench, rule: Option<&'static str>, pick: impl FnOnce(&mut Choices)) {
    bench.in_a(move |s, tx| {
        let owner = Driver::owner(s, tx.window_key());
        let people = people();
        let roster = Roster {
            agents: &people[0],
            projects: &people[1],
            workspaces: &people[2],
            sign_ins: &[],
        };
        let editors = &mut s.panes.settings.budgets;
        let ticket = editors.open_media(owner, rule, &s.data.settings).unwrap();
        editors.pick_media(owner, ticket, pick).unwrap();
        let mut ids = 0;
        let mut done = None;
        Shown::apply(&mut s.data.settings, |state| {
            done = Some(
                editors.media_done(owner, ticket, state, &roster, REVIEWED, &mut || {
                    ids += 1;
                    format!("desktop-review-{ids}")
                }),
            );
            true
        });
        assert_eq!(done, Some(Ok(Done::Staged)));
    });
}

fn add(bench: &mut Bench, target: RuleTarget, covers: Covers, amount: &str) {
    let amount = amount.to_owned();
    done(bench, None, move |choices| {
        choices.target = Some(target);
        choices.covers = Some(covers);
        choices.mode = Some(ModeChoice::Once);
        choices.amount = AmountField::Typed(amount);
    });
}

fn change(bench: &mut Bench, id: &'static str, mode: ModeChoice, amount: &str) {
    let amount = amount.to_owned();
    done(bench, Some(id), move |choices| {
        choices.mode = Some(mode);
        choices.amount = AmountField::Typed(amount);
    });
}

/// The overall monthly limit to $90, typed and confirmed in its row.
fn month(bench: &mut Bench) {
    bench.in_a(|s, tx| {
        let owner = Driver::owner(s, tx.window_key());
        let editors = &mut s.panes.settings.budgets;
        let ticket = editors
            .open(owner, &Scope::Overall, &s.data.settings)
            .unwrap();
        Shown::apply(&mut s.data.settings, |state| {
            editors
                .type_row(owner, ticket, state, [None, Some("90")])
                .unwrap()
        });
        editors.done(owner, ticket).unwrap();
    });
}

/// The published rules with a top-up of the saved one-off amount, a
/// monthly rule that becomes a one-off amount (confirmed twice), two new
/// one-off amounts, and the overall monthly limit lowered to $90.
fn mixed(second: bool) -> Bench {
    let mut bench = bench(Some(published()), second);
    change(&mut bench, "agent-videos", ModeChoice::Once, "30");
    change(&mut bench, "project-media", ModeChoice::Once, "5");
    change(&mut bench, "project-media", ModeChoice::Once, "6");
    add(
        &mut bench,
        RuleTarget::Alfonso("other-agent".into()),
        Covers::Only(MediaKind::Image),
        "4",
    );
    add(
        &mut bench,
        RuleTarget::Workspace("example-workspace".into()),
        Covers::Only(MediaKind::Video),
        "7",
    );
    month(&mut bench);
    bench
}

/// `list` with each one-off amount [`mixed`] starts at Apply counting from
/// `at`.
fn started(list: &Value, at: i64) -> Value {
    let fresh = ["project-media", "desktop-review-1", "desktop-review-2"];
    let mut list = list.clone();
    for rule in list.as_array_mut().unwrap() {
        if fresh.contains(&rule["id"].as_str().unwrap()) {
            rule["mode"]["since_ms"] = json!(at);
        }
    }
    list
}

fn starts(list: &Value) -> Vec<i64> {
    list.as_array()
        .unwrap()
        .iter()
        .filter_map(|rule| rule["mode"]["since_ms"].as_i64())
        .collect()
}

fn approval(digest: &str) -> Operation {
    Operation {
        kind: "config.apply",
        target: digest.into(),
        choice: "Approve".into(),
    }
}

/// Review at 10:00, Apply at 10:05, the fresh plan's answer at 10:05:01:
/// only 10:05:00 is written, for each new one-off amount alone, and the
/// one apply is the fresh plan's, which the press authorized as the
/// reviewed approval and the answer used.
#[test]
fn the_press_writes_its_own_time_and_applies_the_fresh_plan_once() {
    let mut bench = mixed(false);
    let held = bench.held();
    assert_eq!(starts(&held), [SAVED_START, REVIEWED, REVIEWED, REVIEWED]);
    let reviewed = bench.reviewed(false, Some(90));
    let asked = bench.plans();
    assert_eq!(asked.len(), 1);
    bench.press(false, &reviewed, PRESSED);
    let plans = bench.plans();
    assert_eq!(plans.len(), 2, "one fresh plan");
    assert!(bench.applies().is_empty(), "nothing applied at the press");
    assert!(
        crate::gate::take_authorized().is_empty(),
        "the press is authorized, not used"
    );
    let (fresh, written) = bench.fresh();
    assert_ne!(fresh, reviewed);
    assert_eq!(written, started(&held, PRESSED));
    assert_eq!(starts(&written), [SAVED_START, PRESSED, PRESSED, PRESSED]);
    let others = |edits: &[ConfigEdit]| {
        edits
            .iter()
            .filter(|edit| edit.path != PATH)
            .cloned()
            .collect::<Vec<_>>()
    };
    assert_eq!(others(&plans[1].1), others(&asked[0].1), "the same limit");
    // The draft itself never changed, and no window may change it now.
    assert_eq!(bench.held(), held);
    bench.all();
    assert!(bench.applies().is_empty());

    let plan = plan_of(bench.rows(&written, Some(90)), F);
    bench.later(1., &fresh, plan.clone());
    assert_eq!(bench.applies(), [approval(F)]);
    assert_eq!(crate::gate::take_authorized(), [approval(R)]);
    let review = Driver::level_review(&bench.rt.state.data);
    assert_eq!(review.sent_plan(), Some(&plan));
    assert!(review.locked(&limits::key()));
    // More polls send nothing more.
    bench.all();
    assert_eq!(bench.applies().len(), 1);
    assert_eq!(bench.plans().len(), 2);

    let id = bench
        .calls()
        .iter()
        .find_map(|call| match call {
            Request::LevelApply { id, .. } => Some(id.clone()),
            _ => None,
        })
        .unwrap();
    bench
        .rt
        .update(move |s, _| take_level_apply(&mut s.data, &id, ApplyAnswer::Applied));
    bench.all();
    assert!(!bench.has_draft());
    assert_eq!(bench.discards(), [R], "the reviewed plan was never applied");
    assert_eq!(bench.applies().len(), 1);
}

/// A press at the very time the rules were confirmed still asks for the
/// fresh plan; the daemon names the same plan by the same digest, which
/// is applied and never given back.
#[test]
fn a_press_at_the_reviewed_time_applies_the_same_digest() {
    let mut bench = mixed(false);
    let held = bench.held();
    let reviewed = bench.reviewed(false, Some(90));
    bench.press(false, &reviewed, REVIEWED);
    let plans = bench.plans();
    assert_eq!(plans.len(), 2);
    assert_eq!(plans[1].1, plans[0].1, "the same edits");
    let (fresh, written) = bench.fresh();
    assert_eq!(written, held);
    bench.later(1., &fresh, plan_of(bench.rows(&written, Some(90)), R));
    assert_eq!(bench.applies(), [approval(R)]);
    assert_eq!(crate::gate::take_authorized(), [approval(R)]);
    assert!(bench.discards().is_empty());
}

/// A top-up alone starts nothing new: Apply sends the reviewed plan at
/// once, after exactly one plan.
#[test]
fn a_top_up_alone_applies_its_reviewed_plan_at_the_press() {
    let mut bench = bench(Some(published()), false);
    change(&mut bench, "agent-videos", ModeChoice::Once, "30");
    assert_eq!(starts(&bench.held()), [SAVED_START]);
    let reviewed = bench.reviewed(false, None);
    bench.press(false, &reviewed, PRESSED);
    assert_eq!(bench.plans().len(), 1);
    assert_eq!(bench.applies(), [approval(R)]);
    assert_eq!(crate::gate::take_authorized(), [approval(R)]);
}

/// What stopping a press leaves: the words its review closed with, and
/// whether both plans were given back.
struct Stopped {
    says: Option<&'static str>,
    given_back: bool,
}

const STOPPED: Option<Stopped> = Some(Stopped {
    says: Some(settings_words::PLAN_UNVERIFIED),
    given_back: true,
});

/// Each way the press stops counting before its fresh plan is used: one
/// plan for the review and one fresh plan, no apply, the draft kept, and
/// the review closed until the person reviews again. Both plans are given
/// back once the window may ask for that: never from a window a script
/// drives, which gives its review back as it always has, and only over a
/// link.
#[test]
fn whatever_the_press_stood_on_going_first_sends_no_apply() {
    type Act = fn(&mut Bench);
    let cases: [(&str, Act, Option<Stopped>); 8] = [
        (
            "the window moved",
            |bench| {
                let a = bench.a();
                bench.in_a(move |s, _| {
                    crate::gate::placed(s, a, [0., 0., 900., 600.]);
                    crate::gate::placed(s, a, [40., 40., 900., 600.]);
                });
            },
            STOPPED,
        ),
        (
            "the window stopped being active",
            |bench| bench.in_a(|s, tx| crate::gate::focus(s, false, tx)),
            STOPPED,
        ),
        (
            "another dialog covers the review",
            |bench| {
                let a = bench.a();
                bench.in_a(move |s, _| {
                    s.cover_with_reader(a, Dialog::SettingsProtection("lock".into()), None)
                });
            },
            STOPPED,
        ),
        (
            "a script drives the window",
            |bench| {
                let a = bench.a();
                bench.in_a(move |s, _| s.windows.get_mut(a).gate.look_only());
            },
            Some(Stopped {
                says: None,
                given_back: false,
            }),
        ),
        (
            "another press in the window",
            |bench| {
                bench.in_a(|s, tx| {
                    assert!(s.authorizes("another", &approval(G), tx));
                });
            },
            STOPPED,
        ),
        (
            "the connection came back as another",
            |bench| {
                bench.rt.update(|s, _| {
                    crate::source::connection::connection_changed(
                        &mut s.data,
                        ConnectionState::Restored { epoch: 7 },
                    )
                });
            },
            STOPPED,
        ),
        (
            "the link went",
            |bench| bench.rt.update(|s, _| *s.data.link = Link::Connecting),
            Some(Stopped {
                says: Some(settings_words::PLAN_UNVERIFIED),
                given_back: false,
            }),
        ),
        ("nothing", |_| {}, None),
    ];
    for (why, act, stopped) in cases {
        let mut bench = mixed(false);
        let held = bench.held();
        let reviewed = bench.reviewed(false, Some(90));
        bench.press(false, &reviewed, PRESSED);
        let (fresh, written) = bench.fresh();
        act(&mut bench);
        bench.all();
        bench.later(1., &fresh, plan_of(bench.rows(&written, Some(90)), F));
        bench.all();
        assert_eq!(bench.plans().len(), 2, "{why}");
        let Some(stopped) = stopped else {
            assert_eq!(bench.applies(), [approval(F)], "{why}");
            continue;
        };
        assert!(bench.applies().is_empty(), "{why}");
        assert_eq!(bench.set_aside(), stopped.says, "{why}");
        assert_eq!(bench.held(), held, "{why}: the draft stays");
        if stopped.given_back {
            assert_eq!(bench.discards(), [R, F], "{why}: both plans go back");
        } else {
            assert!(bench.discards().is_empty(), "{why}");
        }
        assert!(
            Driver::level_review(&bench.rt.state.data)
                .chained()
                .is_none(),
            "{why}"
        );
        assert!(crate::gate::take_authorized().is_empty(), "{why}");
    }
}

/// The gate holds what the press authorized until the fresh plan's answer
/// uses it, once, within the gate's expiry: used up by anything else
/// first, or expired, it sends no apply.
#[test]
fn the_press_counts_once_and_only_until_the_gate_lets_it_go() {
    // Used before the answer: the press authorized and didn't use it.
    let mut bench = mixed(false);
    let reviewed = bench.reviewed(false, Some(90));
    bench.press(false, &reviewed, PRESSED);
    let (fresh, written) = bench.fresh();
    let a = bench.a();
    bench.in_a(move |s, _| {
        let now = crate::gate::now(s);
        let gate = &mut s.windows.get_mut(a).gate;
        assert!(
            gate.consume(&approval(F), now).is_err(),
            "not the fresh plan's"
        );
    });
    bench.later(1., &fresh, plan_of(bench.rows(&written, Some(90)), F));
    assert!(
        bench.applies().is_empty(),
        "a consume of anything else drops it"
    );

    let mut bench = mixed(false);
    let reviewed = bench.reviewed(false, Some(90));
    bench.press(false, &reviewed, PRESSED);
    let (fresh, written) = bench.fresh();
    let a = bench.a();
    bench.in_a(move |s, _| {
        let now = crate::gate::now(s);
        let gate = &mut s.windows.get_mut(a).gate;
        assert!(gate.consume(&approval(R), now).is_ok(), "the press is held");
    });
    bench.later(1., &fresh, plan_of(bench.rows(&written, Some(90)), F));
    assert!(bench.applies().is_empty(), "used once, elsewhere");
    assert_eq!(bench.set_aside(), Some(settings_words::PLAN_UNVERIFIED));

    // Past the gate's expiry.
    let mut bench = mixed(false);
    let reviewed = bench.reviewed(false, Some(90));
    bench.press(false, &reviewed, PRESSED);
    let (fresh, written) = bench.fresh();
    bench.later(11., &fresh, plan_of(bench.rows(&written, Some(90)), F));
    assert!(bench.applies().is_empty(), "expired");
    assert_eq!(bench.set_aside(), Some(settings_words::PLAN_UNVERIFIED));
    assert_eq!(bench.plans().len(), 2);

    // Within it, after the apply: nothing is left to use.
    let mut bench = mixed(false);
    let reviewed = bench.reviewed(false, Some(90));
    bench.press(false, &reviewed, PRESSED);
    let (fresh, written) = bench.fresh();
    bench.later(9., &fresh, plan_of(bench.rows(&written, Some(90)), F));
    assert_eq!(bench.applies(), [approval(F)]);
    let a = bench.a();
    bench.in_a(move |s, _| {
        let now = crate::gate::now(s);
        let gate = &mut s.windows.get_mut(a).gate;
        assert!(gate.consume(&approval(R), now).is_err(), "used once");
    });
}

/// A fresh plan that changes anything but the new starts, or writes
/// another start, is never applied.
#[test]
fn a_fresh_plan_unlike_the_reviewed_one_sends_no_apply() {
    type Make = fn(&Bench, &Value) -> PlanView;
    let cases: [(&str, Make); 5] = [
        ("a changed sibling", |bench, written| {
            let mut sibling = written.clone();
            sibling[3]["mode"] = json!({"limit": 1, "period": "day"});
            plan_of(bench.rows(&sibling, Some(90)), F)
        }),
        ("the provisional start", |bench, _| {
            plan_of(bench.rows(&bench.held(), Some(90)), F)
        }),
        ("the answer's time", |bench, _| {
            plan_of(bench.rows(&started(&bench.held(), ANSWERED), Some(90)), F)
        }),
        ("a changed effect", |bench, written| {
            plan_of(bench.rows(written, Some(95)), F)
        }),
        ("a changed source", |bench, written| {
            let mut rows = bench.rows(written, Some(90));
            rows[1]["old_source"] = json!("default");
            plan_of(rows, F)
        }),
    ];
    for (why, make) in cases {
        let mut bench = mixed(false);
        let held = bench.held();
        let reviewed = bench.reviewed(false, Some(90));
        bench.press(false, &reviewed, PRESSED);
        let (fresh, written) = bench.fresh();
        let plan = make(&bench, &written);
        bench.later(1., &fresh, plan);
        assert_eq!(bench.plans().len(), 2, "{why}");
        assert!(bench.applies().is_empty(), "{why}");
        assert_eq!(
            bench.set_aside(),
            Some(settings_words::PLAN_MISMATCH),
            "{why}"
        );
        assert_eq!(bench.held(), held, "{why}");
        assert!(crate::gate::take_authorized().is_empty(), "{why}");
    }
}

/// The module refuses the fresh plan: nothing is applied. Back, Review…
/// and Apply again is a fresh press, with one plan each and one apply. A
/// release from an earlier review's dialog doesn't stop it; Back does.
#[test]
fn a_refused_fresh_plan_then_review_and_apply_again_count_exactly() {
    let mut bench = mixed(false);
    let held = bench.held();
    let first = bench.reviewed(false, Some(90));
    bench.press(false, &first, PRESSED);
    let (fresh, _) = bench.fresh();
    bench.answer(&fresh, PlanAnswer::Refused("Not now.".into()));
    assert_eq!(bench.plans().len(), 2);
    assert!(bench.applies().is_empty());
    assert_eq!(
        Driver::level_review(&bench.rt.state.data).notice(&limits::key()),
        Some("Not now.")
    );
    bench.in_a(crate::dialog::close);
    bench.all();
    let second = bench.reviewed(false, Some(90));
    assert_ne!(second, first);
    bench.press(false, &second, PRESSED + 60_000);
    assert_eq!(bench.plans().len(), 4);
    let (fresh, written) = bench.fresh();
    assert_eq!(written, started(&held, PRESSED + 60_000));
    // A release from the first review's dialog names a review that's over.
    bench.in_a(move |s, tx| release(s, &first, tx));
    bench.later(1., &fresh, plan_of(bench.rows(&written, Some(90)), F));
    assert_eq!(bench.applies(), [approval(F)]);
    assert_eq!(bench.plans().len(), 4);

    // Back on the review under way stops its press.
    let mut bench = mixed(false);
    let reviewed = bench.reviewed(false, Some(90));
    bench.press(false, &reviewed, PRESSED);
    let (fresh, written) = bench.fresh();
    bench.in_a(crate::dialog::close);
    bench.all();
    bench.later(1., &fresh, plan_of(bench.rows(&written, Some(90)), F));
    assert!(bench.applies().is_empty());
    assert_eq!(bench.discards(), [R, F]);
    assert!(bench.has_draft());
}

/// The window that pressed closes before the fresh plan answers: nothing
/// is applied from it, and the other window reviews the kept draft.
#[test]
fn a_window_closed_after_its_press_sends_no_apply() {
    let mut bench = mixed(true);
    let held = bench.held();
    let reviewed = bench.reviewed(true, Some(90));
    bench.press(true, &reviewed, PRESSED);
    let (fresh, written) = bench.fresh();
    let b = bench.b.clone().unwrap();
    assert!(bench.rt.request_close_window(&b));
    bench.b = None;
    settle(&mut bench.rt, 3);
    bench.later(1., &fresh, plan_of(bench.rows(&written, Some(90)), F));
    assert_eq!(bench.plans().len(), 2);
    assert!(bench.applies().is_empty());
    assert_eq!(bench.held(), held);
    assert_eq!(bench.discards(), [R, F]);
}

/// A clock that can't be a start asks for no fresh plan and applies
/// nothing.
#[test]
fn a_clock_no_start_can_hold_asks_for_no_plan() {
    let mut bench = mixed(false);
    let reviewed = bench.reviewed(false, Some(90));
    bench.press(false, &reviewed, 0);
    bench.all();
    assert_eq!(bench.plans().len(), 1);
    assert!(bench.applies().is_empty());
    assert_eq!(bench.set_aside(), Some(settings_words::PLAN_UNVERIFIED));
    assert!(bench.has_draft());
}

/// Absent and saved-empty lists: the first rule's plan keeps each one's
/// own old side, and the press's start is written either way.
#[test]
fn a_first_one_off_amount_over_an_absent_or_empty_list() {
    for saved in [None, Some(json!([]))] {
        let mut bench = bench(saved.clone(), false);
        add(
            &mut bench,
            RuleTarget::Alfonso("example-agent".into()),
            Covers::Only(MediaKind::Video),
            "20",
        );
        let reviewed = bench.reviewed(false, None);
        bench.press(false, &reviewed, PRESSED);
        let (fresh, written) = bench.fresh();
        assert_eq!(starts(&written), [PRESSED], "{saved:?}");
        bench.later(1., &fresh, plan_of(bench.rows(&written, None), F));
        assert_eq!(bench.applies(), [approval(F)], "{saved:?}");
    }
}

/// Once the apply has gone: a repeated plan answer, a lost answer, a
/// repeated completion and a dropped connection each leave the one apply
/// and send nothing more. Only a fresh read says what happened, and one
/// showing the press's start sends nothing either.
#[test]
fn once_sent_nothing_sends_the_apply_again() {
    let mut bench = mixed(false);
    let reviewed = bench.reviewed(false, Some(90));
    bench.press(false, &reviewed, PRESSED);
    let (fresh, written) = bench.fresh();
    let plan = plan_of(bench.rows(&written, Some(90)), F);
    bench.later(1., &fresh, plan.clone());
    assert_eq!(bench.applies().len(), 1);
    bench.answer(&fresh, PlanAnswer::Plan(plan));
    assert_eq!(bench.applies().len(), 1, "the same answer again");
    let id = bench
        .calls()
        .iter()
        .find_map(|call| match call {
            Request::LevelApply { id, .. } => Some(id.clone()),
            _ => None,
        })
        .unwrap();
    let lost = id.clone();
    bench
        .rt
        .update(move |s, _| take_level_apply(&mut s.data, &lost, ApplyAnswer::Lost));
    bench.all();
    bench.press(false, &reviewed, PRESSED + 60_000);
    bench.all();
    let again = id.clone();
    bench
        .rt
        .update(move |s, _| take_level_apply(&mut s.data, &again, ApplyAnswer::Applied));
    bench.all();
    assert_eq!(bench.applies().len(), 1);
    assert_eq!(bench.plans().len(), 2);
    assert!(Driver::level_review(&bench.rt.state.data).locked(&limits::key()));
    // The fresh read holds the new rules saved with the press's time as
    // their start: the apply landed.
    let saved = written.clone();
    bench.rt.update(move |s, _| install(s, Some(&saved)));
    bench.all();
    assert!(!Driver::level_review(&bench.rt.state.data).locked(&limits::key()));
    assert_eq!(bench.applies().len(), 1);
    assert_eq!(bench.plans().len(), 2);

    // A dropped connection after the apply went counts as a lost answer.
    let mut bench = mixed(false);
    let reviewed = bench.reviewed(false, Some(90));
    bench.press(false, &reviewed, PRESSED);
    let (fresh, written) = bench.fresh();
    bench.later(1., &fresh, plan_of(bench.rows(&written, Some(90)), F));
    bench.rt.update(|s, _| {
        crate::source::connection::connection_changed(&mut s.data, ConnectionState::Dropped);
        crate::source::connection::connection_changed(
            &mut s.data,
            ConnectionState::Restored { epoch: 2 },
        );
    });
    bench.all();
    bench.press(false, &reviewed, PRESSED + 60_000);
    bench.all();
    assert_eq!(bench.applies().len(), 1);
    assert_eq!(bench.plans().len(), 2);
    assert!(Driver::level_review(&bench.rt.state.data).locked(&limits::key()));
}

/// Back during a press, then Review… and Apply again: the first press's
/// fresh plan answers late with the same plan as the second press's, in
/// either order. Exactly four plans and one apply go, and the plan applied
/// is never given back, before or after its apply is sent.
#[test]
fn a_late_answer_to_an_ended_press_never_gives_the_fresh_plan_back() {
    for late_first in [true, false] {
        let mut bench = mixed(false);
        let held = bench.held();
        let first = bench.reviewed(false, Some(90));
        bench.press(false, &first, PRESSED);
        let (ended, written) = bench.fresh();
        bench.in_a(crate::dialog::close);
        bench.all();
        assert_eq!(bench.discards(), [R]);
        let second = bench.review(false);
        bench.answer(
            &second,
            PlanAnswer::Plan(plan_of(bench.rows(&held, Some(90)), G)),
        );
        bench.press(false, &second, PRESSED);
        let (current, again) = bench.fresh();
        assert_ne!(current, ended);
        assert_eq!(again, written);
        let plan = plan_of(bench.rows(&written, Some(90)), F);
        let order = if late_first {
            [ended, current]
        } else {
            [current, ended]
        };
        bench.rt.frame(1.);
        bench.rt.update(move |s, _| {
            for id in order {
                take_level_plan(&mut s.data, &id, PlanAnswer::Plan(plan.clone()));
            }
        });
        bench.all();
        let why = format!("late first: {late_first}");
        assert_eq!(bench.plans().len(), 4, "{why}");
        assert_eq!(bench.applies(), [approval(F)], "{why}");
        assert_eq!(crate::gate::take_authorized(), [approval(G)], "{why}");
        assert_eq!(bench.discards(), [R], "{why}: the applied plan stays");
        let id = bench
            .calls()
            .iter()
            .find_map(|call| match call {
                Request::LevelApply { id, .. } => Some(id.clone()),
                _ => None,
            })
            .unwrap();
        bench
            .rt
            .update(move |s, _| take_level_apply(&mut s.data, &id, ApplyAnswer::Applied));
        bench.all();
        assert_eq!(bench.discards(), [R, G], "{why}");
        assert_eq!(bench.applies().len(), 1, "{why}");
        assert_eq!(bench.plans().len(), 4, "{why}");
    }
}

/// The page for a copy Subconscious doesn't recognise comes up after Apply
/// and leaves again before the fresh plan answers. That press applies nothing.
/// The person reviews and presses again, for the same approval or for another
/// one, before the first press's plan answers: that answer neither uses nor
/// ends the new press, whose own plan applies it once.
#[test]
fn a_press_the_page_dropped_applies_nothing_and_leaves_a_later_press_alone() {
    use alfonso_core::wire::recognition::Recovery;
    for digest in [R, G] {
        let mut bench = mixed(false);
        let held = bench.held();
        let first = bench.reviewed(false, Some(90));
        bench.press(false, &first, PRESSED);
        let (dropped, written) = bench.fresh();
        let link = bench.rt.state.data.link.clone();
        bench
            .rt
            .update(|s, _| *s.data.link = Link::Recovery(Recovery::Installed));
        bench.all();
        bench.rt.update(move |s, _| *s.data.link = link);
        bench.all();
        assert!(
            Driver::level_review(&bench.rt.state.data)
                .chained()
                .is_none(),
            "the first press still waits"
        );

        bench.in_a(crate::dialog::close);
        bench.all();
        let second = bench.review(false);
        bench.answer(
            &second,
            PlanAnswer::Plan(plan_of(bench.rows(&held, Some(90)), digest)),
        );
        bench.press(false, &second, PRESSED);
        let (current, _) = bench.fresh();
        assert_ne!(current, dropped);
        let plan = plan_of(bench.rows(&written, Some(90)), F);
        bench.later(1., &dropped, plan.clone());
        assert!(
            bench.applies().is_empty(),
            "{digest}: the first plan applied"
        );
        assert!(crate::gate::take_authorized().is_empty(), "{digest}");
        bench.later(1., &current, plan);
        assert_eq!(bench.applies(), [approval(F)], "{digest}");
        assert_eq!(
            crate::gate::take_authorized(),
            [approval(digest)],
            "{digest}"
        );
    }
}

/// As above, with the review still open when the person presses something
/// else in the window. The first press's plan answers after that: it applies
/// nothing, and the later press, for the same approval or for another one, is
/// still there to be used once.
#[test]
fn a_late_plan_after_the_page_neither_uses_nor_ends_a_press_made_since() {
    use alfonso_core::wire::recognition::Recovery;
    for digest in [R, G] {
        let mut bench = mixed(false);
        let reviewed = bench.reviewed(false, Some(90));
        bench.press(false, &reviewed, PRESSED);
        let (dropped, written) = bench.fresh();
        let link = bench.rt.state.data.link.clone();
        bench
            .rt
            .update(|s, _| *s.data.link = Link::Recovery(Recovery::Installed));
        bench.all();
        bench.rt.update(move |s, _| *s.data.link = link);
        bench.all();
        bench.in_a(move |s, tx| assert!(s.authorizes("another", &approval(digest), tx)));
        bench.later(1., &dropped, plan_of(bench.rows(&written, Some(90)), F));
        bench.all();
        assert!(
            bench.applies().is_empty(),
            "{digest}: the late plan applied"
        );
        let a = bench.a();
        bench.in_a(move |s, _| {
            assert!(s.consumes(a, &approval(digest)), "the later press is gone");
            assert!(!s.consumes(a, &approval(digest)), "used twice");
        });
    }
}
