//! Draws an enrollment or access grant from the vault's decoded statement.

use alfonso_core::gate::Press;
use alfonso_core::model::left_phrase;
use alfonso_core::panes::ask_dialog::{self as rules, approval, approval::sheet};
use alfonso_core::vault_access_view as access;
use alfonso_core::wire::{consent::Card, vault_answer::Stopped};
use rune::text::Span;
use rune::{Color, Cursor, El, TextStyle, Tx, col, row};

use super::{
    BODY, DETAILS_TAB, INSET, RADIUS, SMALL, answer_words, caption, card, confirmation, header,
    number, send, surface, words,
};
use crate::icons;
use crate::panes::ask_dialog::{Dialog, Opened, SERIF, replaced, sight, vault_home::Read};
use crate::source::approval_key::owner::{Seat, Surface};
use crate::state::{App, InWindow, WindowId, now_ms};
use crate::ui::scale::{CLEAR, S4, S6, S10};
use crate::ui::{MEDIUM, SEMIBOLD, icon};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::panes::ask_dialog) enum Choice {
    Approve,
    Decline,
    Retry,
    Record,
    /// A paired computer's card, before this computer is set up there.
    SetUp,
}

impl Choice {
    fn label(self) -> &'static str {
        match self {
            Self::Approve => access::APPROVE,
            Self::Decline => access::DECLINE,
            Self::Retry => "Try again",
            Self::Record => "Send the answer again",
            Self::SetUp => alfonso_core::panes::approval_key::SET_UP_APPROVALS,
        }
    }
}

/// Where a paired computer's access card stands with this computer's
/// approvals for that computer, and with the round its Allow may already
/// have spent.
struct Paired {
    stage: alfonso_core::panes::approval_key::CardStage,
    face: alfonso_core::panes::approval_key::CardFace,
    /// The card's round in the vault card rules: being signed, sent, or
    /// settled. A round Allow has spent is never live again.
    round: Option<alfonso_core::vault_card_approval::RoundState>,
}

fn paired(s: &App, which: WindowId, record: &Card) -> Option<Paired> {
    use alfonso_core::panes::approval_key::{self as approval_key, CardStage};
    let computer = s.data.approvals.computer_of(&record.id)?;
    // Until that computer has said what it holds for this desktop, the card keeps
    // the choices it was filed with.
    let keys = &s.data.approval_keys;
    if !keys.known(computer) {
        return None;
    }
    let view = keys.view(computer);
    let name = s.data.approval_computer_name(computer);
    let here = crate::dialog::presence::local_name(s);
    let facts = view.facts(&name, &here, keys.system);
    let observer =
        crate::source::approval_key::owner::card_observer(s, which, computer, &record.id);
    let stage = match (observer, CardStage::of(&facts, false)) {
        // Another surface started the set-up whose typed confirmation
        // waits: this card says where to finish it, and offers nothing for
        // it.
        (Some(observer), _) => CardStage::Observer(observer),
        // The vault binding, not only Connected Devices, decides whether
        // this computer can sign the card's envelope.
        (None, CardStage::Ready | CardStage::Waiting)
            if keys.registration.vault_binding(computer).is_none() =>
        {
            CardStage::NotSetUp
        }
        (None, stage) => stage,
    };
    let round = keys
        .registration
        .vault_binding(computer)
        .and_then(|binding| {
            keys.vault_cards.round_state(
                computer,
                &binding.presence.facts.pairing.pairing_id,
                &record.id,
                record.round,
            )
        });
    Some(Paired {
        stage,
        face: approval_key::card(&facts, stage, false),
        round,
    })
}

/// Registration with Connected Devices alone isn't enough for these cards:
/// the same pairing must have finished registering with the vault too.
pub(super) fn target(s: &App, which: WindowId, record: &Card) -> Option<super::Target> {
    let computer = s.data.approvals.computer_of(&record.id)?;
    let shown = paired(s, which, record)?;
    Some(super::Target::new(
        s,
        computer.to_owned(),
        shown.stage,
        shown.face,
    ))
}

/// Whether a paired card's line must show whatever else the card says:
/// the words a typed Confirm confirms, which must show beside it, or where
/// to finish a set-up another surface started.
fn paired_summary(s: &App, which: WindowId, record: &Card) -> bool {
    use alfonso_core::panes::approval_key::CardStage;
    paired(s, which, record)
        .is_some_and(|paired| matches!(paired.stage, CardStage::Typed | CardStage::Observer(_)))
}

/// A paired computer's access card is allowed with this computer's own
/// signature, once it is set up there; before, set-up stands in Allow's
/// place, and while where things stand is being read again, neither shows.
/// None for this computer's own cards.
fn paired_choices(s: &App, which: WindowId, record: &Card) -> Option<Vec<Choice>> {
    use alfonso_core::panes::approval_key::CardStage;
    let paired = paired(s, which, record)?;
    let statement = access::access(record.vault.as_ref());
    // The signed envelope is dated on the filing computer, where the
    // request must still be open.
    let clock = s.data.approvals.clock_of(&record.id);
    let allow = statement
        .is_some_and(|statement| statement.expires_at_ms > clock.their_time(s.model.now))
        && record
            .options
            .iter()
            .any(|option| option.id == "allow" && option.effect == "grant");
    let decline = record
        .options
        .iter()
        .any(|option| option.id == "decline" && option.effect == "decline");
    let grant = match paired.stage {
        CardStage::Checking | CardStage::Observer(_) | CardStage::First(_) | CardStage::Phone => {
            None
        }
        CardStage::Ready | CardStage::Waiting => Some(Choice::Approve),
        CardStage::NotSetUp | CardStage::Typed | CardStage::SettingUp => Some(Choice::SetUp),
    };
    Some(
        [grant.filter(|_| allow), decline.then_some(Choice::Decline)]
            .into_iter()
            .flatten()
            .collect(),
    )
}

/// Whether a paired card's choice can be pressed now, and the words it
/// shows: set-up's own words and progress, and Approving… from the
/// signature until the round is settled. None for any other card.
fn paired_face(s: &App, which: WindowId, record: &Card, choice: Choice) -> Option<(String, bool)> {
    use alfonso_core::panes::approval_key::{self as approval_key, CardStage};
    let paired = paired(s, which, record)?;
    match choice {
        Choice::SetUp => {
            let live = matches!(paired.stage, CardStage::NotSetUp | CardStage::Typed);
            Some((paired.face.button.unwrap_or_default(), live))
        }
        Choice::Approve => match paired.round {
            None => Some((access::APPROVE.to_owned(), true)),
            Some(alfonso_core::vault_card_approval::RoundState::Reserved)
            | Some(alfonso_core::vault_card_approval::RoundState::Issued(None)) => {
                Some((approval_key::APPROVING.to_owned(), false))
            }
            // Spent: the vault settled it one way or another.
            Some(alfonso_core::vault_card_approval::RoundState::Issued(Some(_))) => {
                Some((access::APPROVE.to_owned(), false))
            }
        },
        _ => None,
    }
}

/// The line a paired access card shows for where it stands: the words a
/// typed Confirm confirms (always), how the last Allow went, a set-up
/// refusal, or, when nothing else is said, where set-up stands.
fn paired_line(s: &App, which: WindowId, record: &Card, quiet: bool) -> Option<(String, bool)> {
    use alfonso_core::panes::approval_key::{self as approval_key, Line};
    use alfonso_core::vault_card_approval::{RoundState, VaultOutcome};
    let paired = paired(s, which, record)?;
    if let Some(words) = s.data.approval_keys.vault_notes.get(&record.id) {
        return Some((words.clone(), true));
    }
    match paired.round {
        Some(RoundState::Issued(Some(VaultOutcome::Refused))) => {
            return Some((approval_key::VAULT_REFUSED.into(), true));
        }
        Some(RoundState::Issued(Some(VaultOutcome::Unknown))) => {
            return Some((approval_key::VAULT_UNCONFIRMED.into(), true));
        }
        _ => {}
    }
    match paired.face.notice {
        Some((words, Line::Summary | Line::Observer)) => Some((words, false)),
        Some((words, Line::Refusal)) => Some((words, true)),
        Some((words, Line::Guidance)) if !quiet => Some((words, false)),
        _ => None,
    }
}

fn choices(s: &App, which: WindowId, opened: &Opened, record: &Card, gone: bool) -> Vec<Choice> {
    if gone || record.state != "pending" || opened.exchange.over.is_some() {
        return Vec::new();
    }
    if let Some(choices) = paired_choices(s, which, record) {
        return choices;
    }
    let statement = access::access(record.vault.as_ref());
    let home = proven_home(opened, statement);
    let stop = opened.vault_stop(&s.panes.ask_dialog);
    match stop {
        Some(Stopped::Unconfirmed) => return vec![Choice::Retry],
        Some(Stopped::Unanswered(_)) => return vec![Choice::Record],
        _ => {}
    }
    let approve = home
        && confirmation::allows_vault(s, opened)
        && statement.is_some_and(|statement| statement.expires_at_ms > opened.card_now(s))
        && !matches!(stop, Some(Stopped::AccessRefused(_)))
        && record
            .options
            .iter()
            .any(|option| option.id == "allow" && option.effect == "grant");
    let decline = record
        .options
        .iter()
        .any(|option| option.id == "decline" && option.effect == "decline");
    [
        approve.then_some(Choice::Approve),
        decline.then_some(Choice::Decline),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn proven_home(
    opened: &Opened,
    statement: Option<&alfonso_core::wire::vault_cards::Access>,
) -> bool {
    statement.is_some_and(|statement| opened.vault_home.proves(statement.computer.as_deref()))
}

pub(in crate::panes::ask_dialog) fn pressed(
    s: &mut App,
    index: usize,
    press: Press,
    decline: Option<&alfonso_core::wire::consent::DeclineOnce>,
    tx: &mut Tx,
) {
    if press == Press::Refused || !send::can_act(s, tx.window_key()) {
        return;
    }
    let which = s.windows.id_of(tx.window_key());
    let Some(Dialog::Ask(opened)) = &*s.windows.get(tx.window_key()).dialog else {
        return;
    };
    let Some(record) = s.data.approvals.cards.get(&opened.id) else {
        return;
    };
    if record.kind != access::KIND
        || opened.approval_card.borrow().as_ref() != Some(record)
        || *opened.paired_target.borrow() != target(s, which, record)
    {
        return;
    }
    let Some(&choice) = choices(s, which, opened, record, false).get(index) else {
        return;
    };
    if !matches!(choice, Choice::Decline | Choice::SetUp) && !sight::whole(s, which, opened) {
        return;
    }
    let control = send::option_key(index);
    let when = now_ms().max(s.model.now);
    let when = opened.card_clock(s).their_time(when);
    // A paired computer's card: set-up, or this computer's own signature,
    // only while the card shows that choice as live. If setup starts on
    // this card, only this card in this window can confirm it by typing.
    if let Some(computer) = s.data.approvals.computer_of(&record.id).map(str::to_owned)
        && matches!(choice, Choice::SetUp | Choice::Approve)
    {
        if !paired_face(s, which, record, choice).is_some_and(|(_, live)| live) {
            return;
        }
        let id = record.id.clone();
        if choice == Choice::SetUp {
            let seat = Seat {
                window: which,
                surface: Surface::Card(id),
                control,
            };
            crate::source::approval_key::presses::set_up(s, seat, &computer, press);
        } else {
            crate::source::approval_key::vault::allow(
                s,
                tx.window_key(),
                &id,
                &computer,
                &control,
                press,
            );
        }
        return;
    }
    if matches!(choice, Choice::Retry | Choice::Record) {
        let Some(option) = opened.taken.options.iter().find(|o| o.grant).cloned() else {
            return;
        };
        send::give_approval(s, option, &control, press, tx);
        return;
    }
    if choice == Choice::Decline && record.expires_at.is_some_and(|at| at <= when) {
        let operation = approval::operation(&record.id, access::DECLINE);
        if s.allows_press(tx.window_key(), &control, &operation, press) {
            s.close_dialog(tx.window_key());
        }
        return;
    }
    let id = if choice == Choice::Approve {
        "allow"
    } else {
        "decline"
    };
    let Some(option) = opened
        .taken
        .options
        .iter()
        .find(|option| option.id.as_deref() == Some(id))
        .cloned()
    else {
        return;
    };
    if choice == Choice::Approve
        && access::access(record.vault.as_ref())
            .is_none_or(|statement| statement.expires_at_ms <= when)
    {
        return;
    }
    send::give_approval_as_drawn(
        s,
        option,
        &control,
        press,
        decline.filter(|_| choice == Choice::Decline),
        tx,
    );
}

pub(super) fn draw(
    s: &InWindow,
    opened: &Opened,
    window: [f32; 2],
    record: &Card,
    gone: bool,
) -> crate::dialog::Drawing {
    let p = &s.palette;
    let decoded = access::access(record.vault.as_ref());
    let view = access::view(
        decoded,
        s.model.now,
        opened.card_clock(s),
        s.zone(),
        |member| computer_name(s, member),
        &s.data.module_names,
    );
    let now = opened.card_now(s);
    let deadline = record
        .expires_at
        .filter(|at| *at > now)
        .map(|at| (left_phrase(at, now), at.saturating_sub(now) <= 60_000));
    let head = header(
        s,
        access::REQUESTER,
        deadline.as_ref(),
        None,
        &icons::KEY_ROUND,
    );
    let title_style = TextStyle::new(22., MEDIUM).lh(28.).family(SERIF);
    let (heading, title) = styled_text(s, opened, CodeSlot::Title, &view.title, title_style, p.ink);
    let recording = super::spoken::Scope::begin(s, opened, &title, access::REQUESTER);
    if confirmation::waiting(s, opened) {
        let description =
            recording.finish(s, opened, deadline.as_ref(), record.no_answer.as_deref());
        return surface(
            s,
            opened,
            window,
            (
                [
                    super::heading(
                        s,
                        access::REQUESTER,
                        deadline.as_ref(),
                        None,
                        &icons::KEY_ROUND,
                        false,
                    ),
                    col()
                        .min_w(0.)
                        .px(INSET)
                        .pb(INSET)
                        .child(heading.role("heading").label(title.clone())),
                    confirmation::waiting_foot(s),
                ],
                description,
            ),
            600.,
            &title,
            p.paper,
        );
    }
    let body = col()
        .key("approval-sections")
        .w_full()
        .min_w(0.)
        .px(INSET)
        .pb(INSET)
        .gap(15.)
        .child(
            with_expander(
                s,
                opened,
                CodeSlot::Title,
                &view.title,
                heading
                    .key("approval-prompt")
                    .role("heading")
                    .label(title.clone()),
            )
            .px(S4),
        )
        .children(view.names.iter().enumerate().map(|(index, line)| {
            styled(s, opened, CodeSlot::Name(index), line, SMALL, p.ink_2).px(S4)
        }))
        .child(match view.grants {
            None => words(s, access::UNREADABLE, SMALL, p.ink_2).px(S4),
            Some(grants) if grants.is_empty() => words(s, access::ZERO, SMALL, p.ink_2).px(S4),
            // The caption keeps clear of the card's edge under it.
            Some(grants) => col()
                .min_w(0.)
                .gap(CLEAR)
                .child(caption(s, access::GRANTS))
                .child(card(
                    col()
                        .min_w(0.)
                        .gap(S6)
                        .children(grants.iter().enumerate().map(|(index, line)| {
                            row()
                                .min_w(0.)
                                .items_start()
                                .gap(9.)
                                .child(words(s, "·", BODY, p.faint_words()))
                                .child(
                                    styled(s, opened, CodeSlot::Grant(index), line, BODY, p.ink)
                                        .grow(1.),
                                )
                        })),
                    p,
                )),
        })
        .children(
            view.computer
                .as_deref()
                .map(|line| fact(s, &icons::MONITOR, line)),
        )
        .children(view.expiry.as_deref().map(|line| {
            super::spoken::expiry(line);
            super::spoken::without(|| fact(s, &icons::CLOCK, line))
        }));
    recording.keep_expiry(
        s,
        opened,
        record.round,
        decoded
            .map(|access| access.expires_at_ms)
            .or(record.expires_at),
        deadline.as_ref(),
    );
    let description = recording.finish(s, opened, deadline.as_ref(), record.no_answer.as_deref());

    let choices = if opened.change.waits() {
        opened.change.choices.borrow().clone()
    } else {
        let choices = choices(s, s.id(), opened, record, gone);
        if *opened.change.choices.borrow() != choices {
            opened.change.choices.borrow_mut().clone_from(&choices);
        }
        choices
    };
    let mut foot = super::sections::divide(super::sections::footer_shell(), p)
        .children((!choices.is_empty()).then(|| caption(s, sheet::YOUR_ANSWER)))
        .children(
            choices
                .into_iter()
                .enumerate()
                .map(|(index, choice)| button(s, opened, record, choice, index)),
        );
    let status = |line: El| line.key("approval-status").px(S4).role("status");
    let vault_status = gone.then(|| send::vault_status::line(s, opened)).flatten();
    if let Some(over) = opened.exchange.over.as_deref().filter(|over| {
        vault_status.is_none() || decoded.is_some_and(|a| access::approval_done(&a.kind) == *over)
    }) {
        let done = decoded.is_some_and(|a| access::approval_done(&a.kind) == over);
        foot = foot.child(status(if done {
            fact(s, &icons::CIRCLE_CHECK, over).px(0.)
        } else {
            words(s, over, SMALL, p.ink_2)
        }));
    } else if let Some(line) = vault_status {
        foot = foot.children(
            line.as_deref()
                .map(|line| status(words(s, line, SMALL, p.ink_2))),
        );
    } else {
        let confirmation = confirmation::note(
            s,
            opened,
            decoded.and_then(|access| access.computer.as_deref()),
        );
        let notice = match opened.vault_stop(&s.panes.ask_dialog) {
            Some(Stopped::Unconfirmed) => Some(words(s, access::LOST, SMALL, p.danger)),
            Some(Stopped::AccessRefused(line)) => {
                Some(styled(s, opened, CodeSlot::Notice, line, SMALL, p.danger))
            }
            Some(Stopped::Unanswered(line)) if line == access::NOT_ACCEPTED => {
                Some(words(s, line, SMALL, p.danger))
            }
            _ if confirmation.is_some() => confirmation
                .as_deref()
                .map(|line| words(s, line, SMALL, p.ink_2)),
            _ if view.expired => Some(words(s, access::EXPIRED, SMALL, p.danger)),
            _ => opened
                .exchange
                .failure
                .as_deref()
                .map(|line| words(s, line, SMALL, p.danger)),
        };
        // A paired card says where it stands with this computer: never
        // over what the card already says, except the words a Confirm
        // confirms and how the last Allow or set-up went.
        let standing = (!gone)
            .then(|| paired_line(s, s.id(), record, notice.is_some()))
            .flatten();
        let notice = match standing {
            Some((line, true)) => {
                // What lets this computer in can be a command to run on the
                // other one, quoted in backticks: style it and offer it for
                // copying as the Computers row does.
                let selectable = !s.windows.get(s.id()).gate.looks_only();
                Some(crate::ui::refusal_text(&line, selectable, |plain| {
                    words(s, plain, SMALL, p.danger)
                }))
            }
            Some((line, false)) if notice.is_none() || paired_summary(s, s.id(), record) => {
                Some(words(s, &line, SMALL, p.ink_2))
            }
            _ => notice,
        };
        foot = foot.children(notice.map(status));
        let settled = !gone
            && record.state == "pending"
            && decoded.is_some()
            && matches!(opened.vault_home, Read::Settled(_));
        let stop = opened.vault_stop(&s.panes.ask_dialog);
        let elsewhere = settled
            && !proven_home(opened, decoded)
            && confirmation.is_none()
            && !matches!(stop, Some(Stopped::Unanswered(_)));
        // The vault is here but takes no approval from this computer, so
        // Decline stands alone and the card says why.
        let off = settled
            && proven_home(opened, decoded)
            && !opened.vault_home.authority().confirms()
            && confirmation.is_none()
            && stop.is_none()
            && !view.expired
            && paired(s, s.id(), record).is_none();
        if let Some(line) = elsewhere
            .then_some(access::NOT_VAULT_HOME)
            .or(off.then_some(approval::grants::APPROVING_OFF))
        {
            foot = foot.child(words(s, line, SMALL, p.ink_2).px(S4).role("status"));
        }
    }
    surface(
        s,
        opened,
        window,
        ([head, body, foot], description),
        600.,
        &title,
        p.paper,
    )
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(in crate::panes::ask_dialog) enum CodeSlot {
    Title,
    Name(usize),
    Grant(usize),
    Notice,
}

impl CodeSlot {
    fn key(self) -> String {
        match self {
            Self::Title => "access-title-show-all".into(),
            Self::Name(index) => format!("access-name-{index}-show-all"),
            Self::Grant(index) => format!("access-grant-{index}-show-all"),
            Self::Notice => "access-notice-show-all".into(),
        }
    }

    fn expanded(self, opened: &Opened, line: &access::Words) -> bool {
        opened.access_expanded.get(&self) == line.code.as_ref() && line.code.is_some()
    }
}

fn styled_text(
    s: &App,
    opened: &Opened,
    slot: CodeSlot,
    line: &access::Words,
    style: TextStyle,
    ink: Color,
) -> (El, String) {
    if let Some(code) = line.visible_code(slot.expanded(opened, line)) {
        // A font span alone does not isolate the name's text direction from the rest of the sentence.
        let text = format!("{}\u{2068}{code}\u{2069}{}", line.before, line.after);
        let start = line.before.len() + '\u{2068}'.len_utf8();
        (
            words(s, &text, style, ink).spans(vec![Span::new(start, start + code.len()).mono()]),
            text,
        )
    } else {
        let text = line.to_string();
        (words(s, &text, style, ink), text)
    }
}

fn styled(
    s: &InWindow,
    opened: &Opened,
    slot: CodeSlot,
    line: &access::Words,
    style: TextStyle,
    ink: Color,
) -> El {
    with_expander(
        s,
        opened,
        slot,
        line,
        styled_text(s, opened, slot, line, style, ink).0,
    )
}

fn with_expander(
    s: &InWindow,
    opened: &Opened,
    slot: CodeSlot,
    line: &access::Words,
    text: El,
) -> El {
    let window = s.id();
    let Some(code) = line
        .code
        .as_ref()
        .filter(|_| line.can_expand() && !slot.expanded(opened, line))
    else {
        return text;
    };
    let code = code.clone();
    let id = opened.id.clone();
    col().min_w(0.).shrink().gap(S4).child(text).child(
        row()
            .key(slot.key())
            .self_start()
            .role("button")
            .label_static(access::SHOW_ALL)
            .focusable(true)
            .tab_index(DETAILS_TAB)
            .cursor(Cursor::Pointer)
            .child(words(s, access::SHOW_ALL, TextStyle::new(12., MEDIUM).lh(17.), s.palette.ink).selectable(false))
            .on_press(move |s: &mut App| {
                if matches!(&*s.windows.get(window).dialog, Some(Dialog::Ask(opened)) if opened.id == id && opened.access_expanded.get(&slot) != Some(&code))
                    && let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(window).dialog
                {
                    opened.access_expanded.insert(slot, code.clone());
                    replaced::pressed(s, window);
                }
            }),
    )
}

fn fact(s: &App, glyph: &'static rune::Icon, line: &str) -> El {
    row()
        .min_w(0.)
        .shrink()
        .gap(S6)
        .px(S4)
        .center_y()
        .child(icon(glyph, 13., s.palette.ink_3))
        .child(words(s, line, SMALL, s.palette.ink_2))
}

pub(super) fn computer_name(s: &App, member: &str) -> Option<String> {
    let id = member.strip_prefix("fed-computer:")?;
    s.data.computer_label(id).map(str::to_owned)
}

fn button(s: &InWindow, opened: &Opened, record: &Card, choice: Choice, index: usize) -> El {
    let window = s.id();
    let p = &s.palette;
    let sending = opened.exchange.sending;
    let face = paired_face(s, window, record, choice);
    let enabled = send::can_act(s, s.id())
        && face.as_ref().is_none_or(|(_, live)| *live)
        && (choice != Choice::Approve
            || face.is_some()
            || opened.vault_check_ready(&s.panes.ask_dialog, s.model.now));
    // Whatever allows the request waits until the end of the card was in
    // sight. Setting approvals up allows nothing yet.
    let unread =
        enabled && !matches!(choice, Choice::Decline | Choice::SetUp) && opened.sight.waits();
    if unread {
        opened.sight.waits_at(index);
    }
    let enabled = enabled && !unread;
    let this_answer = sending
        && opened.approval_sending.is_some_and(|(at, round)| {
            round == record.round
                && opened
                    .taken
                    .options
                    .get(at)
                    .is_some_and(|option| option.grant == (choice != Choice::Decline))
        });
    let label = if this_answer {
        sheet::SENDING
    } else if let Some((label, _)) = &face {
        label.as_str()
    } else {
        choice.label()
    };
    let key = rules::option_number(index);
    let decline = (choice == Choice::Decline)
        .then(|| send::draw_decline(s, opened, "decline"))
        .flatten();
    let decline_check = decline.is_none();
    // Approve stands only where this computer checks that it's the person.
    let check = (choice == Choice::Approve && enabled && !this_answer)
        .then(alfonso_core::panes::computer_check::badge);
    let spoken = check.map(alfonso_core::panes::computer_check::badge_spoken);
    let subtitle = match choice {
        Choice::Retry => Some(access::SAME_APPROVAL),
        _ => None,
    };
    let ink = if choice == Choice::Decline {
        p.danger
    } else {
        p.ink
    };
    let (glyph, glyph_ink) = match choice {
        _ if this_answer => (&super::sections::SENDING_RING, p.ink_2),
        Choice::Approve => (&icons::SHIELD_CHECK, p.ink_2),
        Choice::Decline => (&icons::CIRCLE_X, ink),
        Choice::Retry | Choice::Record => (&icons::REFRESH_CCW, p.ink_2),
        Choice::SetUp => (crate::dialog::presence::fingerprint(), p.ink_2),
    };
    let a11y = [Some(label), spoken.as_deref(), Some(key.as_str()), subtitle]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(", ");
    let button = row()
        .key(send::option_key(index))
        .role("button")
        .label(a11y.clone())
        .focusable(enabled)
        // Return on the focused answer answers as its number key does.
        .press_on_return()
        .disabled(!enabled)
        .tab_index(100 + index as i32)
        .w_full()
        .min_w(0.)
        .min_h(if subtitle.is_some() { 51. } else { 40. })
        .center_y()
        .gap(S10)
        .px(INSET)
        .py(7.)
        .radius(RADIUS)
        .fill(p.sheet)
        .border(1., p.rule_2)
        .border_layout()
        .hover_border(p.rule_2)
        .cursor(crate::ui::hand_if(enabled))
        .child(icon(glyph, 16., glyph_ink))
        .child(
            col()
                .min_w(0.)
                .shrink()
                .grow(1.)
                .child(
                    answer_words(s, label, TextStyle::new(13., SEMIBOLD).lh(18.), ink)
                        .key(format!("ask-option-{index}-label")),
                )
                .children(subtitle.map(|line| answer_words(s, line, SMALL, p.ink_2))),
        )
        .children(check.map(|check| {
            super::sections::check_badge(check, p).key(format!("ask-option-{index}-check"))
        }))
        .children(enabled.then(|| number(key, p)))
        .on_press(move |s: &mut App, tx: &mut Tx| {
            send::option_clicked_as_drawn(s, index, decline.as_ref(), tx)
        });
    let button = if enabled && choice == Choice::Decline && !this_answer && decline_check {
        button.description(send::DECLINE_CHECK_SPOKEN)
    } else {
        button
    };
    if enabled || this_answer {
        button
    } else if unread {
        sight::quiet(button, &a11y).opacity(0.4)
    } else {
        button.opacity(0.4)
    }
}
