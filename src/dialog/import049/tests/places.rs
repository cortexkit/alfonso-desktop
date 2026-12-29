//! The menu of a folder that is gone, in a window: worked by the pointer and
//! by the keyboard alone, through to what Import sends.

use super::super::scenes::folder;
use super::super::scenes::places::{GONE, prepare_page, read};
use super::memories::{about, focused, key};
use super::*;

/// The chats' page, before Magic Context said anything of the projects.
fn sheet() -> (Runtime<App>, Sent) {
    let mut rt = window_of((1440., 1000.));
    let sent = Sent::default();
    let log = sent.clone();
    rt.update(move |s, _| {
        prepare_page(s, GONE, &[], None);
        opened_mut(s, crate::state::FIRST).unwrap().key = || "k".into();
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

const TITLES: [&str; 4] = [
    "Move to the new host",
    "Contact form",
    "Load tests",
    "Weekly notes",
];

#[test]
fn unavailable_chat_and_memories_names_use_readable_quiet_ink() {
    let (_, scene) = *crate::scene_table::picture_scenes()
        .iter()
        .find(|(name, _)| *name == "import049-places-menu")
        .unwrap();
    let mut rt = crate::screen_tests::window_starting((1280., 800.), scene);
    settle(&mut rt, 4);
    let elements = rt.elements();
    for words in ["Move to the new host", "Its memories and notes"] {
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
                        return parent.disabled;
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
fn a_gone_folders_chats_go_where_the_person_says() {
    for keyboard in [false, true] {
        let (mut rt, sent) = sheet();
        assert_eq!(about(&rt), "4 chats picked in 3 projects");
        let before = TITLES.map(|title| at(&rt, title));
        answered(&mut rt);
        assert_eq!(TITLES.map(|title| at(&rt, title)), before, "nothing moves");
        assert_eq!(about(&rt), "2 chats picked in 2 projects");
        assert_eq!(drawn(&rt, "This folder isn’t there any more"), 2);
        let menu = chat_key(0);
        let field = "~/Work/old-website, Its chats go into, Choose…";
        assert_eq!(label_of(&rt, &menu).as_deref(), Some(field));

        if keyboard {
            rt.update(|_, tx| crate::ui::focus(tx, chat_key(1)));
            settle(&mut rt, 3);
            key(&mut rt, Key::Up);
            assert_eq!(focused(&rt).as_deref(), Some(menu.as_str()));
            key(&mut rt, Key::Text(" ".into()));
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
        assert_eq!(TITLES.map(|title| at(&rt, title)), before);
        assert_eq!(
            label_of(&rt, &menu).as_deref(),
            Some("~/Work/old-website, Its chats go into, billing-api"),
            "{keyboard}"
        );
        assert_eq!(drawn(&rt, "gone, goes into billing-api"), 1);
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
    }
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
