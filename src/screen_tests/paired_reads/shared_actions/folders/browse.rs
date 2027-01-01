//! The folder picker of the Folders row of an Alfonso the workshop holds:
//! the workshop's own folders, read over the pairing with Agent
//! Coordination's folders-only listing, and the one confirmed Add of the
//! open folder, sent there once.
//!
//! The listings are the recorded `folder-browse-v1` replies and the Add's
//! answer the recorded paired one, kept whole, with this test's folder
//! names and paths put in.

use rune::{Key, KeyEvent, Mods};

use super::*;
use crate::screen_tests::{rect_of, settle};

/// The workshop's home folder, and the folder these tests add.
const HOME: &str = "/holder";
const THIRD: &str = "/holder/third";
/// The project that owns a folder in the refused case.
const GALLERY: &str = "pj-gallery";
const PLACES: &str = include_str!("../../../../../fixtures/folder-browse-v1/places.json");
const PAGE: &str = include_str!("../../../../../fixtures/folder-browse-v1/folder-page.json");
/// The recorded paired Add of `/holder/second` to `PROJECT`, confirmed.
const ADDED: usize = 2;

/// The workshop's first page: its home and its drive.
fn places() -> Vec<u8> {
    let mut reply = json_of(PLACES)["reply"].clone();
    reply["result"]["places"] = json!([
        {"kind": "home", "label": "Home", "path": HOME},
        {"kind": "drive", "label": "File System", "path": "/"},
    ]);
    bytes(&reply)
}

/// A page of the folder `name` at `path`, under the drive's root and
/// `above`, holding `inside`, continuing after it when `cursor` is given.
fn page(
    name: &str,
    path: &str,
    above: &[(&str, &str)],
    inside: &[(String, String)],
    cursor: Option<&str>,
) -> Vec<u8> {
    let mut reply = json_of(PAGE)["reply"].clone();
    let result = &mut reply["result"];
    result["name"] = json!(name);
    result["path"] = json!(path);
    let mut parents = vec![json!({"name": "File System", "path": "/"})];
    parents.extend(
        above
            .iter()
            .map(|(name, path)| json!({"name": name, "path": path})),
    );
    result["parents"] = json!(parents);
    result["folders"] = inside
        .iter()
        .map(|(name, path)| json!({"name": name, "path": path}))
        .collect();
    match cursor {
        Some(cursor) => result["next_cursor"] = json!(cursor),
        None => {
            result.as_object_mut().unwrap().remove("next_cursor");
        }
    }
    bytes(&reply)
}

fn folders(names: &[&str]) -> Vec<(String, String)> {
    names
        .iter()
        .map(|name| ((*name).to_owned(), format!("{HOME}/{name}")))
        .collect()
}

/// The workshop's recorded answer to an Add, for `root`.
fn added(root: &str) -> Vec<u8> {
    let mut reply = json_of(FOLDER_WRITES)[ADDED]["reply"].clone();
    reply["result"]["root"] = json!(root);
    reply["result"]["folderApprovals"][0]["root"] = json!(root);
    bytes(&reply)
}

/// The workshop's list of projects: `PROJECT` with `roots`, made without
/// a folder when `rootless`, and Gallery.
fn registry(roots: &[&str], rootless: bool) -> Vec<u8> {
    let mut reply = json_of(ENUMERATE)[0]["reply"].clone();
    let mut project = reply["result"]["projects"][0].clone();
    project["projectId"] = json!(PROJECT);
    project["name"] = json!("Atlas");
    project["roots"] = json!(roots);
    project["rootRecords"] = json!([]);
    project["rootless"] = json!(rootless);
    let mut gallery = project.clone();
    gallery["projectId"] = json!(GALLERY);
    gallery["name"] = json!("Gallery");
    gallery["roots"] = json!(["/holder/gallery"]);
    gallery["rootless"] = json!(false);
    reply["result"]["projects"] = json!([project, gallery]);
    // No workspace shortcut: the first page is the workshop's places alone.
    reply["result"]["workspaces"] = json!([]);
    bytes(&reply)
}

/// The workshop's folders: home holds the project's two folders and
/// `third`, which holds nothing; and the Add of `third`, confirmed. The
/// more particular patterns go first, since the first that fits answers.
fn browse_replies(workshop: &Recorder) {
    workshop.replace_reply_when(
        ProjectsEnumerate.name(),
        json!({}),
        &registry(&[FIRST, SECOND], false),
    );
    let above = [("holder", HOME)];
    workshop.reply_when(
        CoreFolderBrowse.name(),
        json!({"path": THIRD}),
        page("third", THIRD, &above, &[], None),
    );
    workshop.reply_when(
        CoreFolderBrowse.name(),
        json!({"path": HOME}),
        page(
            "holder",
            HOME,
            &[],
            &folders(&["first", "second", "third"]),
            None,
        ),
    );
    workshop.reply_when(CoreFolderBrowse.name(), json!({}), places());
    workshop.reply_when(ProjectAddRoot.name(), json!({"root": THIRD}), added(THIRD));
}

/// The window with the Alfonso's details open on the workshop, which
/// answers the picker as `browse_replies` says, then as `prepare` says.
fn picker_on_workshop(
    offers: &[Op],
    approval: Option<crate::source::approval_key::View>,
    prepare: impl FnOnce(&Recorder),
) -> (Paired, Arc<Recorder>) {
    picker_on_workshop_with(offers, approval, |_| {}, prepare)
}

/// The same, with `first` giving the workshop's folder listings that fit
/// before the shared ones: the first pattern that fits answers.
fn picker_on_workshop_with(
    offers: &[Op],
    approval: Option<crate::source::approval_key::View>,
    first: impl FnOnce(&Recorder),
    prepare: impl FnOnce(&Recorder),
) -> (Paired, Arc<Recorder>) {
    let (mut w, workshop) = on_workshop_with(
        Some(offers),
        approval,
        |workshop| {
            first(workshop);
            workshop_replies(workshop);
            browse_replies(workshop);
            prepare(workshop);
        },
        |w, _| {
            w.rt.update(|s, _| s.data.agent_dialogs.held_details_replies = None);
        },
    );
    turn_to(&mut w, None, Part::Folders);
    crate::gate::take_attempted();
    crate::gate::take_authorized();
    (w, workshop)
}

fn press(w: &mut Paired, key: Key) {
    w.rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(&mut w.rt, 2);
}

fn typed(w: &mut Paired, text: &str) {
    press(w, Key::Text(text.into()));
}

fn focused(w: &mut Paired) -> Option<String> {
    let mut found = None;
    w.rt.update(|_, tx| found = tx.focused().map(str::to_owned));
    found
}

/// Whether Add folder… can open the picker.
fn can_open(rt: &Runtime<App>) -> bool {
    button(rt, "Add folder…") == Some(true)
}

/// What Add folder… says to assistive technology.
fn opener_says(rt: &Runtime<App>) -> Option<String> {
    rt.accessibility_tree()
        .nodes
        .into_iter()
        .find(|(_, node)| node.role() == Role::Button && node.label() == Some("Add folder…"))
        .and_then(|(_, node)| node.description().map(str::to_owned))
}

fn picker_open(rt: &Runtime<App>) -> bool {
    details::picker_in(&rt.state, rt.state.windows.first_id()).is_some()
}

/// Opens the picker from Add folder… and waits for the first page.
fn open_picker(w: &mut Paired) {
    w.until("Add folder… ready", can_open);
    press_enter_on(w, "details-folder-add-there");
    w.until("the workshop's first page", |rt| drawn(rt, "File System"));
}

/// Opens the workshop's home from the first page by the keys, and waits
/// for its folders.
fn into_home(w: &mut Paired) {
    typed(w, "h");
    press(w, Key::Right);
    w.until("the workshop's home", |rt| drawn(rt, "third"));
}

/// Opens `third` from home by the keys, and waits until Add names it.
fn into_third(w: &mut Paired) {
    typed(w, "t");
    press(w, Key::Enter);
    w.until("third open, empty", |rt| {
        drawn(rt, "No folders inside") && button(rt, "Add third") == Some(true)
    });
}

/// The open folder's path and the view's number, as the picker in the
/// first window shows them now.
fn shown_now(w: &Paired) -> (String, u64) {
    let picker = details::picker_in(&w.rt.state, window(w, None)).expect("the picker");
    let path = picker.shown_path().expect("a folder is open").to_owned();
    (path, picker.visit())
}

/// Add pressed on the picker as drawn for `path` on the view `visit`;
/// nothing is authorized or sent.
fn add_sends_nothing(w: &mut Paired, workshop: &Recorder, path: &str, visit: u64) {
    let drawn_on = review(w, window(w, None));
    let pressed = path.to_owned();
    w.rt.update(move |s, tx| details::press_add(s, tx, &drawn_on, &pressed, visit));
    w.idle();
    assert!(crate::gate::take_authorized().is_empty(), "{path}");
    assert_eq!(writes(workshop, ProjectAddRoot), 0, "{path}");
}

/// Draws frames until the keyboard is on what is keyed `key`.
fn focus_lands(w: &mut Paired, key: &str) {
    let mut at = None;
    for _ in 0..100 {
        at = focused(w);
        if at.as_deref() == Some(key) {
            return;
        }
        w.rt.frame(0.);
    }
    panic!("the keyboard is on {at:?}, not {key}");
}

#[test]
fn one_add_press_adds_the_open_folder_once_at_the_holder_and_reads_its_list_again() {
    let (mut w, workshop) = picker_on_workshop(DETAILS_OFFERS, Some(ready()), |_| {});
    w.until("Add folder… ready", can_open);
    assert_eq!(opener_says(&w.rt), None);
    // Nothing of the workshop's folders is read before the press.
    assert!(asked_of(&workshop, CoreFolderBrowse).is_empty());
    open_picker(&mut w);
    assert_eq!(asked_of(&workshop, CoreFolderBrowse), [json!({})]);
    assert!(
        crate::gate::take_authorized().is_empty(),
        "opening passes no gate"
    );
    into_home(&mut w);
    assert_eq!(
        asked_of(&workshop, CoreFolderBrowse)[1],
        json!({"path": HOME})
    );
    // The project's two folders say so, and the open folder's full path
    // is the workshop's own.
    assert!(drawn(&w.rt, "Already added"));
    assert!(drawn(&w.rt, "Open folder:  /holder"));
    into_third(&mut w);
    assert!(drawn(&w.rt, "Open folder:  /holder/third"));
    // Highlighting and opening sent nothing.
    assert_eq!(writes(&workshop, ProjectAddRoot), 0);
    assert!(crate::gate::take_authorized().is_empty());

    workshop.replace_reply_when(
        ProjectsEnumerate.name(),
        json!({}),
        &registry(&[FIRST, SECOND, THIRD], false),
    );
    press_enter_on(&mut w, "details-browse-add");
    w.until("the list read again with the folder", |rt| {
        !picker_open(rt) && drawn(rt, THIRD)
    });
    w.idle();
    assert_eq!(
        asked_of(&workshop, ProjectAddRoot),
        [json!({"projectId": PROJECT, "root": THIRD})]
    );
    assert_eq!(writes(&workshop, ProjectAddRoot), 1);
    // The list was read once before and once after, at the workshop.
    assert_eq!(asked_of(&workshop, ProjectsEnumerate).len(), 2);
    for op in [
        ProjectsEnumerate,
        CoreFolderBrowse,
        ProjectAddRoot,
        CoreDirList,
    ] {
        assert!(
            !w.here.asked().iter().any(|asked| asked.method == op.name()),
            "{} was asked of this computer",
            op.name()
        );
    }
    assert!(
        !workshop
            .asked()
            .iter()
            .any(|asked| asked.method == CoreDirList.name()),
        "the full listing is never read"
    );
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1, "one press, one change");
    assert_eq!(authorized[0].kind, ProjectAddRoot.name());
    assert!(
        authorized[0].target.contains(WORKSHOP),
        "{:?}",
        authorized[0]
    );
    // The keyboard is back on Add folder… once the list is read again.
    w.until("Add folder… ready again", can_open);
    focus_lands(&mut w, "details-folder-add-there");
}

#[test]
fn add_folder_says_why_it_is_off_while_an_offer_or_approvals_are_missing() {
    let without = |op: Op| -> Vec<Op> {
        DETAILS_OFFERS
            .iter()
            .copied()
            .filter(|offered| *offered != op)
            .collect()
    };
    let no_access = "Workshop doesn’t share folder access with this computer.";
    for (what, offers, approval, says) in [
        (
            "no folder listing shared",
            without(CoreFolderBrowse),
            Some(ready()),
            Some(no_access.to_owned()),
        ),
        (
            "no add shared",
            without(ProjectAddRoot),
            Some(ready()),
            Some(no_access.to_owned()),
        ),
        (
            "approvals not set up",
            DETAILS_OFFERS.to_vec(),
            Some(not_set_up()),
            None,
        ),
    ] {
        let (mut w, workshop) = picker_on_workshop(&offers, approval, |_| {});
        w.until(what, |rt| button(rt, "Add folder…") == Some(false));
        w.idle();
        match says {
            Some(says) => assert_eq!(opener_says(&w.rt).as_deref(), Some(says.as_str()), "{what}"),
            // The approvals line the details show above, word for word.
            None => assert!(
                opener_says(&w.rt)
                    .is_some_and(|said| said.starts_with("Set up approvals for Workshop")),
                "{what}: {:?}",
                opener_says(&w.rt)
            ),
        }
        press_enter_on(&mut w, "details-folder-add-there");
        w.idle();
        assert!(!picker_open(&w.rt), "{what}");
        assert!(asked_of(&workshop, CoreFolderBrowse).is_empty(), "{what}");
        assert_eq!(writes(&workshop, ProjectAddRoot), 0, "{what}");
        assert!(crate::gate::take_authorized().is_empty(), "{what}");
    }
}

#[test]
fn without_the_list_of_projects_the_row_draws_no_add() {
    let without: Vec<Op> = DETAILS_OFFERS
        .iter()
        .copied()
        .filter(|offered| *offered != ProjectsEnumerate)
        .collect();
    // The row says where folders change, as before, and draws no Add.
    let (mut w, workshop) = picker_on_workshop(&without, Some(ready()), |_| {});
    w.until("the row's words", |rt| {
        drawn(rt, "Its folders are on Workshop.")
    });
    assert_eq!(button(&w.rt, "Add folder…"), None);
    assert!(asked_of(&workshop, CoreFolderBrowse).is_empty());
}

#[test]
fn a_project_made_without_a_folder_never_opens_the_picker() {
    let (mut w, workshop) = picker_on_workshop(DETAILS_OFFERS, Some(ready()), |workshop| {
        workshop.replace_reply_when(ProjectsEnumerate.name(), json!({}), &registry(&[], true));
    });
    w.until("the rootless project", |rt| {
        opener_says(rt).as_deref() == Some(alfonso_core::wire::projects::ROOTLESS)
    });
    assert_eq!(button(&w.rt, "Add folder…"), Some(false));
    press_enter_on(&mut w, "details-folder-add-there");
    w.idle();
    assert!(!picker_open(&w.rt));
    assert!(asked_of(&workshop, CoreFolderBrowse).is_empty());
}

#[test]
fn a_list_of_projects_that_cant_be_read_keeps_the_picker_closed() {
    let (mut w, workshop) = picker_on_workshop(DETAILS_OFFERS, Some(ready()), |workshop| {
        workshop.replace_with_refusal(ProjectsEnumerate.name(), json!({}), &refusal("busy"));
    });
    // The row says the list can't be read, with Check again, and draws no
    // Add folder… until it is read.
    w.until("the unread list", |rt| {
        drawn(rt, "The folders can’t be read right now.")
    });
    w.idle();
    assert_eq!(button(&w.rt, "Add folder…"), None);
    assert!(asked_of(&workshop, CoreFolderBrowse).is_empty());
}

#[test]
fn a_folder_of_the_project_opens_but_add_never_names_it_twice() {
    let (mut w, workshop) = picker_on_workshop_with(
        DETAILS_OFFERS,
        Some(ready()),
        |workshop| {
            workshop.reply_when(
                CoreFolderBrowse.name(),
                json!({"path": FIRST}),
                page("first", FIRST, &[("holder", HOME)], &[], None),
            );
        },
        |_| {},
    );
    open_picker(&mut w);
    into_home(&mut w);
    typed(&mut w, "f");
    press(&mut w, Key::Right);
    w.until("first open", |rt| drawn(rt, "Open folder:  /holder/first"));
    w.idle();
    assert_ne!(button(&w.rt, "Add first"), Some(true));
    let (path, visit) = shown_now(&w);
    add_sends_nothing(&mut w, &workshop, &path, visit);
}

#[test]
fn an_old_open_folder_a_highlighted_child_or_a_replaced_page_adds_nothing() {
    let (mut w, workshop) = picker_on_workshop(DETAILS_OFFERS, Some(ready()), |_| {});
    open_picker(&mut w);
    into_home(&mut w);
    into_third(&mut w);
    let (third, visit) = shown_now(&w);
    assert_eq!(third, THIRD);
    // Back up to home: Add drawn for third on its page counts no more.
    press(&mut w, Key::Left);
    w.until("home again", |rt| {
        drawn(rt, "Open folder:  /holder") && drawn(rt, "second")
    });
    add_sends_nothing(&mut w, &workshop, THIRD, visit);
    // Highlighting third in home names home, never third.
    typed(&mut w, "t");
    assert_eq!(
        details::picker_in(&w.rt.state, window(&w, None))
            .and_then(|picker| picker.highlight().map(str::to_owned))
            .as_deref(),
        Some(THIRD)
    );
    assert_eq!(button(&w.rt, "Add holder"), Some(true));
    let (_, home_visit) = shown_now(&w);
    add_sends_nothing(&mut w, &workshop, THIRD, home_visit);
    // The same folder opened again is another page: a press drawn for the
    // first visit of it adds nothing.
    press(&mut w, Key::Enter);
    w.until("third open again", |rt| {
        button(rt, "Add third") == Some(true)
    });
    let (_, again) = shown_now(&w);
    assert_ne!(again, visit);
    add_sends_nothing(&mut w, &workshop, THIRD, visit);
}

#[test]
fn losing_a_read_or_approvals_before_the_add_leaves_sends_nothing() {
    let (mut w, workshop) = picker_on_workshop(DETAILS_OFFERS, Some(ready()), |_| {});
    open_picker(&mut w);
    into_home(&mut w);
    into_third(&mut w);

    // Approvals stop being ready while the Add waits to be sent.
    workshop.hold_changes();
    press_enter_on(&mut w, "details-browse-add");
    w.until("the Add waiting", |_| workshop.changes_waiting() == 1);
    w.rt.update(|s, _| s.data.approval_keys.scene(WORKSHOP, not_set_up()));
    w.idle();
    workshop.release_changes();
    w.idle();
    assert_eq!(writes(&workshop, ProjectAddRoot), 0);
    drop(crate::gate::take_authorized());
    assert!(
        picker_open(&w.rt),
        "a change that never left keeps the picker"
    );
    w.rt.update(|s, _| s.data.approval_keys.scene(WORKSHOP, ready()));
    w.until("Add again", |rt| button(rt, "Add third") == Some(true));

    // The workshop stops sharing its folders while the Add waits: the
    // folder can't be shown or added any more.
    workshop.hold_changes();
    press_enter_on(&mut w, "details-browse-add");
    w.until("the Add waiting", |_| workshop.changes_waiting() == 1);
    let without: Vec<Op> = DETAILS_OFFERS
        .iter()
        .copied()
        .filter(|op| *op != CoreFolderBrowse)
        .collect();
    workshop.offer(&without);
    w.until("the listing withdrawn", |rt| {
        drawn(
            rt,
            "Workshop no longer shares its folders with this computer.",
        )
    });
    workshop.release_changes();
    w.idle();
    assert_eq!(writes(&workshop, ProjectAddRoot), 0);
}

#[test]
fn a_withdrawn_listing_stops_the_picker_and_clears_the_folder() {
    let (mut w, workshop) = picker_on_workshop(DETAILS_OFFERS, Some(ready()), |_| {});
    open_picker(&mut w);
    into_home(&mut w);
    into_third(&mut w);
    let (_, visit) = shown_now(&w);
    // The workshop stops sharing its folders with this computer.
    assert!(rect_of(&w.rt, "details-browse-crumb-2").is_some());
    let without: Vec<Op> = DETAILS_OFFERS
        .iter()
        .copied()
        .filter(|op| *op != CoreFolderBrowse)
        .collect();
    workshop.offer(&without);
    w.until("the listing withdrawn", |rt| {
        drawn(
            rt,
            "Workshop no longer shares its folders with this computer.",
        )
    });
    assert!(!drawn(&w.rt, "Open folder:  /holder/third"));
    assert!(rect_of(&w.rt, "details-browse-crumb-2").is_none());
    assert!(!drawn(&w.rt, "third"));
    assert_eq!(button(&w.rt, "Add folder"), Some(false));
    add_sends_nothing(&mut w, &workshop, THIRD, visit);
    let asked = asked_of(&workshop, CoreFolderBrowse).len();
    press(&mut w, Key::Left);
    w.idle();
    assert_eq!(
        asked_of(&workshop, CoreFolderBrowse).len(),
        asked,
        "nothing more read"
    );
}

const NOT_SHARED: &str = "Workshop no longer shares its folders with this computer.";
const RECONNECTED: &str = "The connection to Workshop changed. Open the folder picker again.";

#[test]
fn a_picker_covered_while_sharing_is_withdrawn_must_start_over() {
    let (mut w, workshop) = picker_on_workshop(DETAILS_OFFERS, Some(ready()), |_| {});
    open_picker(&mut w);
    into_home(&mut w);
    into_third(&mut w);
    let (_, visit) = shown_now(&w);
    let which = window(&w, None);
    assert_eq!(button(&w.rt, "Add third"), Some(true));
    cover_with_reader(&mut w);
    workshop.offer(&offers_without(CoreFolderBrowse));
    w.until("the listing withdrawn behind the other dialog", |rt| {
        offered(rt, 2)
    });
    workshop.offer(DETAILS_OFFERS);
    w.until("the listing restored behind the other dialog", |rt| {
        offered(rt, 3)
    });
    assert!(matches!(
        w.rt.state.windows.get(which).dialog.as_ref(),
        Some(crate::dialog::Dialog::Words(_))
    ));
    assert_eq!(w.rt.state.windows.get(which).covered_dialogs.len(), 1);
    w.rt.update(crate::dialog::close);
    w.until("the uncovered picker", |rt| {
        picker_open(rt) && rect_of(rt, "details-browse").is_some()
    });
    assert!(drawn(&w.rt, RECONNECTED));
    assert!(rect_of(&w.rt, "details-browse-crumb-2").is_none());
    assert_eq!(button(&w.rt, "Add folder"), Some(false));
    add_sends_nothing(&mut w, &workshop, THIRD, visit);
}

/// Opens a notice reader over the picker in the first window, as a real
/// notice would, and waits until it covers it.
fn cover_with_reader(w: &mut Paired) {
    w.rt.update(move |s, tx| {
        use alfonso_core::panes::words::{Body, Mark, Page, Words};
        let page = Page {
            mark: Mark::Notice,
            title: "Notice".into(),
            time: String::new(),
            woke: None,
            reason: None,
            body: Body::Text(Words::whole("Reader in front")),
            origin: Default::default(),
        };
        crate::dialog::words::open(s, page.into(), None, tx);
    });
    w.until("the covering reader", |rt| drawn(rt, "Reader in front"));
    let which = window(w, None);
    assert_eq!(w.rt.state.windows.get(which).covered_dialogs.len(), 1);
}

#[test]
fn a_picker_covered_with_nothing_lost_comes_back_as_it_was_and_adds_only_when_shown() {
    let (mut w, workshop) = picker_on_workshop(DETAILS_OFFERS, Some(ready()), |_| {});
    open_picker(&mut w);
    into_home(&mut w);
    into_third(&mut w);
    let (_, visit) = shown_now(&w);
    let reads = asked_of(&workshop, CoreFolderBrowse).len();
    // Add as drawn before the reader covers the picker.
    let drawn_on = review(&w, window(&w, None));
    cover_with_reader(&mut w);
    // Covered, the picker reads nothing and that Add sends nothing.
    w.rt.update(move |s, tx| details::press_add(s, tx, &drawn_on, THIRD, visit));
    w.idle();
    assert!(crate::gate::take_authorized().is_empty());
    assert_eq!(writes(&workshop, ProjectAddRoot), 0);
    assert_eq!(asked_of(&workshop, CoreFolderBrowse).len(), reads);
    w.rt.update(crate::dialog::close);
    w.until("the uncovered picker", |rt| {
        picker_open(rt) && button(rt, "Add third") == Some(true)
    });
    // Nothing ended: the same folder, crumbs and view, and one Add goes.
    assert!(rect_of(&w.rt, "details-browse-crumb-2").is_some());
    assert!(drawn(&w.rt, "Open folder:  /holder/third"));
    assert!(!drawn(&w.rt, RECONNECTED));
    assert_eq!(shown_now(&w).1, visit);
    assert_eq!(asked_of(&workshop, CoreFolderBrowse).len(), reads);
    press_enter_on(&mut w, "details-browse-add");
    w.until("the Add sent", |_| writes(&workshop, ProjectAddRoot) == 1);
    w.idle();
    assert_eq!(
        asked_of(&workshop, ProjectAddRoot),
        [json!({"projectId": PROJECT, "root": THIRD})]
    );
    assert_eq!(crate::gate::take_authorized().len(), 1);
}

#[test]
fn a_withdrawal_undone_before_the_next_frame_still_ends_the_picker() {
    let (mut w, workshop) = picker_on_workshop(DETAILS_OFFERS, Some(ready()), |_| {});
    open_picker(&mut w);
    into_home(&mut w);
    into_third(&mut w);
    let (_, visit) = shown_now(&w);
    let reads = asked_of(&workshop, CoreFolderBrowse).len();
    // Withdrawn and shared again, and both catalogs taken one after the
    // other with no frame between, so no poll ever sees the withdrawal:
    // the first poll after it already finds the listing shared again.
    workshop.offer(&offers_without(CoreFolderBrowse));
    take_until_offered(&mut w, 2);
    workshop.offer(DETAILS_OFFERS);
    take_until_offered(&mut w, 3);
    w.until("the picker ended", |rt| drawn(rt, RECONNECTED));
    w.idle();
    assert!(rect_of(&w.rt, "details-browse-crumb-2").is_none());
    assert_eq!(button(&w.rt, "Add folder"), Some(false));
    add_sends_nothing(&mut w, &workshop, THIRD, visit);
    assert_eq!(asked_of(&workshop, CoreFolderBrowse).len(), reads);
}

/// Takes what the app's sources have delivered, with no frame and so no
/// poll, until the workshop's catalog the app holds is the one numbered
/// `generation`.
fn take_until_offered(w: &mut Paired, generation: u64) {
    for _ in 0..2000 {
        if offered(&w.rt, generation) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
        let s = &mut w.rt.state;
        let live = s.live.as_ref().expect("the app's connection");
        live.take(&mut s.data, &mut s.chat_files);
    }
    panic!("never took the workshop's catalog {generation}");
}

/// The number of the read the picker in `which` has on its way.
fn request_in(w: &Paired, which: WindowId) -> u64 {
    details::picker_in(&w.rt.state, which)
        .and_then(|picker| picker.asked_request())
        .expect("a read on its way")
}

/// The workshop's page `reply` arrives now in the first window for the
/// picker's read numbered `request`, as sent from the page visit and
/// opening of `sent`: the answer of a read the test holds back.
fn page_arrives(w: &mut Paired, sent: &Review<WindowId>, request: u64, reply: Vec<u8>) {
    let (opening, phase) = (sent.opening.clone(), sent.phase);
    let page = alfonso_core::wire::folder_browse::page_reply(Ok(reply));
    w.rt.update(move |s, _| {
        let answer = Answer::Browsed(
            request,
            crate::source::agent_dialogs::details::Browsed::Page(page),
        );
        s.data
            .agent_dialogs
            .replies
            .push(Reply::Details(Box::new(source::Reply {
                opening,
                phase,
                answer,
            })));
    });
    w.until("the answer taken", |rt| {
        rt.state.data.agent_dialogs.replies.is_empty()
    });
    w.idle();
}

/// Opens the third folder by the keys from the workshop's home, with the
/// workshop holding every answer back, and waits until it is asked.
fn third_asked_and_held(w: &mut Paired, workshop: &Recorder) {
    typed(w, "t");
    let reads = asked_of(workshop, CoreFolderBrowse).len();
    workshop.hold();
    press(w, Key::Right);
    w.until("the third folder asked", |_| {
        asked_of(workshop, CoreFolderBrowse).len() == reads + 1
    });
}

#[test]
fn a_read_answered_while_a_reader_covers_the_picker_is_asked_again_once_shown() {
    let (mut w, workshop) = picker_on_workshop(DETAILS_OFFERS, Some(ready()), |_| {});
    open_picker(&mut w);
    into_home(&mut w);
    third_asked_and_held(&mut w, &workshop);
    let reads = asked_of(&workshop, CoreFolderBrowse).len();
    let answered = workshop.answered(CoreFolderBrowse.name());
    cover_with_reader(&mut w);
    // Its answer comes while the reader covers the picker, which can't
    // take it.
    workshop.answer();
    w.until("the answer given", |_| {
        workshop.answered(CoreFolderBrowse.name()) > answered
    });
    w.idle();
    assert_eq!(
        asked_of(&workshop, CoreFolderBrowse).len(),
        reads,
        "nothing asked behind the reader"
    );
    w.rt.update(crate::dialog::close);
    w.until("the third folder read again once shown", |rt| {
        drawn(rt, "No folders inside") && button(rt, "Add third") == Some(true)
    });
    w.idle();
    let asked = asked_of(&workshop, CoreFolderBrowse);
    assert_eq!(asked.len(), reads + 1, "asked again once");
    assert_eq!(asked[reads], json!({"path": THIRD}));
    assert_eq!(writes(&workshop, ProjectAddRoot), 0);
}

#[test]
fn a_continuation_cut_off_by_a_cover_keeps_its_rows_and_highlight_and_asks_its_page_again() {
    let more = json!({"path": HOME, "cursor": "c1"});
    let (mut w, workshop) = picker_on_workshop_with(
        DETAILS_OFFERS,
        Some(ready()),
        |workshop| {
            workshop.reply_when(
                CoreFolderBrowse.name(),
                json!({"path": HOME, "cursor": "c1"}),
                page("holder", HOME, &[], &folders(&["gamma"]), None),
            );
        },
        |_| {},
    );
    open_picker(&mut w);
    let which = window(&w, None);
    workshop.hold();
    typed(&mut w, "h");
    press(&mut w, Key::Right);
    w.until("home asked", |rt| {
        details::picker_in(&rt.state, which).is_some_and(|picker| picker.asked_request().is_some())
    });
    // Its first page arrives with a cursor; the next page is asked, and
    // the workshop holds it back.
    let sent = review(&w, which);
    let first = request_in(&w, which);
    page_arrives(
        &mut w,
        &sent,
        first,
        page(
            "holder",
            HOME,
            &[],
            &folders(&["alpha", "beta"]),
            Some("c1"),
        ),
    );
    w.until("the next page asked", |_| {
        asked_of(&workshop, CoreFolderBrowse).contains(&more)
    });
    typed(&mut w, "b");
    let cut_off = request_in(&w, which);
    assert_ne!(cut_off, first);
    cover_with_reader(&mut w);
    w.idle();
    let pages_asked = |workshop: &Recorder| {
        asked_of(workshop, CoreFolderBrowse)
            .iter()
            .filter(|params| **params == more)
            .count()
    };
    assert_eq!(pages_asked(&workshop), 1, "nothing asked behind the reader");
    w.rt.update(crate::dialog::close);
    w.until("the same page asked again", |_| pages_asked(&workshop) == 2);
    let again = request_in(&w, which);
    assert!(again > cut_off);
    // What was read and the highlight stayed.
    let highlight = |w: &Paired| {
        details::picker_in(&w.rt.state, which)
            .and_then(|picker| picker.highlight().map(str::to_owned))
    };
    assert_eq!(highlight(&w).as_deref(), Some("/holder/beta"));
    assert!(drawn(&w.rt, "alpha") && drawn(&w.rt, "beta"));
    // The cut-off page's answer, coming now, is stale and lands nowhere.
    page_arrives(
        &mut w,
        &sent,
        cut_off,
        page("holder", HOME, &[], &folders(&["stale"]), None),
    );
    assert!(!drawn(&w.rt, "stale"));
    assert!(
        details::picker_in(&w.rt.state, which).is_some_and(|picker| picker.complete().is_none())
    );
    workshop.answer();
    w.until("the folder read to its end", |rt| {
        details::picker_in(&rt.state, which).is_some_and(|picker| picker.complete().is_some())
    });
    w.idle();
    let rows: Vec<String> = details::picker_in(&w.rt.state, which)
        .unwrap()
        .rows(None, PROJECT)
        .into_iter()
        .map(|row| row.name)
        .collect();
    assert_eq!(rows, ["alpha", "beta", "gamma"]);
    assert_eq!(highlight(&w).as_deref(), Some("/holder/beta"));
    assert_eq!(pages_asked(&workshop), 2, "once again, no more");
}

#[test]
fn a_picker_reopened_after_access_was_lost_under_a_cover_reads_afresh_and_old_answers_land_nowhere()
{
    let (mut w, workshop) = picker_on_workshop(DETAILS_OFFERS, Some(ready()), |_| {});
    open_picker(&mut w);
    into_home(&mut w);
    third_asked_and_held(&mut w, &workshop);
    let which = window(&w, None);
    let (sent, cut_off) = (review(&w, which), request_in(&w, which));
    let reads = asked_of(&workshop, CoreFolderBrowse).len();
    cover_with_reader(&mut w);
    workshop.offer(&offers_without(CoreFolderBrowse));
    w.until("the listing withdrawn behind the reader", |rt| {
        offered(rt, 2)
    });
    workshop.offer(DETAILS_OFFERS);
    w.until("the listing restored behind the reader", |rt| {
        offered(rt, 3)
    });
    w.rt.update(crate::dialog::close);
    w.until("the ended picker", |rt| drawn(rt, RECONNECTED));
    w.idle();
    assert_eq!(
        asked_of(&workshop, CoreFolderBrowse).len(),
        reads,
        "nothing asked for the ended picker"
    );
    press(&mut w, Key::Escape);
    w.until("the rows", |rt| !picker_open(rt));
    w.until("Add folder… ready", can_open);
    press_enter_on(&mut w, "details-folder-add-there");
    w.until("the places asked afresh", |_| {
        asked_of(&workshop, CoreFolderBrowse).len() == reads + 1
    });
    assert_eq!(asked_of(&workshop, CoreFolderBrowse)[reads], json!({}));
    // The old picker's answer, from its own page visit, lands nowhere.
    page_arrives(
        &mut w,
        &sent,
        cut_off,
        page(
            "stale",
            THIRD,
            &[("holder", HOME)],
            &folders(&["stale"]),
            None,
        ),
    );
    assert!(!drawn(&w.rt, "stale"));
    workshop.answer();
    w.until("the first page", |rt| drawn(rt, "File System"));
    w.idle();
    assert!(!drawn(&w.rt, "stale"));
    assert!(!drawn(&w.rt, "No folders inside"));
    assert!(!drawn(&w.rt, RECONNECTED));
}

#[test]
fn a_second_window_polling_neither_reads_for_a_covered_picker_nor_strands_it() {
    let (mut w, workshop) = picker_on_workshop(DETAILS_OFFERS, Some(ready()), |_| {});
    w.rt.update(|s, _| {
        s.open_test_window("b");
        let b = s.windows.id_of(Some("b"));
        *s.windows.get_mut(b).gate = Gate::settled(crate::gate::now(s));
    });
    open_in(&mut w, Some("b"));
    turn_to(&mut w, Some("b"), Part::Folders);
    open_picker(&mut w);
    into_home(&mut w);
    third_asked_and_held(&mut w, &workshop);
    let reads = asked_of(&workshop, CoreFolderBrowse).len();
    let answered = workshop.answered(CoreFolderBrowse.name());
    cover_with_reader(&mut w);
    // The answer comes while the second window keeps polling.
    workshop.answer();
    until_both(&mut w, "the answer given", |_| {
        workshop.answered(CoreFolderBrowse.name()) > answered
    });
    for _ in 0..30 {
        until_both(&mut w, "a poll of both windows", |_| true);
    }
    assert_eq!(
        asked_of(&workshop, CoreFolderBrowse).len(),
        reads,
        "nothing asked for the covered picker"
    );
    w.rt.update(crate::dialog::close);
    until_both(&mut w, "the third folder read again once shown", |rt| {
        drawn(rt, "No folders inside") && button(rt, "Add third") == Some(true)
    });
    for _ in 0..30 {
        until_both(&mut w, "a poll of both windows", |_| true);
    }
    assert_eq!(asked_of(&workshop, CoreFolderBrowse).len(), reads + 1);
}

/// The operations the workshop shares with the details, leaving out `op`.
fn offers_without(op: Op) -> Vec<Op> {
    DETAILS_OFFERS
        .iter()
        .copied()
        .filter(|offered| *offered != op)
        .collect()
}

/// The view number of the picker in the first window.
fn visit_now(w: &Paired) -> u64 {
    details::picker_in(&w.rt.state, window(w, None))
        .expect("the picker")
        .visit()
}

#[test]
fn restored_sharing_leaves_the_ended_picker_inert_until_it_is_opened_again() {
    let (mut w, workshop) = picker_on_workshop(DETAILS_OFFERS, Some(ready()), |_| {});
    open_picker(&mut w);
    into_home(&mut w);
    into_third(&mut w);
    let (_, visit) = shown_now(&w);
    workshop.offer(&offers_without(CoreFolderBrowse));
    w.until("the listing withdrawn", |rt| drawn(rt, NOT_SHARED));
    // Shared again: the picker says the connection changed, and stays
    // ended.
    workshop.offer(DETAILS_OFFERS);
    w.until("the folders shared again", |rt| drawn(rt, RECONNECTED));
    let reads = asked_of(&workshop, CoreFolderBrowse).len();
    w.idle();
    for key in [Key::Left, Key::Down, Key::Right, Key::Enter] {
        press(&mut w, key);
    }
    typed(&mut w, "t");
    w.idle();
    assert!(rect_of(&w.rt, "details-browse-crumb-0").is_none());
    assert!(rect_of(&w.rt, &details::picker_row(0)).is_none());
    assert!(!drawn(&w.rt, "Open folder:"));
    assert_eq!(button(&w.rt, "Add folder"), Some(false));
    add_sends_nothing(&mut w, &workshop, THIRD, visit);
    let ended = visit_now(&w);
    add_sends_nothing(&mut w, &workshop, THIRD, ended);
    assert_eq!(
        asked_of(&workshop, CoreFolderBrowse).len(),
        reads,
        "nothing read"
    );

    // Closed and opened again, it reads the first page afresh, once.
    press(&mut w, Key::Escape);
    w.until("the rows", |rt| !picker_open(rt));
    open_picker(&mut w);
    let asked = asked_of(&workshop, CoreFolderBrowse);
    assert_eq!(asked.len(), reads + 1);
    assert_eq!(asked[reads], json!({}));
    assert_eq!(writes(&workshop, ProjectAddRoot), 0);
}

/// The workshop's registry, decoded, with `PROJECT` holding `roots`, made
/// without a folder when `rootless`, or left out when not `listed`.
fn decoded_registry(
    roots: &[&str],
    rootless: bool,
    listed: bool,
) -> alfonso_core::wire::projects::Listing {
    let mut reply: Value = serde_json::from_slice(&registry(roots, rootless)).unwrap();
    if !listed {
        let gallery = reply["result"]["projects"][1].clone();
        reply["result"]["projects"] = json!([gallery]);
    }
    alfonso_core::wire::projects::listing(&bytes(&reply)).expect("a registry")
}

/// The registry the Folders row holds changes to `changed` while the Add
/// of the third folder waits before its last checks: nothing is sent, then
/// or later.
fn registry_changes_while_adding(what: &str, changed: alfonso_core::wire::projects::Listing) {
    let (mut w, workshop) = picker_on_workshop(DETAILS_OFFERS, Some(ready()), |_| {});
    open_picker(&mut w);
    into_home(&mut w);
    into_third(&mut w);
    workshop.hold_changes();
    press_enter_on(&mut w, "details-browse-add");
    w.until("the Add waiting", |_| workshop.changes_waiting() == 1);
    let which = window(&w, None);
    w.rt.update(move |s, _| details::replace_registry(s, which, changed));
    w.idle();
    workshop.release_changes();
    w.idle();
    w.idle();
    assert_eq!(writes(&workshop, ProjectAddRoot), 0, "{what}");
    assert_eq!(
        crate::gate::take_authorized().len(),
        1,
        "{what}: the one press, spent"
    );
    assert_ne!(button(&w.rt, "Add third"), Some(true), "{what}");
}

#[test]
fn a_registry_that_changes_while_the_add_waits_sends_nothing_then_or_later() {
    for (what, roots, rootless, listed) in [
        (
            "the folder in the project",
            &[FIRST, SECOND, THIRD][..],
            false,
            true,
        ),
        ("the project made without folders", &[][..], true, true),
        ("the project gone", &[FIRST, SECOND][..], false, false),
    ] {
        registry_changes_while_adding(what, decoded_registry(roots, rootless, listed));
    }
}

#[test]
fn a_link_replaced_while_the_add_waits_sends_nothing_on_either_link_and_clears_the_picker() {
    let (mut w, workshop) = picker_on_workshop(DETAILS_OFFERS, Some(ready()), |_| {});
    open_picker(&mut w);
    into_home(&mut w);
    into_third(&mut w);
    let generation =
        w.rt.state
            .data
            .computer_bindings
            .get(WORKSHOP)
            .unwrap()
            .number;
    workshop.hold_changes();
    press_enter_on(&mut w, "details-browse-add");
    w.until("the Add waiting", |_| workshop.changes_waiting() == 1);
    let replacement = computer(&[&focus_agent()]);
    replacement.offer(DETAILS_OFFERS);
    let relinked = Arc::clone(&replacement);
    w.rt.update(move |s, _| {
        s.data.links.stand_in(
            &[(WORKSHOP, WORKSHOP_BOX)],
            [(WORKSHOP.to_owned(), Some(relinked.link()))],
        );
    });
    w.until("the workshop's new link", |rt| {
        rt.state
            .data
            .computer_bindings
            .get(WORKSHOP)
            .is_some_and(|link| link.number != generation)
    });
    w.until("the picker cleared", |rt| drawn(rt, RECONNECTED));
    assert!(rect_of(&w.rt, "details-browse-crumb-0").is_none());
    assert!(!drawn(&w.rt, "Open folder:"));
    assert!(!drawn(&w.rt, "third"));
    workshop.release_changes();
    w.idle();
    w.idle();
    assert_eq!(writes(&workshop, ProjectAddRoot), 0);
    assert_eq!(writes(&replacement, ProjectAddRoot), 0);
    assert!(
        asked_of(&replacement, CoreFolderBrowse).is_empty(),
        "nothing of the old picker is read over the new link"
    );
}

#[test]
fn a_pointer_press_on_add_sends_the_one_add_to_the_holder() {
    let (mut w, workshop) = picker_on_workshop(DETAILS_OFFERS, Some(ready()), |_| {});
    open_picker(&mut w);
    into_home(&mut w);
    into_third(&mut w);
    workshop.replace_reply_when(
        ProjectsEnumerate.name(),
        json!({}),
        &registry(&[FIRST, SECOND, THIRD], false),
    );
    click(&mut w, "details-browse-add");
    w.until("the list read again with the folder", |rt| {
        !picker_open(rt) && drawn(rt, THIRD)
    });
    w.idle();
    assert_eq!(
        asked_of(&workshop, ProjectAddRoot),
        [json!({"projectId": PROJECT, "root": THIRD})]
    );
    assert_eq!(writes(&workshop, ProjectAddRoot), 1);
    assert!(
        !w.here
            .asked()
            .iter()
            .any(|asked| asked.method == ProjectAddRoot.name())
    );
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1, "one click, one change");
    assert_eq!(authorized[0].kind, ProjectAddRoot.name());
    assert!(
        authorized[0].target.contains(WORKSHOP),
        "{:?}",
        authorized[0]
    );
}

#[test]
fn a_page_that_promises_more_but_lists_nothing_new_stops_with_try_again_and_no_add() {
    let (mut w, workshop) = picker_on_workshop_with(
        DETAILS_OFFERS,
        Some(ready()),
        |workshop| {
            workshop.reply_when(
                CoreFolderBrowse.name(),
                json!({"path": HOME}),
                page("holder", HOME, &[], &[], Some("more")),
            );
        },
        |_| {},
    );
    open_picker(&mut w);
    typed(&mut w, "h");
    press(&mut w, Key::Right);
    w.until("the stopped read", |rt| {
        drawn(rt, "Couldn’t load this folder from Workshop.")
    });
    w.idle();
    assert_eq!(
        asked_of(&workshop, CoreFolderBrowse).len(),
        2,
        "nothing read on past it"
    );
    assert_eq!(button(&w.rt, "Try again"), Some(true));
    assert_eq!(button(&w.rt, "Add holder"), Some(false));
    // Try again reads the folder afresh from its first page, once.
    press_enter_on(&mut w, "details-browse-again");
    w.until("the folder read again", |_| {
        asked_of(&workshop, CoreFolderBrowse).len() == 3
    });
    w.idle();
    let asked = asked_of(&workshop, CoreFolderBrowse);
    assert_eq!(asked.len(), 3);
    assert_eq!(asked[2], json!({"path": HOME}));
    assert_eq!(writes(&workshop, ProjectAddRoot), 0);
}

#[test]
fn a_move_while_the_picker_is_open_says_so_and_adds_nothing() {
    let (mut w, workshop) = picker_on_workshop(DETAILS_OFFERS, Some(ready()), |_| {});
    open_picker(&mut w);
    into_home(&mut w);
    into_third(&mut w);
    let (_, visit) = shown_now(&w);
    let agent = w.agent.clone();
    w.hold_here(&agent);
    w.until("the move said", |rt| drawn(rt, "moved to this computer"));
    assert_eq!(button(&w.rt, "Add folder"), Some(false));
    let asked = asked_of(&workshop, CoreFolderBrowse).len();
    press(&mut w, Key::Left);
    w.idle();
    assert_eq!(
        asked_of(&workshop, CoreFolderBrowse).len(),
        asked,
        "nothing more read"
    );
    let drawn_on = review(&w, window(&w, None));
    w.rt.update(move |s, tx| details::press_add(s, tx, &drawn_on, THIRD, visit));
    w.idle();
    assert!(crate::gate::take_authorized().is_empty());
    assert_eq!(writes(&workshop, ProjectAddRoot), 0);
}

#[test]
fn highlighting_and_cancelling_send_nothing_and_give_the_keyboard_back() {
    let (mut w, workshop) = picker_on_workshop(DETAILS_OFFERS, Some(ready()), |_| {});
    open_picker(&mut w);
    press(&mut w, Key::Down);
    press(&mut w, Key::Down);
    press(&mut w, Key::Up);
    typed(&mut w, "f");
    press(&mut w, Key::Escape);
    w.until("the rows", |rt| !picker_open(rt));
    focus_lands(&mut w, "details-folder-add-there");
    let asked = asked_of(&workshop, CoreFolderBrowse).len();

    // Cancel, pressed with the pointer, does the same.
    open_picker(&mut w);
    into_home(&mut w);
    click(&mut w, "details-browse-cancel");
    w.until("the rows again", |rt| !picker_open(rt));
    focus_lands(&mut w, "details-folder-add-there");
    w.idle();
    // Two openings, one folder: nothing read since, and nothing sent.
    assert_eq!(asked_of(&workshop, CoreFolderBrowse).len(), asked + 2);
    assert_eq!(writes(&workshop, ProjectAddRoot), 0);
    assert!(crate::gate::take_authorized().is_empty());
}

/// Clicks the middle of what is keyed `key`.
fn click(w: &mut Paired, key: &str) {
    let [x, y, width, height] = rect_of(&w.rt, key).unwrap_or_else(|| panic!("{key} drawn"));
    let (x, y) = (x + width / 2., y + height / 2.);
    w.rt.pointer_move(x, y);
    w.rt.pointer_down(x, y);
    w.rt.frame(0.);
    w.rt.pointer_up(x, y);
    settle(&mut w.rt, 2);
}

#[test]
fn a_click_and_the_keys_open_the_same_folder() {
    let (mut w, workshop) = picker_on_workshop(DETAILS_OFFERS, Some(ready()), |_| {});
    open_picker(&mut w);
    let home_row = details::picker_in(&w.rt.state, window(&w, None))
        .map(|picker| {
            picker
                .rows(None, PROJECT)
                .iter()
                .position(|row| row.path == HOME)
                .expect("home's row")
        })
        .unwrap();
    click(&mut w, &details::picker_row(home_row));
    w.until("home, by the pointer", |rt| drawn(rt, "third"));
    let by_pointer = details::picker_in(&w.rt.state, window(&w, None))
        .unwrap()
        .crumbs();
    press(&mut w, Key::Escape);
    w.until("the rows", |rt| !picker_open(rt));
    open_picker(&mut w);
    for _ in 0..=home_row {
        press(&mut w, Key::Down);
    }
    press(&mut w, Key::Right);
    w.until("home, by the keys", |rt| drawn(rt, "third"));
    let by_keys = details::picker_in(&w.rt.state, window(&w, None))
        .unwrap()
        .crumbs();
    assert_eq!(by_pointer, by_keys);
    let asked = asked_of(&workshop, CoreFolderBrowse);
    assert_eq!(asked[1], asked[3]);
    assert_eq!(asked[1], json!({"path": HOME}));
}

#[test]
fn a_long_folder_is_read_page_after_page_and_a_typed_name_reaches_past_five_hundred() {
    let numbered = |from: usize, to: usize| -> Vec<(String, String)> {
        (from..to)
            .map(|at| (format!("folder {at:03}"), format!("{HOME}/folder-{at:03}")))
            .collect()
    };
    let first = numbered(0, 500);
    let mut rest = numbered(500, 600);
    rest.push(("zebra".into(), format!("{HOME}/zebra")));
    let (mut w, workshop) = picker_on_workshop_with(
        DETAILS_OFFERS,
        Some(ready()),
        move |workshop| {
            // The cursor's page goes first: home's own pattern fits it too.
            workshop.reply_when(
                CoreFolderBrowse.name(),
                json!({"path": HOME, "cursor": "after-500"}),
                page("holder", HOME, &[], &rest, None),
            );
            workshop.reply_when(
                CoreFolderBrowse.name(),
                json!({"path": HOME}),
                page("holder", HOME, &[], &first, Some("after-500")),
            );
        },
        |_| {},
    );
    open_picker(&mut w);
    typed(&mut w, "h");
    press(&mut w, Key::Right);
    w.until("home read to its end", |rt| {
        details::picker_in(&rt.state, rt.state.windows.first_id())
            .is_some_and(|picker| picker.complete().is_some())
    });
    let asked = asked_of(&workshop, CoreFolderBrowse);
    // The continuation carries the workshop's cursor for the same folder,
    // once, and no page size.
    assert_eq!(asked.len(), 3);
    assert_eq!(asked[2], json!({"path": HOME, "cursor": "after-500"}));
    assert!(asked.iter().all(|params| params.get("limit").is_none()));
    // Typed letters reach the row after five hundred, which comes into
    // sight and takes the keyboard without the person scrolling.
    typed(&mut w, "z");
    focus_lands(&mut w, &details::picker_row(600));
    w.until("zebra in sight", |rt| drawn(rt, "zebra"));
    assert_eq!(
        details::picker_in(&w.rt.state, window(&w, None))
            .and_then(|picker| picker.highlight().map(str::to_owned)),
        Some(format!("{HOME}/zebra"))
    );
    // Highlighting it sent nothing and named nothing to add.
    assert_eq!(button(&w.rt, "Add holder"), Some(true));
    assert_eq!(writes(&workshop, ProjectAddRoot), 0);
}

#[test]
fn leaving_a_folder_mid_read_applies_none_of_it_and_reads_no_more() {
    let (mut w, workshop) = picker_on_workshop_with(
        DETAILS_OFFERS,
        Some(ready()),
        |workshop| {
            workshop.reply_when(
                CoreFolderBrowse.name(),
                json!({"path": HOME}),
                page(
                    "holder",
                    HOME,
                    &[],
                    &folders(&["stale-one", "stale-two"]),
                    Some("more"),
                ),
            );
        },
        |_| {},
    );
    open_picker(&mut w);
    workshop.hold();
    typed(&mut w, "h");
    press(&mut w, Key::Right);
    w.until("home asked", |_| {
        asked_of(&workshop, CoreFolderBrowse).len() == 2
    });
    // The person goes back up before home answers.
    press(&mut w, Key::Left);
    w.until("the first page asked again", |_| {
        asked_of(&workshop, CoreFolderBrowse).len() == 3
    });
    workshop.answer();
    w.until("the first page again", |rt| drawn(rt, "File System"));
    w.idle();
    assert!(!drawn(&w.rt, "stale-one"));
    assert!(
        asked_of(&workshop, CoreFolderBrowse)
            .iter()
            .all(|params| params.get("cursor").is_none()),
        "no page of the folder left is read on"
    );
}

#[test]
fn a_refused_add_keeps_the_picker_open_and_names_the_owner() {
    let (mut w, workshop) = picker_on_workshop(DETAILS_OFFERS, Some(ready()), |workshop| {
        workshop.replace_answer(
            ProjectAddRoot.name(),
            json!({"root": THIRD}),
            Err(PairedError::Refused {
                code: "root_conflict".into(),
                message: "root_conflict".into(),
                detail: Some(json!({"project_id": GALLERY})),
            }),
        );
    });
    open_picker(&mut w);
    into_home(&mut w);
    into_third(&mut w);
    press_enter_on(&mut w, "details-browse-add");
    w.until("the refusal", |rt| {
        drawn(
            rt,
            "This folder belongs to the project Gallery. Choose another folder.",
        )
    });
    assert!(picker_open(&w.rt));
    assert_eq!(button(&w.rt, "Add third"), Some(false));
    w.idle();
    assert_eq!(writes(&workshop, ProjectAddRoot), 1);
}

#[test]
fn a_lost_answer_reads_the_list_again_returns_the_keyboard_and_sends_nothing_more() {
    let (mut w, workshop) = picker_on_workshop(DETAILS_OFFERS, Some(ready()), |workshop| {
        workshop.replace_answer(
            ProjectAddRoot.name(),
            json!({"root": THIRD}),
            Err(PairedError::Failed(PairedFailure::TimedOut)),
        );
    });
    open_picker(&mut w);
    into_home(&mut w);
    into_third(&mut w);
    workshop.replace_reply_when(
        ProjectsEnumerate.name(),
        json!({}),
        &registry(&[FIRST, SECOND, THIRD], false),
    );
    press_enter_on(&mut w, "details-browse-add");
    w.until("the list read again", |rt| {
        !picker_open(rt) && drawn(rt, "The change may not have been made.")
    });
    w.until("Add folder… ready again", can_open);
    focus_lands(&mut w, "details-folder-add-there");
    w.idle();
    assert_eq!(writes(&workshop, ProjectAddRoot), 1, "nothing sent again");
}

#[test]
fn waiting_controls_folders_picker_retry() {
    use crate::test_support::waiting::observe;

    let (mut w, workshop) = picker_on_workshop_with(
        DETAILS_OFFERS,
        Some(ready()),
        |workshop| {
            workshop.reply_when(
                CoreFolderBrowse.name(),
                json!({"path": HOME}),
                page("holder", HOME, &[], &[], Some("more")),
            );
        },
        |_| {},
    );
    open_picker(&mut w);
    typed(&mut w, "h");
    press(&mut w, Key::Right);
    w.until("the stopped read", |rt| {
        drawn(rt, "Couldn’t load this folder from Workshop.")
    });
    let key = "details-browse-again";
    workshop.replace_reply_when(
        CoreFolderBrowse.name(),
        json!({"path": HOME}),
        &page("holder", HOME, &[], &folders(&["third"]), None),
    );
    let resume = workshop.pause_reply(CoreFolderBrowse.name());
    w.rt.update(|_, tx| crate::ui::focus(tx, key));
    w.idle();
    let seen = observe(
        &mut w.rt,
        key,
        |_| asked_of(&workshop, CoreFolderBrowse).len() == 3,
        |_| resume.send(()).unwrap(),
        |rt| drawn(rt, "third") && !drawn(rt, "Couldn’t load this folder from Workshop."),
    );
    let moved = seen.while_waiting();
    assert!(moved.is_empty(), "{moved:?}");
    assert!(seen.waits_with_focus(), "{:?}", seen.focus_problem());
    assert_eq!(writes(&workshop, ProjectAddRoot), 0);
}

#[test]
fn waiting_controls_folders_picker_add() {
    use crate::test_support::waiting::observe;

    for lost in [false, true] {
        let (mut w, workshop) = picker_on_workshop(DETAILS_OFFERS, Some(ready()), |workshop| {
            if lost {
                workshop.replace_answer(
                    ProjectAddRoot.name(),
                    json!({"root": THIRD}),
                    Err(PairedError::Failed(PairedFailure::TimedOut)),
                );
            }
        });
        open_picker(&mut w);
        into_home(&mut w);
        into_third(&mut w);
        workshop.replace_reply_when(
            ProjectsEnumerate.name(),
            json!({}),
            &registry(&[FIRST, SECOND, THIRD], false),
        );
        let resume = workshop.pause_reply(ProjectAddRoot.name());
        let key = "details-browse-add";
        w.rt.update(|_, tx| crate::ui::focus(tx, key));
        w.idle();
        let seen = observe(
            &mut w.rt,
            key,
            |_| writes(&workshop, ProjectAddRoot) == 1,
            |_| resume.send(()).unwrap(),
            |rt| {
                !picker_open(rt)
                    && drawn(
                        rt,
                        if lost {
                            "The change may not have been made."
                        } else {
                            THIRD
                        },
                    )
            },
        );
        let moved =
            seen.while_waiting_at(&[key, "details-browse-cancel", "details-browse-refused"]);
        assert!(moved.is_empty(), "lost={lost}: {moved:?}");
        assert!(
            seen.waits_with_focus(),
            "lost={lost}: {:?}",
            seen.focus_problem()
        );
        assert_eq!(writes(&workshop, ProjectAddRoot), 1);
    }
}

/// Runs `act` as a handler of the second window, keyed `b`.
fn in_b(w: &mut Paired, act: impl FnOnce(&mut App, &mut rune::Tx)) {
    w.rt.set_window_key(Some("b"));
    w.rt.update(act);
    w.rt.set_window_key(None);
}

/// A key the second window's picker takes.
fn key_in_b(w: &mut Paired, key: Key) {
    in_b(w, move |s, tx| {
        details::picker_key(
            s,
            &KeyEvent {
                key,
                mods: Mods::default(),
            },
            tx,
        );
    });
}

/// Draws frames, and runs the second window's dialog poll, which takes
/// its replies and starts its reads, until `ready` holds, for at most ten
/// seconds.
fn until_both(w: &mut Paired, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        in_b(w, |s, tx| {
            crate::dialog::poll_agent_dialogs(s, tx);
        });
        w.rt.frame(0.);
        if ready(&w.rt) {
            return;
        }
        assert!(std::time::Instant::now() < deadline, "never saw {what}");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[test]
fn two_windows_follow_their_own_pickers_and_one_add_holds_the_folder_for_both() {
    let (mut w, workshop) = picker_on_workshop(DETAILS_OFFERS, Some(ready()), |_| {});
    w.rt.update(|s, _| {
        s.open_test_window("b");
        let b = s.windows.id_of(Some("b"));
        *s.windows.get_mut(b).gate = Gate::settled(crate::gate::now(s));
    });
    open_in(&mut w, Some("b"));
    turn_to(&mut w, Some("b"), Part::Folders);
    let (a, b) = (window(&w, None), window(&w, Some("b")));
    open_picker(&mut w);
    until_both(&mut w, "b's Add folder… ready", |rt| {
        details::opener_ready(&rt.state, b)
    });
    in_b(&mut w, details::open_picker);
    let places_of = |rt: &Runtime<App>, which| {
        details::picker_in(&rt.state, which).is_some_and(|picker| {
            !picker.rows(None, PROJECT).is_empty() && picker.shown_path().is_none()
        })
    };
    until_both(&mut w, "both first pages", |rt| {
        places_of(rt, a) && places_of(rt, b)
    });
    assert_eq!(asked_of(&workshop, CoreFolderBrowse).len(), 2);

    // A's folder lands in A alone.
    into_home(&mut w);
    into_third(&mut w);
    assert!(places_of(&w.rt, b), "b still shows the first page");
    key_in_b(&mut w, Key::Text("h".into()));
    key_in_b(&mut w, Key::Right);
    until_both(&mut w, "b's home", |rt| {
        details::picker_in(&rt.state, b).is_some_and(|picker| picker.complete().is_some())
    });
    key_in_b(&mut w, Key::Text("t".into()));
    key_in_b(&mut w, Key::Enter);
    until_both(&mut w, "b's third", |rt| {
        details::picker_in(&rt.state, b)
            .is_some_and(|picker| picker.complete().is_some_and(|listed| listed.path == THIRD))
    });

    // A's Add waits to be sent: B can't add the same folder meanwhile.
    workshop.hold_changes();
    press_enter_on(&mut w, "details-browse-add");
    w.until("A's Add waiting", |_| workshop.changes_waiting() == 1);
    drop(crate::gate::take_authorized());
    let visit_b = details::picker_in(&w.rt.state, b).unwrap().visit();
    let drawn_b = review(&w, b);
    in_b(&mut w, move |s, tx| {
        details::press_add(s, tx, &drawn_b, THIRD, visit_b)
    });
    assert!(crate::gate::take_authorized().is_empty());
    workshop.release_changes();
    until_both(&mut w, "A's Add sent", |_| {
        writes(&workshop, ProjectAddRoot) == 1
    });
    w.idle();
    assert_eq!(writes(&workshop, ProjectAddRoot), 1, "one folder, one Add");
}
