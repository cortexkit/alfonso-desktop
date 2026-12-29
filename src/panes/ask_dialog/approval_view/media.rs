//! A generated media request from Spending Tracker, drawn as one compact
//! card in the approval dialog: what the Alfonso wants to make, the quoted
//! price, why it needs the person, every allowance and spending limit it
//! would cross, and what approving it once covers. Every amount comes from
//! the submitted request ([`media::show`]); only names are looked up, by
//! exact id, in what the app already holds.
//!
//! The answers are the card's own two choices, Deny and Approve once, as
//! plain buttons at the foot's end. They are pressed, numbered and readied
//! exactly as the shared answer rows are. Whenever the foot must say more
//! than those two choices can (a choice reworded or marked by a paired
//! computer's set-up or check, a field, a retry, a dangerous choice, or an
//! unfamiliar rule for silence), the shared foot draws it instead.

use alfonso_core::panes::ask_dialog::{
    self as rules,
    approval::{
        self, media,
        sheet::{self, ChoiceState, Effect},
    },
};
use alfonso_core::wire::consent::{Card, SpendScope};
use rune::{El, TextStyle, Tx, col, row, text};

use super::{
    BODY, FOOT, HEAD, INSET, Opened, SMALL, close_button, sections, send, spend, time_left,
    warning, words,
};
use crate::palette::Palette;
use crate::panes::ask_dialog::sight;
use crate::state::{App, InWindow};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{ACTION_MAX_WIDTH, HEADING, RADIUS_CARD, S2, S4, S6, S8, S10, S12, S16};
use crate::ui::{MEDIUM, SEMIBOLD, label};

/// The headline's type: smaller than another approval's serif headline.
const HEADLINE_SIZE: f32 = 18.;
const HEADLINE_LINE: f32 = 24.;
const HEADLINE: TextStyle = TextStyle::new(HEADLINE_SIZE, SEMIBOLD).lh(HEADLINE_LINE);
/// The quoted price stands out from the rest of its line.
const PRICE: TextStyle = TextStyle {
    weight: SEMIBOLD,
    ..BODY
};
/// The two boxed notes, the crossings and the terms, in small type.
const NOTE_LINE: f32 = 18.;
const NOTE: TextStyle = SMALL.lh(NOTE_LINE);
const NOTE_STRONG: TextStyle = TextStyle {
    weight: SEMIBOLD,
    ..NOTE
};
/// The width of the names before each fact.
const FACT_NAME: f32 = 108.;
/// How far the card's words, and its buttons, stand in from the dialog's edges.
const SIDE: f32 = INSET + S6;
/// The size of the words on the press-again note beside the buttons, as
/// the shared answer rows set theirs.
const TAG_SIZE: f32 = 12.;

/// The names before the card's facts.
pub(crate) const PROJECT: &str = "Project";
pub(crate) const MODEL: &str = "Model";
pub(crate) const COST: &str = "Cost";
pub(crate) const ESTIMATED: &str = "Estimated cost";
pub(crate) const REASON: &str = "Asked by";

/// The keys a window test finds the card's parts by.
pub(crate) const ALFONSO_KEY: &str = "approval-media-alfonso";
pub(crate) const CROSSINGS_KEY: &str = "approval-media-crossings";
pub(crate) const TERMS_KEY: &str = "approval-media-terms";
pub(crate) const BUTTONS_KEY: &str = "approval-media-buttons";

/// The card's terms, when it is a generated media request this app reads;
/// none for every other card, a spending limit's and an unreadable media
/// request's included.
pub(super) fn terms(s: &App, card: &Card) -> Option<media::Card> {
    let scope = card.spend_scope.as_ref()?;
    if !media::one_time_choices(card) {
        return None;
    }
    media::show(scope, |what, id| name(s, what, id))
}

/// The name of the Alfonso, project, workspace or sign-in with exact id
/// `id`, as the app already holds it; none when it holds no such one.
fn name(s: &App, what: &str, id: &str) -> Option<String> {
    match what {
        "alfonso" => s.model.agent(id).map(|agent| agent.name.clone()),
        "project" => spend::project_name(s, id),
        "workspace" => workspace_name(s, id),
        "sign_in" => spend::sign_in_name(s, id),
        _ => None,
    }
}

fn workspace_name(s: &App, id: &str) -> Option<String> {
    s.data
        .projects
        .registry
        .as_ref()?
        .workspaces
        .as_ref()?
        .iter()
        .find(|space| space.workspace_id.as_deref() == Some(id))
        .map(|space| space.name.trim().to_owned())
        .filter(|name| !name.is_empty())
}

/// Whether the request's Alfonso is one the app knows by name, rather than
/// the stand-in the card says for one it doesn't.
fn named(s: &App, scope: &SpendScope) -> bool {
    scope
        .agent_id
        .as_deref()
        .and_then(|id| name(s, "alfonso", id))
        .is_some_and(|name| !name.trim().is_empty())
}

/// Unlike the Budgets list, the centered sheet responds to the whole window.
pub(super) fn head_height(window_width: f32) -> f32 {
    const REGULAR_WINDOW: f32 = 1140.;
    const REGULAR_HEIGHT: f32 = 54.;
    if window_width < REGULAR_WINDOW {
        REGULAR_HEIGHT - S4
    } else {
        REGULAR_HEIGHT
    }
}

/// The head: "Generated media", with the paired computer whose list holds
/// the card where another approval's head names it, then the time left and
/// the close button.
pub(super) fn header(
    s: &App,
    card: &Card,
    computer: Option<&str>,
    deadline: Option<&(String, bool)>,
    height: f32,
) -> El {
    let p = &s.palette;
    let title = match approval::named_computer(card, computer) {
        Some(computer) => format!("{} on {computer}", media::TITLE),
        None => media::TITLE.to_owned(),
    };
    row()
        .key(HEAD)
        .h(height)
        .w_full()
        .min_w(0.)
        .px(SIDE)
        .gap(S8)
        .center_y()
        .border_sides([0., 0., 1., 0.], p.rule)
        .border_layout()
        .child(
            text(title.clone())
                .font(HEADING)
                .color(p.ink)
                .min_w(0.)
                .grow(1.)
                .shrink()
                .truncate()
                .role("heading")
                .label(title),
        )
        .children(deadline.map(|deadline| time_left(p, deadline)))
        .child(close_button(p))
}

/// The card's body. A warning or section the card carries besides its
/// terms still shows, before the terms; the generic prompt and the facts
/// the terms already say do not.
pub(super) fn body(
    s: &InWindow,
    opened: &Opened,
    card: &Card,
    terms: &media::Card,
    warnings: &[String],
    shown: Vec<sheet::Section<'_>>,
    details: Option<sheet::Details<'_>>,
) -> El {
    let p = &s.palette;
    let named = card
        .spend_scope
        .as_ref()
        .is_some_and(|scope| named(s, scope));
    let cost = row()
        .w_full()
        .min_w(0.)
        .flex_wrap()
        .gap(S4)
        .child(words(s, &terms.estimate, PRICE, p.ink))
        .children(
            terms
                .reserve
                .as_deref()
                .map(|hold| words(s, hold, BODY, p.ink_2)),
        );
    let facts = col()
        .key("approval-media-facts")
        .w_full()
        .min_w(0.)
        .gap(S8)
        .children(terms.project.as_deref().map(|project| {
            fact(
                s,
                "approval-media-project",
                PROJECT,
                words(s, project, BODY, p.ink),
            )
        }))
        .child(fact(
            s,
            "approval-media-model",
            MODEL,
            words(s, &terms.model, BODY, p.ink),
        ))
        .child(fact(
            s,
            "approval-media-cost",
            if terms.reserve.is_some() {
                ESTIMATED
            } else {
                COST
            },
            cost,
        ))
        .child(fact(
            s,
            "approval-media-reason",
            REASON,
            words(s, &terms.reason, BODY, p.ink),
        ));
    // Details keeps only what the terms don't already say: the card's own
    // facts repeat them.
    let details = details
        .filter(|details| {
            details.preview.is_some() || details.dry_run.is_some() || details.source.is_some()
        })
        .map(|details| sheet::Details {
            in_sight: Vec::new(),
            facts: Vec::new(),
            target: None,
            module: None,
            ..details
        });
    col()
        .key("approval-sections")
        .w_full()
        .min_w(0.)
        .px(SIDE)
        .py(S16)
        .gap(S12)
        .child(headline(s, terms, named).pb(S2))
        .child(facts)
        .children(
            terms
                .crossings
                .as_ref()
                .map(|crossed| crossings(s, crossed)),
        )
        .children(
            warnings
                .iter()
                .enumerate()
                .map(|(i, line)| warning(s, i, line)),
        )
        .children(
            shown
                .into_iter()
                .enumerate()
                .map(|(index, section)| sections::draw(s, opened, index, section)),
        )
        .child(note(p, TERMS_KEY).child(words(s, &terms.terms, NOTE, p.ink)))
        .children(details.map(|details| sections::details(s, details)))
}

/// The headline. The Alfonso's name, when the app knows it, is its own run
/// that says whose request it is, so the card names its Alfonso however its
/// words wrap.
fn headline(s: &App, terms: &media::Card, named: bool) -> El {
    let p = &s.palette;
    let line = row()
        .key("approval-prompt")
        .w_full()
        .min_w(0.)
        .flex_wrap()
        .gap(S4)
        .role("heading")
        .label(terms.headline.clone());
    let rest = terms
        .headline
        .strip_prefix(terms.agent.as_str())
        .map(str::trim_start)
        .filter(|rest| named && !rest.is_empty());
    match rest {
        Some(rest) => line
            .child(
                words(s, &terms.agent, HEADLINE, p.ink)
                    .key(ALFONSO_KEY)
                    .label(format!("For {}", terms.agent)),
            )
            .child(words(s, rest, HEADLINE, p.ink)),
        None => line.child(words(s, &terms.headline, HEADLINE, p.ink)),
    }
}

/// One fact: its name in a column of its own, then its value, which wraps.
fn fact(s: &App, key: &str, name: &str, value: El) -> El {
    row()
        .key(key)
        .w_full()
        .min_w(0.)
        .items_start()
        .gap(S8)
        .child(
            words(s, name, BODY, s.palette.ink_3)
                .w(FACT_NAME)
                .min_w(FACT_NAME),
        )
        .child(col().min_w(0.).grow(1.).shrink().child(value))
}

/// Every allowance and spending limit the request would cross, in one
/// warning, each on its own line, none cut short.
fn crossings(s: &App, crossed: &media::Crossings) -> El {
    let p = &s.palette;
    let spoken = std::iter::once(crossed.heading)
        .chain(crossed.lines.iter().map(String::as_str))
        .collect::<Vec<_>>()
        .join(" ");
    note(p, CROSSINGS_KEY)
        .fill(p.ask_wash)
        .role("label")
        .label(approval::warning_label(&spoken))
        .child(words(s, crossed.heading, NOTE_STRONG, p.ask_ink))
        .children(
            crossed
                .lines
                .iter()
                .map(|line| words(s, line, NOTE, p.ask_ink)),
        )
}

/// The terms sit on an inset surface, as on the other budget sheets.
fn note(p: &Palette, key: &str) -> El {
    col()
        .key(key)
        .w_full()
        .min_w(0.)
        .px(S12)
        .py(S10)
        .radius(RADIUS_CARD)
        .fill(p.sheet_2)
}

/// Deny and Approve once fit in the compact footer. Use the shared answer
/// rows instead if the card needs more controls, a different explanation
/// of either choice, or a note about what happens without an answer.
pub(super) fn foot(s: &App, card: &Card, foot: &sheet::Foot<'_>, plain: bool) -> Option<El> {
    let silence_declines = card.no_answer.is_none()
        && card.default.as_deref().is_none_or(|default| {
            card.options
                .iter()
                .any(|option| option.id == default && option.effect == "decline")
        });
    if !plain
        || !silence_declines
        || foot.field.is_some()
        || !foot.durations.is_empty()
        || foot.no_duration
        || foot.retry.is_some()
        || foot.danger.is_some()
        || foot.ordinary.len() != 2
    {
        return None;
    }
    // Keep setup, waiting and any reworded answers on the shared sheet.
    // Approve once can show how the person will confirm with the operating
    // system (for example, Windows Hello). Deny never asks for confirmation.
    let as_filed = |effect: fn(&Effect) -> bool| {
        foot.ordinary.iter().find(|choice| {
            effect(&choice.effect)
                && !choice.option.danger
                && choice.label == choice.option.label
                && choice.wait.is_none()
        })
    };
    let grant = as_filed(|effect| matches!(effect, Effect::Grant))?;
    let deny = as_filed(|effect| matches!(effect, Effect::Decline))?;
    if deny.check.is_some() {
        return None;
    }
    let p = &s.palette;
    let tags = [deny, grant].into_iter().filter_map(|choice| {
        let readied = matches!(choice.state, ChoiceState::Readied);
        rules::option_tag(choice.option, readied).map(|tag| {
            label(tag, TAG_SIZE, MEDIUM, p.ink)
                .key(format!("option-{}-tag", choice.index + 1))
                .min_w(0.)
                .shrink()
                .truncate()
        })
    });
    let notice = foot.notice.as_ref().map(|notice| {
        let reason = notice.words();
        let ink = if matches!(
            notice,
            sheet::Notice::Uncertain | sheet::Notice::Guidance(_)
        ) {
            p.ink_2
        } else {
            p.write_failure(reason)
        };
        // The line can quote a command to run on another computer.
        crate::ui::refusal_text(reason, true, |plain| words(s, plain, SMALL, ink))
            .key("approval-status")
            .role("status")
    });
    Some(
        col()
            .key(FOOT)
            .w_full()
            .min_w(0.)
            .px(SIDE)
            .py(S12)
            .gap(S8)
            .border_sides([1., 0., 0., 0.], p.rule)
            .border_layout()
            .children(notice)
            .child(
                row()
                    .key(BUTTONS_KEY)
                    .w_full()
                    .min_w(0.)
                    .gap(S8)
                    .center_y()
                    .child(row().min_w(0.).grow(1.).shrink().gap(S8).children(tags))
                    .child(button(s, deny, media::DENY, Weight::Plain))
                    .children(grant.check.map(|check| {
                        sections::check_badge(check, p)
                            .key(format!("ask-option-{}-check", grant.index))
                    }))
                    .child(button(s, grant, media::APPROVE, Weight::Primary)),
            ),
    )
}

/// Use the same key and position as the ordinary answer row so the
/// number shortcut and the two presses confirm the same choice. Both
/// answers take the Ask dialog's flat button at the form height.
fn button(s: &App, choice: &sheet::Choice<'_>, words: &str, weight: Weight) -> El {
    let index = choice.index;
    let sending = matches!(choice.state, ChoiceState::Sending);
    let quiet = matches!(choice.state, ChoiceState::Quiet);
    let readied = matches!(choice.state, ChoiceState::Readied);
    let mut spoken = format!("{words}, {}", rules::option_number(index));
    if let Some(check) = choice.check {
        spoken.push_str(", ");
        spoken.push_str(&alfonso_core::panes::computer_check::badge_spoken(check));
    }
    if sending {
        spoken = format!("{spoken}, {}", rules::SENDING_ANSWER);
    } else if quiet && !choice.unread {
        spoken.push_str(", unavailable");
    } else if let Some(tag) = rules::option_tag(choice.option, readied) {
        spoken = format!("{spoken}, {tag}");
    }
    let p = &s.palette;
    let button = if sending {
        // While the answer is out, the still ring stands before the sending
        // words in the shared busy face. The button takes no press and no
        // keyboard, and its busy fill doesn't change under the pointer.
        action::draw(
            p,
            rules::SENDING_ANSWER,
            Weight::Preparing,
            Size::Form,
            Some(&sections::SENDING_RING),
            ACTION_MAX_WIDTH,
        )
        .0
        .focusable(false)
        .disabled(true)
    } else {
        // A click moves the keyboard onto the answer, as it always has;
        // the shared button otherwise takes the keyboard only from Tab.
        // Return on it answers as its number key does.
        let button = action::button(p, words, weight, Size::Form, !quiet)
            .focus_on_press()
            .press_on_return();
        if quiet {
            button
        } else {
            button.on_press(move |s: &mut App, tx: &mut Tx| send::option_clicked(s, index, tx))
        }
    };
    let button = if choice.unread {
        sight::quiet(button, &spoken)
    } else {
        button.label(spoken)
    };
    button
        .key(send::option_key(index))
        .tab_index(100 + i32::try_from(index).unwrap_or(0))
}
