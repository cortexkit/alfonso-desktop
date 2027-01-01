use super::*;
use crate::screen_tests::{click, menus, middle, press_return, rect_of, settle, window_of};
use crate::{AskScene, ask_scene};
use alfonso_core::model::ThreadEntry;
use rune::{ElementInfo, Runtime};

const PROMPT: &str = "Which entrance should we mark?";
const THREAD: &str = "The north gate closes at dusk.";
const QUOTE: &str = "Quote";
const WHOLE: &str = "Quote message";

fn ask(rt: &Runtime<App>) -> &Opened {
    let Some(Dialog::Ask(opened)) = &*rt.state.windows.first().dialog else {
        panic!("ask is not open")
    };
    opened
}

fn window() -> Runtime<App> {
    window_taking(false)
}

/// The sample ask, opened. With `photos` the ask takes photos and the window
/// reads as a live one with a settled input gate, which is when the dialog's
/// boxes show their attach buttons; the design sample never shows them.
fn window_taking(photos: bool) -> Runtime<App> {
    let mut rt = window_of((1728., 1080.));
    rt.update(move |s, _| {
        ask_scene(s, AskScene::Plain);
        let Some(Dialog::Ask(opened)) = &*s.windows.first().dialog else {
            panic!("sample ask missing")
        };
        let id = opened.id.clone();
        let now = s.model.now;
        let entry = s.model.asks.iter_mut().find(|ask| ask.id == id).unwrap();
        entry.q = PROMPT.into();
        entry.context = None;
        entry.why = None;
        entry.scope = None;
        entry.attachments.clear();
        entry.answer_photos = photos;
        entry.thread = vec![ThreadEntry {
            who: "agent".into(),
            text: THREAD.into(),
            at_ms: now,
            attachments: vec![],
            delivered_ms: None,
        }];
        super::open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &id,
        );
        if photos {
            s.model.source = alfonso_core::model::Source::Live;
            *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
        }
    });
    settle(&mut rt, 4);
    rt
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 3);
}

fn focus(rt: &mut Runtime<App>, key: &'static str) {
    rt.update(move |_, tx| tx.focus(key, false));
    settle(rt, 2);
}

fn tap(rt: &mut Runtime<App>, key: &str) {
    let at = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is not drawn"));
    click(rt, at);
    settle(rt, 3);
}

#[test]
fn the_ask_question_box_grows_up_to_half_the_dialog_then_scrolls() {
    let mut rt = window_of((900., 700.));
    rt.update(|s, _| {
        ask_scene(s, AskScene::Form);
        let Some(Dialog::Ask(opened)) = &*s.windows.first().dialog else {
            panic!("the sample form did not open")
        };
        let id = opened.id.clone();
        let thread = scenes::clarification(s.model.now);
        let form = s.model.asks.iter_mut().find(|ask| ask.id == id).unwrap();
        form.answer_photos = true;
        form.thread = thread;
        super::open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &id,
        );
    });
    settle(&mut rt, 4);
    focus(&mut rt, QUESTION);

    let bounds = |rt: &Runtime<App>, key: &str| {
        rect_of(rt, key).unwrap_or_else(|| panic!("{key} is not drawn"))
    };
    let box_key = composer_key(MentionField::Question);
    let editor = |rt: &Runtime<App>, key: &str| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.path.contains(&box_key) && e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("no {key} in the question editor"))
    };
    let bottom = |[_, y, _, h]: [f32; 4]| y + h;
    let surface = bounds(&rt, SURFACE);
    let column = thread_column(rules::two_columns(surface[2]));
    let foot = |rt: &Runtime<App>| [bounds(rt, "dismiss"), bounds(rt, "send-answers")];
    let initial_foot = foot(&rt);

    // Read partway through the thread rather than following its latest reply.
    let [x, y, w, h] = bounds(&rt, column);
    rt.wheel(x + w / 2., y + h / 2., 10_000.);
    settle(&mut rt, 3);
    rt.wheel(x + w / 2., y + h / 2., -100.);
    settle(&mut rt, 3);
    let entry = parts::entry_key(0);
    let reading_y = bounds(&rt, &entry)[1];
    let thread_bottom = bottom(bounds(&rt, column));

    let line = 17.5;
    let limit = (surface[3] / 2. / line).floor() as usize;
    assert!((7..24).contains(&limit), "the test needs an unclamped cap");
    let one = bounds(&rt, &box_key);
    assert_eq!(editor(&rt, "scroll").rect[3], line);
    press(&mut rt, Key::Text("A question".into()));
    for lines in 2..=limit {
        rt.key(KeyEvent {
            key: Key::Enter,
            mods: Mods {
                shift: true,
                ..Mods::default()
            },
        });
        press(&mut rt, Key::Text("More words".into()));
        let height = editor(&rt, "scroll").rect[3];
        assert!(
            (height - lines as f32 * line).abs() < 0.5,
            "{lines} lines should fit before scrolling, but the question editor is {height} points tall"
        );
    }
    let at_limit = bounds(&rt, &box_key);
    assert!(at_limit[1] < one[1]);
    assert_eq!(bottom(at_limit), bottom(one));
    assert_eq!(foot(&rt), initial_foot);
    assert!(bottom(bounds(&rt, column)) < thread_bottom);
    assert_eq!(bounds(&rt, &entry)[1], reading_y);

    press(&mut rt, Key::Text("\nAnother line".repeat(40)));
    assert_eq!(bounds(&rt, &box_key), at_limit);
    let input = editor(&rt, "input");
    let viewport = editor(&rt, "scroll");
    assert!(viewport.scroll_axes[1]);
    assert!(input.rect[3] > viewport.rect[3]);
    assert!(
        input.scrolled[1] > 0.,
        "the editor did not follow its caret"
    );

    let id = ask(&rt).id.clone();
    rt.update(move |s, _| scenes::stage_question_photos(s, &id));
    settle(&mut rt, 4);
    let with_photos = bounds(&rt, &box_key);
    let tray = bounds(&rt, &format!("ask-{ASKED}-photo-tray"));
    let editor_with_photos = editor(&rt, "scroll").rect;
    for tile in ["ask-photo-0", "ask-photo-1"] {
        assert!(bottom(bounds(&rt, tile)) <= editor_with_photos[1]);
    }
    let chrome = at_limit[3] - viewport.rect[3];
    let photo_limit = ((surface[3] / 2. - tray[3] - chrome) / line).floor();
    assert!(photo_limit >= 6. && photo_limit < limit as f32);
    assert_eq!(editor_with_photos[3], photo_limit * line);
    assert_eq!(with_photos[3], editor_with_photos[3] + tray[3] + chrome);
    assert!(with_photos[3] <= surface[3] / 2.);
    assert_eq!(bottom(with_photos), bottom(at_limit));
    assert_eq!(foot(&rt), initial_foot);
}

#[test]
fn a_stacked_ask_keeps_both_scroll_areas_above_a_long_draft() {
    for (width, height) in [(980., 640.), (1200., 900.), (1200., 1500.)] {
        let mut rt = window_of((width, height));
        rt.update(|s, _| {
            scenes::question_draft(s, true, true);
            s.panes.ask_dialog.layout = AskLayout::default().with_width(rules::NARROWEST);
        });
        settle(&mut rt, 8);
        focus(&mut rt, QUESTION);
        let bounds = |key: &str| rect_of(&rt, key).unwrap_or_else(|| panic!("missing {key}"));
        let answer = bounds("ask-answers");
        let thread = bounds(thread_column(false));
        let composer = bounds(&composer_key(MentionField::Question));
        let foot = bounds(crate::dialog::FOOT);
        let strip = bounds("ask-pinned-strip");
        assert!(answer[3] >= 60. && answer[1] + answer[3] < thread[1]);
        assert!(
            thread[3] >= strip[3] + 30.,
            "no room for a reply at {height} points: {thread:?}, strip {strip:?}"
        );
        assert!(thread[1] + thread[3] <= composer[1]);
        assert!(composer[1] + composer[3] <= foot[1]);
        let last = parts::entry_key(ask(&rt).taken.thread.len() - 1);
        assert!(rt.elements().iter().any(|e| !e.exiting
            && e.key.as_deref() == Some(last.as_str())
            && e.visible[3] > 0.
            && e.visible[1] + e.visible[3] > strip[1] + strip[3] + 1.));
    }
}

#[test]
fn a_long_question_with_photos_leaves_room_for_the_pinned_files_and_thread() {
    let mut rt = window_of((900., 700.));
    rt.update(|s, _| scenes::question_draft(s, false, true));
    settle(&mut rt, 4);
    focus(&mut rt, QUESTION);
    let dismiss = rect_of(&rt, "dismiss").expect("Dismiss in the foot");
    press(&mut rt, Key::Text("\nAnother line".repeat(40)));

    let name = rules::asker_name(&ask(&rt).taken, rt.state.model.agent(&ask(&rt).taken.agent));
    let caption = dialog_words(&rt, &rules::question_caption(&name).to_uppercase());
    let strip = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("ask-pinned-strip"))
        .expect("the pinned files");
    let strip_bottom = strip.rect[1] + strip.rect[3];
    assert_eq!(caption.visible, caption.rect, "the caption is clipped");
    assert_eq!(strip.visible, strip.rect, "the pinned strip is clipped");
    assert!(
        strip_bottom < caption.rect[1],
        "the strip covers the caption"
    );
    let last = parts::entry_key(ask(&rt).taken.thread.len() - 1);
    assert!(
        rt.elements().into_iter().any(|e| !e.exiting
            && e.key.as_deref() == Some(last.as_str())
            && e.visible[3] > 1.
            && e.visible[1] + e.visible[3] > strip_bottom + 1.),
        "no thread reply is visible below the pinned files"
    );
    assert_eq!(rect_of(&rt, "dismiss"), Some(dismiss));
}

fn select(rt: &mut Runtime<App>, words: &str, end: usize) -> ElementInfo {
    let element = dialog_words(rt, words);
    let path = element.path.clone();
    rt.update(move |_, tx| tx.select_text(path, 0..end));
    settle(rt, 2);
    assert_eq!(
        dialog_words(rt, words).selected.as_deref(),
        Some(&words[..end])
    );
    element
}

fn dialog_words(rt: &Runtime<App>, words: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.path.contains(SURFACE) && e.text.as_deref() == Some(words))
        .unwrap_or_else(|| panic!("no dialog text {words:?}"))
}

fn quotes(rt: &Runtime<App>) -> Vec<&str> {
    rt.state
        .panes
        .ask_dialog
        .composer(&ask(rt).id, ASKED)
        .into_iter()
        .flat_map(|draft| draft.quotes.iter().map(|part| part.quote.as_str()))
        .collect()
}

const FORM_TITLE: &str = "Choose the endpoint route";
const FORM_SUBTITLE: &str = "The route decides who owns the endpoint.";
const FORM_OPTION: &str = "Use the admin route";
const FORM_PICKED_OPTION: &str = "Use the project route";
const FORM_DETAIL: &str = "Keeps the change inside the project scope.";

fn form_window() -> Runtime<App> {
    let mut rt = window_of((1400., 1000.));
    rt.update(|s, _| ask_scene(s, AskScene::Form));
    settle(&mut rt, 4);
    rt
}

fn word_rect(rt: &Runtime<App>, words: &str) -> [f32; 4] {
    let element = dialog_words(rt, words);
    let [x, y, w, h] = element.rect;
    [x, y, w.min(element.text_size.unwrap()[0]), h]
}

fn drag_words(rt: &mut Runtime<App>, words: &str) {
    let [x, y, w, h] = word_rect(rt, words);
    let y = y + h / 2.;
    rt.pointer_move(x + 0.5, y);
    rt.pointer_down(x + 0.5, y);
    for dx in [0.25, 0.5, 0.75] {
        rt.pointer_move(x + 0.5 + dx, y);
        rt.frame(0.);
    }
    rt.pointer_move(x + w - 0.5, y);
    rt.pointer_up(x + w - 0.5, y);
    settle(rt, 3);
}

fn check_form_drag(words: &str) {
    let mut rt = form_window();
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let before = ask(&rt).picks.clone();
    drag_words(&mut rt, words);
    assert_eq!(ask(&rt).picks, before, "drag on {words:?} picked an option");
    assert_eq!(
        dialog_words(&rt, words).selected.as_deref(),
        Some(words),
        "drag on {words:?} did not draw the selected words"
    );
    let at = word_rect(&rt, words);
    menus::secondary(&mut rt, at);
    menus::pick(&mut rt, "Copy");
    assert_eq!(clipboard.content().unwrap().text(), words);
}

// An option of a single-question ask is the button that answers it: a first
// press marks it as chosen (`armed`) and a second press sends it. While its
// words were selectable text they had that text's own gesture: a press that
// travelled across them selected them and chose nothing, where the same
// press beside the words chose the option.
#[test]
fn a_press_across_an_options_words_readies_the_option_and_selects_nothing() {
    let mut rt = window();
    assert!(ask(&rt).armed.is_none());
    let words = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("ask-option-0-label"))
        .and_then(|e| e.text)
        .expect("the first option's words are drawn");
    drag_words(&mut rt, &words);
    assert!(
        dialog_words(&rt, &words).selected.is_none(),
        "a press across an option's words selected them"
    );
    assert!(
        ask(&rt).armed.is_some(),
        "a press across an option's words did not ready the option"
    );
}

#[test]
fn form_drag_selects_title() {
    check_form_drag(FORM_TITLE);
}

#[test]
fn form_drag_selects_subtitle() {
    check_form_drag(FORM_SUBTITLE);
}

#[test]
fn form_drag_selects_option_label() {
    check_form_drag(FORM_OPTION);
}

#[test]
fn form_drag_selects_option_detail() {
    check_form_drag(FORM_DETAIL);
}

#[test]
fn form_drag_does_not_scroll_and_survives_a_new_revision() {
    let mut rt = form_window();
    let last = dialog_words(&rt, "Set the first rollout share");
    assert_eq!(ask(&rt).taken.form.as_ref().unwrap().questions.len(), 6);
    assert!(last.visible[3] < last.rect[3], "the form must overflow");
    let before = dialog_words(&rt, FORM_DETAIL).scrolled;
    drag_words(&mut rt, FORM_DETAIL);
    let selection = dialog_words(&rt, FORM_DETAIL);
    assert_eq!(selection.scrolled, before, "drag scrolled the form");
    assert_eq!(selection.selected.as_deref(), Some(FORM_DETAIL));

    let id = ask(&rt).id.clone();
    let revision = ask(&rt).taken.form.as_ref().unwrap().revision + 1;
    rt.update(|s, _| {
        let form = s
            .model
            .asks
            .iter_mut()
            .find(|ask| ask.id == id)
            .unwrap()
            .form
            .as_mut()
            .unwrap();
        form.revision = revision;
    });
    settle(&mut rt, 3);
    assert_eq!(
        ask(&rt).held.borrow().form.as_ref().unwrap().revision,
        revision
    );
    assert_eq!(
        dialog_words(&rt, FORM_DETAIL).selected.as_deref(),
        Some(FORM_DETAIL)
    );
}

#[test]
fn form_middle_press_quotes_the_words_without_picking() {
    for words in [FORM_TITLE, FORM_SUBTITLE, FORM_OPTION, FORM_DETAIL] {
        let mut rt = form_window();
        let before = ask(&rt).picks.clone();
        let at = word_rect(&rt, words);
        middle(&mut rt, at);
        assert_eq!(ask(&rt).picks, before, "middle press picked {words:?}");
        assert_eq!(quotes(&rt), [words], "middle press on {words:?}");
        assert!(rect_of(&rt, "ask-quote-0").is_some());
    }
}

#[test]
fn plain_click_on_a_forms_option_words_picks_it() {
    use rune::accesskit::{Role, Toggled};

    let mut rt = form_window();
    let checked = |rt: &Runtime<App>, words| {
        rt.accessibility_tree()
            .nodes
            .into_iter()
            .find_map(|(_, node)| {
                (node.role() == Role::Button && node.label() == Some(words)).then(|| node.toggled())
            })
            .expect("the option kept its accessible button name")
    };
    assert_eq!(checked(&rt, FORM_OPTION), Some(Toggled::False));
    assert_eq!(checked(&rt, FORM_PICKED_OPTION), Some(Toggled::True));
    let at = word_rect(&rt, FORM_OPTION);
    click(&mut rt, at);
    assert_eq!(
        ask(&rt).picks[0],
        answer::Entered::Choice(Some(answer::Pick::Option("admin".into())), String::new())
    );
    assert_eq!(checked(&rt, FORM_OPTION), Some(Toggled::True));
    assert_eq!(checked(&rt, FORM_PICKED_OPTION), Some(Toggled::False));
    let at = word_rect(&rt, FORM_DETAIL);
    click(&mut rt, at);
    assert_eq!(
        ask(&rt).picks[0],
        answer::Entered::Choice(Some(answer::Pick::Option("project".into())), String::new())
    );
}

fn copy_drag(rt: &mut Runtime<App>, words: &str, expected_actions: &[&str]) {
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    drag_words(rt, words);
    assert_eq!(dialog_words(rt, words).selected.as_deref(), Some(words));
    let at = word_rect(rt, words);
    menus::secondary(rt, at);
    assert_eq!(menus::labels(rt), expected_actions);
    menus::pick(rt, "Copy");
    assert_eq!(clipboard.content().unwrap().text(), words);
}

#[test]
fn plain_ask_context_sections_and_option_words_copy_and_quote() {
    let mut rt = window();
    let id = ask(&rt).id.clone();
    let passages = [
        "Check the entrance.",
        "It closes at dusk.",
        "The northern path only.",
        "Keep the old map.",
    ];
    let label = "Use the northern path";
    let detail = "Avoids the stairs.";
    rt.update(move |s, _| {
        let entry = s.model.asks.iter_mut().find(|ask| ask.id == id).unwrap();
        entry.context = Some(passages[0].into());
        entry.why = Some(passages[1].into());
        entry.scope = Some(passages[2].into());
        entry.default = Some(passages[3].into());
        entry.options[0].label = label.into();
        entry.options[0].detail = Some(detail.into());
        super::open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &id,
        );
    });
    settle(&mut rt, 3);
    for words in [
        PROMPT,
        passages[0],
        passages[1],
        passages[2],
        passages[3],
        label,
        detail,
        THREAD,
    ] {
        let [x, y, w, h] = word_rect(&rt, words);
        assert!(
            dialog_words(&rt, words).visible[3] > 0.,
            "{words} is outside the viewport"
        );
        let actions: &[_] = if words == THREAD {
            &["Copy", "Copy message", QUOTE, WHOLE]
        } else {
            &["Copy", QUOTE]
        };
        if words == label || words == detail {
            // An option's words are the face of its button, not selectable
            // text: they are copied and quoted whole.
            let clipboard = rune::clipboard::memory();
            rt.use_clipboard(&clipboard);
            menus::secondary(&mut rt, [x, y, w, h]);
            assert_eq!(menus::labels(&rt), actions);
            menus::pick(&mut rt, "Copy");
            assert_eq!(clipboard.content().unwrap().text(), words);
        } else {
            copy_drag(&mut rt, words, actions);
        }
        middle(&mut rt, [x, y, w, h]);
        assert_eq!(quotes(&rt).last().copied(), Some(words));
        assert!(ask(&rt).armed.is_none());
        // Keep the question box at its original height so all sections stay in sight.
        let id = ask(&rt).id.clone();
        rt.update(move |s, _| {
            super::field_editor(s, crate::state::FIRST, &id, ASKED)
                .quotes
                .clear();
            super::publish_field(s, crate::state::FIRST, &id, ASKED);
        });
        settle(&mut rt, 3);
    }
}

#[test]
fn approval_facts_and_closed_prompt_copy_without_offering_quotes() {
    let mut rt = window_of((1728., 1080.));
    rt.update(|s, _| crate::approval_scene(s, crate::ApprovalScene::Ordinary));
    settle(&mut rt, 4);
    for words in ["Purpose", "Check the export preview"] {
        copy_drag(&mut rt, words, &["Copy"]);
        let at = word_rect(&rt, words);
        middle(&mut rt, at);
        assert!(quotes(&rt).is_empty());
    }
    rt.update(|s, _| ask_scene(s, AskScene::Closed));
    settle(&mut rt, 4);
    let Some(Ok(Some((ask, _)))) = landed_read(&rt.state, crate::state::FIRST) else {
        panic!("the closed ask was read whole");
    };
    let words = ask.q.clone();
    copy_drag(&mut rt, &words, &["Copy"]);
    let at = word_rect(&rt, &words);
    middle(&mut rt, at);
    assert!(quotes(&rt).is_empty());
}

#[test]
fn a_form_passage_quotes_its_own_selection_or_its_whole_text() {
    let mut rt = form_window();
    for (words, selected) in [
        (FORM_TITLE, "Choose the endpoint"),
        (FORM_SUBTITLE, "The route"),
        (FORM_OPTION, "Use the admin"),
        (FORM_DETAIL, "Keeps the change"),
    ] {
        select(&mut rt, words, selected.len());
        let at = word_rect(&rt, words);
        menus::secondary(&mut rt, at);
        assert_eq!(menus::labels(&rt), ["Copy", QUOTE]);
        menus::pick(&mut rt, QUOTE);
        assert_eq!(quotes(&rt).last().copied(), Some(selected));
    }
    select(&mut rt, FORM_TITLE, "Choose".len());
    let at = word_rect(&rt, FORM_DETAIL);
    menus::secondary(&mut rt, at);
    assert_eq!(menus::labels(&rt), [QUOTE]);
    menus::pick(&mut rt, QUOTE);
    assert_eq!(quotes(&rt).last().copied(), Some(FORM_DETAIL));
}

#[test]
#[ignore = "requires a headless graphics adapter"]
fn form_drag_selection_is_visible() {
    use rune::render::write_png;
    let dir = std::env::var_os("CAPTURE_ASK_FORM").map(std::path::PathBuf::from);
    let mut pictures = crate::screen_tests::gpu::Pictures::sized(1400, 1000);
    let mut capture = |rt: &mut Runtime<App>, name: &str| {
        let rgba = pictures.capture(rt);
        if let Some(dir) = &dir {
            write_png(&dir.join(format!("{name}.png")), 1400, 1000, &rgba).unwrap();
        }
        rgba
    };
    let flat_fill = |rgba: &[u8], [x, y, w, h]: [f32; 4]| {
        let mut counts = HashMap::<[u8; 3], usize>::new();
        for y in (y + 2.).ceil() as usize..(y + h - 2.).floor() as usize {
            for x in (x + 3.).ceil() as usize..(x + w - 3.).floor() as usize {
                let at = (y * 1400 + x) * 4;
                *counts
                    .entry(rgba[at..at + 3].try_into().unwrap())
                    .or_default() += 1;
            }
        }
        counts
            .into_iter()
            .max_by_key(|&(_, count)| count)
            .unwrap()
            .0
    };
    let mut measured = Vec::new();
    let mut rt = form_window();
    for (name, words) in [
        ("form-title", FORM_TITLE),
        ("form-subtitle", FORM_SUBTITLE),
        ("form-unpicked-label", FORM_OPTION),
        ("form-picked-label", FORM_PICKED_OPTION),
        ("form-picked-detail", FORM_DETAIL),
    ] {
        let at @ [x, y, _, h] = word_rect(&rt, words);
        rt.pointer_move(x + 0.5, y + h / 2.);
        settle(&mut rt, 2);
        let ground = flat_fill(&capture(&mut rt, &format!("{name}-ground")), at);
        drag_words(&mut rt, words);
        let painted = flat_fill(&capture(&mut rt, name), at);
        println!("{name}: ground {ground:?}, selection {painted:?}");
        let difference = (0..3)
            .map(|i| ground[i].abs_diff(painted[i]))
            .max()
            .unwrap();
        measured.push((name, difference));
    }
    let mut rt = form_window();
    let at = word_rect(&rt, FORM_OPTION);
    middle(&mut rt, at);
    capture(&mut rt, "form-middle-quote");
    assert!(
        measured.iter().all(|&(_, difference)| difference >= 16),
        "the highlight must be visible against the form ground (largest RGB channel difference): {measured:?}"
    );
}

#[test]
fn ask_question_and_own_words_offer_names_for_keys_and_pointer_and_escape_keeps_text() {
    let mut rt = window();
    let id = ask(&rt).id.clone();
    focus(&mut rt, QUESTION);
    press(&mut rt, Key::Text("Ask @".into()));
    let [x, y, w, h] = rect_of(&rt, "mention-list").expect("question has no names list");
    let [dx, dy, dw, dh] = rect_of(&rt, SURFACE).unwrap();
    assert!(x >= dx && y >= dy && x + w <= dx + dw && y + h <= dy + dh);
    let selected = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .find(|e| e.item_selected && e.role == "listitem")
            .unwrap()
            .key
            .unwrap()
    };
    let first = selected(&rt);
    press(&mut rt, Key::Down);
    let second = selected(&rt);
    assert_ne!(first, second);
    press(&mut rt, Key::Up);
    assert_eq!(selected(&rt), first);
    press_return(&mut rt, false);
    assert_eq!(
        super::shown_field(&rt.state, &id, ASKED)
            .unwrap()
            .pills()
            .count(),
        1
    );
    assert!(rect_of(&rt, "mention-list").is_none());

    focus(&mut rt, OWN_WORDS);
    press(&mut rt, Key::Text("Tell @".into()));
    assert!(rect_of(&rt, "mention-list").is_some());
    tap(&mut rt, &second);
    assert_eq!(
        super::shown_field(&rt.state, &id, ANSWER)
            .unwrap()
            .pills()
            .count(),
        1
    );
    press(&mut rt, Key::Text("and @".into()));
    assert!(rect_of(&rt, "mention-list").is_some());
    let written = rt.state.panes.ask_dialog.written(&id, ANSWER);
    press(&mut rt, Key::Escape);
    assert!(rect_of(&rt, "mention-list").is_none());
    assert_eq!(rt.state.panes.ask_dialog.written(&id, ANSWER), written);
    assert!(written.ends_with("and @"));
}

#[test]
fn ask_middle_click_quotes_whole_or_selected_prompt_thread_and_selected_file() {
    let mut rt = window();
    let prompt = dialog_words(&rt, PROMPT);
    middle(&mut rt, prompt.rect);
    assert_eq!(
        quotes(&rt),
        [PROMPT],
        "no selection: quote the whole prompt"
    );
    let thread = dialog_words(&rt, THREAD);
    middle(&mut rt, thread.rect);
    assert_eq!(quotes(&rt), [PROMPT, THREAD]);

    let mut rt = window();
    let prompt = select(&mut rt, PROMPT, "Which entrance".len());
    middle(&mut rt, prompt.rect);
    assert_eq!(quotes(&rt), ["Which entrance"]);
    assert!(rect_of(&rt, "ask-quote-0").is_some());
    let thread = select(&mut rt, THREAD, "The north gate".len());
    middle(&mut rt, thread.rect);
    assert_eq!(quotes(&rt), ["Which entrance", "The north gate"]);
    assert!(rect_of(&rt, "ask-quote-1").is_some());

    let mut rt = attached();
    let title = select(&mut rt, "Planting plan", "Planting".len());
    middle(&mut rt, title.rect);
    assert_eq!(quotes(&rt), ["Planting"]);
    tap(&mut rt, "close-attachment");
    assert!(rect_of(&rt, "ask-quote-0").is_some());
}

/// A quote stands over the question's words, in the words' own column. Its
/// row starts where the field starts, and both set their content the same
/// distance in, so the quote's strip is over the words' first letter. The
/// row ends before the send button, and where the box has an attach button
/// it starts after that. The row sits directly on the field, with no space
/// between them but their own padding.
#[test]
fn attachment_menu_quotes_the_selected_words_only_while_the_ask_can_take_them() {
    let mut rt = attached();
    let title = select(&mut rt, "Planting plan", "Planting".len());
    menus::secondary(&mut rt, title.rect);
    assert_eq!(menus::labels(&rt), ["Copy", QUOTE]);
    menus::pick(&mut rt, QUOTE);
    assert_eq!(quotes(&rt), ["Planting"]);

    rt.update(|s, _| {
        let Some(Dialog::Ask(opened)) = &mut *s.windows.first_mut().dialog else {
            unreachable!()
        };
        opened.closed = Some(Closed {
            agent: opened.taken.agent.clone(),
            read: Read::Asked(None),
            last: None,
            row: ClosedAsk {
                id: opened.id.clone(),
                question: opened.taken.q.clone(),
                outcome: "answered".into(),
                answer: None,
                closed_at: s.model.now,
                ..ClosedAsk::default()
            },
        });
        let closed = opened.closed.as_ref().unwrap();
        let (_, closing) = asks::listed_closed(&closed.agent, &closed.row);
        let (id, ask) = (opened.id.clone(), opened.taken.clone());
        land_closed(s, &id, Ok(Some((ask, closing))));
    });
    settle(&mut rt, 3);
    let title = select(&mut rt, "Planting plan", "Planting".len());
    menus::secondary(&mut rt, title.rect);
    assert_eq!(menus::labels(&rt), ["Copy"], "a closed ask offered Quote");
}

#[test]
fn a_quote_in_the_question_box_starts_where_the_words_start() {
    for photos in [true, false] {
        let mut rt = window_taking(photos);
        let prompt = select(&mut rt, PROMPT, "Which entrance".len());
        middle(&mut rt, prompt.rect);
        settle(&mut rt, 3);
        let quote = rect_of(&rt, "ask-quote-0").expect("no quote was drawn");
        let field = rect_of(&rt, QUESTION).expect("the question has no field");
        let send = rect_of(&rt, "ask-question-field-send").unwrap();
        assert!(
            (quote[0] - field[0]).abs() < 0.5,
            "the quote and the words start apart (photos: {photos}): {quote:?} {field:?}"
        );
        assert!(
            (quote[1] + quote[3] - field[1]).abs() < 0.5,
            "there is space between the quote and the words (photos: {photos}): {quote:?} {field:?}"
        );
        assert!(
            quote[0] + quote[2] <= send[0],
            "the quote runs under the send button (photos: {photos})"
        );
        let attach = rect_of(&rt, "ask-question-field-photos");
        assert_eq!(attach.is_some(), photos);
        if let Some(attach) = attach {
            assert!(
                quote[0] >= attach[0] + attach[2],
                "the quote starts under the attach button"
            );
        }
    }
}

/// Everybody's words stand in the lines they were written in: the person's
/// and a Fonso's entry, and the explanation of the question. A Fonso wrote
/// four steps on four lines, and they came out as one paragraph.
#[test]
fn a_questions_texts_keep_their_line_breaks() {
    let mut rt = window();
    rt.update(|s, _| {
        let Some(Dialog::Ask(opened)) = &*s.windows.first().dialog else {
            panic!("ask is not open")
        };
        let id = opened.id.clone();
        let now = s.model.now;
        let entry = s.model.asks.iter_mut().find(|ask| ask.id == id).unwrap();
        entry.thread = ["user", "agent"]
            .map(|who| ThreadEntry {
                who: who.into(),
                text: "1- avatars\n2- this grey\n3- later".into(),
                at_ms: now,
                attachments: vec![],
                delivered_ms: None,
            })
            .into();
        super::open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &id,
        );
    });
    settle(&mut rt, 4);
    let high =
        |rt: &Runtime<App>, at| rect_of(rt, &super::parts::bubble_key(at)).expect("an entry")[3];
    assert_eq!(high(&rt, 0), high(&rt, 1), "both have three lines");

    let explained = |rt: &mut Runtime<App>, words: &'static str| {
        rt.update(move |s, _| {
            let Some(Dialog::Ask(opened)) = &*s.windows.first().dialog else {
                panic!("ask is not open")
            };
            let id = opened.id.clone();
            let ask = s.model.asks.iter_mut().find(|ask| ask.id == id).unwrap();
            ask.context = Some(words.into());
        });
        settle(rt, 4);
        rt.elements()
            .into_iter()
            .find(|element| {
                let key = element.key.as_deref();
                !element.exiting && key.is_some_and(|key| key.starts_with("ask-passage-"))
            })
            .expect("the explanation")
            .rect[3]
    };
    let one = explained(&mut rt, "Open the page. Press Add. Wait.");
    let three = explained(&mut rt, "Open the page.\nPress Add.\nWait.");
    assert!(three > one * 2.5, "{three} for three lines, {one} for one");
}

/// A quote in a thread entry has a 3 pt strip at the text's left edge, in
/// the accent colour of the agent that asked, and its words in the second
/// ink, starting 0.9 of the text's size after the strip. The kit's own quote, which the rest of
/// the dialog keeps, has a faint 2 pt rule and words in the text's colour.
#[test]
fn a_quote_in_the_thread_has_a_strip_in_the_asking_alfonsos_colour() {
    let mut rt = window();
    rt.update(|s, _| {
        let Some(Dialog::Ask(opened)) = &*s.windows.first().dialog else {
            panic!("ask is not open")
        };
        let id = opened.id.clone();
        let now = s.model.now;
        let entry = s.model.asks.iter_mut().find(|ask| ask.id == id).unwrap();
        entry.thread = vec![ThreadEntry {
            who: "user".into(),
            text: "Before the quote\n\n> The north gate\n\nAfter the quote".into(),
            at_ms: now,
            attachments: vec![],
            delivered_ms: None,
        }];
        super::open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &id,
        );
    });
    settle(&mut rt, 4);
    let s = &rt.state;
    let agent = s
        .agent(&ask(&rt).taken.agent)
        .expect("the sample ask names a Fonso");
    let strip = crate::ui::accent(Some(agent), &s.palette).color();
    assert_ne!(strip, s.palette.rule_2, "the Fonso has a colour of its own");
    let plain = dialog_words(&rt, "Before the quote");
    let quoted = dialog_words(&rt, "The north gate");
    assert_eq!(quoted.text_color, Some(s.palette.ink_2));
    let inset = quoted.rect[0] - plain.rect[0];
    assert!(
        (inset - (3. + 13.5 * 0.9)).abs() < 0.5,
        "the quote's words start {inset} pt in"
    );
    assert!(
        rt.elements().into_iter().any(|e| !e.exiting
            && e.path.contains(SURFACE)
            && (e.rect[0] - plain.rect[0]).abs() < 0.5
            && (e.border_color == Some(strip)
                || (e.fill == strip && (e.rect[2] - 3.).abs() < 0.5))),
        "no 3 pt strip in the Fonso's colour at the text's left edge"
    );
}

fn attached() -> Runtime<App> {
    let mut rt = window_of((1728., 1080.));
    rt.update(|s, _| super::super::document::scenes::attached(s, None));
    settle(&mut rt, 3);
    tap(&mut rt, "attachment-0");
    rt
}

#[test]
fn an_attached_file_keeps_its_copy_menu_while_the_ask_is_busy() {
    let mut rt = attached();
    rt.update(|s, _| {
        let Some(Dialog::Ask(opened)) = &mut *s.windows.first_mut().dialog else {
            unreachable!()
        };
        opened.exchange.start(false);
    });
    settle(&mut rt, 3);
    let title = select(&mut rt, "Planting plan", "Planting".len());
    menus::secondary(&mut rt, title.rect);
    let labels = menus::labels(&rt);
    assert!(labels.iter().any(|label| label == "Copy"));
    assert!(!labels.iter().any(|label| label == QUOTE));
}

#[test]
fn ask_quote_remove_and_empty_backspace_join_the_words_and_arrows_cross_the_card() {
    let mut rt = window();
    let id = ask(&rt).id.clone();
    focus(&mut rt, QUESTION);
    press(&mut rt, Key::Text("Opening".into()));
    let prompt = select(&mut rt, PROMPT, "Which entrance".len());
    middle(&mut rt, prompt.rect);
    press(&mut rt, Key::Up);
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.focused && e.path.contains("ask-before-0-0"))
    );
    press(&mut rt, Key::Down);
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.focused && e.path.contains(QUESTION))
    );
    press(&mut rt, Key::Backspace);
    assert!(quotes(&rt).is_empty());
    assert_eq!(rt.state.panes.ask_dialog.written(&id, ASKED), "Opening");
    let prompt = select(&mut rt, PROMPT, "Which entrance".len());
    middle(&mut rt, prompt.rect);
    press(&mut rt, Key::Text("Comment".into()));
    tap(&mut rt, "ask-unquote-0");
    assert!(quotes(&rt).is_empty());
    assert_eq!(
        rt.state.panes.ask_dialog.written(&id, ASKED),
        "Opening\n\nComment"
    );
}

#[test]
fn ask_menus_quote_selected_words_or_whole_messages_only_on_open_asks() {
    let mut rt = window();
    let prompt = select(&mut rt, PROMPT, "Which entrance".len());
    menus::secondary(&mut rt, prompt.rect);
    assert_eq!(menus::labels(&rt), ["Copy", QUOTE]);
    menus::pick(&mut rt, QUOTE);
    assert_eq!(quotes(&rt), ["Which entrance"]);
    let thread = select(&mut rt, THREAD, "The north gate".len());
    menus::secondary(&mut rt, thread.rect);
    assert_eq!(menus::labels(&rt), ["Copy", "Copy message", QUOTE, WHOLE]);
    menus::pick(&mut rt, WHOLE);
    assert_eq!(quotes(&rt), ["Which entrance", THREAD]);

    rt.update(|s, _| {
        let Some(Dialog::Ask(opened)) = &mut *s.windows.first_mut().dialog else {
            unreachable!()
        };
        opened.exchange.start(false);
    });
    settle(&mut rt, 3);
    let thread = select(&mut rt, THREAD, "The north gate".len());
    menus::secondary(&mut rt, thread.rect);
    // Picking the text must keep the existing quotes while the question is in flight.
    menus::pick(&mut rt, WHOLE);
    assert_eq!(quotes(&rt), ["Which entrance", THREAD]);

    rt.update(|s, _| {
        let Some(Dialog::Ask(opened)) = &mut *s.windows.first_mut().dialog else {
            unreachable!()
        };
        opened.exchange = Exchange::default();
        opened.closed = Some(Closed {
            agent: opened.taken.agent.clone(),
            read: Read::Asked(None),
            last: None,
            row: ClosedAsk {
                id: opened.id.clone(),
                question: opened.taken.q.clone(),
                outcome: "answered".into(),
                answer: None,
                closed_at: s.model.now,
                ..ClosedAsk::default()
            },
        });
        let closed = opened.closed.as_ref().unwrap();
        let (_, closing) = asks::listed_closed(&closed.agent, &closed.row);
        let (id, ask) = (opened.id.clone(), opened.taken.clone());
        land_closed(s, &id, Ok(Some((ask, closing))));
    });
    settle(&mut rt, 3);
    let thread = select(&mut rt, THREAD, "The north gate".len());
    menus::secondary(&mut rt, thread.rect);
    assert_eq!(
        menus::labels(&rt),
        ["Copy", "Copy message"],
        "a closed ask offered quote actions"
    );
}

#[test]
fn a_quote_draft_reopens_from_disk_but_a_scripted_window_writes_none() {
    for scripted in [false, true] {
        let mut rt = window();
        let id = ask(&rt).id.clone();
        let folder = super::photo_tests::Folder::new();
        let path = folder.0.clone();
        rt.update(move |s, _| {
            *s.drafts = DraftsFile::open(Some(&path));
            if scripted {
                s.windows.first_mut().gate.look_only();
            }
        });
        let prompt = select(&mut rt, PROMPT, "Which entrance".len());
        middle(&mut rt, prompt.rect);
        press(&mut rt, Key::Text("The lower one?".into()));
        settle(&mut rt, 90);
        let file = folder.0.join("drafts.json");
        if scripted {
            assert!(!file.exists(), "a script wrote its quote draft");
            continue;
        }
        let stored = DraftsFile::open(Some(&folder.0));
        let saved = stored
            .get(&ask_key(&id, ASKED))
            .expect("the quoted draft was not written");
        assert_eq!(saved.quotes[0].quote, "Which entrance");
        assert_eq!(saved.text, "The lower one?");
        rt.update(move |s, _| {
            s.close_dialog(crate::state::FIRST);
            s.panes
                .ask_dialog
                .drafts
                .remove(&(id.clone(), ASKED.into()));
            *s.drafts = stored;
            super::open(
                s,
                crate::dialog::one_holder::By::Itself(s.windows.first_id()),
                &id,
            );
        });
        settle(&mut rt, 4);
        assert!(rect_of(&rt, "ask-quote-0").is_some());
        assert_eq!(quotes(&rt), ["Which entrance"]);
        assert_eq!(
            rt.state.panes.ask_dialog.written(&ask(&rt).id, ASKED),
            "The lower one?"
        );
    }
}
