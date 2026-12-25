//! "Choose a version of …": the dialog that keeps one value of a key, a
//! sign-in or a secret whose name the person's computers saved with
//! different values. The rules (what it shows, when the choice resets, the
//! exact set Keep sends) are core's (`alfonso_core::sign_ins::versions`);
//! the chooser itself lives in the vault's state, so this dialog only names
//! which of the two lists it is for. Opening it and choosing send nothing.
//! Only Keep's own press sends, once, through the input gate.

use std::collections::HashMap;

use alfonso_core::sign_ins::versions::{self as rules, Chooser, Face};
use rune::{Cursor, El, Key, KeyEvent, Mods, Span, Tx, col, el, row, text};

use super::actions;
use crate::dialog::{BODY_TAB, Dialog, Foot, FootAction, Frame, Ground, Head};
use crate::icons;
use crate::state::{App, InWindow};
use crate::ui::action::{self, Size, Weight};
use crate::ui::icon;
use crate::ui::scale::{
    BODY, HEADING, RADIUS_CARD, RADIUS_CONTROL, S2, S4, S8, S10, S12, S16, TEXT, TITLE,
};

/// The dialog's width.
const WIDTH: f32 = 520.;
/// The round mark beside each value.
const MARK: f32 = 15.;
/// The ring left showing round the centre of a chosen value's mark.
const MARK_RING: f32 = 4.5;
/// Room above and below the list of values.
const LIST_GAP: f32 = 13.;
/// Room between the summary and the note under it.
const NOTE_GAP: f32 = 5.;
/// The note's line height.
const NOTE_LINE: f32 = 17.;
/// The "In use here" pill's room beside and above its words.
const PILL_X: f32 = 7.;

pub(crate) const CANCEL: &str = "versions-cancel";
pub(crate) const KEEP: &str = "versions-keep";

/// The value at `at` in the list.
pub(crate) fn choice_key(at: usize) -> String {
    format!("versions-choice-{at}")
}

/// Which list's name the dialog keeps a value of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Book {
    /// Sign-ins and keys.
    Keys,
    Secrets,
}

pub struct Opened {
    book: Book,
    /// The control that opened the dialog, which takes the keyboard back
    /// when it closes.
    pub(crate) return_focus: String,
    /// The number of the chooser opening the dialog shows.
    opening: u64,
    /// What the dialog shows: the chooser as the poll last worded it. A
    /// press acts on this alone, and only while the chooser still reads
    /// the same.
    drawn: Face,
    /// How many times what the dialog shows has changed (a value chosen,
    /// the values listed again, a computer renamed). Each press is drawn
    /// for one revision and acts in no other, even one that reads alike
    /// again.
    revision: u64,
}

impl Opened {
    fn new(s: &App, book: Book, return_focus: String) -> Option<Self> {
        let chooser = chooser(s, book)?;
        Some(Self {
            book,
            return_focus,
            opening: chooser.serial(),
            drawn: face(s, chooser),
            revision: 0,
        })
    }
}

/// The chooser the dialog shows, if it is still open in the vault's state.
fn chooser(s: &App, book: Book) -> Option<&Chooser> {
    match book {
        Book::Keys => s.panes.sign_ins.vault.versions(),
        Book::Secrets => s.panes.sign_ins.secrets.book.versions(),
    }
}

fn opened<'a>(s: &'a App, tx: &Tx) -> Option<&'a Opened> {
    match s.windows.get(tx.window_key()).dialog.as_ref()? {
        Dialog::Versions(opened) => Some(opened),
        _ => None,
    }
}

/// The dialog in the window `tx` runs in, while it shows `revision`: its
/// list and what it showed. None for a press drawn for another revision.
fn drawn(s: &App, revision: u64, tx: &Tx) -> Option<(Book, Face)> {
    opened(s, tx)
        .filter(|opened| opened.revision == revision)
        .map(|opened| (opened.book, opened.drawn.clone()))
}

/// The names of the person's computers, this one among them, by the
/// fingerprint the vault names a value's computer with.
pub(crate) fn computer_names(s: &App) -> HashMap<String, String> {
    let mut names: HashMap<String, String> = s
        .data
        .computers
        .read
        .as_ref()
        .and_then(|read| read.as_ref().ok())
        .map(|list| {
            list.devices
                .iter()
                .map(|device| {
                    (
                        device.fingerprint.clone(),
                        s.data.display_computer_name(&device.name).to_owned(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    if let Some(inventory) = &s.data.computers.inventory
        && let (Some(fingerprint), Some(name)) = (&inventory.fingerprint, &inventory.name)
    {
        names.insert(
            fingerprint.clone(),
            s.data.display_computer_name(name).to_owned(),
        );
    }
    names
}

fn face(s: &App, chooser: &Chooser) -> Face {
    let names = computer_names(s);
    chooser.face(&|owner| names.get(owner).cloned(), s.zone())
}

/// Opens the dialog over the window `tx` runs in, for the row the
/// control `from` belongs to, once the vault's state has opened its
/// chooser. Nothing opens under another dialog or menu, or on a key's
/// repeat; opening sends nothing and asks nothing of the gate.
pub(super) fn open(
    s: &mut App,
    book: Book,
    from: String,
    tx: &mut Tx,
    open: impl FnOnce(&mut App) -> bool,
) {
    if tx.key_repeat() {
        return;
    }
    if open_over(s, s.windows.id_of(tx.window_key()), book, from, open) {
        tx.instant();
    }
}

/// Opens the dialog over the window `window`, as `open` does over the
/// window a press runs in, and says whether it opened. A reply that
/// arrives after the press uses it, naming the window the press was made
/// in.
pub(super) fn open_over(
    s: &mut App,
    window: crate::state::WindowId,
    book: Book,
    from: String,
    open: impl FnOnce(&mut App) -> bool,
) -> bool {
    if !s.windows.has(window) {
        return false;
    }
    let held = s.windows.get(window);
    if held.dialog.is_some() || held.menu.is_some() || !open(s) {
        return false;
    }
    let Some(opened) = Opened::new(s, book, from) else {
        return false;
    };
    s.open_dialog(window, Dialog::Versions(Box::new(opened)));
    true
}

/// Opens the dialog over the scene's window for the chooser `book`'s
/// state has open. A scene installs no route, so Keep there sends nothing.
pub(crate) fn open_in_scene(s: &mut App, book: Book) {
    if let Some(opened) = Opened::new(s, book, String::new()) {
        s.open_dialog(crate::state::SCENE, Dialog::Versions(Box::new(opened)));
    }
}

/// Chooses the value at `at` as the dialog's `revision` showed it. It
/// sends nothing.
fn pick(s: &mut App, at: usize, revision: u64, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let Some((book, drawn)) = drawn(s, revision, tx) else {
        return;
    };
    let Some(item) = drawn.choices.get(at).map(|choice| choice.item.clone()) else {
        return;
    };
    // The chooser must still read on screen: its values, their computers' names
    // and the choice.
    if chooser(s, book).map(|chooser| face(s, chooser)).as_ref() != Some(&drawn) {
        return;
    }
    let names = computer_names(s);
    let names = |owner: &str| names.get(owner).cloned();
    let zone = s.zone();
    let picked = match book {
        Book::Keys => s.panes.sign_ins.vault.pick_version(&item, &names, zone),
        Book::Secrets => s
            .panes
            .sign_ins
            .secrets
            .book
            .pick_version(&item, &names, zone),
    };
    if picked {
        tx.instant();
    }
}

/// Keep's press, drawn for the dialog's `revision`: core sends the one
/// `sync.resolve`, through the gate, only while the values listed are
/// still the ones chosen among and the chooser reads as it was drawn.
fn keep(s: &mut App, revision: u64, tx: &mut Tx) {
    let Some((book, drawn)) = drawn(s, revision, tx) else {
        return;
    };

    let names = computer_names(s);
    let zone = s.zone();
    match book {
        Book::Keys => actions::control(s, KEEP, tx, |state, input| {
            state
                .vault
                .keep_version(&|owner| names.get(owner).cloned(), zone, &drawn, input)
        }),
        Book::Secrets => super::secrets::keep_version(s, KEEP, &names, zone, &drawn, tx),
    }
    tx.instant();
}

/// Lets go of the chooser once its dialog is gone, so the row it was for
/// can be chosen for again.
pub(crate) fn closing(s: &mut App, book: Book) {
    match book {
        Book::Keys => {
            if s.panes.sign_ins.vault.versions().is_some() {
                s.panes.sign_ins.vault.close_versions();
            }
        }
        Book::Secrets => {
            if s.panes.sign_ins.secrets.book.versions().is_some() {
                s.panes.sign_ins.secrets.book.close_versions();
            }
        }
    }
}

pub(crate) fn book(opened: &Opened) -> Book {
    opened.book
}

/// Closes every dialog whose chooser the vault's state has let go of (the
/// value was kept, or the name has nothing left to choose), and words
/// again what each other one shows once anything in it changed, starting a
/// new revision that no earlier press acts in. A draw only reads, so the
/// poll does this. Returns whether any dialog changed.
pub(crate) fn poll(s: &mut App) -> bool {
    let mut changed = false;
    for window in s.windows.ids() {
        let Some(Dialog::Versions(opened)) = s.windows.get(window).dialog.as_ref() else {
            continue;
        };
        let now = chooser(s, opened.book).map(|chooser| face(s, chooser));
        match now {
            None => s.close_dialog(window),
            Some(now) if now != opened.drawn => {
                if let Some(Dialog::Versions(opened)) = s.windows.get_mut(window).dialog.as_mut() {
                    opened.drawn = now;
                    opened.revision += 1;
                }
            }
            Some(_) => continue,
        }
        changed = true;
    }
    changed
}

/// Space on a focused value chooses it, as Return and a press do; Up and
/// Down move between the values. Escape is left to the modal, which closes
/// the dialog and sends nothing.
pub(crate) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    let Some((count, revision)) = opened(s, tx)
        .filter(|opened| chooser(s, opened.book).is_some())
        .map(|opened| (opened.drawn.choices.len(), opened.revision))
    else {
        return false;
    };
    let focused = tx.focused().map(str::to_owned);
    let Some(at) = (0..count).find(|at| focused.as_deref() == Some(choice_key(*at).as_str()))
    else {
        return false;
    };
    match &ev.key {
        Key::Text(space) if space == " " => {
            pick(s, at, revision, tx);
            true
        }
        Key::Down if at + 1 < count => {
            crate::ui::focus(tx, choice_key(at + 1));
            true
        }
        Key::Up if at > 0 => {
            crate::ui::focus(tx, choice_key(at - 1));
            true
        }
        _ => false,
    }
}

/// Draws the dialog: the title with
/// Close, the notice once the values changed, the values with their
/// computer and time, the sentence saying what Keep does, the note, and
/// Cancel and Keep.
pub(crate) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    if chooser(s, opened.book).is_none() {
        // Gone since the last poll, which closes the dialog.
        return Frame {
            width: WIDTH,
            label: String::new(),
            ground: Ground::Flat(p.sheet),
            focus_surface: true,
            scroll: false,
            head: Head::new(s, ""),
            body: el(),
            foot: Foot::new([]),
        };
    }
    let face = &opened.drawn;
    let head = Head::new(s, &face.title).title_content(
        text(face.title.clone())
            .font(HEADING)
            .color(p.ink)
            .role("heading")
            .min_w(0.)
            .shrink()
            .truncate(),
    );
    let notice = face.notice.as_deref().map(|words| {
        row()
            .key("versions-notice")
            .role("status")
            .label(words.to_owned())
            .w_full()
            .min_w(0.)
            .items_start()
            .gap(S8)
            .padding(S10)
            .mb(LIST_GAP)
            .radius(RADIUS_CARD)
            .fill(p.ask_wash)
            .child(
                el().pt(1.)
                    .child(icon(&icons::CIRCLE_ALERT, 16., p.ask_ink))
                    .a11y_hidden(),
            )
            .child(
                text(words.to_owned())
                    .font(BODY)
                    .color(p.ask_ink)
                    .min_w(0.)
                    .shrink()
                    .wrap()
                    .a11y_hidden(),
            )
    });
    let body = col()
        .w_full()
        .min_w(0.)
        .padding(S16)
        .children(notice)
        .child(plain(&face.lead, p.ink).key("versions-lead"))
        // A press drawn for an earlier revision lands on no handler: Rune
        // sends pointer-up to the path pressed, and this parent's name
        // changes with each revision while each value keeps its own.
        .child(
            col()
                .key(format!("versions-{}-{}", opened.opening, opened.revision))
                .w_full()
                .min_w(0.)
                .child(choices(s, face, opened.revision)),
        )
        .child(summary(s, face))
        .child(
            text(face.note.clone())
                .key("versions-note")
                .font(TEXT.lh(NOTE_LINE))
                .color(p.ink_3)
                .mt(NOTE_GAP)
                .min_w(0.)
                .wrap_anywhere(),
        );
    let mut foot = Foot::new([]);
    foot.cancel = true;
    foot.hide_escape_hint();
    foot.actions.push(
        crate::dialog::foot_action(s, CANCEL, rules::CANCEL, Weight::Plain).bind(|button| {
            button
                .cursor(Cursor::Pointer)
                .focusable(true)
                .tab_index(BODY_TAB)
                .press_on_return()
                .on_press(|s: &mut App, tx: &mut Tx| crate::dialog::close(s, tx))
        }),
    );
    foot.actions
        .push(keep_button(s, face, opened.opening, opened.revision));
    Frame {
        width: WIDTH,
        label: face.title.clone(),
        ground: Ground::Flat(p.sheet),
        // The keyboard starts on the dialog itself, never on Keep, so a
        // Return meant for something else keeps nothing.
        focus_surface: true,
        scroll: true,
        head,
        body,
        foot,
    }
}

/// Keep, dimmed and taking no press until a value is chosen. Its press
/// acts in the revision it was drawn for alone.
fn keep_button(s: &App, face: &Face, opening: u64, revision: u64) -> FootAction {
    let (control, width) = action::draw(
        &s.palette,
        &face.keep,
        Weight::Primary,
        Size::Form,
        None,
        280.,
    );
    let control = control.key(KEEP);
    let control = if face.can_keep {
        control
            .cursor(Cursor::Pointer)
            .focusable(true)
            .tab_index(BODY_TAB)
            .press_on_return()
            .on_press(move |s: &mut App, tx: &mut Tx| keep(s, revision, tx))
    } else {
        control.opacity(0.42)
    };
    FootAction::fixed(control, width).for_review(opening, revision, None, None, face.can_keep)
}

fn plain(words: &str, ink: rune::Color) -> El {
    text(words.to_owned())
        .font(BODY)
        .color(ink)
        .min_w(0.)
        .wrap_anywhere()
}

/// The sentence saying what Keep does, with the computers (or days) bold.
fn summary(s: &App, face: &Face) -> El {
    let mut words = String::new();
    let mut spans = Vec::new();
    for run in &face.summary {
        let start = words.len();
        words.push_str(&run.words);
        if run.bold {
            spans.push(Span::new(start, words.len()).weight(crate::ui::SEMIBOLD));
        }
    }
    text(words)
        .key("versions-summary")
        .font(BODY)
        .color(s.palette.ink)
        .spans(spans)
        .min_w(0.)
        .wrap_anywhere()
}

/// The values, each a radio button: its computer, when it was made, and
/// whether this computer uses it.
fn choices(s: &App, face: &Face, revision: u64) -> El {
    let p = &s.palette;
    let count = face.choices.len();
    col()
        .key("versions-choices")
        .role("radiogroup")
        .label(face.lead.clone())
        .w_full()
        .min_w(0.)
        .my(LIST_GAP)
        .radius(RADIUS_CARD + 1.)
        .fill(p.raised)
        .border(1., p.rule_2)
        .border_layout()
        .children(face.choices.iter().enumerate().map(|(at, choice)| {
            let spoken = [
                Some(choice.computer.as_str()),
                Some(choice.created.as_str()),
                choice.in_use.then_some(IN_USE),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(", ");
            let row = row()
                .key(choice_key(at))
                .role("radio")
                .label(spoken)
                .checked(choice.picked)
                .focusable(face.can_pick)
                .tab_index(BODY_TAB)
                .w_full()
                .min_w(0.)
                .center_y()
                .gap(S10)
                .px(S12)
                .py(S10)
                // A chosen value's wash keeps to the list's round corners.
                .corners([
                    if at == 0 { RADIUS_CARD } else { 0. },
                    if at == 0 { RADIUS_CARD } else { 0. },
                    if at + 1 == count { RADIUS_CARD } else { 0. },
                    if at + 1 == count { RADIUS_CARD } else { 0. },
                ])
                .fill(if choice.picked { p.sheet_2 } else { p.raised })
                .border_sides([0., 0., if at + 1 < count { 1. } else { 0. }, 0.], p.rule)
                .border_layout()
                .child(mark(choice.picked, s).a11y_hidden())
                .child(
                    col()
                        .grow(1.)
                        .min_w(0.)
                        .shrink()
                        .a11y_hidden()
                        .child(
                            text(choice.computer.clone())
                                .font(TITLE.lh(18.))
                                .color(p.ink)
                                .min_w(0.)
                                .wrap_anywhere(),
                        )
                        .child(
                            text(choice.created.clone())
                                .font(TEXT.lh(NOTE_LINE))
                                .color(p.ink_3)
                                .min_w(0.)
                                .wrap_anywhere(),
                        ),
                )
                .children(choice.in_use.then(|| pill(s).a11y_hidden()));
            if face.can_pick {
                row.cursor(Cursor::Pointer)
                    .press_on_return()
                    .on_press(move |s: &mut App, tx: &mut Tx| pick(s, at, revision, tx))
            } else {
                row
            }
        }))
}

/// The words on the value the vault serves on this computer.
const IN_USE: &str = "In use here";

fn pill(s: &App) -> El {
    let p = &s.palette;
    row()
        .px(PILL_X)
        .py(S2)
        .radius(RADIUS_CONTROL)
        .fill(p.paper)
        .child(text(IN_USE).font(TEXT).color(p.ink_2).nowrap())
}

/// A value's round mark: a thick dark ring while it is chosen, an outline
/// otherwise.
fn mark(chosen: bool, s: &App) -> El {
    let p = &s.palette;
    let mark = el().size(MARK, MARK).radius(MARK / 2.).center();
    if chosen {
        mark.fill(p.ink).child(
            el().size(MARK - 2. * MARK_RING, MARK - 2. * MARK_RING)
                .radius(MARK / 2. - MARK_RING)
                .fill(p.raised),
        )
    } else {
        mark.fill(p.raised)
            .border(1., p.control_rule)
            .border_layout()
    }
}

/// The marker and button a row with several values shows in place of its
/// other controls: "2 versions" and Choose version….
pub(super) fn row_controls(
    s: &App,
    count: usize,
    key: String,
    press: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let p = &s.palette;
    let words = format!("{count} versions");
    row()
        .center_y()
        .gap(S8)
        .child(
            row()
                .center_y()
                .gap(S4)
                .a11y_hidden()
                .child(icon(&icons::CIRCLE_ALERT, 16., p.ask_ink))
                .child(text(words.clone()).font(TEXT).color(p.ask_ink).nowrap()),
        )
        .child(
            action::button(p, CHOOSE, Weight::Plain, Size::Form, true)
                .key(key)
                .label(format!("{CHOOSE} {words}"))
                .cursor(Cursor::Pointer)
                .press_on_return()
                .on_press(press),
        )
}

/// The row's button that opens the dialog.
pub(crate) const CHOOSE: &str = "Choose version\u{2026}";
