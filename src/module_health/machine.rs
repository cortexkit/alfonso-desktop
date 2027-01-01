//! The paused-computer page takes the whole window. The progress and the
//! question are shared; a window's masked editors never belong to that feed.

use alfonso_core::gate::Operation;
use alfonso_core::panes::welcome::machine::{self as rules, run as words};
use alfonso_core::sign_ins::key_import;
use alfonso_core::stack::machine::stream::{self, Answer, Question, Way};
use alfonso_core::stack::machine::{Choice, State};
use alfonso_core::wire::recovery::WORD_COUNT;
use rune::{El, Key, KeyEvent, Mods, TextEdit, Tx, col, row};

use crate::shown::Shown;
use crate::source::{machine as source, screen_reader};
use crate::state::{App, InWindow, WindowId};
use crate::ui::{
    self,
    action::{self, Size, Weight},
    scale::{self, CONTROL_REGULAR, S8, S12, S16, S24},
    secret_words::{self, Marks, SecretWords},
};

use super::welcome;

pub(crate) mod scenes;
#[cfg(test)]
mod tests;

const PAGE: &str = "machine-switch";
const WORD: &str = "machine-word";
const PASSWORD: &str = "machine-password";
pub(crate) const START: &str = "machine-replace";
pub(crate) const CONTINUE: &str = "machine-continue";
pub(crate) const NO_KEY: &str = "machine-no-key";
const CLOSE: &str = "machine-close";
const WAYS: &str = "machine-change-way";
const CLOSE_WORDS: &str = "Close Alfonso";

#[derive(Default)]
pub(crate) struct Window {
    fields: Shown<Option<Box<Fields>>>,
    discard: TextEdit,
    active: bool,
    spoken: Option<String>,
}

impl Drop for Window {
    fn drop(&mut self) {
        secret_words::wipe(&mut self.discard);
    }
}

impl Window {
    pub(crate) fn closed(&mut self) {
        *self.fields = None;
        secret_words::wipe(&mut self.discard);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Prompt {
    run: u64,
    question: u64,
    revision: u64,
}

struct Fields {
    generation: u64,
    prompt: Prompt,
    changes: u64,
    words: SecretWords,
    typing: Option<usize>,
    password: TextEdit,
    use_password: bool,
    input_problem: bool,
}

impl Fields {
    fn new(run: u64, revision: u64, generation: u64, question: &Question) -> Self {
        let mut words = SecretWords::default();
        words.ready(WORD_COUNT);
        Self {
            generation,
            prompt: Prompt {
                run,
                question: question.id,
                revision,
            },
            changes: 0,
            words,
            typing: None,
            password: TextEdit::default().secure(),
            use_password: !question.ways.contains(&Way::RecoveryKey),
            input_problem: false,
        }
    }

    fn can_send(&self) -> bool {
        if self.use_password {
            !self.password.text.is_empty()
        } else {
            self.words.typed() == WORD_COUNT
        }
    }
}

impl std::fmt::Debug for Fields {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("MachineFields(<redacted>)")
    }
}

impl Drop for Fields {
    fn drop(&mut self) {
        secret_words::wipe(&mut self.password);
    }
}

fn fields(s: &App, which: WindowId) -> Option<&Fields> {
    s.windows.find(which)?.machine.fields.as_deref()
}

fn fields_mut(s: &mut App, which: WindowId) -> Option<&mut Fields> {
    s.windows.find_mut(which)?.machine.fields.as_deref_mut()
}

pub(super) fn poll(s: &mut App, tx: &mut Tx) {
    let now = crate::gate::now(s);
    if let Some(deadline) = s.data.machine.run.as_ref().and_then(words::Run::deadline) {
        if deadline <= now {
            if let Some(run) = &mut s.data.machine.run {
                run.settle(now);
            }
        } else {
            tx.wake_after(deadline.saturating_duration_since(now));
        }
    }
    let keep = s
        .data
        .machine
        .run
        .as_ref()
        .filter(|run| run.keep_fields)
        .map(|run| run.field_generation);
    let shown = matches!(super::page(s), Some(super::Page::Machine));
    let editor_allowed = shown
        && s.data.machine.held.is_some()
        && !s.run().looks_only()
        && !s.run().draws_pictures();
    let serial = s.data.machine.run_serial;
    for window in s.windows.iter_mut() {
        if !window.machine.discard.text.is_empty() {
            secret_words::wipe(&mut window.machine.discard);
        }
        if window.machine.fields.as_ref().is_some_and(|fields| {
            !editor_allowed
                || window.looks_only()
                || keep != Some(fields.generation)
                || serial != fields.prompt.run
        }) {
            *window.machine.fields = None;
        }
    }
    let window = s.windows.id_of(tx.window_key());
    let state = s.windows.get_mut(window);
    let active = *state.window_active;
    let returned =
        active && !state.machine.active && !state.looks_only() && s.data.machine.run.is_none();
    if state.machine.active != active {
        state.machine.active = active;
    }
    let mut focus = None;
    let line = if let Some(run) = &s.data.machine.run {
        if let Some(question) = &run.question {
            if editor_allowed && !state.looks_only() {
                let slot = &mut state.machine.fields;
                match slot.as_ref() {
                    None => {
                        let new = Fields::new(
                            serial,
                            run.question_revision,
                            run.field_generation,
                            question,
                        );
                        focus = Some(new.use_password);
                        **slot = Some(Box::new(new));
                    }
                    Some(fields) if fields.prompt.revision != run.question_revision => {
                        if let Some(fields) = slot.as_mut() {
                            fields.prompt.question = question.id;
                            fields.prompt.revision = run.question_revision;
                            fields.input_problem = false;
                            secret_words::wipe(&mut fields.password);
                            fields.use_password = if fields.use_password {
                                question.ways.contains(&Way::Password)
                            } else {
                                !question.ways.contains(&Way::RecoveryKey)
                            };
                            focus = Some(fields.use_password);
                        }
                    }
                    _ => {}
                }
            }
            question.again.map(words::retry_reason).map(str::to_owned)
        } else {
            run.phase.clone()
        }
    } else {
        None
    };
    if let Some(password) = focus {
        crate::ui::focus_when_shown(
            tx,
            if password {
                PASSWORD.into()
            } else {
                secret_words::field_key(WORD, 0)
            },
        );
    }
    if state.machine.spoken != line {
        state.machine.spoken = line.clone();
        if active && let Some(line) = line {
            screen_reader::announce(s, tx, &line);
        }
    }
    if returned {
        source::refresh(s);
    }
}

pub(super) fn draw(s: &InWindow) -> El {
    let switch = &*s.data.machine;
    if let Some(run) = &switch.run {
        if let Some(question) = &run.question {
            return question_page(s, question, run.question_revision);
        }
        return progress(s, run.phase.as_deref());
    }
    if switch.awaiting_status {
        return progress(s, None);
    }
    let Some(status) = switch
        .held
        .as_ref()
        .map(|held| &held.status)
        .or(switch.reconnected.as_ref())
        .or(switch.preview.as_ref())
    else {
        return progress(s, None);
    };
    let notice = switch.notice.as_ref();
    let update = notice.is_some_and(|notice| notice.update);
    let Some(page) = rules::page(status, update) else {
        return progress(s, None);
    };
    let close_button = button(s, CLOSE, CLOSE_WORDS, false, true);
    let mut buttons = vec![if switch.preview.is_some() {
        close_button
    } else {
        ui::pressable(close_button, close)
    }];
    if let Some(drawn) = switch.offer()
        && let Some((label, rules::Action::Choose(Choice::ReplaceOld))) = page.button
    {
        buttons.push(ui::pressable(
            button(s, START, label, true, true),
            move |s, tx| begin(s, tx, drawn),
        ));
    } else if switch.preview.is_some()
        && let Some((label, rules::Action::Choose(Choice::ReplaceOld))) = page.button
    {
        buttons.push(button(s, START, label, true, true));
    } else if switch.starting
        && let Some((label, rules::Action::Choose(Choice::ReplaceOld))) = page.button
    {
        buttons.push(button(s, START, label, true, false));
    }
    let note = if status.state() == State::OpeningVault && !update {
        Some(words::CLOSE_NOTE)
    } else {
        page.note
    };
    let instruction = (update
        || switch.reconnected.is_none()
            && status.state() == State::Copied
            && status.choice().is_none())
    .then(|| upgrade_instruction(s));
    let message = notice
        .filter(|n| !n.update)
        .map(|n| welcome::trouble(s, &n.sentence).key("machine-trouble"));
    layout(
        s,
        page.title,
        page.reason,
        message.or(instruction),
        buttons,
        note,
    )
}

fn upgrade_instruction(s: &App) -> El {
    let note = welcome::reason(s, words::NEEDS_UPDATE);
    let copy = ui::pressable(
        button(s, "machine-copy-upgrade", "Copy", false, true).label("Copy command"),
        |s, tx| {
            crate::panes::document::outside::copy_text(s, "ck upgrade".into(), tx);
        },
    );
    row()
        .items_center()
        .gap(S8)
        .child(note.shrink().min_w(0.))
        .child(copy)
}

fn button(s: &App, key: &'static str, text: &str, primary: bool, enabled: bool) -> El {
    action::pointer_focus(
        &s.palette,
        text,
        if primary {
            Weight::Primary
        } else {
            Weight::Plain
        },
        Size::Form,
        None,
        enabled,
    )
    .key(key)
}

fn close(s: &mut App, tx: &mut Tx) {
    if crate::placement::quit_requested(s, rune::QuitReason::User, tx) == rune::QuitResponse::Quit {
        tx.quit();
    }
}

fn layout(
    s: &InWindow,
    title: &'static str,
    reason: &str,
    status: Option<El>,
    buttons: Vec<El>,
    note: Option<&str>,
) -> El {
    let p = &s.palette;
    frame(
        s,
        title,
        col()
            .w_full()
            .max_w(scale::MACHINE_PAGE_WIDTH)
            .px(S24)
            .items_center()
            .child(ui::app_icon::page())
            .child(heading(s, title).mt(S16))
            .child(
                welcome::reason(s, reason)
                    .mt(S12)
                    .h(scale::MACHINE_REASON_HEIGHT),
            )
            // The sentence from the command can wrap. Keep a separate slot
            // above the buttons so the longer explanation cannot cover them.
            .child(
                col()
                    .w_full()
                    .min_h(scale::MACHINE_MESSAGE_HEIGHT)
                    .pb(S12)
                    .children(status),
            )
            .child(row().gap(S8).h(CONTROL_REGULAR).children(buttons))
            .child(
                col()
                    .w_full()
                    .h(scale::MACHINE_NOTE_HEIGHT)
                    .mt(S12)
                    .children(note.map(|note| {
                        welcome::centered(note, scale::MACHINE_NOTE_SIZE, ui::REGULAR, p.ink_3)
                    })),
            ),
    )
}

fn progress(s: &InWindow, phase: Option<&str>) -> El {
    let status = phase.map(|phase| {
        let ink = s.palette.ink_2;
        row()
            .gap(S8)
            .items_center()
            .justify_center()
            .child(
                ui::icon(&crate::icons::LOADER_CIRCLE, scale::MACHINE_PHASE_ICON, ink)
                    .a11y_hidden(),
            )
            .child(
                rune::text(phase)
                    .font(scale::BODY)
                    .color(ink)
                    .min_w(0.)
                    .shrink()
                    .wrap(),
            )
    });
    layout(
        s,
        words::SWITCHING,
        words::SWITCHING_REASON,
        status,
        vec![],
        None,
    )
}

fn heading(s: &App, title: &'static str) -> El {
    welcome::centered(
        title,
        scale::MACHINE_TITLE_SIZE,
        ui::SEMIBOLD,
        s.palette.ink,
    )
    .role("heading")
    .label(title)
}

fn frame(s: &InWindow, title: &'static str, contents: El) -> El {
    col()
        .key(PAGE)
        .role("group")
        .label(title)
        .w_full()
        .h_full()
        .center()
        .fill(s.palette.paper)
        .child(welcome::drag_bar("machine-drag"))
        .child(contents)
}

const START_SUMMARY: &str =
    "Use this computer in place of the old computer and start your Fonsos here";

fn begin(s: &mut App, tx: &mut Tx, drawn: u64) {
    let target = screen_reader::Target::new(
        move |s, which| {
            (s.windows.get(which).dialog.is_none() && s.data.machine.offer() == Some(drawn))
                .then(|| source::operation(source::REPLACE, drawn, "replaces_old".into()))
        },
        |_, _| true,
    );
    let press = s.press_kind(START, tx);
    screen_reader::perform(
        s,
        tx,
        START,
        START_SUMMARY.into(),
        press,
        target,
        move |s, _| {
            source::start(&mut s.data.machine, drawn);
        },
    );
}

fn question_page(s: &InWindow, question: &Question, revision: u64) -> El {
    let window = s.id();
    let mut empty = Fields::new(s.data.machine.run_serial, revision, 0, question);
    if s.data.machine.preview.is_some() && !empty.use_password {
        // The layout sample contains only invented words, never the state of
        // a real window. The invalid word shows the red border in the picture.
        let first = if question.again.is_some() {
            "lantrn"
        } else {
            "abandon"
        };
        for (at, word) in [
            first, "orbit", "maple", "velvet", "harbor", "inch", "copper",
        ]
        .into_iter()
        .enumerate()
        {
            empty.words.field(at).text = word.into();
        }
    }
    let key = empty.prompt;
    let actual = fields(s, window).filter(|fields| fields.prompt == key);
    let fields = actual.unwrap_or(&empty);
    let password = fields.use_password;
    let (title, reason) = if password {
        (
            words::PASSWORD_TITLE,
            "Your vault’s password opens your saved keys on this computer.",
        )
    } else {
        (words::WORDS_TITLE, words::WORDS_REASON)
    };
    let edits = if password {
        crate::dialog::recovery_import::masked_field(
            s,
            PASSWORD,
            "Vault password",
            &fields.password,
            actual.is_some(),
            move |s| editor(s, window, key, None),
        )
    } else {
        let typing = fields.typing;
        let marked = |at, text: &str| key_import::marked(text, typing == Some(at));
        let grid = secret_words::marked_grid(
            s,
            &fields.words,
            WORD,
            move |s, at| editor(s, window, key, Some(at)),
            move |_, ev, tx| move_word(ev, tx),
            Marks {
                marked: &marked,
                spoken: key_import::words::NOT_IN_LIST,
                focus: move |s: &mut App, at, on| {
                    if let Some(fields) = fields_mut(s, window).filter(|f| f.prompt == key) {
                        if on {
                            fields.typing = Some(at);
                        } else if fields.typing == Some(at) {
                            fields.typing = None;
                        }
                    }
                },
            },
        );
        if actual.is_none() { grid.inert() } else { grid }
    };
    let answer = |control, label, primary, enabled, choice| {
        let button = button(
            s,
            control,
            label,
            primary,
            enabled || s.data.machine.preview.is_some(),
        );
        if enabled {
            ui::pressable(button, move |s, tx| {
                answer_pressed(s, tx, control, key, choice)
            })
        } else {
            button
        }
    };
    let problem = if fields.input_problem {
        Some("Check what you typed and try again.")
    } else {
        question.again.map(words::retry_reason)
    };
    let both = question.ways.contains(&Way::Password) && question.ways.contains(&Way::RecoveryKey);
    let alternate = if password {
        "Use the recovery key"
    } else {
        words::PASSWORD_LINK
    };
    frame(
        s,
        title,
        col()
            .w_full()
            .max_w(scale::MACHINE_QUESTION_WIDTH)
            .px(S24)
            .gap(scale::MACHINE_QUESTION_GAP)
            .items_center()
            .child(heading(s, title))
            .child(welcome::reason(s, reason))
            .child(
                col()
                    .w_full()
                    .min_h(S24)
                    .children(problem.map(|problem| welcome::trouble(s, problem))),
            )
            .child(edits)
            .child(
                row()
                    .gap(S8)
                    .child(answer(
                        NO_KEY,
                        words::NO_WORDS,
                        false,
                        actual.is_some(),
                        Pick::NoKey,
                    ))
                    .child(answer(
                        CONTINUE,
                        "Continue",
                        true,
                        actual.is_some_and(Fields::can_send),
                        if password {
                            Pick::Password
                        } else {
                            Pick::Words
                        },
                    )),
            )
            .children((both && actual.is_some()).then(|| {
                ui::pressable(button(s, WAYS, alternate, false, true), move |s, tx| {
                    if let Some(fields) =
                        fields_mut(s, window).filter(|fields| fields.prompt == key)
                    {
                        fields.use_password = !password;
                        fields.changes += 1;
                        fields.input_problem = false;
                        secret_words::wipe(&mut fields.password);
                        ui::focus_when_shown(
                            tx,
                            if password {
                                secret_words::field_key(WORD, 0)
                            } else {
                                PASSWORD.to_owned()
                            },
                        );
                    }
                })
            }))
            .child(welcome::centered(
                words::NO_WORDS_NOTE,
                scale::MACHINE_NOTE_SIZE,
                ui::REGULAR,
                s.palette.ink_3,
            )),
    )
}

fn editor(s: &mut App, window: WindowId, prompt: Prompt, index: Option<usize>) -> &mut TextEdit {
    let window = &mut s.windows.get_mut(window).machine;
    // Rune can finish an input-method edit after the field has disappeared.
    // It may not go into a new question or the app's general spare editor.
    if window
        .fields
        .as_ref()
        .is_some_and(|fields| fields.prompt == prompt)
    {
        let fields = window
            .fields
            .as_mut()
            .expect("the matching question has editors");
        fields.changes += 1;
        fields.input_problem = false;
        return match index {
            Some(at) => fields.words.field(at),
            None => &mut fields.password,
        };
    }
    secret_words::wipe(&mut window.discard);
    &mut window.discard
}

fn move_word(event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.mods != Mods::default() {
        return false;
    }
    let by = match event.key {
        Key::Up => -4,
        Key::Down => 4,
        _ => return false,
    };
    let Some(at) = tx.focused().and_then(|key| {
        key.strip_prefix(WORD)?
            .strip_prefix('-')?
            .parse::<usize>()
            .ok()
    }) else {
        return false;
    };
    if let Some(next) = at.checked_add_signed(by).filter(|next| *next < WORD_COUNT) {
        ui::focus(tx, secret_words::field_key(WORD, next));
    }
    true
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pick {
    Words,
    Password,
    NoKey,
}

impl Pick {
    fn tag(self) -> &'static str {
        match self {
            Self::Words => "recovery_key",
            Self::Password => "password",
            Self::NoKey => "no_key",
        }
    }

    fn summary(self) -> &'static str {
        match self {
            Self::Words => "Open your saved keys on this computer with the recovery key",
            Self::Password => "Open your saved keys on this computer with the vault password",
            Self::NoKey => "Continue without a key and keep your Fonsos paused here",
        }
    }
}

fn answer_operation(s: &App, which: WindowId, prompt: Prompt, pick: Pick) -> Option<Operation> {
    if s.windows.get(which).dialog.is_some() {
        return None;
    }
    if s.data.machine.run_serial != prompt.run {
        return None;
    }
    let question = s
        .data
        .machine
        .run
        .as_ref()
        .filter(|run| run.question_revision == prompt.revision)?
        .question
        .as_ref()
        .filter(|question| question.id == prompt.question)?;
    let fields = fields(s, which).filter(|fields| fields.prompt == prompt)?;
    let ready = match pick {
        Pick::Words => {
            !fields.use_password && fields.can_send() && question.ways.contains(&Way::RecoveryKey)
        }
        Pick::Password => {
            fields.use_password && fields.can_send() && question.ways.contains(&Way::Password)
        }
        Pick::NoKey => true,
    };
    let held = s.data.machine.held.as_ref()?;
    let operation = source::operation(
        source::ANSWER,
        held.revision,
        format!(
            "{}:{}:{}:{}:{}",
            prompt.run,
            prompt.question,
            prompt.revision,
            pick.tag(),
            fields.changes
        ),
    );
    (ready && s.data.machine.scope_for(&operation).is_some()).then_some(operation)
}

fn answer_pressed(s: &mut App, tx: &mut Tx, control: &'static str, prompt: Prompt, pick: Pick) {
    let window = s.windows.id_of(tx.window_key());
    if pick == Pick::Words
        && let Some(at) = fields(s, window).and_then(|fields| {
            fields
                .words
                .first_marked(|text| key_import::marked(text, false))
        })
    {
        if let Some(fields) = fields_mut(s, window) {
            fields.typing = None;
        }
        screen_reader::announce(
            s,
            tx,
            &format!("Word {}: {}", at + 1, key_import::words::NOT_IN_LIST),
        );
        return;
    }
    let target = screen_reader::Target::new(
        move |s, which| answer_operation(s, which, prompt, pick),
        |_, _| true,
    );
    let press = s.press_kind(control, tx);
    screen_reader::perform(
        s,
        tx,
        control,
        pick.summary().into(),
        press,
        target,
        move |s, tx| send(s, tx, prompt, pick),
    );
}

fn send(s: &mut App, tx: &mut Tx, prompt: Prompt, pick: Pick) {
    let window = s.windows.id_of(tx.window_key());
    let (Some(question), Some(fields)) = (
        s.data
            .machine
            .run
            .as_ref()
            .filter(|run| run.question_revision == prompt.revision)
            .and_then(|run| run.question.as_ref())
            .filter(|q| q.id == prompt.question && s.data.machine.run_serial == prompt.run),
        fields(s, window).filter(|fields| fields.prompt == prompt),
    ) else {
        return;
    };
    let wire = match pick {
        Pick::Words => stream::answer_line(question, &Answer::RecoveryKey(&fields.words.joined())),
        Pick::Password => stream::answer_line(question, &Answer::Password(&fields.password.text)),
        Pick::NoKey => stream::answer_line(question, &Answer::NoKey),
    };
    if let Ok(line) = wire {
        if source::answer(
            &mut s.data.machine,
            prompt.question,
            line,
            pick == Pick::NoKey,
        ) && pick == Pick::NoKey
        {
            for window in s.windows.iter_mut() {
                *window.machine.fields = None;
            }
        }
    } else if let Some(fields) = fields_mut(s, window) {
        fields.input_problem = true;
    }
}
