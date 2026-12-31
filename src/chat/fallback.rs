//! The chat's model line while a fallback round is in force: for now another
//! model answers in place of the one the plan names. The line names the
//! model answering, with a Fallback badge after it, and explains the round
//! in a card above it while the pointer rests on the line or the keyboard
//! has brought focus to it. A press still opens the plan's model picker,
//! which changes the plan and nothing else.
//!
//! The round comes from the session's facts alone (`Transcript::fallback`),
//! and shows only while it stands in for the model the plan names now
//! (`model_dialog::chat_fallback`).

use alfonso_core::model::Agent;
use alfonso_core::panes::model_dialog::{self as rules, ChatFallback};
use alfonso_core::wire::transcript::Key as ChatKey;
use rune::{Cursor, El, Key, KeyEvent, Mods, TextStyle, Tx, col, el, row, text};

use super::draw::Tones;
use crate::icons;
use crate::state::{App, InWindow, Which};
use crate::ui::scale::{self, CONTROL_REGULAR, RADIUS_CARD, RADIUS_PANEL, S6, S8, S12};
use crate::ui::{MEDIUM, SEMIBOLD, icon};
use crate::views::{Component, NodeView as _};

/// The model's name on the line, as the line names the plan's model.
const WORDS: TextStyle = TextStyle {
    weight: MEDIUM,
    ..scale::TEXT
};
/// The badge's word: a little heavier than the name it follows.
const TAG: TextStyle = TextStyle {
    weight: TAG_WEIGHT,
    ..scale::TEXT
};
const TAG_WEIGHT: f32 = 550.;
/// The badge's corners: rounder than a chip's, squarer than a pill's.
const TAG_RADIUS: f32 = 5.;
/// The provider's mark and the chevron that says a press opens the picker.
const GLYPH: f32 = 12.;
/// The explanation's heading, in the body's type made bold.
const HEADING: TextStyle = TextStyle {
    weight: SEMIBOLD,
    ..scale::BODY
};
/// The explanation card: its width, its room either side of the words,
/// the room between its heading and what follows, and how far above the
/// line it stands.
const CARD_WIDTH: f32 = 295.;
const CARD_SIDE: f32 = 14.;
const CARD_HEADING_GAP: f32 = 5.;
const CARD_GAP: f32 = 6.;

/// Which round a line shows, and in which session: the chat's session, the
/// plan's model and the model answering in its place. An explanation
/// belongs to the round it was brought up over, and goes when that round
/// stops showing there: when the facts end it, or the chat's plan or
/// session changes. Facts that only count down the replies left, or add
/// what the provider said, leave it the same round and the explanation up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct About {
    session: ChatKey,
    requested: String,
    answered: String,
}

/// What the model line shows while a round stands in for the plan's model.
pub(super) struct Shown {
    pub(super) fallback: ChatFallback,
    pub(super) about: About,
}

/// Where this window shows the explanation of a round over one Alfonso's
/// model line: in which pane, over which round, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ModelHelp {
    pane: u64,
    about: About,
    hovered: bool,
    /// The keyboard, not a press, brought focus to the line.
    focused: bool,
    /// Escape put the explanation away until the next fresh hover or focus.
    dismissed: bool,
}

impl ModelHelp {
    fn shows(&self) -> bool {
        (self.hovered || self.focused) && !self.dismissed
    }

    /// Whether this is the explanation of the line in `pane` over `about`.
    fn over(&self, pane: u64, about: &About) -> bool {
        self.pane == pane && self.about == *about
    }
}

/// The round the line beside Send shows for `agent` now: one that stands
/// in for the model the plan names, in the session the chat is read from.
fn current(s: &App, agent: &str) -> Option<About> {
    let row = s.agent(agent)?;
    let (hosted, reader) = s.data.chat_model_inputs(agent);
    let rounds = s.data.chat_fallback_round(agent);
    let round = rules::shown_round(hosted, reader.as_ref(), &row.model, rounds.as_ref())?;
    Some(About {
        session: s.data.chat_of(agent)?,
        requested: round.requested.clone(),
        answered: round.answered.clone(),
    })
}

/// What `agent`'s model line says while a round stands in for the plan's
/// model; none while no round does.
pub(super) fn shown(s: &App, agent: &Agent) -> Option<Shown> {
    let about = current(s, &agent.id)?;
    let (hosted, reader) = s.data.chat_model_inputs(&agent.id);
    let fallback = rules::chat_fallback(
        hosted,
        reader.as_ref(),
        &agent.model,
        s.data.chat_fallback_round(&agent.id).as_ref(),
        &s.data.model_names,
    )?;
    Some(Shown { fallback, about })
}

/// The explanation over `pane`'s model line as the pointer brings it up,
/// for the scenes that draw it open; none while no round shows there.
pub(crate) fn hovered(s: &App, agent: &str, pane: u64) -> Option<ModelHelp> {
    Some(ModelHelp {
        pane,
        about: current(s, agent)?,
        hovered: true,
        focused: false,
        dismissed: false,
    })
}

/// Whether the window's `pane` shows `agent`'s chat.
fn chat_pane(s: &App, which: impl Which, pane: u64, agent: &str) -> bool {
    s.shown_panes(which).contains(&(pane, Component::Chat))
        && s.view_of(which)
            .root
            .pane_subject(pane)
            .is_some_and(|(_, shown)| shown == agent)
}

/// Whether `help` still explains what the window shows: its pane shows
/// `agent`'s chat, and the line there shows the same round.
fn holds(s: &App, which: impl Which, agent: &str, help: &ModelHelp) -> bool {
    holds_line(s, which, help.pane, agent, &help.about)
}

/// The key of a point at the line's top left corner, which the card stands
/// above. A pane's own key, as one chat can show in two panes.
fn anchor_key(pane: u64) -> String {
    format!("chat-{pane}-model-fallback")
}

/// The model line while `shown` is in force. `opens` says whether a press
/// opens the model picker, as it does for the plan's own line.
pub(super) fn line(pane: u64, agent: &Agent, shown: &Shown, opens: bool, c: &Tones) -> El {
    let fallback = &shown.fallback;
    let answering = &fallback.answering;
    // The provider's name goes first when room runs short, and in a chat
    // pane narrow enough to lay its chat out compact; then the model's name
    // gives way. The badge keeps its size.
    let compact = crate::panes::room(pane).is_some_and(|[width, _]| width < super::pane::NARROW);
    let provider = answering
        .provider
        .as_deref()
        .filter(|_| !compact && room(pane).is_none_or(|room| width(fallback, true, opens) <= room));
    let line = row()
        .key("model")
        .h(CONTROL_REGULAR)
        .min_w(0.)
        .shrink()
        .gap(S6)
        .center_y()
        .radius(RADIUS_CARD)
        .px(S8)
        .description(fallback.description())
        .child(
            el().key(anchor_key(pane))
                .absolute(0., 0.)
                .size(0., 0.)
                .a11y_hidden(),
        )
        .children(
            answering
                .mark
                .clone()
                .map(|mark| super::pane::model_mark(mark, c.ink_3)),
        )
        .children(provider.map(|provider| {
            text(provider)
                .key("model-provider")
                .font(scale::TEXT)
                .color(c.ink_3)
                .nowrap()
        }))
        .child(
            text(answering.words.clone())
                .key("model-words")
                .font(WORDS)
                .color(c.ink_2)
                .truncate()
                .min_w(0.)
                .shrink(),
        )
        .child(
            row()
                .key("model-fallback")
                .px(S6)
                .py(1.)
                .center_y()
                .radius(TAG_RADIUS)
                .fill(c.ask_wash)
                .child(text(rules::FALLBACK).font(TAG).color(c.ask_ink).nowrap()),
        );
    let (hover, focus, press) = (agent.id.clone(), agent.id.clone(), agent.id.clone());
    let (hover_about, focus_about) = (shown.about.clone(), shown.about.clone());
    let line = line.on_hover_change(move |s: &mut App, over, tx| {
        let which = tx.window_key();
        // A late call from a line whose round no longer shows there brings
        // nothing up.
        let live = over && holds_line(s, which, pane, &hover, &hover_about);
        change(s, which, &hover, |held| {
            let mine = held
                .as_ref()
                .filter(|held| held.over(pane, &hover_about))
                .cloned();
            match (over, mine) {
                (true, _) if !live => held,
                // The pointer still resting there changes nothing.
                (true, Some(mine)) if mine.hovered => Some(mine),
                // A fresh hover shows the explanation again.
                (true, mine) => Some(ModelHelp {
                    pane,
                    about: hover_about.clone(),
                    hovered: true,
                    focused: mine.is_some_and(|mine| mine.focused),
                    dismissed: false,
                }),
                (false, Some(mine)) if mine.focused => Some(ModelHelp {
                    hovered: false,
                    ..mine
                }),
                (false, Some(_)) => None,
                // Another line's explanation stays as it is.
                (false, None) => held,
            }
        });
    });
    if !opens {
        return line;
    }
    line.role("button")
        .label(fallback.label())
        .focusable(true)
        .keyboard_focus_only()
        .preserve_focus_on_press(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .hover(c.hover)
        .child(icon(&icons::CHEVRON_UP, GLYPH, c.ink_4))
        .on_focus_change(move |s: &mut App, focused, tx| {
            let which = tx.window_key();
            let keyboard = focused && tx.focus_visible();
            let live = keyboard && holds_line(s, which, pane, &focus, &focus_about);
            change(s, which, &focus, |held| {
                let mine = held
                    .as_ref()
                    .filter(|held| held.over(pane, &focus_about))
                    .cloned();
                match (keyboard, mine) {
                    (true, _) if !live => held,
                    // Focus that stays on the line changes nothing.
                    (true, Some(mine)) if mine.focused => Some(mine),
                    // A fresh focus shows the explanation again.
                    (true, mine) => Some(ModelHelp {
                        pane,
                        about: focus_about.clone(),
                        hovered: mine.is_some_and(|mine| mine.hovered),
                        focused: true,
                        dismissed: false,
                    }),
                    (false, Some(mine)) if mine.hovered => Some(ModelHelp {
                        focused: false,
                        ..mine
                    }),
                    (false, Some(_)) => None,
                    (false, None) => held,
                }
            });
        })
        .on_press(move |s: &mut App, tx: &mut Tx| {
            // The picker takes over; the explanation goes with the press.
            change(s, tx.window_key(), &press, |_| None);
            crate::dialog::model::open(s, &press, tx);
        })
}

/// Whether the window's `pane` shows `agent`'s chat with its line over
/// `about`, so a call from that line is about what shows.
fn holds_line(s: &App, which: impl Which, pane: u64, agent: &str, about: &About) -> bool {
    chat_pane(s, which, pane, agent) && current(s, agent).as_ref() == Some(about)
}

/// The explanation card over the model line in `pane`, while the pointer
/// rests on the line or the keyboard brought focus to it, and Escape hasn't
/// put it away since. Screen readers hear the same words as the line's
/// description, so the card itself is silent.
pub(super) fn card(s: &InWindow, pane: u64, agent: &Agent, shown: &Shown) -> Option<El> {
    let shows = s
        .window()
        .boxes
        .chat(&agent.id)
        .and_then(|own| own.model_help.as_ref())
        .is_some_and(|help| help.over(pane, &shown.about) && help.shows());
    if !shows {
        return None;
    }
    let fallback = &shown.fallback;
    let p = &s.palette;
    let card = col()
        .key(format!("chat-{pane}-model-fallback-card"))
        .w(CARD_WIDTH)
        .px(CARD_SIDE)
        .py(S12)
        .gap(CARD_HEADING_GAP)
        .child(
            text(fallback.heading.clone())
                .font(HEADING)
                .color(p.ink)
                .wrap_anywhere(),
        )
        .child(
            text(fallback.detail.clone())
                .font(scale::BODY)
                .color(p.ink_2)
                .wrap_anywhere(),
        );
    Some(
        crate::ui::floating(card, p, RADIUS_PANEL)
            .border(1., p.rule)
            .border_layout()
            .above(anchor_key(pane), CARD_GAP)
            .a11y_hidden(),
    )
}

/// The explanations this window holds, with the Alfonso whose line each is
/// over. With none held, as on almost every poll, it reads nothing else.
fn held(s: &App, which: impl Which) -> Vec<(String, ModelHelp)> {
    let Some(window) = s.windows.find(which) else {
        return Vec::new();
    };
    let chats = crate::shown::ShownBy::peek(&window.boxes.chats);
    if chats.values().all(|own| own.model_help.is_none()) {
        return Vec::new();
    }
    chats
        .iter()
        .filter_map(|(agent, own)| Some((agent.clone(), own.model_help.clone()?)))
        .collect()
}

/// Escape while an explanation shows in the window, wherever the keyboard
/// is: puts it away, and nothing else happens. One whose round no longer
/// shows goes without taking the key. A dialog or menu over the window
/// takes its own Escape. Returns whether it took the key.
pub(crate) fn escape_key(s: &mut App, ev: &KeyEvent, tx: &Tx) -> bool {
    let which = tx.window_key();
    if ev.key != Key::Escape || ev.mods != Mods::default() {
        return false;
    }
    let Some(window) = s.windows.find(which) else {
        return false;
    };
    if window.dialog.is_some() || window.menu.is_some() {
        return false;
    }
    let mut took = false;
    for (agent, help) in held(s, which) {
        if !holds(s, which, &agent, &help) {
            change(s, which, &agent, |_| None);
        } else if help.shows() {
            took = true;
            change(s, which, &agent, |held| {
                held.map(|held| ModelHelp {
                    dismissed: true,
                    ..held
                })
            });
        }
    }
    took
}

/// Forgets each explanation that no longer explains what the window shows:
/// its pane shows another chat or none, or its round ended, or the line
/// there shows another round, as after the plan or the chat's session
/// changed. One shown again later waits for a fresh hover or focus. Run by
/// the window's poll before it draws. Returns whether anything changed.
pub(crate) fn settle(s: &mut App, which: impl Which) -> bool {
    let stale: Vec<String> = held(s, which)
        .into_iter()
        .filter(|(agent, help)| !holds(s, which, agent, help))
        .map(|(agent, _)| agent)
        .collect();
    for agent in &stale {
        change(s, which, agent, |_| None);
    }
    !stale.is_empty()
}

/// Sets the window's explanation state for `agent`'s line to what `to`
/// makes of it, writing only when that differs.
fn change(
    s: &mut App,
    which: impl Which,
    agent: &str,
    to: impl FnOnce(Option<ModelHelp>) -> Option<ModelHelp>,
) {
    let was = s
        .chat_editor(which, agent)
        .and_then(|own| own.model_help.clone());
    let now = to(was.clone());
    if now != was
        && let Some(own) = s.chat_box_mut(which, agent)
    {
        own.model_help = now;
    }
}

/// How much room the line has: as wide as it was last laid out, and the
/// room the gap after it gives up before it reaches its least. None until
/// the composer has been laid out once.
pub(super) fn room(pane: u64) -> Option<f32> {
    let scope = super::pane::prompt_key(pane);
    let [line, _] = rune::memo::layout_size_in(&scope, "model")?;
    let [gap, _] = rune::memo::layout_size_in(&scope, super::pane::COMPOSER_GAP)?;
    Some(line + (gap - super::pane::COMPOSER_GAP_LEAST).max(0.))
}

/// How wide the line is with nothing cut short, with or without the
/// provider's name.
fn width(fallback: &ChatFallback, provider: bool, opens: bool) -> f32 {
    let wide = |words: &str, style| rune::text::measure(words, &[], style, None).0;
    let answering = &fallback.answering;
    let mut parts = vec![
        wide(&answering.words, WORDS),
        wide(rules::FALLBACK, TAG) + 2. * S6,
    ];
    if answering.mark.is_some() {
        parts.push(GLYPH);
    }
    if provider && let Some(name) = &answering.provider {
        parts.push(wide(name, scale::TEXT));
    }
    if opens {
        parts.push(GLYPH);
    }
    parts.iter().sum::<f32>() + S6 * (parts.len() - 1) as f32 + 2. * S8
}
