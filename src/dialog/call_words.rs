//! Everything that was said on a voice call, opened from the call's card in
//! the chat. The card holds all of it, so this page reads nothing, and it
//! stays as it is when the chat lets go of the card.

use std::borrow::Cow;

use alfonso_chat::call_record::{Who, start_missing};
use alfonso_core::history::{CallReading, HISTORY_HINT, Shown};
use alfonso_core::model::Agent;
use rune::{
    Align, Cursor, El, GrowthSpec, Key, KeyEvent, Mods, ScrollSpec, Tx, col, el, row, text,
};
use rune_kit::ScrollBar as _;

use super::conversation::WIDTH;
use super::{BODY_TAB, Dialog, FOOT_HEIGHT, Foot, Frame, Ground, Head, MARGIN};
use crate::chat::draw::call_card::{fonso_said, person_said};
use crate::chat::going::{self, Request, Ring, Stand, Target};
use crate::chat::levels::Width;
use crate::chat::rows::APART;
use crate::chat::subject::Subject;
use crate::icons;
use crate::state::{App, InWindow};
use crate::ui::scale::{BODY, CLEAR, LABEL, RADIUS_PANEL, S8, S10, S12, S16, S24, TEXT};
use crate::ui::{avatar, icon, pressable};

#[cfg(test)]
mod tests;

const VIEWPORT: &str = "call-words";
/// How far an arrow key scrolls.
const STEP: f32 = 40.;
/// How high a bubble is taken to be before it is drawn.
const LINE_GUESS: f32 = 56.;

pub struct Opened {
    reading: CallReading,
}

impl Opened {
    pub(super) fn reading(&self) -> Shown {
        Shown::CallWords(self.reading.clone())
    }

    pub(super) fn return_to(&self) -> Option<String> {
        self.reading.return_to.clone()
    }
}

pub(crate) fn open(s: &mut App, reading: CallReading, tx: &mut Tx) {
    let under = tx.focused().map(str::to_owned);
    let dialog = Dialog::CallWords(Box::new(Opened { reading }));
    s.cover_with_reader(tx.window_key(), dialog, under);
    tx.instant();
    crate::ui::focus(tx, super::SURFACE);
    tx.scroll_to_instant(VIEWPORT, 0., 0.);
}

pub(super) fn key(ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    match ev.key {
        Key::Up => tx.scroll_by(VIEWPORT, 0., -STEP),
        Key::Down => tx.scroll_by(VIEWPORT, 0., STEP),
        Key::PageUp => tx.scroll_page(VIEWPORT, -1),
        Key::PageDown => tx.scroll_page(VIEWPORT, 1),
        Key::Home => tx.scroll_to_instant(VIEWPORT, 0., 0.),
        Key::End => tx.scroll_to_bottom_instant(VIEWPORT),
        _ => return false,
    }
    true
}

/// Closes the page and goes to a message the call passed on, in the chat the
/// page was opened from.
fn go_to(s: &mut App, message: &str, tx: &mut Tx) {
    let Some(Dialog::CallWords(opened)) = &*s.windows.get(tx.window_key()).dialog else {
        return;
    };
    let (pane, agent) = (opened.reading.pane, opened.reading.agent.clone());
    super::close(s, tx);
    let Some(agent) = agent else {
        return;
    };
    let request = Request {
        window: s.windows.id_of(tx.window_key()),
        pane,
        subject: Subject::Alfonso(agent),
        target: Target::Message(message.to_owned()),
        stand: Stand::Top,
        ring: Ring::Stays,
    };
    going::go(s, request, tx);
}

fn agent<'a>(s: &'a App, reading: &CallReading) -> Option<&'a Agent> {
    s.model.agent(reading.agent.as_deref()?)
}

fn name(agent: Option<&Agent>) -> &str {
    agent.map_or("Fonso", |agent| agent.name.as_str())
}

pub(super) fn draw(s: &InWindow, opened: &Opened, window: [f32; 2]) -> Frame {
    let p = &s.palette;
    let reading = &opened.reading;
    let fonso = agent(s, reading);
    let title = format!("Call with {}", name(fonso));
    let mut head = Head::new(s, title.as_str());
    head.fill = Some(p.sheet);
    head.subtitle = Some(reading.call.call.heading(
        s.model.now,
        s.zone(),
        sentences::Language::English,
    ));
    head.tile = fonso.map(|fonso| avatar(s, fonso, 32.).a11y_hidden());
    let mut foot = Foot::new([HISTORY_HINT]);
    foot.fill = Some(p.sheet);
    let width = WIDTH.min((window[0] - 2. * MARGIN).max(0.));
    let height = window[1] - 3. * MARGIN - head.height(width) - FOOT_HEIGHT;
    let body = col()
        .key(VIEWPORT)
        .w_full()
        .h(height.max(0.))
        .min_h(0.)
        .shrink()
        .scroll(ScrollSpec::default())
        .child(col().w_full().items_center().pt(S16).pb(S24).child(talk(
            s,
            reading,
            (width - 2. * S16).max(0.),
        )))
        // The bar wraps the viewport, so it comes after what scrolls.
        .scroll_bar(&s.kit);
    Frame {
        width: WIDTH,
        label: title,
        ground: Ground::Flat(p.sheet_2),
        focus_surface: true,
        scroll: false,
        head,
        body,
        foot,
    }
}

/// The whole call as the chat draws a talk at its least detail, in a column as
/// wide as the chat's own, where `room` allows it.
fn talk(s: &InWindow, reading: &CallReading, room: f32) -> El {
    let width = Width::default().points().min(room);
    let call = &reading.call.call;
    let start_missing = (call.omitted_lines > 0).then(|| {
        text(start_missing(sentences::Language::English))
            .font(TEXT)
            .color(s.palette.ink_3)
            .align(Align::Center)
            .w_full()
            .min_w(0.)
            .wrap()
            .pb(APART)
    });
    col()
        .w(width)
        .min_w(0.)
        .children(start_missing)
        .child(lines(s, reading, width))
        .children(passed_on(s, reading))
}

/// Rune builds only the bubbles near sight: a record can hold hundreds.
fn lines(s: &InWindow, reading: &CallReading, width: f32) -> El {
    let window = s.id();
    let count = reading.call.call.lines.len();
    let reading = reading.clone();
    col()
        .key("call-lines")
        .role("list")
        .label("What was said")
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            LINE_GUESS,
            |_: &App, at| Cow::Owned(line_key(at)),
            move |s: &App, at| {
                let s = &InWindow::new(s, window);
                let Some(line) = reading.call.call.lines.get(at) else {
                    return el();
                };
                let fonso = agent(s, &reading);
                let (who, bubble) = match line.who {
                    Who::Person => ("You", person_said(&line.text, width, s)),
                    Who::Fonso => (name(fonso), fonso_said(&line.text, fonso, s)),
                };
                // The side a bubble stands at says who spoke, which nobody hears.
                col()
                    .role("listitem")
                    .label(format!("{who}: {}", line.text))
                    .w_full()
                    .min_w(0.)
                    .pt(if at == 0 { 0. } else { S12 })
                    .child(bubble)
            },
        )
}

fn line_key(at: usize) -> String {
    format!("call-line-{at}")
}

fn passed_on_key(at: usize) -> String {
    format!("call-passed-on-{at}")
}

/// The messages the call sent the Fonso. A press on one goes to it.
fn passed_on(s: &InWindow, reading: &CallReading) -> Option<El> {
    let p = &s.palette;
    let fonso = agent(s, reading)?;
    let messages = &reading.call.passed_on;
    if messages.is_empty() {
        return None;
    }
    let rule = || el().w_full().h(1.).fill(p.rule);
    let rows = messages.iter().enumerate().map(|(at, passed)| {
        let words = format!("\u{ab}{}\u{bb}", passed.words);
        let control = row()
            .key(passed_on_key(at))
            .w_full()
            .min_w(0.)
            .center_y()
            .gap(S10)
            .px(S12)
            .py(S10)
            .hover(p.sheet_3)
            .role("button")
            .label(words.clone())
            .focusable(true)
            .keyboard_focus_only()
            .tab_index(BODY_TAB)
            .cursor(Cursor::Pointer)
            .child(
                text(words)
                    .font(BODY)
                    .color(p.ink)
                    .grow(1.)
                    .min_w(0.)
                    .shrink()
                    .wrap_anywhere(),
            )
            .child(icon(&icons::CHEVRON_RIGHT, 14., p.ink_3).a11y_hidden());
        let message = passed.message.clone();
        col()
            .w_full()
            .children((at > 0).then(rule))
            .child(pressable(control, move |s, tx| go_to(s, &message, tx)))
    });
    let caption = format!("Passed on to {}", fonso.name);
    Some(
        col()
            .w_full()
            .min_w(0.)
            .pt(APART)
            .gap(CLEAR)
            .child(
                text(caption)
                    .font(LABEL)
                    .color(p.ink_3)
                    .px(S8)
                    .min_w(0.)
                    .truncate(),
            )
            .child(
                col()
                    .w_full()
                    .min_w(0.)
                    .radius(RADIUS_PANEL)
                    .clip_rounded(RADIUS_PANEL)
                    .fill(p.sheet)
                    .border(1., p.rule)
                    .border_layout()
                    .children(rows),
            ),
    )
}
