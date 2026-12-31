use serde_json::{Value, json};

use super::*;

const STEP_TWO: &str =
    "mv ~/.local/share/cortexkit/vault/store.db ~/.local/share/cortexkit/vault/store.db.damaged";

#[test]
fn doctor_advice_tabs_in_order_and_copies_only_the_second_step() {
    let mut rt = open("doctor-advice", (800., 720.));
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    clipboard.set_text("unchanged");
    rt.update(|_, tx| tx.focus(SURFACE, false));
    for key in [
        CHECK,
        CLOSE_BUTTON,
        TABS[0],
        TABS[1],
        "doctor-copy-step-0-0",
        "doctor-copy-step-0-1",
    ] {
        press(&mut rt, Key::Tab, false);
        key_focus(&rt, key);
    }
    let button = focused(&rt).unwrap();
    assert_eq!(
        button.label.as_deref(),
        Some(format!("Copy, step 2 of 3: {STEP_TWO}").as_str())
    );
    assert!(button.visible[2] > 0. && button.visible[3] > 0.);
    crate::panes::document::outside::start_recording_copies();
    press(&mut rt, Key::Enter, false);
    for _ in 0..15 {
        if words(&rt, "Copied") {
            break;
        }
        settle(&mut rt, 1);
    }
    assert!(words(&rt, "Copied"), "the step never acknowledged the copy");
    assert_eq!(clipboard.content().unwrap().text(), STEP_TWO);
    press(&mut rt, Key::Tab, false);
    key_focus(&rt, "doctor-copy-step-0-2");

    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    press(&mut rt, Key::Enter, false);
    assert_eq!(clipboard.content().unwrap().text(), STEP_TWO);
    assert_eq!(
        crate::panes::document::outside::finish_recording_copies(),
        [STEP_TWO]
    );
}

#[test]
fn doctor_advice_wraps_a_thousand_character_detail_in_a_narrow_window() {
    let detail = format!("{}\n{}", "A".repeat(499), "B".repeat(500));
    let stdout: String = scenes::ADVICE
        .lines()
        .map(|line| {
            let mut event: Value = serde_json::from_str(line).unwrap();
            if event["type"] == "finding" {
                event["finding"]["detail"] = json!(&detail);
                event["finding"]["commands"] = json!(["echo \u{202e}example"]);
            }
            format!("{event}\n")
        })
        .collect();
    let mut rt = window_of(alfonso_core::placement::MIN_SIZE);
    rt.update(move |s, _| {
        s.doctor_recording = Some((
            Recording::Stream {
                stdout: Box::leak(stdout.into_boxed_str()),
                lines: usize::MAX,
                exit: Some(1),
            },
            0,
        ));
        s.open_doctor(crate::state::FIRST, CalledFrom::CommandList, None, None);
    });
    for _ in 0..15 {
        if rect_of(&rt, "doctor-finding-detail-0").is_some() {
            break;
        }
        settle(&mut rt, 1);
    }
    let elements = rt.elements();
    let detail_el = elements
        .iter()
        .find(|el| el.key.as_deref() == Some("doctor-finding-detail-0"))
        .unwrap();
    assert_eq!(detail_el.text.as_deref(), Some(detail.as_str()));
    let [width, height] = detail_el.text_size.expect("the detail has laid-out lines");
    let card = rect_of(&rt, &findings::card_key("vault/store.damaged")).unwrap();
    assert!(
        height > 2. * crate::ui::scale::S16,
        "the long words did not wrap"
    );
    assert!(width <= detail_el.rect[2] + 0.5);
    assert!(detail_el.rect[0] + width <= card[0] + card[2] + 0.5);
    assert!(
        elements
            .iter()
            .any(|el| el.text.as_deref() == Some("Run this in a terminal:"))
    );
    assert!(
        elements
            .iter()
            .any(|el| el.text.as_deref() == Some(r"echo \u{202E}example"))
    );
    assert!(rect_of(&rt, "doctor-copy-step-0-0").is_none());
}
