//! The receiving page draws the current answers and the editor's rule box.

use std::borrow::Cow;

use alfonso_core::panes::details_dialog::mail::{
    self as rules, Action, Assignment, Clock, Direction, GapSeen, Source, Status, Target, Tone,
};
use alfonso_core::panes::details_dialog::window::Part;
use alfonso_core::panes::empty::Empty;
use rune::{El, GrowthSpec, Tx, col, row, text};

use super::super::super::draw::{button, wrap};
use super::super::cards::{ART, card, fact, glyph, line, listed, under};
use super::super::draw::{HeadStyle, quiet, scrolled};
use super::super::inner::Inner;
use super::{
    ASSIGN, COUNTS, COUNTS_SHEET, Editor, FINAL, Opened, back, dismiss, help, local, name,
    open_assignment, open_picker, reading_only, review_press, rule_box, shown, sign_in, start_new,
    unassign,
};
use crate::dialog::{BODY_TAB, Foot, FootAction, Weight, line_width};
use crate::icons;
use crate::panes::catalog::{mark, sample_logos};
use crate::source::mail::{Inbox, Sent};
use crate::state::{App, InWindow};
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

pub(super) fn addresses(s: &App, opened: &Opened) -> picker::Opened {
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
            mark: None,
            line: None,
        });
    }
    rows.push(picker::Row {
        label: rules::CONNECT.into(),
        lead: picker::Lead::Mark(&icons::PLUS),
        mark: None,
        line: None,
    });
    let note = inbox.and_then(|inbox| {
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
        let words =
            if inbox.is_some_and(|inbox| matches!(inbox.assignments, rules::Read::Failed(_))) {
                rules::READ_FAILED
            } else {
                rules::READING
            };
        return scrolled(rules::MAIL, vec![quiet_line(s, words)]);
    };
    let mut cards = Vec::new();
    if let Some(words) = overview.limit.banner(name(s, opened)) {
        cards.push(note(s, &words, None, None));
    }
    if let Some(words) = sent_line(inbox) {
        cards.push(quiet_line(s, words));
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
        return col().w_full().min_h(0.).grow(1.).children(cards).child(
            col()
                .w_full()
                .min_h(0.)
                .grow(1.)
                .justify_center()
                .items_center()
                .pb(S24 + S24)
                .child(look)
                .child(assign_button(s, inbox, Weight::Primary, tab).mt(-S16)),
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

fn address(s: &InWindow, opened: &Opened, inbox: &Inbox, one: &Assignment, tab: i32) -> El {
    let p = &s.palette;
    let mut spoken = one.row(
        name(s, opened),
        &inbox
            .overview
            .as_ref()
            .expect("the list has answered")
            .limit,
        clock(s),
    );
    if let Some(wrong) = inbox
        .wrong_mailbox
        .as_ref()
        .filter(|wrong| wrong.assignment == one.key)
    {
        spoken.line = rules::wrong_mailbox(&wrong.expected_address);
    }
    let ink = match spoken.tone {
        Tone::Quiet => p.ink_3,
        Tone::Waiting => p.page_warning,
        Tone::Stopped => p.danger,
    };
    let row_id = one.key.assignment_id.clone();
    let action = spoken.action.map(|action| {
        let drawn = one.clone();
        button(
            s,
            "mail-status-action",
            action.words(),
            Weight::Plain,
            true,
            move |s, tx| row_action(s, &drawn, &action, tx),
        )
        .into_control()
        .key(format!("mail-action-{}", one.key.assignment_id))
    });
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

fn row_action(s: &mut App, drawn: &Assignment, action: &Action, tx: &mut Tx) {
    let Some(opened) = shown(s, tx.window_key()) else {
        return;
    };
    let current = s
        .data
        .mail
        .inbox(opened.agent())
        .and_then(|inbox| inbox.overview.as_ref())
        .and_then(|overview| overview.assignment(&drawn.key.assignment_id));
    if !current.is_some_and(|row| {
        row.key == drawn.key && row.state == drawn.state && row.mailbox == drawn.mailbox
    }) {
        return;
    }
    match action {
        Action::SignIn { .. } | Action::ReconnectGmail { .. } => sign_in(s, &drawn.key, action, tx),
        Action::Open(source) => open_source(s, *source, tx),
        Action::Permissions => crate::panes::settings::open(
            s,
            alfonso_core::panes::settings::Page::ComputerPermissions,
            tx,
        ),
    }
}

fn open_source(s: &mut App, source: Source, tx: &mut Tx) {
    if reading_only(s, tx) {
        return;
    }
    match source {
        Source::Gmail => {
            let _ = tx.open_url("https://mail.google.com/");
        }
        Source::AppleMail => {
            #[cfg(target_os = "macos")]
            let _ =
                alfonso_open_with::open_app(std::path::Path::new("/System/Applications/Mail.app"));
        }
    }
}

fn quiet_line(s: &App, words: impl Into<String>) -> El {
    wrap(words, TEXT.size, s.palette.ink_3)
        .px(S4)
        .role("status")
}

fn sent_line(inbox: &Inbox) -> Option<&'static str> {
    match inbox.sent {
        Some(Sent::Checking(_)) => Some(rules::UNCERTAIN),
        Some(Sent::Sending(_) | Sent::Refreshing(_)) => Some(rules::WAITING_COMMIT),
        None => None,
    }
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
    let review = editor
        .review
        .as_ref()
        .filter(|_| conflict.is_none() && inbox.sent.is_none());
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
    let status = sent_line(inbox)
        .map(str::to_owned)
        .or_else(|| conflict.map(|conflict| conflict.words().into()))
        .or_else(|| {
            editor
                .refusal
                .as_ref()
                .filter(|refusal| refusal.field().is_none())
                .map(rules::Refusal::words)
        });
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
            |s, tx| open_source(s, Source::AppleMail, tx),
        )
        .into_control();
        col()
            .gap(S8)
            .child(note(s, &words, Some(detail), Some(open)))
            .children(status.map(|line| quiet_line(s, line)))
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
            foot.actions = visible
                .is_some_and(|prepared| prepared.verifies)
                .then(|| verifies(s))
                .into_iter()
                .chain([
                    cancel(s),
                    button(
                        s,
                        FINAL,
                        &main,
                        if unassigning {
                            Weight::Danger
                        } else {
                            Weight::Primary
                        },
                        drawn.is_some(),
                        move |s, tx| {
                            if let Some(drawn) = &drawn {
                                review_press(s, drawn, &owner, tx);
                            }
                        },
                    ),
                ])
                .collect();
        }
        let preparing =
            (!resting && visible.is_none() && editor.attempt.is_some() && status.is_none())
                .then_some(rules::PREPARING.to_owned());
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
                .children(status.or(preparing).map(|line| quiet_line(s, line)))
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
                .then_some(rules::WIDER.to_owned());
            let checked = if resting {
                match &editor.change.target {
                    Target::Existing(old) => overview
                        .assignment(&old.key.assignment_id)
                        .and_then(|row| row.checked(clock(s))),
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
                            .chain(status.or(preparing).or(wider).or(checked))
                            .map(|line| quiet_line(s, line)),
                    ),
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
