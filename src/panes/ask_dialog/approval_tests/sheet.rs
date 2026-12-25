use std::cell::Cell;

use alfonso_core::wire::consent::{Card, Update};

use super::*;
use crate::source::ApprovalRecheck;

const DETAILS: &str = "approval-details";
const FOOT: &str = "approval-foot";
const SCROLL: &str = approval_view::CARD;

fn until(rt: &mut Runtime<App>, description: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..20 {
        if ready(rt) {
            return;
        }
        rt.frame(0.);
    }
    assert!(ready(rt), "the window never showed {description}");
}

fn long_flow(rt: &mut Runtime<App>, id: &str) {
    let id = id.to_string();
    rt.update(move |s, _| {
        let card = s.data.approvals.cards.get_mut(&id).unwrap();
        let explanation = &mut card.explanation.as_mut().unwrap().text;
        *explanation = (0..60).map(|i| format!("Step {i}.\n")).collect();
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
        assert!(open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &id
        ));
        picture_approval_folds(s, crate::state::FIRST, true, true);
    });
    until(rt, "the long flow sheet and foot", |rt| {
        rect_of(rt, FOOT).is_some() && rect_of(rt, SCROLL).is_some()
    });
}

#[test]
fn the_approval_foot_stays_in_place_while_the_long_card_scrolls() {
    let (mut rt, id, _) = window(ApprovalScene::Flow, false);
    rt.set_viewport((1000., 700.), 1.);
    long_flow(&mut rt, &id);
    let above = rect_of(&rt, "approval-question").unwrap()[1];
    let foot = rect_of(&rt, FOOT).unwrap();
    rt.update(|_, tx| tx.scroll_to_y(SCROLL, 110.));
    until(&mut rt, "the card scrolled under the head", |rt| {
        rect_of(rt, "approval-question").unwrap()[1] < above - 50.
    });
    assert_eq!(
        rect_of(&rt, FOOT),
        Some(foot),
        "the answer foot moved with the scroll"
    );
}

#[test]
fn an_open_danger_zone_taller_than_half_the_sheet_scrolls_with_the_card() {
    let (mut rt, id, _) = window(ApprovalScene::Ordinary, false);
    rt.set_viewport((1000., 700.), 1.);
    rt.update(move |s, _| {
        let card = s.data.approvals.cards.get_mut(&id).unwrap();
        let wide_grant = card
            .options
            .iter()
            .find(|choice| choice.danger)
            .unwrap()
            .clone();
        for i in 0..5 {
            let mut extra = wide_grant.clone();
            extra.id = format!("danger-{i}");
            card.options.push(extra);
        }
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
        assert!(open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &id
        ));
        picture_approval(s, crate::state::FIRST, true, false);
    });
    until(&mut rt, "the long Danger zone", |rt| {
        rect_of(rt, FOOT).is_some_and(|rect| rect[3] > 318.)
    });
    let top = rect_of(&rt, FOOT).unwrap()[1];
    rt.update(|_, tx| tx.scroll_to_y(SCROLL, 110.));
    until(&mut rt, "the long foot scrolled with the card", |rt| {
        rect_of(rt, FOOT).unwrap()[1] < top - 50.
    });
}

#[test]
fn details_unfolds_in_place_without_moving_the_reading_position() {
    let (mut rt, id, _) = window(ApprovalScene::Flow, false);
    rt.set_viewport((1000., 700.), 1.);
    long_flow(&mut rt, &id);
    rt.update(|s, _| {
        let Some(Dialog::Ask(opened)) = &mut *s.windows.first_mut().dialog else {
            panic!("not open")
        };
        opened.approval_folds.details = Some(false);
    });
    until(&mut rt, "the folded Details row", |rt| {
        rect_of(rt, "ask-fact-0").is_none()
    });
    rt.update(|_, tx| tx.scroll_to_bottom_instant(SCROLL));
    until(
        &mut rt,
        "the folded details at the reading position",
        |rt| {
            rect_of(rt, DETAILS).is_some_and(|details| details[1] < rect_of(rt, FOOT).unwrap()[1])
                && rect_of(rt, "ask-fact-0").is_none()
        },
    );
    let before = rect_of(&rt, DETAILS).unwrap()[1];
    hit(&mut rt, DETAILS, 0.);
    until(&mut rt, "the first fact in the open disclosure", |rt| {
        rect_of(rt, "ask-fact-0").is_some()
    });
    assert_eq!(rect_of(&rt, DETAILS).unwrap()[1], before);
}

/// An ordinary consent card shows its dry run open in the card, above
/// Details, as the phone does; its source waits in Details, folded until
/// pressed. No ordinary card in the sample replies under fixtures/ carries
/// either, so both are set here.
#[test]
fn an_ordinary_card_shows_its_dry_run_and_opens_its_source_from_details() {
    use alfonso_core::wire::consent::{DryRun, Source};

    const WOULD: &str = "Would copy the page's text";
    const CODE: &str = "print(page.text)";
    let (mut rt, id, _) = window(ApprovalScene::Consent, false);
    let card = id.clone();
    rt.update(move |s, _| {
        let card = s.data.approvals.cards.get_mut(&card).unwrap();
        card.dry_run = Some(DryRun::Structured {
            summary: "Opening the page in a private tab worked.".into(),
            would: vec![WOULD.into()],
            problems: Vec::new(),
        });
        card.source = Some(Source {
            language: Some("python".into()),
            text: CODE.into(),
        });
    });
    open_in_dialog(&mut rt, &id);
    until(&mut rt, "the dry run above the folded Details", |rt| {
        rect_of(rt, approval_view::sections::DRY_RUN_TEXT)
            .zip(rect_of(rt, DETAILS))
            .is_some_and(|(lines, details)| lines[1] < details[1])
    });
    assert!(
        rect_of(&rt, "approval-source").is_none(),
        "the source showed while Details was folded"
    );
    hit(&mut rt, DETAILS, 0.);
    until(&mut rt, "the folded source in the open Details", |rt| {
        rect_of(rt, "approval-source").is_some()
    });
    assert!(top_of(&rt, CODE).is_none(), "the source opened by itself");
    assert!(
        rect_of(&rt, "approval-dry-run").is_none(),
        "Details repeats the dry run the card already shows"
    );
    hit(&mut rt, "approval-source", 0.);
    until(&mut rt, "the source's code", |rt| {
        top_of(rt, CODE).is_some()
    });
}

#[test]
fn silence_line_wraps_as_literal_text_and_is_spoken_verbatim() {
    let (mut rt, id, _) = window(ApprovalScene::Consent, false);
    rt.set_viewport((1000., 700.), 1.);
    let request: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/flow-decision-phone-v1.3/decision-grant-lost-request.json"
    ))
    .unwrap();
    let filed = request["no_answer"]
        .as_str()
        .expect("the filed silence line");
    // Make the line long enough to wrap, with characters Markdown would hide.
    let words = format!("{filed} **{filed}** {filed}");
    let words = words.as_str();
    let card = id.clone();
    let text = words.to_owned();
    rt.update(move |s, _| {
        s.data.approvals.cards.get_mut(&card).unwrap().no_answer = Some(text);
    });
    open_in_dialog(&mut rt, &id);
    until(&mut rt, "the answer footer", |rt| {
        rect_of(rt, FOOT).is_some()
    });

    assert!(
        top_of(&rt, words).is_some(),
        "the footer must draw the whole literal silence line"
    );
    assert!(top_of(&rt, "If you don't answer: Not now").is_none());
    let [_, _, width, height] = rect_of(&rt, "approval-no-answer").unwrap();
    assert!(
        height >= 34. && width <= rect_of(&rt, FOOT).unwrap()[2],
        "the silence line must wrap within the footer, got {width}×{height}"
    );
    let tree = rt.accessibility_tree();
    assert!(
        tree.nodes
            .iter()
            .any(|(_, node)| node.label() == Some(words) || node.value() == Some(words)),
        "the screen reader must get the same literal silence line"
    );
}

#[test]
fn show_all_changes_to_show_less() {
    let (mut rt, id, _) = window(ApprovalScene::Flow, false);
    set_explanation(&mut rt, &id, scenes::CUT_FLOW_EXPLANATION);
    open_in_dialog(&mut rt, &id);
    assert!(top_of(&rt, "Show all").is_some());
    hit(&mut rt, "approval-show-all", 0.);
    until(&mut rt, "Show less", |rt| top_of(rt, "Show less").is_some());
    assert!(top_of(&rt, "Show all").is_none());
}

/// A card's preview shows its first part above the answers; Show all, a
/// control the keyboard reaches, opens the whole text there, and pressing it
/// sends nothing.
#[test]
fn show_all_opens_the_whole_preview_of_what_the_card_will_send() {
    use crate::screen_tests::labelled;
    use alfonso_core::panes::ask_dialog::approval::sheet::preview_excerpt;
    use approval_view::sections::{PREVIEW_MORE, PREVIEW_TEXT};

    let (mut rt, id, wire) = window(ApprovalScene::Consent, false);
    rt.update(|s, _| {
        scenes::with_email_preview(s);
    });
    open_in_dialog(&mut rt, &id);
    until(&mut rt, "the folded preview", |rt| {
        rect_of(rt, PREVIEW_MORE).is_some()
    });
    let excerpt = format!("{}\u{2026}", preview_excerpt(scenes::LONG_EMAIL).unwrap());
    assert!(top_of(&rt, &excerpt).is_some(), "the preview's first part");
    assert!(top_of(&rt, scenes::LONG_EMAIL).is_none());
    assert!(
        labelled(&rt, "Show all").is_some(),
        "Show all is a control the keyboard reaches"
    );
    hit(&mut rt, PREVIEW_MORE, 0.);
    until(&mut rt, "the whole preview", |rt| {
        top_of(rt, scenes::LONG_EMAIL).is_some()
    });
    assert!(rect_of(&rt, PREVIEW_TEXT).is_some());
    assert!(labelled(&rt, "Show less").is_some());
    assert!(
        wire.borrow().is_empty(),
        "opening the preview sent an answer"
    );
}

const EXPLANATION: &str = "Check the queue before changing the schedule for the morning rounds.\nCount each waiting job once.\nLeave a note when the count changes.\nKeep the last count if the queue cannot be reached.";
const EXPLANATION_MORE: &str = "approval-show-all";

fn set_explanation(rt: &mut Runtime<App>, id: &str, text: &'static str) {
    let id = id.to_owned();
    rt.update(move |s, _| {
        s.data
            .approvals
            .cards
            .get_mut(&id)
            .unwrap()
            .explanation
            .as_mut()
            .unwrap()
            .text = text.into();
    });
}

fn explanation_window() -> Runtime<App> {
    let (mut rt, id, _) = window(ApprovalScene::Flow, false);
    rt.set_viewport((900., 700.), 1.);
    rt.set_font_families("Inter", "ui-monospace");
    set_explanation(&mut rt, &id, EXPLANATION);
    open_in_dialog(&mut rt, &id);
    until(&mut rt, "the explanation measured in the approval", |rt| {
        opened(rt).explanation_height.is_some()
    });
    rt
}

#[test]
fn a_fitting_approval_explanation_has_no_show_all() {
    let rt = explanation_window();
    assert!(
        rect_of(&rt, EXPLANATION_MORE).is_none(),
        "a fitting approval explanation still offers Show all (measured {:?})",
        opened(&rt).explanation_height,
    );
    assert!(top_of(&rt, EXPLANATION).is_some());
}

#[test]
fn narrowing_and_widening_the_approval_sheet_rechecks_its_explanation_fold() {
    let mut rt = explanation_window();
    let wide = opened(&rt).explanation_height.unwrap();
    rt.set_viewport((420., 700.), 1.);
    until(
        &mut rt,
        "the explanation measured at the narrower width",
        |rt| opened(rt).explanation_height.unwrap() > wide,
    );
    assert!(
        rect_of(&rt, EXPLANATION_MORE).is_some(),
        "a cut approval explanation does not offer Show all (measured {:?})",
        opened(&rt).explanation_height,
    );
    rt.set_viewport((900., 700.), 1.);
    until(
        &mut rt,
        "the explanation measured at the wider width",
        |rt| opened(rt).explanation_height == Some(wide),
    );
    assert!(rect_of(&rt, EXPLANATION_MORE).is_none());
}

#[test]
fn a_fitting_approval_explanation_keeps_the_window_quiet_after_an_equal_report() {
    let mut rt = explanation_window();
    rt.update(|s, _| {
        s.set_shown_root(alfonso_core::views::Node::pane(
            1,
            crate::views::Component::Empty,
        ));
        s.model.agents.clear();
    });
    rt.check_live_only(false);
    settle(&mut rt, 48);
    let before = rect_of(&rt, "approval-question").unwrap();
    let version = crate::shown::Shown::version(&rt.state.windows.first().dialog);
    // The sheet moves when centred in a wider window without gaining any width.
    rt.set_viewport((980., 700.), 1.);
    rt.frame(0.);
    let after = rect_of(&rt, "approval-question").unwrap();
    assert!(after[0] > before[0]);
    assert_eq!(after[2..], before[2..]);
    settle(&mut rt, 48);
    assert_eq!(
        crate::shown::Shown::version(&rt.state.windows.first().dialog),
        version,
        "the equal-height explanation report wrote the dialog",
    );
    let commits = rt.stats.commits;
    assert_eq!(
        rt.wake_deadline(),
        None,
        "the approval sheet scheduled a wake"
    );
    assert!(
        !rt.frame(1. / 60.),
        "the settled approval asked for a frame"
    );
    assert_eq!(
        rt.stats.commits, commits,
        "the approval sheet rebuilt the window"
    );
}

fn focus(rt: &mut Runtime<App>) -> Option<String> {
    let mut focused = None;
    rt.update(|_, tx| focused = tx.focused().map(str::to_owned));
    focused
}

#[test]
fn digits_z_tab_space_and_escape_reach_the_approval_controls() {
    let (mut rt, id, wire) = window(ApprovalScene::Ordinary, true);
    open_in_dialog(&mut rt, &id);
    press(&mut rt, Key::Tab);
    assert_eq!(focus(&mut rt).as_deref(), Some("option-1"));
    press(&mut rt, Key::Tab);
    assert_eq!(focus(&mut rt).as_deref(), Some("option-3"));
    press(&mut rt, Key::Tab);
    assert_eq!(focus(&mut rt).as_deref(), Some("danger-zone"));
    press(&mut rt, Key::Tab);
    assert_eq!(focus(&mut rt).as_deref(), Some(DETAILS));
    press(&mut rt, Key::Text(" ".into()));
    until(&mut rt, "details opened by Space", |rt| {
        rect_of(rt, "ask-fact-0").is_some()
    });
    number(&mut rt, "z");
    assert!(rect_of(&rt, "option-2").is_some());
    number(&mut rt, "2");
    assert!(opened(&rt).armed.is_some());
    press(&mut rt, Key::Escape);
    assert!(opened(&rt).armed.is_none());
    assert!(wire.borrow().is_empty());
    press(&mut rt, Key::Escape);
    assert!(rt.state.windows.first().dialog.is_none());
}

/// An answer row is one button: over its words the pointer is a hand, as
/// over the rest of the row, never a text cursor.
#[test]
fn the_pointer_is_a_hand_over_an_answers_words() {
    let (mut rt, id, _) = window(ApprovalScene::Ordinary, true);
    open_in_dialog(&mut rt, &id);
    let words = rect_of(&rt, "ask-option-0-label").expect("the first answer's words");
    rt.pointer_move(words[0] + 4., words[1] + words[3] / 2.);
    rt.frame(0.);
    assert_eq!(rt.cursor(), rune::Cursor::Pointer);
}

#[test]
fn typed_approval_opens_with_the_secure_field_focused() {
    let (mut rt, id, _) = window(ApprovalScene::Typed, false);
    open_in_dialog(&mut rt, &id);
    assert_eq!(focus(&mut rt).as_deref(), Some(approval_view::SECRET_FIELD));
    press(&mut rt, Key::Tab);
    assert_eq!(focus(&mut rt).as_deref(), Some("option-1"));
}

#[test]
fn approval_dialog_is_one_column_in_a_wide_and_a_narrow_window() {
    for (width, height, sheet_width) in
        [(1728., 1080., 560.), (980., 640., 560.), (520., 700., 472.)]
    {
        let (mut rt, id, _) = window(ApprovalScene::Long, false);
        rt.set_viewport((width, height), 1.);
        open_in_dialog(&mut rt, &id);
        let surface = rect_of(&rt, SURFACE).unwrap();
        assert!(
            rect_of(&rt, "ask-header").is_none(),
            "the old ask dialog drew the approval"
        );
        let card = rect_of(&rt, SCROLL).expect("the standalone approval scroll viewport");
        let foot = rect_of(&rt, FOOT).unwrap();
        assert_eq!(surface[2], sheet_width);
        assert_eq!(card[0], foot[0]);
        assert_eq!(card[2], foot[2]);
        assert!(card[1] < foot[1] && surface[3] <= height - 64.);
    }
}

#[test]
fn an_ordinary_ask_still_opens_the_ask_dialog() {
    let mut rt = window_of((1728., 1080.));
    rt.update(|s, _| crate::ask_scene(s, crate::AskScene::Plain));
    until(&mut rt, "the ordinary ask heading", |rt| {
        rect_of(rt, "ask-header").is_some()
    });
    assert!(rect_of(&rt, "approval-dialog").is_none());
}

#[test]
fn an_approval_from_asks_or_a_chat_card_opens_the_same_one_column_sheet() {
    let (mut rt, id, _) = window(ApprovalScene::Ordinary, false);
    rt.update(|s, _| crate::pane_alone(s, crate::views::Component::Asks));
    let row = format!("ask-{id}");
    until(&mut rt, "the Asks pane's approval row", |rt| {
        rect_of(rt, &row).is_some()
    });
    hit(&mut rt, &row, 0.);
    assert_eq!(opened(&rt).id, id);
    assert!(rect_of(&rt, "approval-dialog").is_some());
    press(&mut rt, Key::Escape);
    let listed = rt
        .state
        .model
        .asks
        .iter()
        .find(|ask| ask.id == id)
        .unwrap()
        .clone();
    rt.update(move |s, _| {
        super::super::open_from_chat(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &listed.agent,
            &crate::chat::items::Opens {
                ask: listed.id,
                outcome: String::new(),
                answer: None,
                closed_at: 0,
            },
            &listed.q,
        );
    });
    until(&mut rt, "the approval from a chat card", |rt| {
        rect_of(rt, "approval-dialog").is_some()
    });
    assert_eq!(opened(&rt).id, id);
}

fn uncertain() -> (Runtime<App>, String, Wire, Rc<Cell<u64>>) {
    let (mut rt, id, wire) = window(ApprovalScene::Ordinary, true);
    let reads = Rc::new(Cell::new(0));
    let seen = reads.clone();
    let check = id.clone();
    rt.update(move |s, _| {
        let pending = s.data.approvals.cards[&check].clone();
        s.data.apply_approval(Update::All(vec![pending]));
        s.panes.ask_dialog.approval_read = Some(Box::new(move |id, serial| {
            assert_eq!(id, check);
            assert_eq!(seen.replace(serial), 0, "more than one read was started");
        }))
    });
    open_in_dialog(&mut rt, &id);
    number(&mut rt, "1");
    number(&mut rt, "1");
    let request = wire.borrow()[0].clone();
    rt.update(move |s, _| {
        s.data.approval_replies.push(ApprovalReply {
            request,
            result: AnswerDelivery::Uncertain("private transport reason".into()),
        })
    });
    until(&mut rt, "an uncertain send and one recheck", |rt| {
        reads.get() != 0 && top_of(rt, approval::sheet::SENDING).is_some()
    });
    assert!(top_of(&rt, "private transport reason").is_none());
    number(&mut rt, "1");
    number(&mut rt, "1");
    assert_eq!(wire.borrow().len(), 1);
    (rt, id, wire, reads)
}

fn checked(rt: &mut Runtime<App>, serial: u64, result: Result<Option<Card>, String>) {
    rt.update(move |s, _| {
        s.data
            .approval_rechecks
            .push(ApprovalRecheck { serial, result })
    });
}

#[test]
fn uncertain_answer_then_pending_read_returns_the_rows_without_a_resend() {
    let (mut rt, id, wire, reads) = uncertain();
    let pending = rt.state.data.approvals.cards[&id].clone();
    checked(&mut rt, reads.get(), Ok(Some(pending)));
    until(&mut rt, "the retry sentence", |rt| {
        top_of(rt, approval::sheet::NOT_ANSWERED).is_some()
    });
    assert_eq!(wire.borrow().len(), 1);
    assert!(rt.state.data.approvals.cards.contains_key(&id));
    number(&mut rt, "1");
    assert!(opened(&rt).armed.is_some());
}

#[test]
fn equal_approval_snapshot_finishes_the_open_recheck_in_its_arrival_frame() {
    use crate::screen_tests::pane_cells;
    use crate::source::connection::testing::LinkControl;
    use alfonso_core::wire::Link;

    let (mut rt, id, wire, reads) = uncertain();
    let (live, link) = LinkControl::start();
    rt.update(move |s, _| *s.live = Some(live));
    link.attempt()
        .send(Link::Connected {
            modules: 1,
            ready: 1,
        })
        .unwrap();
    link.wait_for_wake();
    settle(&mut rt, 4);
    assert!(opened(&rt).approval_recheck.is_some());
    assert!(top_of(&rt, approval::sheet::SENDING).is_some());

    let held = rt.state.data.approvals.cards[&id].clone();
    let panes = rt.state.shown_panes(crate::state::FIRST);
    assert!(!panes.is_empty(), "the test needs panes under the dialog");
    let counts = || {
        panes
            .iter()
            .map(|(id, _)| pane_cells::builds_of(*id))
            .collect::<Vec<_>>()
    };
    let before = counts();
    let log = crate::poll_log::capture(|| {
        rt.state.live.as_ref().unwrap().queue_for_test(move |data| {
            data.apply_approval(Update::All(vec![held]));
        });
        rt.frame(0.);
    });
    assert!(
        opened(&rt).approval_recheck.is_none(),
        "equal snapshot left the dialog checking after its arrival frame"
    );
    assert!(top_of(&rt, approval::sheet::NOT_ANSWERED).is_some());
    assert_eq!(log.window.terms["changed = Live::take"], 0);
    assert_eq!(
        counts(),
        before,
        "equal snapshot rebuilt a pane under the dialog"
    );
    assert_eq!(wire.borrow().len(), 1);
    assert_ne!(reads.get(), 0);
}

#[test]
fn uncertain_answer_then_answered_read_removes_the_card() {
    let (mut rt, id, wire, reads) = uncertain();
    let mut answered = rt.state.data.approvals.cards[&id].clone();
    answered.state = "answered".into();
    checked(&mut rt, reads.get(), Ok(Some(answered)));
    until(&mut rt, "a settled approval", |rt| {
        !rt.state.data.approvals.cards.contains_key(&id)
    });
    assert!(top_of(&rt, rules::NO_LONGER_WAITING).is_some());
    assert_eq!(wire.borrow().len(), 1);
}

#[test]
fn uncertain_answer_then_failed_read_restores_choices_without_error_text() {
    let (mut rt, id, wire, reads) = uncertain();
    checked(&mut rt, reads.get(), Err("private read reason".into()));
    until(&mut rt, "the retry sentence", |rt| {
        top_of(rt, approval::sheet::NOT_ANSWERED).is_some()
    });
    assert!(top_of(&rt, "private read reason").is_none());
    assert!(rt.state.data.approvals.cards.contains_key(&id));
    assert_eq!(wire.borrow().len(), 1);
}

#[test]
fn a_watch_notice_for_the_card_wins_over_the_uncertain_answer_read() {
    let (mut rt, id, wire, reads) = uncertain();
    let stale = rt.state.data.approvals.cards[&id].clone();
    let mut watched = stale.clone();
    watched.round += 1;
    watched.prompt = "A newer approval prompt".into();
    rt.update(move |s, _| s.data.apply_approval(Update::Changed(Box::new(watched))));
    until(&mut rt, "the watch prompt", |rt| {
        top_of(rt, "A newer approval prompt").is_some()
    });
    checked(&mut rt, reads.get(), Ok(Some(stale)));
    settle(&mut rt, 1);
    assert!(top_of(&rt, "A newer approval prompt").is_some());
    assert_eq!(wire.borrow().len(), 1);
}

#[test]
fn a_new_round_seen_before_an_uncertain_reply_does_not_wait_for_the_old_round() {
    let (mut rt, id, wire) = window(ApprovalScene::Ordinary, true);
    rt.update(|s, _| {
        s.panes.ask_dialog.approval_read = Some(Box::new(|_, _| {
            panic!("the watch already supplied a newer round")
        }));
    });
    open_in_dialog(&mut rt, &id);
    number(&mut rt, "1");
    number(&mut rt, "1");
    let mut watched = rt.state.data.approvals.cards[&id].clone();
    watched.round += 1;
    watched.prompt = "Is the replacement request allowed?".into();
    rt.update(move |s, _| s.data.apply_approval(Update::Changed(Box::new(watched))));
    until(&mut rt, "the replacement approval", |rt| {
        top_of(rt, "Is the replacement request allowed?").is_some()
    });
    let request = wire.borrow()[0].clone();
    rt.update(move |s, _| {
        s.data.approval_replies.push(ApprovalReply {
            request,
            result: AnswerDelivery::Uncertain("missing old reply".into()),
        })
    });
    until(&mut rt, "active choices for the new round", |rt| {
        !opened(rt).exchange.sending
    });
    assert!(top_of(&rt, "missing old reply").is_none());
    number(&mut rt, "1");
    assert!(opened(&rt).armed.is_some());
    assert_eq!(wire.borrow().len(), 1);
}

fn head_mark_signature(
    elements: &[rune::ElementInfo],
    head_key: &str,
) -> Vec<(i32, i32, i32, i32, Option<String>)> {
    let head = elements
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(head_key))
        .expect("approval head drawn");
    let mark_box = elements
        .iter()
        .filter(|e| {
            !e.exiting
                && e.path
                    .rsplit_once('/')
                    .is_some_and(|(prefix, _)| prefix == head.path)
        })
        .min_by(|a, b| a.rect[0].total_cmp(&b.rect[0]))
        .expect("mark box at the start of the head");
    let mark_prefix = format!("{}/", mark_box.path);
    let mark_rect = mark_box.rect;
    let mut out: Vec<_> = elements
        .iter()
        .filter(|e| !e.exiting && (e.path == mark_box.path || e.path.starts_with(&mark_prefix)))
        .map(|e| {
            (
                ((e.rect[0] - mark_rect[0]) * 10.).round() as i32,
                ((e.rect[1] - mark_rect[1]) * 10.).round() as i32,
                (e.rect[2] * 10.).round() as i32,
                (e.rect[3] * 10.).round() as i32,
                e.text.clone(),
            )
        })
        .collect();
    out.sort();
    out
}

#[test]
fn flow_author_dialog_head_shows_fonso_name_and_creature_or_stays_as_today() {
    use alfonso_core::wire::consent;

    for size in [(1440., 900.), (980., 640.)] {
        let mut rt = window_of(size);
        // The sample's Fonsos have their ids for names; this one needs a name
        // of its own, or no text could show the one without the other.
        rt.update(|s, _| s.model.agents[0].name = "Juniper Hill".into());
        let fonso = rt.state.model.agents[0].clone();
        let fonso_id = fonso.id.clone();
        let fonso_name = fonso.name.clone();
        rt.update(move |s, _| {
            let perm_id = "perm-dialog-same-fonso".to_owned();
            let perm = consent::card(&serde_json::json!({
                "elicitationId": perm_id,
                "kind": "consent",
                "title": "Allow access?",
                "prompt": "Allow access to files?",
                "requesterName": "Browser and Computer Use",
                "subject": {"agentId": fonso.id, "label": fonso.name},
                "state": "pending",
                "createdAtMs": s.model.now - 60_000,
                "expiresAtMs": s.model.now + 600_000,
                "options": [{"id": "allow", "label": "Allow", "effect": "grant"}],
            }))
            .unwrap();
            s.data.approvals.cards.clear();
            s.data.approvals.cards.insert(perm.id.clone(), perm);
            s.model.asks = crate::source::model(&s.data, s.model.now).asks;
            assert!(crate::panes::ask_dialog::open(
                s,
                crate::dialog::one_holder::By::Itself(s.windows.first_id()),
                &perm_id,
            ));
        });
        settle(&mut rt, 4);

        let perm_elements = rt.elements();
        let perm_mark = head_mark_signature(&perm_elements, "approval-head");
        assert!(perm_mark.iter().any(|item| item.2 == 200 && item.3 == 200));
        let expected_fonso_asker = format!("{fonso_name} asks");
        assert!(perm_elements.iter().any(|e| !e.exiting
            && e.role == "heading"
            && e.text.as_deref() == Some(expected_fonso_asker.as_str())));

        // The flow card whose `flowInstall.author` names this Fonso draws the
        // same head as the permission card of that Fonso.
        rt.update(|s, _| {
            *s.windows.first_mut().dialog = None;
            crate::approvals_panel::scenes::flow_author_dialog(s);
        });
        settle(&mut rt, 4);
        let flow_elements = rt.elements();
        let head = flow_elements
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("approval-head"))
            .expect("approval head drawn");
        assert!(flow_elements.iter().any(|e| !e.exiting
            && e.path.starts_with(&head.path)
            && e.role == "heading"
            && e.text.as_deref() == Some(expected_fonso_asker.as_str())));
        assert_eq!(
            head_mark_signature(&flow_elements, "approval-head"),
            perm_mark,
            "{size:?}: the flow card's head draws the same creature avatar as the Fonso's permission card"
        );
        for element in &flow_elements {
            if element.exiting || !element.path.starts_with(&head.path) {
                continue;
            }
            for text in element.text.iter().chain(element.label.iter()) {
                assert!(!text.contains(&fonso_id));
                assert!(!text.contains("reserved:basal"));
            }
        }

        // Scope-only and unknown-id authors stay module cards: "Automations
        // asks" and the generic workflow glyph, never the id.
        for index in [1_usize, 2] {
            rt.update(|s, _| {
                let cards = crate::approvals_panel::scenes::author_cards(s);
                let card = cards[index].clone();
                let id = card.id.clone();
                *s.windows.first_mut().dialog = None;
                s.data.approvals.cards.clear();
                s.data.approvals.cards.insert(id.clone(), card);
                s.model.asks = crate::source::model(&s.data, s.model.now).asks;
                assert!(crate::panes::ask_dialog::open(
                    s,
                    crate::dialog::one_holder::By::Itself(s.windows.first_id()),
                    &id,
                ));
            });
            settle(&mut rt, 4);
            let elements = rt.elements();
            let head = elements
                .iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some("approval-head"))
                .expect("approval head drawn");
            assert!(elements.iter().any(|e| !e.exiting
                && e.path.starts_with(&head.path)
                && e.role == "heading"
                && e.text.as_deref() == Some("Automations asks")));
            assert_ne!(head_mark_signature(&elements, "approval-head"), perm_mark);
            for element in &elements {
                if element.exiting || !element.path.starts_with(&head.path) {
                    continue;
                }
                for text in element.text.iter().chain(element.label.iter()) {
                    assert!(!text.contains("agent_outside_the_fleet_999"));
                    assert!(!text.contains(&fonso_id));
                }
            }
        }
    }
}
