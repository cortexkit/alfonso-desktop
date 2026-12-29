use rune::{ElementInfo, Key, Runtime};

use super::{buttons, click, nothing_touches::scene, press_key, rect_of, settle};
use crate::state::App;

const SIZE: (f32, f32) = (1280., 800.);

fn text_is(e: &ElementInfo, words: &str) -> bool {
    !e.exiting && e.text.as_deref() == Some(words)
}

fn text(rt: &Runtime<App>, words: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| text_is(e, words))
        .unwrap_or_else(|| panic!("{words:?} is not drawn"))
}

#[test]
fn page_fault_the_computer_and_harness_end_before_the_rail_badge() {
    let mut rt = scene("details-elsewhere", SIZE, Some("BAKERYTEST-B"));
    press_key(&mut rt, Key::Escape);
    settle(&mut rt, 3);
    let id = rt
        .state
        .model
        .agents
        .iter()
        .find(|a| a.name == "BAKERYTEST-B")
        .expect("paired Fonso")
        .id
        .clone();
    let key = crate::rail::sight::row_key(&id);
    let elements = rt.elements();
    let path = &elements
        .iter()
        .find(|e| e.key.as_deref() == Some(key.as_str()))
        .expect("rail row")
        .path;
    let in_row = |words| {
        elements
            .iter()
            .find(|e| e.path.starts_with(path) && text_is(e, words))
            .unwrap_or_else(|| panic!("{words:?} is not in the rail row"))
    };
    let computer = in_row("vm-scratch");
    let harness = in_row("OpenCode 2");
    let badge = in_row("3");
    assert!(computer.rect[0] + computer.rect[2] <= harness.rect[0]);
    assert!(harness.rect[0] + harness.rect[2] + crate::ui::scale::CLEAR <= badge.rect[0]);
}

#[test]
fn page_fault_unpickable_import_chat_has_a_readable_name_and_one_status() {
    let title = "Billing API: invoices and retries";
    let rt = scene("import049-program-none-left", SIZE, Some(title));
    let items = rt.elements();
    assert_eq!(text(&rt, title).text_color, Some(rt.state.palette.ink_3));
    let row = items
        .iter()
        .find(|e| {
            e.role == "checkbox"
                && e.label
                    .as_deref()
                    .is_some_and(|label| label.starts_with(title))
        })
        .unwrap();
    assert!(!row.focusable);
    assert_eq!(
        row.label.as_deref(),
        Some("Billing API: invoices and retries, Can’t import yet")
    );
    assert!(
        !items.iter().any(
            |e| e.path.starts_with(&row.path) && text_is(e, "This release can't import it yet")
        )
    );
}

#[test]
fn page_fault_a_flow_origin_mark_is_one_line_even_in_the_narrow_pane() {
    let rt = scene("flows-group", SIZE, Some("SWE head persona"));
    let elements = rt.elements();
    let mut marks = elements
        .iter()
        .filter(|e| e.label.as_deref() == Some("SWE head persona") && e.role == "label")
        .peekable();
    assert!(marks.peek().is_some(), "the full label is spoken");
    for mark in marks {
        let line = elements
            .iter()
            .find(|e| e.path.starts_with(&mark.path) && text_is(e, "SWE head persona"))
            .unwrap();
        assert!(line.text_size.unwrap()[1] < 2. * 11. * crate::panes::LINE_HEIGHT);
    }
}

#[test]
fn page_fault_a_slash_command_gives_the_module_its_full_width_when_it_fits() {
    let name = "Context and Memory Manager";
    let rt = scene("chat-slash", SIZE, Some(name));
    let module = rt
        .elements()
        .into_iter()
        .find(|e| text_is(e, name) && e.path.contains("chat-slash-row-"))
        .unwrap();
    let font = rune::TextStyle::new(11.5, crate::ui::REGULAR).lh(11.5 * crate::panes::LINE_HEIGHT);
    let measured = rune::text::measure(name, &[], font, None).0;
    assert!(
        module.rect[2] + 1. >= measured,
        "the module is cut with space to spare"
    );
}

#[test]
fn page_fault_an_unavailable_command_stays_off_for_pointer_and_keyboard() {
    let mut rt = scene("chat-command-unavailable", SIZE, Some("Flush context"));
    let run = buttons::command(&mut rt, "command-run");
    assert_eq!(run.fill, rt.state.palette.rule_2);
    assert!(!run.focusable);
    click(&mut rt, run.rect);
    press_key(&mut rt, Key::Enter);
    press_key(&mut rt, Key::Text(" ".into()));
    assert!(text(&rt, "This can change by itself. You can leave this open.").rect[2] > 0.);
    assert!(rect_of(&rt, "command-busy").is_none());
}

#[test]
fn page_fault_the_question_keeps_its_lines_but_does_not_draw_marks() {
    for name in ["ask-open-one", "ask-unsent-waiting"] {
        let rt = scene(name, SIZE, None);
        let source = rt
            .state
            .model
            .asks
            .iter()
            .find(|ask| ask.q.contains("**the observatory"))
            .expect("the original Markdown question");
        let prompt = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("ask-prompt"))
            .expect("question prompt");
        let expected = source.q.replace("**", "");
        assert!(expected.contains('\n'));
        assert_eq!(prompt.text.as_deref(), Some(expected.as_str()));
    }
}

#[test]
fn page_fault_a_document_inside_an_ask_uses_the_reader_header() {
    let rt = scene("document-ask-comparison-source", SIZE, None);
    let items = rt.elements();
    assert!(
        !items
            .iter()
            .any(|e| e.key.as_deref() == Some("document-copy-notice"))
    );
    let revisions = items
        .iter()
        .find(|e| e.key.as_deref() == Some("reader-version-1"))
        .unwrap();
    assert!(revisions.visible[2] > 0. && revisions.visible[3] > 0.);
    assert!(items.iter().any(|e| {
        e.text
            .as_deref()
            .is_some_and(|text| text.starts_with("Markdown · "))
    }));
    let at = buttons::find(&items, "Open in…").expect("Open in the file header");
    let children: Vec<_> = items.iter().filter(|e| e.parent == Some(at)).collect();
    assert_eq!(
        children.first().and_then(|e| e.text.as_deref()),
        Some("Open in…")
    );
}
