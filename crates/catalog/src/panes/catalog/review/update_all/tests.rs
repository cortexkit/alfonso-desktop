//! The dialog for several updates, against made-up reviews
//! ([`sample`]): the service's recorded single reviews put together the way
//! its one recorded list is, and refusals in the shapes it records.

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::sample::{Made, Said};
use super::*;
use crate::panes::catalog::review::{Binding, Inventory, ServiceContinuity};
use crate::wire::Op;
use crate::wire::projects::kinds::{Answer, Installed};
use crate::wire::projects::review::{apply_reply, status_reply, updates_reply};

const ROUTE: &str = "here";
const ID: u64 = 3;

fn made(package: &'static str, said: Said) -> Made<'static> {
    Made {
        package,
        from: "1.0.0",
        to: "1.0.1",
        said,
        parents: &[],
    }
}

fn offer(package: &str) -> Offer {
    Offer {
        package: package.into(),
        name: package.trim_start_matches("@example/").into(),
        from: "1.0.0".into(),
        to: "1.0.1".into(),
    }
}

/// The page's list, the service that answers for it, and the dialog.
struct Bench {
    all: Vec<Made<'static>>,
    dialog: Updates,
    attempts: Attempts,
    installed: Answer<Vec<Installed>>,
    current: bool,
    revision: u64,
    connection: Option<u64>,
    origin: Option<AttemptOrigin>,
    reviews: usize,
    keys: usize,
    /// The last request that went out.
    asked: Option<Asked>,
}

/// This computer's installed list: every package at the version its update
/// moves it from, selected and in use.
fn list(rows: &[Made<'_>]) -> Answer<Vec<Installed>> {
    let rows: Vec<Value> = rows
        .iter()
        .map(|made| {
            json!({"kind": "flow", "name": made.package, "version": made.from,
                "pinned": true, "here": "active", "selected": true,
                "publisher": {"scope": "@example"},
                "used_by": {"agents": [], "computer": [], "projects": []}})
        })
        .collect();
    let count = rows.len();
    let reply = serde_json::to_vec(&json!({"result": {"packages": rows}})).unwrap();
    let rows = crate::wire::projects::kinds::installed_reply(&reply).unwrap();
    assert_eq!(rows.len(), count, "a row didn't read");
    Answer::Read(rows)
}

impl Bench {
    fn open(all: Vec<Made<'static>>) -> Self {
        let offers = all.iter().map(|made| offer(made.package)).collect();
        Self::open_for(all, offers)
    }

    fn open_for(all: Vec<Made<'static>>, offers: Vec<Offer>) -> Self {
        let attempts = Attempts::default();
        let (dialog, asked) = Updates::open(ROUTE, ID, offers, &attempts);
        Self {
            installed: list(&all),
            all,
            dialog,
            attempts,
            current: true,
            revision: 1,
            connection: Some(1),
            origin: None,
            reviews: 0,
            keys: 0,
            asked,
        }
    }

    /// Opened, with every review answered until nothing is on its way.
    fn settled(all: Vec<Made<'static>>) -> Self {
        let mut bench = Self::open(all);
        bench.settle();
        bench
    }

    fn now(&self) -> Now<'_> {
        Now {
            connection: self.connection,
            origin: self.origin.as_ref(),
            inventory: Inventory {
                answer: Some(&self.installed),
                current: self.current,
                revision: self.revision,
            },
        }
    }

    /// The packages the last request asked for, in its order.
    fn asked_for(&self) -> Vec<String> {
        let body = self.body();
        let update = &body["params"]["change"]["update"];
        let name = |one: &Value| one["name"].as_str().unwrap().to_owned();
        match update {
            Value::Array(list) => list.iter().map(name).collect(),
            one => vec![name(one)],
        }
    }

    fn body(&self) -> Value {
        let asked = self.asked.as_ref().expect("a request is out");
        assert_eq!(asked.request.op(), Op::CatalogReviewPrepare);
        serde_json::from_slice(&asked.request.body()).unwrap()
    }

    /// A review of exactly what the last request asked for.
    fn review(&mut self) -> Value {
        self.reviews += 1;
        let names = self.asked_for();
        let chosen: Vec<Made<'_>> = names
            .iter()
            .map(|name| *self.all.iter().find(|made| made.package == name).unwrap())
            .collect();
        sample::review(&format!("review-{}", self.reviews), &chosen, &[])
    }

    fn answer(&mut self, result: Result<Value, CallError>) {
        let asked = self.asked.take().expect("a request is out");
        self.answer_to(&asked, result);
    }

    fn answer_to(&mut self, asked: &Asked, result: Result<Value, CallError>) {
        let answered = Answered {
            route: asked.route.clone(),
            opening: ID,
        };
        let result = result.map(|json| serde_json::to_vec(&json).unwrap());
        let (reply, named) = updates_reply(Op::CatalogReviewPrepare, result);
        let keys = &mut self.keys;
        let next = self
            .dialog
            .prepared(&answered, asked.ticket, reply, &named, &mut || {
                *keys += 1;
                format!("key-{keys}")
            });
        if next.is_some() {
            self.asked = next;
        }
    }

    fn settle(&mut self) {
        for _ in 0..20 {
            if self.asked.is_none() {
                return;
            }
            let review = self.review();
            self.answer(Ok(review));
        }
        panic!("the reviews never settled");
    }

    fn tick(&mut self, package: &str) {
        self.asked = self.dialog.toggle(package);
        assert!(self.asked.is_some(), "no review of the new set");
    }

    fn view(&self) -> View {
        self.dialog
            .view(&self.attempts, &self.now(), Reading::Unread)
    }

    fn enabled(&self) -> bool {
        self.view().confirm.is_some_and(|confirm| confirm.enabled)
    }

    fn see(&mut self, package: &str) {
        self.dialog.saw(self.dialog.revision, package);
    }

    /// A press on what is drawn now; with what the gate was asked for.
    fn press(&mut self) -> (Result<Sent, Held>, Vec<gate::Operation>) {
        let drawn = self.dialog.drawn(&self.attempts, &self.now());
        self.press_drawn(&drawn)
    }

    fn press_drawn(&mut self, drawn: &Drawn) -> (Result<Sent, Held>, Vec<gate::Operation>) {
        let mut asked = Vec::new();
        let now = Now {
            connection: self.connection,
            origin: self.origin.as_ref(),
            inventory: Inventory {
                answer: Some(&self.installed),
                current: self.current,
                revision: self.revision,
            },
        };
        let sent = self
            .dialog
            .dispatch(drawn, &now, &mut self.attempts, |operation| {
                asked.push(operation.clone());
                true
            });
        (sent, asked)
    }

    fn poll(&mut self) {
        let now = Now {
            connection: self.connection,
            origin: self.origin.as_ref(),
            inventory: Inventory {
                answer: Some(&self.installed),
                current: self.current,
                revision: self.revision,
            },
        };
        let next = self.dialog.poll(&self.attempts, &now);
        if next.is_some() {
            self.asked = next;
        }
    }
}

fn refusal(code: &str, detail: Value) -> CallError {
    CallError::Module(
        serde_json::from_value(json!({"code": code, "message": "refused", "detail": detail}))
            .unwrap(),
    )
}

fn lost() -> CallError {
    CallError::OutcomeUnknown("timed out".into())
}

/// A call the client proves it never handed on.
fn never_left() -> CallError {
    CallError::from(subc_protocol::FrameBuildError::BodyExceedsMax {
        body_len: 2,
        max: 1,
    })
}

fn names(rows: &[Row]) -> Vec<&str> {
    rows.iter().map(|row| row.package.as_str()).collect()
}

fn left(view: &View) -> Vec<(&str, &str)> {
    view.left
        .iter()
        .map(|one| (one.row.package.as_str(), one.reason.as_str()))
        .collect()
}

fn assert_recorded_prepare(asked: &Asked, recorded: &Value) {
    let mut request: Value = serde_json::from_slice(&asked.request.body()).unwrap();
    assert_eq!(
        request["params"].as_object_mut().unwrap().remove("accepts"),
        Some(json!([
            "flow.growth_text",
            "flow.template_text",
            "package.changelog"
        ]))
    );
    let recorded: Value = serde_json::from_str(recorded.as_str().unwrap()).unwrap();
    assert_eq!(request, recorded);
}

const TIDY: &str = "@example/flow-board-tidy";
const DAILY: &str = "@example/flow-daily";
const MAIL: &str = "@example/flow-mail";
const LINEAR: &str = "@example/plugin-linear";

/// The recorded list: four packages the service takes only together, under
/// its own reply and request.
#[test]
fn the_recorded_list_is_reviewed_and_approved_whole() {
    let rows: Vec<Value> =
        serde_json::from_str(fixture!("catalog-review-v2/multi-update-direct.json")).unwrap();
    let row = |case: &str| rows.iter().find(|row| row["case"] == case).unwrap();
    let packages = [
        "@example/persona-session",
        "@example/persona-session-chat",
        "@example/persona-session-code",
        "@example/persona-session-code-web",
    ];
    let mut bench = Bench::open(
        packages
            .iter()
            .map(|package| made(package, Said::PluginKept))
            .collect(),
    );
    let asked = bench.asked.take().unwrap();
    assert_recorded_prepare(&asked, &row("prepare")["request_bytes"]);
    let reply = serde_json::from_str(row("prepare")["reply_bytes"].as_str().unwrap()).unwrap();
    bench.answer_to(&asked, Ok(reply));
    assert!(bench.asked.is_none());
    let view = bench.view();
    assert_eq!(names(&view.rows), packages);
    assert_eq!(view.heading, "Update 4 packages?");
    assert!(bench.enabled());
    let (sent, _) = bench.press();
    let sent = sent.unwrap();
    let body = String::from_utf8(sent.request.body()).unwrap();
    assert_eq!(
        body.replace("key-1", "update-interlocked"),
        row("apply")["request_bytes"]
    );
}

/// The recorded review of two automations, of which one asks for a new web
/// address. Its access is described, so it opens ticked but waits until the
/// additional access is in view.
#[test]
fn a_recorded_automation_that_asks_for_more_waits_to_be_seen() {
    const KEEPS: &str = "@cortexkit/flow-board-tidy";
    const WIDER: &str = "@cortexkit/flow-remind-at";
    let rows: Vec<Value> =
        serde_json::from_str(fixture!("catalog-review-v2/multi-update-flows.json")).unwrap();
    let row = |case: &str| rows.iter().find(|row| row["case"] == case).unwrap();
    let mut bench = Bench::open(vec![made(KEEPS, Said::Same), made(WIDER, Said::Wider)]);
    let asked = bench.asked.take().unwrap();
    assert_recorded_prepare(&asked, &row("prepare")["request_bytes"]);
    let reply = serde_json::from_str(row("prepare")["reply_bytes"].as_str().unwrap()).unwrap();
    bench.answer_to(&asked, Ok(reply));
    assert!(bench.asked.is_none());
    assert!(!bench.enabled());
    assert_eq!(bench.press().0, Err(Held::NotShown));
    let view = bench.view();
    assert!(view.left.is_empty());
    assert_eq!(names(&view.rows), [WIDER, KEEPS]);
    assert!(view.rows.iter().all(|row| row.ticked == Some(true)));
    assert_eq!(view.permission.as_deref(), Some(SCROLL));
    bench.see(WIDER);
    assert!(bench.enabled());
    let (sent, gate) = bench.press();
    sent.unwrap();
    assert!(gate[0].target.contains(WIDER));
}

/// Four automations whose templates changed, as the service reviews them for
/// an app that reads what changed.
#[test]
fn recorded_changes_of_templates_are_said_in_their_rows() {
    let rows: Vec<Value> = serde_json::from_str(fixture!(
        "catalog-review-template-v1-pretag/flow-template-text.json"
    ))
    .unwrap();
    let row = |case: &str| rows.iter().find(|row| row["case"] == case).unwrap();
    let packages = [
        "@example/copy-limit",
        "@example/setting-limit",
        "@example/both-limits",
        "@example/longer-running",
    ];
    let made = packages.map(|package| Made {
        to: "2.0.0",
        ..made(package, Said::Wider)
    });
    let offers = packages.map(|package| Offer {
        to: "2.0.0".into(),
        ..offer(package)
    });
    let mut bench = Bench::open_for(made.into(), offers.into());
    let asked = bench.asked.take().unwrap();
    let mut request: Value = serde_json::from_slice(&asked.request.body()).unwrap();
    let accepts = request["params"]["accepts"].as_array_mut().unwrap();
    assert_eq!(accepts.pop(), Some(json!("package.changelog")));
    let recorded = row("prepare-with")["request_bytes"].as_str().unwrap();
    assert_eq!(request, serde_json::from_str::<Value>(recorded).unwrap());

    let reply = row("prepare-with")["reply_bytes"].as_str().unwrap();
    bench.answer_to(&asked, Ok(serde_json::from_str(reply).unwrap()));
    let view = bench.view();
    let lines = |package: &str| {
        let row = view.rows.iter().find(|row| row.package == package);
        row.unwrap().more.lines.join(" ")
    };
    let setting = "The setting \"Count\" allows more than before.";
    let copies = "A Fonso can have up to 5 copies, before 2.";
    assert_eq!(lines(packages[0]), copies);
    assert_eq!(lines(packages[1]), setting);
    assert_eq!(lines(packages[2]), format!("{setting} {copies}"));
    assert_eq!(lines(packages[3]), "");
}

fn flow_growth<'a>(review: &'a mut Value, package: &str) -> &'a mut Value {
    let facts = review["result"]["sections"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|section| section["module_id"] == "basal")
        .unwrap();
    let fact = facts["facts"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|fact| fact["package"] == package)
        .unwrap();
    &mut fact["flow"]["update"]["access"]["growth"]
}

#[test]
fn a_flow_with_partly_unspoken_growth_is_never_in_the_update() {
    let mut bench = Bench::open(vec![made(TIDY, Said::Same), made(DAILY, Said::Wider)]);
    let mut review = bench.review();
    flow_growth(&mut review, DAILY)
        .as_array_mut()
        .unwrap()
        .push(json!({
            "kind": "unfamiliar_permission", "item": "text"
        }));
    bench.answer(Ok(review));
    let (sent, gate) = bench.press();
    assert_eq!(sent, Err(Held::NotShown));
    assert!(gate.is_empty());
    assert_eq!(bench.asked_for(), [TIDY]);
    bench.settle();
    assert_eq!(names(&bench.view().rows), [TIDY]);
    assert_eq!(bench.view().left[0].row.package, DAILY);
    assert!(!bench.press().1[0].target.contains(DAILY));
}

#[test]
fn template_growth_uses_the_service_sentence_then_publisher_notes_then_generic_words() {
    let fixture: Value = serde_json::from_str(fixture!(
        "catalog-flow-update-access-v1.1/spend-events-templates.json"
    ))
    .unwrap();
    let mut template =
        fixture["card_facts"]["@example/shipment-reminder"]["update"]["growth"][2].clone();
    template["item"] = json!("schedule");
    for (text, has_notes, expected) in [
        (
            Some("New watches can run until you stop them"),
            true,
            vec!["New watches can run until you stop them."],
        ),
        (
            None,
            true,
            vec![
                "New watches can run for longer.",
                "Old watches keep their end dates.",
            ],
        ),
        (
            Some("Invalid\u{200b}"),
            true,
            vec![
                "New watches can run for longer.",
                "Old watches keep their end dates.",
            ],
        ),
        (None, false, vec!["The automation template changed."]),
    ] {
        let mut bench = Bench::open(vec![made(DAILY, Said::Wider)]);
        let mut review = bench.review();
        let mut growth = template.clone();
        if let Some(text) = text {
            growth["text"] = json!(text);
        }
        *flow_growth(&mut review, DAILY) = json!([growth]);
        if has_notes {
            review["result"]["packages"][0]["changelog"] = json!({
                "source": "publisher", "earlier_missing": false, "entries": [
                    {"version": "1.0.1", "changes": ["New watches can run for longer", "Old watches keep their end dates."]}
                ]
            });
        }
        bench.answer(Ok(review));
        let view = bench.view();
        assert!(view.left.is_empty(), "{:?}", view.left);
        assert_eq!(view.rows[0].more.lines, expected);
    }
}

#[test]
fn different_flow_growth_cannot_use_an_approval_drawn_before_the_change() {
    let mut bench = Bench::settled(vec![made(TIDY, Said::Same), made(DAILY, Said::Wider)]);
    bench.see(DAILY);
    let drawn = bench.dialog.drawn(&bench.attempts, &bench.now());
    assert!(drawn.ready());
    bench.asked = bench.dialog.begin();
    let mut review = bench.review();
    *flow_growth(&mut review, DAILY) = json!([{"kind": "template_changed", "item": "template"}]);
    bench.answer(Ok(review));
    assert_eq!(bench.asked_for(), [TIDY]);
    let (sent, gate) = bench.press_drawn(&drawn);
    assert_eq!(sent, Err(Held::Stale));
    assert!(gate.is_empty());
    let view = bench.view();
    assert_eq!(
        view.rows[0].more.lines,
        ["The automation template changed."]
    );
    assert!(view.rows[0].changed && view.rows[0].needs_sight);
    assert_eq!(view.rows[0].ticked, Some(false));
    assert_eq!(view.rows[1].ticked, Some(true));
}

#[test]
fn every_ticked_summary_needs_sight_but_the_empty_set_cannot_be_approved() {
    let mut bench = Bench::settled(vec![made(TIDY, Said::Wider), made(DAILY, Said::Wider)]);
    bench.see(DAILY);
    assert!(
        !bench.enabled(),
        "seeing the last row doesn't count for the first"
    );
    bench.tick(TIDY);
    bench.settle();
    let view = bench.view();
    assert!(view.confirm.as_ref().unwrap().enabled);
    assert_eq!(
        view.permission.as_deref(),
        Some("With Update 1, you allow what’s marked “Can do more”.")
    );
    assert!(bench.dialog.toggle(DAILY).is_none());
    let view = bench.view();
    assert!(view.permission.is_none());
    assert_eq!(view.confirm.unwrap().words, "Update 0");
    assert!(!bench.enabled());
    assert_eq!(bench.press().0, Err(Held::NotShown));
}

/// The first frame says how many are checked, in the page's order, at most
/// sixteen, and how many are left for later.
#[test]
fn it_opens_checking_at_most_sixteen_in_the_pages_order() {
    let all: Vec<String> = (0..20).map(|n| format!("@example/flow-{n:02}")).collect();
    let offers: Vec<Offer> = all.iter().map(|name| offer(name)).collect();
    let (dialog, asked) = Updates::open(ROUTE, ID, offers, &Attempts::default());
    let body: Value = serde_json::from_slice(&asked.unwrap().request.body()).unwrap();
    let list = body["params"]["change"]["update"].as_array().unwrap();
    let asked: Vec<&str> = list
        .iter()
        .map(|one| one["name"].as_str().unwrap())
        .collect();
    assert_eq!(asked, all[..16]);
    assert!(body["params"].get("replaces").is_none());
    let bench = Bench::open(vec![made(TIDY, Said::Same)]);
    let view = dialog.view(&Attempts::default(), &bench.now(), Reading::Unread);
    assert_eq!(view.point.unwrap().label, "Checking 16 updates\u{2026}");
    assert_eq!(
        view.last.as_deref(),
        Some("4 more can be updated after these.")
    );
    assert!(!view.confirm.unwrap().enabled);
}

/// Each package lands where the rules of a single review put it.
#[test]
fn each_package_is_judged_as_its_own_review_judges_it() {
    let cases = [
        (Said::Same, None),
        (Said::PluginKept, None),
        (Said::Skill, None),
        (
            Said::Erases,
            Some("Update is unavailable because an automation would erase saved data."),
        ),
        (
            Said::Unsaid,
            Some(crate::panes::catalog::review::ACCESS_UNCHECKED),
        ),
        (Said::Choice, Some("Needs your choice")),
        (Said::PluginSignIn, Some(present::NEW_SIGN_IN)),
    ];
    for (said, reason) in cases {
        let bench = Bench::settled(vec![made(TIDY, Said::Same), made(MAIL, said)]);
        let view = bench.view();
        assert!(
            view.rows.iter().all(|row| row.more.lines.is_empty()),
            "{said:?}"
        );
        match reason {
            None => {
                assert_eq!(names(&view.rows), [TIDY, MAIL], "{said:?}");
                assert_eq!(bench.reviews, 1);
            }
            Some(reason) => {
                assert_eq!(left(&view), [(MAIL, reason)], "{said:?}");
                assert_eq!(names(&view.rows), [TIDY], "{said:?}");
                assert_eq!(view.confirm.unwrap().words, "Update all 1");
            }
        }
        assert!(bench.enabled(), "{said:?}");
    }
}

/// Removing even an ordinary package keeps the row in place but excludes it
/// from the reviewed set and the operation sent to the input gate.
#[test]
fn a_package_that_asks_for_more_is_approved_only_when_ticked() {
    let mut bench = Bench::settled(vec![
        made(TIDY, Said::Same),
        made(LINEAR, Said::PluginActions),
        made(DAILY, Said::Same),
    ]);
    let view = bench.view();
    assert_eq!(names(&view.rows), [LINEAR, TIDY, DAILY]);
    assert_eq!(view.rows[0].ticked, Some(true));
    assert_eq!(
        view.rows[0].more.lines,
        ["New: Send mail.", "Changed: Send issue searches."]
    );
    assert!(view.rows[0].more.allow_again);
    let changes = present::access_changes(view.rows[0].shown.as_deref().unwrap(), LINEAR);
    assert_eq!(changes[0].plugin.groups[0].rows.len(), 3);
    assert_eq!(view.confirm.unwrap().words, "Update all 3");

    bench.tick(TIDY);
    assert_eq!(bench.asked_for(), [LINEAR, DAILY]);
    let view = bench.view();
    assert_eq!(names(&view.rows), [LINEAR, TIDY, DAILY]);
    assert_eq!(view.rows[1].ticked, Some(false));
    assert_eq!(view.busy.as_deref(), Some("Checking 2 updates…"));
    assert_eq!(view.confirm.unwrap().words, "Update 2");
    assert!(!bench.enabled());
    assert_eq!(bench.press().0, Err(Held::NotShown));
    bench.settle();
    bench.see(LINEAR);
    assert!(bench.enabled());
    let (sent, gate) = bench.press();
    sent.unwrap();
    assert!(gate[0].target.contains(LINEAR));
    assert!(!gate[0].target.contains(TIDY));
}

/// The review of the new set says something else about the ticked package
/// than what the person read beside its box: the tick doesn't stand for it.
#[test]
fn a_tick_does_not_carry_over_to_other_changes() {
    let mut bench = Bench::settled(vec![
        made(TIDY, Said::Same),
        made(LINEAR, Said::PluginActions),
    ]);
    bench.see(LINEAR);
    let drawn = bench.dialog.drawn(&bench.attempts, &bench.now());
    assert!(drawn.ready());
    bench.asked = bench.dialog.begin();
    let mut review = bench.review();
    let facts = review["result"]["sections"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|section| section["module_id"] == "plexus")
        .unwrap();
    let rows = facts["facts"][0]["update"]["rows"].as_array_mut().unwrap();
    rows.last_mut().unwrap()["label"] = json!("delete_mail");
    bench.answer(Ok(review));
    assert_eq!(bench.asked_for(), [TIDY]);
    let view = bench.view();
    assert_eq!(view.rows[0].ticked, Some(false));
    assert!(view.rows[0].changed);
    assert_eq!(view.rows[1].ticked, Some(true));
    assert!(bench.press_drawn(&drawn).1.is_empty());
    let rows = &present::access_changes(view.rows[0].shown.as_deref().unwrap(), LINEAR)[0]
        .plugin
        .groups[0]
        .rows;
    let last = rows.last().unwrap();
    assert_eq!(
        (last.title.as_str(), last.exact.as_deref()),
        ("Send mail", Some("delete_mail"))
    );
    bench.settle();
    assert_eq!(bench.view().confirm.unwrap().words, "Update 1");
}

/// A package that asked for nothing when it was checked asks for more in
/// the review that would be approved: it moves on top, unticked.
#[test]
fn a_package_that_comes_to_ask_for_more_leaves_the_set() {
    let mut bench = Bench::settled(vec![
        made(TIDY, Said::Same),
        made(LINEAR, Said::PluginKept),
        made(DAILY, Said::PluginActions),
    ]);
    assert_eq!(names(&bench.view().rows), [DAILY, TIDY, LINEAR]);
    bench.all[1].said = Said::PluginActions;
    bench.tick(DAILY);
    let review = bench.review();
    bench.answer(Ok(review));
    assert_eq!(bench.asked_for(), [TIDY]);
    bench.settle();
    let (sent, gate) = bench.press();
    sent.unwrap();
    assert!(!gate[0].target.contains(LINEAR));
    assert!(!gate[0].target.contains(DAILY));
}

/// The approved review holds exactly the packages shown: another set,
/// another version, or a package without its archives is never approved.
#[test]
fn a_review_of_another_set_is_never_approved() {
    type Edit = fn(&mut Value);
    let edits: [(&str, Edit); 6] = [
        ("one more in the change", |r| {
            let extra = json!({"name": "@example/other", "version": "1.0.1"});
            r["change"]["update"].as_array_mut().unwrap().push(extra);
        }),
        ("one fewer in the change", |r| {
            r["change"]["update"].as_array_mut().unwrap().pop();
        }),
        ("one named twice", |r| {
            let first = r["change"]["update"][0].clone();
            r["change"]["update"][1] = first;
        }),
        ("another version in the change", |r| {
            r["change"]["update"][1]["version"] = json!("9.0.0");
        }),
        ("another version in its row", |r| {
            r["packages"][1]["version"] = json!("9.0.0");
        }),
        ("no archives", |r| {
            r["update"]["rows"].as_array_mut().unwrap().pop();
        }),
    ];
    for (what, edit) in edits {
        let mut bench = Bench::open(vec![made(TIDY, Said::Same), made(LINEAR, Said::PluginKept)]);
        let mut review = bench.review();
        edit(&mut review["result"]);
        bench.answer(Ok(review));
        assert!(!bench.enabled(), "{what}");
        assert_eq!(bench.press().0, Err(Held::NotShown), "{what}");
        assert!(bench.asked.is_some(), "{what}: nothing more was tried");
    }
}

/// A package the resolver brings in is shown with the one that brings it.
/// One the person left out can't come back in that way.
#[test]
fn a_package_brought_in_is_shown_and_a_left_out_one_holds_its_parent() {
    let skill = Made {
        package: "@example/hello-skill",
        from: "1.0.0",
        to: "2.0.0",
        said: Said::Skill,
        parents: &[TIDY],
    };
    let mut bench = Bench::open(vec![made(TIDY, Said::Same), made(DAILY, Said::Same)]);
    bench.reviews = 1;
    let review = sample::review("review-1", &bench.all, &[skill]);
    bench.answer(Ok(review));
    let view = bench.view();
    assert!(bench.enabled());
    assert_eq!(
        view.rows[0]
            .brought
            .iter()
            .map(|one| one.line(None))
            .collect::<Vec<_>>(),
        [
            "Skill \u{b7} @example/hello-skill 2.0.0 \u{b7} Will update from 1.0.0 \u{b7} Not published by CortexKit"
        ]
    );
    let brought = &view.rows[0].brought[0];
    assert_eq!(
        brought.line(Some("Hello skill")),
        "Skill \u{b7} Hello skill \u{b7} @example 2.0.0 \u{b7} Will update from 1.0.0 \u{b7} Not published by \
         CortexKit"
    );
    assert_eq!(
        brought.exact(Some("Hello skill")).as_deref(),
        Some("@example/hello-skill")
    );
    assert!(view.rows[1].brought.is_empty());

    // The unticked plugin comes back as something the flow brings.
    let mut bench = Bench::open(vec![
        made(TIDY, Said::Same),
        made(LINEAR, Said::PluginActions),
        made(DAILY, Said::Same),
    ]);
    let review = bench.review();
    bench.answer(Ok(review));
    bench.tick(LINEAR);
    assert_eq!(bench.asked_for(), [TIDY, DAILY]);
    let back = Made {
        parents: &[TIDY],
        ..bench.all[1]
    };
    let review = sample::review("review-2", &[bench.all[0], bench.all[2]], &[back]);
    bench.answer(Ok(review));
    assert_eq!(bench.asked_for(), [DAILY]);
    bench.settle();
    let view = bench.view();
    assert_eq!(
        left(&view),
        [(TIDY, crate::panes::catalog::review::NOT_CHECKED)]
    );
    assert_eq!(names(&view.rows), [LINEAR, DAILY]);
}

/// The answer to a review of an earlier set is dropped, whichever comes
/// first, so what can be approved is always the review of the set shown.
#[test]
fn an_answer_for_an_older_set_is_dropped() {
    let mut bench = Bench::settled(vec![
        made(TIDY, Said::Same),
        made(LINEAR, Said::PluginActions),
    ]);
    bench.asked = bench.dialog.begin();
    let with = bench.asked.clone().unwrap();
    let with_review = bench.review();
    bench.tick(LINEAR);
    assert_eq!(bench.asked_for(), [TIDY]);
    bench.answer_to(&with, Ok(with_review));
    assert!(!bench.enabled(), "an older answer was taken");
    assert!(
        bench.view().busy.is_some(),
        "an older answer ended the wait for the new one"
    );
    bench.settle();
    let (sent, gate) = bench.press();
    sent.unwrap();
    assert!(!gate[0].target.contains(LINEAR));
}

/// A new review names the one it replaces only when it is of the very same
/// set: the service takes a replacement for no other change.
#[test]
fn only_a_review_of_the_same_set_names_the_one_it_replaces() {
    let mut bench = Bench::settled(vec![
        made(TIDY, Said::Same),
        made(LINEAR, Said::PluginActions),
    ]);
    bench.tick(LINEAR);
    assert!(bench.body()["params"].get("replaces").is_none());
    bench.settle();
    let (sent, _) = bench.press();
    let key = sent.unwrap().key;
    bench.attempts.apply_answered(
        &key,
        apply_reply(Err(refusal("operator_declined", Value::Null))),
    );
    bench.poll();
    assert_eq!(
        bench.body()["params"]["replaces"],
        json!(format!("review-{}", bench.reviews))
    );
    // One the service won't replace any more is asked for without it.
    bench.answer(Err(refusal("review_expired", Value::Null)));
    assert!(bench.body()["params"].get("replaces").is_none());
}

/// The service refuses the whole list for one package: the one it names is
/// left out and the rest asked for again, five times at most.
#[test]
fn a_named_package_is_left_out_and_five_rounds_are_the_most() {
    let all: Vec<Made<'static>> = [
        "@example/flow-a",
        "@example/flow-b",
        "@example/flow-c",
        "@example/flow-d",
        "@example/flow-e",
        "@example/flow-f",
        "@example/flow-g",
        "@example/flow-h",
    ]
    .into_iter()
    .map(|package| made(package, Said::Same))
    .collect();
    let mut bench = Bench::open(all.clone());
    for (round, gone) in all[..5].iter().enumerate() {
        assert_eq!(bench.asked_for().len(), 8 - round);
        bench.answer(Err(refusal(
            "no_matching_version",
            json!({"code": "no_matching_version", "package": gone.package}),
        )));
    }
    assert_eq!(bench.asked_for().len(), 3);
    bench.answer(Err(refusal(
        "no_matching_version",
        json!({"package": all[5].package}),
    )));
    assert!(bench.asked.is_none(), "a sixth round");
    let view = bench.view();
    assert_eq!(view.point.unwrap().label, APART);
    assert_eq!(view.left.len(), 8);
    assert!(view.rows.is_empty());
    assert!(!view.confirm.unwrap().enabled);

    // One round, then a review that stands.
    let mut bench = Bench::open(all[..3].to_vec());
    bench.answer(Err(refusal(
        "not_a_root",
        json!({"package": all[1].package}),
    )));
    bench.settle();
    let view = bench.view();
    assert_eq!(names(&view.rows), [all[0].package, all[2].package]);
    assert_eq!(view.left[0].row.package, all[1].package);
    assert!(bench.enabled());
}

/// A conflict names the package both sides want, which may not be in the
/// list, and who asked for it: then that one is left out.
#[test]
fn a_conflict_leaves_out_the_one_that_asked() {
    let mut bench = Bench::open(vec![made(TIDY, Said::Same), made(DAILY, Said::Same)]);
    bench.answer(Err(refusal(
        "pin_conflict",
        json!({"package": "@example/shared", "pinned_version": "1.0.0", "range": "^1.0.1",
            "requested_by": format!("{DAILY}@1.0.1")}),
    )));
    assert_eq!(bench.asked_for(), [TIDY]);
}

/// A refusal about none of the list is narrowed down by halves, and the
/// review approved in the end is still one of everything that went through.
#[test]
fn a_refusal_that_names_nobody_is_narrowed_down() {
    let names_of = |n: usize| -> Vec<Made<'static>> {
        const ALL: [&str; 10] = [
            "@example/flow-0",
            "@example/flow-1",
            "@example/flow-2",
            "@example/flow-3",
            "@example/flow-4",
            "@example/flow-5",
            "@example/flow-6",
            "@example/flow-7",
            "@example/flow-8",
            "@example/flow-9",
        ];
        ALL[..n].iter().map(|name| made(name, Said::Same)).collect()
    };
    for bad in 0..10 {
        let mut bench = Bench::open(names_of(10));
        let culprit = bench.all[bad].package;
        let mut asked = 0;
        while bench.asked.is_some() {
            asked += 1;
            if bench.asked_for().iter().any(|name| name == culprit) {
                bench.answer(Err(refusal("kind_not_allowed", Value::Null)));
            } else {
                let review = bench.review();
                bench.answer(Ok(review));
            }
        }
        assert!(asked <= REVIEWS, "{asked} reviews");
        let view = bench.view();
        assert_eq!(view.rows.len(), 9, "without {culprit}");
        assert_eq!(view.left[0].row.package, culprit);
        assert!(bench.enabled(), "without {culprit}");
    }
    // Everything is refused: eight reviews, then the sentence.
    let mut bench = Bench::open(names_of(10));
    let mut asked = 0;
    while bench.asked.is_some() {
        asked += 1;
        bench.answer(Err(refusal("kind_not_allowed", Value::Null)));
    }
    assert_eq!(asked, REVIEWS);
    assert_eq!(bench.view().point.unwrap().label, APART);
}

/// A failed read is no package's fault: nothing is left out, and Try again
/// asks for the same list.
#[test]
fn a_failed_read_offers_try_again_and_leaves_nothing_out() {
    for error in [lost(), refusal("registry_timeout", Value::Null)] {
        let mut bench = Bench::open(vec![made(TIDY, Said::Same), made(DAILY, Said::Same)]);
        bench.answer(Err(error));
        assert!(bench.asked.is_none());
        let view = bench.view();
        let point = view.point.unwrap();
        assert_eq!(point.label, READ_FAILED);
        assert_eq!(point.act, Some(Act::TryAgain));
        assert!(view.left.is_empty());
        bench.asked = bench.dialog.again();
        assert_eq!(bench.asked_for(), [TIDY, DAILY]);
        bench.settle();
        assert!(bench.enabled());
    }
}

/// A fact missing for one package keeps that package out, and only that
/// one, exactly as it keeps a single update off.
#[test]
fn a_missing_fact_keeps_its_package_out() {
    type Edit = fn(&mut Value);
    let edits: [(&str, Edit); 3] = [
        ("no access comparison", |r| {
            let update = r["sections"][0]["facts"][1]["flow"]["update"]
                .as_object_mut()
                .unwrap();
            update.remove("access");
        }),
        ("no facts at all", |r| {
            r["sections"][0]["facts"].as_array_mut().unwrap().pop();
            r["sources"].as_array_mut().unwrap().pop();
        }),
        ("not checked by its module", |r| {
            r["complete"] = json!(false);
            r["incomplete"] = json!([{"package": DAILY, "version": "1.0.1",
                "module_id": "basal", "code": "consumer_unavailable"}]);
        }),
    ];
    for (what, edit) in edits {
        let mut bench = Bench::open(vec![made(TIDY, Said::Same), made(DAILY, Said::Same)]);
        let mut review = bench.review();
        edit(&mut review["result"]);
        bench.answer(Ok(review));
        assert!(bench.asked.is_some(), "{what}: it stayed in the set");
        assert_eq!(bench.asked_for(), [TIDY], "{what}");
        bench.settle();
        let view = bench.view();
        assert_eq!(names(&view.rows), [TIDY], "{what}");
        assert_eq!(view.left[0].row.package, DAILY, "{what}");
    }
}

/// One press is one operation at the gate, which names every package with
/// both its versions, and one apply; a second press sends nothing.
#[test]
fn one_press_sends_one_apply_under_one_operation() {
    let mut bench = Bench::settled(vec![made(TIDY, Said::Same), made(DAILY, Said::Same)]);
    let drawn = bench.dialog.drawn(&bench.attempts, &bench.now());
    let (sent, gate) = bench.press_drawn(&drawn);
    let sent = sent.unwrap();
    assert_eq!(sent.request.op(), Op::CatalogReviewApply);
    assert_eq!(gate.len(), 1);
    assert_eq!(gate[0].kind, "catalog.review_apply");
    assert_eq!(
        gate[0].target,
        format!("4:here7:updates24:{TIDY}5:1.0.05:1.0.119:{DAILY}5:1.0.05:1.0.1")
    );
    assert_eq!(gate[0].choice, "5:key-18:review-118:digest-of-review-1");
    let (again, gate) = bench.press_drawn(&drawn);
    assert_eq!(again, Err(Held::Stale));
    assert!(gate.is_empty());
}

/// What was drawn is what is approved: a press drawn before the list of
/// what's installed, the connection or the dialog changed sends nothing.
#[test]
fn a_press_on_what_no_longer_stands_sends_nothing() {
    type Change = fn(&mut Bench);
    let changes: [(&str, Change); 4] = [
        ("read again", |b| b.revision += 1),
        ("being read", |b| b.current = false),
        ("reconnected", |b| b.connection = Some(2)),
        ("another version installed", |b| {
            let mut rows = b.all.clone();
            rows[1].from = "0.9.0";
            b.installed = list(&rows);
        }),
    ];
    for (what, change) in changes {
        let mut bench = Bench::settled(vec![made(TIDY, Said::Same), made(DAILY, Said::Same)]);
        let drawn = bench.dialog.drawn(&bench.attempts, &bench.now());
        change(&mut bench);
        let (sent, gate) = bench.press_drawn(&drawn);
        assert!(sent.is_err(), "{what}");
        assert!(gate.is_empty(), "{what}: the gate was asked");
    }
}

/// A package updated or approved elsewhere meanwhile is left out, and the
/// rest is reviewed again.
#[test]
fn a_package_that_moved_on_meanwhile_is_left_out() {
    let mut bench = Bench::settled(vec![made(TIDY, Said::Same), made(DAILY, Said::Same)]);
    let mut rows = bench.all.clone();
    rows[1].from = "1.0.1";
    bench.installed = list(&rows);
    bench.revision += 1;
    bench.current = false;
    bench.poll();
    assert!(bench.asked.is_none(), "judged by a list being read again");
    bench.current = true;
    bench.poll();
    assert_eq!(bench.asked_for(), [TIDY]);
    bench.settle();
    assert_eq!(left(&bench.view()), [(DAILY, words::UNVERIFIED)]);
}

fn sent(all: Vec<Made<'static>>) -> (Bench, String) {
    let mut bench = Bench::settled(all);
    for row in bench.view().rows {
        if row.needs_sight {
            bench.see(&row.package);
        }
    }
    let key = bench.press().0.unwrap().key;
    (bench, key)
}

/// A lost answer is never sent again: the approval's own status decides, in
/// every dialog that shows one of its packages, also after this one closed.
#[test]
fn a_lost_answer_is_settled_by_its_status_alone() {
    use crate::panes::catalog::review::{Opened, Opening};
    let (mut bench, key) = sent(vec![made(TIDY, Said::Same), made(DAILY, Said::Same)]);
    let view = bench.view();
    assert_eq!(view.point.unwrap().label, words::SAVING);
    assert_eq!(view.close, words::CLOSE);
    assert_eq!(bench.dialog.escape(), Leave::Dismiss);
    bench
        .attempts
        .apply_answered(&key, apply_reply(Err(lost())));
    bench.poll();
    assert!(bench.asked.is_none());
    assert_eq!(bench.view().point.unwrap().act, Some(Act::CheckStatus));

    // The dialog was closed and opened again: the same approval, no review.
    let offers = vec![offer(DAILY), offer(MAIL)];
    let (again, asked) = Updates::open(ROUTE, 9, offers, &bench.attempts);
    assert!(asked.is_none());
    assert_eq!(again.attempt_key(), Some(key.as_str()));
    let shown = again.view(&bench.attempts, &bench.now(), Reading::Unread);
    assert_eq!(names(&shown.rows), [TIDY, DAILY]);

    // A single review of one of its packages shows that approval too.
    let opening = Opening {
        route: ROUTE.into(),
        operation: Operation::Update,
        package: DAILY.into(),
        version: "1.0.2".into(),
        id: 10,
    };
    let (single, asked) = Opened::open(opening, Noun::Flow, &bench.attempts);
    assert!(asked.is_none(), "a review beside an unsettled approval");
    assert_eq!(single.attempt_key(), Some(key.as_str()));
    assert_eq!(single.opening().version, "1.0.1");

    let status = again.check_status(&mut bench.attempts, None).unwrap();
    assert_eq!(status.request.op(), Op::CatalogReviewStatus);
    let applied = json!({"result": {"state": "applied", "generation": 4}});
    bench.attempts.status_answered(
        &key,
        status_reply(Ok(serde_json::to_vec(&applied).unwrap())),
    );
    assert!(bench.attempts.get(&key).unwrap().is_saved());
}

/// An update that never reached the service holds none of its packages once
/// the service started again: the dialog says that nothing was saved and
/// reviews the same updates afresh.
#[test]
fn updates_the_service_never_got_are_reviewed_afresh() {
    let start = |incarnation: &str| AttemptOrigin {
        connection: 1,
        epoch: 1,
        service: Some(ServiceContinuity {
            incarnation: incarnation.into(),
            watch: 1,
        }),
        computer: Some("studio-id".into()),
    };
    let mut bench = Bench::settled(vec![made(TIDY, Said::Same), made(DAILY, Said::Same)]);
    bench.origin = Some(start("first"));
    let key = bench.press().0.unwrap().key;
    bench
        .attempts
        .apply_answered(&key, apply_reply(Err(lost())));
    let unknown = || {
        let reply = json!({"result": {"state": "unknown"}});
        status_reply(Ok(serde_json::to_vec(&reply).unwrap()))
    };
    let first = start("first");
    assert!(
        bench
            .dialog
            .check_status(&mut bench.attempts, Some(&first))
            .is_some()
    );
    assert!(bench.attempts.status_answered(&key, unknown()));
    assert!(bench.attempts.get(&key).unwrap().state.unresolved());

    let second = start("second");
    assert!(
        bench
            .dialog
            .check_status(&mut bench.attempts, Some(&second))
            .is_some()
    );
    assert!(bench.attempts.status_answered(&key, unknown()));
    assert!(!bench.attempts.get(&key).unwrap().state.unresolved());
    bench.poll();
    assert_eq!(
        bench.asked_for(),
        [TIDY, DAILY],
        "a new review is asked for"
    );
    assert_eq!(
        bench.view().notice.unwrap().words,
        "Your choice wasn\u{2019}t saved."
    );
}

/// While one package's own approval hasn't ended, it isn't part of the
/// update.
#[test]
fn a_package_being_approved_on_its_own_is_left_out() {
    let (bench, _) = sent(vec![made(TIDY, Said::Same)]);
    let mut single = bench.attempts.get("key-1").unwrap().clone();
    single.moved.clear();
    let mut attempts = Attempts::default();
    assert!(attempts.bind(single));
    let offers = vec![offer(TIDY), offer(DAILY)];
    let (dialog, asked) = Updates::open(ROUTE, ID, offers, &attempts);
    let body: Value = serde_json::from_slice(&asked.unwrap().request.body()).unwrap();
    assert_eq!(body["params"]["change"]["update"]["name"], DAILY);
    assert!(dialog.attempt_key().is_none());
}

/// Once saved, each row says what this computer's own list says of it.
#[test]
fn a_saved_update_marks_each_row_from_this_computers_list() {
    let (mut bench, key) = sent(vec![made(TIDY, Said::Same), made(DAILY, Said::Same)]);
    let applied = json!({"result": {"state": "applied", "generation": 4,
        "pin_digest": "8c7188af850905d2b4d4b188fa6876434032fee9a7e0a195c01c3adf28b362cf"}});
    bench
        .attempts
        .apply_answered(&key, apply_reply(Ok(serde_json::to_vec(&applied).unwrap())));
    bench.poll();
    let rows = json!({"result": {"packages": [
        {"kind": "flow", "name": TIDY, "version": "1.0.1", "origin": "catalog",
            "pinned": true, "here": "active"},
        {"kind": "flow", "name": DAILY, "version": "1.0.1", "origin": "catalog",
            "pinned": true, "here": "waiting", "waiting_for": []},
    ]}});
    let here = wire::readiness(&serde_json::to_vec(&rows).unwrap()).unwrap();
    let view = bench
        .dialog
        .view(&bench.attempts, &bench.now(), Reading::Rows(&here));
    let marks: Vec<_> = view.rows.iter().map(|row| row.mark).collect();
    assert_eq!(marks, [Some(UPDATED), Some(UPDATING)]);
    assert_eq!(view.last.as_deref(), Some(OTHERS));
    assert_eq!(view.close, words::DONE);
    assert!(view.confirm.is_none() && view.point.is_none());
}

/// A decline or a confirmation nobody answered says so in one line, and the
/// button is back once a new review is there, under another key.
#[test]
fn a_declined_update_says_so_and_can_be_pressed_again() {
    let cases = [
        (
            refusal("operator_declined", Value::Null),
            "Verifying it\u{2019}s you didn\u{2019}t complete on this computer.",
        ),
        (
            refusal(
                "operator_presence_unavailable",
                json!({"reason": "timeout"}),
            ),
            "Verifying it\u{2019}s you took too long.",
        ),
        (
            refusal("operator_presence_unavailable", Value::Null),
            "This computer couldn\u{2019}t ask you to verify it\u{2019}s you.",
        ),
    ];
    for (error, line) in cases {
        let (mut bench, key) = sent(vec![
            made(TIDY, Said::Same),
            made(LINEAR, Said::PluginActions),
        ]);
        bench.attempts.apply_answered(&key, apply_reply(Err(error)));
        bench.poll();
        assert_eq!(
            bench.view().notice.map(|notice| notice.words).as_deref(),
            Some(line)
        );
        assert!(!bench.enabled());
        bench.settle();
        assert_eq!(
            bench.view().notice.map(|notice| notice.words).as_deref(),
            Some(line)
        );
        assert!(bench.enabled());
        let next = bench.press().0.unwrap();
        assert_ne!(next.key, key);
    }
}

/// A computer that has no way to ask says what helps, in the service's own
/// words. A question nobody answered is no fault of the computer's setup.
#[test]
fn updates_that_no_computer_can_confirm_say_what_helps() {
    let described: Value = serde_json::from_slice(include_bytes!(
        "../../../../../../../fixtures/server-describe-operator-prompt-v1/setup-required.json"
    ))
    .unwrap();
    let prompt = serde_json::from_value(described["operator_prompt"].clone()).unwrap();
    for (detail, line) in [
        (
            Value::Null,
            "This computer couldn\u{2019}t ask you to verify it\u{2019}s you. CortexKit can't ask whether it's you yet. Set it up with `ck setup operator-prompt`. It needs your administrator password once.",
        ),
        (
            json!({"reason": "timeout"}),
            "Verifying it\u{2019}s you took too long.",
        ),
    ] {
        let (mut bench, key) = sent(vec![made(TIDY, Said::Same), made(DAILY, Said::Same)]);
        let error = refusal("operator_presence_unavailable", detail);
        bench.attempts.apply_answered(&key, apply_reply(Err(error)));
        // Before the next poll step the refusal is read from the approval,
        // and after it from the dialog.
        for polled in [false, true] {
            if polled {
                bench.poll();
            }
            let mut view = bench.view();
            view.use_operator_prompt(Some(&prompt));
            assert_eq!(view.notice.unwrap().words, line, "{polled}");
        }
        let mut view = bench.view();
        view.use_operator_prompt(None);
        assert!(line.starts_with(&view.notice.unwrap().words));
    }
}

/// An approval that never left goes out at the next press, under its own
/// key, since nothing can have been saved under it.
#[test]
fn an_approval_that_never_left_is_pressed_again() {
    let (mut bench, key) = sent(vec![made(TIDY, Said::Same), made(DAILY, Said::Same)]);
    bench
        .attempts
        .apply_answered(&key, apply_reply(Err(never_left())));
    bench.poll();
    let view = bench.view();
    assert_eq!(
        view.notice.as_ref().map(|notice| notice.words.as_str()),
        Some("Nothing was updated. Check your connection.")
    );
    assert!(bench.enabled());
    assert_eq!(bench.press().0.unwrap().key, key);
}

/// Another change's review, even of one package of the list, answers for
/// nothing here.
#[test]
fn another_changes_review_is_not_this_openings() {
    let mut bench = Bench::open(vec![made(TIDY, Said::Same), made(DAILY, Said::Same)]);
    let single = sample::review("review-1", &bench.all[..1], &[]);
    let Reply::Read(review) = updates_reply(
        Op::CatalogReviewPrepare,
        Ok(serde_json::to_vec(&single).unwrap()),
    )
    .0
    else {
        panic!("a review");
    };
    let chosen: Vec<PackageRef> = [TIDY, DAILY]
        .into_iter()
        .map(|package| PackageRef {
            package: package.into(),
            version: "1.0.1".into(),
        })
        .collect();
    let answered = Answered {
        route: ROUTE.into(),
        opening: ID,
    };
    let together = assess_together(ROUTE, ID, &answered, &chosen, &[], &review);
    assert!(
        together
            .whole
            .contains(&Blocker::NotThisOpening(Binding::Package))
    );
    assert!(!together.stands());
    bench.answer(Ok(single));
    assert!(!bench.enabled());
}
