use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};

use super::*;
use crate::panes::ask_dialog::program_input_scenes::record;
use crate::screen_tests::top_of;

fn with_arguments(args: Vec<String>) -> Card {
    let mut record = record("fleet-resolved", false);
    let encoded = &mut record["secretUse"]["items"][0]["statement_b64url"];
    let bytes = URL_SAFE_NO_PAD.decode(encoded.as_str().unwrap()).unwrap();
    let mut statement: Value = serde_json::from_slice(&bytes).unwrap();
    statement["run"]["args"] = json!(args);
    *encoded = json!(URL_SAFE_NO_PAD.encode(serde_jcs::to_vec(&statement).unwrap()));
    card_of(&record)
}

fn window(card: &Card) -> Fleet {
    Fleet::open_in(window_of((1280., 860.)), card, Some(fleet_home(F)), |s| {
        trusted(s);
        s.data.fleet.agents.insert(
            "agent-A".into(),
            crate::panes::ask_dialog::fleet_scenes::fonso("Cedar"),
        );
        *s.data.this_computer = Some("Studio".into());
    })
}

#[test]
fn program_input_waits_for_the_end_of_64_arguments_before_keyboard_allow() {
    let _on = fleet_secret_card::allow_for_tests();
    let args: Vec<_> = (0..64)
        .map(|i| format!("argument-{i:02}-{}", "x".repeat(20)))
        .collect();
    assert_eq!(args.iter().map(String::len).sum::<usize>(), 2048);
    let card = with_arguments(args.clone());
    let mut w = window(&card);
    let read = |rt: &Runtime<App>| {
        !crate::panes::ask_dialog::sight::unread(&rt.state, rt.state.windows.first_id())
    };
    assert!(!read(&w.rt));
    assert!(w.allow_drawn());
    assert!(w.reads("Allow once"));
    for _ in 0..20 {
        if read(&w.rt) {
            break;
        }
        w.press("1");
        assert_eq!(w.commits(), 0, "Allow went before the end was in sight");
    }
    assert!(read(&w.rt), "the end never came into sight");
    assert!(w.reads(args.last().unwrap()));
    w.press("1");
    assert_eq!(w.commits(), 1);
    assert!(
        w.choices().is_empty(),
        "the vault has not confirmed the run"
    );
    let request_id = "01HF7YAT000000000000000100";
    w.answer(Ok(commit_tests::granted(request_id)));
    let choices = w.choices();
    assert_eq!(choices.len(), 1);
    assert_eq!(choices[0]["params"]["choiceId"], "allow");
    assert_eq!(
        choices[0]["params"]["clientFeatures"],
        json!([
            "secret-use-approval",
            "secret-use-envelope",
            "secret-program-input"
        ])
    );
    assert!(choices[0]["params"].get("envelope_b64url").is_none());
}

#[test]
fn program_input_declines_by_keyboard_without_asking_the_vault() {
    let _on = fleet_secret_card::allow_for_tests();
    let card = card_of(&record("fleet-resolved", false));
    let mut w = window(&card);
    assert!(w.reads("Don’t allow"));
    w.press("2");
    w.press("2");
    let sent = w.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["params"]["choiceId"], "decline");
    assert_eq!(
        sent[0]["params"]["clientFeatures"][2],
        "secret-program-input"
    );
    assert_eq!(w.commits(), 0);
}

#[test]
fn program_input_keeps_the_rtl_argument_between_its_neighbours() {
    let _on = fleet_secret_card::allow_for_tests();
    let card = with_arguments(
        ["first argument", "שלום", "last argument"]
            .map(str::to_owned)
            .into(),
    );
    let w = window(&card);
    let y = |word| top_of(&w.rt, word).unwrap_or_else(|| panic!("missing line {word:?}"));
    assert!(y("\"first argument\"") < y("שלום"));
    assert!(y("שלום") < y("\"last argument\""));
}
