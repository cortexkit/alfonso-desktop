//! The receiving page draws the current answers and the editor's rule box.

use std::borrow::Cow;

use alfonso_core::gate::{EXPIRY, Operation};
use alfonso_core::panes::details_dialog::mail::{
    self as rules, Action, Assignment, Clock, Direction, GapSeen, Refusal, Request, RowWords,
    Source, Status, Target, Tone,
};
use alfonso_core::panes::details_dialog::window::Part;
use alfonso_core::panes::empty::Empty;
use alfonso_core::wire::{Op, permission_setup::mail as automation};
use rune::{El, GrowthSpec, Tx, col, row, text};

use super::super::super::draw::{button, wrap};
use super::super::cards::{ART, card, fact, glyph, line, listed, under};
use super::super::draw::{HeadStyle, quiet, scrolled};
use super::super::inner::Inner;
use super::{
    ASSIGN, COUNTS, COUNTS_SHEET, Editor, FINAL, Opened, RETRY, back, dismiss, help, local, name,
    open_assignment, open_picker, reading_only, retry_review, review_press, rule_box, sign_in,
    start_new, unassign,
};
use crate::dialog::{BODY_TAB, Foot, FootAction, Weight, line_width};
use crate::icons;
use crate::panes::catalog::{mark, sample_logos};
use crate::source::mail::{
    AutomationTarget, Inbox, PickerPermission, Sent, automation_epoch, same_row,
};
use crate::state::{App, InWindow, WindowId};
use crate::ui::scale::{
    DETAILS_ROW, DETAILS_ROW_GAP, DETAILS_ROW_PAD, FLOW_HEADING, LABEL, RADIUS_CARD, RADIUS_CHIP,
    RADIUS_DIALOG, RADIUS_PANEL, S4, S6, S8, S10, S12, S16, S24, TEXT,
};
use crate::ui::{icon, picker};

const PICKER: f32 = 340.;
const COUNTS_WIDTH: f32 = 340.;
const SHIELD: f32 = 14.;
const MOVED: f32 = 28.;
const ARROW_ROOM: f32 = 24.;
const VISIBLE_ROWS: usize = 8;
const STATUS_ACTION: &str = "mail-status-action";

fn clock(s: &App) -> Clock {
    Clock {
        now: s.model.now,
        zone: s.zone(),
    }
}

pub(in super::super) fn assign(s: &InWindow, opened: &Opened, tab: i32) -> Option<El> {
    if !local(s, opened) {
        return None;
    }
    let inbox = s.data.mail.inbox(opened.agent())?;
    let overview = inbox.overview.as_ref()?;
    (!overview.assignments.is_empty()).then(|| assign_button(s, inbox, Weight::Plain, tab))
}

fn assign_button(s: &InWindow, inbox: &Inbox, weight: Weight, tab: i32) -> El {
    let enabled = inbox.sent.is_none() && inbox.assignments.known() && at_limit(inbox).is_none();
    let open = picker::open_from(s, s.id(), ASSIGN);
    picker::trigger(
        button(
            s,
            ASSIGN,
            rules::ASSIGN_ADDRESS,
            weight,
            enabled,
            open_picker,
        )
        .into_control()
        .min_w(0.)
        .tab_index(tab),
        open,
    )
}

fn at_limit(inbox: &Inbox) -> Option<String> {
    let overview = inbox.overview.as_ref()?;
    overview
        .limits
        .assignments
        .filter(|max| overview.assignments.len() >= *max)
        .map(|max| rules::Invalid::TooMany(max).words())
}

pub(super) fn addresses(s: &App, opened: &Opened, window: WindowId) -> picker::Opened {
    let mut rows = Vec::new();
    let mut ends = Vec::new();
    let mut chosen = None;
    let inbox = s.data.mail.inbox(opened.agent());
    let addresses = inbox
        .into_iter()
        .flat_map(|inbox| inbox.addresses.matching(""))
        .cloned()
        .collect::<Vec<_>>();
    let names = s.data.computer_names();
    let here = names
        .here()
        .map(|one| one.given())
        .unwrap_or("this computer");
    for (at, address) in addresses.iter().enumerate() {
        let mut words = address.picker(opened.agent(), name(s, opened), here);
        if address.availability == rules::Availability::Available
            && let Some(account) =
                inbox.and_then(|inbox| inbox.addresses.same_address_account(address))
            && let Some(end) = words.end.as_mut()
        {
            *end = format!("{account} · {end}");
        }
        if words.assigned {
            chosen = Some(at);
        }
        // Why an address can't be picked stands under it, where it has the
        // whole width: beside a long address it would be cut.
        let why = (words.disabled && !words.assigned && words.reason.is_none())
            .then(|| words.end.take())
            .flatten();
        ends.push(picker::End {
            id: address.id.clone(),
            words: words.end,
            avatar: words.owner,
            reason: words.reason,
            disabled: words.disabled,
            dim: words.disabled && !words.assigned,
        });
        let source = address.mailbox.source;
        rows.push(picker::Row {
            label: address.mailbox.address.clone(),
            lead: picker::Lead::Picture(
                source.name(),
                match source {
                    Source::Gmail => |s, size| art(s, Source::Gmail, size),
                    Source::AppleMail => |s, size| art(s, Source::AppleMail, size),
                },
            ),
            mark: why,
            line: None,
        });
    }
    let permission = inbox.and_then(|inbox| inbox.apple_permission.as_ref());
    let repair = permission.and_then(|permission| {
        let (label, mark, action) = rules::picker_permission(permission.answer)?;
        rows.push(picker::Row {
            label: label.into(),
            lead: picker::Lead::Picture(Source::AppleMail.name(), |s, size| {
                art(s, Source::AppleMail, size)
            }),
            mark: Some(mark.into()),
            line: None,
        });
        ends.push(picker::End {
            id: "apple-mail-permission".into(),
            ..Default::default()
        });
        Some(PickerAction {
            permission: permission.clone(),
            agent: opened.agent().to_owned(),
            opening: opened.opening.clone(),
            window,
            epoch: automation_epoch(s),
            action,
        })
    });
    rows.push(picker::Row {
        label: rules::CONNECT.into(),
        lead: picker::Lead::Mark(&icons::PLUS),
        mark: None,
        line: None,
    });
    let general = inbox.and_then(|inbox| {
        inbox.addresses.incomplete_words().or_else(|| {
            if !inbox.addresses_read() {
                Some(rules::READING_ADDRESSES.into())
            } else if inbox.address_failed() {
                Some(rules::ADDRESSES_FAILED.into())
            } else {
                None
            }
        })
    });
    let note = if permission
        .is_some_and(|permission| permission.answer == automation::Answer::Unsupported)
    {
        Some(match general {
            Some(words) => format!("{} {words}", rules::PICKER_PERMISSION_UNAVAILABLE),
            None => rules::PICKER_PERMISSION_UNAVAILABLE.into(),
        })
    } else {
        general
    };
    picker::Opened::new(
        ASSIGN,
        picker::Words {
            list: rules::ADDRESS_LIST,
            find: rules::SEARCH,
            none: rules::NO_MATCH,
        },
        rows,
        chosen,
        move |s, at, tx| {
            if let Some(address) = addresses.get(at) {
                start_new(s, address, tx);
            } else if at == addresses.len()
                && let Some(repair) = &repair
            {
                picker_action(s, repair, tx);
            } else if !reading_only(s, tx) {
                crate::windows::open_place_beside(s, tx, crate::panes::sign_ins::TITLE);
            }
        },
    )
    .panel(PICKER, rune::Align::End)
    .address_rows(ends, note)
}

pub(in super::super) fn content(s: &InWindow, opened: &Opened, tab: i32) -> El {
    if !local(s, opened) {
        let words = super::super::super::elsewhere::away(s, opened.agent())
            .map(|away| rules::away(name(s, opened), away.computer()));
        return scrolled(
            rules::MAIL,
            words
                .map(|words| quiet_line(s, words))
                .into_iter()
                .collect(),
        );
    }
    let inbox = s.data.mail.inbox(opened.agent());
    let Some((inbox, overview)) = inbox.and_then(|inbox| Some((inbox, inbox.overview.as_ref()?)))
    else {
        let words = match inbox {
            Some(inbox) if inbox.offline => rules::OFFLINE,
            Some(inbox) if matches!(inbox.assignments, rules::Read::Failed(_)) => {
                rules::READ_FAILED
            }
            _ => rules::READING,
        };
        return scrolled(rules::MAIL, vec![quiet_line(s, words)]);
    };
    let mut cards = Vec::new();
    if let Some(words) = overview.limit.banner(name(s, opened)) {
        cards.push(note(s, &words, None, None));
    }
    if let Some(status) = sent_status(s, inbox, tab).or_else(|| {
        rules::picker_permission_reply(inbox.picker_automation(s.id(), &opened.opening)?.reply?)
            .map(|words| quiet_line(s, words))
    }) {
        cards.push(status);
    }
    if let Some(words) = at_limit(inbox) {
        cards.push(quiet_line(s, words));
    }
    if let Some(refusal) = &inbox.gap_failure {
        cards.push(quiet_line(s, refusal.words()));
    }
    if overview.assignments.is_empty() {
        let empty = Empty {
            title: rules::EMPTY.into(),
            line: String::new(),
            short: rules::EMPTY.into(),
        };
        let look = crate::panes::empty(&s.palette, &icons::MAIL, &empty, None, |line| {
            text(line.to_owned())
        });
        // The same edges as `scrolled` gives the page once it has rows, so that
        // a line stands under the heading in both.
        let lines =
            (!cards.is_empty()).then(|| col().w_full().min_w(0.).px(S24).gap(S16).children(cards));
        return col().w_full().min_h(0.).grow(1.).children(lines).child(
            col()
                .w_full()
                .min_h(0.)
                .grow(1.)
                .justify_center()
                .items_center()
                .pb(S24 + S24)
                .child(look)
                .child(assign_button(s, inbox, Weight::Primary, tab).mt(-S16))
                // Without a height of its own, so that nothing above it moves.
                .children(inbox.offline.then(|| {
                    col()
                        .h(0.)
                        .items_center()
                        .child(quiet_line(s, rules::OFFLINE).pt(S12).shrink_by(0.))
                })),
        );
    }
    let agent = opened.agent();
    let count = overview.assignments.len();
    let high = if overview.assignments.iter().any(|one| {
        one.last_checked.is_some()
            && !matches!(
                one.state,
                Status::Ok
                    | Status::Pending
                    | Status::LimitReached { .. }
                    | Status::Missed(_)
                    | Status::FonsoElsewhere(_)
            )
    }) {
        2. * DETAILS_ROW_PAD + DETAILS_ROW.line_height + 2. * (TEXT.line_height + 1.)
    } else {
        0.
    };
    cards.push(if count <= VISIBLE_ROWS {
        listed(
            s,
            overview
                .assignments
                .iter()
                .map(|one| address(s, opened, inbox, one, tab).min_h(high)),
        )
    } else {
        let window = s.id();
        let key_agent = agent.to_owned();
        let draw_agent = key_agent.clone();
        card(s).child(
            col()
                .w_full()
                .growth(GrowthSpec::default())
                .virtual_rows(
                    count,
                    high.max(64.),
                    move |s: &App, at| {
                        s.data
                            .mail
                            .inbox(&key_agent)
                            .and_then(|inbox| inbox.overview.as_ref())
                            .and_then(|overview| overview.assignments.get(at))
                            .map_or(Cow::Borrowed(""), |row| {
                                Cow::Owned(row_key(&row.key.assignment_id))
                            })
                    },
                    move |s: &App, at| {
                        let window = InWindow::new(s, window);
                        let found = super::shown(s, window.id())
                            .zip(s.data.mail.inbox(&draw_agent))
                            .and_then(|(opened, inbox)| {
                                Some((opened, inbox, inbox.overview.as_ref()?.assignments.get(at)?))
                            });
                        match found {
                            Some((opened, inbox, one)) => col()
                                .w_full()
                                .children((at != 0).then(|| line(s)))
                                .child(address(&window, opened, inbox, one, tab).min_h(high)),
                            None => rune::el(),
                        }
                    },
                )
                .virtual_rows_version(inbox.facts.overview),
        )
    });
    if inbox.offline {
        // Below the list, where nothing in sight moves for it.
        cards.push(quiet_line(s, rules::OFFLINE));
    }
    scrolled(rules::MAIL, cards)
}

fn art(s: &InWindow, source: Source, size: f32) -> El {
    let p = &s.palette;
    match source {
        Source::Gmail => mark::package(s, sample_logos::GMAIL, size)
            .unwrap_or_else(|| glyph(s, &icons::MAIL).size(size, size)),
        Source::AppleMail => row()
            .size(size, size)
            .shrink_by(0.)
            .center()
            .radius(if size < ART { RADIUS_CHIP } else { RADIUS_CARD })
            .fill(p.info)
            .child(icon(&icons::MAIL, (size * 0.6).round(), p.sheet))
            .a11y_hidden(),
    }
}

pub(super) fn row_key(id: &str) -> String {
    format!("mail-assignment-{id}")
}

fn address_words(s: &App, opened: &Opened, inbox: &Inbox, one: &Assignment) -> RowWords {
    let mut spoken = one.row_with_permission(
        name(s, opened),
        &inbox
            .overview
            .as_ref()
            .expect("the list has answered")
            .limit,
        clock(s),
        inbox.automation(one).and_then(|press| press.reply),
    );
    if let Some(wrong) = inbox
        .wrong_mailbox
        .as_ref()
        .filter(|wrong| wrong.assignment == one.key)
    {
        spoken.line = rules::wrong_mailbox(&wrong.expected_address);
    }
    spoken
}

fn status_ink(s: &App, tone: Tone) -> rune::Color {
    match tone {
        Tone::Quiet => s.palette.ink_3,
        Tone::Waiting => s.palette.page_warning,
        Tone::Stopped => s.palette.danger,
    }
}

fn status_button(s: &App, drawn: DrawnAction, tab: i32) -> El {
    let key = format!("mail-action-{}", drawn.row.key.assignment_id);
    let words = if drawn.action == Action::Open(Source::AppleMail)
        && drawn.row.state == Status::MailClosed
    {
        "Open Mail…"
    } else {
        drawn.action.words()
    };
    button(
        s,
        STATUS_ACTION,
        words,
        Weight::Plain,
        !matches!(drawn.press, Some((_, None))),
        move |s, tx| row_action(s, &drawn, tx),
    )
    .into_control()
    .key(key)
    .tab_index(tab)
}

fn address(s: &InWindow, opened: &Opened, inbox: &Inbox, one: &Assignment, tab: i32) -> El {
    let p = &s.palette;
    let spoken = address_words(s, opened, inbox, one);
    let ink = status_ink(s, spoken.tone);
    let row_id = one.key.assignment_id.clone();
    let action = spoken
        .action
        .map(|action| status_button(s, DrawnAction::new(opened, inbox, one, action, false), tab));
    let dismiss_button = match &one.state {
        Status::Missed(gap) if spoken.dismiss => {
            let gap = GapSeen {
                assignment: one.key.clone(),
                gap_id: gap.id.clone(),
            };
            let enabled = !inbox.gaps.contains(&gap);
            Some(
                crate::ui::kit::icon_button(
                    s,
                    rules::DISMISS_GAP,
                    &icons::X,
                    false,
                    enabled,
                    move |s, tx| dismiss(s, &gap, tx),
                )
                .key(format!("mail-dismiss-{row_id}"))
                .tab_index(tab),
            )
        }
        _ => None,
    };
    let end = row()
        .shrink_by(0.)
        .center_y()
        .gap(S6)
        .children(action)
        .children(dismiss_button)
        .child(
            row()
                .size(ARROW_ROOM, ARROW_ROOM)
                .shrink_by(0.)
                .center()
                .child(icon(&icons::CHEVRON_RIGHT, 16., p.ink_4))
                .a11y_hidden(),
        );
    let summary = std::iter::once(one.mailbox.address.as_str())
        .chain(std::iter::once(spoken.line.as_str()))
        .chain(spoken.last_checked.as_deref())
        .collect::<Vec<_>>()
        .join(", ");
    crate::ui::pressable(
        fact(
            s,
            "mail-assignment",
            art(s, one.mailbox.source, ART),
            &one.mailbox.address,
            std::iter::once(under(s, &spoken.line).color(ink))
                .chain(spoken.last_checked.map(|word| under(s, word))),
            Some(end),
        )
        .key(row_key(&row_id))
        .role("button")
        .label(summary)
        .focusable(true)
        .tab_index(tab)
        .keyboard_focus_only()
        .hover(p.sheet_2)
        .cursor(rune::Cursor::Pointer),
        move |s, tx| open_assignment(s, &row_id, tx),
    )
}

pub(super) struct DrawnAction {
    pub(super) row: Assignment,
    pub(super) agent: String,
    pub(super) opening: String,
    pub(super) press: Option<(u64, Option<automation::Answer>)>,
    pub(super) action: Action,
    pub(super) address_page: bool,
}

impl DrawnAction {
    fn new(
        opened: &Opened,
        inbox: &Inbox,
        row: &Assignment,
        action: Action,
        address_page: bool,
    ) -> Self {
        Self {
            row: row.clone(),
            agent: opened.agent().to_owned(),
            opening: opened.opening.clone(),
            press: inbox
                .automation(row)
                .map(|press| (press.ticket, press.reply)),
            action,
            address_page,
        }
    }
}

struct PickerAction {
    permission: PickerPermission,
    agent: String,
    opening: String,
    window: WindowId,
    epoch: Option<u64>,
    action: Action,
}

fn picker_action(s: &mut App, drawn: &PickerAction, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if reading_only(s, tx)
        || window != drawn.window
        || !super::list_shown(s, window, &drawn.agent, &drawn.opening)
        || automation_epoch(s) != drawn.epoch
        || !s.data.mail.inbox(&drawn.agent).is_some_and(|inbox| {
            inbox.apple_permission.as_ref() == Some(&drawn.permission)
                && inbox.picker_automation(window, &drawn.opening).is_none()
        })
    {
        return;
    }
    permission_action(
        s,
        &drawn.action,
        PermissionPress {
            agent: &drawn.agent,
            opening: &drawn.opening,
            target: AutomationTarget::Picker(drawn.permission.clone()),
            previous: None,
        },
        tx,
    );
}

pub(super) fn row_action(s: &mut App, drawn: &DrawnAction, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if reading_only(s, tx) {
        return;
    }
    let visible = if drawn.address_page {
        super::shown(s, window).is_some_and(|opened| {
            opened.agent() == drawn.agent
                && opened.opening == drawn.opening
                && opened.window.closing.is_none()
                && opened.window.mail.editor.as_ref().is_some_and(|editor| {
                    matches!(&editor.change.target, Target::Existing(row) if row.key == drawn.row.key)
                        && !editor.change.unassign
                        && !editor.change.dirty()
                })
        }) && drawn.action == Action::Open(Source::AppleMail)
    } else {
        super::list_shown(s, window, &drawn.agent, &drawn.opening)
    };
    if !visible {
        return;
    }
    let inbox = s.data.mail.inbox(&drawn.agent);
    let current = inbox
        .and_then(|inbox| inbox.overview.as_ref())
        .and_then(|overview| overview.assignment(&drawn.row.key.assignment_id));
    let press = inbox.and_then(|inbox| inbox.automation(&drawn.row));
    if !current.is_some_and(|row| same_row(row, &drawn.row))
        || press.map(|press| (press.ticket, press.reply)) != drawn.press
        || matches!(drawn.press, Some((_, None)))
    {
        return;
    }
    match &drawn.action {
        Action::SignIn { .. } | Action::ReconnectGmail { .. } => {
            sign_in(s, &drawn.row.key, &drawn.action, tx)
        }
        action => permission_action(
            s,
            action,
            PermissionPress {
                agent: &drawn.agent,
                opening: &drawn.opening,
                target: AutomationTarget::Assignment(Box::new(drawn.row.clone())),
                previous: drawn.press,
            },
            tx,
        ),
    }
}

struct PermissionPress<'a> {
    agent: &'a str,
    opening: &'a str,
    target: AutomationTarget,
    previous: Option<(u64, Option<automation::Answer>)>,
}

fn permission_action(s: &mut App, action: &Action, press: PermissionPress<'_>, tx: &mut Tx) {
    let PermissionPress {
        agent,
        opening,
        target,
        previous,
    } = press;
    match action {
        Action::Open(source) => {
            let follow = match previous {
                Some((ticket, Some(automation::Answer::MailClosed))) => Some((agent, ticket)),
                _ => None,
            };
            open_source(s, *source, follow, tx);
            return;
        }
        Action::OpenAutomationSettings => {
            crate::permission_card::open_without_card(alfonso_core::permission_card::AUTOMATION, s);
            return;
        }
        Action::AskAutomation => {}
        _ => return,
    }
    let epoch = automation_epoch(s);
    let (computer, assignment, permission) = match &target {
        AutomationTarget::Assignment(row)
            if row.mailbox.source == Source::AppleMail
                && row.mailbox.computer.here
                && matches!(row.state, Status::PermissionMissing(_)) =>
        {
            (&row.mailbox.computer.id, Some((&row.key, &row.state)), None)
        }
        AutomationTarget::Picker(held) => (&held.computer, None, Some(held)),
        _ => return,
    };
    let operation = Operation {
        kind: Op::PermissionRequest.name(),
        target: format!(
            "{:?}",
            (
                computer, agent, opening, assignment, permission, previous, epoch,
            )
        ),
        choice: automation::PERMISSION.to_owned(),
    };
    if s.allows(STATUS_ACTION, &operation, tx) {
        let until = crate::gate::now(s) + EXPIRY;
        let window = s.windows.id_of(tx.window_key());
        s.data.mail.ask_automation(
            agent,
            opening.into(),
            target,
            window,
            Request::AskAutomation { epoch, until },
        );
        tx.instant();
    }
}

fn open_source(s: &mut App, source: Source, _follow: Option<(&str, u64)>, tx: &mut Tx) {
    if reading_only(s, tx) {
        return;
    }
    match source {
        Source::Gmail => {
            let _ = tx.open_url("https://mail.google.com/");
        }
        Source::AppleMail => {
            #[cfg(target_os = "macos")]
            crate::source::mail::open_apple_mail(s, _follow);
        }
    }
}

fn quiet_line(s: &App, words: impl Into<String>) -> El {
    wrap(words, TEXT.size, s.palette.ink_3)
        .px(S4)
        .role("status")
}

fn sent_status(s: &App, inbox: &Inbox, tab: i32) -> Option<El> {
    let sent = inbox.sent.as_ref()?;
    let line = quiet_line(s, sent.result_words().unwrap_or(rules::WAITING_COMMIT));
    let Some((id, enabled)) = sent.check_action() else {
        return Some(line);
    };
    let id = id.to_owned();
    let action = button(
        s,
        "mail-check-result",
        rules::CHECK_AGAIN,
        Weight::Plain,
        true,
        move |s, tx| crate::source::mail::check_again(s, &id, tx),
    )
    .into_control()
    .tab_index(tab);
    let action = if enabled {
        action
    } else {
        crate::ui::action::dim_waiting(action)
    };
    Some(line_with_action(line, Some(action)))
}

pub(super) fn commit_waits(inbox: &Inbox) -> bool {
    matches!(inbox.sent, Some(Sent::Sending(_) | Sent::Refreshing(_)))
}

fn line_with_action(line: El, action: Option<El>) -> El {
    row()
        .w_full()
        .min_w(0.)
        .center_y()
        .gap(S8)
        .child(line.grow(1.).min_w(0.).shrink())
        .children(action.map(|action| action.shrink_by(0.)))
}

fn retry_status(s: &App, editor: &Editor, refusal: &Refusal) -> El {
    let line = quiet_line(s, refusal.words());
    if *refusal != Refusal::Other {
        return line;
    }
    use crate::ui::action::{Size, button, dim_waiting};
    let retry = button(
        &s.palette,
        rules::TRY_AGAIN,
        Weight::Plain,
        Size::Form,
        true,
    )
    .key(RETRY)
    .tab_index(BODY_TAB)
    .press_on_return()
    .focus_on_press();
    let retry = if editor.attempt.is_some() {
        dim_waiting(retry)
    } else {
        crate::ui::pressable(retry, retry_review)
    };
    line_with_action(line, Some(retry))
}

fn address_status(
    s: &InWindow,
    opened: &Opened,
    inbox: &Inbox,
    current: &Assignment,
) -> Option<El> {
    if current.state != Status::MailClosed {
        return current.checked(clock(s)).map(|line| quiet_line(s, line));
    }
    let spoken = address_words(s, opened, inbox, current);
    let color = status_ink(s, spoken.tone);
    let action = spoken.action.map(|action| {
        status_button(
            s,
            DrawnAction::new(opened, inbox, current, action, true),
            BODY_TAB,
        )
    });
    Some(
        col()
            .w_full()
            .min_w(0.)
            .gap(S4)
            .child(line_with_action(
                wrap(spoken.line, TEXT.size, color),
                action,
            ))
            .children(spoken.last_checked.map(|line| quiet_line(s, line))),
    )
}

pub(in super::super) fn inside(s: &InWindow, opened: &Opened) -> Option<(Inner, HeadStyle)> {
    if opened.window.part != Part::Mail || !local(s, opened) {
        return None;
    }
    let editor = opened.window.mail.editor.as_ref()?;
    let inbox = s.data.mail.inbox(opened.agent())?;
    let overview = inbox.overview.as_ref()?;
    let owner = name(s, opened);
    let mailbox = editor.change.target.mailbox();
    let conflict = editor.change.target.changed(overview, &inbox.addresses);
    let waiting = editor.sent.is_some() && commit_waits(inbox);
    let review = editor
        .review
        .as_ref()
        .filter(|_| waiting || (conflict.is_none() && inbox.sent.is_none()));
    let visible = review.map(|review| &review.prepared);
    let twice = match &editor.change.target {
        Target::New(address) => address.twice(),
        Target::Existing(_) => None,
    };
    let unassigning = editor.change.unassign;
    let style = if unassigning {
        HeadStyle::default()
    } else {
        HeadStyle {
            sign: Some(art(s, mailbox.source, S24)),
            back_to: Some(rules::MAIL),
        }
    };
    let title = if unassigning {
        rules::unassign_title(&mailbox.address)
    } else {
        mailbox.address.clone()
    };
    let status = if waiting {
        None
    } else {
        sent_status(s, inbox, BODY_TAB)
            .or_else(|| conflict.map(|conflict| quiet_line(s, conflict.words())))
            .or_else(|| {
                editor
                    .refusal
                    .as_ref()
                    .filter(|refusal| refusal.field().is_none())
                    .map(|refusal| retry_status(s, editor, refusal))
            })
    };
    let mut foot = Foot::new([]);
    let body = if let Some((words, detail)) = twice {
        foot.escape_action("Back");
        foot.actions = vec![cancel(s)];
        let open = button(
            s,
            "mail-open-apple",
            Source::AppleMail.open(),
            Weight::Plain,
            true,
            |s, tx| open_source(s, Source::AppleMail, None, tx),
        )
        .into_control();
        col()
            .gap(S8)
            .child(note(s, &words, Some(detail), Some(open)))
            .children(status)
    } else {
        let resting = matches!(editor.change.target, Target::Existing(_))
            && !unassigning
            && !editor.change.dirty();
        if resting {
            foot.hide_escape_hint();
            let words = rules::UNASSIGN;
            let width = line_width(words, LABEL.size, LABEL.line_height, LABEL.weight) + 2. * S10;
            let control = quiet(
                s,
                "mail-ask-unassign",
                words,
                s.palette.danger,
                inbox.sent.is_none(),
                BODY_TAB,
                |s, tx| unassign(s, true, tx),
            )
            .ml(-S10);
            foot.leading = Some(FootAction::fixed(control, width));
        } else {
            foot.escape_action("Back");
            let main = if let Some(prepared) = visible {
                prepared.button(owner)
            } else if unassigning {
                rules::CONFIRM_UNASSIGN.into()
            } else if matches!(editor.change.target, Target::Existing(_)) {
                rules::SAVE.into()
            } else {
                rules::ASSIGN.into()
            };
            let drawn = review.cloned();
            let owner = owner.to_owned();
            let weight = if unassigning {
                Weight::Danger
            } else {
                Weight::Primary
            };
            let action = if waiting {
                use crate::ui::action::{Size, waiting_face};
                let label = editor.feedback.words(&main, "Saving…");
                let (face, width) =
                    waiting_face(&s.palette, &main, label, weight, Size::Form, 240.);
                FootAction::fixed(face.key(FINAL).tab_index(BODY_TAB).focus_on_press(), width)
            } else {
                button(s, FINAL, &main, weight, drawn.is_some(), move |s, tx| {
                    if let Some(drawn) = &drawn {
                        review_press(s, drawn, &owner, tx);
                    }
                })
                .bind(El::focus_on_press)
            };
            foot.actions = visible
                .is_some_and(|prepared| prepared.verifies)
                .then(|| verifies(s))
                .into_iter()
                .chain([cancel(s), action])
                .collect();
        }
        let status = status.or_else(|| {
            (!resting && visible.is_none() && editor.attempt.is_some())
                .then(|| quiet_line(s, rules::PREPARING))
        });
        if unassigning {
            col()
                .w_full()
                .min_w(0.)
                .gap(S8)
                .child(card(s).padding(S16).child(wrap(
                    rules::unassign_words(owner),
                    13.,
                    s.palette.ink,
                )))
                .children(status)
        } else {
            let moving = visible
                .and_then(|prepared| prepared.moving())
                .map(|(from, words)| moved(s, from, words));
            let limit = visible.and_then(|prepared| prepared.limit.as_ref());
            let warning = limit.map(|limit| {
                let (words, also) = limit.words(owner);
                note(s, &words, Some(&also), None)
            });
            let start = limit.and_then(|limit| limit.starts(clock(s)));
            let affected = visible.into_iter().flat_map(rules::Prepared::wider_scope);
            let wider = visible
                .is_some_and(|prepared| prepared.direction == Direction::Wider)
                .then(|| quiet_line(s, rules::WIDER));
            let checked = if resting {
                match &editor.change.target {
                    Target::Existing(old) => overview
                        .assignment(&old.key.assignment_id)
                        .and_then(|row| address_status(s, opened, inbox, row)),
                    Target::New(_) => None,
                }
            } else {
                None
            };
            let preview = editor.change.draft.preview();
            let says = preview.sentence(owner);
            let apple = (matches!(editor.change.target, Target::New(_))
                && mailbox.source == Source::AppleMail)
                .then(|| rules::apple_warning(&mailbox.computer.name));
            col().w_full().min_w(0.).gap(S24).children(moving).child(
                col()
                    .w_full()
                    .min_w(0.)
                    .gap(S8)
                    .child(receiving(s, editor))
                    .children(warning)
                    .child(card(s).child(rule_box::draw(
                        s,
                        editor,
                        overview.limits,
                        says,
                        apple,
                        editor.sent.is_none(),
                    )))
                    .children(
                        start
                            .into_iter()
                            .chain(affected)
                            .map(|line| quiet_line(s, line)),
                    )
                    .children(status.or(wider).or(checked)),
            )
        }
    };
    Some((
        Inner {
            title,
            subtitle: None,
            body,
            foot,
            said: Vec::new(),
            fills: false,
            back: true,
        },
        style,
    ))
}

fn cancel(s: &App) -> FootAction {
    button(
        s,
        "mail-cancel",
        rules::CANCEL,
        Weight::Plain,
        true,
        |s, tx| {
            back(s, tx);
        },
    )
}

fn verifies(s: &App) -> FootAction {
    let words = rules::VERIFY;
    let width = SHIELD + S6 + line_width(words, TEXT.size, TEXT.line_height, TEXT.weight) + S4;
    let p = &s.palette;
    FootAction::fixed(
        row()
            .w(width)
            .shrink_by(0.)
            .gap(S6)
            .center_y()
            .child(icon(&icons::SHIELD_CHECK, SHIELD, p.ink_3).a11y_hidden())
            .child(text(words).font(TEXT).color(p.ink_3).nowrap()),
        width,
    )
}

fn moved(s: &App, from: &str, words: String) -> El {
    card(s).child(
        row()
            .w_full()
            .min_w(0.)
            .px(S16)
            .py(DETAILS_ROW_PAD)
            .gap(DETAILS_ROW_GAP)
            .center_y()
            .children(s.agent(from).map(|agent| {
                crate::ui::avatar(s, agent, MOVED)
                    .shrink_by(0.)
                    .a11y_hidden()
            }))
            .child(wrap(words, 13., s.palette.ink).grow(1.).shrink()),
    )
}

fn receiving(s: &App, editor: &Editor) -> El {
    row()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .center_y()
        .child(
            text(rules::RECEIVING)
                .font(FLOW_HEADING)
                .color(s.palette.ink)
                .role("heading")
                .min_w(0.)
                .grow(1.)
                .shrink()
                .px(S4),
        )
        .child(
            quiet(
                s,
                COUNTS,
                rules::COUNTS,
                s.palette.ink_2,
                true,
                BODY_TAB,
                |s, tx| help(s, true, tx),
            )
            .has_popup(rune::HasPopup::Dialog)
            .expanded(editor.help)
            .controls(COUNTS_SHEET),
        )
}

pub(in crate::dialog) fn draw_help(s: &InWindow, opened: &Opened, layer: &mut Vec<El>) {
    if opened.window.part != Part::Mail
        || !local(s, opened)
        || !opened
            .window
            .mail
            .editor
            .as_ref()
            .is_some_and(|editor| editor.help)
    {
        return;
    }
    let p = &s.palette;
    let sheet = col()
        .key(COUNTS_SHEET)
        .role("dialog")
        .label(rules::COUNTS)
        .focusable(true)
        .anchored_fit(COUNTS, rune::Side::Bottom, rune::Align::End, S4)
        .w(COUNTS_WIDTH)
        .padding(S16)
        .gap(S10)
        .children(rules::help(name(s, opened)).map(|words| wrap(words, TEXT.size, p.ink_2)))
        .modal_tx(true, |s: &mut App, tx| help(s, false, tx));
    layer.push(crate::ui::floating(sheet, p, RADIUS_DIALOG));
}

fn note(s: &App, words: &str, also: Option<&str>, action: Option<El>) -> El {
    let p = &s.palette;
    row()
        .w_full()
        .min_w(0.)
        .shrink_by(0.)
        .px(S16)
        .py(S12)
        .gap(S10)
        .radius(RADIUS_PANEL)
        .fill(p.ask_wash)
        .border(1., p.ask_rule)
        .border_layout()
        .child(
            icon(&icons::CIRCLE_ALERT, S16, p.warn)
                .self_start()
                .mt(1.)
                .a11y_hidden(),
        )
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .gap(S4)
                .child(wrap(words, 13., p.ink))
                .children(also.map(|line| wrap(line, TEXT.size, p.ink_2))),
        )
        .children(action.map(El::self_center))
}
