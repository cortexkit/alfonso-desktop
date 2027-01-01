//! The menu of a folder that is gone, in a window: worked by the pointer and
//! by the keyboard alone, through to what Import sends.

use super::super::scenes::folder;
use super::super::scenes::places::{GONE, prepare_page, read};
use super::memories::{about, focused, key};
use super::*;
use alfonso_core::panes::import049::chats::{GroupKey, Place, page};

/// The chats' page, before Magic Context said anything of the projects.
fn sheet() -> (Runtime<App>, Sent) {
    let mut rt = window_of((1440., 1000.));
    let sent = Sent::default();
    let log = sent.clone();
    rt.update(move |s, _| {
        prepare_page(s, GONE, &[], None);
        let sheet = opened_mut(s, crate::state::FIRST).unwrap();
        sheet.key = || "k".into();
        sheet.avatar = || super::super::art::random(Some(42));
        Shown::quiet(&mut s.data.harness_programs).sent = Some(Vec::new());
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        let run = Watch::Run(name_conflict_run());
        Shown::quiet(&mut s.data.import049).calls = Some(Arc::new(move |op, params| {
            log.lock().unwrap().push((op, params.clone()));
            answer(op, params, &run)
        }));
    });
    settle(&mut rt, 4);
    crate::gate::take_authorized();
    (rt, sent)
}

/// Magic Context's answer comes.
fn answered(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        Shown::apply(&mut s.data.import049, |held| {
            held.projects = Some(read(GONE));
            held.projects_version += 1;
            true
        })
    });
    settle(rt, 4);
}

/// Where the words `words` stand on the page.
fn at(rt: &Runtime<App>, words: &str) -> f32 {
    rt.elements()
        .into_iter()
        .rfind(|e| !e.exiting && e.text.as_deref() == Some(words))
        .unwrap_or_else(|| panic!("no {words}"))
        .rect[1]
}

fn gone_menu(rt: &Runtime<App>) -> String {
    let order =
        super::super::places::order(&rt.state, opened(&rt.state, crate::state::FIRST).unwrap())
            .unwrap();
    let gone = Place::Goes(GroupKey::Folder(folder(GONE)));
    chat_key(
        order
            .iter()
            .position(|place| *place == gone)
            .expect("the missing folder’s menu"),
    )
}

#[test]
fn unavailable_chat_and_memories_names_use_readable_quiet_ink() {
    let (_, scene) = *crate::scene_table::picture_scenes()
        .iter()
        .find(|(name, _)| *name == "import049-places-gone")
        .unwrap();
    let mut rt = crate::screen_tests::window_starting((1280., 800.), scene);
    settle(&mut rt, 4);
    let menu = gone_menu(&rt);
    rt.update(|_, tx| crate::ui::focus(tx, menu));
    settle(&mut rt, 3);
    key(&mut rt, Key::Right);
    settle(&mut rt, 3);
    let elements = rt.elements();
    for words in ["Move to the new host", "Memories and notes"] {
        let name = elements
            .iter()
            .find(|e| {
                if e.exiting || e.text.as_deref() != Some(words) {
                    return false;
                }
                let mut up = e.parent;
                while let Some(at) = up {
                    let parent = &elements[at];
                    if parent.role == "checkbox" {
                        return true;
                    }
                    up = parent.parent;
                }
                false
            })
            .expect("disabled checkbox name");
        assert_eq!(name.text_color, Some(rt.state.palette.ink_3), "{words}");
        assert_eq!(name.opacity, 1., "{words} must not inherit a fade");
    }
}

#[test]
fn a_gone_folder_stays_put_and_the_same_choices_send_the_same_request_bytes() {
    let mut before_batch = None;
    for (keyboard, batch) in [(false, false), (true, false), (false, true)] {
        let (mut rt, sent) = sheet();
        assert_eq!(about(&rt), "4 chats picked in 3 projects");
        answered(&mut rt);
        assert_eq!(about(&rt), "2 chats picked in 2 projects");
        assert_eq!(drawn(&rt, page::WHERE), 1);
        let menu = gone_menu(&rt);
        let before = ["Load tests", "old-website", "travel-journal"].map(|title| at(&rt, title));
        assert!(label_of(&rt, &menu).unwrap().ends_with("Choose…"));

        if batch {
            rt.update(|s, tx| {
                let which = s.windows.first_id();
                opened_mut(s, which).unwrap().finding = Some("picked-parent".into());
                assert!(super::super::places::take_find(
                    s,
                    which,
                    "picked-parent",
                    Ok(vec![(folder(GONE), folder("billing-api"))])
                ));
                tx.instant();
            });
        } else if keyboard {
            rt.update(|_, tx| crate::ui::focus(tx, menu.clone()));
            settle(&mut rt, 3);
            key(&mut rt, Key::Enter);
            settle(&mut rt, 4);
            // billing-api is the first project of the menu.
            key(&mut rt, Key::Enter);
        } else {
            press(&mut rt, &menu);
            let row = rt
                .elements()
                .into_iter()
                .rfind(|e| !e.exiting && e.text.as_deref() == Some("billing-api"))
                .expect("the project in the menu")
                .rect;
            click(&mut rt, row);
        }
        settle(&mut rt, 4);
        assert_eq!(
            ["Load tests", "old-website", "travel-journal"].map(|title| at(&rt, title)),
            before
        );
        assert_eq!(gone_menu(&rt), menu, "the choice keeps the folder in place");
        assert!(
            label_of(&rt, &menu)
                .unwrap()
                .ends_with("goes into, billing-api")
        );
        assert_eq!(drawn(&rt, "goes into"), 1);
        assert_eq!(about(&rt), "4 chats picked in 2 projects");
        if keyboard {
            assert_eq!(focused(&rt).as_deref(), Some(menu.as_str()));
        }
        assert!(crate::gate::take_authorized().is_empty());

        press(&mut rt, NEXT);
        let sheet = opened(&rt.state, crate::state::FIRST).unwrap();
        assert_eq!(sheet.setup.projects.len(), 2);
        assert_eq!(sheet.setup.projects[0].alfonsos.len(), 3);
        rt.update(|s, tx| {
            let sheet = opened_mut(s, crate::state::FIRST).unwrap();
            let mut n = 0;
            for project in &mut sheet.setup.projects {
                if project.workspace == Workspace::Unpicked {
                    project.workspace = Workspace::Existing("wk-personal".into());
                }
                for one in &mut project.alfonsos {
                    n += 1;
                    one.name = format!("Ada {n}");
                }
            }
            sheet.stage = Stage::Review;
            tx.instant();
        });
        settle(&mut rt, 6);
        press(&mut rt, IMPORT);
        let starts = sent_of(&sent, Op::CoreImportStart);
        assert_eq!(starts.len(), 1);
        let billing = &starts[0]["projects"][0];
        assert_eq!(billing["oldProjects"], json!(["dir:website"]));
        assert_eq!(billing["head"]["folder"], folder("billing-api").as_str());
        assert!(starts[0]["projects"][1].get("oldProjects").is_none());
        assert_eq!(crate::gate::take_authorized().len(), 1);
        let recorded = sent.lock().unwrap();
        let bytes: Vec<_> = recorded
            .iter()
            .filter(|(op, _)| {
                matches!(
                    op,
                    Op::ProjectRegister | Op::ProjectRegisterMany | Op::CoreImportStart
                )
            })
            .map(|(op, params)| (*op, serde_json::to_vec(params).unwrap()))
            .collect();
        if let Some(before) = &before_batch {
            assert_eq!(
                before, &bytes,
                "the choice changes no request when made another way"
            );
        } else {
            before_batch = Some(bytes);
        }
    }
}

#[test]
fn ready_folders_then_missing_then_disconnected_drive() {
    let mut rt = window_of((1440., 1000.));
    rt.update(|s, _| {
        prepare_page(
            s,
            GONE,
            &[("Train notes", "field-notes-backup")],
            Some(read(GONE)),
        )
    });
    settle(&mut rt, 4);
    let names = [
        "Load tests",
        "2 folders aren’t there any more",
        "old-website",
        "1 folder on a drive that isn’t connected",
        "field-notes-backup",
    ];
    assert!(
        names
            .map(|name| at(&rt, name))
            .windows(2)
            .all(|pair| pair[0] < pair[1])
    );
    assert_eq!(drawn(&rt, page::FIND), 1);
    assert_eq!(drawn(&rt, found::SCAN_AGAIN), 1);
}

#[test]
fn a_drive_that_returns_only_moves_focus_off_the_disappearing_scan_button() {
    let scan = super::super::places::section_key(page::Section::Drive);
    for control in [scan, BACK] {
        let mut rt = window_of((1440., 1000.));
        rt.update(|s, _| {
            prepare_page(
                s,
                GONE,
                &[("Train notes", "field-notes-backup")],
                Some(read(GONE)),
            );
        });
        settle(&mut rt, 4);
        rt.update(|_, tx| crate::ui::focus(tx, control));
        settle(&mut rt, 3);
        assert_eq!(focused(&rt).as_deref(), Some(control));

        rt.update(|s, _| {
            Shown::apply(&mut s.data.import049, |held| {
                for project in &mut held.projects.as_mut().unwrap().projects {
                    project.folders.unreachable.clear();
                }
                held.projects_version += 1;
                true
            });
        });
        settle(&mut rt, 4);
        assert_eq!(drawn(&rt, found::SCAN_AGAIN), 0);
        let first = chat_key(0);
        assert_eq!(
            focused(&rt).as_deref(),
            Some(if control == scan {
                first.as_str()
            } else {
                BACK
            }),
        );
    }
}

#[test]
fn folder_keys_expand_pick_single_chats_open_the_menu_and_tab_on() {
    let (mut rt, _) = sheet();
    answered(&mut rt);
    let menu = gone_menu(&rt);
    rt.update(|s, tx| {
        let which = s.windows.first_id();
        super::super::places::choose(
            s,
            which,
            &folder(GONE),
            rules::places::Choice::Into(folder("billing-api")),
            tx,
        );
        crate::ui::focus(tx, menu.clone());
    });
    settle(&mut rt, 4);
    assert_eq!(drawn(&rt, "Move to the new host"), 0);
    key(&mut rt, Key::Right);
    assert!(label_of(&rt, &menu).unwrap().contains("expanded"));
    key(&mut rt, Key::Down);
    let chat = focused(&rt).unwrap();
    let label = label_of(&rt, &chat).unwrap();
    assert!(label.starts_with("old-website, Move to the new host"));
    key(&mut rt, Key::Text(" ".into()));
    assert_eq!(about(&rt), "3 chats picked in 2 projects");
    key(&mut rt, Key::Up);
    assert_eq!(focused(&rt).as_deref(), Some(menu.as_str()));
    key(&mut rt, Key::Left);
    assert!(label_of(&rt, &menu).unwrap().contains("collapsed"));
    key(&mut rt, Key::Enter);
    assert!(rt.state.windows.first().menu.is_some());
    key(&mut rt, Key::Escape);
    key(&mut rt, Key::Tab);
    assert_ne!(focused(&rt).as_deref(), Some(menu.as_str()));
}

/// An answer that comes while a project's page stands leaves the pages alone.
#[test]
fn a_late_answer_moves_no_project_under_the_persons_hands() {
    let (mut rt, _) = sheet();
    press(&mut rt, NEXT);
    assert_eq!(stage(&rt.state), Some(Stage::Project(0)));
    let pages = |rt: &Runtime<App>| {
        let sheet = opened(&rt.state, crate::state::FIRST).unwrap();
        let keys = sheet.setup.projects.iter().map(|one| one.key.clone());
        keys.collect::<Vec<_>>()
    };
    let before = pages(&rt);
    assert_eq!(before.len(), 3);
    answered(&mut rt);
    assert_eq!(stage(&rt.state), Some(Stage::Project(0)));
    assert_eq!(pages(&rt), before);
    press(&mut rt, BACK);
    assert_eq!(about(&rt), "2 chats picked in 2 projects");
}
