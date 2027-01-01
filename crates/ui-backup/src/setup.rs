//! The card that turns on backup, either alone on the page for this computer
//! or in a dialog for a paired one. What it says and offers is core's
//! (`alfonso_core::panes::backup::setup`, and `attempt` for a press's call);
//! `source::backup` sends it. Turning on, joining and Cancel each pass the
//! input gate for the computer the card is about; the other buttons only open
//! what the app already has.

use alfonso_core::panes::backup::attempt::{Press, Standing};
use alfonso_core::panes::backup::setup::{self as rules, Body, Button, Card, Limit, Start};
use alfonso_core::panes::backup::{self as base, ComputerRow, Tone};
use alfonso_core::panes::computer_check;
use alfonso_core::wire::backup::{self as wire, THIS_COMPUTER};
use rune::{Color, El, Tx, col, el, row, text};

use super::{cannot_ask, draw, own, own_mut};
use alfonso_desktop::area::{self, AreaDialog, Computers, DialogKey, Go, Kind, Recovery};
use alfonso_desktop::dialog::forms::OnClosing;
use alfonso_desktop::dialog::one_holder::{By, Held};
use alfonso_desktop::dialog::{BODY_TAB, Dialog, Drawing, Foot, Frame, Ground, Head, foot_action};
use alfonso_desktop::panes::document;
use alfonso_desktop::source::backup::{self as source, Peer};
use alfonso_desktop::state::{App, InWindow};
use alfonso_desktop::ui::action::{Size, Weight};
use alfonso_desktop::ui::kit::{self, Choice as Segment};
use alfonso_desktop::ui::scale::{
    BODY, CODE, HEADING, RADIUS_CONTROL, S4, S8, S12, S16, TEXT, TITLE,
};

pub(super) use rules::State as Status;

const WIDTH: f32 = 560.;
const PICKER: &str = "backup-setup-storage";
const COPY_COMMAND: &str = "button:setup-copy-command";

#[derive(Default)]
pub(super) struct Choice {
    pub(super) limit: Limit,
    pub(super) unknown_computer: bool,
}

/// The dialog for a paired computer. It keeps only which one: what it shows
/// is what that computer's Backup and Restore last said.
pub struct Opened {
    computer: String,
    name: String,
    pub(crate) return_focus: String,
}

/// The computer a card is about, and how turning on backup stands there.
#[derive(Clone, Copy)]
struct About<'a> {
    /// A paired computer's fingerprint; none for this one.
    computer: Option<&'a str>,
    name: &'a str,
    standing: &'a Standing,
}

impl<'a> About<'a> {
    fn here(s: &'a App) -> Self {
        Self {
            computer: None,
            name: "",
            standing: &s.data.backup.setup,
        }
    }

    fn there(s: &'a App, computer: &'a str) -> Option<Self> {
        let peer = s.data.backup.peers.get(computer)?;
        Some(Self {
            computer: Some(computer),
            name: peer_name(s, computer, peer),
            standing: &peer.standing,
        })
    }

    /// What this computer's backup setup can offer now.
    fn face(&self, s: &App) -> Option<Card> {
        rules::card(
            &rules::labelled(self.standing.setup()?, &s.data.machines()),
            rules::Known {
                prompt: s.data.operator_prompt(),
                local_key: if self.computer.is_none() {
                    super::recovery::local_key(s)
                } else {
                    Default::default()
                },
                ..self.standing.known_at(alfonso_desktop::gate::now(s))
            },
            self.computer.is_none(),
            self.name,
            s.shown_now(),
            s.zone(),
        )
    }

    fn line_words(&self) -> Option<(String, Tone)> {
        let name = self.computer.map(|_| self.name);
        self.standing.line(name)
    }

    /// Why the last press changed nothing, or that its answer was lost.
    fn line(&self, s: &App) -> Option<El> {
        self.line_words()
            .map(|(words, tone)| message(s, words, tone).test_id("setup-line"))
    }
}

fn peer_name<'a>(s: &'a App, computer: &str, peer: &'a Peer) -> &'a str {
    s.data
        .computer_names()
        .label(computer)
        .unwrap_or(&peer.name)
}

pub(super) fn local_face(s: &App) -> Option<Card> {
    enrollment(s).or_else(|| local_setup(s).and_then(|_| About::here(s).face(s)))
}

pub(super) fn local_card(s: &InWindow, pane: u64) -> Option<El> {
    let about = About::here(s);
    let face = local_face(s)?;
    // The `copied` card draws its own buttons and line inside `body`, so
    // that its paired dialog and this page draw it the same way.
    let copied = matches!(face.body, Body::Copied(_));
    let controls: Vec<El> = if copied {
        Vec::new()
    } else {
        face.buttons
            .iter()
            .copied()
            .filter(|&b| b != Button::UnknownComputer)
            .map(|button| command(s, button, about))
            .collect()
    };
    let report = report(s, &face, false);
    Some(
        draw::card("backup-setup")
            .key(format!("backup-{pane}-setup"))
            .max_w(WIDTH)
            .gap(S12)
            .child(
                text(&face.title)
                    .font(HEADING)
                    .color(s.palette.ink)
                    .role("heading")
                    .wrap(),
            )
            .child(body(s, &face, false, about))
            .children(report)
            .children(helper(s, &face))
            .children((!copied).then(|| waiting(s, &face)).flatten())
            .children((!controls.is_empty()).then(|| row().gap(S8).children(controls)))
            .children((!copied).then(|| about.line(s)).flatten())
            .children(recovery_note(s, &face))
            .children(
                (!matches!(face.body, Body::Enrollment(_)))
                    .then(|| super::recovery::setup_warning(s, pane))
                    .flatten(),
            )
            .children(disclosure(s, &face, false, about)),
    )
}

fn has_backups(s: &App) -> bool {
    let held = &s.data.backup;
    held.overview
        .as_ref()
        .is_some_and(|overview| overview.last_backup_at.is_some())
        || held
            .points
            .as_ref()
            .is_some_and(|points| !points.is_empty())
}

pub(super) fn enrollment(s: &App) -> Option<Card> {
    let held = &s.data.backup;
    if held.points.is_none() && held.points_failure.is_none() {
        return None;
    }
    rules::enrollment(held.overview.as_ref()?.setup.as_ref()?, has_backups(s))
}

/// The setup that is still open on this computer. What stands before the
/// first backup waits until the restore points have said that there is none:
/// by an empty list, or because this computer isn't in a backup yet.
pub(super) fn local_setup(s: &App) -> Option<&wire::setup::Setup> {
    let held = &s.data.backup;
    let none_yet = !has_backups(s) && (held.points.is_some() || held.not_in_backup);
    held.setup
        .unfinished()
        .filter(|setup| !setup.state.before_the_first() || none_yet)
}

/// What a computer's row in the Computers card has about turning on backup.
pub(super) struct Other {
    computer: String,
    name: String,
    line: &'static str,
    /// The row has a button of its own; else the row itself opens the
    /// dialog. Neither while the computer can't be reached.
    button: bool,
    opens: bool,
}

/// The rows of the Computers card, each with what it has about turning on
/// backup there: the account's backed-up computers first, then the paired
/// ones that aren't among them yet. A paired computer is found among the
/// backed-up ones by its fingerprint or fleet id, never by its name.
pub(super) fn computer_rows(s: &App) -> Vec<(ComputerRow, Option<Other>)> {
    let held = &s.data.backup;
    let listed = super::computers(s).unwrap_or_default();
    // One that was removed can still be paired. Its row is about its restore
    // points; that backup can be turned on there again stands on a row of the
    // paired computer, as for one that was never in the backup.
    let member = |computer: &&wire::Computer| !computer.only_points_left();
    let computer_of = |row: &ComputerRow| {
        (listed.iter().filter(member))
            .find(|computer| computer.computer == row.id && !computer.this_computer)
    };
    let stands_for = |listed: &wire::Computer, fingerprint: &str, peer: &Peer| {
        listed.fingerprint.as_deref().map_or_else(
            || listed.machine.is_some() && listed.machine == peer.machine,
            |id| id == fingerprint,
        )
    };
    let mut rows: Vec<_> = base::computer_rows(&listed, s.shown_now(), s.zone())
        .into_iter()
        .map(|mut row| {
            let other = computer_of(&row)
                .and_then(|listed| {
                    held.peers
                        .iter()
                        .find(|(id, peer)| stands_for(listed, id, peer))
                })
                .and_then(|(computer, peer)| other(s, computer, peer))
                .filter(|_| !row.finish_removal);
            if let Some(other) = &other {
                row.line = other.line.into();
            }
            (row, other)
        })
        .collect();
    let missing = held.peers.iter().filter(|(id, peer)| {
        !listed
            .iter()
            .filter(member)
            .any(|computer| stands_for(computer, id, peer))
    });
    rows.extend(missing.filter_map(|(computer, peer)| {
        let other = other(s, computer, peer)?;
        let row = ComputerRow {
            id: computer.clone(),
            name: other.name.clone(),
            here: false,
            line: other.line.into(),
            finish_removal: false,
        };
        Some((row, Some(other)))
    }));
    rows
}

fn other(s: &App, computer: &str, peer: &Peer) -> Option<Other> {
    let (line, button) = rules::row_words(peer.standing.unfinished()?);
    Some(Other {
        computer: computer.to_owned(),
        name: peer_name(s, computer, peer).to_owned(),
        line: if peer.reachable {
            line
        } else {
            rules::ROW_UNREACHABLE
        },
        button: button && peer.reachable,
        opens: !button && peer.reachable,
    })
}

/// The row's own button, for a computer whose backup is off.
pub(super) fn other_button(s: &App, pane: u64, other: &Other) -> Option<El> {
    if !other.button {
        return None;
    }
    let (id, name) = (other.computer.clone(), other.name.clone());
    Some(
        draw::command(
            s,
            rules::TURN_ON_OTHER,
            Weight::Plain,
            Size::Compact,
            true,
            move |s, tx| open(s, pane, &id, &name, tx),
        )
        .key(other_key(pane, &other.computer))
        .label(format!(
            "{} {}",
            rules::TURN_ON_OTHER,
            alfonso_desktop::ui::computer_spoken(s, &other.name)
        ))
        .test_id("button:setup-other"),
    )
}

/// Makes the whole row open the dialog, where it has no button.
pub(super) fn opening(row: El, pane: u64, other: Option<&Other>) -> El {
    let Some(other) = other.filter(|other| other.opens) else {
        return row;
    };
    let (id, name) = (other.computer.clone(), other.name.clone());
    alfonso_desktop::ui::pressable(
        row.key(other_key(pane, &other.computer))
            .test_id("row:setup-other")
            .role("button")
            .focusable(true)
            .cursor(rune::Cursor::Pointer),
        move |s, tx| open(s, pane, &id, &name, tx),
    )
}

/// Opens the dialog for the paired computer `id` while backup isn't on
/// there, or brings the window forward that shows it.
fn open(s: &mut App, pane: u64, id: &str, name: &str, tx: &mut Tx) {
    if About::there(s, id).is_none_or(|about| about.standing.unfinished().is_none()) {
        return;
    }
    let opened = Opened {
        computer: id.to_owned(),
        name: name.to_owned(),
        return_focus: other_key(pane, id),
    };
    s.open_dialog_by(Dialog::Of(Box::new(opened)), By::Press(tx));
    tx.instant();
}

fn other_key(pane: u64, id: &str) -> String {
    format!("backup-{pane}-setup-other-{id}")
}

impl Opened {
    pub(super) fn sample(pane: u64, computer: String, name: String) -> Self {
        Self {
            return_focus: other_key(pane, &computer),
            computer,
            name,
        }
    }
}

impl AreaDialog for Opened {
    fn draw(&self, s: &InWindow, _: [f32; 2]) -> Drawing {
        dialog(s, self).into()
    }

    fn on_key(&self) -> Option<DialogKey> {
        None
    }

    fn kind(&self) -> Kind {
        Kind::Form
    }

    // What the person picked on the card stays in the window's own state.
    fn on_closing(&self, _: &App) -> OnClosing {
        OnClosing::Keeps
    }

    fn in_front(&self, _: &App) -> bool {
        false
    }

    fn held(&self) -> Option<Held> {
        Some(Held::BackupSetup(self.computer.clone()))
    }

    fn return_focus(&self, _: &App) -> Option<String> {
        Some(self.return_focus.clone())
    }

    // Without its computer it stays, and says that it can't be reached.
    fn gone(&self, _: &App) -> bool {
        false
    }

    fn document(&self) -> Option<&document::Opened> {
        None
    }
}

fn line(words: impl Into<String>, ink: Color) -> El {
    text(words.into())
        .font(BODY)
        .color(ink)
        .w_full()
        .min_w(0.)
        .wrap()
        .wrap_anywhere()
}

fn message(s: &App, words: impl Into<String>, tone: Tone) -> El {
    line(
        words,
        match tone {
            Tone::Danger => s.palette.danger,
            Tone::Ok => s.palette.ink_2,
            Tone::Warn | Tone::Quiet => s.palette.ink_3,
        },
    )
    .role("status")
}

fn body(s: &InWindow, face: &Card, dialog: bool, about: About) -> El {
    let p = &s.palette;
    let section = || col().w_full().min_w(0.).gap(S8);
    let heading = |words: &str| text(words).font(TITLE).color(p.ink).role("heading").wrap();
    let state = match &face.body {
        Body::Enrollment(words) => {
            if *words != rules::NEEDS_ACCOUNT {
                return line(*words, p.ink_2);
            }
            let info = alfonso_desktop::ui::more_info::Info {
                id: "backup-enrollment-about".into(),
                label: "About cloud backup",
                paragraphs: vec![rules::ENROLLMENT_DETAILS.into()],
            };
            let summary = text(*words)
                .font(BODY)
                .color(p.ink_2)
                .min_w(0.)
                .shrink()
                .wrap()
                .key(info.line_key());
            return info.summary(s, row().min_w(0.).child(summary), 18.);
        }
        Body::Storage { note } => section()
            .child(
                col()
                    .gap(S8)
                    .child(text(rules::STORAGE_LIMIT).font(TITLE).color(p.ink))
                    .child(storage_choice(s, dialog)),
            )
            .child(line(rules::AT_LIMIT, p.ink_3))
            .children(note.map(|(words, tone)| {
                last_try(s, about, Button::TurnOn, words, |words| {
                    message(s, words, tone)
                })
            })),
        Body::Waiting {
            heading: title,
            line: words,
            until,
        } => section()
            .child(heading(title))
            .child(line(words, p.ink_2))
            .children(until.as_ref().map(|until| line(until, p.ink_3))),
        Body::Running {
            heading: title,
            line: words,
        } => section()
            .child(
                row()
                    .gap(S8)
                    .center_y()
                    .role("status")
                    .child(
                        alfonso_desktop::ui::icon(
                            &alfonso_desktop::icons::LOADER_CIRCLE,
                            S16,
                            p.ink_3,
                        )
                        .a11y_hidden(),
                    )
                    .child(heading(title)),
            )
            .child(line(words, p.ink_2)),
        Body::Approval(approval) => section()
            .children(approval.paragraphs.iter().map(|words| line(words, p.ink_2)))
            .children(approval.detail.as_ref().map(|words| line(words, p.ink_3)))
            .children(
                approval
                    .failure
                    .as_ref()
                    .map(|words| join_failure(s, words)),
            ),
        Body::Looking { first, failure } => section()
            .child(line(first, p.ink_2))
            .child(message(s, rules::LOOKING, Tone::Quiet))
            .children(failure.as_ref().map(|words| join_failure(s, words))),
        Body::Message(words, tone) => message(s, words, *tone),
        Body::Copied(copied) => return copied_card(s, face, copied, dialog, about),
    };
    let info = alfonso_desktop::ui::more_info::Info {
        id: format!("backup-setup-{}-about", about.computer.unwrap_or("here")),
        label: "About Backup & Restore",
        paragraphs: rules::INTRO_DETAILS
            .iter()
            .map(|words| (*words).to_owned())
            .collect(),
    };
    let summary = text(rules::INTRO[0])
        .font(BODY)
        .color(p.ink_2)
        .min_w(0.)
        .shrink()
        .wrap()
        .key(info.line_key());
    let intro = section()
        .child(info.summary(s, row().min_w(0.).child(summary), 18.))
        .child(line(rules::INTRO[1], p.ink_2));
    col()
        .w_full()
        .min_w(0.)
        .gap(S12)
        .child(intro)
        .children(
            (!matches!(face.body, Body::Storage { .. }))
                .then(|| el().w_full().h(1.).fill(p.rule).a11y_hidden()),
        )
        .child(state)
}

/// Why the last try ended, `words`, drawn by `say`. Where this computer
/// couldn't ask the person, Set up… stands under it, and `button` is the one
/// to press again then. What a paired computer can't ask isn't set up here.
fn last_try(
    s: &App,
    about: About,
    button: Button,
    words: &str,
    say: impl FnOnce(&str) -> El,
) -> El {
    let couldnt = about.computer.is_none() && about.standing.could_not_ask();
    cannot_ask::refusal(s, id(button), words, couldnt, say)
}

fn join_failure(s: &App, words: &str) -> El {
    message(s, words, Tone::Quiet).test_id("setup-join-failure")
}

/// A `copied` card's body: no intro or rule above its own words. The button
/// row keeps the standard mark that pressing asks "Verify it's you" beside
/// it, with that mark also in the button's spoken label.
fn copied_card(
    s: &InWindow,
    face: &Card,
    copied: &rules::Copied,
    dialog: bool,
    about: About,
) -> El {
    let p = &s.palette;
    let mut words = col().w_full().min_w(0.).gap(S8);
    if let Some(heading) = copied.heading {
        words = words.child(
            text(heading)
                .font(TITLE)
                .color(p.ink)
                .role("heading")
                .wrap(),
        );
    }
    words = words.child(line(&copied.paragraph, p.ink_2));

    let mut controls = row().min_w(0.).gap(S8).center_y();
    let has_buttons = copied.in_button_place.is_none() && !face.buttons.is_empty();
    let has_in_place = copied.in_button_place.is_some();
    if let Some(in_place) = &copied.in_button_place {
        controls = controls.child(line(in_place, p.ink_2).test_id("setup-copied-elsewhere"));
    } else {
        for &button in face.buttons {
            let command = command(s, button, about);
            let command = if dialog {
                command.tab_index(BODY_TAB)
            } else {
                command
            };
            controls = controls.child(command);
            if button == Button::OwnBackup {
                controls = controls.child(check_badge(s));
            }
        }
    }

    let pressed = about.line_words().map(|(words, _)| words);
    let of_the_press = pressed.is_some();
    let note = pressed.or_else(|| copied.note.clone());
    // One fixed line slot under the button on this computer's card, even
    // while there is nothing to say: when the 30 seconds after a "no" end,
    // neither the button nor the card's height moves.
    let note_slot = || {
        let slot = |words: &str| {
            text(words.to_owned())
                .font(BODY)
                .color(p.ink_3)
                .w_full()
                .min_w(0.)
                .min_h(BODY.line_px())
                .wrap()
                .wrap_anywhere()
                .role("status")
                .test_id("setup-line")
        };
        let words = note.as_deref().unwrap_or_default();
        if of_the_press {
            slot(words)
        } else {
            last_try(s, about, Button::OwnBackup, words, slot)
        }
    };

    let mut out = col().w_full().min_w(0.).gap(S12).child(words);
    if has_buttons || has_in_place {
        out = out.children(waiting(s, face)).child(controls);
    }
    if about.computer.is_none() || note.is_some() {
        out = out.child(note_slot());
    }
    out
}

fn check_badge(s: &App) -> El {
    row()
        .gap(S4)
        .center_y()
        .a11y_hidden()
        .children(computer_check::badge_has_fingerprint().then(|| {
            alfonso_desktop::ui::icon(&alfonso_desktop::icons::FINGERPRINT, S16, s.palette.ink_3)
        }))
        .child(
            text(computer_check::badge())
                .font(TEXT)
                .color(s.palette.ink_3)
                .nowrap(),
        )
        .test_id("setup-verify-badge")
}

/// The command that reports a failure nobody can mend on this page, with a
/// button that copies it. It runs nothing.
fn report(s: &InWindow, face: &Card, dialog: bool) -> Option<El> {
    let Body::Approval(approval) = &face.body else {
        return None;
    };
    let words = approval.command?;
    let p = &s.palette;
    let copy = draw::command(
        s,
        "Copy",
        Weight::Plain,
        Size::Compact,
        true,
        move |s, tx| {
            if !tx.key_repeat() {
                alfonso_desktop::panes::document::copy_text(s, words.to_owned(), tx);
            }
        },
    )
    .label("Copy command")
    .key(COPY_COMMAND)
    .test_id(COPY_COMMAND);
    Some(
        row()
            .min_w(0.)
            .gap(S8)
            .center_y()
            .child(
                row()
                    .min_w(0.)
                    .shrink()
                    .px(S8)
                    .py(S4)
                    .radius(RADIUS_CONTROL)
                    .fill(p.sheet_2)
                    .border(1., p.rule)
                    .border_layout()
                    .child(
                        text(words)
                            .font(CODE)
                            .color(p.ink)
                            .min_w(0.)
                            .shrink()
                            .wrap_anywhere()
                            .selectable(!s.window().looks_only()),
                    ),
            )
            .child(if dialog {
                copy.tab_index(BODY_TAB)
            } else {
                copy
            }),
    )
}

/// Right above the button: which computer a press asks.
fn helper(s: &InWindow, face: &Card) -> Option<El> {
    let Body::Approval(approval) = &face.body else {
        return None;
    };
    approval
        .helper
        .as_ref()
        .map(|words| line(words, s.palette.ink_2).test_id("setup-helper"))
}

/// Right above the button that brings the computer back: what becomes of the
/// backups that still wait on it.
fn waiting(s: &InWindow, face: &Card) -> Option<El> {
    let words = face.waiting.as_ref()?;
    Some(line(words, s.palette.ink_3).test_id("setup-waiting-backups"))
}

fn storage_choice(s: &InWindow, dialog: bool) -> El {
    let picked = own(s, s.id()).setup_choice.limit;
    let offered: Vec<_> = Limit::ALL
        .into_iter()
        .filter(|&limit| limit_allowed(s, limit.bytes()))
        .collect();
    if let Some(maximum) = super::account_maximum(s).filter(|_| offered.is_empty()) {
        return line(
            alfonso_core::panes::backup::limit::account_ceiling(maximum),
            s.palette.ink_3,
        );
    }
    let choices: Vec<_> = offered
        .iter()
        .map(|limit| Segment::text(limit.label()))
        .collect();
    let choice = kit::choice(
        s,
        PICKER.to_owned(),
        rules::STORAGE_LIMIT,
        &choices,
        offered.iter().position(|&limit| limit == picked),
        move |s, at, tx| {
            let window = tx.window_key();
            if let Some(&next) = offered.get(at)
                && limit_allowed(s, next.bytes())
                && own(s, window).setup_choice.limit != next
            {
                own_mut(s, window).setup_choice.limit = next;
            }
        },
    )
    .test_id("setup-storage-choice");
    row().child(if dialog {
        choice.tab_index(BODY_TAB)
    } else {
        choice
    })
}

fn limit_allowed(s: &App, bytes: u64) -> bool {
    super::account_maximum(s).is_none_or(|maximum| bytes <= maximum)
}

fn disclosure(s: &InWindow, face: &Card, dialog: bool, about: About) -> Option<El> {
    let button = Button::UnknownComputer;
    if !face.buttons.contains(&button) {
        return None;
    }
    let open = own(s, s.id()).setup_choice.unknown_computer;
    let control = command(s, button, about).expanded(open);
    let control = if dialog {
        control.tab_index(BODY_TAB)
    } else {
        control
    };
    Some(
        col()
            .w_full()
            .min_w(0.)
            .gap(S8)
            .child(row().child(control))
            .children(open.then(|| {
                message(s, rules::UNKNOWN_COMPUTER_NOTE, Tone::Danger)
                    .test_id("setup-unknown-computer-note")
            })),
    )
}

fn recovery_note(s: &InWindow, face: &Card) -> Option<El> {
    let Body::Approval(approval) = &face.body else {
        return None;
    };
    approval
        .recovery_note
        .as_ref()
        .map(|words| line(words, s.palette.ink_3).test_id("setup-recovery-key-note"))
}

/// Whether `button` acts now: not while a call is out, except the ones that
/// only show something. One that asks another computer waits, too, until
/// engram's own list says that this computer is ready.
fn enabled(button: Button, standing: &Standing, now: std::time::Instant) -> bool {
    match button {
        Button::UnknownComputer | Button::Done => true,
        Button::UseBackups | Button::AskAgain => {
            standing.can_press_at(now) && standing.helper().is_some()
        }
        _ => standing.can_press_at(now),
    }
}

fn command(s: &InWindow, button: Button, about: About) -> El {
    let computer = about.computer.map(str::to_owned);
    let helper = about.standing.helper().map(str::to_owned);
    let label = about.standing.label(button);
    let spoken = if button == Button::OwnBackup {
        format!(
            "{label}, {}",
            computer_check::badge_spoken(computer_check::badge())
        )
    } else {
        label.clone()
    };
    draw::command(
        s,
        &label,
        weight(button),
        Size::Form,
        enabled(button, about.standing, alfonso_desktop::gate::now(s))
            && (button != Button::TurnOn
                || limit_allowed(s, own(s, s.id()).setup_choice.limit.bytes())),
        move |s, tx| pressed(s, button, computer.as_deref(), helper.as_deref(), tx),
    )
    .label(spoken)
    .key(id(button))
    .test_id(id(button))
}

fn weight(button: Button) -> Weight {
    match button {
        Button::Cancel | Button::UnknownComputer | Button::UseRecoveryKey => Weight::Plain,
        _ => Weight::Primary,
    }
}

fn id(button: Button) -> &'static str {
    match button {
        Button::TurnOn => "button:setup-turn-on",
        Button::UseBackups => "button:setup-use-backups",
        Button::AskAgain => "button:setup-ask-again",
        Button::Pair => "button:setup-pair",
        Button::Cancel => "button:setup-cancel",
        Button::TryAgain => "button:setup-retry",
        Button::SignIn => "button:setup-sign-in",
        Button::CreateRecoveryKey => "button:setup-create-key",
        Button::UseRecoveryKey => "button:setup-use-key",
        Button::UnknownComputer => "button:setup-unknown-computer",
        Button::Done => "button:setup-done",
        Button::OwnBackup => "button:setup-own-backup",
    }
}

/// A press of `button` on the card about `computer`, a paired one's
/// fingerprint or none for this one. `helper` is the computer the card said
/// it would ask when the button was drawn.
fn pressed(s: &mut App, button: Button, computer: Option<&str>, helper: Option<&str>, tx: &mut Tx) {
    match button {
        Button::TurnOn
        | Button::TryAgain
        | Button::UseBackups
        | Button::AskAgain
        | Button::OwnBackup
        | Button::Cancel => {
            send(s, button, computer, helper, tx);
        }
        // It shows the ways to sign in; the person picks one there.
        Button::SignIn => area::go(
            s,
            Go::Computers {
                on: Computers::Account,
            },
            tx,
        ),
        Button::CreateRecoveryKey => area::go(
            s,
            Go::Recovery {
                on: Recovery::NewKeyHere,
            },
            tx,
        ),
        Button::Pair => pair(s, tx),
        // The card never offers it while the app can't open backups with
        // the recovery key.
        Button::UseRecoveryKey => {}
        Button::UnknownComputer => toggle_unknown_computer(s, tx),
        Button::Done => alfonso_desktop::dialog::close(s, tx),
    }
}

/// Sends what `button` starts or stops, once, if the card still offers it,
/// no call is out, and the input gate lets the press through for exactly this
/// computer and the limit or the other computer shown. A list that changed
/// under the pointer never makes the press ask a computer the card didn't name.
fn send(s: &mut App, button: Button, computer: Option<&str>, helper: Option<&str>, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let about = match computer {
        None => Some(About::here(s)),
        Some(computer) => About::there(s, computer),
    };
    let Some((about, face)) = about.and_then(|about| Some((about, about.face(s)?))) else {
        return;
    };
    if !face.buttons.contains(&button)
        || !enabled(button, about.standing, alfonso_desktop::gate::now(s))
    {
        return;
    }
    let limit = own(s, window).setup_choice.limit.bytes();
    let press = match button {
        Button::UseBackups | Button::AskAgain => {
            let Some(asked) = about
                .standing
                .helper()
                .filter(|&asked| Some(asked) == helper)
            else {
                return;
            };
            Press::Start(Start::Join {
                computer: asked.to_owned(),
            })
        }
        Button::OwnBackup => Press::Start(Start::Own),
        Button::Cancel => Press::Cancel,
        // A failed try shows no limit to choose, so trying again asks for
        // the one it had.
        Button::TryAgain => Press::Start(Start::TurnOn {
            quota_bytes: about
                .standing
                .setup()
                .and_then(|setup| setup.quota_bytes)
                .unwrap_or(limit),
        }),
        _ => Press::Start(Start::TurnOn { quota_bytes: limit }),
    };
    if let Press::Start(Start::TurnOn { quota_bytes }) = press
        && !limit_allowed(s, quota_bytes)
    {
        return;
    }
    let operation = press.clone().operation(computer.unwrap_or(THIS_COMPUTER));
    if !source::can_reach(s, computer) || !s.allows(id(button), &operation, tx) {
        return;
    }
    source::setup_press(s, computer.map(str::to_owned), press);
}

fn toggle_unknown_computer(s: &mut App, tx: &mut Tx) {
    let window = tx.window_key();
    let open = own(s, window).setup_choice.unknown_computer;
    own_mut(s, window).setup_choice.unknown_computer = !open;
}

/// A press of Turn on backup handled in the window `tx` runs in, whatever
/// that window has drawn.
#[cfg(test)]
pub(super) fn press_turn_on(s: &mut App, tx: &mut Tx) {
    pressed(s, Button::TurnOn, None, None, tx);
}

/// Shows Computers, on the row of the computer the backups are from, where its
/// own Pair button stands. An older engram doesn't say which one that is: then
/// it is the row with its name, if there's just one. This only picks a row to
/// show: nothing is paired until the person presses there and compares the code.
fn pair(s: &mut App, tx: &mut Tx) {
    let setup = s.data.backup.setup.setup();
    let first = setup.and_then(|setup| setup.first_computer.clone());
    let row = first.and_then(|first| {
        let list = s.data.computers.read.as_ref()?.as_ref().ok()?;
        let name = first.name.filter(|_| first.fingerprint.is_none());
        let mut named = list.devices.iter().filter(|device| {
            (Some(&device.name) == name.as_ref()
                || Some(&device.fingerprint) == first.fingerprint.as_ref())
                && device.state != "unavailable"
        });
        let only = named.next()?;
        named.next().is_none().then(|| only.fingerprint.clone())
    });
    let on = row.map_or(Computers::List, Computers::Computer);
    area::go(s, Go::Computers { on }, tx);
}

fn dialog(s: &InWindow, opened: &Opened) -> Frame {
    let gone = Standing::default();
    let there = s.data.backup.peers.get(&opened.computer);
    let about = About::there(s, &opened.computer).unwrap_or(About {
        computer: Some(&opened.computer),
        name: &opened.name,
        standing: &gone,
    });
    let reachable = there.is_some_and(|peer| peer.reachable) && about.standing.setup().is_some();
    let face = if reachable {
        about.face(s).unwrap_or_else(|| rules::finished(about.name))
    } else {
        rules::unreachable(about.name)
    };
    let is_copied = matches!(face.body, Body::Copied(_));
    let approval = matches!(&face.body, Body::Approval(_));
    let report = report(s, &face, true);
    let mut foot = Foot::new([]);
    // Joining has a caution that belongs below its buttons. The shared footer
    // only has room beside them, so these buttons stay with the card's words.
    if !approval && !is_copied {
        for button in face
            .buttons
            .iter()
            .copied()
            .filter(|&b| b != Button::UnknownComputer)
        {
            let computer = opened.computer.clone();
            let pending = button == Button::TurnOn && about.standing.starting_backup();
            let label = if pending {
                button.label()
            } else {
                about.standing.label(button)
            };
            let enabled = enabled(button, about.standing, alfonso_desktop::gate::now(s));
            let weight = if enabled || pending {
                weight(button)
            } else {
                Weight::Preparing
            };
            foot.actions
                .push(foot_action(s, id(button), &label, weight).bind(|control| {
                    let control = control
                        .test_id(id(button))
                        .focusable(enabled || pending)
                        .disabled(!enabled && !pending)
                        .tab_index(BODY_TAB);
                    let control = if button == Button::TurnOn {
                        control.focus_on_press()
                    } else {
                        control
                    };
                    if pending {
                        return alfonso_desktop::ui::action::dim_waiting(control);
                    }
                    if !enabled {
                        return control;
                    }
                    control
                        .cursor(rune::Cursor::Pointer)
                        .press_on_return()
                        .on_press(move |s: &mut App, tx: &mut Tx| {
                            pressed(s, button, Some(&computer), None, tx)
                        })
                }));
        }
    }
    let mut head = Head::new(s, &face.title);
    head.close_on_return = true;
    Frame {
        width: WIDTH,
        label: face.title.clone(),
        ground: Ground::Flat(s.palette.sheet),
        focus_surface: false,
        scroll: true,
        head,
        body: col()
            .test_id("setup-dialog-body")
            .w_full()
            .min_w(0.)
            .gap(S12)
            .px(S16)
            .py(S16)
            .child(body(s, &face, true, about))
            .children(report)
            .children(helper(s, &face))
            .children((!is_copied).then(|| waiting(s, &face)).flatten())
            .children(approval.then(|| {
                row().gap(S8).children(
                    face.buttons
                        .iter()
                        .copied()
                        .filter(|&b| b != Button::UnknownComputer)
                        .map(|button| command(s, button, about).tab_index(BODY_TAB)),
                )
            }))
            .children((reachable && !is_copied).then(|| about.line(s)).flatten())
            .children(recovery_note(s, &face))
            .children(disclosure(s, &face, true, about)),
        foot,
    }
}
