//! A chat command's settings, live preview, and input-gated run.

use alfonso_core::gate::{Operation, Press};
use alfonso_core::panes::command_sheet::{self as rules, RunControl};
use alfonso_core::panes::context::summarizer as summarizing;
use alfonso_core::wire::commands::{
    self, AppPreviewRequest, AppRunRequest, AttemptState, Command, Confirmation, Given, Subject,
    Unready,
};
use alfonso_core::wire::summarizer::Summarizer;
use alfonso_core::wire::transcript::Key as ChatKey;
use rune::{Key, KeyEvent, Mods, TextEdit, Tx, WakeKey};
use rune_kit::ComboboxState;
use serde_json::{Map, Value};

use super::one_holder::{By, Held, Landed};
use super::{Dialog, SURFACE};
use crate::shared_clock;
use crate::source::command_reads;
use crate::state::{App, Which, command_hold::Input};

mod draw;
pub(super) use draw::draw;
pub(crate) mod scenes;
#[cfg(test)]
mod tests;

pub(crate) const RUN: &str = "command-run";
const RETRY: &str = "command-try-again";

/// The wake after the last typed letter, one for a window.
const SETTLED: WakeKey = WakeKey::new(0x434d_4453_4554_544c);

pub struct Opened {
    at: crate::source::reach::ChatAt,
    pub(crate) chat: ChatKey,
    subject: Subject,
    module: String,
    command: Command,
    /// Whose chat the command runs on, by id.
    agent: String,
    name: String,
    fields: Vec<Field>,
    /// What the settings were when the sheet opened.
    began: Vec<Given>,
    pub(crate) params: Option<AppPreviewRequest>,
    shown: Option<AppPreviewRequest>,
    settle_at: Option<f64>,
    revision: Option<u64>,
    attempt: Option<String>,
    /// When the chat's last ended "Summarize history" run started, as the
    /// summarizer read held it when this sheet sent its own run: that run's
    /// result is an earlier one, never this run's.
    earlier_run: Option<i64>,
    pub(super) return_focus: Option<String>,
    // Pictures can show progress without starting a hold or authorizing a write.
    pub(crate) picture_progress: Option<f32>,
}

enum Field {
    Typed(TextEdit),
    Toggle(bool),
    Choice(Option<String>, ComboboxState),
    Unset,
}

impl Field {
    fn new(given: Given) -> Self {
        match given {
            Given::Typed(text) => Self::Typed(TextEdit::new(&text)),
            Given::Toggle(on) => Self::Toggle(on),
            Given::Choice(value) => Self::Choice(value, ComboboxState::default()),
            Given::Unset => Self::Unset,
        }
    }

    fn given(&self) -> Given {
        match self {
            Self::Typed(edit) => Given::Typed(edit.text.clone()),
            Self::Toggle(on) => Given::Toggle(*on),
            Self::Choice(value, _) => Given::Choice(value.clone()),
            Self::Unset => Given::Unset,
        }
    }
}

impl Opened {
    /// Whether a setting was changed and the command hasn't run with it.
    pub(super) fn holds_changes(&self) -> bool {
        self.attempt.is_none() && !self.fields.iter().map(Field::given).eq(self.began.clone())
    }

    pub(super) fn left(&self, s: &App) -> bool {
        self.at != s.data.chat_at(&self.agent)
    }

    fn wanted(&self) -> Result<Map<String, Value>, Unready> {
        commands::settings(
            &self.command.args,
            &self.fields.iter().map(Field::given).collect::<Vec<_>>(),
        )
    }

    fn settle(&mut self) {
        self.settle_at = None;
        if let Ok(args) = self.wanted() {
            self.params = Some(AppPreviewRequest::new(
                &self.module,
                &self.command.id,
                self.subject.clone(),
                args,
            ));
        }
    }

    fn ready(&self) -> Option<&AppPreviewRequest> {
        self.params
            .as_ref()
            .filter(|_| !rules::changing(self.params.as_ref(), &self.wanted()))
    }

    fn state<'a>(&self, all: &'a commands::Commands) -> Option<&'a AttemptState> {
        self.attempt
            .as_deref()
            .and_then(|id| all.attempt(id))
            .map(|attempt| &attempt.state)
    }

    /// The command on one chat this sheet runs, which one window at most
    /// shows.
    pub(super) fn held(&self) -> Held {
        held(&self.chat, &self.module, &self.command.id)
    }
}

fn held(chat: &ChatKey, module: &str, id: &str) -> Held {
    Held::Command {
        chat: chat.clone(),
        module: module.to_owned(),
        id: id.to_owned(),
    }
}

/// Opens the sheet for command `id` of `module` on `chat`, its settings at
/// their defaults. Nothing runs until the person runs it from the sheet.
/// Another window showing this command's sheet for the chat is brought to
/// the person instead, with its settings as they stand there
/// ([`App::hand_over`]).
pub(crate) fn open(
    s: &mut App,
    by: By<'_>,
    chat: &ChatKey,
    module: &str,
    id: &str,
    agent: &str,
    return_focus: Option<String>,
) -> bool {
    open_with_rest(s, by, chat, (module, id), agent, return_focus, None).is_some()
}

/// A slash argument fills a new sheet only. An existing sheet keeps its draft.
pub(crate) fn open_with_rest(
    s: &mut App,
    by: By<'_>,
    chat: &ChatKey,
    (module, id): (&str, &str),
    agent: &str,
    return_focus: Option<String>,
    rest: Option<&str>,
) -> Option<Landed> {
    if s.data.out_of_hand(agent) {
        return None;
    }
    s.open_held(&held(chat, module, id), by, |s| {
        sheet(s, chat, (module, id), agent, return_focus, rest)
    })
}

/// A new sheet for command `id` of `module` on `chat`, its settings at
/// their defaults; none while the chat's commands don't list it.
fn sheet(
    s: &mut App,
    chat: &ChatKey,
    (module, id): (&str, &str),
    agent: &str,
    return_focus: Option<String>,
    rest: Option<&str>,
) -> Option<Dialog> {
    let (subject, listed) = command_reads::known(s, chat)?;
    let listed = listed
        .iter()
        .find(|c| c.module == module && c.command.id == id)?;
    let command = listed.command.clone();
    let name = s
        .agent(agent)
        .map_or_else(|| agent.to_owned(), |agent| agent.name.clone());
    let revision = Some(s.data.chat_list_revision(chat));
    let settings = rules::initial_settings(&command.args, rest);
    let mut opened = Opened {
        began: settings.clone(),
        at: s.data.chat_at(agent),
        chat: chat.clone(),
        params: None,
        subject: subject.clone(),
        module: module.into(),
        fields: settings.into_iter().map(Field::new).collect(),
        command,
        agent: agent.to_owned(),
        name,
        revision,
        return_focus,
        shown: None,
        settle_at: None,
        attempt: None,
        earlier_run: None,
        picture_progress: None,
    };
    opened.settle();
    let wanted = opened.wanted();
    // Keep the last preview while the new read is on its way, but do not run on it.
    let all = &mut s.data.commands.all;
    all.refresh_list(&subject);
    all.invalidate(&subject);
    let _ = rules::select_preview(
        all,
        opened.params.as_ref(),
        &mut opened.shown,
        &wanted,
        !opened.fields.is_empty(),
    );
    Some(Dialog::CommandSheet(Box::new(opened)))
}

fn opened(s: &App, which: impl Which) -> Option<&Opened> {
    match s.windows.get(which).dialog.as_ref()? {
        Dialog::CommandSheet(opened) => Some(opened),
        _ => None,
    }
}

fn opened_mut(s: &mut App, which: impl Which) -> Option<&mut Opened> {
    match s.windows.get_mut(which).dialog.as_mut()? {
        Dialog::CommandSheet(opened) => Some(opened),
        _ => None,
    }
}

/// Settles text edits and notices chat changes before the driver's due-read checks.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> (Option<AppPreviewRequest>, bool) {
    // Looked at through a shared borrow first: a mutable borrow of the
    // dialog's cell is a write even when no sheet is open.
    if !matches!(
        &*s.windows.get(tx.window_key()).dialog,
        Some(Dialog::CommandSheet(_))
    ) {
        return (None, false);
    }
    let clock = shared_clock::now(s, tx);
    let Some(Dialog::CommandSheet(opened)) = &mut *s.windows.get_mut(tx.window_key()).dialog else {
        return (None, false);
    };
    let revision = Some(s.data.chat_list_revision(&opened.chat));
    let mut changed = revision != opened.revision;
    if changed {
        opened.revision = revision;
        s.data.commands.all.invalidate(&opened.subject);
    }
    match opened.settle_at {
        Some(at) if clock.seconds() >= at => {
            opened.settle();
            changed = true;
        }
        // A sheet that came from another window has no wake here yet.
        Some(at) => tx.wake_at_key(SETTLED, clock.wake(at)),
        None => {}
    }
    let wanted = opened.wanted();
    let _ = rules::select_preview(
        &s.data.commands.all,
        opened.params.as_ref(),
        &mut opened.shown,
        &wanted,
        !opened.fields.is_empty(),
    );
    (opened.params.clone(), changed)
}

fn edited(s: &mut App, typing: bool, tx: &mut Tx) {
    s.cancel_command_hold(tx.window_key());
    let clock = shared_clock::now(s, tx);
    let Some(opened) = opened_mut(s, tx.window_key()) else {
        return;
    };
    if typing {
        let at = clock.seconds() + rules::SETTLE.as_secs_f64();
        opened.settle_at = Some(at);
        tx.wake_at_key(SETTLED, clock.wake(at));
    } else {
        opened.settle();
    }
    tx.instant();
}

fn dispatch(s: &mut App, which: impl Which, request: AppRunRequest) {
    let earlier = opened(s, which)
        .and_then(|opened| summarizer(s, opened))
        .and_then(summarizing::ended_run);
    if let Some(opened) = opened_mut(s, which) {
        opened.attempt = Some(request.request_id.clone());
        opened.earlier_run = earlier;
        let agent = opened.agent.clone();
        command_reads::run(s, &agent, request);
    }
}

/// The chat's summarizer as last read, once a read has answered. The
/// "Summarize history" sheet shows from it how far its run has got.
fn summarizer<'a>(s: &'a App, opened: &Opened) -> Option<&'a Summarizer> {
    let session = s.data.runners.context_ref(opened.chat.clone())?;
    s.data.summarizer(&session)?.as_ref().ok()
}

fn press(s: &mut App, tx: &mut Tx) {
    let Some(opened) = opened(s, tx.window_key()) else {
        return;
    };
    let all = &s.data.commands.all;
    if commands::confirmation(&opened.command) != Confirmation::Press
        || opened.left(s)
        || matches!(opened.state(all), Some(AttemptState::Answered(_)))
    {
        return;
    }
    let Some(operation) = opened
        .ready()
        .and_then(|params| rules::operation(all, params))
    else {
        return;
    };
    let operation = opened.at.place.operation(Some(&opened.chat), operation);
    if s.allows(RUN, &operation, tx)
        && let Some(request) = opened_mut(s, tx.window_key())
            .and_then(|opened| opened.ready().cloned())
            .and_then(|params| s.data.commands.all.run_request(&params))
    {
        dispatch(s, tx.window_key(), request);
        tx.instant();
    }
}

fn retry(s: &mut App, tx: &mut Tx) {
    let Some(opened) = opened(s, tx.window_key()).filter(|opened| !opened.left(s)) else {
        return;
    };
    let Some(id) = opened.attempt.as_deref() else {
        return;
    };
    let all = &s.data.commands.all;
    let Some(request) = all.try_again_request(id) else {
        return;
    };
    let operation = opened
        .at
        .place
        .operation(Some(&opened.chat), rules::bound_operation(&request, true));
    if s.allows(RETRY, &operation, tx) {
        dispatch(s, tx.window_key(), request);
        tx.instant();
    }
}

pub(crate) fn hold_operation(s: &App, which: impl Which) -> Option<Operation> {
    let opened = opened(s, which)?;
    if opened.left(s)
        || !matches!(
            commands::confirmation(&opened.command),
            Confirmation::Hold
                | Confirmation::HoldThenModuleApproval
                | Confirmation::HoldThenConfirm
        )
        || matches!(
            opened.state(&s.data.commands.all),
            Some(AttemptState::Answered(_))
        )
    {
        return None;
    }
    let operation = rules::operation(&s.data.commands.all, opened.ready()?)?;
    Some(opened.at.place.operation(Some(&opened.chat), operation))
}

fn down(s: &mut App, input: Input, press: Press, tx: &mut Tx) {
    if let Some(operation) = hold_operation(s, tx.window_key()) {
        s.begin_command_hold(operation, input, press, tx);
    }
}

/// Recheck the preview version the hold authorized, not just the command id.
pub(crate) fn finish_hold(s: &mut App, which: impl Which, authorized: &Operation) {
    if hold_operation(s, which).as_ref() != Some(authorized) {
        return;
    }
    let Some(params) = opened(s, which).and_then(Opened::ready) else {
        return;
    };
    if let Some(request) = s.data.commands.all.run_request(params) {
        dispatch(s, which, request);
    }
}

fn input(key: &Key) -> Option<Input> {
    match key {
        Key::Enter => Some(Input::Enter),
        Key::Text(words) if words == " " => Some(Input::Space),
        _ => None,
    }
}

pub(super) fn key(s: &mut App, event: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(input) = input(&event.key) else {
        return false;
    };
    if event.mods != Mods::default() || tx.focused() != Some(SURFACE) {
        return false;
    }
    if tx.key_repeat() {
        return true;
    }
    let Some(opened) = opened(s, tx.window_key()) else {
        return false;
    };
    let all = &s.data.commands.all;
    match rules::footer(
        &opened.command,
        &opened.name,
        opened.state(all),
        None,
        false,
    )
    .control
    {
        RunControl::Retry(_) => retry(s, tx),
        RunControl::Press { .. } => press(s, tx),
        // A key-down has a matching key-up; a screen reader's press never takes
        // this path.
        RunControl::Hold { .. } => {
            let press = s.key_press(tx);
            down(s, input, press, tx);
        }
        RunControl::Busy(_) | RunControl::None => return false,
    }
    true
}

pub(super) fn key_up(s: &mut App, event: &KeyEvent, tx: &mut Tx) -> bool {
    let released =
        input(&event.key).is_some_and(|input| s.release_command_hold(tx.window_key(), input));
    if released {
        tx.instant();
    }
    released
}

pub(super) fn before_key(s: &mut App, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.key == Key::Escape && event.mods == Mods::default() {
        if !tx.key_repeat() {
            if tx.focus_within("command-settings") {
                crate::ui::focus(tx, SURFACE);
            } else {
                super::close(s, tx);
            }
        }
        return true;
    }
    false
}
