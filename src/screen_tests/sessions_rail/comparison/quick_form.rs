//! Writes pictures and part boxes of the form that starts a quick session, in the
//! form `crates/design-check` compares, for comparing with reference pictures which
//! aren't in this repository, as `quick_personas.rs` writes the ways into it.
//! Written by hand, on a computer with a graphics device:
//!
//! `QUICK_PERSONAS_DESIGN_OUT=<folder> cargo test -p alfonso-desktop --lib -- \
//!  --ignored capture_quick_form`
//!
//! writes `<folder>/quick-personas/<state>-<width>.png` and `.json` for the states
//! `new` (a form with its choices made and no message), `code` and `web` (another
//! persona picked and a message typed), `missing` (a persona not installed),
//! `no-folder` (a project with no approved folder), `refused` (a model no longer
//! offered) and `uncertain` (no clear answer came), at 980, 1280 and 1728 points
//! wide; and, for looking at, two further states: `form-checking` (`uncertain`
//! while Check again runs) and `form-long` (long words in every name).
//!
//! What the form holds is sample data made up for these tests: its computer,
//! projects, folder, model and personas, served by this computer's stand-in daemon
//! as its reads answer, never recorded data. The app calls the computer it runs on
//! "this computer" in the lines that say what is wrong, as everywhere.

use super::quick_personas::{SIZES, write_state};
use super::*;
use crate::rail::quick_area::FORM;
use crate::rail::quick_form::{
    AGAIN, BAR, CHANGE, COMPOSER, COMPUTER, FIELDS, FOLDER, MODEL, NOTICE, PERSONA_LINE, PERSONAS,
    PROJECT, RUNNER, persona_key, words_key,
};
use crate::screen_tests::sessions_rail::chat::{connected, drawn_text, settle_gate};
use crate::screen_tests::sessions_rail::form::open;
use crate::source::quick_sessions::forms::{self, send::SEND};
use crate::source::quick_sessions::recorders::{
    MODELS, PROJECTS, models_reply, projects_reply, routing_catalog,
};
use alfonso_core::panes::quick_sessions::{OpenDraftId, STARTERS};
use alfonso_core::wire::computers::Inventory;

const FOLDER_PATH: &str = "~/Work/Projects/bakery-orders";
const OPUS: &str = "Claude Opus 4.7";
const WHY: &str = "Why did the Windows check fail?";
pub(super) const REVIEW: &str = "Review my changes to the Windows tests.";
/// A folder's path as long as anyone would give one.
const LONG_FOLDER: &str = "/Users/me/Work/Projects/a-folder-with-a-name-as-long-as-anyone-would-ever-give-one/and-another-inside-it";

/// The three sample personas, on a computer that opens sessions without a
/// project, so that the form has no line about an update; with `reviewer`, the third is the one its computer
/// doesn't have.
pub(super) fn personas(reviewer: bool) -> Value {
    let named = [
        (
            STARTERS[0],
            "Chat",
            "A plain conversation. No tools, no memory of other chats.",
        ),
        (
            STARTERS[1],
            "Code",
            "Reads, searches and edits files in the project folder, and runs commands.",
        ),
        (
            STARTERS[2],
            "Code and web",
            "Everything in Code, plus web search and public code search.",
        ),
    ];
    let candidates: Vec<Value> = named
        .iter()
        .map(|(persona, title, description)| {
            json!({"persona": persona, "title": title, "description": description,
                "version": "1.0.0", "eligible": true})
        })
        .collect();
    let mut slots: Vec<Value> = named
        .iter()
        .map(|(persona, title, description)| {
            json!({"persona": persona, "title": title, "description": description,
                "version": "1.0.0", "state": "ready"})
        })
        .collect();
    if reviewer {
        slots[2] = json!({"persona": "@example/session-reviewer", "title": "Reviewer",
            "description": "Checks my changes against the project guidelines.",
            "state": "not_installed"});
    }
    json!({"result": {"candidates": candidates, "slots": slots, "without_project": true}})
}

/// Window of `size` showing a new form on this computer, named Studio, with its
/// lists read and the sample project chosen, beside the sample sessions; then
/// `draw`.
pub(super) fn form_page(
    size: (u32, u32),
    reviewer: bool,
    draw: impl FnOnce(&mut Rig, OpenDraftId),
) {
    let mut rig = connected((size.0 as f32, size.1 as f32));
    rig.rt.update(|s, _| {
        s.data.computers.inventory = Some(Inventory {
            fingerprint: None,
            name: Some("Studio".into()),
            unpaired_hub: None,
            local_network_refused: false,
            devices: Vec::new(),
            ..Inventory::default()
        });
    });
    let mut rows = vec![
        session(
            &rig,
            (HERE, "Studio"),
            "notes",
            Some("Check the release notes"),
            "/Users/me/Work/prefrontal",
            18,
        ),
        session(
            &rig,
            (HERE, "Studio"),
            "proposals",
            Some("Compare the two proposals"),
            "/Users/me/Work/magic-context",
            120,
        ),
        session(
            &rig,
            (HERE, "Studio"),
            "query",
            Some("Explain this query"),
            "/Users/me/Work/alfonso-desktop",
            180,
        ),
    ];
    for (at, row) in rows.iter_mut().enumerate() {
        row["session"] = json!(format!("design-{at}"));
    }
    let garden = session(
        &rig,
        (B, "Workshop"),
        "garden",
        None,
        "/Users/me/garden",
        60,
    );
    let script = rig.service().script.clone();
    script.set_rows(rows);
    let workshop = rig.pair("fb", B);
    workshop.script.set_rows(vec![garden]);
    // This computer's list was read empty before its rows were set: its
    // watch says it changed, once it is open to say so.
    rig.until("this computer's sessions watched", |rig| {
        let received = rig.service().received();
        received.iter().any(|request| request.op == "session.watch")
    });
    rig.service()
        .notice(json!({"version": 1, "changed": ["notes", "proposals", "query"]}));
    rig.until("both computers' sessions listed", |rig| {
        rig.rows(1, HERE).len() == 3 && rig.rows(1, B).len() == 1
    });
    script.always("session.personas", personas(reviewer));
    script.always(
        PROJECTS,
        projects_reply(&[
            (
                "design",
                "alfonso-desktop",
                Some("CortexKit"),
                &[(FOLDER_PATH, true)],
            ),
            ("reading", "Reading list", None, &[]),
            (
                "long",
                "a-project-with-a-name-as-long-as-anyone-would-ever-give-one-and-then-some-more",
                Some("A workspace named by someone with a great deal to say"),
                &[(LONG_FOLDER, true)],
            ),
        ]),
    );
    script.always(MODELS, models_reply(&[("anthropic", OPUS, false)]));
    script.always("catalog.list", routing_catalog());
    rig.ready_here();
    rig.until("the list notes a ready computer", |rig| {
        rig.rail(1).is_some_and(|rail| rail.ready)
    });
    let id = open(&mut rig);
    until_whole(&mut rig, id);
    pick(&mut rig, id, "design");
    draw(&mut rig, id);
}

/// Waits until form `id` has read its lists and made its own choices.
fn until_whole(rig: &mut Rig, id: OpenDraftId) {
    rig.until("the form's lists", |rig| {
        forms::form(&rig.rt.state, id).is_some_and(|form| {
            form.picks().model.is_some()
                && form.picks().persona.is_some()
                && forms::lists(&rig.rt.state)
                    .projects(&crate::source::quick_sessions::tests::key(HERE))
                    .is_some()
        })
    });
    rig.settle();
}

fn pick(rig: &mut Rig, id: OpenDraftId, project: &'static str) {
    rig.rt
        .update(move |s, _| forms::pick_project(s, id, project));
    settle(&mut rig.rt, 2);
}

/// Types `words` in form `id`'s box and takes the keyboard out of it.
pub(super) fn typed(rig: &mut Rig, id: OpenDraftId, words: &str) {
    if !words.is_empty() {
        focus(&mut rig.rt, &words_key(id));
        press(&mut rig.rt, Key::Text(words.into()));
    }
    rig.rt.update(|_, tx| tx.blur());
    settle(&mut rig.rt, 3);
}

/// Brings form `id` to state `state`.
fn bring(rig: &mut Rig, id: OpenDraftId, state: &str) {
    match state {
        "new" => typed(rig, id, ""),
        "code" => {
            click_key(&mut rig.rt, &persona_key(1));
            typed(rig, id, WHY);
        }
        "web" | "missing" => {
            click_key(&mut rig.rt, &persona_key(2));
            typed(rig, id, REVIEW);
        }
        "no-folder" => {
            pick(rig, id, "reading");
            typed(rig, id, WHY);
        }
        "refused" => {
            typed(rig, id, WHY);
            let script = rig.service().script.clone();
            script.always(
                MODELS,
                models_reply(&[("anthropic", "Another model", false)]),
            );
            rig.rt.update(move |s, _| forms::read_again(s, id));
            rig.until("the model gone", |rig| element(&rig.rt, NOTICE).is_some());
            rig.settle();
        }
        "uncertain" => {
            typed(rig, id, WHY);
            // An answer that is no receipt says nothing of the message.
            rig.service()
                .script
                .queue_made("session.open", json!({"result": {}}));
            settle_gate(&mut rig.rt);
            click_key(&mut rig.rt, SEND);
            rig.until("Check again", |rig| element(&rig.rt, AGAIN).is_some());
            rig.settle();
            typed(rig, id, "");
        }
        other => panic!("no design state {other}"),
    }
}

/// The form states, each with whether its third persona is the one not installed.
const STATES: [(&str, bool); 7] = [
    ("new", false),
    ("code", false),
    ("web", false),
    ("missing", true),
    ("no-folder", false),
    ("refused", false),
    ("uncertain", false),
];

/// The measured boxes of `state`, each with the key of the element drawn for it.
pub(super) fn boxes(state: &str) -> Vec<(String, String)> {
    let fields: &[&str] = if state == "no-folder" {
        &[COMPUTER, PROJECT, RUNNER, MODEL]
    } else {
        &[COMPUTER, PROJECT, FOLDER, RUNNER, MODEL]
    };
    let mut boxes: Vec<(String, String)> = [
        (".tools#0", "rail-tools"),
        (".maincol#0", FORM),
        (".fields#0", FIELDS),
        (".composer#0", COMPOSER),
        (".arrow#0", SEND),
        (".bar#0", BAR),
        (".flat#0", CHANGE),
        (".profile#0", PERSONAS),
        (".profile span#3", CHANGE),
    ]
    .into_iter()
    .map(|(id, key)| (id.to_owned(), key.to_owned()))
    .collect();
    for (at, field) in fields.iter().enumerate() {
        boxes.push((format!(".box#{at}"), (*field).to_owned()));
    }
    for at in 0..3 {
        boxes.push((format!(".profile span#{at}"), persona_key(at)));
    }
    if matches!(state, "no-folder" | "refused" | "uncertain") {
        boxes.push((".alert#0".to_owned(), NOTICE.to_owned()));
    }
    if state == "uncertain" {
        boxes.push((".flat#1".to_owned(), AGAIN.to_owned()));
    }
    boxes
}

fn write(out: &std::path::Path, rig: &mut Rig, state: &str, size: (u32, u32), like: &str) {
    let boxes = boxes(like);
    let boxes: Vec<(&str, &str)> = boxes
        .iter()
        .map(|(id, key)| (id.as_str(), key.as_str()))
        .collect();
    write_state(
        out,
        &mut rig.rt,
        &format!("{state}-{}", size.0),
        size,
        &boxes,
    );
}

#[test]
#[ignore = "writes quick-personas comparison pictures and needs an off-screen GPU"]
fn capture_quick_form() {
    let out = std::path::PathBuf::from(
        std::env::var_os("QUICK_PERSONAS_DESIGN_OUT").expect("set QUICK_PERSONAS_DESIGN_OUT"),
    );
    for size in SIZES {
        for (state, reviewer) in STATES {
            form_page(size, reviewer, |rig, id| {
                bring(rig, id, state);
                write(&out, rig, state, size, state);
            });
        }
        form_page(size, false, |rig, id| {
            bring(rig, id, "uncertain");
            rig.service().script.hold_lists(true);
            click_key(&mut rig.rt, AGAIN);
            assert!(rig.host().engine().check_running(id));
            rig.rt.update(|_, tx| tx.blur());
            write(&out, rig, "form-checking", size, "uncertain");
        });
        form_page(size, false, |rig, id| {
            long_words(rig, id);
            write(&out, rig, "form-long", size, "new");
        });
    }
}

/// For looking at: the dialog the form's model is chosen in, as it opens, with
/// a search, and the form once a model and an effort were taken from it, each
/// in a 1440 by 900 window at two pixels a point.
#[test]
#[ignore = "writes pictures for looking at and needs an off-screen GPU"]
fn capture_quick_form_model_choice() {
    use crate::dialog::{agent_scenes, choose_model};
    const SIZE: (u32, u32) = (1440, 900);
    let out = std::path::PathBuf::from(
        std::env::var_os("QUICK_PERSONAS_DESIGN_OUT").expect("set QUICK_PERSONAS_DESIGN_OUT"),
    );
    std::fs::create_dir_all(&out).unwrap();
    let (width, height) = (2 * SIZE.0, 2 * SIZE.1);
    // One renderer for all three: it alone holds the letters the window has
    // drawn before, and the window sends each only once.
    let mut pictures = crate::screen_tests::gpu::Pictures::sized(width, height);
    let mut write = |rig: &mut Rig, name: &str| {
        rig.rt.pointer_leave();
        settle(&mut rig.rt, 6);
        let pixels = pictures.capture(&mut rig.rt);
        rune::render::write_png(&out.join(format!("{name}.png")), width, height, &pixels).unwrap();
    };
    form_page(SIZE, false, |rig, id| {
        rig.rt.set_viewport((SIZE.0 as f32, SIZE.1 as f32), 2.);
        let script = rig.service().script.clone();
        script.always(MODELS, agent_scenes::sample_reply());
        rig.rt.update(move |s, _| {
            s.data.model_names = agent_scenes::sample_names().into();
            forms::read_again(s, id);
        });
        rig.until("the sample's models", |rig| {
            forms::form(&rig.rt.state, id).is_some_and(|form| form.picks().model.is_none())
        });
        rig.settle();
        rig.rt.update(move |s, _| {
            let model = alfonso_core::wire::head_model::Selection {
                provider: "anthropic".into(),
                model: "claude-opus-5-5".into(),
                variant: None,
                service_tier: None,
            };
            assert!(forms::pick_model(s, id, &model));
        });
        typed(rig, id, WHY);
        focus(&mut rig.rt, MODEL);
        press(&mut rig.rt, Key::Enter);
        write(rig, "quick-session-dialog");
        press(&mut rig.rt, Key::Text("sonnet".into()));
        write(rig, "quick-session-dialog-search");
        press(&mut rig.rt, Key::Escape);
        // The search left its first match picked; back to the form's own.
        rig.rt.frame(1.);
        click_key(
            &mut rig.rt,
            &crate::dialog::model::choice_key("anthropic", "claude-opus-5-5"),
        );
        focus(&mut rig.rt, "model-effort");
        for _ in 0..3 {
            press(&mut rig.rt, Key::Right);
        }
        rig.rt.frame(1.);
        click_key(&mut rig.rt, choose_model::USE);
        write(rig, "quick-session-form-after");
    });
}

/// Puts long words in every place of form `id` a name goes.
fn long_words(rig: &mut Rig, id: OpenDraftId) {
    rig.rt.update(|s, _| {
        if let Some(inventory) = &mut s.data.computers.inventory {
            inventory.name = Some(
                "The build computer in the far corner of the workshop, on the third shelf from the top"
                    .into(),
            );
        }
    });
    let mut read = personas(false);
    for (at, slot) in read["result"]["slots"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        slot["title"] = json!(format!("A persona named at great length, number {at}"));
        slot["description"] = json!(
            "Reads, searches and edits files in the project folder, runs commands, and says at \
             every step what it is about to do, why, and what it will do after that."
        );
    }
    let script = rig.service().script.clone();
    script.always("session.personas", read);
    script.always(
        MODELS,
        models_reply(&[(
            "anthropic",
            "A model named by someone who wanted every one of its parts in its name",
            false,
        )]),
    );
    rig.rt.update(move |s, _| forms::read_again(s, id));
    rig.until("the long model", |rig| {
        forms::form(&rig.rt.state, id).is_some_and(|form| form.picks().model.is_none())
    });
    rig.settle();
    rig.rt.update(move |s, _| {
        let model = alfonso_core::wire::head_model::Selection {
            provider: "anthropic".into(),
            model: "A model named by someone who wanted every one of its parts in its name".into(),
            variant: None,
            service_tier: None,
        };
        forms::pick_model(s, id, &model);
    });
    pick(rig, id, "long");
    typed(rig, id, &format!("{WHY} {REVIEW} ").repeat(6));
}

/// At the three window sizes the form stands at its expected place, in each of its
/// states.
#[test]
fn the_form_stands_at_its_expected_places() {
    // At each width: the column's left edge, then for each kind of state
    // the tops and heights of the column, its fields, its personas and its
    // message box, and of its line where it has one.
    type Tops = ([f32; 2], [f32; 2], f32, [f32; 2], Option<[f32; 2]>);
    let frames: [(f32, [Tops; 4]); 3] = [
        (
            285.,
            [
                ([130.3, 395.4], [195.7, 225.], 363.7, [436.7, 89.], None),
                (
                    [110.5, 435.1],
                    [175.8, 210.7],
                    329.5,
                    [456.5, 89.],
                    Some([400.5, 40.]),
                ),
                (
                    [103.3, 449.4],
                    [168.7, 225.],
                    336.7,
                    [463.7, 89.],
                    Some([407.7, 40.]),
                ),
                (
                    [98.3, 459.4],
                    [163.7, 225.],
                    331.7,
                    [468.7, 89.],
                    Some([402.7, 50.]),
                ),
            ],
        ),
        (
            435.,
            [
                ([192.6, 430.8], [266.4, 237.], 446.4, [527.4, 96.], None),
                (
                    [172.7, 470.5],
                    [246.5, 222.7],
                    412.3,
                    [547.3, 96.],
                    Some([483.3, 40.]),
                ),
                (
                    [165.6, 484.8],
                    [239.4, 237.],
                    419.4,
                    [554.4, 96.],
                    Some([490.4, 40.]),
                ),
                (
                    [160.6, 494.8],
                    [234.4, 237.],
                    414.4,
                    [559.4, 96.],
                    Some([485.4, 50.]),
                ),
            ],
        ),
        (
            659.,
            [
                ([332.6, 430.8], [406.4, 237.], 586.4, [667.4, 96.], None),
                (
                    [312.7, 470.5],
                    [386.5, 222.7],
                    552.3,
                    [687.3, 96.],
                    Some([623.3, 40.]),
                ),
                (
                    [305.6, 484.8],
                    [379.4, 237.],
                    559.4,
                    [694.4, 96.],
                    Some([630.4, 40.]),
                ),
                (
                    [300.6, 494.8],
                    [374.4, 237.],
                    554.4,
                    [699.4, 96.],
                    Some([625.4, 50.]),
                ),
            ],
        ),
    ];
    for (size, (left, [plain, no_folder, refused, uncertain])) in SIZES.into_iter().zip(frames) {
        for (state, reviewer) in STATES {
            let (column, fields, bar, message, line) = match state {
                "no-folder" => no_folder,
                "refused" => refused,
                "uncertain" => uncertain,
                _ => plain,
            };
            form_page(size, reviewer, |rig, id| {
                bring(rig, id, state);
                let stands = |key: &str, wanted: [f32; 4]| {
                    let rect = rect_of(&rig.rt, key)
                        .unwrap_or_else(|| panic!("{key} drawn in {state} at {size:?}"));
                    assert!(
                        rect.iter().zip(wanted).all(|(a, b)| (a - b).abs() <= 1.),
                        "{key} in {state} at {size:?}: {rect:?}, the frame has {wanted:?}"
                    );
                };
                stands(FORM, [left, column[0], 640., column[1]]);
                stands(FIELDS, [left, fields[0], 640., fields[1]]);
                stands(COMPUTER, [left + 106., fields[0], 534., 33.]);
                stands(BAR, [left + 106., bar, 386.8, 34.]);
                stands(&persona_key(0), [left + 109., bar + 3., 125.6, 28.]);
                stands(CHANGE, [left + 504.8, bar + 3., 135.2, 28.]);
                stands(COMPOSER, [left, message[0], 640., message[1]]);
                stands(
                    SEND,
                    [left + 597., message[0] + message[1] - 39.5, 29., 29.],
                );
                match line {
                    Some([top, height]) => stands(NOTICE, [left, top, 640., height]),
                    None => assert!(element(&rig.rt, NOTICE).is_none(), "{state}"),
                }
                if let ("uncertain", Some([top, _])) = (state, line) {
                    stands(AGAIN, [left + 533.5, top + 11., 93.5, 28.]);
                }
            });
        }
    }
}

/// Long words in every place a name goes give way inside it, and the form
/// scrolls where the window is too low for it.
#[test]
fn long_names_give_way_inside_the_form() {
    for size in SIZES {
        form_page(size, false, |rig, id| {
            long_words(rig, id);
            let column = rect_of(&rig.rt, FORM).unwrap();
            let right = column[0] + column[2] + 0.5;
            for key in [
                COMPUTER,
                PROJECT,
                FOLDER,
                RUNNER,
                MODEL,
                BAR,
                CHANGE,
                PERSONA_LINE,
                COMPOSER,
                SEND,
            ]
            .map(str::to_owned)
            .into_iter()
            .chain((0..3).map(persona_key))
            {
                let [x, _, w, h] = rect_of(&rig.rt, &key).unwrap_or_else(|| panic!("{key} drawn"));
                assert!(
                    x >= column[0] - 0.5 && x + w <= right && h > 0.,
                    "{key} at {size:?} leaves the form: {x} {w}, {column:?}"
                );
            }
            // Every field keeps its height, whatever its words.
            assert_eq!(rect_of(&rig.rt, FOLDER).unwrap()[3], 33.);
            assert!(drawn_text(&rig.rt, crate::rail::quick_form::CHANGE_WORDS));
        });
    }
}
