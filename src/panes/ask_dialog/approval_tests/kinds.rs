//! Rules every approval card shares, drawn in the window: the headline,
//! the mark on each choice that runs this computer's check, a card only the
//! phone can answer, and a card that asks the person to take a step.

use alfonso_core::wire::consent::Card;

use super::*;

const TITLE: &str = "host-flow was disabled";
const PROMPT: &str = "basal disabled host-flow at 2026-05-01 00:00 UTC: it reached its limit of 1 call per 60-second window in 1 window in a row.";
const STEPS: &str = "Open System Settings, Privacy & Security, Files and Folders";

fn until(rt: &mut Runtime<App>, description: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..20 {
        if ready(rt) {
            return;
        }
        rt.frame(0.);
    }
    assert!(ready(rt), "the window never showed {description}");
}

/// The sample consent card, changed by `edit`, open in the dialog.
fn opened_with(edit: impl FnOnce(&mut Card) + 'static) -> (Runtime<App>, Card) {
    let (mut rt, id, _) = window(ApprovalScene::Consent, false);
    let card = id.clone();
    rt.update(move |s, _| edit(s.data.approvals.cards.get_mut(&card).unwrap()));
    open_in_dialog(&mut rt, &id);
    let card = rt.state.data.approvals.cards[&id].clone();
    (rt, card)
}

fn index_of(card: &Card, effect: &str) -> usize {
    card.options
        .iter()
        .position(|option| option.effect == effect)
        .unwrap_or_else(|| panic!("the sample card has a {effect} choice"))
}

#[test]
fn a_prompt_longer_than_two_headline_lines_gives_the_headline_to_the_title() {
    let (mut rt, _) = opened_with(|card| {
        card.title = TITLE.into();
        card.prompt = PROMPT.into();
    });
    until(&mut rt, "the title as the headline", |rt| {
        top_of(rt, TITLE).is_some() && rect_of(rt, "approval-body").is_some()
    });
    assert!(
        top_of(&rt, PROMPT).is_some(),
        "the prompt stands under the headline in body text"
    );
    assert!(
        top_of(&rt, TITLE) < top_of(&rt, PROMPT),
        "the title is the headline"
    );
    // The window's own text layout measures the prompt at the headline's
    // size and the dialog's width: more than two lines, where one short
    // question takes one.
    assert!(headline_lines(PROMPT) > 2, "{}", headline_lines(PROMPT));
    assert_eq!(headline_lines("Allow access to Editor?"), 1);
}

#[test]
fn only_the_choices_that_run_this_computers_check_carry_its_mark() {
    let (mut rt, card) = opened_with(|card| card.require_presence = Some(true));
    let grant = index_of(&card, "grant");
    let decline = index_of(&card, "decline");
    until(&mut rt, "the mark on Allow", |rt| {
        rect_of(rt, &format!("ask-option-{grant}-check")).is_some()
    });
    assert!(
        rect_of(&rt, &format!("ask-option-{decline}-check")).is_none(),
        "a decline never carries the check"
    );
    assert!(
        top_of(&rt, &card.options[grant].label).is_some(),
        "the owner's words stay whole"
    );
    let spoken = format!(
        "{}, {}, {}",
        card.options[grant].label,
        alfonso_core::panes::computer_check::badge_spoken(
            alfonso_core::panes::computer_check::badge()
        ),
        grant + 1
    );
    assert!(
        crate::screen_tests::labelled(&rt, &spoken).is_some(),
        "the mark is read with its choice: {spoken}"
    );
}

#[test]
fn a_card_only_the_phone_can_answer_offers_decline_and_says_where_to_answer() {
    let (mut rt, card) = opened_with(|card| card.kind = "config_plan".into());
    let grant = index_of(&card, "grant");
    let decline = index_of(&card, "decline");
    until(&mut rt, "where to answer it", |rt| {
        top_of(rt, alfonso_core::panes::ask_dialog::approval::ON_YOUR_PHONE).is_some()
    });
    assert!(
        rect_of(&rt, &send::option_key(grant)).is_none(),
        "no Allow that would fail"
    );
    assert!(rect_of(&rt, &send::option_key(decline)).is_some());
}

#[test]
fn a_card_with_a_step_to_take_shows_it_and_opens_settings_only_on_a_mac() {
    let (mut rt, _) = opened_with(|card| {
        card.kind = "macos_permission".into();
        card.steps = Some(STEPS.into());
    });
    until(&mut rt, "the step to take", |rt| {
        top_of(rt, STEPS).is_some()
    });
    assert_eq!(
        rect_of(&rt, approval_view::OPEN_SETTINGS).is_some(),
        cfg!(target_os = "macos"),
        "System Settings opens only where it is"
    );
}

/// The flat buttons a step card and a head's proposal offer beside their
/// words.
mod commands;
