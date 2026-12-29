use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use alfonso_core::views::{self, PageAction, PageInfo, SavedViews};
use rune::{Key, KeyEvent, Mods, Runtime};

use super::{App, click, keyboard_at, press_key, press_text, rect_of, settle, window_of};

mod lock;
mod saved_layouts;
mod tabs;

fn window() -> Runtime<App> {
    window_of((1728., 1080.))
}

fn titles(rt: &Runtime<App>) -> Vec<&str> {
    rt.state
        .views()
        .iter()
        .filter(|view| view.is_page())
        .map(|view| view.title())
        .collect()
}

fn tab(rt: &mut Runtime<App>, index: usize) {
    let id = &rt.state.views()[index].id;
    let rect = rect_of(rt, &format!("view-{id}")).expect("tab is drawn");
    click(rt, rect);
}

fn shortcut(rt: &mut Runtime<App>, key: char, shift: bool) {
    rt.key(KeyEvent {
        key: Key::Command(key),
        mods: Mods {
            cmd: true,
            shift,
            ..Mods::default()
        },
    });
    settle(rt, 3);
}

fn option(rt: &mut Runtime<App>, label: &str) {
    let rect = rt
        .elements()
        .into_iter()
        .find(|e| e.role == "option" && e.label.as_deref() == Some(label) && !e.exiting)
        .unwrap_or_else(|| panic!("no menu option named {label}"))
        .rect;
    click(rt, rect);
    settle(rt, 3);
}

fn command(rt: &mut Runtime<App>, action: PageAction) {
    let title = action.command_title(rt.state.view_of(crate::state::FIRST).title());
    shortcut(rt, 'k', false);
    press_text(rt, &title);
    settle(rt, 3);
    option(rt, &title);
}

fn notice(rt: &Runtime<App>, line: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| e.role == "status" && e.label.as_deref() == Some(line) && !e.exiting)
}

fn has_templates(rt: &Runtime<App>) {
    let expected = ["Focus", "Chats", "Fleet", "Blank"];
    let actual: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| e.role == "option" && e.path.contains("command-list") && !e.exiting)
        .filter_map(|e| e.label)
        .collect();
    assert_eq!(actual, expected);
}

fn add_walk(rt: &mut Runtime<App>) {
    let plus = rect_of(rt, "new-page").unwrap();
    click(rt, plus);
    has_templates(rt);
    option(rt, "Focus");
    assert_eq!(titles(rt), ["Focus", "Focus 2", "Chats", "Fleet"]);
    assert_eq!(rt.state.view_of(crate::state::FIRST).title(), "Focus 2");
    assert_eq!(
        keyboard_at(rt),
        None,
        "the new page hands focus to the window"
    );
    press_key(rt, Key::Tab);
    assert_eq!(keyboard_at(rt), Some(crate::holder::pane_key(1)));
    shortcut(rt, 't', false);
    has_templates(rt);
    press_key(rt, Key::Down);
    press_key(rt, Key::Enter);
    settle(rt, 3);
    assert_eq!(rt.state.view_of(crate::state::FIRST).title(), "Chats 2");
    assert_eq!(
        titles(rt),
        ["Focus", "Focus 2", "Chats 2", "Chats", "Fleet"]
    );
    let candidates = rt.state.group_candidates();
    assert_eq!(
        rt.state
            .view_of(crate::state::FIRST)
            .root
            .groups()
            .first()
            .unwrap()
            .1,
        candidates[0]
    );
}

#[test]
fn the_plus_and_shortcut_open_templates_and_a_pick_adds_a_unique_page_after_this_one() {
    add_walk(&mut window());
}

fn rename_walk(rt: &mut Runtime<App>) {
    command(rt, PageAction::Rename);
    assert_eq!(
        keyboard_at(rt).as_deref(),
        Some(crate::dialog::rename_page::FIELD)
    );
    press_text(rt, "  My page  ");
    press_key(rt, Key::Enter);
    assert_eq!(
        rt.state.view_of(crate::state::FIRST).title(),
        "My page",
        "the old title was selected"
    );
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.role == "tab" && e.label.as_deref() == Some("My page"))
    );

    command(rt, PageAction::Rename);
    press_text(rt, "   ");
    press_key(rt, Key::Enter);
    assert_eq!(rt.state.view_of(crate::state::FIRST).title(), "My page");
    assert!(rt.state.windows.first().dialog.is_none());

    command(rt, PageAction::Rename);
    press_text(rt, "Never kept");
    press_key(rt, Key::Escape);
    let discard = rect_of(rt, crate::dialog::discard::DISCARD).expect("the question");
    click(rt, discard);
    assert_eq!(rt.state.view_of(crate::state::FIRST).title(), "My page");

    command(rt, PageAction::Rename);
    rt.update(|s, _| s.show_page("Fleet"));
    press_text(rt, "The page the dialog opened on");
    let rename = rect_of(rt, "rename-page").unwrap();
    click(rt, rename);
    assert_eq!(rt.state.view_of(crate::state::FIRST).title(), "Fleet");
    assert!(titles(rt).contains(&"The page the dialog opened on"));
}

#[test]
fn rename_changes_the_tab_unless_blank_or_escaped_and_stays_with_its_original_page() {
    rename_walk(&mut window());
}

fn duplicate_walk(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        s.edit_shown(|page| {
            page.edit_root(|root| {
                let group = root.groups()[0].0;
                let root = root.group_mut(group).unwrap().1;
                let views::Node::Split { children, .. } = root else {
                    panic!("a split")
                };
                children[0].size = views::Extent::Fr(31.);
            })
        })
    });
    let original = rt.state.view_of(crate::state::FIRST).clone();
    let at = rt.state.shown_index(None);
    command(rt, PageAction::Duplicate);
    assert_eq!(rt.state.shown_index(None), at + 1);
    assert_eq!(rt.state.view_of(crate::state::FIRST).root, original.root);
    assert_eq!(
        rt.state.view_of(crate::state::FIRST).title(),
        format!("{} copy", original.title())
    );
    assert_ne!(rt.state.view_of(crate::state::FIRST).id, original.id);
}

#[test]
fn a_copy_keeps_the_panes_and_sizes_and_stands_after_its_original() {
    duplicate_walk(&mut window());
}

fn move_walk(rt: &mut Runtime<App>) {
    tab(rt, 0);
    let id = rt.state.view_of(crate::state::FIRST).id.clone();
    command(rt, PageAction::MoveLeft);
    assert_eq!(rt.state.shown_index(None), 0);
    command(rt, PageAction::MoveRight);
    assert_eq!(rt.state.shown_index(None), 1);
    assert_eq!(rt.state.view_of(crate::state::FIRST).id, id);
    command(rt, PageAction::MoveLeft);
    assert_eq!(rt.state.shown_index(None), 0);
    assert_eq!(rt.state.view_of(crate::state::FIRST).id, id);
    rt.update(|s, tx| s.open_view_keyed("Rooms", tx));
    let at = rt.state.shown_index(None);
    let ids = views::page_ids(rt.state.views());
    rt.update(|s, tx| crate::pages::act(s, PageAction::MoveRight, tx));
    assert_eq!(rt.state.shown_index(None), at);
    assert_eq!(views::page_ids(rt.state.views()), ids);
}

#[test]
fn moving_stops_at_the_end_keeps_the_tab_showing_and_does_not_move_a_place() {
    move_walk(&mut window());
}

fn close_walk(rt: &mut Runtime<App>) {
    tab(rt, 1);
    let title = rt.state.view_of(crate::state::FIRST).title().to_string();
    let key = rt.state.view_of(crate::state::FIRST).id.clone();
    let before = titles(rt)[0].to_string();
    command(rt, PageAction::Close);
    assert_eq!(rt.state.view_of(crate::state::FIRST).title(), before);
    assert!(notice(
        rt,
        &views::closed_notice(&title, &crate::pages::reopen_key())
    ));
    assert_eq!(keyboard_at(rt), None);
    press_key(rt, Key::Tab);
    assert!(keyboard_at(rt).is_some());
    shortcut(rt, 'T', true);
    assert_eq!(
        (
            rt.state.shown_index(None),
            rt.state.view_of(crate::state::FIRST).id.as_str()
        ),
        (1, key.as_str())
    );
    assert_eq!(keyboard_at(rt), None);
    press_key(rt, Key::Tab);
    assert!(keyboard_at(rt).is_some());
}

#[test]
fn closing_shows_the_previous_page_and_the_key_reopens_the_closed_tab_in_place() {
    close_walk(&mut window());
}

#[test]
fn the_last_page_stays_and_the_notice_says_why_then_expires() {
    let mut rt = window();
    command(&mut rt, PageAction::Close);
    assert_eq!(
        rt.state.view_of(crate::state::FIRST).title(),
        "Chats",
        "the first tab's right neighbour remains"
    );
    command(&mut rt, PageAction::Close);
    assert_eq!(titles(&rt), ["Fleet"]);
    command(&mut rt, PageAction::Close);
    assert_eq!(titles(&rt), ["Fleet"]);
    assert_eq!(rt.state.view_of(crate::state::FIRST).title(), "Fleet");
    assert!(notice(&rt, views::LAST_PAGE_NOTICE));
    rt.frame(5.1);
    assert!(!notice(&rt, views::LAST_PAGE_NOTICE));
}

fn reset_walk(rt: &mut Runtime<App>) {
    let showing: Vec<_> = rt
        .state
        .model
        .agents
        .iter()
        .rev()
        .take(3)
        .map(|a| a.id.clone())
        .collect();
    assert_eq!(showing.len(), 3);
    rt.update(|s, _| {
        s.show_page("Transcripts");
        s.edit_shown(|page| {
            let mut root = page.root.clone();
            let ids = root.groups();
            let fourth = ids[3].0;
            assert!(root.remove_group(fourth));
            for ((id, _), agent) in ids.into_iter().zip(&showing) {
                root.set_agent(id, agent);
            }
            page.install_root(root, true);
        });
    });
    let before = rt.state.view_of(crate::state::FIRST).root.shape();
    command(rt, PageAction::Reset);
    assert_ne!(rt.state.view_of(crate::state::FIRST).root.shape(), before);
    assert_eq!(
        rt.state.view_of(crate::state::FIRST).root.shape(),
        views::Pages::initial(None)
            .get("Transcripts")
            .unwrap()
            .root
            .shape()
    );
    let after: Vec<_> = rt
        .state
        .view_of(crate::state::FIRST)
        .root
        .groups()
        .into_iter()
        .map(|(_, agent)| agent)
        .collect();
    assert_eq!(&after[..3], &showing);
    assert!(!rt.state.view_of(crate::state::FIRST).customized);
}

#[test]
fn reset_restores_the_template_and_keeps_its_alfonsos_in_order() {
    reset_walk(&mut window());
}

struct Config(PathBuf);

impl Config {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "alfonso-pages-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn file(&self) -> PathBuf {
        self.0.join("views.json")
    }
    fn open(&self, rt: &mut Runtime<App>, scripted: bool) {
        configure(rt, &self.0, scripted);
    }
}

impl Drop for Config {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn configure(rt: &mut Runtime<App>, folder: &Path, scripted: bool) {
    rt.update(|s, _| {
        let (file, saved) = crate::views::ViewsFile::open(Some(folder), scripted);
        *s.views_file = file;
        if let Some(saved) = saved {
            *s.windows.first_mut().rail_open = saved.rail_open;
            *s.windows.first_mut().rail_list = saved.rail_list();
            *s.windows.first_mut().focus = saved.focus.clone().unwrap_or_default();
            s.windows.first_mut().pages.shown.clear();
            s.replace_pages(views::Pages::initial(Some(saved)));
        }
        if scripted {
            s.windows.first_mut().gate.look_only();
        }
    });
    settle(rt, 3);
}

fn assert_saved(rt: &Runtime<App>, folder: &Config) -> SavedViews {
    let text = std::fs::read_to_string(folder.file()).unwrap();
    let saved = SavedViews::from_text(&text).unwrap();
    assert!(saved.pages);
    assert_eq!(saved.views, shared(rt));
    saved
}

/// The pages every window shows, as the views file holds them.
fn shared(rt: &Runtime<App>) -> Vec<views::SavedView> {
    rt.state
        .views()
        .iter()
        .map(|page| views::SavedView::clone(page))
        .collect()
}

#[test]
fn each_page_change_is_saved_and_a_restarted_window_reads_it() {
    let folder = Config::new();
    let original = br#"{ "views": [ { "name": "Focus", "title": "My Alpha", "root": {"type":"pane", "id":1, "component":"empty"} } ], "focus":"agent_1", "rail_open":true, "rail_places":136 }"#;
    std::fs::write(folder.file(), original).unwrap();
    let mut rt = window();
    folder.open(&mut rt, false);
    assert_eq!(rt.state.view_of(crate::state::FIRST).title(), "My Alpha");
    shortcut(&mut rt, 't', false);
    option(&mut rt, "Blank");
    assert_saved(&rt, &folder);
    command(&mut rt, PageAction::Rename);
    press_text(&mut rt, "Beta");
    press_key(&mut rt, Key::Enter);
    assert_saved(&rt, &folder);
    command(&mut rt, PageAction::Duplicate);
    assert_saved(&rt, &folder);
    command(&mut rt, PageAction::MoveRight);
    assert_saved(&rt, &folder);
    let at = &rt.state.view_of(crate::state::FIRST).id;
    let from = rect_of(&rt, &format!("view-{at}")).unwrap();
    let to = rect_of(&rt, &format!("view-{}", rt.state.views()[1].id)).unwrap();
    rt.pointer_move(from[0] + 10., from[1] + 10.);
    rt.pointer_down(from[0] + 10., from[1] + 10.);
    rt.pointer_move(to[0] + 10., to[1] + 10.);
    rt.pointer_up(to[0] + 10., to[1] + 10.);
    settle(&mut rt, 3);
    assert_eq!(
        rt.state.shown_index(None),
        1,
        "the dragged page stays showing at its new place"
    );
    assert_saved(&rt, &folder);
    command(&mut rt, PageAction::Close);
    assert_saved(&rt, &folder);
    shortcut(&mut rt, 'T', true);
    assert_saved(&rt, &folder);
    command(&mut rt, PageAction::Reset);
    let saved = assert_saved(&rt, &folder);
    assert_eq!(saved.rail_places, Some(136));

    let mut restarted = window();
    folder.open(&mut restarted, false);
    assert_eq!(shared(&restarted), shared(&rt));
    assert_eq!(titles(&restarted), titles(&rt));
}

#[test]
fn a_script_driven_window_writes_no_views_file() {
    let folder = Config::new();
    let mut rt = window();
    folder.open(&mut rt, true);
    shortcut(&mut rt, 't', false);
    option(&mut rt, "Blank");
    assert_eq!(
        rt.state.view_of(crate::state::FIRST).title(),
        "Blank",
        "the script really changed the pages"
    );
    assert!(!folder.file().exists());
}

#[test]
fn a_layout_reshape_is_saved_to_the_views_file() {
    let folder = Config::new();
    let mut rt = window();
    let contents = SavedViews {
        views: shared(&rt),
        pages: true,
        focus: Some(rt.state.windows.first().focus.clone()),
        rail_open: *rt.state.windows.first().rail_open,
        scope: None,
        rail_places: None,
        rail_place_rows: None,
    }
    .to_text()
    .unwrap();
    std::fs::write(folder.file(), &contents).unwrap();
    folder.open(&mut rt, false);
    let before = rt.state.view_of(crate::state::FIRST).root.clone();
    super::layout_mode::split(&mut rt);
    assert_ne!(rt.state.view_of(crate::state::FIRST).root, before);
    let saved = assert_saved(&rt, &folder);
    assert!(saved.views[rt.state.shown_index(None)].customized);
    command(&mut rt, PageAction::Reset);
    assert_eq!(rt.state.view_of(crate::state::FIRST).root, before);
    assert!(!assert_saved(&rt, &folder).views[rt.state.shown_index(None)].customized);
}

#[test]
fn a_script_driven_layout_reshape_writes_no_views_file() {
    let folder = Config::new();
    let mut rt = window();
    folder.open(&mut rt, true);
    let before = rt.state.view_of(crate::state::FIRST).root.clone();
    super::layout_mode::split(&mut rt);
    assert_ne!(
        rt.state.view_of(crate::state::FIRST).root,
        before,
        "the script reshaped the view"
    );
    assert!(!folder.file().exists(), "a script wrote the views file");
}

#[test]
fn only_an_interactive_window_moves_an_unreadable_views_file_aside() {
    let folder = Config::new();
    std::fs::write(folder.file(), "half a file").unwrap();
    let mut rt = window();
    folder.open(&mut rt, true);
    assert!(folder.file().exists());
    assert!(!folder.file().with_extension("unreadable.json").exists());
    folder.open(&mut rt, false);
    assert_eq!(
        std::fs::read_to_string(folder.file().with_extension("unreadable.json")).unwrap(),
        "half a file"
    );
}

#[test]
fn right_click_selects_the_tab_and_opens_its_menu_for_both_title_bars() {
    for (frame, key) in [
        (crate::state::Frame::Own, "view-Fleet"),
        (crate::state::Frame::Kit, "t-Fleet"),
    ] {
        let mut rt = window();
        rt.update(|s, _| *s.frame = frame);
        settle(&mut rt, 3);
        let [x, y, w, h] = rect_of(&rt, key).unwrap();
        let (x, y) = (x + w / 2., y + h / 2.);
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        settle(&mut rt, 3);
        assert_eq!(rt.state.view_of(crate::state::FIRST).title(), "Fleet");
        let menu = rect_of(&rt, crate::menu::SURFACE).expect("the tab opened a short menu");
        assert!(menu[1] >= y, "the menu is anchored below the tab");
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.role == "menuitem" && e.label.as_deref() == Some("Close Fleet"))
        );
        press_key(&mut rt, Key::Down);
        press_key(&mut rt, Key::Enter);
        settle(&mut rt, 3);
        assert_eq!(
            keyboard_at(&rt).as_deref(),
            Some(crate::dialog::rename_page::FIELD)
        );
    }
}

#[test]
fn a_walk_through_page_commands_sends_no_requests() {
    let mut rt = window();
    rt.update(|s, _| {
        s.room_calls = Some(crate::panes::room_posts::Calls {
            sent: Vec::new(),
            post_authorizations: Vec::new(),
            reply: Box::new(|op| panic!("a page command called {op:?}")),
        });
        s.computer_calls = Some(Default::default());
        s.notice_calls = Some(Default::default());
    });
    add_walk(&mut rt);
    duplicate_walk(&mut rt);
    rename_walk(&mut rt);
    move_walk(&mut rt);
    close_walk(&mut rt);
    reset_walk(&mut rt);
    assert!(rt.state.room_calls.as_ref().unwrap().sent.is_empty());
    assert!(rt.state.computer_calls.as_ref().unwrap().sent.is_empty());
    let notices = rt.state.notice_calls.as_ref().unwrap();
    assert!(notices.actions.is_empty());
    assert!(notices.older.is_empty());
}

#[test]
fn a_saved_needs_you_place_opens_as_asks_without_changing_its_id() {
    let folder = Config::new();
    let mut rt = window();
    let old = alfonso_core::panes::needs::SAVED_PLACE_ID;
    let mut saved = SavedViews {
        views: shared(&rt),
        pages: true,
        focus: Some(rt.state.windows.first().focus.clone()),
        rail_open: *rt.state.windows.first().rail_open,
        scope: None,
        rail_places: None,
        rail_place_rows: None,
    };
    saved
        .views
        .iter_mut()
        .find(|view| view.id == old)
        .unwrap()
        .title = Some(old.into());
    let bytes = saved.to_text().unwrap();
    std::fs::write(folder.file(), &bytes).unwrap();

    folder.open(&mut rt, true);
    rt.update(|s, _| s.show_view_keyed(old));
    assert_eq!(rt.state.view_of(crate::state::FIRST).title(), "Asks");
    assert_eq!(std::fs::read_to_string(folder.file()).unwrap(), bytes);

    let mut real = window();
    folder.open(&mut real, false);
    real.update(|s, _| s.show_view_keyed(crate::views::NEEDS_PLACE));
    assert_eq!(real.state.view_of(crate::state::FIRST).title(), "Asks");
    assert_eq!(
        real.state.view_of(crate::state::FIRST).id,
        old,
        "old window placement and history still resolve"
    );
    let migrated = SavedViews::from_text(&std::fs::read_to_string(folder.file()).unwrap()).unwrap();
    assert_eq!(
        migrated
            .views
            .iter()
            .find(|view| view.id == old)
            .unwrap()
            .title(),
        "Asks"
    );
}

/// A views file an earlier build wrote, with the Fleet page as that build's
/// default left it, the stack's cache along the bottom. A window a script
/// drives opens it without that pane and leaves the file as it was; a real
/// window opens it the same way and writes it back without the pane.
#[test]
fn an_old_fleet_page_opens_without_the_stack_strip_and_only_a_real_window_writes_it_back() {
    const OLD: &str = r#"{
  "views": [
    {"name": "Fleet", "template": "Fleet",
     "root": {"type": "split", "axis": "column", "children": [
       {"node": {"type": "pane", "id": 1, "component": "needs"}, "size": {"px": 150.0}},
       {"node": {"type": "pane", "id": 2, "component": "fleet"}, "size": {"fr": 1.0}},
       {"node": {"type": "pane", "id": 3, "component": "stack_cache"}, "size": {"px": 52.0}}
     ]},
     "next_node_id": 4}
  ],
  "next_page_id": 1,
  "pages": true
}"#;
    let folder = Config::new();
    std::fs::write(folder.file(), OLD).unwrap();

    let mut scripted = window();
    folder.open(&mut scripted, true);
    scripted.update(|s, _| s.show_page("Fleet"));
    assert_eq!(
        scripted.state.view_of(crate::state::FIRST).root,
        views::fleet()
    );
    assert_eq!(
        std::fs::read_to_string(folder.file()).unwrap(),
        OLD,
        "a window a script drives saves nothing"
    );

    let mut real = window();
    folder.open(&mut real, false);
    real.update(|s, _| s.show_page("Fleet"));
    assert_eq!(real.state.view_of(crate::state::FIRST).root, views::fleet());
    let written = std::fs::read_to_string(folder.file()).unwrap();
    assert!(
        !written.contains("stack_cache"),
        "the retired pane is not written back"
    );
    let saved = SavedViews::from_text(&written).unwrap();
    let fleet = saved.views.iter().find(|view| view.id == "Fleet").unwrap();
    assert_eq!(fleet.root, views::fleet());
}
