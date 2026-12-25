//! A project's Settings page shows two sets of settings: the project
//! file's, and the person's own for that project. Each has a draft of its
//! own, and only one of the two may hold the page at a time: while one has
//! changes, values to fix, or a review, approval or required read under way,
//! nothing may be staged in the other, in any window. These tests go through
//! that in both directions with two windows on the page, and check that a
//! draft of another project or another module never waits for it.

use super::held_drafts::{branches, claim, waiting};
use super::*;
use editing::complete_add::{Add, Place, Refused};
use editing::latch::Opening;

const THERE: review::Owner = review::Owner(2);
/// A second module whose settings are declared just as the first's are.
const SECOND: &str = "second-module";

/// One of the two sets of settings a project's page shows.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Side {
    /// The project file's.
    File,
    /// The person's own for the project.
    Own,
}

impl Side {
    /// Each side with the other one.
    const EACH: [(Self, Self); 2] = [(Self::File, Self::Own), (Self::Own, Self::File)];

    fn key(self, module: &str, id: &str) -> DraftKey {
        match self {
            Self::File => DraftKey::new(module, Level::Project(id.into())),
            Self::Own => DraftKey::personal_project(module, id),
        }
    }

    /// A setting that holds a whole number of at least 1, saved or
    /// defaulted to 1.
    fn number(self, id: &str) -> String {
        match self {
            Self::File => "/limit".into(),
            Self::Own => format!("/maintenance/{id}/keep"),
        }
    }

    /// A setting that holds a list of words, with a page of its own.
    fn list(self, id: &str) -> String {
        match self {
            Self::File => "/items".into(),
            Self::Own => branches(id),
        }
    }

    /// The daemon's plan for setting project A's number to 7.
    fn plan(self) -> review::PlanAnswer {
        review::PlanAnswer::Plan(match self {
            Self::File => project_plan(MODULE, A),
            Self::Own => plan_with(|changeset| {
                changeset["fields"] = json!([{
                    "module_id": MODULE, "project_id": null, "path": self.number(A),
                    "old": {"kind": "value", "value": 1}, "old_source": "user",
                    "new": {"kind": "value", "value": 7}, "new_source": "user",
                    "apply": "live", "reasons": []
                }]);
            }),
        })
    }
}

/// The person's own file, with `number` saved as project A's own number.
fn holding(number: u64) -> Value {
    json!({"maintenance": {
        (A): {"enabled": false, "keep": number}, (B): {"enabled": false, "keep": 1}
    }})
}

/// `raw` with a number and a list beside the switch in each project's entry.
fn with_members(mut raw: Value) -> Value {
    let user_only = |mut field: Value| {
        field["x-ck-apply"] = json!("live");
        field["x-ck-layers"] = json!(["user"]);
        field
    };
    let members = raw.pointer_mut(MEMBERS).unwrap();
    members["keep"] = user_only(json!({"type": "integer", "minimum": 1}));
    members["branches"] = user_only(json!({
        "type": "array", "default": [], "items": user_only(json!({"type": "string"}))
    }));
    raw
}

/// Two windows on project A's page of the first module, with a number and a
/// list on both sides. Project B's page and the second module's page of
/// project A are read as well.
fn two_windows() -> (Driver, Data) {
    let (mut driver, mut data) = showing(A);
    let raw = with_members(data.settings.schemas[MODULE].as_ref().unwrap().raw.clone());
    for module in [MODULE, SECOND] {
        take_schema(
            &mut data,
            module.into(),
            Ok(declared(module, "both sides", &raw)),
        );
    }
    for (module, id) in [(MODULE, A), (MODULE, B), (SECOND, A)] {
        for (side, _) in Side::EACH {
            let read = levels::Reads::default()
                .begin(side.key(module, id), None, &[], 0)
                .unwrap();
            let (shown, above) = shows_of(&read, 1, &holding(1));
            Driver::sample_shows(&mut data, read.key(), shown, above);
        }
    }
    settle(&mut driver, &mut data, 1);
    (driver, data)
}

/// The next poll with both windows on project A's page.
fn polled_both(driver: &mut Driver, data: &mut Data) -> Sent {
    let windows = [HERE, THERE].map(|window| WindowDemand {
        key: Some(project_key(A)),
        searching: false,
        ..searching(window.0, false, Vec::new())
    });
    driver.poll(None, data, Demand::of(windows.into()));
    Sent::of(calls(driver))
}

/// Polls and answers until nothing is read again, with `number` saved as
/// project A's own. Nothing is planned or applied for it.
#[track_caller]
fn settle(driver: &mut Driver, data: &mut Data, number: u64) {
    for _ in 0..8 {
        let sent = polled_both(driver, data);
        assert!(sent.acts.is_empty(), "{:?}", sent.acts);
        if sent.registry > 0 {
            answer_registry(driver, data);
        }
        if sent.reads.is_empty() && sent.registry == 0 {
            return;
        }
        answer_all(data, &sent, 1, &holding(number));
    }
    panic!("the same settings are read over and over");
}

/// What one window drew of one side of a project's page: its number's
/// control, and its list's Add sheet, opened then if it could be.
struct Controls {
    side: Side,
    key: DraftKey,
    id: &'static str,
    display: review::PageDisplay,
    press: review::PagePress,
    sheet: Option<Opening>,
}

/// `side` of project A's page as window `window` draws it now.
fn drawn(data: &mut Data, window: review::Owner, side: Side) -> Controls {
    drawn_at(data, window, side, (MODULE, A), false)
}

/// `side` of project `id`'s page of `module` as `window` draws it now, or of
/// the page of that side's list when `list_page` is set, which a search
/// result can open directly.
fn drawn_at(
    data: &mut Data,
    window: review::Owner,
    side: Side,
    (module, id): (&'static str, &'static str),
    list_page: bool,
) -> Controls {
    use alfonso_core::panes::settings::Page;
    let key = side.key(module, id);
    let list = side.list(id);
    let display = review::PageDisplay {
        page: if list_page {
            Page::Values(module.into(), list.clone())
        } else {
            Page::Module(module.into())
        },
        ..display(window, id, false)
    };
    let press = page_press(data, &display, &key);
    let round = Driver::level_review(data).round(&key);
    let sheet = data
        .settings
        .open_add(round, &key, &list, Place::List(&list));
    Controls {
        side,
        key,
        id,
        display,
        press,
        sheet,
    }
}

impl Controls {
    /// The number is set to 7.
    fn set(&self, data: &mut Data) -> Option<bool> {
        page_edit(data, &self.display, &self.press, |forms| {
            forms.stage(&self.side.number(self.id), EditAction::Set(json!(7)))
        })
    }

    /// `text` is typed in the number's box.
    fn type_in(&self, data: &mut Data, text: &str) -> Option<bool> {
        page_edit(data, &self.display, &self.press, |forms| {
            forms.type_value(&self.side.number(self.id), text)
        })
    }

    /// Add is pressed in the sheet, as the window checks it: the sheet's own
    /// list first, then the page it was opened on.
    fn add(&self, data: &mut Data) -> Option<Result<String, Refused>> {
        let round = Driver::level_review(data).round(&self.key);
        if !data.settings.add_holds(self.sheet.as_ref()?, round) {
            return None;
        }
        let list = self.side.list(self.id);
        page_edit(data, &self.display, &self.press, |forms| {
            forms.complete_add(Add::Item {
                list: &list,
                value: Some(json!("stable")),
            })
        })
    }

    /// No press of these changes anything, whatever it is.
    #[track_caller]
    fn assert_spent(&self, data: &mut Data, what: &str) {
        let before = data.settings.drafts.clone();
        assert_eq!(self.set(data), None, "{what}: the control");
        assert_eq!(self.type_in(data, "9"), None, "{what}: the text box");
        assert_eq!(self.add(data), None, "{what}: the sheet");
        assert_eq!(data.settings.drafts, before, "{what}");
        assert_one_side_holds(data);
    }
}

/// The two sides of project `id`'s page never hold it at once.
#[track_caller]
fn assert_one_side_holds(data: &Data) {
    let review = Driver::level_review(data);
    for (module, id) in [(MODULE, A), (MODULE, B), (SECOND, A)] {
        let holds = |side: Side| {
            let other = if side == Side::File {
                Side::Own
            } else {
                Side::File
            };
            review.sibling_claims(&data.settings, &other.key(module, id))
        };
        assert!(!(holds(Side::File) && holds(Side::Own)), "{module} {id}");
    }
}

/// `side` holds project A's page: every press of the other side does
/// nothing, in either window and on any of its pages, those drawn `before`
/// it held the page as much as those drawn now, and the other side can't be
/// reviewed.
#[track_caller]
fn assert_holds(
    driver: &mut Driver,
    data: &mut Data,
    (side, other): (Side, Side),
    before: &[Controls],
    what: &str,
) {
    assert_eq!(claim(data, A), Some(side.key(MODULE, A)), "{what}");
    for controls in before {
        controls.assert_spent(data, &format!("{what}, drawn before"));
    }
    for window in [HERE, THERE] {
        for list_page in [false, true] {
            drawn_at(data, window, other, (MODULE, A), list_page)
                .assert_spent(data, &format!("{what}, drawn now in {window:?}"));
        }
        let key = other.key(MODULE, A);
        let held = data.settings.drafts.clone();
        driver.plan_level(None, data, &key, window);
        assert!(calls(driver).is_empty(), "{what}");
        assert_eq!(data.settings.drafts, held, "{what}");
    }
    assert!(
        data.settings.draft_forms(&other.key(MODULE, A)).is_none(),
        "{what}: no other way to edit it either"
    );
    assert_eq!(
        waiting(data, &other.key(MODULE, A)),
        Some(review::Waiting::Busy),
        "{what}"
    );
}

/// Discard pressed in window `window` for project A's draft of `side`.
fn discard_in(data: &mut Data, window: review::Owner, side: Side) -> bool {
    let level = &mut data.settings_reads.levels;
    let press = level
        .review
        .discard_press(&data.settings, &side.key(MODULE, A), window)
        .expect("there is a draft to discard");
    level
        .review
        .discard_pressed(&mut data.settings, &press, window)
}

/// The other side takes the page in window `window`: a press there edits,
/// and `side` waits from then on.
#[track_caller]
fn the_other_side_takes_the_page(
    data: &mut Data,
    window: review::Owner,
    (side, other): (Side, Side),
    what: &str,
) {
    assert_eq!(claim(data, A), None, "{what}");
    assert_eq!(drawn(data, window, other).set(data), Some(true), "{what}");
    assert_eq!(claim(data, A), Some(other.key(MODULE, A)), "{what}");
    for shown in [HERE, THERE] {
        drawn(data, shown, side).assert_spent(data, what);
    }
}

/// One side holds an edit, or only text that isn't a value yet, made in one
/// window. The other side can't be changed in either window until that is
/// discarded, from whichever window. What was drawn before then stays spent,
/// and a new press gives the page to the other side.
#[test]
fn an_edit_or_a_value_to_fix_holds_the_other_side_back_in_both_windows() {
    for sides in Side::EACH {
        for to_fix in [false, true] {
            for discarded_in in [HERE, THERE] {
                let (side, other) = sides;
                let what = format!("{side:?}, to fix: {to_fix}, given up in {discarded_in:?}");
                let (mut driver, mut data) = two_windows();
                let before = [HERE, THERE].map(|window| drawn(&mut data, window, other));
                let mine = drawn(&mut data, HERE, side);
                if to_fix {
                    assert_eq!(mine.type_in(&mut data, "many"), Some(true), "{what}");
                } else {
                    assert_eq!(mine.set(&mut data), Some(true), "{what}");
                }
                let draft = &data.settings.drafts[&side.key(MODULE, A)];
                assert_eq!(draft.held().is_empty(), to_fix, "{what}");
                assert_eq!(draft.issues().is_empty(), !to_fix, "{what}");
                assert_holds(&mut driver, &mut data, sides, &before, &what);
                let during = drawn(&mut data, THERE, other);
                assert!(polled_both(&mut driver, &mut data).acts.is_empty());
                assert_holds(&mut driver, &mut data, sides, &before, &what);

                assert!(discard_in(&mut data, discarded_in, side), "{what}");
                assert!(data.settings.drafts.is_empty(), "{what}");
                for old in before.iter().chain([&during]) {
                    old.assert_spent(&mut data, &format!("{what}, once discarded"));
                }
                the_other_side_takes_the_page(&mut data, THERE, sides, &what);
                assert_eq!(
                    edits(&data).keys().collect::<Vec<_>>(),
                    [&other.key(MODULE, A)]
                );
            }
        }
    }
}

/// A new declaration no longer has the setting a draft changed, so the draft
/// is left with nothing but the notice that says so. That holds no page: the
/// other side can be changed in either window and then holds it, and the
/// side with the notice waits as it would without one, keeping its notice.
#[test]
fn a_notice_that_a_change_was_dropped_holds_nothing_back() {
    for sides in Side::EACH {
        for window in [HERE, THERE] {
            let (side, other) = sides;
            let what = format!("{side:?} with a notice, pressed in {window:?}");
            let (mut driver, mut data) = two_windows();
            let mine = drawn(&mut data, HERE, side);
            assert_eq!(mine.set(&mut data), Some(true), "{what}");
            let mut raw = data.settings.schemas[MODULE].as_ref().unwrap().raw.clone();
            let (at, name) = match side {
                Side::File => ("/properties", "limit"),
                Side::Own => (MEMBERS, "keep"),
            };
            let members = raw.pointer_mut(at).unwrap().as_object_mut().unwrap();
            members.shift_remove(name).expect("it was declared");
            take_schema(
                &mut data,
                MODULE.into(),
                Ok(declared(MODULE, "one setting fewer", &raw)),
            );
            let noticed = |data: &Data| {
                let draft = &data.settings.drafts[&side.key(MODULE, A)];
                (draft.held().len(), draft.schema_notice())
            };
            assert_eq!(
                noticed(&data),
                (0, Some(words::schema_changes_dropped(1))),
                "{what}"
            );
            settle(&mut driver, &mut data, 1);
            the_other_side_takes_the_page(&mut data, window, sides, &what);
            assert_eq!(
                noticed(&data),
                (0, Some(words::schema_changes_dropped(1))),
                "{what}"
            );
            assert!(discard_in(&mut data, window, other), "{what}");
            assert_eq!(claim(&data, A), None, "{what}: the notice alone again");
            assert!(
                matches!(drawn(&mut data, window, side).add(&mut data), Some(Ok(_))),
                "{what}: its own side can still be changed"
            );
            assert_eq!(claim(&data, A), Some(side.key(MODULE, A)), "{what}");
            drawn(&mut data, window, other).assert_spent(&mut data, &what);
        }
    }
}

/// An Add sheet stands open in the second window. An edit the first window
/// makes on the other side of the same page ends it: its Add does nothing,
/// then or once that edit is discarded. An edit of project B, on the same
/// side or the other, leaves it.
#[test]
fn an_add_sheet_ends_once_the_other_window_changes_the_other_side() {
    for (side, other) in Side::EACH {
        for to_fix in [false, true] {
            let what = format!("a sheet on {side:?}, the other side to fix: {to_fix}");
            let (_, mut data) = two_windows();
            let open = drawn(&mut data, THERE, side);
            assert!(open.sheet.is_some(), "{what}");
            let rival = drawn(&mut data, HERE, other);
            let pressed = if to_fix {
                rival.type_in(&mut data, "many")
            } else {
                rival.set(&mut data)
            };
            assert_eq!(pressed, Some(true), "{what}");
            open.assert_spent(&mut data, &what);
            assert!(!data.settings.drafts.contains_key(&open.key), "{what}");
            assert!(discard_in(&mut data, HERE, other), "{what}");
            open.assert_spent(&mut data, &format!("{what}, now discarded"));
            assert!(data.settings.drafts.is_empty(), "{what}");
        }
        for elsewhere in [side, other] {
            let (_, mut data) = two_windows();
            let open = drawn(&mut data, THERE, side);
            let at_b = drawn_at(&mut data, HERE, elsewhere, (MODULE, B), false);
            assert_eq!(at_b.set(&mut data), Some(true));
            assert_eq!(
                open.add(&mut data),
                Some(Ok(format!("{}/0", side.list(A)))),
                "{side:?}, beside an edit of project B's {elsewhere:?}"
            );
        }
    }
}

/// How an approval ends.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Ending {
    Saved,
    Refused,
    /// Its answer is lost, so the file is read to learn what became of it.
    Lost,
    /// The file has changed since the review, so it is read again first.
    FileChanged,
}

/// Review pressed in the first window for project A's draft of `side`: its
/// plan, being made.
#[track_caller]
fn reviewed(driver: &mut Driver, data: &mut Data, side: Side) -> review::PlanId {
    driver.plan_level(None, data, &side.key(MODULE, A), HERE);
    let sent = Sent::of(calls(driver));
    let [Request::LevelPlan { id, edits, .. }] = sent.acts.as_slice() else {
        panic!("one plan, not {:?}", sent.acts);
    };
    let expected = match side {
        Side::File => json!([{"module_id": MODULE, "layer": "project", "project_id": A,
            "path": "/limit", "set": 7}]),
        Side::Own => json!([{"module_id": MODULE, "layer": "user",
            "path": side.number(A), "set": 7}]),
    };
    assert_eq!(serde_json::to_value(edits).unwrap(), expected);
    id.clone()
}

/// Whether the project file's draft and the person's own can both be left
/// alone for the whole of a review of one of them: from its first edit until
/// the approval is settled, the other side waits in both windows. Leaving
/// the review, while its plan is made or once it is shown, keeps the edit
/// and the page. A save gives the page back as soon as the file is read
/// again; every other ending keeps the draft, and the page with it, until it
/// is discarded.
#[test]
fn each_step_of_a_review_holds_the_other_side_back_until_it_is_settled() {
    for sides in Side::EACH {
        for ending in [
            Ending::Saved,
            Ending::Refused,
            Ending::Lost,
            Ending::FileChanged,
        ] {
            let (side, other) = sides;
            let mine = side.key(MODULE, A);
            let (mut driver, mut data) = two_windows();
            let old = [HERE, THERE].map(|window| drawn(&mut data, window, other));
            let holds = |driver: &mut Driver, data: &mut Data, step: &str| {
                let what = format!("{side:?}, {step}, {ending:?}");
                assert_holds(driver, data, sides, &old, &what);
                assert!(polled_both(driver, data).acts.is_empty(), "{what}");
                assert_holds(driver, data, sides, &old, &what);
            };
            assert_eq!(drawn(&mut data, HERE, side).set(&mut data), Some(true));
            let held = edits(&data);

            let plan = reviewed(&mut driver, &mut data, side);
            holds(&mut driver, &mut data, "its plan being made");
            assert!(data.settings_reads.levels.review.cancel(&plan));
            holds(&mut driver, &mut data, "left while its plan was made");
            take_level_plan(&mut data, &plan, side.plan());
            assert!(approval(&data, &mine).is_none(), "a review left behind");
            let plan = reviewed(&mut driver, &mut data, side);
            take_level_plan(&mut data, &plan, side.plan());
            assert!(approval(&data, &mine).is_some());
            holds(&mut driver, &mut data, "its review open");
            assert!(data.settings_reads.levels.review.cancel(&plan));
            holds(&mut driver, &mut data, "its review left");
            assert_eq!(edits(&data), held, "leaving a review keeps the draft");

            let plan = reviewed(&mut driver, &mut data, side);
            take_level_plan(&mut data, &plan, side.plan());
            let operation = approval(&data, &mine).expect("the plan of this edit");
            assert!(approve(&mut driver, &mut data, &plan, &operation));
            let requests = calls(&mut driver);
            let [Request::LevelApply { id: sent, .. }] = requests.as_slice() else {
                panic!("one approval, not {requests:?}");
            };
            assert_eq!(*sent.key(), mine);
            holds(&mut driver, &mut data, "its approval out");
            assert_eq!(edits(&data), held);

            take_level_apply(
                &mut data,
                sent,
                match ending {
                    Ending::Saved => review::ApplyAnswer::Applied,
                    Ending::Refused => review::ApplyAnswer::Refused("not saved".into()),
                    Ending::Lost => review::ApplyAnswer::Lost,
                    Ending::FileChanged => review::ApplyAnswer::BaseChanged,
                },
            );
            let what = format!("{side:?}, once {ending:?}");
            if ending == Ending::Saved {
                assert!(data.settings.drafts.is_empty(), "{what}");
                let saved = if side == Side::Own { 7 } else { 1 };
                settle(&mut driver, &mut data, saved);
                for controls in &old {
                    controls.assert_spent(&mut data, &what);
                }
                the_other_side_takes_the_page(&mut data, THERE, sides, &what);
                continue;
            }
            holds(&mut driver, &mut data, "answered");
            // What was asked for while the answer was awaited is asked for
            // again here, to be answered this time.
            let level = &mut data.settings_reads.levels;
            level.due.append(&mut level.reading);
            settle(&mut driver, &mut data, 1);
            if ending == Ending::FileChanged {
                take_watch(&mut data, WatchEvent::Resync(snapshot(&[])));
                answer_registry(&driver, &mut data);
                settle(&mut driver, &mut data, 1);
            }
            assert!(!Driver::level_review(&data).locked(&mine), "{what}");
            holds(&mut driver, &mut data, "read again");
            assert_eq!(edits(&data), held, "{what}");
            assert!(discard_in(&mut data, HERE, side), "{what}");
            the_other_side_takes_the_page(&mut data, THERE, sides, &what);
        }
    }
}

/// While one side holds project A's page of a module, from its first edit to
/// an approval nobody has answered, both sides of project B's page and of
/// project A's page of another module can be changed in the second window,
/// each taking its own page only.
#[test]
fn other_projects_and_other_modules_never_wait_for_the_page() {
    #[track_caller]
    fn others_go_on(data: &mut Data, held: DraftKey, what: &str) {
        for place in [(MODULE, B), (SECOND, A)] {
            let page = DraftKey::new(place.0, Level::Project(place.1.into()));
            for (side, other) in Side::EACH {
                let what = format!("{what}, beside {place:?} {side:?}");
                let rival = drawn_at(data, THERE, other, place, false);
                let controls = drawn_at(data, THERE, side, place, false);
                assert_eq!(controls.set(data), Some(true), "{what}");
                rival.assert_spent(data, &what);
                let review = Driver::level_review(data);
                assert_eq!(
                    review.page_claim(&data.settings, &page),
                    Some(controls.key.clone()),
                    "{what}"
                );
                assert_eq!(claim(data, A), Some(held.clone()), "{what}");
                let press = review
                    .discard_press(&data.settings, &controls.key, THERE)
                    .unwrap();
                assert!(
                    data.settings_reads.levels.review.discard_pressed(
                        &mut data.settings,
                        &press,
                        THERE
                    ),
                    "{what}"
                );
            }
        }
    }
    for (side, _) in Side::EACH {
        let mine = side.key(MODULE, A);
        let (mut driver, mut data) = two_windows();
        assert_eq!(drawn(&mut data, HERE, side).set(&mut data), Some(true));
        let held = edits(&data);
        others_go_on(&mut data, mine.clone(), "edited");
        let plan = reviewed(&mut driver, &mut data, side);
        others_go_on(&mut data, mine.clone(), "its plan being made");
        take_level_plan(&mut data, &plan, side.plan());
        others_go_on(&mut data, mine.clone(), "its review open");
        let operation = approval(&data, &mine).expect("still open");
        assert!(approve(&mut driver, &mut data, &plan, &operation));
        others_go_on(&mut data, mine.clone(), "its approval out");
        assert_eq!(edits(&data), held);
        assert!(matches!(
            calls(&mut driver).as_slice(),
            [Request::LevelApply { id, .. }] if *id.key() == mine
        ));
    }
}
