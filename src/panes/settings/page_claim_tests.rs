//! Atlas Web's Settings page shows two sets of settings, each with a draft
//! of its own: the project file's, and the person's own for the project.
//! While one of the two drafts holds a change, the other's settings wait, in
//! every window and on whichever page they are reached: from a row, a list's
//! own page or a search. Here two windows show the page, and what they draw
//! is pressed: the search box, switches, text boxes, Add sheets, the bar of
//! unsaved changes under the page (the foot), and the review's dialog.

use std::collections::BTreeSet;

use alfonso_core::panes::settings::editing::latch;
use alfonso_core::panes::settings::review::ApplyAnswer;
use alfonso_core::wire::settings::Status;

use super::super::edits::{SHEET_ADD, focus, sheet_name, sheet_ready, sheet_value, type_over};
use super::*;
use crate::source::settings_reads::take_level_apply;

/// A switch the project file can set, on the module's page: on by default.
const SWITCH: &str = "/memory/enabled";
/// A whole number it can set, there too.
const NUMBER: &str = "/memory/injection_budget_tokens";
/// A map it can set, with a page of its own.
const TOOLS: &str = "/protected_tools";
const SHEET_CANCEL: &str = "settings-add-cancel";

const OWN: &str = "1 unsaved change \u{b7} Context and Memory Manager \u{b7} your personal \
                   settings for Studio / Atlas Web";
const FILES: &str = "1 unsaved change \u{b7} Context and Memory Manager \u{b7} Studio / Atlas Web";

/// The project file's draft.
fn file() -> DraftKey {
    DraftKey::new(MODULE, Level::Project(ATLAS.into()))
}

fn file_edit(path: &str, action: EditAction) -> BTreeMap<DraftKey, Vec<Edit>> {
    BTreeMap::from([(file(), vec![file().edit(path.into(), action)])])
}

/// Where a setting of the project file is reached from a search: what is
/// typed, and the setting.
const FOUND: [(&str, &str); 2] = [("enable memory", SWITCH), ("protected tools", TOOLS)];

impl Bench {
    /// What follows is drawn and pressed in window `which`.
    fn turn_to(&mut self, which: Option<&'static str>) {
        self.rt.set_window_key(which);
        settle(&mut self.rt, 3);
    }

    /// Window `which` goes to `page`, and is the one drawn from then on.
    fn show(&mut self, which: Option<&'static str>, page: Page) {
        self.turn_to(which);
        self.go(move |s, tx| {
            let pane = pane_id(s);
            go(s, pane, page, tx);
        });
    }

    /// The control window `which` draws now for the project file's setting at
    /// `path`.
    fn file_control(&self, which: Option<&str>, path: &str) -> owned::Bound {
        let window = self.rt.state.windows.id_of(which);
        owned::Bound::new(&self.rt.state, window, &file(), path)
    }

    /// Presses `control` in window `which`. Says whether it edited.
    fn press_in(
        &mut self,
        which: Option<&str>,
        control: &owned::Bound,
        action: EditAction,
    ) -> bool {
        let window = self.rt.state.windows.id_of(which);
        let mut staged = false;
        self.rt
            .update(|s, _| staged = owned::act_stage(s, window, control, action));
        settle(&mut self.rt, 3);
        staged
    }

    /// The setting at `path` brought into sight in window `which`, which is
    /// the one drawn. Returns its control's key where it has a control.
    fn bring(&mut self, which: Option<&str>, path: &str) -> Option<String> {
        let state = &self.rt.state;
        let pane = pane_id(state);
        let row = crate::panes::settings::pages::pick_rows(state, state.windows.id_of(which))
            .iter()
            .position(|row| rules::depth::holds(row.path(), Some(path)));
        let control = fields::control_key(pane, path);
        for key in row
            .map(|at| pick_key(pane, at))
            .into_iter()
            .chain([control.clone()])
        {
            if rect_of(&self.rt, &key).is_some() {
                self.rt
                    .update(|_, tx| tx.scroll_into_view_in(scroll(pane, "page"), key));
                settle(&mut self.rt, 6);
            }
        }
        rect_of(&self.rt, &control).map(|_| control)
    }

    /// The control of the setting at `path`, pressed by pointer.
    #[track_caller]
    fn click_control(&mut self, which: Option<&str>, path: &str) {
        let control = self.bring(which, path);
        self.click(&control.unwrap_or_else(|| panic!("{path} has a control")));
    }

    /// Types `words` in window `which`'s search box and presses the match
    /// that leads to the setting at `path`.
    #[track_caller]
    fn search_to(&mut self, which: Option<&'static str>, (words, path): (&str, &str)) {
        self.turn_to(which);
        let pane = pane_id(&self.rt.state);
        type_over(&mut self.rt, &search_key(pane), words);
        self.answer_reads();
        let found = self.matches(which);
        let at = found
            .iter()
            .position(|found| found == path)
            .unwrap_or_else(|| panic!("{words} finds {path}, not only {found:?}"));
        self.click(&pick_key(pane, at));
        self.answer_reads();
        let own = views(&self.rt.state, which);
        assert!(own.search.is_empty(), "the match opened");
        let page = match path {
            TOOLS => Page::Values(MODULE.into(), path.into()),
            _ => Page::Module(MODULE.into()),
        };
        assert_eq!(own.page, page);
    }

    /// The settings window `which`'s search finds, by their place.
    fn matches(&self, which: Option<&str>) -> Vec<String> {
        let window = self.rt.state.windows.id_of(which);
        let (results, _) = search_page::results(&self.rt.state, window).expect("a search");
        let found = results.found.iter();
        found.map(|found| found.goal.anchor().path).collect()
    }

    /// Opens the Add sheet of the setting at `path`, whose own page the
    /// window drawn now shows, and types what it asks for: `name` as an
    /// entry's name, or as a list's new item.
    #[track_caller]
    fn fill_sheet(&mut self, which: Option<&str>, path: &str, name: &str) {
        self.click_control(which, path);
        let field = match path {
            TOOLS => sheet_name(&mut self.rt),
            _ => sheet_value(&mut self.rt, 0),
        };
        type_over(&mut self.rt, &field, name);
        assert!(sheet_ready(&self.rt), "Add can be pressed");
    }

    fn sheet_open(&self, which: Option<&str>) -> bool {
        let dialog = &*self.rt.state.windows.get(which).dialog;
        matches!(dialog, Some(crate::dialog::Dialog::SettingsAdd(_)))
    }

    /// The project file's setting at `path` waits in window `which`: it is
    /// shown with no control, and neither `held`, drawn earlier, nor one
    /// drawn now edits, whichever way it is staged. The foot offers `foot`'s
    /// draft.
    #[track_caller]
    fn assert_file_waits(&mut self, which: Option<&str>, path: &str, held: &owned::Bound) {
        let before = self.edits();
        assert_eq!(self.bring(which, path), None, "{path} has no control");
        let now = self.file_control(which, path);
        let value = || {
            EditAction::Set(if path == TOOLS {
                json!({})
            } else {
                json!(false)
            })
        };
        for control in [held, &now] {
            assert!(!self.press_in(which, control, value()), "{path}");
        }
        let window = self.rt.state.windows.id_of(which);
        self.rt
            .update(|s, _| super::stage(s, window, &file(), path, value()));
        assert_eq!(self.edits(), before, "{path}");
        assert_eq!(self.said(review::SUMMARY).as_deref(), Some(OWN));
        assert!(rect_of(&self.rt, review::REVIEW).is_some());
    }

    /// The person's own maintenance setting for Atlas Web waits in window
    /// `which`, which shows it: no control, no edit from `held` or from a
    /// control drawn now, and the foot offers the project file's draft.
    #[track_caller]
    fn assert_own_waits(&mut self, which: Option<&'static str>, held: &owned::Bound) {
        let before = self.edits();
        let path = maintenance(ATLAS);
        assert_eq!(self.bring(which, &path), None);
        assert!(!self.press_in(which, held, EditAction::Set(json!("off"))));
        assert!(!self.press_now(which, ATLAS, &path, EditAction::Set(json!("off"))));
        assert_eq!(self.edits(), before);
        assert_eq!(self.said(review::SUMMARY).as_deref(), Some(FILES));
        assert!(rect_of(&self.rt, review::REVIEW).is_some());
    }

    fn claim(&self) -> Option<DraftKey> {
        let data = &self.rt.state.data;
        Driver::level_review(data).page_claim(&data.settings, &file())
    }

    /// The first window hands the keyboard to the second and gets it back,
    /// and then stays in front long enough for a press to count.
    fn visit_the_other_window(&mut self) {
        for which in [Some(SECOND), FIRST] {
            self.rt.window_focus(false);
            self.rt.set_window_key(which);
            self.rt.window_focus(true);
            settle(&mut self.rt, 60);
            self.answer_reads();
        }
    }
}

/// The person's own settings hold the page through one window. A setting of
/// the project file found by a search, in that window or the other, opens
/// where it always does but can't be changed there; the foot under it offers
/// the draft that holds the page. Discard there frees it, for a new press
/// alone.
#[test]
fn page_claim_keeps_a_setting_found_by_search_waiting_until_the_other_draft_ends() {
    for which in [FIRST, Some(SECOND)] {
        for found in FOUND {
            let (_, path) = found;
            let mut bench = Bench::new();
            bench.open_second();
            let held = bench.file_control(which, path);
            bench.turn_off();
            let own = bench.edits();
            bench.search_to(which, found);
            bench.assert_file_waits(which, path, &held);
            assert_eq!(bench.claim(), Some(personal(ATLAS)));
            assert_eq!(bench.edits(), own);

            bench.click(review::DISCARD);
            assert!(bench.edits().is_empty(), "{which:?} {path}");
            assert_eq!(bench.claim(), None);
            let value = EditAction::Set(json!(false));
            assert!(!bench.press_in(which, &held, value.clone()));
            let changed = if path == TOOLS {
                bench.fill_sheet(which, path, "bash");
                bench.click(SHEET_ADD);
                file_edit("/protected_tools/bash", EditAction::Set(json!(1)))
            } else {
                bench.click_control(which, path);
                file_edit(path, value)
            };
            assert_eq!(bench.edits(), changed, "{which:?} {path}");
            assert_eq!(bench.claim(), Some(file()));
            assert!(bench.acts().is_empty(), "{:?}", bench.acts());
        }
    }
}

/// A setting of the project file, changed where a search opened it in one
/// window, holds the page. The person's own settings then wait in both
/// windows, on the module's page and on their list's own page, whose foot
/// offers the project file's draft; a search finds none of them. Discard on
/// the list's page frees them, for a new press alone.
#[test]
fn page_claim_of_a_setting_found_by_search_keeps_the_persons_own_waiting() {
    let list = member(ATLAS, "branches");
    for (which, other) in [(FIRST, Some(SECOND)), (Some(SECOND), FIRST)] {
        for found in FOUND {
            let mut bench = Bench::new();
            bench.open_second();
            let held = [FIRST, Some(SECOND)].map(|which| {
                let window = bench.rt.state.windows.id_of(which);
                owned::Bound::new(
                    &bench.rt.state,
                    window,
                    &personal(ATLAS),
                    &maintenance(ATLAS),
                )
            });
            let held_in = |which: Option<&str>| &held[usize::from(which.is_some())];
            bench.search_to(which, found);
            if found.1 == TOOLS {
                bench.fill_sheet(which, TOOLS, "bash");
                bench.click(SHEET_ADD);
            } else {
                bench.click_control(which, SWITCH);
            }
            let changed = bench.edits();
            assert_eq!(changed.keys().collect::<Vec<_>>(), [&file()]);
            for shown in [which, other] {
                bench.show(shown, Page::Module(MODULE.into()));
                bench.assert_own_waits(shown, held_in(shown));
            }
            let pane = pane_id(&bench.rt.state);
            type_over(&mut bench.rt, &search_key(pane), "nightly maintenance");
            bench.answer_reads();
            let matches = bench.matches(other);
            assert!(
                !matches.iter().any(|path| path.starts_with(MAP)),
                "{matches:?}"
            );
            bench.show(other, Page::Values(MODULE.into(), list.clone()));
            assert_eq!(bench.bring(other, &list), None, "the list takes no item");
            assert!(has(&bench.rt, "stable"), "but shows those it has");
            assert_eq!(bench.said(review::SUMMARY).as_deref(), Some(FILES));
            assert_eq!(bench.edits(), changed);
            assert_eq!(bench.claim(), Some(file()));

            bench.click(review::DISCARD);
            assert!(bench.edits().is_empty(), "{which:?} {found:?}");
            assert_eq!(bench.claim(), None);
            bench.show(which, Page::Module(MODULE.into()));
            let value = EditAction::Set(json!("off"));
            assert!(!bench.press_in(which, held_in(which), value.clone()));
            let path = maintenance(ATLAS);
            assert!(bench.bring(which, &path).is_some());
            assert!(bench.press_now(which, ATLAS, &path, value.clone()));
            assert_eq!(
                bench.edits(),
                BTreeMap::from([(personal(ATLAS), edit(&path, value))])
            );
            assert!(bench.acts().is_empty(), "{:?}", bench.acts());
        }
    }
}

/// An Add sheet stands open in the second window, filled in, while the first
/// window changes the page's other draft, or only types what isn't a value.
/// The sheet then says that it must be closed, and adds nothing, even once
/// that change is discarded. One opened after that adds.
#[test]
fn page_claim_ends_an_add_sheet_open_in_the_other_window() {
    let list = member(ATLAS, "branches");
    let second = Some(SECOND);
    // The sheet's setting, and what the first window changes meanwhile.
    for (path, change) in [
        (list.as_str(), SWITCH),
        (list.as_str(), NUMBER),
        (TOOLS, "the person's own"),
    ] {
        let mut bench = Bench::new();
        bench.open_second();
        bench.show(second, Page::Values(MODULE.into(), path.to_owned()));
        bench.fill_sheet(second, path, "nightly");
        assert!(bench.edits().is_empty(), "filling a sheet in edits nothing");

        bench.turn_to(FIRST);
        match change {
            SWITCH => bench.click_control(FIRST, SWITCH),
            NUMBER => {
                let control = bench.bring(FIRST, NUMBER).expect("its text box");
                type_over(&mut bench.rt, &control, "many");
            }
            _ => bench.turn_off(),
        }
        let changed = bench.rt.state.data.settings.drafts.clone();
        let claim = bench.claim().expect("the change holds the page");
        assert_eq!(claim == file(), path != TOOLS, "{path}, {change}");
        let assert_spent = |bench: &mut Bench| {
            bench.turn_to(second);
            assert!(bench.sheet_open(second), "{path}, {change}");
            assert!(has(&bench.rt, latch::CHANGED), "{path}, {change}");
            assert!(!sheet_ready(&bench.rt));
            bench.click(SHEET_ADD);
            push(&mut bench.rt, Key::Enter);
            assert!(bench.sheet_open(second));
        };
        assert_spent(&mut bench);
        assert_eq!(bench.rt.state.data.settings.drafts, changed);

        bench.turn_to(FIRST);
        bench.click(review::DISCARD);
        assert_eq!(bench.claim(), None);
        assert_spent(&mut bench);
        assert!(bench.edits().is_empty(), "{path}, {change}");

        bench.click(SHEET_CANCEL);
        crate::dialog::discard::let_go(&mut bench.rt);
        assert!(!bench.sheet_open(second));
        bench.fill_sheet(second, path, "nightly");
        bench.click(SHEET_ADD);
        assert!(!bench.sheet_open(second), "an Add closes its sheet");
        let added = bench.edits();
        assert_eq!(added.values().map(Vec::len).collect::<Vec<_>>(), [1]);
        assert_eq!(bench.claim(), added.into_keys().next());
        assert!(bench.acts().is_empty(), "{:?}", bench.acts());
    }
}

/// The keyboard goes to the second window and comes back. Nothing the first
/// window has open ends with that: a control of either draft, a sheet filled
/// in, a number half typed, and a review, which Apply still sends once.
#[test]
fn page_claim_and_all_that_is_open_outlast_a_visit_to_the_other_window() {
    let fresh = || {
        let mut bench = Bench::new();
        bench.open_second();
        bench.rt.window_focus(true);
        settle(&mut bench.rt, 60);
        bench
    };
    let list = member(ATLAS, "branches");

    let mut bench = fresh();
    let own = bench.draw(ATLAS, &maintenance(ATLAS)).control;
    let files = bench.file_control(FIRST, SWITCH);
    bench.visit_the_other_window();
    let window = bench.rt.state.windows.first_id();
    for control in [&own, &files] {
        let press = control.press.as_ref().expect("the page's authority");
        assert!(owned::holds(&bench.rt.state, window, press));
    }
    let off = EditAction::Set(json!("off"));
    assert!(bench.press_in(FIRST, &own, off.clone()));
    assert_eq!(
        bench.edits(),
        BTreeMap::from([(personal(ATLAS), edit(&maintenance(ATLAS), off))])
    );

    let mut bench = fresh();
    bench.show(FIRST, Page::Values(MODULE.into(), list.clone()));
    bench.fill_sheet(FIRST, &list, "nightly");
    bench.visit_the_other_window();
    assert!(bench.sheet_open(FIRST) && sheet_ready(&bench.rt));
    bench.click(SHEET_ADD);
    let all = EditAction::Set(json!(["stable", "release", "nightly"]));
    assert_eq!(
        bench.edits(),
        BTreeMap::from([(personal(ATLAS), edit(&list, all))])
    );

    let mut bench = fresh();
    let number = bench.bring(FIRST, NUMBER).expect("its text box");
    type_over(&mut bench.rt, &number, "50x");
    bench.visit_the_other_window();
    let draft = &bench.rt.state.data.settings.drafts[&file()];
    assert_eq!(draft.typed_text(NUMBER), Some("50x"));
    assert_eq!(bench.claim(), Some(file()));
    type_over(&mut bench.rt, &number, "5000");
    let set = EditAction::Set(json!(5000));
    assert_eq!(bench.edits(), file_edit(NUMBER, set));

    let mut bench = fresh();
    bench.turn_off();
    let (plan, _) = bench.review();
    bench.visit_the_other_window();
    let review = Driver::level_review(&bench.rt.state.data);
    assert_eq!(review.unsent(), Some(&plan));
    bench.mark = calls(&bench.rt).len();
    focus(&mut bench.rt, settings_review::APPLY);
    push(&mut bench.rt, Key::Enter);
    assert!(
        matches!(
            bench.acts().as_slice(),
            [Request::LevelApply { id, .. }] if *id.key() == personal(ATLAS)
        ),
        "{:?}",
        bench.acts()
    );
}

/// One branch, from the page to the file and back. A sheet that is cancelled
/// leaves nothing. A second one adds the branch to the draft, Review asks for
/// one plan of just that, and Apply sends one approval however often it is
/// pressed. Once the daemon has saved it, the settings are read again, the
/// page shows the branch as saved, and the project file's settings are free.
#[test]
fn page_claim_lasts_from_a_first_branch_through_one_apply_to_the_read_after_it() {
    let list = member(ATLAS, "branches");
    let (old, new) = (
        json!(["stable", "release"]),
        json!(["stable", "release", "nightly"]),
    );
    let mut bench = Bench::new();
    bench.mark = calls(&bench.rt).len();
    bench.click_control(FIRST, &list);
    bench.answer_reads();
    assert_eq!(*bench.page(), Page::Values(MODULE.into(), list.clone()));

    bench.fill_sheet(FIRST, &list, "nightly");
    bench.click(SHEET_CANCEL);
    crate::dialog::discard::let_go(&mut bench.rt);
    assert!(!bench.sheet_open(FIRST));
    assert!(bench.edits().is_empty() && bench.claim().is_none());
    assert!(bench.rt.state.data.settings.add_sheets.is_empty());
    assert_eq!(bench.said(review::SUMMARY), None);
    assert!(bench.acts().is_empty(), "{:?}", bench.acts());

    bench.fill_sheet(FIRST, &list, "nightly");
    bench.click(SHEET_ADD);
    let added = edit(&list, EditAction::Set(new.clone()));
    assert_eq!(bench.edits(), BTreeMap::from([(personal(ATLAS), added)]));
    assert_eq!(bench.said(review::SUMMARY).as_deref(), Some(OWN));

    bench.click(review::REVIEW);
    let plan = match bench.acts().as_slice() {
        [Request::LevelPlan { id, bases, edits }] => {
            assert_eq!(id.key, personal(ATLAS));
            assert_eq!(*bases, BTreeMap::from([(MODULE.to_owned(), 3)]));
            assert_eq!(
                serde_json::to_value(edits).unwrap(),
                json!([{"module_id": MODULE, "layer": "user", "path": list, "set": new}])
            );
            id.clone()
        }
        sent => panic!("Review asks for one plan, not {sent:?}"),
    };
    let answer = plan_for(&list, old, new.clone());
    bench
        .rt
        .update(move |s, _| take_level_plan(&mut s.data, &plan, answer));
    wait_for_settings(&mut bench.rt, |rt| focused(rt, settings_review::APPLY));
    bench.mark = calls(&bench.rt).len();
    push(&mut bench.rt, Key::Enter);
    push(&mut bench.rt, Key::Enter);
    let sent = match bench.acts().as_slice() {
        [Request::LevelApply { id, operation }] => {
            assert_eq!(operation.target, format!("sha256:{}", "0f".repeat(32)));
            id.clone()
        }
        sent => panic!("Apply sends one approval, not {sent:?}"),
    };
    assert_eq!(*sent.key(), personal(ATLAS));
    assert_eq!(bench.claim(), Some(personal(ATLAS)), "until it is answered");

    let entry = json!({"maintenance": "on", "branches": new});
    bench.saved = Some((4, json!({ (ATLAS): entry })));
    bench.go(move |s, _| {
        take_level_apply(&mut s.data, &sent, ApplyAnswer::Applied);
        take_watch(
            &mut s.data,
            WatchEvent::Change {
                module_id: MODULE.into(),
                project_id: None,
                workspace_id: None,
                approved_generation: Some(4),
                active_generation: Some(4),
                status: Status::Adopted,
                status_reason: None,
                schema_digest: None,
                pending_plan: None,
                file_error: None,
                view_problems: None,
            },
        );
    });
    let read_again: BTreeSet<DraftKey> = calls(&bench.rt)[bench.mark..]
        .iter()
        .filter_map(|call| match call {
            Request::Shows(read) => Some(read.key().clone()),
            _ => None,
        })
        .collect();
    assert!(
        read_again.is_superset(&BTreeSet::from([personal(ATLAS), file()])),
        "{read_again:?}"
    );
    assert_eq!(bench.acts().len(), 1, "{:?}", bench.acts());
    assert!(bench.edits().is_empty() && bench.claim().is_none());
    assert_eq!(bench.said(review::SUMMARY), None);
    assert!(!settings_review::held(
        &bench.rt.state,
        FIRST,
        &personal(ATLAS)
    ));
    assert_eq!(*bench.page(), Page::Values(MODULE.into(), list.clone()));
    assert!(has(&bench.rt, "nightly"), "the page shows what was saved");
    let data = &bench.rt.state.data;
    let read = Driver::level_reads(data).shown(&data.settings, &personal(ATLAS));
    let read = read.expect("the file is read again");
    assert_eq!(read.base_generation, 4);
    assert_eq!(read.source_of(&list), Some("user"));

    bench.show(FIRST, Page::Module(MODULE.into()));
    bench.click_control(FIRST, SWITCH);
    let value = EditAction::Set(json!(false));
    assert_eq!(bench.edits(), file_edit(SWITCH, value));
    assert_eq!(bench.claim(), Some(file()));
}
