//! Draws a bot permission review in the approval dialog, from core's
//! checked projection of the served card. Its footer offers the answers
//! the grant driver prepared for this window, if any
//! (`source::approval_key::grant`), and says where answering stands; a
//! press on an answer goes to that driver, never straight to a send.

use std::borrow::Cow;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use alfonso_core::gate::Press;
use alfonso_core::grant_review::GrantReview;
use alfonso_core::model::left_phrase;
use alfonso_core::panes::approval_key::RowAction;
use alfonso_core::panes::approval_key::first_allow::{Step, TWICE};
use alfonso_core::panes::ask_dialog::{
    self as rules,
    approval::{
        ON_YOUR_PHONE,
        permission::{self as review, footer},
        sheet,
    },
};
use alfonso_core::panes::computer_check;
use alfonso_core::wire::consent::Card;
use rune::{Cursor, El, GrowthSpec, Key, KeyEvent, Mods, TextStyle, Tx, col, el, row};

use super::sections::{disclosure_pressed, divide, footer_shell};
use super::{
    BODY, BODY_LINE, CARD, DETAILS_TAB, Dialog, FOOT, HEAD, HEADER_HEIGHT, INSET, Opened, SMALL,
    SURFACE, WIDTH, close_button, deadline_label, fitted_surface, headline_style, panel, words,
};
use crate::dialog::Ground;
use crate::icons;
use crate::panes::ask_dialog::{replaced, sight};
use crate::shown::Shown;
use crate::source::approval_key::grant::{
    self, CheckAgain, Drawn, First, GrantPress, Setup, Status,
};
use crate::source::approval_key::owner;
use crate::source::reach::WritePlace;
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::Painted;
use crate::ui::scale::{CODE_SMALL, S4, S6, S8, S10, S12, S16, S24};
use crate::ui::{MEDIUM, SEMIBOLD, icon};

/// The pinned head: the dialog's own line, the title and the intro.
pub(in crate::panes::ask_dialog) const PERMISSION_HEAD: &str = "permission-head";
pub(in crate::panes::ask_dialog) const APPROVAL_LABEL: &str = "permission-approval";
pub(in crate::panes::ask_dialog) const TITLE: &str = "permission-title";
pub(in crate::panes::ask_dialog) const INTRO: &str = "permission-intro";
pub(in crate::panes::ask_dialog) const UNREVIEWABLE: &str = "permission-unreviewable";
pub(in crate::panes::ask_dialog) const CAPTION: &str = "permission-caption";
/// The permission rows and the computers, which the keyboard reaches as one
/// Tab stop.
pub(in crate::panes::ask_dialog) const LIST: &str = "permission-list";
pub(in crate::panes::ask_dialog) const COMPUTERS: &str = "permission-computers";
pub(in crate::panes::ask_dialog) const DELIVERY: &str = "permission-delivery";
pub(in crate::panes::ask_dialog) const DETAILS: &str = "permission-details";
pub(in crate::panes::ask_dialog) const ISSUED_BY: &str = "permission-issued-by";
pub(in crate::panes::ask_dialog) const GRANT_ID: &str = "permission-grant-id";
pub(in crate::panes::ask_dialog) const STATUS: &str = "permission-status";
/// Check again, offered while an answer this computer sent can't be
/// confirmed.
pub(in crate::panes::ask_dialog) const CHECK_AGAIN: &str = "permission-check-again";
const CHECK_AGAIN_WORDS: &str = "Check again";

/// A row's place among all rows of a card with several records.
pub(in crate::panes::ask_dialog) const PLACE: &str = "permission-place";

/// The key of permission row `index`, in payload order.
pub(in crate::panes::ask_dialog) fn row_key(index: usize) -> String {
    format!("permission-row-{index}")
}

/// The key of the Details entry for permission row `index`.
pub(in crate::panes::ask_dialog) fn detail_key(index: usize) -> String {
    format!("permission-detail-{index}")
}

/// The key of computer `index`, in payload order.
pub(in crate::panes::ask_dialog) fn computer_key(index: usize) -> String {
    format!("permission-computer-{index}")
}

/// Where the list's one Tab stop stands in the Tab order: after the
/// answers, just before Details.
const LIST_TAB: i32 = DETAILS_TAB - 1;
/// A row of Details never takes less than this, even without wrapping.
const DETAIL_LEAST: f32 = 90.;

/// The width of a fact's label, so every value starts in one column.
const FACT_LABEL: f32 = 108.;
const ICON: f32 = 14.;
const NOTE_ICON: f32 = 13.;
/// How close the answer deadline must be before the header shows it in the
/// danger colour, as an ordinary approval's header does.
const SOON_MS: i64 = 300_000;

const STRONG: TextStyle = TextStyle {
    weight: SEMIBOLD,
    ..BODY
};
const COMPUTER: TextStyle = TextStyle {
    weight: MEDIUM,
    ..SMALL
};
const FACT_STRONG: TextStyle = TextStyle {
    weight: SEMIBOLD,
    ..SMALL
};
const EXPERT_ID: TextStyle = TextStyle {
    weight: SEMIBOLD,
    ..CODE_SMALL
};

/// Whether the permission review open in `opened` no longer stands for the
/// card listed under its id: the listed card's served bytes, round or
/// review differ from the card the dialog opened on, the card left the
/// list, or it is now read through another link. The dialog then closes,
/// so one opening only ever shows one served card and reopening reads the
/// replacement where it is listed now. Either side must be a permission
/// card while the row is listed. An automation can follow a changed listing,
/// but once removed its signed review ends just like a permission's.
pub(in crate::panes::ask_dialog) fn replaced(s: &App, opened: &Opened) -> bool {
    if !opened.is_approval() {
        return false;
    }
    let held = opened.approval_card.borrow();
    let listed = s.data.approvals.cards.get(&opened.id);
    if listed.is_none() {
        // A card can leave the pending list before Approvals replies. That
        // ends the review but doesn't tell us who answered. The caller keeps
        // it read-only while our own answer is still in flight.
        return held.as_ref().is_some_and(Card::answers_by_review) && !opened.read_only();
    }
    let permission =
        held.as_ref().is_some_and(Card::is_grant) || listed.is_some_and(Card::is_grant);
    permission && stale(s, opened)
}

/// Whether the card the dialog `opened` drew last is no longer the very one
/// listed under its id, where it was read. No answer rests on it then.
pub(in crate::panes::ask_dialog) fn stale(s: &App, opened: &Opened) -> bool {
    opened.approval_card.borrow().as_ref() != s.data.approvals.cards.get(&opened.id)
        || opened.write_at.as_ref() != Some(&s.data.ask_at(&opened.id))
}

/// The dialog for the permission card `card` it opened on. A card whose
/// review is missing shows only the refusal's title and sentence.
pub(super) fn draw(
    s: &InWindow,
    opened: &Opened,
    window: [f32; 2],
    card: &Card,
) -> crate::dialog::Drawing {
    let p = &s.palette;
    let now = opened.card_now(s);
    let checked = card.grant_review();
    let projected = review::project(checked.map(Arc::as_ref), &s.zone());
    // The card's answer deadline, which core checked against the record's
    // delivery deadline; neither the permission's lifetime nor delivery.
    let deadline = card
        .expires_at
        .map(|until| (left_phrase(until, now), until.saturating_sub(now) < SOON_MS));
    let expired = expired(card, now);
    let (title, intro) = match &projected {
        Ok(view) => (view.title, Some(view.intro)),
        Err(refusal) => (refusal.title, None),
    };
    let compact = window[1] < 700.;
    let fonso = card.agent.as_deref().and_then(|id| s.model.agent(id));
    let recording = super::spoken::Scope::begin(s, opened, title, review::APPROVAL);
    let head = head(s, title, intro, fonso, deadline.as_ref(), compact);
    let body = col()
        .key("permission-body")
        .w_full()
        .min_w(0.)
        .px(INSET)
        .pt(S4)
        .pb(INSET)
        .gap(if compact { S10 } else { INSET });
    let body = match &projected {
        Ok(view) => body
            .child(list(s, view, compact))
            .child(delivery(s, &view.delivery_note))
            .child(details(s, opened, checked, view)),
        Err(refusal) => body.child(
            words(s, refusal.body, BODY, p.ink_2)
                .key(UNREVIEWABLE)
                .px(S4),
        ),
    };
    let description = recording.finish(s, opened, deadline.as_ref(), card.no_answer.as_deref());
    let drawn = s
        .data
        .approval_keys
        .grant_drawn(s.windows.number(s.id()), opened.serial());
    // Approvals lists permissions of kinds this app doesn't answer yet.
    let on_phone = card.grant_on_phone_only();
    let state = [expired, compact, on_phone];
    let asked = projected.as_ref().ok().map(|view| Asked {
        allow: view.grant_label.as_ref(),
        decline: review::DECLINE,
        word: view.grant_word(),
        later: view.later_warning(),
        notice: None,
    });
    let foot = foot(s, opened, asked.as_ref(), state, window[1], drawn);
    #[cfg(test)]
    let foot = study::foot(s, opened, &projected, expired, compact).unwrap_or(foot);
    // The head grows with a title or intro that wraps; until it is laid
    // out, the scrolling body shrinks to fit instead.
    let head_height =
        rune::memo::layout_size(PERMISSION_HEAD).map_or(HEADER_HEIGHT, |[_, height]| height);
    let end = rune::memo::layout_size(SURFACE).map_or(rules::WASH_BEFORE_DRAWN, |[_, height]| {
        rules::approval_wash_end(HEADER_HEIGHT, height)
    });
    fitted_surface(
        s,
        opened,
        window,
        ([head, body, foot], description),
        super::SheetSize {
            width: WIDTH,
            header_height: head_height,
            margin: if compact { S16 } else { S24 },
            edge: 1.,
        },
        title,
        // No Alfonso asks for a permission, so its wash is the palette's
        // own pale blue rather than an Alfonso's colour.
        Ground::Wash {
            top: p.info_wash,
            bottom: p.paper,
            end,
        },
    )
}

/// Whether the card's answer deadline has passed at `now`, the time on the
/// computer that filed it.
/// A permission card that can only be declined shows no deadline of its
/// own; its deadline is the one core checked against the card's filing.
fn expired(card: &Card, now: i64) -> bool {
    card.expires_at
        .or_else(|| card.grant_deadline_ms())
        .is_some_and(|until| now >= until)
}

/// The answers of a permission's footer as it was last drawn, for the page of
/// a withdrawn card to keep while it waits for one that replaces it. What a
/// card may be answered with is worked out from the card on its list
/// (`source::approval_key::grant`), and is gone once the card is.
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::panes::ask_dialog) struct KeptRows {
    rows: Vec<KeptRow>,
    status: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
struct KeptRow {
    label: String,
    grant: bool,
    /// Whether it shows the mark of this computer's check.
    marked: bool,
}

/// Whether an answer from the review open in `opened` is under way, or went
/// and isn't confirmed yet.
pub(in crate::panes::ask_dialog) fn answering(s: &App, which: WindowId, opened: &Opened) -> bool {
    let window = s.windows.number(which);
    let drawn = s.data.approval_keys.grant_drawn(window, opened.serial());
    matches!(
        drawn.and_then(|drawn| drawn.status),
        Some(
            Status::Waiting
                | Status::Verifying
                | Status::Sending
                | Status::Checking
                | Status::Unconfirmed
        )
    )
}

pub(in crate::panes::ask_dialog) fn verifying(s: &App, which: WindowId, opened: &Opened) -> bool {
    let drawn = s
        .data
        .approval_keys
        .grant_drawn(s.windows.number(which), opened.serial());
    matches!(
        drawn.and_then(|drawn| drawn.status),
        Some(Status::Waiting | Status::Verifying | Status::Sending)
    )
}

/// The footer of a card withdrawn a moment ago: what it last drew, with no
/// answer to press.
fn still(s: &InWindow, opened: &Opened, key: String, compact: bool, later: Option<&str>) -> El {
    opened.permission_rows.borrow_mut().clear();
    let kept = opened.change.rows.borrow();
    let rows: Vec<El> = kept
        .rows
        .iter()
        .map(|row| {
            let index = usize::from(!row.grant);
            row_off(s, index, (row.grant, row.marked), &row.label, compact)
        })
        .collect();
    let foot = if rows.is_empty() {
        divide(footer_shell(), &s.palette)
    } else {
        answers(s, key, rows, compact, None)
    };
    foot.children(kept.status.as_deref().map(|status| status_line(s, status)))
        .children(later.map(|later| note(s, LATER, "label", later, true)))
}

/// The line that says where answering stands. A line quoting a shell command
/// in backticks (a held vault's clear command) styles it as code and lets the
/// person select and copy it, as the Computers row's refusal does.
fn status_line(s: &InWindow, status: &str) -> El {
    let selectable = !s.windows.get(s.id()).gate.looks_only();
    crate::ui::refusal_text(status, selectable, |plain| {
        words(s, plain, SMALL, s.palette.ink_2)
            .key(STATUS)
            .w_full()
            .px(S4)
            .role("status")
            .label(plain.to_owned())
    })
}

/// What the footer says of the card it answers.
struct Asked<'a> {
    /// The answers' own words.
    allow: &'a str,
    decline: &'a str,
    /// The allowing answer as the setup's note names it.
    word: &'a str,
    /// The warning that stays at the footer's end.
    later: Option<&'static str>,
    /// Why the page can't show all the card asks for, while it can't.
    notice: Option<&'a str>,
}

/// The footer of the automation card `card`, which one press of its own
/// Install or Approve signs as a permission's is: the same answers, setup and
/// words of where answering stands, under the card's own labels.
pub(super) fn automation_foot(
    s: &InWindow,
    opened: &Opened,
    card: &Card,
    notice: Option<&str>,
    high: f32,
) -> El {
    let label = |effect: &str| {
        let mut options = card.options.iter();
        options
            .find(|option| option.effect == effect)
            .map(|option| option.label.as_str())
    };
    let allow = label("grant").unwrap_or("Approve");
    let asked = Asked {
        allow,
        decline: label("decline").unwrap_or(review::DECLINE),
        word: allow,
        later: None,
        notice,
    };
    let drawn = s
        .data
        .approval_keys
        .grant_drawn(s.windows.number(s.id()), opened.serial());
    let state = [expired(card, opened.card_now(s)), high < 700., false];
    foot(s, opened, Some(&asked), state, high, drawn)
}

/// The parts of a secret card's own footer that a signed record leaves as
/// they are: the durations above the answers, and its two answers.
struct Own<'a> {
    durations: Option<El>,
    allow: sheet::Choice<'a>,
    decline: Option<sheet::Choice<'a>>,
    /// What the card itself has to say, while the record has nothing.
    notice: Option<Cow<'a, str>>,
    /// What becomes of the card if nobody answers it.
    no_answer: Option<El>,
}

impl Own<'_> {
    fn allow(&self, s: &App, opened: &Opened, state: sheet::ChoiceState) -> El {
        let row = sheet::Choice {
            index: self.allow.index,
            option: self.allow.option,
            effect: sheet::Effect::Grant,
            state,
            label: self.allow.label.clone(),
            check: self.allow.check,
            wait: None,
            unread: false,
            lasting: None,
        };
        super::sections::answer_look(s, opened, row, 0, false)
    }

    /// The Allow while the end of the card wasn't in sight yet.
    fn unread(&self, s: &App, opened: &Opened) -> El {
        let row = sheet::Choice {
            index: self.allow.index,
            option: self.allow.option,
            effect: sheet::Effect::Grant,
            state: sheet::ChoiceState::Quiet,
            label: self.allow.label.clone(),
            check: self.allow.check,
            wait: None,
            unread: true,
            lasting: None,
        };
        opened.sight.waits_at(self.allow.index);
        super::sections::answer_look(s, opened, row, 0, false)
    }
}

/// The footer of a card that offers a choice of signed records, while one of
/// them is picked: the very footer the card has for its other durations, but
/// its Allow signs the record as a permission's does, and it says where that
/// answer stands. The Decline stays the card's own.
pub(super) fn record_foot(
    s: &InWindow,
    opened: &Opened,
    card: &Card,
    q: &alfonso_core::model::Ask,
    foot: sheet::Foot<'_>,
    high: f32,
) -> El {
    let Some((index, option)) = q.options.iter().enumerate().find(|(_, one)| one.grant) else {
        return super::sections::foot(s, opened, foot, None, false, None);
    };
    let sheet::Foot {
        durations,
        workers,
        notice,
        ordinary,
        no_answer,
        ..
    } = foot;
    let asked = Asked {
        allow: &option.label,
        decline: review::DECLINE,
        word: &option.label,
        later: None,
        notice: None,
    };
    let own = Own {
        durations: super::sections::durations(s, durations, workers),
        allow: sheet::Choice {
            index,
            option,
            effect: sheet::Effect::Grant,
            state: sheet::ChoiceState::Ready,
            label: Cow::Borrowed(option.label.as_str()),
            check: None,
            wait: None,
            unread: false,
            lasting: None,
        },
        decline: ordinary.into_iter().find(|row| !row.option.grant),
        notice: notice.map(|notice| Cow::Owned(notice.words().to_owned())),
        no_answer: no_answer
            .as_deref()
            .map(|line| super::sections::silence_line(s, line)),
    };
    let drawn = opened.picked_record(s).and_then(|record| {
        s.data.approval_keys.grant_record_drawn(
            s.windows.number(s.id()),
            opened.serial(),
            &record.grant_id,
        )
    });
    let expired = expired(card, opened.card_now(s));
    foot_with(
        s,
        opened,
        Some(&asked),
        [expired, false, false],
        high,
        drawn,
        Some(own),
    )
}

/// The footer: the answers the grant driver offers this window's review
/// now, or first-use setup in place of Allow, and the line that says where
/// answering stands, then any note about setup. With no answer and nothing
/// under way, that line says the request can't be answered here, that it has
/// expired, or that the person's phone answers it. A review for two or more computers ends it with the warning
/// that a listed computer may apply the approval later.
fn foot(
    s: &InWindow,
    opened: &Opened,
    asked: Option<&Asked<'_>>,
    state: [bool; 3],
    high: f32,
    drawn: Option<&Drawn>,
) -> El {
    foot_with(s, opened, asked, state, high, drawn, None)
}

/// [`foot`], with the parts a secret card keeps of its `own`.
fn foot_with(
    s: &InWindow,
    opened: &Opened,
    asked: Option<&Asked<'_>>,
    [expired, compact, on_phone]: [bool; 3],
    high: f32,
    drawn: Option<&Drawn>,
    mut own: Option<Own<'_>>,
) -> El {
    let p = &s.palette;
    let window = s.windows.number(s.id());
    let serial = opened.serial();
    let allow = drawn.and_then(|drawn| drawn.allow.zip(asked.map(|asked| asked.allow)));
    let allows = allow.is_some();
    let rows = format!("permission-answers-{window}-{serial}");
    if opened.awaiting_receipt(s) {
        opened.permission_rows.borrow_mut().clear();
        return divide(footer_shell(), p).child(status_line(s, Status::Sending.words()));
    }
    if opened.change.waits() {
        return still(
            s,
            opened,
            rows,
            compact,
            asked.and_then(|asked| asked.later),
        );
    }
    let mut kept = Vec::new();
    let filed = filed_on(s, opened);
    let filed = filed
        .as_deref()
        .map_or(footer::Filed::Here, footer::Filed::On);
    // Setup stands in Allow's place only: the driver offers both never.
    let setup = match (drawn, asked) {
        (Some(drawn), Some(asked)) if allow.is_none() => drawn.setup.as_ref().map(|setup| {
            let whole = match setup {
                Setup::Typed(typed) => challenge_fits(&typed.words, high, compact, &rows),
                _ => None,
            };
            let words = footer::setup(setup.footer(whole, drawn.setup_again), filed, asked.word);
            (words, setup.primary(), drawn.setup_binding)
        }),
        _ => None,
    };
    let first_allow = drawn.and_then(|drawn| drawn.first.as_ref());
    if let (Some(First::Running(step)), Some(asked)) = (first_allow, asked) {
        let (durations, no_answer) = own.map_or((None, None), |own| (own.durations, own.no_answer));
        return running(s, opened, *step, asked, rows, compact, durations).children(no_answer);
    }
    // An Allow stands quiet until the end of the card was in sight, and is
    // kept out of the painted rows, so that no key and no earlier press
    // finds it.
    let unread = opened.sight.waits();
    let mut painted = opened.permission_rows.borrow_mut();
    let mut choices = Vec::new();
    let first = setup
        .as_ref()
        .and_then(|(words, action, binding)| Some((words.first?, *action, *binding)));
    match (allow, first) {
        (Some((binding, label)), _) => {
            kept.push(KeptRow {
                label: label.to_owned(),
                grant: true,
                marked: true,
            });
            painted.left_out_setup(SETUP_FIRST);
            if unread {
                painted.left_out(0);
                choices.push(match &own {
                    Some(own) => own.unread(s, opened),
                    None => row_unread(s, opened, label, compact),
                });
            } else {
                let row = painted.bind(0, binding);
                let rect = row.rect.clone();
                let look = match &own {
                    Some(own) => own.allow(s, opened, sheet::ChoiceState::Ready),
                    None => choice_look(s, 0, true, label, compact),
                };
                choices.push(bound(
                    binding,
                    look.on_press(move |s: &mut App, tx: &mut Tx| {
                        answer(s, tx, 0, window, row.action)
                    })
                    .drawn_rect_into(&rect),
                ));
            }
        }
        (None, Some((first, action, binding))) => {
            let (_, label, marked) = first_look(first);
            kept.push(KeptRow {
                label: match (first_allow.zip(asked), first) {
                    (Some((First::Offered(_), asked)), _) => asked.allow.to_owned(),
                    (_, footer::First::Progress { .. }) => footer::SETTING_UP.to_owned(),
                    _ => label.to_owned(),
                },
                grant: true,
                marked,
            });
            painted.left_out(0);
            match (first, binding) {
                (footer::First::Progress { of }, _) => {
                    painted.left_out_setup(SETUP_FIRST);
                    choices.push(under_way(s, of, compact));
                }
                (_, Some(_)) if unread && matches!(first_allow, Some(First::Offered(_))) => {
                    painted.left_out_setup(SETUP_FIRST);
                    choices.extend(match (&own, asked) {
                        (Some(own), _) => Some(own.unread(s, opened)),
                        (None, Some(asked)) => Some(row_unread(s, opened, asked.allow, compact)),
                        (None, None) => None,
                    });
                }
                (first, Some(binding)) => {
                    // A press that also sets approvals up is this review's
                    // own Allow, and looks as it does once they are.
                    let look = match (first_allow, asked) {
                        (Some(First::Offered(_)), Some(_)) if own.is_some() => match &own {
                            Some(own) => own.allow(s, opened, sheet::ChoiceState::Ready),
                            None => col(),
                        },
                        (Some(First::Offered(_)), Some(asked)) => {
                            choice_look(s, 0, true, asked.allow, compact)
                        }
                        _ => first_row(s, first, compact),
                    };
                    choices.push(setup_control(
                        &mut painted,
                        SETUP_FIRST,
                        SetupMark { binding, action },
                        look,
                    ));
                }
                (_, None) => painted.left_out_setup(SETUP_FIRST),
            }
        }
        (None, None) => {
            painted.left_out(0);
            painted.left_out_setup(SETUP_FIRST);
        }
    }
    let cancel = setup
        .as_ref()
        .filter(|(words, ..)| words.cancel)
        .and_then(|(_, _, binding)| *binding);
    match cancel {
        Some(binding) => choices.push(setup_control(
            &mut painted,
            SETUP_CANCEL,
            SetupMark {
                binding,
                action: None,
            },
            cancel_row(s, compact),
        )),
        None => painted.left_out_setup(SETUP_CANCEL),
    }
    // A row that is still being prepared has the same place as its ready
    // face, but no binding or press. A final refusal keeps today's footer.
    let pending = !on_phone
        && drawn.map_or_else(
            || grant::can_prepare(s, s.id()),
            |drawn| {
                drawn.check_again.is_none()
                    && matches!(
                        drawn.status,
                        None | Some(Status::DeclineOnly | Status::Proving)
                    )
                    && (drawn.preparing || matches!(drawn.setup, Some(Setup::Checking)))
            },
        );
    let proving = drawn.is_some_and(|drawn| drawn.status == Some(Status::Proving));
    if choices.is_empty() && !expired && !on_phone {
        let waiting = if pending {
            Some(sheet::ChoiceState::Quiet)
        } else {
            own_allow_waits(drawn)
        };
        if let (Some(own), Some(state)) = (&own, waiting) {
            choices.push(own.allow(s, opened, state));
        } else if let Some(asked) = asked
            && (pending || proving)
        {
            choices.push(row_preparing(s, 0, asked.allow, compact));
        }
    }
    if let Some(own) = &mut own {
        painted.left_out(1);
        let decline = own.decline.take();
        choices.extend(decline.map(|row| super::sections::answer(s, opened, row, 0, false)));
    }
    match drawn
        .and_then(|drawn| drawn.decline)
        .filter(|_| own.is_none())
    {
        Some(binding) => {
            let row = painted.bind(1, binding);
            let rect = row.rect.clone();
            // Decline comes after Cancel in the Tab order.
            let label = asked.map_or(review::DECLINE, |asked| asked.decline);
            kept.push(KeptRow {
                label: label.to_owned(),
                grant: false,
                marked: false,
            });
            let no = super::send::draw_decline(s, opened, "decline");
            let check = no.is_none();
            let decline = choice(s, 1, false, label, compact, move |s, tx| {
                answer_as_drawn(s, tx, 1, window, row.action, no.as_ref())
            })
            .tab_index(if cancel.is_some() { 102 } else { 101 });
            let decline = if check {
                decline.description(super::send::DECLINE_CHECK_SPOKEN)
            } else {
                decline
            };
            choices.push(bound(binding, decline.drawn_rect_into(&rect)));
        }
        None => {
            painted.left_out(1);
            if own.is_none() && !expired && pending {
                choices.push(row_preparing(
                    s,
                    1,
                    asked.map_or(review::DECLINE, |asked| asked.decline),
                    compact,
                ));
            }
        }
    }
    drop(painted);
    let setup = setup.map(|(words, ..)| words);
    // The answer's own status stands alone: while it is shown, the driver
    // offers no setup. That only Decline is offered goes without saying
    // while setup explains why.
    let vault_hold = drawn.and_then(|drawn| drawn.vault_hold.as_deref());
    let waiting = drawn.and_then(|drawn| drawn.status).filter(|status| {
        !on_phone
            && matches!(
                status,
                Status::Waiting | Status::Verifying | Status::Sending | Status::Checking
            )
    });
    // Without an answer to press, nothing here can come to wait for a check.
    // Nor can it beside a typed confirmation, which needs all the room.
    let confirms = setup.as_ref().is_some_and(|setup| setup.cancel);
    let may_wait = asked.is_some() && !choices.is_empty() && !confirms && !on_phone && !expired;
    // The line's room is kept from the start, so that the answers stay under
    // the pointer while the check runs and the answer goes out.
    let check_slot = (waiting.is_some() || may_wait)
        .then(|| super::sections::check_slot(s, waiting.map(Status::words), STATUS));
    let status: Option<Cow<'_, str>> = match drawn.and_then(|drawn| drawn.status) {
        _ if on_phone && !expired => Some(ON_YOUR_PHONE.into()),
        Some(Status::NotSent) if vault_hold.is_some() => vault_hold.map(Cow::Borrowed),
        Some(Status::DeclineOnly) if setup.is_some() => None,
        None | Some(Status::DeclineOnly)
            if !expired && !allows && asked.is_some_and(|asked| asked.notice.is_some()) =>
        {
            asked.and_then(|asked| asked.notice).map(Cow::Borrowed)
        }
        Some(Status::Proving) if expired => Some(review::unavailable_status(expired).into()),
        Some(Status::NeedsUpdate) => Some(match filed {
            footer::Filed::Here => review::NEEDS_UPDATE.into(),
            footer::Filed::On(other) => review::needs_update_on(other).into(),
        }),
        // It has a place of its own, `check_slot`.
        Some(_) if waiting.is_some() => None,
        Some(status) => Some(status.words().into()),
        // A secret card says nothing more than its answers do.
        None if own.is_some() => own.as_mut().and_then(|own| own.notice.take()),
        None if choices.is_empty() && setup.is_none() => {
            Some(review::unavailable_status(expired).into())
        }
        None => None,
    };
    let again = drawn
        .and_then(|drawn| drawn.check_again)
        .map(|control| (control.token, check_again(s, compact, control)));
    let kept = KeptRows {
        rows: kept,
        status: status.as_deref().map(str::to_owned),
    };
    if *opened.change.rows.borrow() != kept {
        *opened.change.rows.borrow_mut() = kept;
    }
    let line = status.map(|status| status_line(s, &status));
    let challenge = setup.as_ref().and_then(|setup| setup.challenge.as_deref());
    // What a first Allow says takes the place of the setup's own note.
    // The vault makes its key without a question, so an Allow that has it made
    // asks once, as any other does, and needs no line of its own.
    let once = |words: &str| words == TWICE && s.data.approval_keys.here_view().vault;
    let first_note = match first_allow {
        Some(First::Offered(words) | First::Over(words)) => {
            Some(words.as_str()).filter(|words| !once(words))
        }
        _ => None,
    };
    let notes = first_note
        .map(|words| first_line(s, words, &rows))
        .into_iter()
        .chain(line)
        .chain(setup.as_ref().and_then(|setup| {
            let line = setup.note.as_ref().filter(|_| {
                first_note.is_none() && !matches!(first_allow, Some(First::Offered(_)))
            })?;
            Some(note(s, SETUP_NOTE, "status", &line.words, line.warning))
        }))
        .chain(
            asked
                .and_then(|asked| asked.later)
                .map(|later| note(s, LATER, "label", later, true)),
        );
    let (durations, no_answer) = own.map_or((None, None), |own| (own.durations, own.no_answer));
    let notes = no_answer.into_iter().chain(notes);
    let foot = match (choices.is_empty(), again) {
        // Keyed by the review alone: each row carries its own binding in
        // its key (`bound`), so a row whose binding stays keeps its press
        // while the other row comes or goes.
        (false, _) => answers(
            s,
            rows,
            challenge
                .map(|words| note(s, CHALLENGE, "status", words, false))
                .into_iter()
                .chain(choices)
                .collect(),
            compact,
            durations,
        )
        .children(notes),
        // Keyed by the number Check again was drawn under, for the same
        // reason.
        (true, Some((token, again))) => divide(footer_shell(), p)
            .children(durations)
            .child(
                col()
                    .key(format!("permission-recheck-{window}-{token}"))
                    .w_full()
                    .min_w(0.)
                    .child(again),
            )
            .children(notes),
        (true, None) => divide(footer_shell(), p)
            .children(durations)
            .children(notes),
    };
    foot.children(check_slot)
}

/// How a secret card's Allow stands while the record it picked has no row to
/// press; none where it has no Allow at all.
fn own_allow_waits(drawn: Option<&Drawn>) -> Option<sheet::ChoiceState> {
    let drawn = drawn?;
    if drawn.check_again.is_some() {
        return None;
    }
    match drawn.status? {
        Status::Proving | Status::Waiting | Status::Verifying => Some(sheet::ChoiceState::Quiet),
        Status::Sending => Some(sheet::ChoiceState::Sending),
        _ => None,
    }
}

/// The footer while a first Allow pressed here runs: its step below the
/// review's own answers, which keep their places and take no press.
fn running(
    s: &InWindow,
    opened: &Opened,
    step: Step,
    asked: &Asked<'_>,
    rows: String,
    compact: bool,
    durations: Option<El>,
) -> El {
    opened.permission_rows.borrow_mut().clear();
    let allow = step.button(asked.allow);
    let line = first_line(s, &step.line(), &rows);
    answers(
        s,
        rows,
        vec![
            row_off(
                s,
                0,
                (true, !matches!(step, Step::Key { .. })),
                allow,
                compact,
            ),
            row_off(s, 1, (false, false), asked.decline, compact),
        ],
        compact,
        durations,
    )
    .child(line)
    .children(
        asked
            .later
            .map(|later| note(s, LATER, "label", later, true)),
    )
}

/// The line of a first Allow, right below the answers.
pub(in crate::panes::ask_dialog) const FIRST_ALLOW: &str = "permission-first-allow";
/// The note under the answers about setup on this review.
pub(in crate::panes::ask_dialog) const SETUP_NOTE: &str = "permission-setup-note";
/// The typed confirmation of setup, right above its Confirm.
pub(in crate::panes::ask_dialog) const CHALLENGE: &str = "permission-challenge";
/// The warning at the end of the footer of a review for two or more
/// computers.
pub(in crate::panes::ask_dialog) const LATER: &str = "permission-later";
/// The setup control that stands first, as answer 1, in Allow's place:
/// Set up approvals, Set up again, Check again, Confirm, or Setting up…
/// while setup is under way.
pub(in crate::panes::ask_dialog) const SETUP_ACTION: &str = "permission-setup-action";
/// Cancel of a typed confirmation of setup.
pub(in crate::panes::ask_dialog) const CANCEL: &str = "permission-setup-cancel";
/// The mark of this computer's check on the answer that runs it.
pub(in crate::panes::ask_dialog) const CHECK_MARK: &str = "permission-check-mark";

/// The name of the paired computer the review open in `opened` was filed
/// on, as the Computers page shows it; None for a request filed here.
fn filed_on(s: &InWindow, opened: &Opened) -> Option<String> {
    match opened.permission_place(s) {
        Some(WritePlace::Paired { fingerprint, .. }) => {
            Some(s.data.approval_computer_name(fingerprint))
        }
        _ => None,
    }
}

/// The answer row `row`, drawn under `binding`, inside an element keyed by
/// that binding. Rune delivers a pointer's release only to the element
/// path it pressed, so a pointer held down on a row drawn under an earlier
/// binding finds nothing to release on, while a row whose binding stays the
/// same keeps its press when the other answer appears or goes, as Allow
/// does once the filing computer's registration is read.
fn bound(binding: u64, row: El) -> El {
    col()
        .key(format!("permission-binding-{binding}"))
        .w_full()
        .min_w(0.)
        .child(row)
}

/// The setup control `look`, drawn in `slot` under `mark`, inside an
/// element keyed by the revision it was painted under, as [`bound`] keys an
/// answer: a pointer held down on a control drawn earlier, even under the
/// same binding, releases on nothing. Its press goes to the registration
/// controls only while the footer still paints it under that revision.
fn setup_control(painted: &mut PaintedRows, slot: usize, mark: SetupMark, look: El) -> El {
    let control = painted.bind_setup(slot, mark);
    let rect = control.rect.clone();
    let revision = control.revision;
    col()
        .key(format!("permission-setup-{revision}"))
        .w_full()
        .min_w(0.)
        .child(
            look.drawn_rect_into(&rect)
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    // Only this very painting of the control acts.
                    let which = s.windows.id_of(tx.window_key());
                    if setup_paint(s, which, control.action.binding, control.action.action)
                        == Some(control.revision)
                    {
                        setup_press(s, tx, control.action);
                    }
                }),
        )
}

/// The words of an answer row.
const ANSWER: TextStyle = TextStyle {
    weight: SEMIBOLD,
    ..crate::ui::scale::BODY
};

/// The setup control drawn first, as answer 1: Set up approvals or Set up
/// again with this computer's check mark, Check again, or a typed
/// confirmation's Confirm.
fn first_row(s: &App, first: footer::First, compact: bool) -> El {
    let p = &s.palette;
    let digit = rules::option_number(0);
    let (sign, label, check) = first_look(first);
    let mark = computer_check::badge();
    let spoken = if check {
        format!("{label}, {}, {digit}", computer_check::badge_spoken(mark))
    } else {
        format!("{label}, {digit}")
    };
    action_row(s, SETUP_ACTION.to_owned(), compact)
        .label(spoken)
        .tab_index(100)
        .child(icon(sign, 16., p.ink_2))
        .child(
            col()
                .min_w(0.)
                .grow(1.)
                .shrink()
                .child(super::answer_words(s, label, ANSWER, p.ink)),
        )
        .children(check.then(|| super::sections::check_badge(mark, p).key(CHECK_MARK)))
        .child(crate::ui::key_cap(digit, p))
}

/// The mark, the words and whether this computer's check runs, of the setup
/// control drawn first.
fn first_look(first: footer::First) -> (&'static rune::Icon, &'static str, bool) {
    match first {
        footer::First::SetUp(label) => (&icons::SHIELD_CHECK, label, true),
        footer::First::CheckAgain => (&icons::REFRESH_CCW, footer::CHECK_AGAIN, false),
        footer::First::Confirm | footer::First::Progress { .. } => {
            (&icons::SHIELD_CHECK, footer::CONFIRM, false)
        }
    }
}

/// Cancel of a typed confirmation of setup: it withdraws the confirmation
/// and writes nothing, so it has no number key; Tab and Return reach it.
fn cancel_row(s: &App, compact: bool) -> El {
    let p = &s.palette;
    action_row(s, CANCEL.to_owned(), compact)
        .label_static(footer::CANCEL)
        .tab_index(101)
        .child(icon(&icons::X, 16., p.ink_2))
        .child(col().min_w(0.).grow(1.).shrink().child(super::answer_words(
            s,
            footer::CANCEL,
            ANSWER,
            p.ink,
        )))
}

/// The inert line in place of the answer `of` while setup is under way,
/// drawn as an answer is while it is sent: a still ring and the words
/// Setting up…, with no number key and no press. It is spoken as the
/// answer, then Setting up….
fn under_way(s: &App, of: &str, compact: bool) -> El {
    let p = &s.palette;
    action_row(s, SETUP_ACTION.to_owned(), compact)
        .label(format!("{of}, {}", footer::SETTING_UP))
        .focusable(false)
        .disabled(true)
        .cursor(crate::ui::hand_if(false))
        .child(icon(&super::sections::SENDING_RING, 16., p.ink_2))
        .child(col().min_w(0.).grow(1.).shrink().child(super::answer_words(
            s,
            footer::SETTING_UP,
            ANSWER,
            p.ink,
        )))
}

/// A line in the footer, laid out as the body's delivery note: an info mark
/// and words in secondary ink, or for a warning the warning triangle and
/// words both in the warning colour made for the dialog's ground. A screen
/// reader hears a warning as one.
fn note(s: &App, key: &'static str, role: &'static str, line: &str, warning: bool) -> El {
    let p = &s.palette;
    let (glyph, mark, ink) = if warning {
        (&icons::TRIANGLE_ALERT, p.page_warning, p.page_warning)
    } else {
        (&icons::INFO, p.ink_3, p.ink_2)
    };
    row()
        .key(key)
        .w_full()
        .min_w(0.)
        .px(S4)
        .gap(S6)
        .items_start()
        .role(role)
        .label(if warning {
            rules::approval::warning_label(line)
        } else {
            line.to_owned()
        })
        .child(
            row()
                .min_h(SMALL.line_px())
                .center_y()
                .child(icon(glyph, NOTE_ICON, mark)),
        )
        .child(words(s, line, SMALL, ink))
}

/// The line of a first Allow, below the answers keyed `rows`. It is as
/// tall as the one before the press, however short the step's own words are,
/// so the answers below stay where they were pressed.
fn first_line(s: &App, words: &str, rows: &str) -> El {
    let line = note(s, FIRST_ALLOW, "status", words, false);
    let Some([room, _]) = rune::memo::layout_size(rows) else {
        return line;
    };
    let text = room - 2. * S4 - NOTE_ICON - S6;
    if text <= 0. {
        return line;
    }
    line.min_h(rune::text::measure(TWICE, &[], SMALL, Some(text)).1)
}

/// How far apart the answer rows stand.
fn rows_gap(compact: bool) -> f32 {
    if compact { S6 } else { S8 }
}

/// How much of the review must stay in sight to scroll beside a typed
/// confirmation in the footer: two lines of its words.
const LEAST_BODY: f32 = 2. * BODY_LINE;

/// Whether the typed confirmation `words` can be shown whole right above
/// its answers, in the answer rows keyed `rows`, in a window `high` tall:
/// the footer stays pinned with it, as [`super::fitted_surface`] pins one
/// no taller than half the dialog's inside, and the review keeps
/// [`LEAST_BODY`] in sight to scroll. It is worked out from the last
/// layout: the footer as drawn, less whatever stood first, the note and any
/// confirmation it showed, plus the confirmation's words wrapped to the
/// rows' width and a row for Confirm as tall as Cancel's. None until the
/// footer and Cancel have been laid out.
fn challenge_fits(words: &str, high: f32, compact: bool, rows: &str) -> Option<bool> {
    let [_, foot] = rune::memo::layout_size(FOOT)?;
    let [room, _] = rune::memo::layout_size(rows)?;
    let [_, row] = rune::memo::layout_size(CANCEL)?;
    let gap = rows_gap(compact);
    let text = room - 2. * S4 - NOTE_ICON - S6;
    // The words break anywhere a word is wider than the room, which a
    // measure at that width would not count as another line.
    if text <= 0. || rune::text::measure(words, &[], SMALL, Some(0.)).0 > text {
        return Some(false);
    }
    let block = rune::text::measure(words, &[], SMALL, Some(text))
        .1
        .max(SMALL.line_px());
    let drawn = |key: &str, gap: f32| rune::memo::layout_size(key).map_or(0., |[_, h]| h + gap);
    let without = foot - drawn(CHALLENGE, gap) - drawn(SETUP_ACTION, gap) - drawn(SETUP_NOTE, S8);
    let needed = without + block + gap + row + gap;
    let margin = if compact { S16 } else { S24 };
    let inside = (high - 2. * margin - 2.).max(0.);
    let head = rune::memo::layout_size(PERMISSION_HEAD).map_or(HEADER_HEIGHT, |[_, h]| h);
    Some(needed <= inside / 2. && inside - head - needed >= LEAST_BODY)
}

/// The two answer rows as this opening's footer last drew them: Keep or
/// Allow, then Decline, each with the binding it was drawn under and where
/// a frame painted it ([`Painted`]). Only the row's own press keeps an
/// entry alive, so an entry lasts while its row stays drawn under the same
/// binding. A row left out of a drawing loses its entry, so a row drawn
/// again starts unpainted, even under the same binding.
#[derive(Default)]
pub(in crate::panes::ask_dialog) struct PaintedRows {
    rows: [Weak<Painted<u64>>; 2],
    /// The setup control drawn first, then Cancel, each with the setup
    /// binding and action it was drawn under.
    setup: [Weak<Painted<SetupMark>>; 2],
    revision: u64,
}

/// The words [`Painted::bind`] compares for each of [`PaintedRows`]' rows.
const ROW_NAMES: [&str; 2] = ["grant", "decline"];

/// Which of [`PaintedRows`]' setup controls: the one drawn first, or
/// Cancel.
const SETUP_FIRST: usize = 0;
const SETUP_CANCEL: usize = 1;
const SETUP_NAMES: [&str; 2] = ["setup", "cancel"];

/// What a setup control was drawn under: the driver's setup binding, and
/// the action it shows (none for Cancel).
#[derive(Clone, Copy, PartialEq, Eq)]
struct SetupMark {
    binding: u64,
    action: Option<RowAction>,
}

impl PaintedRows {
    /// A read-only footer cannot answer a key or a press on an earlier frame.
    /// Keep the revision counter so later controls get fresh bindings.
    fn clear(&mut self) {
        self.left_out(0);
        self.left_out(1);
        self.left_out_setup(SETUP_FIRST);
        self.left_out_setup(SETUP_CANCEL);
    }

    /// Row `index` drawn under `binding`: the entry it had while drawn
    /// under the same binding, or a fresh one.
    fn bind(&mut self, index: usize, binding: u64) -> Rc<Painted<u64>> {
        Painted::bind(
            &mut self.rows[index],
            &mut self.revision,
            binding,
            ROW_NAMES[index],
        )
    }

    /// Row `index` is not drawn.
    fn left_out(&mut self, index: usize) {
        self.rows[index] = Weak::new();
    }

    /// Setup control `slot` drawn under `mark`, kept as [`Self::bind`]
    /// keeps a row.
    fn bind_setup(&mut self, slot: usize, mark: SetupMark) -> Rc<Painted<SetupMark>> {
        Painted::bind(
            &mut self.setup[slot],
            &mut self.revision,
            mark,
            SETUP_NAMES[slot],
        )
    }

    /// Setup control `slot` is not drawn.
    fn left_out_setup(&mut self, slot: usize) {
        self.setup[slot] = Weak::new();
    }

    /// The binding row `index` was painted under, if a frame painted it as
    /// the footer draws it now.
    fn painted(&self, index: usize) -> Option<u64> {
        self.rows
            .get(index)?
            .upgrade()
            .filter(|row| row.painted())
            .map(|row| row.action)
    }

    /// The setup control drawn first, as a frame painted it as the footer
    /// draws it now.
    fn painted_first(&self) -> Option<SetupMark> {
        self.setup[SETUP_FIRST]
            .upgrade()
            .filter(|control| control.painted())
            .map(|control| control.action)
    }

    /// The revision of the setup control showing `mark`, if a frame painted
    /// it as the footer draws it now.
    fn setup_revision(&self, mark: SetupMark) -> Option<u64> {
        self.setup
            .iter()
            .filter_map(Weak::upgrade)
            .find(|control| control.action == mark && control.painted())
            .map(|control| control.revision)
    }
}

/// The revision under which the permission review on top of `which` painted
/// the setup control showing `action` (none for Cancel) under the setup
/// binding `binding`, while it shows that control as it draws it now. A
/// Confirm is drawn only while its typed confirmation fits whole above it.
pub(crate) fn setup_paint(
    s: &App,
    which: WindowId,
    binding: u64,
    action: Option<RowAction>,
) -> Option<u64> {
    let window = s.windows.find(which)?;
    let Some(Dialog::Ask(opened)) = Shown::peek(&window.dialog) else {
        return None;
    };
    opened
        .permission_rows
        .borrow()
        .setup_revision(SetupMark { binding, action })
}

/// A press on the answer `index` drawn in the window numbered `window`
/// under `binding`.
fn answer(s: &mut App, tx: &mut Tx, index: usize, window: u64, binding: u64) {
    answer_as_drawn(s, tx, index, window, binding, None);
}

fn answer_as_drawn(
    s: &mut App,
    tx: &mut Tx,
    index: usize,
    window: u64,
    binding: u64,
    no: Option<&super::send::DrawnDecline>,
) {
    replaced::pressed(s, tx.window_key());
    let press = s.press_kind(&choice_key(index), tx);
    let grant = GrantPress { window, binding };
    if let Some(no) = no.filter(|_| press == Press::Assistive && tx.assistive_press()) {
        if let Some(decline) = no.answer(s, s.windows.id_of(tx.window_key())) {
            crate::source::screen_reader::perform_grant_decline_once(s, tx, grant, decline);
        }
    } else {
        crate::source::screen_reader::perform_grant(s, tx, press, grant);
    }
}

/// Number key `index`, counted from 0, on a permission review: the answer
/// with that number, as a frame of this window painted it. Rune handles a
/// key after the poll that starts its frame and draws the view again for
/// it without painting, so a row that poll brought, or brought under a new
/// binding, was never on screen when the key was pressed, and the key
/// answers nothing. A pointer's press on some other control and a held
/// key's repeats choose nothing.
pub(in crate::panes::ask_dialog) fn key(s: &mut App, index: usize, press: Press, tx: &mut Tx) {
    #[cfg(test)]
    if study::open(s, tx) {
        return study::key(s, index, press, tx);
    }
    if tx.press_point().is_some() || press == Press::Refused {
        return;
    }
    let which = s.windows.id_of(tx.window_key());
    replaced::pressed(s, which);
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return;
    };
    let window = s.windows.number(which);
    let (first, binding) = {
        let painted = opened.permission_rows.borrow();
        (
            (index == 0).then(|| painted.painted_first()).flatten(),
            painted.painted(index),
        )
    };
    if let Some(mark) = first {
        return setup_press(s, tx, mark);
    }
    if let Some(binding) = binding {
        crate::source::screen_reader::perform_grant(s, tx, press, GrantPress { window, binding });
    }
}

/// A press on the setup control drawn under `mark` in the review on top of
/// the window `tx` runs in, as its footer painted it now. It goes to the
/// same registration controls as the Computers row's, which check it again.
fn setup_press(s: &mut App, tx: &mut Tx, mark: SetupMark) {
    let which = s.windows.id_of(tx.window_key());
    replaced::pressed(s, which);
    if let Some(control) = owner::capture_grant(s, which, mark.binding, mark.action) {
        control.press(s, tx);
    }
}

/// The caption and the answer rows.
fn answers(s: &App, key: String, choices: Vec<El>, compact: bool, durations: Option<El>) -> El {
    let footer = if compact {
        footer_shell().pt(S10).pb(S10)
    } else {
        footer_shell()
    };
    // With durations above them the answers are part of a secret card, whose
    // captions look alike.
    let caption = match &durations {
        Some(_) => super::caption(s, sheet::YOUR_ANSWER),
        None => caption(s, sheet::YOUR_ANSWER),
    };
    divide(footer, &s.palette)
        .children(durations)
        .child(caption)
        .child(
            col()
                .key(key)
                .w_full()
                .min_w(0.)
                .gap(if compact { S6 } else { S8 })
                .children(choices),
        )
}

/// The key of answer `index`, counted from 0.
pub(in crate::panes::ask_dialog) fn choice_key(index: usize) -> String {
    format!("permission-answer-{}", index + 1)
}

/// One answer, drawn as an ordinary approval's answer row is, with its
/// number key at the end: Keep or Allow (`grant`) as answer 0, with the
/// mark of this computer's check its press runs, and Decline as answer 1.
/// `pressed` takes its press.
fn choice(
    s: &App,
    index: usize,
    grant: bool,
    label: &str,
    compact: bool,
    pressed: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    choice_look(s, index, grant, label, compact).on_press(pressed)
}

/// How [`choice`] draws the answer, without its press.
fn choice_look(s: &App, index: usize, grant: bool, label: &str, compact: bool) -> El {
    let digit = rules::option_number(index);
    let mark = computer_check::badge();
    let spoken = if grant {
        format!("{label}, {}, {digit}", computer_check::badge_spoken(mark))
    } else {
        format!("{label}, {digit}")
    };
    answer_row(s, index, (grant, grant), label, compact)
        .label(spoken)
        .child(crate::ui::key_cap(digit, &s.palette))
}

/// The same answer while it takes no press, as faint as a switched-off
/// answer of any other approval. `kind` says whether it is the grant and
/// whether it still shows the mark of this computer's check.
fn row_off(s: &App, index: usize, kind: (bool, bool), label: &str, compact: bool) -> El {
    answer_row(s, index, kind, label, compact)
        .label(format!("{label}, unavailable"))
        .focusable(false)
        .disabled(true)
        .cursor(crate::ui::hand_if(false))
        .opacity(0.4)
}

/// The Allow of a review whose end wasn't in sight yet.
fn row_unread(s: &App, opened: &Opened, label: &str, compact: bool) -> El {
    opened.sight.waits_at(0);
    sight::quiet(row_preparing(s, 0, label, compact), label)
}

/// Keep the width of the ready answer's number even when the key cannot act.
fn row_preparing(s: &App, index: usize, label: &str, compact: bool) -> El {
    let grant = index == 0;
    row_off(s, index, (grant, grant), label, compact).child(
        crate::ui::key_cap(rules::option_number(index), &s.palette)
            .opacity(0.)
            .a11y_hidden(),
    )
}

fn answer_row(
    s: &App,
    index: usize,
    (grant, marked): (bool, bool),
    label: &str,
    compact: bool,
) -> El {
    let p = &s.palette;
    let (sign, sign_ink, ink) = if grant {
        (&icons::SHIELD_CHECK, p.ink_2, p.ink)
    } else {
        (&icons::CIRCLE_X, p.danger, p.danger)
    };
    let mark = computer_check::badge();
    action_row(s, choice_key(index), compact)
        .tab_index(100 + i32::try_from(index).unwrap_or(0))
        .child(icon(sign, 16., sign_ink))
        .child(
            col()
                .min_w(0.)
                .grow(1.)
                .shrink()
                .child(super::answer_words(s, label, ANSWER, ink)),
        )
        .children(marked.then(|| super::sections::check_badge(mark, p).key(CHECK_MARK)))
}

/// Check again, drawn as an answer row is but with no number key: it only
/// reads where the card stands, so a press goes to the grant driver's read
/// and never through the gate's authorization or the computer check.
fn check_again(s: &App, compact: bool, control: CheckAgain) -> El {
    let p = &s.palette;
    action_row(s, CHECK_AGAIN.to_owned(), compact)
        .label_static(CHECK_AGAIN_WORDS)
        .tab_index(100)
        .child(icon(&icons::REFRESH_CCW, 16., p.ink_2))
        .child(col().min_w(0.).grow(1.).shrink().child(super::answer_words(
            s,
            CHECK_AGAIN_WORDS,
            ANSWER,
            p.ink,
        )))
        .on_press(move |s: &mut App, tx: &mut Tx| {
            replaced::pressed(s, tx.window_key());
            let press = s.press_kind(CHECK_AGAIN, tx);
            let which = s.windows.id_of(tx.window_key());
            grant::check_again(s, which, press, control);
        })
}

/// The frame of a footer action, as an ordinary approval's answer row is
/// drawn: a pressable, focusable row under `key`. Rune gives Return to a
/// focused button only when the button asks for it, so the row asks: Tab
/// to an answer and Return answers it as its number key does.
fn action_row(s: &App, key: String, compact: bool) -> El {
    let p = &s.palette;
    row()
        .key(key)
        .role("button")
        .focusable(true)
        .press_on_return()
        .w_full()
        .min_w(0.)
        .min_h(if compact { 36. } else { 40. })
        .center_y()
        .gap(S10)
        .px(INSET)
        .py(S8)
        .radius(super::RADIUS)
        .fill(p.sheet)
        .border(1., p.rule)
        .border_layout()
        .hover_border(p.rule_2)
        .cursor(Cursor::Pointer)
}

/// The dialog's own line, with the avatar of the Fonso the permission is for
/// and the close button, over the title and the intro, all of which stay in
/// place while the body scrolls.
fn head(
    s: &App,
    title: &str,
    intro: Option<&str>,
    fonso: Option<&alfonso_core::model::Agent>,
    deadline: Option<&(String, bool)>,
    compact: bool,
) -> El {
    let p = &s.palette;
    col()
        .key(PERMISSION_HEAD)
        .w_full()
        .min_w(0.)
        .child(
            row()
                .key(HEAD)
                .h(if compact {
                    HEADER_HEIGHT - S4
                } else {
                    HEADER_HEIGHT
                })
                .w_full()
                .min_w(0.)
                .px(INSET)
                .gap(S8)
                .center_y()
                .child(fonso.map_or_else(
                    || icon(&icons::SHIELD, ICON, p.ink),
                    |agent| crate::ui::avatar(s, agent, 20.).a11y_hidden(),
                ))
                .child(
                    words(s, review::APPROVAL, STRONG, p.ink)
                        .key(APPROVAL_LABEL)
                        .grow(1.)
                        .role("heading")
                        .label_static(review::APPROVAL),
                )
                .children(deadline.map(|deadline| deadline_label(p, deadline, p.ink_2)))
                .child(close_button(p)),
        )
        .child(
            col()
                .w_full()
                .min_w(0.)
                .px(INSET)
                .pb(if compact { S10 } else { S12 })
                .gap(S6)
                .child(
                    words(s, title, headline_style(), p.ink)
                        .key(TITLE)
                        .px(S4)
                        .role("heading")
                        .label(title.to_owned()),
                )
                .children(intro.map(|intro| words(s, intro, SMALL, p.ink_2).key(INTRO))),
        )
}

/// The captions sit on the dialog background, not the lighter panels.
fn caption(s: &App, value: &str) -> El {
    super::caption(s, value).color(s.palette.page_note)
}

/// The permission rows and the computers they apply on, one list that the
/// keyboard reaches with one Tab stop. Only the rows near sight are built,
/// so a long grant mounts no more than a short one.
fn list(s: &App, view: &review::Permission<'_>, compact: bool) -> El {
    let p = &s.palette;
    let rows = &view.rows;
    let names: Vec<Cow<'_, str>> = if view.lists_computers() {
        view.computers().collect()
    } else {
        Vec::new()
    };
    // A page is the height of the body that scrolls.
    let page = rune::memo::layout_size(CARD).map_or(0., |[_, height]| height);
    let padding = if compact { S8 } else { S10 };
    let caption_gap = if compact { S6 } else { S8 };
    let nav = Rc::new(Nav::new(rows, names.len(), page, padding));
    let built = (rows.clone(), nav.clone());
    // The panels around the rows and the computers only draw: a screen
    // reader finds every item directly in the list, which then counts all
    // of them, rows and computers together.
    col()
        .key(LIST)
        .role("list")
        .focus_group()
        .w_full()
        .min_w(0.)
        .gap(INSET)
        .child(
            col()
                .w_full()
                .min_w(0.)
                .gap(caption_gap)
                .child(caption(s, &view.caption).key(CAPTION))
                .child({
                    // Describe the same rows whether or not scrolling has mounted them.
                    for row in rows.iter() {
                        super::spoken::line(&row.heading);
                        if let Some(place) = &row.place {
                            super::spoken::line(place);
                        }
                        if let Some(note) = row.holder_note {
                            super::spoken::line(note);
                        }
                        for (fact, _) in row.facts() {
                            super::spoken::fact(fact.label, &fact.value);
                        }
                    }
                    panel(p).key("permission-rows").role("none").child(
                        col()
                            .w_full()
                            .min_w(0.)
                            .growth(GrowthSpec::default())
                            .virtual_rows(
                                rows.len(),
                                nav.shortest_row(),
                                |_: &App, index| row_key(index).into(),
                                move |s: &App, index| {
                                    let (rows, nav) = &built;
                                    permission_row(s, index, &rows[index], nav, padding)
                                },
                            )
                            // Only the rows in sight are built. Tab enters the
                            // list at its first item built, so that item is
                            // always one the person can see.
                            .virtual_overscan(0., 0.),
                    )
                }),
        )
        .children((!names.is_empty()).then(|| computers(s, &names, &nav, caption_gap)))
}

/// How the keys move within the list: its permission rows, then its
/// computers, in drawn order.
struct Nav {
    rows: usize,
    /// Each item's height as its words would take it unwrapped, which is
    /// all a key knows of a row that isn't built.
    heights: Vec<f32>,
    /// How far Page Down and Page Up reach.
    page: f32,
}

impl Nav {
    fn new(rows: &[review::Row], computers: usize, page: f32, padding: f32) -> Self {
        let line = S6 + SMALL.line_px();
        let heights = rows
            .iter()
            .map(|row| {
                let facts = row.facts().count() + usize::from(row.holder_note.is_some());
                2. * padding + BODY_LINE + facts as f32 * line
            })
            .chain(std::iter::repeat_n(SMALL.line_px() + 2. * S6, computers))
            .collect();
        Self {
            rows: rows.len(),
            heights,
            page,
        }
    }

    /// The virtual list uses this height for rows it hasn't measured.
    /// If it assumes compact rows in a tall window, the last page grows
    /// as it appears and pushes Details below the wheel's destination.
    fn shortest_row(&self) -> f32 {
        self.heights[..self.rows]
            .iter()
            .copied()
            .reduce(f32::min)
            .unwrap_or(BODY_LINE)
    }

    fn len(&self) -> usize {
        self.heights.len()
    }

    /// The key of item `index`.
    fn key(&self, index: usize) -> String {
        match index.checked_sub(self.rows) {
            Some(computer) => computer_key(computer),
            None => row_key(index),
        }
    }

    /// Where `key` moves from item `at`: Up and Down one item, Home and End
    /// to the ends, and Page Down to the farthest item that starts within a
    /// page below where item `at` starts, at least the next one; Page Up
    /// likewise above. None for any other key.
    fn target(&self, at: usize, key: &Key) -> Option<usize> {
        let last = self.len().checked_sub(1)?;
        let at = at.min(last);
        let page = |ahead: bool| {
            let mut far = at;
            // How far the start of item `far` is from the start of `at`.
            let mut reach = 0.;
            loop {
                let (next, passed) = if ahead {
                    (far + 1, far)
                } else if let Some(next) = far.checked_sub(1) {
                    (next, next)
                } else {
                    break;
                };
                if next > last || reach + self.heights[passed] > self.page {
                    break;
                }
                reach += self.heights[passed];
                far = next;
            }
            if far != at {
                far
            } else if ahead {
                (at + 1).min(last)
            } else {
                at.saturating_sub(1)
            }
        };
        Some(match key {
            Key::Up => at.saturating_sub(1),
            Key::Down => (at + 1).min(last),
            Key::Home => 0,
            Key::End => last,
            Key::PageUp => page(false),
            Key::PageDown => page(true),
            _ => return None,
        })
    }
}

/// A key on item `at` of the list: a key that moves within it brings the
/// item it moves to into sight, which builds a row that wasn't, and gives
/// that item the keyboard once it shows.
fn step(nav: &Nav, at: usize, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    let Some(to) = nav.target(at, &ev.key) else {
        return false;
    };
    let key = nav.key(to);
    tx.scroll_into_view_in(CARD, key.clone());
    crate::ui::focus_when_shown(tx, key);
    true
}

/// Item `at` of the list as the keyboard reaches it: one Tab stop for the
/// whole list, just before Details, and the list's keys. A pointer press
/// leaves the keyboard where it was, so its words can still be selected.
/// It tells a screen reader its place among all the list's items, rows and
/// computers alike, built or not.
fn list_item(item: El, nav: &Rc<Nav>, at: usize) -> El {
    let nav = nav.clone();
    item.role("listitem")
        .position_in_set(at + 1, nav.len())
        .focusable(true)
        .keyboard_focus_only()
        .tab_index(LIST_TAB)
        .on_key(move |_: &mut App, ev: &KeyEvent, tx: &mut Tx| step(&nav, at, ev, tx))
}

/// One permission: its holder and subject, a note under a computer holder,
/// then each fact as a label and its value. Its spoken label reads the same
/// words in the same order.
fn permission_row(
    s: &App,
    index: usize,
    permission: &review::Row,
    nav: &Rc<Nav>,
    padding: f32,
) -> El {
    let p = &s.palette;
    let spoken = std::iter::once(permission.heading.clone())
        .chain(permission.place.clone())
        .chain(permission.holder_note.map(str::to_owned))
        .chain(
            permission
                .facts()
                .map(|(fact, _)| format!("{}: {}", fact.label, fact.value)),
        )
        .collect::<Vec<_>>()
        .join(", ");
    let glyph = match permission.subject_icon() {
        review::SubjectIcon::Github => &icons::GITHUB,
        review::SubjectIcon::Plug => &icons::PLUG,
        review::SubjectIcon::Blocks => &icons::BLOCKS,
        review::SubjectIcon::Shield => &icons::SHIELD,
        review::SubjectIcon::KeyRound => &icons::KEY_ROUND,
    };
    // The list keys the row it builds as `row_key(index)`.
    let line = col()
        .w_full()
        .min_w(0.)
        .px(INSET)
        .py(padding)
        .gap(S6)
        .label(spoken)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .gap(S8)
                .items_start()
                // The icon only decorates: the subject's checked name says
                // what it is.
                .child(
                    row()
                        .min_h(BODY_LINE)
                        .center_y()
                        .child(icon(glyph, ICON, p.ink)),
                )
                .child(match &permission.place {
                    None => words(s, &permission.heading, STRONG, p.ink),
                    // The heading wraps short of the row's place, which
                    // stays whole at the row's end.
                    Some(_) => words(s, &permission.heading, STRONG, p.ink).grow(1.),
                })
                .children(permission.place.as_deref().map(|place| {
                    row().min_h(BODY_LINE).center_y().child(
                        rune::text(place.to_owned())
                            .font(SMALL)
                            .color(p.ink_3)
                            .key(PLACE),
                    )
                })),
        )
        .children(
            permission
                .holder_note
                .map(|note| words(s, note, SMALL, p.ink_2)),
        )
        .children(
            permission
                .facts()
                .map(|(fact, strong)| fact_line(s, fact, strong)),
        );
    let line = list_item(line, nav, index);
    if index == 0 { line } else { divide(line, p) }
}

/// A fact's label and its whole value, which wraps rather than being cut.
fn fact_line(s: &App, fact: &review::Fact, strong: bool) -> El {
    let p = &s.palette;
    row()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .items_start()
        .child(
            words(s, fact.label, SMALL, p.ink_3)
                .w(FACT_LABEL)
                .min_w(FACT_LABEL),
        )
        .child(
            words(
                s,
                &fact.value,
                if strong { FACT_STRONG } else { SMALL },
                p.ink,
            )
            .grow(1.),
        )
}

/// Every computer the permission applies on, in payload order, with no
/// mark for this computer: the projection names each as checked. Each is an
/// item of the list after its permission rows, and says its name and any
/// short ID drawn with it.
fn computers(s: &App, names: &[Cow<'_, str>], nav: &Rc<Nav>, caption_gap: f32) -> El {
    let p = &s.palette;
    col()
        .w_full()
        .min_w(0.)
        .gap(caption_gap)
        .child(caption(s, &review::computers_caption(names.len())))
        .child(
            panel(p)
                .key(COMPUTERS)
                .role("none")
                .px(INSET)
                .py(S6)
                .children(names.iter().enumerate().map(|(index, name)| {
                    let at = nav.rows + index;
                    let line = row()
                        .key(computer_key(index))
                        .w_full()
                        .min_w(0.)
                        .py(S6)
                        .gap(S8)
                        .items_start()
                        .label(name.clone().into_owned())
                        .child(row().min_h(SMALL.line_px()).center_y().child(icon(
                            &icons::MONITOR,
                            ICON,
                            p.ink_2,
                        )))
                        .child(words(s, name, COMPUTER, p.ink));
                    let line = list_item(line, nav, at);
                    if index == 0 { line } else { divide(line, p) }
                })),
        )
}

/// When each computer must receive the approval, from the record: not the
/// card's answer deadline in the header.
fn delivery(s: &App, note: &str) -> El {
    let p = &s.palette;
    row()
        .key(DELIVERY)
        .w_full()
        .min_w(0.)
        .px(S4)
        .gap(S6)
        .items_start()
        .child(row().min_h(SMALL.line_px()).center_y().child(icon(
            &icons::INFO,
            NOTE_ICON,
            p.ink_3,
        )))
        .child(words(s, note, SMALL, p.ink_2))
}

/// The folded Details: who issued the grant, the exact ID of each of its
/// records, what they replace, and each row's exact keys, IDs and digests from `checked`, the
/// review the dialog holds. They are built only while Details is open, and
/// each row's only near sight.
fn details(
    s: &InWindow,
    opened: &Opened,
    checked: Option<&Arc<GrantReview>>,
    view: &review::Permission<'_>,
) -> El {
    let window = s.id();
    let p = &s.palette;
    let open = opened.approval_folds.details.unwrap_or(false);
    // The last element in the review's body: the last row of open Details,
    // else the folded Details itself.
    let end = match view.rows.len().checked_sub(1) {
        Some(last) if open && checked.is_some() => detail_key(last),
        _ => DETAILS.to_owned(),
    };
    let fold = panel(p).child(
        disclosure_pressed(
            s,
            DETAILS,
            sheet::DETAILS,
            open,
            true,
            DETAILS_TAB,
            move |s: &mut App, tx: &mut Tx| {
                replaced::pressed(s, window);
                if let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(window).dialog {
                    opened.approval_folds.details = Some(!open);
                }
                // Return or Space keeps the keyboard on Details while the
                // entries built or dropped below it move the rows the body
                // is measured from, so Details is revealed once they
                // settle. A pointer's press scrolls nothing.
                if tx.press_point().is_none() {
                    tx.scroll_into_view_in(CARD, DETAILS.to_owned());
                }
            },
        )
        // End on Details reveals the body's last element. Scrolling to the
        // body's end would stop where the rows not yet built were reckoned
        // to end, short of the last row once it is built and measured; the
        // reveal follows that row while it settles.
        .chain_on_key(move |_: &mut App, ev: &KeyEvent, tx: &mut Tx| {
            if ev.key != Key::End || ev.mods != Mods::default() {
                return false;
            }
            tx.scroll_into_view_in(CARD, end.clone());
            true
        }),
    );
    if !open {
        return fold;
    }
    let details = view.details();
    let issued = col()
        .w_full()
        .min_w(0.)
        .gap(S4)
        .child(
            words(s, &details.issued_by, SMALL, p.ink_2)
                .key(ISSUED_BY)
                .description(details.issuer_description.to_owned()),
        )
        .children(details.grant_ids.iter().enumerate().map(|(index, id)| {
            let id = words(s, id, CODE_SMALL, p.ink_2);
            if index == 0 {
                id.key(GRANT_ID)
            } else {
                id.key(format!("{GRANT_ID}-{index}"))
            }
        }));
    let replaces = details.replaces.as_ref().map(|replaces| {
        col()
            .key("permission-replaces")
            .w_full()
            .min_w(0.)
            .gap(S4)
            .child(words(s, replaces.label, SMALL, p.ink_3))
            .children(
                replaces
                    .ids
                    .iter()
                    .map(|id| words(s, id, CODE_SMALL, p.ink_2)),
            )
    });
    let entries = checked.cloned().map(|checked| {
        for index in 0..details.row_count() {
            if let Some(entry) = review::detail_row(&checked, index) {
                super::spoken::line(entry.resource_label);
                super::spoken::line(entry.row_key);
                for item in entry.entries() {
                    super::spoken::line(item.id);
                    if let Some(note) = item.group_note {
                        super::spoken::line(&format!("{} · {}", note.label, note.effect));
                    }
                    super::spoken::line(item.digest);
                }
            }
        }
        col()
            .w_full()
            .min_w(0.)
            .gap(S12)
            .growth(GrowthSpec::default())
            .virtual_rows(
                details.row_count(),
                DETAIL_LEAST,
                |_: &App, index| detail_key(index).into(),
                move |s: &App, index| detail_row(s, &checked, index),
            )
    });
    fold.child(
        col()
            .w_full()
            .min_w(0.)
            .px(INSET)
            .pb(S12)
            .gap(S12)
            .child(issued)
            .children(replaces)
            .children(entries),
    )
}

/// Row `index` of Details: its exact resource label and row key, then each
/// group's and action's ID and digest. Built only while it is near sight, it
/// reads them from the review the dialog holds.
fn detail_row(s: &App, checked: &GrantReview, index: usize) -> El {
    let p = &s.palette;
    let Some(entry) = review::detail_row(checked, index) else {
        return el();
    };
    // The list keys the row it builds as `detail_key(index)`.
    divide(
        col()
            .w_full()
            .min_w(0.)
            .pt(S12)
            .gap(S6)
            .child(words(s, entry.resource_label, STRONG, p.ink))
            .child(words(s, entry.row_key, CODE_SMALL, p.ink_2))
            .children(entry.entries().map(|item| {
                // A group whose label doesn't name its effect says the
                // effect beside the label.
                col()
                    .w_full()
                    .min_w(0.)
                    .child(words(s, item.id, EXPERT_ID, p.ink))
                    .children(item.group_note.map(|note| {
                        words(
                            s,
                            &format!("{} · {}", note.label, note.effect),
                            SMALL,
                            p.ink_3,
                        )
                    }))
                    .child(words(s, item.digest, CODE_SMALL, p.ink_2))
            })),
        p,
    )
}

#[cfg(test)]
pub(in crate::panes::ask_dialog) use study::{
    Answer, Chosen, Study, begin_study, pressed as study_pressed,
};

/// A press a test keeps to make later.
#[cfg(test)]
pub(crate) type KeptPress = Box<dyn Fn(&mut App, &mut Tx)>;

/// Decline's press in the review open in window `which`, exactly as the
/// footer draws it now, for a test to make later, after the review has
/// drawn Decline again under a new binding. None while no Decline is
/// offered there.
#[cfg(test)]
pub(crate) fn decline_as_drawn(s: &App, which: crate::state::WindowId) -> Option<KeptPress> {
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return None;
    };
    let window = s.windows.number(which);
    let binding = s
        .data
        .approval_keys
        .grant_drawn(window, opened.serial())?
        .decline?;
    let no = super::send::draw_decline(s, opened, "decline");
    Some(Box::new(move |s: &mut App, tx: &mut Tx| {
        answer_as_drawn(s, tx, 1, window, binding, no.as_ref())
    }))
}

/// A window test's study of Keep or Allow and Decline, as if
/// this computer could confirm either. The footer shows Keep or Allow and
/// Decline with their number keys, drawn as the answers the grant driver
/// offers are, and a press on either only records which one it chose:
/// nothing is readied, passed to the input gate, signed or sent.
#[cfg(test)]
mod study {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use alfonso_core::gate::Press;
    use rune::Tx;

    use super::*;
    use crate::state::WindowId;

    /// What each recorded press chose, in order. The test holds the other
    /// end, so the record outlives the dialog.
    pub(in crate::panes::ask_dialog) type Chosen = Rc<RefCell<Vec<Answer>>>;

    /// One of the two answers.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(in crate::panes::ask_dialog) enum Answer {
        /// Keep or Allow, whichever the review's decision names.
        Grant,
        Decline,
    }

    impl Answer {
        /// In footer order, which their number keys follow.
        const ALL: [Answer; 2] = [Answer::Grant, Answer::Decline];
    }

    /// The study of one opening: it ends when the dialog closes, so a card
    /// listed later under the same id never inherits it.
    pub(in crate::panes::ask_dialog) struct Study {
        /// This study's own number, which no other study shares. Its answers
        /// are drawn under it, so a pointer held down on an answer of an
        /// earlier opening never lands on this one's.
        id: u64,
        chosen: Chosen,
    }

    thread_local! {
        /// The number the last study took. Each test runs on its own
        /// thread, so a test sees the same numbers on every run.
        static LAST: Cell<u64> = const { Cell::new(0) };
    }

    /// Puts the dialog `opened` in a new study, recording each choice into
    /// `chosen`.
    pub(in crate::panes::ask_dialog) fn begin_study(opened: &mut Opened, chosen: Chosen) {
        let id = LAST.with(|last| {
            last.set(last.get() + 1);
            last.get()
        });
        opened.permission_study = Some(Study { id, chosen });
    }

    /// The footer with Keep or Allow and Decline, in place of the read-only status,
    /// for a study of a review that can be read and whose answer deadline hasn't
    /// passed. Anything else keeps the status.
    pub(super) fn foot(
        s: &InWindow,
        opened: &Opened,
        projected: &Result<review::Permission<'_>, review::Unreviewable>,
        expired: bool,
        compact: bool,
    ) -> Option<El> {
        let study = opened.permission_study.as_ref()?;
        let view = projected.as_ref().ok().filter(|_| !expired)?;
        let window = s.id();
        Some(
            answers(
                s,
                // Keyed by the study, so a press that began on another opening's
                // answer ends when that answer goes.
                format!("permission-study-{}", study.id),
                Answer::ALL
                    .into_iter()
                    .enumerate()
                    .map(|(index, answer)| {
                        let (grant, label) = match answer {
                            Answer::Grant => (true, view.grant_label.as_ref()),
                            Answer::Decline => (false, review::DECLINE),
                        };
                        let id = study.id;
                        choice(s, index, grant, label, compact, move |s, tx| {
                            record(s, window, id, answer, tx)
                        })
                    })
                    .collect(),
                compact,
                None,
            )
            .children(
                view.later_warning()
                    .map(|later| note(s, LATER, "label", later, true)),
            ),
        )
    }

    /// Whether the dialog on top of the window `tx` runs in is in a study.
    pub(super) fn open(s: &App, tx: &Tx) -> bool {
        matches!(&*s.windows.get(tx.window_key()).dialog,
            Some(Dialog::Ask(opened)) if opened.permission_study.is_some())
    }

    /// A press on `answer` in window `which` that names no opening, as a
    /// number key's does: it goes to the study open on top there now.
    pub(in crate::panes::ask_dialog) fn pressed(s: &App, which: WindowId, answer: Answer, tx: &Tx) {
        let id = match s.windows.find(which).map(|window| &*window.dialog) {
            Some(Some(Dialog::Ask(opened))) => {
                opened.permission_study.as_ref().map(|study| study.id)
            }
            _ => None,
        };
        if let Some(id) = id {
            record(s, which, id, answer, tx);
        }
    }

    /// A press on `answer` of study `id`, drawn in window `owner`, recorded
    /// only on a review the person can see and act on now: the press is
    /// handled in that window, which is in front and on screen with no menu
    /// open over it; that study's review is the dialog on top rather than
    /// covered by another or closed and opened again; the card it opened on
    /// is still the card listed there; and the study shows the answer.
    fn record(s: &App, owner: WindowId, id: u64, answer: Answer, tx: &Tx) {
        if s.windows.id_of(tx.window_key()) != owner {
            return;
        }
        let Some(window) = s.windows.find(owner) else {
            return;
        };
        if !*window.window_active || !tx.window_visible() || window.menu.is_some() {
            return;
        }
        let Some(Dialog::Ask(opened)) = &*window.dialog else {
            return;
        };
        let Some(study) = opened
            .permission_study
            .as_ref()
            .filter(|study| study.id == id)
        else {
            return;
        };
        if replaced(s, opened) {
            return;
        }
        let held = opened.approval_card.borrow();
        let Some(card) = held.as_ref().filter(|card| card.is_grant()) else {
            return;
        };
        let shown = !expired(card, opened.card_now(s))
            && review::project(card.grant_review().map(Arc::as_ref), &s.zone()).is_ok();
        if shown {
            study.chosen.borrow_mut().push(answer);
        }
    }

    /// Number key `index`, counted from 0, on a permission review: the
    /// study's answer with that number, if it has one. A pointer's press on
    /// some other control and a held key's repeats choose nothing.
    pub(in crate::panes::ask_dialog) fn key(s: &App, index: usize, press: Press, tx: &Tx) {
        if tx.press_point().is_some() || press == Press::Refused {
            return;
        }
        if let Some(&answer) = Answer::ALL.get(index) {
            pressed(s, s.windows.id_of(tx.window_key()), answer, tx);
        }
    }
}
