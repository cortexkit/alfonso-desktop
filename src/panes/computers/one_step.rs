//! The one-step pairing card: a phone or app paired with this computer, or
//! this app itself, is paired with several of this computer's computers at
//! once. The card sits at the top of an opened phone's or app's row, and
//! under the computer list for this app. Its words and steps are core's
//! (`alfonso_core::panes::computers::one_step`); this file draws them and
//! takes the presses, each through the input gate.

use alfonso_core::computer_labels::Called;
use alfonso_core::gate::{Operation, Press};
use alfonso_core::panes::computers::{
    self as computers, DeviceRow,
    one_step::{
        self as rules, Action, Card, Computer, LeftOut, Look, Mark, Offered, Step, Tone, Who,
    },
};
use alfonso_core::wire::{remote_pairing::Class, remote_pairing_batch::Failure};
use rune::{El, TextStyle, Tx, col, row};

use super::{Control, line};
use crate::ui::action::Size;
use crate::ui::scale::{QUESTION, S2, S4, S6, S8, S10, S12};
use crate::{
    holder::pane_key,
    icons::{CIRCLE_ALERT, CIRCLE_CHECK, CIRCLE_DASHED, CLOCK, TRIANGLE_ALERT},
    palette::Palette,
    source::one_step as source,
    state::{App, InWindow, Which},
    ui::{MEDIUM, REGULAR, icon, key_cap},
};

pub(crate) mod scenes;
#[cfg(test)]
tests_in! { computers: mod tests; }
mod this_app;

/// Whose card the batch this app follows belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Owner {
    /// This app, pairing itself.
    ThisApp,
    /// A phone or app paired with this computer, by its fingerprint.
    Device(String),
    /// This app, taken along with the pairing of the two computers. The row
    /// of the other computer shows how it goes, so no card does.
    Together,
}

impl Owner {
    fn id(&self) -> &str {
        match self {
            Self::ThisApp => "this-app",
            Self::Device(fingerprint) => fingerprint,
            Self::Together => "together",
        }
    }
}

/// Where the card is offered, and whose batch the app follows.
pub(crate) struct State {
    pub(crate) offered: Offered,
    pub(crate) owner: Option<Owner>,
    /// A named scene's card, drawn in place of what the app follows.
    pub(crate) story: Option<Story>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            // A test offers the card only where it says so, on every system.
            offered: if cfg!(any(test, feature = "test-support")) {
                Offered::default()
            } else {
                Offered::here(cfg!(target_os = "linux"))
            },
            owner: None,
            story: None,
        }
    }
}

/// One step of a card, for a picture: no batch, no call.
pub(crate) struct Story {
    pub(crate) owner: Owner,
    pub(crate) step: Step,
    pub(crate) computers: Vec<Computer>,
}

/// What one card shows, before it is drawn.
pub(super) struct View<'a> {
    pub(super) owner: Owner,
    pub(super) who: Who<'a>,
    pub(super) step: Step,
    pub(super) computers: Vec<Computer>,
    pub(super) left_out: Vec<LeftOut>,
    pub(super) cancelling: bool,
    pub(super) problem: Option<Failure>,
    /// Why this app's own side couldn't start, in place of `problem`.
    pub(super) words: Option<String>,
}

impl View<'_> {
    /// Whether the card is all the row shows: every step but the resting one.
    pub(super) fn alone(&self) -> bool {
        !matches!(self.step, Step::Rest { .. })
    }

    fn card(&self, here: &str) -> Card {
        let mut card = rules::card(
            here,
            self.who,
            &self.step,
            &self.computers,
            &self.left_out,
            self.cancelling,
            self.problem.as_ref(),
        );
        if let Some(words) = &self.words {
            card.problem = Some(words.clone());
        }
        card
    }
}

/// What one of this computer's computers is called, by its key fingerprint or
/// the start of it.
fn computer_name(s: &App, fingerprint: &str, sent: &str) -> String {
    let matches = |id: &str| id.starts_with(fingerprint) || fingerprint.starts_with(id);
    let names = s.data.computers.names();
    let known = names.iter().find(|(id, _)| matches(id));
    known.map_or_else(
        || {
            let called = names.or_sent(fingerprint, Some(sent));
            called.map_or_else(|| sent.to_owned(), Called::into_label)
        },
        |(_, label)| label.to_owned(),
    )
}

/// The card for a phone's or app's opened row, if it has one.
pub(super) fn device_view<'a>(s: &'a App, device: &'a DeviceRow) -> Option<View<'a>> {
    let held = &s.panes.computers.one_step;
    let owner = Owner::Device(device.fingerprint.clone());
    let who = Who::Device {
        name: &device.spoken_name,
        class: if device.phone {
            Class::Phone
        } else {
            Class::App
        },
    };
    let batch = &s.data.one_step;
    let view = |step, computers| View {
        owner: owner.clone(),
        who,
        step,
        computers,
        left_out: rules::left_out(&s.data.computers, Some(&device.fingerprint)),
        cancelling: matches!(
            batch.cancel(),
            Some((
                _,
                alfonso_core::wire::remote_pairing_batch::WriteStatus::Sending
            ))
        ),
        problem: batch.watch_failure.clone(),
        words: None,
    };
    if let Some(story) = held.story.as_ref().filter(|story| story.owner == owner) {
        return Some(view(story.step.clone(), story.computers.clone()));
    }
    if held.owner.as_ref() == Some(&owner)
        && let Some((step, computers)) = rules::device_view(batch, |fingerprint, sent| {
            computer_name(s, fingerprint, sent)
        })
    {
        return Some(view(step, computers));
    }
    // One batch at a time: another card's batch under way keeps this one
    // from offering a second.
    if !held.offered.devices || (held.owner.is_some() && !batch.ended()) {
        return None;
    }
    let others = rules::others(&s.data.computers, &device.fingerprint);
    let view = view(Step::Rest { others, name: None }, Vec::new());
    (others > 0 || !view.left_out.is_empty()).then_some(view)
}

/// This app's own card under the computer list, if it has one now.
pub(super) fn this_app_card(s: &App, pane: u64) -> Option<View<'_>> {
    this_app::card(s, pane)
}

/// The row's line under the name while the card stands alone: the phone's
/// usual summary, which reads as pairing while the phone works on the list.
pub(super) fn summary(view: &View<'_>, summary: &str) -> String {
    match view.step {
        Step::Accepting | Step::Pairing => match summary.rsplit_once(" · ") {
            Some((kind, _)) => format!("{kind} · Pairing…"),
            None => "Pairing…".into(),
        },
        _ => summary.to_owned(),
    }
}

/// The view of `owner`'s card as it stands, for a press or a key.
fn view_of<'a>(s: &'a App, pane: u64, owner: &Owner, rows: &'a [DeviceRow]) -> Option<View<'a>> {
    match owner {
        Owner::Device(fingerprint) => {
            let device = rows.iter().find(|row| &row.fingerprint == fingerprint)?;
            device_view(s, device)
        }
        Owner::ThisApp => this_app::card(s, pane),
        Owner::Together => None,
    }
}

fn device_rows(s: &App) -> Vec<DeviceRow> {
    let held = &s.data.computers;
    let devices = held
        .inventory
        .as_ref()
        .map_or(&[][..], |i| i.devices.as_slice());
    // One-step pairing cards don't show device versions.
    computers::device_rows(devices, held.names(), None).map_or_else(Vec::new, |d| d.rows)
}

/// The owner of the card a key in `pane` of the window `which` reaches: the
/// opened phone's or app's row, or else this app's own card.
fn keyed_owner(s: &App, which: impl Which, pane: u64) -> Option<Owner> {
    let open = s.windows.get(which).panes.computers.open(pane);
    if let Some(open) = open
        && computers::picked_device(&s.data.computers, Some(open)).is_some()
    {
        return Some(Owner::Device(open.to_owned()));
    }
    open.is_none().then_some(Owner::ThisApp)
}

/// A key on the card: `p` pairs, `c` cancels, Enter puts a finished card
/// away and `r` asks again how a computer ended. False when the card has no
/// such control now.
pub(super) fn key(s: &mut App, pane: u64, key: &str, tx: &mut Tx) -> bool {
    let Some(owner) = keyed_owner(s, tx.window_key(), pane) else {
        return false;
    };
    let rows = device_rows(s);
    let action = {
        let Some(view) = view_of(s, pane, &owner, &rows) else {
            return false;
        };
        let card = view.card(super::local_name(s));
        card.buttons
            .iter()
            .map(|b| b.action.clone())
            .chain(card.rows.iter().filter_map(|r| r.check.clone()))
            .find(|action| action.key() == key)
    };
    let Some(action) = action else {
        return false;
    };
    if !tx.key_repeat() {
        press(s, pane, owner, action, tx);
    }
    true
}

fn control_key(pane: u64, owner: &Owner, action: &Action) -> String {
    let what = match action {
        Action::PairAll => "pair",
        Action::Cancel => "cancel",
        Action::Done => "done",
        Action::Recheck => "recheck",
        Action::Check(_) => "check",
    };
    format!("computers-{pane}-one-step-{}-{what}", owner.id())
}

/// Acts on a press of `action` on `owner`'s card. Opening and cancelling a
/// batch pass the input gate first; the rest send nothing to any computer.
fn press(s: &mut App, pane: u64, owner: Owner, action: Action, tx: &mut Tx) {
    let key = control_key(pane, &owner, &action);
    let input = super::actions::press_kind(s, &key, tx);
    if input == Press::Refused {
        return;
    }
    match action {
        Action::PairAll => {
            let Some((operation, write)) = open(s, &owner) else {
                return;
            };
            if s.allows_press(tx.window_key(), &key, &operation, input) {
                s.panes.computers.one_step.owner = Some(owner);
                source::send(s, write);
            }
        }
        Action::Cancel => {
            let Some(batch_id) = s.data.one_step.batch_id().map(str::to_owned) else {
                return;
            };
            let operation = Operation {
                kind: "callosum.remote_pairing_batch_cancel",
                target: batch_id,
                choice: "Cancel".into(),
            };
            if s.allows_press(tx.window_key(), &key, &operation, input)
                && let Some(write) = s.data.one_step.begin_cancel()
            {
                if owner == Owner::ThisApp {
                    s.panes.computers.account.cancel_batch();
                }
                source::send(s, write);
            }
        }
        Action::Done => {
            source::put_away(&mut s.data);
            if owner == Owner::ThisApp {
                s.panes.computers.account.put_away_batch();
            }
            s.panes.computers.one_step.owner = None;
        }
        Action::Recheck => source::check_again(&mut s.data),
        Action::Check(target) => {
            s.panes.computers.account.check_batch_target(&target);
        }
    }
    s.wake_for_poll();
    crate::ui::focus(tx, pane_key(pane));
}

/// The open a press on the pair button authorizes, and the request it sends.
fn open(
    s: &App,
    owner: &Owner,
) -> Option<(Operation, alfonso_core::wire::remote_pairing_batch::Write)> {
    use alfonso_core::wire::remote_pairing_batch::Write;
    match owner {
        Owner::Device(fingerprint) => {
            let device = device_rows(s)
                .into_iter()
                .find(|row| &row.fingerprint == fingerprint)?;
            let who = Who::Device {
                name: &device.name,
                class: if device.phone {
                    Class::Phone
                } else {
                    Class::App
                },
            };
            Some((
                Operation {
                    kind: "callosum.remote_pairing_batch_open",
                    target: fingerprint.clone(),
                    choice: rules::pair_label(who).into(),
                },
                Write::OpenDevice {
                    device: fingerprint.clone(),
                },
            ))
        }
        Owner::ThisApp => s.panes.computers.account.batch_open(),
        Owner::Together => None,
    }
}

fn tone_ink(tone: Tone, p: &Palette) -> rune::Color {
    match tone {
        Tone::Soft => p.ink_3,
        Tone::Good => p.ok,
        Tone::Danger => p.danger,
        Tone::Warning => p.page_warning,
    }
}

fn mark(mark: Mark, p: &Palette) -> El {
    let (shape, ink) = match mark {
        Mark::Clock => (&CLOCK, p.ink_4),
        Mark::Spinner => (&CIRCLE_DASHED, p.ink_3),
        Mark::Check => (&CIRCLE_CHECK, p.ok),
        Mark::Notice => (&CIRCLE_ALERT, p.ink_3),
        Mark::Alarm => (&TRIANGLE_ALERT, p.danger),
        Mark::Warning => (&TRIANGLE_ALERT, p.warn),
    };
    icon(shape, 14., ink).a11y_hidden()
}

fn button(s: &InWindow, pane: u64, owner: &Owner, label: &str, action: Action, look: Look) -> El {
    let look = match look {
        Look::Primary => Control::Primary,
        Look::Plain => Control::Plain,
    };
    let owner = owner.clone();
    let key = control_key(pane, &owner, &action);
    let busy = label == "Cancelling…";
    let enabled = !(busy || (s.window().gate.looks_only() && sends(&action)));
    super::control_if(label, &look, Size::Form, enabled, &s.palette)
        .key(key)
        .on_press(move |s: &mut App, tx: &mut Tx| press(s, pane, owner.clone(), action.clone(), tx))
}

/// Whether the action sends a request through the input gate.
fn sends(action: &Action) -> bool {
    matches!(action, Action::PairAll | Action::Cancel)
}

fn computer_row(s: &InWindow, pane: u64, owner: &Owner, item: &rules::Row) -> El {
    let p = &s.palette;
    let name = row()
        .min_w(0.)
        .gap(S8)
        .center_y()
        .child(
            line(item.name.clone(), 12.5, MEDIUM, p.ink)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .child(
            rune::text(item.fingerprint.clone())
                .font(TextStyle::new(11.5, REGULAR).mono())
                .color(p.ink_3)
                .nowrap(),
        );
    let words =
        col()
            .min_w(0.)
            .shrink()
            .grow(1.)
            .gap(3.)
            .child(name)
            .children(item.detail.as_ref().map(|(words, tone)| {
                line(words.clone(), 12., REGULAR, detail_ink(*tone, p)).wrap()
            }));
    let state = line(item.state, 12., REGULAR, tone_ink(item.tone, p)).nowrap();
    let label = format!("{}, {}", item.name, item.state);
    // The state stands level with the name, above a reason that wraps.
    list_row(label, mark(item.mark, p)).child(words).child(
        row()
            .gap(S10)
            .items_start()
            .child(row().h(18.).center_y().child(state))
            .children(
                item.check
                    .clone()
                    .map(|check| button(s, pane, owner, "Check again", check, Look::Plain)),
            ),
    )
}

/// A computer that doesn't take part, greyed, with why.
fn left_out_row(words: &str, p: &Palette) -> El {
    let mark = icon(&CIRCLE_ALERT, 14., p.ink_3).a11y_hidden();
    list_row(words.to_owned(), mark).child(
        rune::text(words.to_owned())
            .font(QUESTION)
            .color(p.ink_3)
            .min_w(0.)
            .shrink()
            .grow(1.)
            .wrap_anywhere(),
    )
}

/// The start of a computer's row: its mark, level with the first line of what
/// follows. `label` is what a screen reader calls the row.
fn list_row(label: String, mark: El) -> El {
    row()
        .role("listitem")
        .label(label)
        .w_full()
        .min_w(0.)
        .items_start()
        .gap(S10)
        .px(S12)
        .py(7.)
        .child(row().h(18.).center_y().child(mark))
}

/// A detail line's ink: the secondary ink for a soft line, the tone's own
/// colour otherwise.
fn detail_ink(tone: Tone, p: &Palette) -> rune::Color {
    match tone {
        Tone::Soft => p.ink_2,
        other => tone_ink(other, p),
    }
}

fn alarm(words: &str, p: &Palette) -> El {
    row()
        .role("alert")
        .label(words)
        .w_full()
        .min_w(0.)
        .gap(S8)
        .px(S12)
        .py(S8)
        .radius(8.)
        .fill(p.danger.alpha(0.08))
        .border(1., p.danger.alpha(0.35))
        .border_layout()
        .child(
            row()
                .h(18.)
                .center_y()
                .child(icon(&TRIANGLE_ALERT, 14., p.danger).a11y_hidden()),
        )
        .child(
            line(words, 12.5, REGULAR, p.danger)
                .min_w(0.)
                .shrink()
                .grow(1.)
                .wrap(),
        )
}

/// Draws `view`'s card. `framed` gives it the bordered sheet of a card of its
/// own; under the computer list it is one of the account area's sheets.
pub(super) fn draw(s: &InWindow, pane: u64, view: &View<'_>, framed: bool) -> El {
    let p = &s.palette;
    let card = view.card(super::local_name(s));
    let owner = &view.owner;
    let sheet = if framed {
        col()
            .w_full()
            .min_w(0.)
            .gap(S6)
            .px(14.)
            .py(S12)
            .radius(10.)
            .fill(p.sheet)
            .border(1., p.rule)
            .border_layout()
    } else {
        super::sheet(false, p)
    }
    .key(format!("computers-{pane}-one-step-{}", owner.id()));
    let title = line(card.title.clone(), 13., MEDIUM, p.ink).wrap_anywhere();
    let words = card
        .words
        .clone()
        .map(|words| line(words, 12., REGULAR, p.ink_2).wrap_anywhere());
    let buttons: Vec<El> = card
        .buttons
        .iter()
        .map(|b| {
            row()
                .gap(S8)
                .center_y()
                .child(button(s, pane, owner, b.label, b.action.clone(), b.look))
                .children(b.chip.then(|| key_cap(b.action.key(), p)))
        })
        .collect();
    let listed = !card.rows.is_empty() || !card.left_out.is_empty();
    if !listed && card.alarms.is_empty() && card.note.is_none() {
        // The resting card: its words, with the button beside them, or
        // under them in a narrow pane.
        let text = col()
            .min_w(0.)
            .shrink()
            .gap(S2)
            .child(title)
            .children(words);
        return if super::narrow(s, pane) {
            sheet.child(
                col()
                    .min_w(0.)
                    .items_start()
                    .gap(S10)
                    .child(text)
                    .children(buttons),
            )
        } else {
            sheet.child(
                row()
                    .min_w(0.)
                    .center_y()
                    .gap(S12)
                    .child(text.grow(1.))
                    .children(buttons),
            )
        };
    }
    let list = listed.then(|| {
        col()
            .role("list")
            .label("Your computers")
            .w_full()
            .min_w(0.)
            .py(S4)
            .radius(8.)
            .fill(p.sheet_2)
            .children(
                card.rows
                    .iter()
                    .map(|item| computer_row(s, pane, owner, item)),
            )
            .children(card.left_out.iter().map(|words| left_out_row(words, p)))
    });
    sheet
        .gap(S8)
        .child(col().min_w(0.).gap(S2).child(title).children(words))
        .children(card.alarms.iter().map(|words| alarm(words, p)))
        .children(list)
        .children(
            card.note
                .clone()
                .map(|note| line(note, 12., REGULAR, p.ink_3).wrap_anywhere()),
        )
        .children(
            card.problem
                .clone()
                .map(|problem| line(problem, 12., REGULAR, p.danger).wrap_anywhere()),
        )
        .children(
            (!buttons.is_empty()).then(|| row().min_w(0.).gap(S8).center_y().children(buttons)),
        )
}
