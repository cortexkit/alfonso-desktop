//! What Atlas Web's Settings page shows of a draft of the person's own
//! settings for it once the proof of the project has gone, and what its
//! presses do then. While the proof is only lost for a time, the bar of
//! unsaved changes under the page (the foot) goes on naming the draft, and
//! offers Discard alone. Once the registry or the settings watch has said
//! that the project went or moved, the draft is stranded: the page shows what
//! is saved, even if the project comes back, and the foot names the draft with
//! Discard until it is discarded.

use alfonso_core::panes::settings::editing::complete_add::{Add, Place};

use super::*;

const NOTE: &str = "Saved in your personal settings for Atlas Web.";
const NOTICE: &str = "1 unsaved change in your personal settings for Studio / Atlas Web";
const OTHER: &str = "w-other";

/// How Atlas Web goes for good.
#[derive(Clone, Copy, Debug)]
enum Gone {
    /// The registry no longer lists it.
    Removed,
    /// The registry places it in another workspace.
    Moved,
    /// The settings watch places it in another workspace than the registry.
    Contradicted,
}

/// The registry's listing with both projects named Atlas Web, but for those
/// in `gone`.
fn listing_without(gone: &[&str]) -> Listing {
    let mut listing = with_twin();
    listing
        .projects
        .as_mut()
        .unwrap()
        .retain(|row| row.id().is_none_or(|id| !gone.contains(&id)));
    listing
}

/// The settings watch lists the modules again, with a row that places Atlas
/// Web in `workspace`, or with no row of it.
fn watch_places(s: &mut App, workspace: Option<&str>) {
    let roster = s.data.settings.modules.clone();
    let mut roster = roster.and_then(Result::ok).expect("the roster");
    roster
        .projects
        .retain(|row| row.project_id.as_deref() != Some(ATLAS));
    if let Some(workspace) = workspace {
        let own = roster.modules.iter().find(|row| row.module_id == MODULE);
        let mut row = own.expect("the module's own row").clone();
        row.project_id = Some(ATLAS.into());
        row.workspace_id = Some(workspace.into());
        roster.projects.push(row);
    }
    take_watch(&mut s.data, WatchEvent::Resync(roster));
}

/// Magic Context's declaration arrives, with its map of each project's
/// settings said to be keyed by project ids or not.
fn declare(s: &mut App, marked: bool) {
    let mut schema = project_rows::served();
    if !marked {
        let mut raw = schema.raw;
        let map = raw
            .pointer_mut("/properties/dreamer/properties/project_settings")
            .and_then(Value::as_object_mut)
            .expect("the map");
        map.shift_remove("x-ck-key-kind");
        schema = project_rows::decode(raw);
        schema.schema_digest = "unmarked".into();
    }
    take_schema(&mut s.data, MODULE.into(), Ok(schema));
}

impl Bench {
    /// The registry answers with `listing`, now and whenever it is asked.
    fn list(&mut self, listing: Listing) {
        self.listing = listing.clone();
        self.go(move |s, _| take_registry(&mut s.data, Some(listing)));
    }

    fn lose(&mut self, gone: Gone) {
        match gone {
            Gone::Removed => self.list(listing_without(&[ATLAS])),
            Gone::Moved => {
                let mut listing = with_twin();
                let other = json!({"workspaceId": OTHER, "name": "Other"});
                listing
                    .workspaces
                    .get_or_insert_default()
                    .push(serde_json::from_value(other).unwrap());
                for row in listing.projects.iter_mut().flatten() {
                    if row.id() == Some(ATLAS) {
                        row.workspace_id = Some(OTHER.into());
                    }
                }
                self.list(listing);
            }
            Gone::Contradicted => self.go(|s, _| watch_places(s, Some(OTHER))),
        }
    }

    /// Atlas Web is back where it was, under the same id.
    fn bring_back(&mut self) {
        self.go(|s, _| watch_places(s, None));
        self.list(with_twin());
    }

    /// The words drawn in the row of the setting at `path`, once its section
    /// has been brought into sight.
    fn row_words(&mut self, path: &str) -> Vec<String> {
        let pane = pane_id(&self.rt.state);
        self.rt
            .update(|_, tx| tx.scroll_key_to(fields::row_key(pane, "/dreamer"), 0.));
        settle(&mut self.rt, 6);
        let [x, y, w, h] = rect_of(&self.rt, &fields::row_key(pane, path)).expect("the row");
        self.rt
            .elements()
            .into_iter()
            .filter(|element| {
                let [left, top, width, height] = element.rect;
                let (across, down) = (left + width / 2., top + height / 2.);
                (x..=x + w).contains(&across) && (y..=y + h).contains(&down)
            })
            .filter_map(|element| element.text)
            .collect()
    }

    /// Atlas Web's own maintenance shows what is saved, On, and no control
    /// for it is drawn or acts.
    #[track_caller]
    fn assert_saved_and_read_only(&mut self, what: &str) {
        let path = maintenance(ATLAS);
        let pane = pane_id(&self.rt.state);
        let words = self.row_words(&path);
        assert!(words.iter().any(|word| word == "On"), "{what}: {words:?}");
        assert!(!words.iter().any(|word| word == "Off"), "{what}: {words:?}");
        assert!(has(&self.rt, NOTE), "{what}");
        assert!(rect_of(&self.rt, &fields::control_key(pane, &path)).is_none());
        let before = self.edits();
        assert!(!self.press_now(FIRST, ATLAS, &path, EditAction::Set(json!("follow"))));
        assert_eq!(self.edits(), before, "{what}");
    }

    /// Atlas Web's own maintenance has its control again, and a press of it
    /// edits.
    #[track_caller]
    fn assert_editable(&mut self, what: &str) {
        let path = maintenance(ATLAS);
        let pane = pane_id(&self.rt.state);
        self.row_words(&path);
        assert!(rect_of(&self.rt, &fields::control_key(pane, &path)).is_some());
        self.turn_off();
        assert_eq!(
            self.edits()[&personal(ATLAS)],
            edit(&path, EditAction::Set(json!("off"))),
            "{what}"
        );
    }
}

/// The project goes, before Review or while its review is open, and comes
/// back under the same id. Its page then shows the saved value, read-only;
/// the draft is named in the foot alone, under its last verified name, with
/// Discard and no Review. The project file's settings on the page can still
/// be changed, and so can those of the other project named Atlas Web, whose
/// draft holds nothing of this one's.
#[test]
fn stranded_drafts_are_named_in_the_foot_over_the_saved_values_of_a_returned_page() {
    let path = maintenance(ATLAS);
    let file = DraftKey::new(MODULE, Level::Project(ATLAS.into()));
    for gone in [Gone::Removed, Gone::Moved, Gone::Contradicted] {
        for reviewed in [false, true] {
            let what = format!("{gone:?}, review open: {reviewed}");
            let mut bench = Bench::new();
            bench.turn_off();
            let old = reviewed.then(|| bench.review());
            let held = bench.edits();
            bench.mark = calls(&bench.rt).len();
            bench.lose(gone);
            assert!(!settings_review::held(
                &bench.rt.state,
                FIRST,
                &personal(ATLAS)
            ));
            assert_eq!(
                bench.said(review::STRANDED).as_deref(),
                Some(NOTICE),
                "{what}"
            );
            bench.bring_back();
            assert_eq!(bench.edits(), held, "{what}");
            bench.assert_saved_and_read_only(&what);
            assert_eq!(
                bench.said(review::STRANDED).as_deref(),
                Some(NOTICE),
                "{what}"
            );
            assert_eq!(bench.said(review::SUMMARY), None, "{what}");
            assert!(rect_of(&bench.rt, review::REVIEW).is_none(), "{what}");

            let window = bench.rt.state.windows.first_id();
            let control = owned::Bound::new(&bench.rt.state, window, &file, "/memory/enabled");
            let mut staged = false;
            bench.rt.update(|s, _| {
                staged = owned::act_stage(s, window, &control, EditAction::Set(json!(false)));
            });
            settle(&mut bench.rt, 3);
            assert!(staged, "{what}: the project file's own setting");
            assert!(rect_of(&bench.rt, review::REVIEW).is_some(), "{what}");
            bench.click(review::DISCARD);
            assert_eq!(bench.edits(), held, "{what}");

            bench.go(to_scope(Level::Project(TWIN.into())));
            let twin = maintenance(TWIN);
            assert_eq!(bench.said(review::STRANDED).as_deref(), Some(NOTICE));
            assert!(!bench.row_words(&twin).iter().any(|word| word == "Off"));
            assert!(bench.press_now(FIRST, TWIN, &twin, EditAction::Set(json!("on"))));
            assert_eq!(
                bench.edits()[&personal(TWIN)],
                edit(&twin, EditAction::Set(json!("on"))),
                "{what}"
            );

            bench.go(to_scope(Level::Project(ATLAS.into())));
            bench.click(review::DISCARD_STRANDED);
            assert_eq!(
                bench.edits().into_keys().collect::<Vec<_>>(),
                [personal(TWIN)],
                "{what}"
            );
            assert_eq!(bench.said(review::STRANDED), None, "{what}");
            assert!(bench.acts().is_empty(), "{what}: {:?}", bench.acts());
            assert!(bench.press_now(FIRST, ATLAS, &path, EditAction::Set(json!("off"))));
            let (plan, _) = bench.review();
            assert_ne!(Some(plan), old.map(|(plan, _)| plan), "{what}");
        }
    }
}

/// While the registry can't be read, the foot goes on naming the draft under
/// the name it was made under. Review, an Add sheet opened before and one
/// opened now, and the project file's controls do nothing. Discard ends the
/// draft and sends nothing.
#[test]
fn a_draft_held_through_a_failed_listing_offers_discard_alone() {
    let list = member(ATLAS, "branches");
    let file = DraftKey::new(MODULE, Level::Project(ATLAS.into()));
    let mut bench = Bench::new();
    bench.turn_off();
    let held = bench.edits();
    let window = bench.rt.state.windows.first_id();
    let open = |bench: &mut Bench| {
        let press = owned::press(&bench.rt.state, window, &personal(ATLAS))?;
        let mut sheet = None;
        bench.rt.update(|s, _| {
            sheet = add_form::open_personal(s, window, &list, Place::List(&list), press);
        });
        sheet
    };
    let sheet = open(&mut bench).expect("the sheet opens while the project is proven");
    bench.mark = calls(&bench.rt).len();
    bench.rt.update(|s, _| take_registry(&mut s.data, None));
    settle(&mut bench.rt, 3);
    assert_eq!(
        bench.said(review::SUMMARY).as_deref(),
        Some(
            "1 unsaved change \u{b7} Context and Memory Manager \u{b7} your personal settings \
             for Studio / Atlas Web"
        )
    );
    let mut added = None;
    bench.rt.update(|s, _| {
        added = Some(add_form::commit(
            s,
            window,
            &sheet,
            Add::Item {
                list: &list,
                value: Some(json!("nightly")),
            },
        ));
    });
    assert_eq!(added, Some(Err(add_form::AddFailure::Stale)));
    assert!(open(&mut bench).is_none(), "no sheet opens now");
    let control = owned::Bound::new(&bench.rt.state, window, &file, "/memory/enabled");
    let mut staged = false;
    bench.rt.update(|s, _| {
        staged = owned::act_stage(s, window, &control, EditAction::Set(json!(false)));
    });
    assert!(!staged, "the project file's setting waits for this draft");
    bench.click(review::REVIEW);
    assert_eq!(bench.edits(), held);
    assert!(!settings_review::held(
        &bench.rt.state,
        window,
        &personal(ATLAS)
    ));
    bench.click(review::DISCARD);
    assert!(bench.edits().is_empty());
    assert_eq!(bench.said(review::SUMMARY), None);
    assert!(bench.acts().is_empty(), "{:?}", bench.acts());
}

/// The line that says a schema change dropped all a stranded draft held.
fn dropped(bench: &Bench, project: &str) -> Option<String> {
    bench.said(&review::emptied_keys(&personal(project)).0)
}

/// What the foot says of a draft whose one change was dropped.
fn dropped_words() -> Option<String> {
    Some(words::schema_changes_dropped(1))
}

/// Discard, in the foot, of the draft of `project` that holds nothing now.
#[track_caller]
fn discard_dropped(bench: &mut Bench, project: &str) {
    let key = review::emptied_keys(&personal(project)).1;
    bench.click(&key);
}

/// The project and its map's mark are back, but the emptied draft still
/// keeps the page read-only. The foot says what became of the change, and
/// Discard there gives the project's settings back.
#[track_caller]
fn discard_frees_the_returned_project(bench: &mut Bench) {
    bench.bring_back();
    bench.go(|s, _| declare(s, true));
    bench.assert_saved_and_read_only("the project and the mark are back");
    assert_eq!(dropped(bench, ATLAS), dropped_words());
    assert_eq!(bench.said(review::STRANDED), None);
    discard_dropped(bench, ATLAS);
    assert!(bench.edits().is_empty());
    assert_eq!(dropped(bench, ATLAS), None);
    assert!(bench.acts().is_empty(), "{:?}", bench.acts());
    bench.assert_editable("once the emptied draft is discarded");
}

/// The map stops being keyed by project ids, which drops the draft's one
/// change, and then the project goes.
#[test]
fn a_draft_emptied_before_its_project_went_is_discarded_from_the_foot() {
    let mut bench = Bench::new();
    bench.turn_off();
    bench.mark = calls(&bench.rt).len();
    bench.go(|s, _| declare(s, false));
    assert!(bench.edits()[&personal(ATLAS)].is_empty());
    bench.lose(Gone::Removed);
    assert_eq!(dropped(&bench, ATLAS), dropped_words());
    discard_frees_the_returned_project(&mut bench);
}

/// The project goes, and then the map stops being keyed by project ids. The
/// foot names the change until that drops it, and says so afterwards.
#[test]
fn a_draft_emptied_after_its_project_went_is_discarded_from_the_foot() {
    let mut bench = Bench::new();
    bench.turn_off();
    bench.mark = calls(&bench.rt).len();
    bench.lose(Gone::Removed);
    assert_eq!(bench.said(review::STRANDED).as_deref(), Some(NOTICE));
    assert_eq!(dropped(&bench, ATLAS), None);
    bench.go(|s, _| declare(s, false));
    assert_eq!(bench.said(review::STRANDED), None);
    assert_eq!(dropped(&bench, ATLAS), dropped_words());
    discard_frees_the_returned_project(&mut bench);
}

/// Each emptied draft has its own line and its own Discard, which leaves the
/// others, and a draft that still holds a change keeps its own notice beside
/// them.
#[test]
fn stranded_drafts_are_discarded_from_the_foot_one_by_one() {
    let mut bench = Bench::new();
    bench.turn_off();
    bench.go(|s, _| declare(s, false));
    bench.go(|s, _| declare(s, true));
    bench.go(to_scope(Level::Project(TWIN.into())));
    let twin = maintenance(TWIN);
    assert!(bench.press_now(FIRST, TWIN, &twin, EditAction::Set(json!("on"))));
    bench.go(to_scope(Level::User));
    bench.list(listing_without(&[ATLAS, TWIN]));
    assert_eq!(
        bench.said(review::STRANDED).as_deref(),
        Some("1 unsaved change in your personal settings for Studio / Atlas Web (2)")
    );
    assert_eq!(dropped(&bench, ATLAS), dropped_words());
    assert_eq!(dropped(&bench, TWIN), None);

    bench.go(|s, _| declare(s, false));
    assert_eq!(bench.said(review::STRANDED), None);
    for project in [ATLAS, TWIN] {
        assert_eq!(dropped(&bench, project), dropped_words());
    }
    discard_dropped(&mut bench, TWIN);
    assert_eq!(dropped(&bench, TWIN), None);
    assert_eq!(dropped(&bench, ATLAS), dropped_words());
    assert_eq!(
        bench.edits(),
        BTreeMap::from([(personal(ATLAS), Vec::new())])
    );
    discard_dropped(&mut bench, ATLAS);
    assert!(bench.edits().is_empty());
}
