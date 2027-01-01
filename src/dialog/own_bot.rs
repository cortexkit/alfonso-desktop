//! "Mira gets its own bot on GitHub": the page inside a Fonso's details that
//! asks where the bot's repositories are, then shows the four steps that make
//! it. The rules and the words are core's ([`alfonso_core::panes::own_bot`]).
//!
//! The answer and the steps are the app's ([`crate::source::Data`]'s
//! `own_bots`), so closing the sheet loses nothing and stops nothing, and a
//! second window shows the same.

use alfonso_core::model::Agent;
use alfonso_core::panes::own_bot::{self as rules, Bot, Choice, Mark, Pick, Run, RunButton};
use rune::{Color, Cursor, El, Key, KeyEvent, Mods, TextEdit, TextStyle, Tx, col, el, row, text};

use super::details::window::Content;
use super::{BODY_TAB, Dialog, Foot, FootAction, SURFACE, Weight, foot_action};
use crate::icons;
use crate::source::own_bot::{self as source, Action, Intent};
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::scale::{
    BODY, CONTROL_REGULAR, RADIUS_CARD, RADIUS_CONTROL, S2, S4, S8, S10, S12, S16, TEXT, TITLE,
};
use crate::ui::tick::round_mark;
use crate::ui::{MEDIUM, icon};

#[cfg(test)]
mod live_tests;
pub(crate) mod scenes;
#[cfg(test)]
mod tests;

/// From the sheet's edge to its words, as in the details under it.
const INSET: f32 = 20.;
const CHOICE_HEIGHT: f32 = 44.;
/// The room of every step: its name and a line, or the longest sentence that
/// says why it ended there, on three lines, clear of the step under it. Each
/// step has it all the time, so going from one to the next moves nothing.
const STEP_HEIGHT: f32 = 64.;
/// A step's name and the line under it. A shorter sentence takes this room
/// too, so it starts beside its mark and the button stays where it was.
const STEP_WORDS: f32 = 36.;

const CHOICES: &str = "own-bot-choices";
pub(crate) const FIELD: &str = "own-bot-organization";
pub(crate) const CONTINUE: &str = "own-bot-continue";
const CANCEL: &str = "own-bot-cancel";
const STEPS: &str = "own-bot-steps";

fn choice_key(at: usize) -> String {
    format!("own-bot-choice-{at}")
}

const fn button_key(button: RunButton) -> &'static str {
    match button {
        RunButton::OpenPageAgain => "own-bot-open-page",
        RunButton::ShowRequest | RunButton::ShowRequestAgain => "own-bot-show-request",
        RunButton::Done => "own-bot-done",
        RunButton::Close => "own-bot-close",
        RunButton::OpenThatPage => "own-bot-open-that-page",
        RunButton::StartAgain => "own-bot-start-again",
        RunButton::Continue => "own-bot-go-on",
        RunButton::TryAgain => "own-bot-try-again",
        RunButton::OpenUpdates => "own-bot-updates",
    }
}

pub struct Opened {
    /// The Fonso as it was when the sheet opened.
    original: Agent,
    typed: TextEdit,
}

impl Opened {
    fn agent<'a>(&'a self, s: &'a App) -> &'a Agent {
        s.agent(&self.original.id).unwrap_or(&self.original)
    }
}

/// The question for `agent`, or the steps of a creation that goes on, for the
/// page of the details that holds them.
pub(super) fn opening(s: &mut App, agent: &str) -> Option<Opened> {
    let original = s.agent(agent).cloned()?;
    let bot = s.data.own_bots.bots.entry(agent.to_owned()).or_default();
    if bot.run.as_ref().is_some_and(Run::over) {
        bot.run = None;
    }
    if bot.run.is_none() {
        bot.run = bot.standing.as_ref().and_then(Run::resumed);
        bot.run_slug = bot.connection.as_ref().and_then(|row| row.slug.clone());
    }
    let typed = TextEdit::new(bot.question.typed.clone());
    if bot.run.is_none() {
        source::question(s);
    }
    Some(Opened { original, typed })
}

/// Cancel, Close and Done: the details show the page it was opened from again.
fn leave(s: &mut App, tx: &mut Tx) {
    super::details::back(s, tx);
}

fn opened(s: &App, which: impl Which) -> Option<&Opened> {
    match s.windows.get(which).dialog.as_ref()? {
        Dialog::Details(opened) => opened.own_bot(),
        _ => None,
    }
}

pub(crate) fn shown_agent(s: &App, which: impl Which, covered: bool) -> Option<&str> {
    fn sheet(dialog: &Dialog) -> Option<&Opened> {
        match dialog {
            Dialog::Details(details) => details.own_bot(),
            _ => None,
        }
    }
    let window = s.windows.get(which);
    window
        .dialog
        .as_ref()
        .and_then(sheet)
        .or_else(|| {
            if covered {
                window
                    .covered_dialogs
                    .iter()
                    .rev()
                    .find_map(|(dialog, _)| sheet(dialog))
            } else {
                None
            }
        })
        .map(|opened| opened.original.id.as_str())
}

fn opened_mut(s: &mut App, window: WindowId) -> Option<&mut Opened> {
    match s.windows.find_mut(window)?.dialog.as_mut()? {
        Dialog::Details(opened) => opened.own_bot_mut(),
        _ => None,
    }
}

/// What the app holds of the bot the sheet over `which` is about.
fn bot(s: &App, which: impl Which) -> Option<&Bot> {
    s.data.own_bots.bots.get(&opened(s, which)?.original.id)
}

fn bot_mut(s: &mut App, which: impl Which) -> Option<&mut Bot> {
    let agent = opened(s, which)?.original.id.clone();
    s.data.own_bots.bots.get_mut(&agent)
}

pub(super) fn draw(s: &InWindow, opened: &Opened) -> Content {
    let agent = opened.agent(s);
    let known = Bot::default();
    let bot = s.data.own_bots.bots.get(&agent.id).unwrap_or(&known);
    let (body, foot) = match &bot.run {
        Some(run) => steps(s, &agent.id, bot, run, &agent.name),
        None => question(s, opened, bot),
    };
    Content {
        title: rules::title(&agent.name),
        subtitle: None,
        body,
        foot,
    }
}

fn words(value: impl Into<String>, style: TextStyle, ink: Color) -> El {
    text(value.into())
        .font(style)
        .color(ink)
        .min_w(0.)
        .wrap()
        .wrap_anywhere()
}

fn button(
    s: &App,
    key: &'static str,
    label: &str,
    weight: Weight,
    enabled: bool,
    action: impl Fn(&mut App, &mut Tx) + 'static,
) -> FootAction {
    foot_action(
        s,
        key,
        label,
        if enabled { weight } else { Weight::Preparing },
    )
    .bind(|el| {
        el.focusable(enabled)
            .disabled(!enabled)
            .tab_index(BODY_TAB)
            .keyboard_focus_only()
            .press_on_return()
            .cursor(crate::ui::hand_if(enabled))
            .on_press(action)
    })
}

fn question(s: &InWindow, opened: &Opened, bot: &Bot) -> (El, Foot) {
    let p = &s.palette;
    let accounts = &s.data.own_bots.accounts;
    let choices = bot.question.choices(accounts);
    let intent = question_intent(s, &opened.original.id, bot);
    let count = choices.len();
    // The keyboard starts on what is picked, so Return goes on from there.
    let first = choices.iter().position(|choice| choice.picked).unwrap_or(0);
    let rows = choices.into_iter().enumerate().map(|(at, choice)| {
        let last = at + 1 == count;
        choice_row(s, opened, at, choice, at == first)
            .border_sides([0., 0., if last { 0. } else { 1. }, 0.], p.rule)
            .border_layout()
    });
    let body = col()
        .w_full()
        .min_w(0.)
        .px(INSET)
        .py(S16)
        .gap(S16)
        .child(words(rules::intro(bot.login.as_deref()), BODY, p.ink))
        .child(
            col()
                .w_full()
                .min_w(0.)
                .gap(S8)
                .child(words(rules::WHERE, TITLE, p.ink).role("heading"))
                .child(
                    col()
                        .key(CHOICES)
                        .role("radiogroup")
                        .label(rules::WHERE)
                        .w_full()
                        .min_w(0.)
                        .radius(RADIUS_CARD)
                        .border(1., p.rule)
                        .border_layout()
                        .on_key(arrow)
                        .children(rows),
                )
                .child(words(bot.question.terms(accounts), TEXT, p.ink_3)),
        );
    let enabled = if s.sample() {
        bot.question.owner(accounts).is_some()
    } else {
        intent.is_some()
    };
    let mut foot = Foot::new([]);
    foot.cancel = true;
    if bot.question.mistyped(accounts) {
        foot.note = Some(rules::NOT_A_NAME.into());
        foot.note_wraps = true;
    }
    foot.actions = vec![
        button(s, CANCEL, rules::CANCEL, Weight::Plain, true, leave),
        button(
            s,
            CONTINUE,
            rules::CONTINUE_ON_GITHUB,
            Weight::Primary,
            enabled,
            move |s, tx| go_on(s, intent.as_ref(), tx),
        ),
    ];
    (body, foot)
}

/// One account to pick; the row for an organization by its name has the field
/// for that name beside it.
fn choice_row(s: &InWindow, opened: &Opened, at: usize, choice: Choice, first: bool) -> El {
    let intent = bot(s, s.id()).and_then(|bot| question_intent(s, &opened.original.id, bot));
    let p = &s.palette;
    let typed = choice.pick == Pick::Typed;
    let field = typed.then(|| {
        let field = field(s, opened, &choice);
        if first && choice.picked {
            field.autofocus()
        } else {
            field
        }
    });
    let pressed = choice.pick.clone();
    let returned = choice.pick.clone();
    let picked = choice.picked;
    let radio = row()
        .key(choice_key(at))
        .role("radio")
        .label(choice.spoken())
        .checked(picked)
        .focusable(true)
        .keyboard_focus_only()
        .tab_index(BODY_TAB)
        .min_w(0.)
        .h(CHOICE_HEIGHT)
        .px(S12)
        .gap(S10)
        .center_y()
        .radius(RADIUS_CARD)
        .cursor(Cursor::Pointer)
        .child(round_mark(p, picked, true))
        .child(
            text(choice.label.clone())
                .font(BODY)
                .color(p.ink)
                .min_w(0.)
                .shrink()
                .truncate()
                .a11y_hidden(),
        )
        .children(choice.quiet.map(|quiet| {
            text(quiet)
                .font(BODY)
                .color(p.ink_3)
                .min_w(0.)
                .shrink()
                .truncate()
                .a11y_hidden()
        }))
        .on_press(move |s: &mut App, tx: &mut Tx| pick(s, at, pressed.clone(), tx))
        // Return is the sheet's main button on the row that is picked, and
        // picks a row that isn't: what is asked can't be changed later, so
        // it never goes on with another row than the keyboard is on.
        .on_key(move |s: &mut App, ev, tx| {
            if ev.key != Key::Enter || ev.mods != Mods::default() {
                return false;
            }
            if tx.key_repeat() {
                return true;
            }
            if picked {
                go_on(s, intent.as_ref(), tx);
            } else {
                pick(s, at, returned.clone(), tx);
            }
            true
        });
    let radio = if first && field.is_none() {
        radio.autofocus()
    } else {
        radio
    };
    let radio = if typed {
        radio.shrink_by(0.)
    } else {
        radio.grow(1.).shrink()
    };
    row()
        .w_full()
        .min_w(0.)
        .center_y()
        .child(radio)
        .children(field.map(|field| row().grow(1.).min_w(0.).shrink().pr(S8).child(field)))
}

fn field(s: &InWindow, opened: &Opened, choice: &Choice) -> El {
    let window = s.id();
    let intent = bot(s, window).and_then(|bot| question_intent(s, &opened.original.id, bot));
    let p = &s.palette;
    rune::text_input(&opened.typed, BODY)
        .key(FIELD)
        .label(format!("{}, {}", choice.label, rules::ITS_NAME))
        .single_line()
        .placeholder(rules::ITS_NAME, p.ink_3)
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .w_full()
        .min_w(0.)
        .h(CONTROL_REGULAR)
        .align_y(rune::Align::Center)
        .px(S10)
        .radius(RADIUS_CONTROL)
        .fill(p.sheet)
        .border(1., p.control_rule)
        .border_layout()
        .focus_visible_within_ring(2., 0., p.picked_rule_strong)
        // Tab goes through the rows and past the field of one that isn't picked,
        // since the keyboard in the field picks its row.
        .tab_index(if choice.picked { BODY_TAB } else { -1 })
        .on_focus_change(move |s: &mut App, focused, _| {
            let accounts = &s.data.own_bots.accounts;
            let other = bot(s, window)
                .is_some_and(|bot| bot.question.picked(accounts) != Some(Pick::Typed));
            if focused
                && other
                && let Some(bot) = bot_mut(s, window)
            {
                bot.question.pick(Pick::Typed);
            }
        })
        .on_edit(move |s: &mut App| {
            s.editor_or_spare(|s| opened_mut(s, window).map(|opened| &mut opened.typed))
        })
        .on_input_change(move |s: &mut App, _| keep_typed(s, window))
        .on_input_paste(
            move |s: &mut App, content: &rune::ClipboardContent, _: &mut Tx| {
                let Some(login) = rules::pasted(content.text()) else {
                    return false;
                };
                let Some(opened) = opened_mut(s, window) else {
                    return false;
                };
                opened.typed = TextEdit::new(login);
                keep_typed(s, window);
                true
            },
        )
        .on_input_key(move |s: &mut App, ev, tx| {
            if ev.key != Key::Enter {
                return arrow(s, ev, tx);
            }
            if ev.mods != Mods::default() {
                return false;
            }
            if !tx.key_repeat() {
                go_on(s, intent.as_ref(), tx);
            }
            true
        })
}

/// The field's words belong to the answer the app keeps, so they are there
/// again when the sheet opens the next time.
fn keep_typed(s: &mut App, window: WindowId) {
    let Some(typed) = opened(s, window).map(|opened| opened.typed.text.clone()) else {
        return;
    };
    if let Some(bot) = bot_mut(s, window) {
        bot.question.typed = typed;
    }
}

/// Picks row `at`. The keyboard goes with it: into the field where a name is
/// still to be typed.
fn pick(s: &mut App, at: usize, pick: Pick, tx: &mut Tx) {
    let to = if pick == Pick::Typed {
        FIELD.to_owned()
    } else {
        choice_key(at)
    };
    if let Some(bot) = bot_mut(s, tx.window_key()) {
        bot.question.pick(pick);
        crate::ui::focus_when_shown(tx, to);
        tx.instant();
    }
}

/// An arrow key on a row picks the next one or the one before, around the
/// ends. In the field only Up and Down do: the others move its caret.
fn arrow(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    let in_field = tx.focused() == Some(FIELD);
    let next = match ev.key {
        Key::Up => false,
        Key::Down => true,
        Key::Left if !in_field => false,
        Key::Right if !in_field => true,
        _ => return false,
    };
    let Some(bot) = bot(s, tx.window_key()) else {
        return false;
    };
    let mut choices = bot.question.choices(&s.data.own_bots.accounts);
    let count = choices.len();
    let at = if in_field {
        Some(count - 1)
    } else {
        (0..count).find(|&at| tx.focused() == Some(choice_key(at).as_str()))
    };
    let Some(at) = at else {
        return false;
    };
    let to = (at + if next { 1 } else { count - 1 }) % count;
    pick(s, to, choices.swap_remove(to).pick, tx);
    true
}

fn question_intent(s: &App, agent: &str, bot: &Bot) -> Option<Intent> {
    if bot.run.is_some() || !matches!(bot.standing, Some(rules::Standing::NoBot { .. })) {
        return None;
    }
    let accounts = &s.data.own_bots.accounts;
    let owner = bot.question.owner(accounts)?;
    Some(Intent::new(
        agent,
        bot,
        Action::Create(owner, accounts.own.clone()),
    ))
}

/// Continue on GitHub: authorizes one new setup for the selected owner.
fn go_on(s: &mut App, drawn: Option<&Intent>, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let ready = bot(s, tx.window_key()).is_some_and(|bot| {
        bot.run.is_none() && bot.question.owner(&s.data.own_bots.accounts).is_some()
    });
    if !ready {
        return;
    }
    if !s.sample() {
        let current = opened(s, tx.window_key())
            .and_then(|sheet| question_intent(s, &sheet.original.id, bot(s, tx.window_key())?));
        if let Some(intent) = drawn.filter(|drawn| current.as_ref() == Some(*drawn)) {
            source::perform(s, intent, CONTINUE, tx);
        }
        return;
    }
    // Sample windows can show the next drawing without running the helper.
    if let Some(bot) = bot_mut(s, tx.window_key()) {
        let run = Run::new();
        to_button(&run, tx);
        bot.run = Some(run);
        tx.instant();
    }
}

/// The keyboard goes to the button Return is meant for, or to the sheet while
/// the step has none.
fn to_button(run: &Run, tx: &mut Tx) {
    let to = run
        .buttons()
        .last()
        .map_or(SURFACE, |button| button_key(*button));
    crate::ui::focus_when_shown(tx, to);
}

fn step_intent(s: &App, agent: &str, bot: &Bot, button: RunButton) -> Option<Intent> {
    let run = bot.run.as_ref()?;
    if !run.buttons().contains(&button) {
        return None;
    }
    let accounts = &s.data.own_bots.accounts;
    let action = match button {
        RunButton::Continue if !source::running(s, agent) => {
            Action::Continue(source::slug(bot)?.into())
        }
        RunButton::StartAgain if run.end.is_none() && source::has_page(s, agent) => {
            Action::StopCreate
        }
        RunButton::StartAgain if run.end.is_some() && !source::running(s, agent) => {
            Action::Restart(bot.question.owner(accounts)?, accounts.own.clone())
        }
        RunButton::OpenPageAgain if source::has_page(s, agent) => Action::Reopen(run.at),
        RunButton::ShowRequest | RunButton::ShowRequestAgain => {
            Action::Approval(source::card(s, agent, bot)?)
        }
        RunButton::OpenThatPage => Action::AppsPage,
        RunButton::OpenUpdates => Action::Updates,
        _ => return None,
    };
    Some(Intent::new(agent, bot, action))
}

fn ask_owner_again(s: &mut App, tx: &mut Tx) {
    if let Some(bot) = bot_mut(s, tx.window_key()) {
        bot.run = None;
        bot.run_slug = None;
        source::question(s);
        tx.instant();
    }
}

fn press(s: &mut App, button: RunButton, drawn: Option<&Intent>, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    if !bot(s, tx.window_key())
        .and_then(|bot| bot.run.as_ref())
        .is_some_and(|run| run.buttons().contains(&button))
    {
        return;
    }
    if !s.sample() {
        let current = opened(s, tx.window_key())
            .and_then(|sheet| step_intent(s, &sheet.original.id, bot(s, tx.window_key())?, button));
        if current.as_ref() != drawn {
            return;
        }
        if let Some(intent) = drawn {
            source::perform(s, intent, button_key(button), tx);
        } else if button == RunButton::TryAgain
            || (button == RunButton::StartAgain
                && bot(s, tx.window_key())
                    .is_some_and(|bot| bot.run.as_ref().is_some_and(|run| run.end.is_some())))
        {
            ask_owner_again(s, tx);
        } else if matches!(button, RunButton::Done | RunButton::Close) {
            leave(s, tx);
        }
        return;
    }
    match button {
        RunButton::Done | RunButton::Close => leave(s, tx),
        RunButton::StartAgain
            if bot(s, tx.window_key())
                .is_some_and(|bot| bot.run.as_ref().is_some_and(|run| run.end.is_none())) =>
        {
            ask_owner_again(s, tx)
        }
        RunButton::StartAgain | RunButton::Continue | RunButton::TryAgain => {
            let Some(run) = bot_mut(s, tx.window_key()).and_then(|bot| bot.run.as_mut()) else {
                return;
            };
            if run.press(button) {
                to_button(run, tx);
                tx.instant();
            }
        }
        // These open a page of GitHub's or the request's card, which the
        // sheet can't do yet.
        RunButton::OpenPageAgain
        | RunButton::OpenThatPage
        | RunButton::ShowRequest
        | RunButton::ShowRequestAgain
        | RunButton::OpenUpdates => {}
    }
}

/// Return while the keyboard is on the sheet itself presses the step's main
/// button, as when that button came after the keyboard did.
pub(super) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key != Key::Enter || ev.mods != Mods::default() || tx.focused() != Some(SURFACE) {
        return false;
    }
    let button = bot(s, tx.window_key())
        .and_then(|bot| bot.run.as_ref())
        .and_then(|run| run.buttons().last().copied());
    let Some(button) = button else {
        return false;
    };
    if !s.sample() && !matches!(button, RunButton::Done | RunButton::Close) {
        return false;
    }
    press(s, button, None, tx);
    true
}

fn steps(s: &InWindow, agent: &str, bot: &Bot, run: &Run, name: &str) -> (El, Foot) {
    let lines = run
        .steps(name, bot.login.as_deref())
        .into_iter()
        .enumerate();
    let body = col()
        .key(STEPS)
        .role("list")
        .w_full()
        .min_w(0.)
        .px(INSET)
        .pt(S16)
        .pb(S4)
        .children(lines.map(|(at, step)| step_row(s, agent, bot, at, step)));
    let mut foot = Foot::new([]);
    foot.note = run.goes_on(name);
    (body, foot)
}

fn step_row(s: &InWindow, agent: &str, bot: &Bot, at: usize, step: rules::StepLine) -> El {
    let p = &s.palette;
    let spoken = step.spoken();
    let style = if step.mark == Mark::Now {
        TextStyle {
            weight: MEDIUM,
            ..BODY
        }
    } else {
        BODY
    };
    let ink = if step.mark == Mark::Later {
        p.ink_3
    } else {
        p.ink
    };
    let main = step.buttons.last().copied();
    let buttons = step.buttons.into_iter().map(|one| {
        let intent = step_intent(s, agent, bot, one);
        let enabled = s.sample()
            || intent.is_some()
            || matches!(
                one,
                RunButton::Done | RunButton::Close | RunButton::TryAgain
            )
            || (one == RunButton::StartAgain && step.mark == Mark::Failed);
        let weight = if Some(one) == main && one.main() {
            Weight::Primary
        } else {
            Weight::Plain
        };
        if !enabled {
            use crate::ui::action::{Size, waiting_face};
            let label = one.label();
            let (face, _) = waiting_face(p, label, label, weight, Size::Form, 240.);
            return face.key(button_key(one)).tab_index(BODY_TAB);
        }
        let control = button(
            s,
            button_key(one),
            one.label(),
            weight,
            true,
            move |s, tx| {
                press(s, one, intent.as_ref(), tx);
            },
        )
        .into_control();
        if Some(one) == main {
            control.autofocus()
        } else {
            control
        }
    });
    row()
        .key(format!("own-bot-step-{at}"))
        .w_full()
        .min_w(0.)
        .min_h(STEP_HEIGHT)
        // A reason of two lines fills the step exactly, and a longer one keeps
        // this distance from the next step.
        .pb(S10)
        .gap(S10)
        .items_start()
        .child(mark(s, step.mark))
        .child(
            row()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .gap(S16)
                .center_y()
                .child(
                    col()
                        .role("listitem")
                        .label(spoken)
                        .grow(1.)
                        .min_w(0.)
                        .min_h(STEP_WORDS)
                        .shrink()
                        .gap(S2)
                        .child(words(step.words, style, ink))
                        .children(step.line.map(|line| words(line, TEXT, p.ink_2))),
                )
                .child(row().gap(S8).shrink_by(0.).children(buttons)),
        )
}

fn mark(s: &App, mark: Mark) -> El {
    let p = &s.palette;
    let (glyph, ink) = match mark {
        Mark::Done => (&icons::CHECK, p.ok),
        Mark::Now => (&icons::CIRCLE_DASHED, p.ink),
        Mark::Failed => (&icons::CIRCLE_ALERT, p.danger),
        Mark::Later => (&icons::CIRCLE_DASHED, p.ink_4),
    };
    el().size(18., 18.)
        .center()
        .child(icon(glyph, 16., ink))
        .a11y_hidden()
}
