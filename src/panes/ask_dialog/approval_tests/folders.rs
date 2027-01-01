use alfonso_core::appearance::{Accent, Theme};
use alfonso_core::wire::consent::{
    self, Update,
    folder_choice::sample::{self, NARROWEST, PathStyle, WIDER},
};
use rune::accesskit::Action;
use serde_json::json;

use super::*;

const ROW: &str = "option-2";
const BUTTON: &str = "folder-choice-answer";
const WIDER_PIECE: &str = "folder-piece-3";
const NARROWEST_PIECE: &str = "folder-piece-6";
const SIZE: (u32, u32) = (1200, 900);

fn show(record: &Value, live: bool, dark: bool) -> (Runtime<App>, Wire) {
    let mut rt = window_of((SIZE.0 as f32, SIZE.1 as f32));
    let wire = Wire::default();
    let id = record["elicitationId"].as_str().unwrap().to_owned();
    let record = record.clone();
    let read = wire.clone();
    rt.update(move |s, _| {
        s.windows.first_mut().gate.look_only();
        s.pick_accent(Accent::Ink);
        s.pick_theme(if dark { Theme::Dark } else { Theme::Light });
        s.model.now = sample::NOW;
        if let Some(clock) = &s.test_clock {
            clock.set(sample::NOW);
        }
        sandbox_scenes::install(s, &record);
        if live {
            s.model.source = Source::Live;
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
            s.panes.ask_dialog.approval_wire = Some(Box::new(move |request| {
                read.borrow_mut().push(request.clone());
                None
            }));
        }
    });
    rt.frame(0.65);
    let key = if rt.state.data.approvals.cards[&id]
        .folder_choices()
        .is_some()
    {
        BUTTON
    } else {
        ROW
    };
    ready(&mut rt, key);
    (rt, wire)
}

fn recorded_card(surface: &str) -> Value {
    let cards: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/folder-choice-v1/cards.json"
    ))
    .unwrap();
    cards[surface]["get"]["reply"]["result"].clone()
}

fn ready(rt: &mut Runtime<App>, key: &str) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while !rt
        .elements()
        .iter()
        .any(|el| el.key.as_deref() == Some(key) && !el.disabled && !el.exiting)
    {
        assert!(
            std::time::Instant::now() < deadline,
            "{key} never became ready"
        );
        rt.frame(0.01);
    }
}

fn center(rt: &Runtime<App>, key: &str) -> (f32, f32) {
    let [x, y, w, h] = rect_of(rt, key).unwrap_or_else(|| panic!("{key} was not drawn"));
    (x + w / 2., y + h / 2.)
}

fn hover(rt: &mut Runtime<App>, key: &str) {
    let (x, y) = center(rt, key);
    rt.pointer_move(x, y);
    rt.frame(0.);
    rt.frame(0.);
}

fn click_at(rt: &mut Runtime<App>, key: &str) {
    let (x, y) = center(rt, key);
    press_at(rt, x, y);
}

fn press_at(rt: &mut Runtime<App>, x: f32, y: f32) {
    rt.pointer_down(x, y);
    rt.frame(0.);
    rt.pointer_up(x, y);
    rt.frame(0.);
}

fn record() -> Value {
    sample::card(true, PathStyle::Mac)
}

fn takes(wire: &Wire, choice: &str) {
    assert_eq!(wire.borrow().len(), 1);
    assert_eq!(sent(wire)["params"]["choiceId"], choice);
}

#[test]
fn clicking_a_folder_gives_exactly_it() {
    let (mut rt, wire) = show(&record(), true, false);
    hover(&mut rt, WIDER_PIECE);
    click_at(&mut rt, WIDER_PIECE);
    assert!(wire.borrow().is_empty());
    assert!(rect_of(&rt, "option-2-tag").is_some());
    return_keys::physical_number(&mut rt, '2');
    takes(&wire, WIDER);
}

/// "Press again to allow" stands on the whole row, so after a press on a folder
/// the second one may land anywhere on it, and it gives the folder that was pressed.
/// That also holds when the first press has run out meanwhile.
#[test]
fn a_pressed_folder_stays_chosen_for_the_press_on_the_row() {
    for runs_out in [false, true] {
        let (mut rt, wire) = show(&record(), true, false);
        hover(&mut rt, WIDER_PIECE);
        click_at(&mut rt, WIDER_PIECE);
        assert!(wire.borrow().is_empty());
        let [x, y, w, h] = rect_of(&rt, ROW).unwrap();
        let (x, y) = (x + w - 5., y + h - 5.);
        rt.pointer_move(x, y);
        settle(&mut rt, 2);
        assert!(rect_of(&rt, "option-2-tag").is_some());
        // A second click right after the first counts as a double click.
        rt.frame(0.6);
        if runs_out {
            pass_ready_time(&mut rt);
            assert!(rect_of(&rt, "option-2-tag").is_none());
            press_at(&mut rt, x, y);
            assert!(wire.borrow().is_empty());
            rt.frame(0.6);
        }
        press_at(&mut rt, x, y);
        takes(&wire, WIDER);
    }
}

#[test]
fn recorded_wider_folder_is_bound_to_the_approval_press_and_sent_by_id() {
    let record = recorded_card("desktop-with");
    let answers: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/folder-choice-v1/answers.json"
    ))
    .unwrap();
    let wider = &answers["wider"];
    let choice = wider["answer"]["request"]["params"]["choiceId"]
        .as_str()
        .unwrap();
    let folder = &wider["app"]["reply"]["result"]["options"][0]["folder"];
    let (mut rt, wire) = show(&record, true, false);

    // The accessible piece selects without writing. A press on the ordinary
    // answer button readies the folder that was drawn, and the next gives it.
    assert!(rt.accessibility_action("folder-piece-1", Action::Click, None));
    settle(&mut rt, 2);
    assert!(wire.borrow().is_empty());
    assert!(
        rt.accessibility_json()
            .to_string()
            .contains("Always allow changes in ~/Work\"")
    );
    let _ = crate::gate::take_authorized();
    click_at(&mut rt, BUTTON);
    assert!(wire.borrow().is_empty());
    return_keys::physical_number(&mut rt, '2');
    takes(&wire, choice);
    assert_eq!(
        sent(&wire)["params"]["elicitationId"],
        record["elicitationId"]
    );
    let allowed = crate::gate::take_authorized();
    let [press] = allowed.as_slice() else {
        panic!("a single approval press: {allowed:?}")
    };
    assert_eq!(press.kind, "ask.answer");
    let drawn: Value = serde_json::from_str(press.choice.strip_prefix("Allow ").unwrap()).unwrap();
    assert_eq!(drawn[0], choice);
    assert_eq!(&drawn[1], folder);
}

#[test]
fn a_screen_reader_confirms_and_sends_the_recorded_wider_folder_once() {
    use alfonso_core::wire::Link;
    use subc_client_rs::AppConfirmScreenReaderOutcome;

    let (mut rt, wire) = show(&recorded_card("desktop-with"), true, false);
    rt.update(|s, _| {
        *s.data.link = Link::Connected {
            modules: 2,
            ready: 2,
        };
        s.data.sign_ins_transport_epoch = Some(8);
        s.screen_reader.recorded = Some(crate::source::screen_reader::Recorder::new(8));
    });
    assert!(rt.accessibility_action("folder-piece-1", Action::Click, None));
    settle(&mut rt, 2);
    assert!(
        rt.state
            .screen_reader
            .recorded
            .as_ref()
            .unwrap()
            .asks
            .is_empty()
    );
    assert!(rt.accessibility_action(BUTTON, Action::Click, None));
    settle(&mut rt, 2);
    assert!(wire.borrow().is_empty());
    assert!(crate::gate::take_authorized().is_empty());

    let now = crate::gate::now(&rt.state);
    let recorder = rt.state.screen_reader.recorded.as_mut().unwrap();
    let [check] = recorder.asks.as_mut_slice() else {
        panic!("expected one screen reader check")
    };
    assert!(!check.reuse);
    assert!(check.answer(
        AppConfirmScreenReaderOutcome::Confirmed { window_ms: 0 },
        now
    ));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while wire.borrow().is_empty() {
        assert!(
            std::time::Instant::now() < deadline,
            "the confirmed answer was not sent"
        );
        rt.frame(0.25);
    }
    settle(&mut rt, 2);
    takes(&wire, "allow_scope_6");
    let recorder = rt.state.screen_reader.recorded.as_ref().unwrap();
    assert_eq!(recorder.asks.len(), 1);
    let allowed = crate::gate::take_authorized();
    let [operation] = allowed.as_slice() else {
        panic!("a single approval press: {allowed:?}")
    };
    let drawn: Value =
        serde_json::from_str(operation.choice.strip_prefix("Allow ").unwrap()).unwrap();
    assert_eq!(drawn[0], "allow_scope_6");
    assert_eq!(drawn[1], "/Users/alice/Work");
}

#[test]
fn clicking_beside_the_pieces_after_pointing_wider_gives_the_suggested_folder() {
    let (mut rt, wire) = show(&record(), true, false);
    hover(&mut rt, WIDER_PIECE);
    let [x, y, w, h] = rect_of(&rt, ROW).unwrap();
    let (x, y) = (x + w - 5., y + h - 5.);
    rt.pointer_move(x, y);
    settle(&mut rt, 2);
    rt.pointer_down(x, y);
    rt.frame(0.);
    rt.pointer_up(x, y);
    rt.frame(0.);
    assert!(wire.borrow().is_empty());
    return_keys::physical_number(&mut rt, '2');
    takes(&wire, "allow_scope");
}

#[test]
fn the_number_and_return_answer_the_folder_a_left_arrow_drew() {
    for by_return in [false, true] {
        let (mut rt, wire) = show(&record(), true, false);
        return_keys::tab_to(&mut rt, BUTTON);
        rt.key(KeyEvent::from(Key::Left));
        settle(&mut rt, 2);
        for expected in [0, 1] {
            if by_return {
                crate::screen_tests::physical_return(&mut rt);
                settle(&mut rt, 2);
            } else {
                return_keys::physical_number(&mut rt, '2');
            }
            assert_eq!(wire.borrow().len(), expected);
        }
        takes(&wire, WIDER);
    }
}

#[test]
fn changing_the_folder_after_the_first_press_readies_the_new_folder_before_answering() {
    let (mut rt, wire) = show(&record(), true, false);
    return_keys::physical_number(&mut rt, '2');
    assert!(wire.borrow().is_empty());
    return_keys::tab_to(&mut rt, BUTTON);
    rt.key(KeyEvent::from(Key::Left));
    settle(&mut rt, 2);
    assert!(rect_of(&rt, "option-2-tag").is_none());
    return_keys::physical_number(&mut rt, '2');
    assert!(wire.borrow().is_empty());
    return_keys::physical_number(&mut rt, '2');
    takes(&wire, WIDER);
}

#[test]
fn the_number_and_return_do_not_authorise_a_folder_not_yet_drawn() {
    for key in [Key::Text("2".into()), Key::Enter] {
        let (mut rt, wire) = show(&record(), true, false);
        rt.update(|_, tx| crate::ui::focus(tx, super::super::SURFACE));
        settle(&mut rt, 2);
        // Rune can draw between queued input events. Run these handlers in
        // one transaction to exercise the interval before the next draw.
        rt.update(|s, tx| {
            assert_eq!(tx.focused(), Some(super::super::SURFACE));
            assert!(super::super::key(s, &KeyEvent::from(Key::Left), tx));
            assert!(super::super::key(s, &KeyEvent::from(key), tx));
            assert_eq!(s.panes.ask_dialog.last_answer_operation, None);
        });
        settle(&mut rt, 2);
        assert!(wire.borrow().is_empty());
        assert!(
            rt.accessibility_json()
                .to_string()
                .contains("Always allow changes in ~/Work/Projects/CortexKit-scratch\"")
        );
    }
}

#[test]
fn changing_the_revision_between_press_and_release_sends_nothing() {
    let (mut rt, wire) = show(&record(), true, false);
    hover(&mut rt, WIDER_PIECE);
    let (x, y) = center(&rt, WIDER_PIECE);
    rt.pointer_down(x, y);
    rt.frame(0.);
    let mut changed = record();
    changed["round"] = json!(1);
    refresh(&mut rt, &changed);
    rt.pointer_up(x, y);
    settle(&mut rt, 2);
    assert!(wire.borrow().is_empty());
}

fn refresh(rt: &mut Runtime<App>, changed: &Value) {
    rt.update(|s, _| {
        s.data
            .approvals
            .apply(Update::All(vec![consent::card(changed).unwrap()]));
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    });
    settle(rt, 2);
}

#[test]
fn an_open_card_keeps_a_selection_only_while_the_same_folder_is_offered() {
    let (mut rt, wire) = show(&record(), true, false);
    assert!(rt.accessibility_action(WIDER_PIECE, Action::Click, None));
    settle(&mut rt, 2);
    let mut same = record();
    same["round"] = json!(1);
    refresh(&mut rt, &same);
    assert!(
        rt.accessibility_json()
            .to_string()
            .contains("Always allow changes in ~/Work/Projects/CortexKit-scratch\"")
    );
    let mut other = sample::card(true, PathStyle::Windows);
    other["round"] = json!(2);
    refresh(&mut rt, &other);
    ready(&mut rt, BUTTON);
    return_keys::physical_number(&mut rt, '2');
    return_keys::physical_number(&mut rt, '2');
    takes(&wire, "allow_scope");
}

#[test]
fn assistive_picks_do_not_answer_and_never_move_the_row_or_pieces() {
    let (mut rt, wire) = show(&record(), true, false);
    let boxes = |rt: &Runtime<App>| {
        std::iter::once(rect_of(rt, ROW))
            .chain((0..=6).map(|i| rect_of(rt, &format!("folder-piece-{i}"))))
            .collect::<Vec<_>>()
    };
    let before = boxes(&rt);
    assert!(before.iter().all(Option::is_some));
    let _ = crate::gate::take_attempted();
    for (i, label) in [
        "~/Work",
        "~/Work/Projects",
        "~/Work/Projects/CortexKit-scratch",
        "~/Work/Projects/CortexKit-scratch/basal-settings-read",
        "~/Work/Projects/CortexKit-scratch/basal-settings-read/test-vectors",
        "~/Work/Projects/CortexKit-scratch/basal-settings-read/test-vectors/flows-causes-v1-pretag",
    ]
    .into_iter()
    .enumerate()
    {
        assert!(rt.accessibility_action(&format!("folder-piece-{}", i + 1), Action::Click, None));
        settle(&mut rt, 2);
        assert!(
            rt.accessibility_json()
                .to_string()
                .contains(&format!("Always allow changes in {label}\""))
        );
        assert_eq!(boxes(&rt), before);
    }
    assert!(wire.borrow().is_empty());
    assert!(crate::gate::take_attempted().is_empty());
    return_keys::physical_number(&mut rt, '2');
    return_keys::physical_number(&mut rt, '2');
    takes(&wire, NARROWEST);
}

#[test]
fn the_band_starts_under_the_answer_words_and_leaves_no_gaps() {
    let (mut rt, _) = show(&sample::card(true, PathStyle::Long), true, false);
    settle(&mut rt, 2);
    let rect = |key: &str| rect_of(&rt, key).unwrap_or_else(|| panic!("{key} was not drawn"));
    let [x, _, ..] = rect("ask-option-0-label");
    for key in ["ask-option-1-label", "folder-piece-0", "folder-choice-band"] {
        assert_eq!(rect(key)[0], x, "{key} is aligned with the answer above");
    }
    let [_, y, w, h] = rect("folder-band-line-0");
    let [last_x, _, last_w, _] = rect("folder-piece-3");
    assert!((x + w - last_x - last_w).abs() < 0.1);
    assert_eq!(
        [y, h],
        [rect("folder-piece-0")[1], rect("folder-piece-0")[3]]
    );
    let next = rect("folder-band-line-1");
    assert_eq!(next, rect("folder-piece-4"));
    assert!(rect_of(&rt, "folder-band-line-2").is_none());
    for at in 0..3 {
        let [left, _, width, _] = rect(&format!("folder-piece-{at}"));
        let [right, _, ..] = rect(&format!("folder-piece-{}", at + 1));
        assert!((left + width - right).abs() < 0.1, "gap after piece {at}");
    }
}

#[test]
fn an_unreadable_chooser_offers_plain_answers_and_a_part_one_card_reads_as_ordinary() {
    let mut invalid = record();
    invalid["options"][1]
        .as_object_mut()
        .unwrap()
        .remove("folder");
    let (rt, _) = show(&invalid, true, false);
    assert!(rect_of(&rt, BUTTON).is_none());
    for i in 1..=8 {
        assert!(rect_of(&rt, &format!("option-{i}")).is_some());
    }
    let record = recorded_card("desktop-without");
    let (mut rt, wire) = show(&record, true, false);
    assert!(rect_of(&rt, BUTTON).is_none());
    assert!(top_of(&rt, record["prompt"].as_str().unwrap()).is_some());
    assert!(top_of(&rt, "Folder").is_some());
    assert!(top_of(&rt, record["options"][1]["label"].as_str().unwrap()).is_some());
    assert!(rect_of(&rt, "option-4").is_none());
    return_keys::physical_number(&mut rt, '2');
    assert!(wire.borrow().is_empty());
    return_keys::physical_number(&mut rt, '2');
    takes(&wire, "allow_scope");
}

#[test]
fn a_folder_that_needs_a_check_dispatches_with_the_chosen_id_and_confirmation_wait() {
    let mut card = record();
    card["options"][4]["require_presence"] = json!(true);
    let (mut rt, wire) = show(&card, true, false);
    hover(&mut rt, WIDER_PIECE);
    assert!(rect_of(&rt, "folder-choice-answer").is_some());
    click_at(&mut rt, WIDER_PIECE);
    takes(&wire, WIDER);
    assert_eq!(
        wire.borrow()[0].timeout(),
        std::time::Duration::from_secs(300)
    );
}

/// Capture the dialog at the window's own pixel scale, never a resized crop.
#[test]
fn folder_choice_pictures() {
    let Some(dir) = std::env::var_os("ALFONSO_FOLDER_PICTURES") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (name, feature, style, dark, choice) in [
        ("suggested", true, PathStyle::Mac, false, None),
        ("wider", true, PathStyle::Mac, false, Some(WIDER_PIECE)),
        (
            "narrowest",
            true,
            PathStyle::Mac,
            false,
            Some(NARROWEST_PIECE),
        ),
        ("long-path", true, PathStyle::Long, false, None),
        ("windows", true, PathStyle::Windows, false, None),
        ("dark", true, PathStyle::Mac, true, None),
        ("without-feature", false, PathStyle::Mac, false, None),
    ] {
        let (mut rt, _) = show(&sample::card(feature, style), false, dark);
        if name == "narrowest" {
            assert!(rt.accessibility_action(NARROWEST_PIECE, Action::Click, None));
            settle(&mut rt, 2);
        } else if let Some(piece) = choice {
            hover(&mut rt, piece);
        }
        let mut pictures = crate::screen_tests::gpu::Pictures::sized(SIZE.0, SIZE.1);
        pictures.capture(&mut rt);
        rt.frame(0.);
        let rgba = pictures.capture(&mut rt);
        let [x, y, w, h] = rect_of(&rt, "approval-dialog").unwrap();
        let (left, top, right, bottom) = (
            x.floor() as u32,
            y.floor() as u32,
            (x + w).ceil() as u32,
            (y + h).ceil() as u32,
        );
        let mut crop = Vec::new();
        for line in top..bottom {
            let start = 4 * (line * SIZE.0 + left) as usize;
            let end = 4 * (line * SIZE.0 + right) as usize;
            crop.extend_from_slice(&rgba[start..end]);
        }
        rune::render::write_png(
            &dir.join(format!("{name}.png")),
            right - left,
            bottom - top,
            &crop,
        )
        .unwrap();
    }
}
