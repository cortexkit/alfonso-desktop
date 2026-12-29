use super::{
    ExactMessage, Read, Recorded, Request, has_text, hit, land_whole, letter, reached, reads,
    rect_of, selected, window_with_message,
};
use crate::{
    dialog::{Dialog, call::scenes::rest::sample},
    screen_tests::top_of,
};
use alfonso_core::{
    panes::call_dialog::Tab,
    wire::transcript::{self, Message},
};
use serde_json::json;

#[test]
fn archive_and_remaining_calls_open_their_adapter_parts_from_chat() {
    for (scene, exact, fragment) in [
        ("mc-search", "SEARCHED FOR", "Memory 42182"),
        ("mc-expand", "WHAT IT GOT BACK", "93 messages"),
        ("mc-memory", "THE MEMORY", "whose clock only moves"),
        ("mc-note", "THE NOTE", "Compare the chart"),
        ("mc-reduce", "Then", "the next sweep"),
        ("program-return", "PROGRAM", "north: 16°C"),
        ("flow-reminder", "Ends by itself", "update the chart"),
        ("web-results", "SEARCHED FOR", "Read at the same time"),
        ("code-results", "SEARCHED FOR", "example/weather"),
        ("browser-page", "Did", "Station observation 1"),
        ("browser-picture", "Did", "PNG · 320 × 240"),
        ("desktop-screen", "Kept to", "Windows only"),
        ("desktop-refused", "Ended", "Refused: the screen is locked"),
    ] {
        let message = sample(scene)
            .expect("the scene has a sample")
            .message("dialog-step");
        let mut rt = window_with_message((1180., 800.), message.clone());
        hit(&mut rt, super::FIRST);
        // A call whose result the chat doesn't hold waits for the whole
        // message, which the dialog reads when it opens.
        land_whole(
            &mut rt,
            Ok(ExactMessage {
                message,
                unavailable: None,
            }),
        );
        reached(&mut rt, |rt| {
            matches!(&*rt.state.windows.first().dialog, Some(Dialog::Call(_)))
                && rect_of(rt, "call-view").is_some()
        });
        assert_eq!(selected(&rt), Tab::View, "{scene}");
        assert!(
            top_of(&rt, exact).is_some(),
            "{scene}: did not draw {exact:?}"
        );
        assert!(
            has_text(&rt, fragment),
            "{scene}: did not draw {fragment:?}"
        );
    }
}

#[test]
fn a_shell_call_still_draws_its_existing_command_view() {
    let message: Message = serde_json::from_value(json!({"messageId":"dialog-step","role":"assistant","ordinal":7,"parts":[{
        "type":"tool","tool":"bash","status":"completed","input":{"command":"printf north","description":"Show the station name"},"content":"north",
    }]})).unwrap();
    let mut rt = window_with_message((1180., 800.), message);
    hit(&mut rt, super::FIRST);
    reached(&mut rt, |rt| top_of(rt, "COMMAND").is_some());
    assert_eq!(selected(&rt), Tab::View);
    assert!(has_text(&rt, "printf north"));
    assert!(has_text(&rt, "north"));
}

const PROGRAM_TITLE: &str = "Label every reading in the station's temperature report";
const PROGRAM_PREVIEW: &str = "const observations = [\n  { station: 'stati…";
const PROGRAM_LAST: &str =
    "return observations.map(({ station, reading }) => `${station}: ${reading} °C`);";
const PROGRAM_MIDDLE: &str = "  { station: 'station-20', reading: 20 },";
const PROGRAM_PIN: &str =
    "tp1:codemode:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa:1";

/// The program's module answers that its tool has no page, so the
/// program's own view is the one drawn. Until it answers, a page could
/// still replace that view, and the View waits.
fn answer_without_page(rt: &mut rune::Runtime<crate::state::App>) {
    reached(rt, |rt| {
        reads(rt).iter().any(|read| {
            matches!(read, Recorded::Page(Request::Page(Read::Views(pins, _)), _) if pins == &[PROGRAM_PIN])
        })
    });
    for read in reads(rt) {
        if let Recorded::Page(Request::Page(Read::Views(pins, _)), send) = read
            && pins == &[PROGRAM_PIN]
        {
            send.send(Ok(serde_json::to_vec(&json!({"result":{"views":{
                PROGRAM_PIN: {"provider":"aft","recordSchema":{},"reads":[],"templateRevision":1}
            }}}))
            .unwrap()))
                .unwrap();
        }
    }
}

fn codemode_page() -> Message {
    let reply = json!({"result":{"messages":[{"messageId":"dialog-step","ordinal":7,"role":"assistant","parts":[{
        "type":"tool", "tool":"codemode", "callId":"recorded-program", "callKey":"program", "status":"completed",
        "schemaPin":PROGRAM_PIN,
        "arguments":"{\"code\":\"const observations =…", "argumentsTruncated":true,
        "input":{"code": PROGRAM_PREVIEW, "description": PROGRAM_TITLE}, "inputTruncatedFields":["/code"]
    }]}]}});
    transcript::page_messages(&serde_json::to_vec(&reply).unwrap()).remove(0)
}

/// The chat row of the program's call, named by the id the model gave it.
fn codemode_row() -> String {
    format!(
        "row-{}",
        crate::chat::served::call("dialog-step", "recorded-program")
    )
}

#[test]
fn codemode_view_waits_for_the_whole_program_and_never_shows_the_bounded_one() {
    let mut rt = window_with_message((1180., 1000.), codemode_page());
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    hit(&mut rt, &codemode_row());
    // The chat holds the program shortened. The program's view is built
    // once, from the whole program, so nothing stands in for it meanwhile.
    assert_eq!(selected(&rt), Tab::View);
    assert!(!has_text(&rt, PROGRAM_PREVIEW));
    assert!(top_of(&rt, "PROGRAM").is_none());

    let mut program = "const observations = [\n".to_owned();
    for reading in 1..=31 {
        program.push_str(&format!(
            "  {{ station: 'station-{reading}', reading: {reading} }},\n"
        ));
    }
    program.push_str("];\n");
    program.push_str(PROGRAM_LAST);
    let arguments = json!({"code": program, "description": PROGRAM_TITLE});
    let reply = json!({"result":{"fullContent":true,"messages":[{"messageId":"dialog-step","ordinal":7,"role":"assistant","parts":[{
        "type":"tool", "tool":"codemode", "callId":"recorded-program", "callKey":"program", "status":"completed",
        "arguments":arguments, "argumentsTruncated":false
    }]}]}});
    let exact = transcript::exact_message(
        &serde_json::to_vec(&reply).unwrap(),
        "dialog-step",
        sentences::Language::English,
    )
    .unwrap();
    land_whole(&mut rt, Ok(exact));
    // The whole program alone doesn't draw the view: the program's tool is
    // pinned to a module, whose page could still replace it.
    assert!(!has_text(&rt, PROGRAM_LAST));
    answer_without_page(&mut rt);
    reached(&mut rt, |rt| has_text(rt, PROGRAM_LAST));
    assert!(top_of(&rt, PROGRAM_TITLE).is_some());
    assert!(top_of(&rt, "PROGRAM").is_some());
    assert!(top_of(&rt, "DESCRIPTION").is_none());
    assert!(top_of(&rt, "Reading the whole call…").is_none());
    assert!(!has_text(&rt, PROGRAM_PREVIEW));
    assert!(!has_text(&rt, PROGRAM_MIDDLE));
    hit(&mut rt, "call-view-0-copy");
    assert_eq!(clipboard.content().unwrap().text(), program);

    hit(&mut rt, "call-view-1-show");
    reached(&mut rt, |rt| has_text(rt, &program));
    assert!(rect_of(&rt, "call-view-1-show").is_none());

    letter(&mut rt, "2");
    assert_eq!(selected(&rt), Tab::Raw);
    hit(&mut rt, "call-copy-Input");
    let raw: serde_json::Value = serde_json::from_str(clipboard.content().unwrap().text()).unwrap();
    assert_eq!(raw, arguments);
}

#[test]
fn codemode_view_reports_an_exact_read_failure_beside_the_bounded_program() {
    const FAILURE: &str = "The full call could not be read.";
    let mut rt = window_with_message((1180., 800.), codemode_page());
    hit(&mut rt, &codemode_row());
    assert!(!has_text(&rt, PROGRAM_PREVIEW));
    land_whole(&mut rt, Err(FAILURE.into()));
    answer_without_page(&mut rt);
    // With the whole program out of reach, the shortened one is all there
    // is, and its view says why beside it.
    reached(&mut rt, |rt| top_of(rt, FAILURE).is_some());
    assert_eq!(selected(&rt), Tab::View);
    assert!(has_text(&rt, PROGRAM_PREVIEW));
    assert!(top_of(&rt, "Reading the whole call…").is_none());
}
