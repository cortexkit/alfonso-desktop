//! The Licenses page as a person reaches and reads it: last in the list,
//! read from its file once and away from the window's thread, a row for each
//! project, and a page for each with its addresses and texts, by pointer and
//! by keyboard alone.

use std::path::PathBuf;

use alfonso_core::gate::Gate;
use alfonso_core::panes::settings::licenses as rules;

use super::edits::{focus, wait_for};
use super::nested::{click_on, label_of, page, shows};
use super::scenes::licenses::{SMALL, large, project};
use super::*;
use crate::panes::document::outside::Action;
use crate::screen_tests::go_in_history;

/// A folder of a test's own, gone when the test is done with it.
struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A notices file of `text` in a folder of its own.
fn file(text: &str) -> (Folder, PathBuf) {
    use std::sync::atomic::{AtomicU32, Ordering};
    static MADE: AtomicU32 = AtomicU32::new(0);
    let folder = std::env::temp_dir().join(format!(
        "alfonso-licenses-{}-{}",
        std::process::id(),
        MADE.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join(rules::FILE);
    std::fs::write(&path, text).unwrap();
    (Folder(folder), path)
}

/// Settings on its first page, with the Licenses page to read `path`.
fn settings(path: PathBuf) -> Runtime<App> {
    let mut rt = window();
    rt.update(|s, _| {
        linked(s);
        sample::setup(s, Page::Appearance);
        s.panes.settings.licenses.file = Some(path);
        s.documents.outside = Some(Vec::new());
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 4);
    rt
}

fn entry(rt: &Runtime<App>) -> String {
    nav_key(pane_id(&rt.state), &Page::Licenses)
}

/// The Licenses page opened from the list, its projects drawn. The links above
/// them are there before the file is read.
fn licenses(text: &str) -> (Folder, Runtime<App>) {
    let (folder, path) = file(text);
    let mut rt = settings(path);
    let entry = entry(&rt);
    click_on(&mut rt, &entry);
    let first = pick_key(pane_id(&rt.state), licenses_page::link_count());
    // The page before may have had a row under the same key, so the row alone
    // doesn't say that the file was read.
    wait_for(&mut rt, |rt| {
        licenses_page::held(&rt.state).is_some() && rect_of(rt, &first).is_some()
    });
    (folder, rt)
}

/// Where the row of `project` stands in the list.
fn row_of(rt: &Runtime<App>, project: &Page) -> usize {
    let anchor = licenses_page::anchor(&rt.state, project).expect("a listed project");
    licenses_page::position(&rt.state, &anchor).unwrap()
}

/// Whether the window is at the row of `project` with the keyboard: the row
/// is picked and drawn in sight, and the pane over the rows holds the keys.
fn at_row(rt: &Runtime<App>, project: &Page) -> bool {
    let pane = pane_id(&rt.state);
    let at = row_of(rt, project);
    let own = views(&rt.state, crate::state::FIRST);
    let [_, top, _, height] = rect_of(rt, &scroll(pane, "page")).expect("the page's rows");
    own.picked == Some(at)
        && focused(rt, &crate::holder::pane_key(pane))
        && rect_of(rt, &pick_key(pane, at))
            .is_some_and(|[_, y, _, h]| y >= top - 0.5 && y + h <= top + height + 0.5)
}

fn opened(rt: &Runtime<App>) -> Vec<Action> {
    rt.state.documents.outside.clone().unwrap()
}

#[test]
fn about_links_open_exactly_once_by_pointer_or_return_and_never_while_looking() {
    let (_folder, path) = file(SMALL);
    let expected = [
        "https://cortexkit.io/support",
        "https://cortexkit.io/privacy",
        "https://cortexkit.io/terms",
    ]
    .map(|url| Action::Web(url.into()));
    for (keyboard, looks_only) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut rt = settings(path.clone());
        rt.update(|s, _| {
            if looks_only {
                s.windows.first_mut().gate.look_only();
            }
        });
        let entry = entry(&rt);
        let pane = pane_id(&rt.state);
        wait_for(&mut rt, |rt| {
            label_of(rt, &entry).as_deref() == Some("About")
        });
        click_on(&mut rt, &entry);
        wait_for(&mut rt, |rt| shows(rt, "Open-source licenses"));
        assert!(shows(&rt, &format!("Alfonso {}", crate::BUILD_VERSION)));
        for (at, title) in ["Support", "Privacy", "Terms"].into_iter().enumerate() {
            let key = pick_key(pane, at);
            assert_eq!(
                label_of(&rt, &key),
                Some(format!("{title}, opens in your browser"))
            );
            if keyboard {
                push(&mut rt, Key::Down);
                assert_eq!(views(&rt.state, crate::state::FIRST).picked, Some(at));
                push(&mut rt, Key::Enter);
            } else {
                click_on(&mut rt, &key);
            }
            assert_eq!(page(&rt), Page::Licenses);
            assert_eq!(
                opened(&rt),
                if looks_only {
                    &[][..]
                } else {
                    &expected[..=at]
                }
            );
        }
    }
}

#[test]
fn about_arrows_go_from_links_to_projects_and_back() {
    let (_folder, path) = file(SMALL);
    let mut rt = settings(path);
    let entry = entry(&rt);
    let pane = pane_id(&rt.state);
    click_on(&mut rt, &entry);
    wait_for(&mut rt, |rt| shows(rt, "alpha"));
    for at in [0, 1, 2, 3, 4] {
        push(&mut rt, Key::Down);
        assert_eq!(views(&rt.state, crate::state::FIRST).picked, Some(at));
    }
    for at in [3, 2, 1, 0] {
        push(&mut rt, Key::Up);
        assert_eq!(views(&rt.state, crate::state::FIRST).picked, Some(at));
    }
    for _ in 0..3 {
        push(&mut rt, Key::Down);
    }
    push(&mut rt, Key::Enter);
    let project = page(&rt);
    assert!(matches!(project, Page::License { .. }));
    let trail = crate::panes::settings::pages::crumb_key(pane, 0);
    assert_eq!(label_of(&rt, &trail), Some(words::back_to("About")));
    click_on(&mut rt, &trail);
    wait_for(&mut rt, |rt| at_row(rt, &project));
    push(&mut rt, Key::Up);
    assert_eq!(views(&rt.state, crate::state::FIRST).picked, Some(2));
}

#[test]
fn about_is_found_in_settings_by_everyday_words() {
    let mut rt = settings("no-such-folder/none".into());
    let finds = |rt: &mut Runtime<App>, text: &str| {
        rt.update(|s, _| views_mut(s, crate::state::FIRST).search = text.into());
        settle(rt, 4);
        search_page::results(&rt.state, rt.state.windows.first_id())
            .unwrap()
            .0
            .found
            .iter()
            .find(|item| {
                item.goal == alfonso_core::panes::settings::search::Goal::Page(Page::Licenses)
            })
            .map(|item| item.title.clone())
    };
    for word in [
        "about",
        "version",
        "support",
        "help",
        "contact",
        "bug",
        "problem",
        "privacy",
        "terms",
        "legal",
        "licenses",
        "open source",
    ] {
        assert_eq!(finds(&mut rt, word).as_deref(), Some("About"), "{word}");
    }
}

#[test]
fn licenses_is_the_last_entry_apart_from_the_modules_and_always_listed() {
    let mut rt = settings("no-such-folder/none".into());
    let entry = entry(&rt);
    let entries = |rt: &Runtime<App>| -> Vec<(String, [f32; 4])> {
        rt.elements()
            .into_iter()
            .filter(|e| !e.exiting)
            .filter_map(|e| Some((e.key.filter(|k| k.starts_with("settings-nav-"))?, e.rect)))
            .filter(|(key, _)| !key.starts_with("settings-nav-module-icon"))
            .collect()
    };
    let drawn = entries(&rt);
    let [.., (before, above), (last, rect)] = drawn.as_slice() else {
        panic!("the list has entries");
    };
    assert_eq!(last, &entry);
    assert!(before.contains("-module-"), "after the modules: {before}");
    let between = |a: &[f32; 4], b: &[f32; 4]| b[1] - (a[1] + a[3]);
    let apart = between(above, rect);
    let modules = between(&drawn[drawn.len() - 3].1, above);
    assert!(apart > modules + 4., "{apart} below, {modules} between");
    assert_eq!(label_of(&rt, &entry).as_deref(), Some("About"));

    // Without the modules it is still there, and still last.
    for modules in [None, Some(Err("not now".to_owned()))] {
        rt.update(|s, _| s.data.settings.modules = modules);
        settle(&mut rt, 3);
        assert_eq!(entries(&rt).last().map(|(key, _)| key), Some(&entry));
    }
}

#[test]
fn a_file_that_cannot_be_read_shows_an_error_beside_about_links() {
    let (_folder, cut) = file(&SMALL[..SMALL.len() / 2]);
    for path in [PathBuf::from("no-such-folder/none"), cut] {
        let mut rt = settings(path);
        let entry = entry(&rt);
        click_on(&mut rt, &entry);
        wait_for(&mut rt, |rt| shows(rt, rules::FAILED));
        assert_eq!(rules::FAILED, "Couldn\u{2019}t load the licenses.");
        assert!(shows(&rt, rules::ABOUT));
        let pane = pane_id(&rt.state);
        assert!(rect_of(&rt, &pick_key(pane, 0)).is_some());
        assert_eq!(page(&rt), Page::Licenses);
    }
}

#[test]
fn the_file_is_read_once_and_only_when_the_page_shows() {
    let (folder, path) = file(SMALL);
    let mut rt = settings(path.clone());
    settle(&mut rt, 10);
    // Nothing read it yet: what it holds only now is what the page shows.
    std::fs::write(&path, SMALL.replace("[tricky]", "[renamed]")).unwrap();
    let entry = entry(&rt);
    click_on(&mut rt, &entry);
    wait_for(&mut rt, |rt| shows(rt, "renamed"));
    assert!(shows(&rt, rules::ABOUT));
    drop(folder);
    let appearance = nav_key(pane_id(&rt.state), &Page::Appearance);
    click_on(&mut rt, &appearance);
    assert!(!shows(&rt, "renamed"));
    click_on(&mut rt, &entry);
    assert!(shows(&rt, "renamed"), "kept without the file");
}

#[test]
fn a_project_opens_by_pointer_and_back_and_its_trail_return_to_its_row() {
    let (_folder, mut rt) = licenses(&large(450, 40));
    let pane = pane_id(&rt.state);
    let far = project("project-0300", "1.300.0");
    let at = row_of(&rt, &far);
    rt.update(|_, tx| tx.scroll_into_view_in(scroll(pane, "page"), pick_key(pane, at)));
    let row = pick_key(pane, at);
    wait_for(&mut rt, |rt| rect_of(rt, &row).is_some());
    settle(&mut rt, 3);
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.role == "link" && e.label.as_deref() == Some("project-0300, 1.300.0 · MIT"))
    );
    click_on(&mut rt, &row);
    assert_eq!(page(&rt), far);
    assert!(shows(&rt, "Version 1.300.0 · MIT"));
    // The list still marks About, and the page's title is the project.
    let selected = entry(&rt);
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some(&selected) && e.item_selected)
    );
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.role == "heading" && e.label.as_deref() == Some("project-0300"))
    );

    go_in_history(&mut rt, false);
    assert_eq!(page(&rt), Page::Licenses);
    wait_for(&mut rt, |rt| at_row(rt, &far));
    go_in_history(&mut rt, true);
    assert_eq!(page(&rt), far);

    let trail = crate::panes::settings::pages::crumb_key(pane, 0);
    assert_eq!(label_of(&rt, &trail), Some(words::back_to("About")));
    click_on(&mut rt, &trail);
    assert_eq!(page(&rt), Page::Licenses);
    wait_for(&mut rt, |rt| at_row(rt, &far));
}

#[test]
fn the_keyboard_alone_reaches_reads_and_copies_a_license() {
    let (_folder, path) = file(SMALL);
    let mut rt = settings(path);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let pane = pane_id(&rt.state);
    focus(&mut rt, &crate::holder::pane_key(pane));
    // Ctrl+Shift+Tab from the first page wraps to the last.
    press(
        &mut rt,
        Key::Tab,
        Mods {
            ctrl: true,
            shift: true,
            ..Mods::default()
        },
    );
    assert_eq!(page(&rt), Page::Licenses);
    wait_for(&mut rt, |rt| shows(rt, "alpha"));
    let both = project("both", "1.2.3");
    for _ in 0..=row_of(&rt, &both) {
        push(&mut rt, Key::Down);
    }
    assert!(at_row(&rt, &both));
    push(&mut rt, Key::Enter);
    assert_eq!(page(&rt), both);

    let address = licenses_page::address_key(pane, 0);
    tab_to(&mut rt, &address);
    push(&mut rt, Key::Enter);
    assert_eq!(
        opened(&rt),
        [Action::Web("https://github.com/example/both".into())]
    );
    tab_to(&mut rt, &licenses_page::texts_key(pane));
    for letter in ['a', 'c'] {
        press(
            &mut rt,
            Key::Command(letter),
            Mods {
                cmd: true,
                ..Mods::default()
            },
        );
    }
    assert_eq!(
        clipboard.content().unwrap().text(),
        "MIT License\n\nThe text two projects share.\n\nUnicode terms."
    );
    go_in_history(&mut rt, false);
    wait_for(&mut rt, |rt| at_row(rt, &both));
}

#[test]
fn the_keys_move_a_long_text_and_only_the_lines_near_sight_are_built() {
    let (_folder, mut rt) = licenses(&large(3, 6000));
    let pane = pane_id(&rt.state);
    let heavy = project("heavy", "1.0");
    rt.update(|s, tx| go(s, pane, heavy, tx));
    wait_for(&mut rt, |rt| shows(rt, "Line 0 of"));
    let lines = |rt: &Runtime<App>| {
        rt.elements()
            .iter()
            .filter(|e| {
                e.text
                    .as_deref()
                    .is_some_and(|text| text.ends_with("of a long license text."))
            })
            .count()
    };
    assert!((20..400).contains(&lines(&rt)), "{} lines", lines(&rt));
    push(&mut rt, Key::End);
    wait_for(&mut rt, |rt| shows(rt, "Line 5999 of"));
    assert!(lines(&rt) < 400, "{} lines", lines(&rt));
    push(&mut rt, Key::Home);
    wait_for(&mut rt, |rt| shows(rt, "Line 0 of"));
    let first = top_of(&rt, "Line 0 of a long license text.").unwrap();
    push(&mut rt, Key::Down);
    settle(&mut rt, 20);
    let moved = top_of(&rt, "Line 0 of a long license text.").unwrap();
    assert!(moved < first - 10., "{first} to {moved}");
    push(&mut rt, Key::PageDown);
    // Lines just out of sight stay built, so its place says that it moved.
    wait_for(&mut rt, |rt| {
        top_of(rt, "Line 0 of a long license text.").is_none_or(|top| top < moved - 300.)
    });
}

#[test]
fn a_press_on_an_address_opens_it_in_the_browser_and_a_look_only_window_opens_nothing() {
    let (_folder, mut rt) = licenses(SMALL);
    let pane = pane_id(&rt.state);
    let firefoxish = project("firefoxish", "0.5.0");
    rt.update(|s, tx| go(s, pane, firefoxish, tx));
    settle(&mut rt, 4);
    // The project's own page, and under it its exact source.
    let addresses = [0, 1].map(|i| licenses_page::address_key(pane, i));
    let labels = addresses.each_ref().map(|key| label_of(&rt, key).unwrap());
    assert_eq!(
        labels,
        [
            "github.com/example/firefoxish",
            "docs.rs/crate/firefoxish/0.5.0/source"
        ]
    );
    let [first, second] = addresses.each_ref().map(|key| rect_of(&rt, key).unwrap());
    assert!(second[1] >= first[1] + first[3]);
    for key in &addresses {
        click_on(&mut rt, key);
    }
    let both = [
        Action::Web("https://github.com/example/firefoxish".into()),
        Action::Web("https://docs.rs/crate/firefoxish/0.5.0/source/".into()),
    ];
    assert_eq!(opened(&rt), both);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    settle(&mut rt, 2);
    click_on(&mut rt, &addresses[0]);
    assert_eq!(opened(&rt), both);
}

#[test]
fn settings_search_finds_the_page_and_no_project() {
    let (_folder, mut rt) = licenses(SMALL);
    let search = |rt: &mut Runtime<App>, words: &str| {
        rt.update(|s, _| views_mut(s, crate::state::FIRST).search = words.into());
        settle(rt, 4);
        search_page::results(&rt.state, rt.state.windows.first_id())
            .map(|(results, _)| {
                results
                    .found
                    .iter()
                    .map(|found| found.title.clone())
                    .collect::<Vec<_>>()
            })
            .unwrap()
    };
    assert_eq!(search(&mut rt, "firefoxish"), Vec::<String>::new());
    assert_eq!(search(&mut rt, "licens"), ["About"]);
    let appearance = pane_id(&rt.state);
    rt.update(|s, tx| go(s, appearance, Page::Appearance, tx));
    search(&mut rt, "licens");
    let search_box = search_key(appearance);
    focus(&mut rt, &search_box);
    push(&mut rt, Key::Enter);
    assert_eq!(page(&rt), Page::Licenses);
}
