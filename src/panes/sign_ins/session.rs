use alfonso_core::sign_ins::{
    state::{Panel, PanelPhase, WriteId},
    words::{self, AccountQuestion, PanelWords},
};
use alfonso_core::wire::{
    login::{Mode, create::KeyText},
    sealed::{LoginSubmission, SecretText},
};
use rune::{El, Key, KeyEvent, Mods, TextEdit, TextStyle, Tx, col, row, text_input};

use super::personal::BROWSER_STEP;
use super::{actions, key_form, list::command, other_account};
use crate::panes::ask_dialog::approval_view::spoken;
use crate::panes::{LINE_HEIGHT, flows::line};
use crate::state::App;
use crate::ui::action::{Size, Weight};
use crate::ui::scale::{BODY, RADIUS_CONTROL, S6, S8, S10};
use crate::ui::{REGULAR, SEMIBOLD, key_cap};

pub(super) const SECRET: &str = "sign-ins-secret";
pub(super) const SUBMIT: &str = "sign-ins-submit";
pub(super) const PAGE: &str = "sign-ins-open-browser";
pub(super) const COPY_LINK: &str = "sign-ins-copy-link";
pub(super) const COPY: &str = "sign-ins-copy-code";
pub(super) const RETRY: &str = "sign-ins-retry";
pub(super) const CLOSE: &str = "sign-ins-close";

pub(super) struct SecretEdit {
    pub(super) text: TextEdit,
    owner: Option<WriteId>,
}

impl Default for SecretEdit {
    fn default() -> Self {
        Self {
            text: TextEdit::default().secure(),
            owner: None,
        }
    }
}

impl SecretEdit {
    fn take(&mut self, id: WriteId) -> Option<SecretText> {
        let owner = self.owner.take();
        let value = self.drain();
        (owner == Some(id)).then_some(value)
    }

    /// What was typed for `id`, as a request that takes the key's text
    /// holds it; none when it was typed for another start. The field is left
    /// empty either way.
    pub(super) fn take_key(&mut self, id: WriteId) -> Option<KeyText> {
        let owner = self.owner.take();
        let value = KeyText::new(std::mem::take(&mut self.text.text));
        self.text = TextEdit::default().secure();
        (owner == Some(id)).then_some(value)
    }

    /// Puts back `kept`, a key that was sent and not saved, as if it had been
    /// typed for `id`.
    pub(super) fn put_back(&mut self, id: WriteId, kept: KeyText) {
        self.clear();
        self.text = TextEdit::new(kept.into_field()).secure();
        self.owner = Some(id);
    }

    /// Keeps what was typed for an earlier start for `id`, the start that
    /// follows it.
    pub(super) fn carry_over(&mut self, id: WriteId) {
        if self.owner.is_some() {
            self.owner = Some(id);
        }
    }

    fn drain(&mut self) -> SecretText {
        let value = SecretText::new(std::mem::take(&mut self.text.text));
        self.text = TextEdit::default().secure();
        value
    }

    pub(super) fn clear(&mut self) {
        self.owner = None;
        drop(self.drain());
    }

    pub(super) fn empty(&self) -> bool {
        self.text.text.is_empty()
    }

    pub(super) fn belongs_to(&self, id: Option<WriteId>) -> bool {
        self.owner.is_some() && self.owner == id
    }

    pub(super) fn editor(&mut self, id: WriteId) -> &mut TextEdit {
        if self.owner != Some(id) {
            self.clear();
            self.owner = Some(id);
        }
        &mut self.text
    }
}

impl Drop for SecretEdit {
    fn drop(&mut self) {
        drop(SecretText::new(std::mem::take(&mut self.text.text)));
    }
}

pub(super) struct Face<'a> {
    pub id: Option<WriteId>,
    pub phase: PanelPhase,
    pub words: Option<PanelWords>,
    /// Whether another account may replace the saved one, asked in place of
    /// everything else here.
    pub question: Option<&'a AccountQuestion>,
    pub account_id: Option<&'a str>,
    pub problem: Option<&'a str>,
    pub code: Option<&'a str>,
    pub page: bool,
    pub copy_link: bool,
    pub verification: Option<&'a str>,
    pub retry: Option<&'static str>,
    pub submit: Option<LoginSubmission>,
    pub sample_key: bool,
    /// Whether the sign-in is made with the person's own OAuth app.
    pub personal: bool,
    /// Where a person makes this key and the provider's name, for a key step
    /// that offers a link to that page. A sign-in step, a field that isn't a
    /// key, or a key step with no address from the service has none.
    pub key_url: Option<&'a str>,
    pub key_provider: Option<&'a str>,
    /// What a person reads before typing the provider's key on a key step,
    /// from the catalog entry for that key. Drawn above the field's label
    /// and under the form's own explanation; never asked for anything.
    pub key_note: Option<&'a str>,
}

pub(super) struct RetryFace {
    id: WriteId,
    phase: PanelPhase,
    words: Option<PanelWords>,
    problem: Option<String>,
    account_id: Option<String>,
    key_note: Option<String>,
    label: &'static str,
}

impl RetryFace {
    fn of(panel: &Panel, key_note: Option<&str>) -> Option<Self> {
        Some(Self {
            id: panel.id(),
            phase: panel.phase().clone(),
            words: panel.words(),
            problem: panel.problem().map(str::to_owned),
            account_id: panel.account_id().map(str::to_owned),
            key_note: key_note.map(str::to_owned),
            label: panel.start_again_label()?,
        })
    }
}

impl<'a> From<&'a Panel> for Face<'a> {
    fn from(panel: &'a Panel) -> Self {
        Self {
            id: Some(panel.id()),
            phase: panel.phase().clone(),
            words: panel.words(),
            question: panel.account_question(),
            account_id: panel.account_id(),
            problem: panel.problem(),
            code: panel.device_code(),
            page: panel.page().is_some(),
            copy_link: panel.copy_link().is_some(),
            verification: panel.verification_page(),
            retry: panel.start_again_label(),
            submit: panel.submission(),
            sample_key: false,
            personal: panel.opening().is_some(),
            key_url: None,
            key_provider: None,
            key_note: None,
        }
    }
}

pub(super) fn row_face<'a>(s: &'a App, row: &str) -> Option<Face<'a>> {
    let view = &s.panes.sign_ins;
    view.vault
        .panel()
        .filter(|panel| panel.row_id() == Some(row))
        .map(|panel| Face {
            key_note: view.vault.panel_key_note(panel),
            ..Face::from(panel)
        })
        .and_then(|mut face| {
            let Some(start) = view
                .row_feedback
                .start
                .as_ref()
                .filter(|start| start.at.id == row && Some(start.id) == face.id)
            else {
                return Some(face);
            };
            let super::row_feedback::From::Retry(retry) = &start.from else {
                return None;
            };
            face.id = Some(retry.id);
            face.phase = retry.phase.clone();
            face.words = retry.words.clone();
            face.problem = retry.problem.as_deref();
            face.account_id = retry.account_id.as_deref();
            face.key_note = retry.key_note.as_deref();
            face.retry = Some(retry.label);
            Some(face)
        })
        .or_else(|| view.preview.and_then(|scene| scene.session(row)))
}

/// The key of the box the sign-in `id` is drawn in, in pane `pane`.
pub(super) fn step_key(pane: u64, id: Option<WriteId>) -> String {
    format!("sign-ins-{pane}-session-{id:?}")
}

pub(super) fn draw(s: &App, pane: u64, face: Face<'_>) -> El {
    let Face {
        id,
        phase,
        words: wording,
        question,
        account_id,
        problem,
        code,
        page,
        copy_link: can_copy_link,
        verification,
        retry,
        submit,
        sample_key,
        personal,
        key_url,
        key_provider,
        key_note,
    } = face;
    if let (Some(id), Some(question)) = (id, question) {
        return other_account::draw(s, pane, id, question);
    }
    let p = &s.palette;
    let key_face = matches!(
        phase,
        PanelPhase::Live(Mode::Key)
            | PanelPhase::Failed {
                key_rejected: true,
                ..
            }
    );
    let failure = matches!(
        phase,
        PanelPhase::Failed {
            key_rejected: false,
            ..
        } | PanelPhase::UnknownMode
    );
    let title = wording
        .as_ref()
        .map_or(words::SIGNING_IN, |w| w.title.as_ref());
    // A sign-in made with the person's own app finishes in the browser on
    // this computer, and takes no address pasted here.
    let browser_only = personal && phase == PanelPhase::Live(Mode::Loopback);
    let edit = match phase {
        _ if browser_only => None,
        PanelPhase::Live(Mode::Key)
        | PanelPhase::Failed {
            key_rejected: true, ..
        } => Some((words::API_KEY, words::KEY_PLACEHOLDER)),
        PanelPhase::Live(Mode::Loopback | Mode::Paste) => {
            Some((words::CALLBACK, words::CALLBACK_PLACEHOLDER))
        }
        _ => None,
    };
    let prefix = step_key(pane, id);
    let dismiss = if failure { words::CLOSE } else { words::CANCEL };
    let feedback = &s.panes.sign_ins.row_feedback;
    let retry_wait = feedback
        .start
        .as_ref()
        .and_then(|start| match &start.from {
            super::row_feedback::From::Retry(retry) if Some(retry.id) == id => Some(start.wait),
            _ => None,
        })
        .unwrap_or_default();
    let submit_face = feedback
        .submit
        .as_ref()
        .filter(|submit| Some(submit.id) == id);
    let submit_wait = submit_face.map(|submit| submit.wait).unwrap_or_default();
    let problem = submit_face.map_or(problem, |submit| submit.previous_problem.as_deref());
    let control = |label, key, face, hint, disabled, pick: fn(&mut App, WriteId, &mut Tx)| {
        action(s, label, key, face, hint, disabled, move |s, tx| {
            if let Some(id) = id {
                pick(s, id, tx);
            }
        })
    };
    // A provider's note stands under the form's own explanation and over
    // the field's label. A key step without one keeps the form's words
    // under the field, as before.
    let key_note = key_note.filter(|_| key_face);
    let explanation = wording
        .as_ref()
        .map(|w| w.text.as_ref())
        .filter(|_| key_note.is_some());
    let under_field = || {
        if !key_face {
            None
        } else if let Some(problem) = problem {
            Some(
                problem_line(s, problem).opacity(if retry_wait.busy() || submit_wait.busy() {
                    0.55
                } else {
                    1.
                }),
            )
        } else if key_note.is_none() {
            Some(note(
                s,
                &wording.as_ref().expect("the key panel has words").text,
            ))
        } else {
            None
        }
    };
    step_box(s, prefix.clone(), title)
        .children(wording.as_ref().filter(|_| !key_face).map(|w| {
            if failure {
                problem_line(s, &w.text)
            } else if browser_only {
                note(s, BROWSER_STEP)
            } else {
                note(s, &w.text)
            }
        }))
        .children(explanation.map(|words| note(s, words)))
        .children(key_note.map(|words| {
            spoken::line(words);
            key_form::note(s, words).key(format!("{prefix}-key-note"))
        }))
        .children(edit.map(|(label, placeholder)| {
            spoken::line(label);
            let sample = TextEdit::new(if sample_key {
                "example-key-for-the-picture"
            } else {
                ""
            })
            .secure();
            let secret = &s.panes.sign_ins.secret;
            let value = if secret.belongs_to(id) {
                &secret.text
            } else {
                &sample
            };
            let mut field = input(s, value, SECRET, label, placeholder)
                .secure()
                .a11y_value(words::HIDDEN_VALUE)
                .focusable(true)
                .on_input_key(move |s: &mut App, event, tx| {
                    if event.mods != Mods::default() {
                        return false;
                    }
                    match event.key {
                        Key::Escape => actions::escape_panel(s, pane, tx),
                        Key::Enter if !tx.key_repeat() => {
                            if let Some(id) = id {
                                submit_secret(s, id, tx);
                            }
                        }
                        Key::Enter => {}
                        _ => return false,
                    }
                    true
                });
            if submit.is_some()
                && let Some(id) = id
            {
                field = field.on_edit(move |s: &mut App| {
                    if s.panes
                        .sign_ins
                        .vault
                        .panel()
                        .is_none_or(|panel| panel.id() != id || panel.submission().is_none())
                    {
                        s.wake_for_poll();
                    }
                    s.panes.sign_ins.secret.editor(id)
                });
            }
            let field = if id.is_none() && key_face {
                field.autofocus()
            } else {
                field
            };
            let link = if key_face {
                let prefix = prefix.clone();
                key_form::link(
                    s,
                    format!("{prefix}-get-a-key"),
                    key_url,
                    key_provider.unwrap_or_default(),
                    None,
                    move |s: &App| {
                        s.panes.sign_ins.vault.panel().is_some_and(|panel| {
                            Some(panel.id()) == id
                                && matches!(
                                    panel.phase(),
                                    PanelPhase::Live(Mode::Key)
                                        | PanelPhase::Failed {
                                            key_rejected: true,
                                            ..
                                        }
                                )
                        })
                    },
                )
            } else {
                None
            };
            field_line_with(s, label, input_row(s, field), link)
        }))
        .children(account_id.filter(|_| key_face).map(|account| {
            spoken::fact(words::ACCOUNT_ID, account);
            field_line(
                s,
                words::ACCOUNT_ID,
                line(account, 13., REGULAR, p.ink)
                    .font(TextStyle::new(13., REGULAR).mono())
                    .min_w(0.)
                    .shrink()
                    .wrap_anywhere(),
            )
        }))
        .children(under_field())
        .children(
            (!failure && !key_face)
                .then_some(problem)
                .flatten()
                .map(|message| problem_line(s, message)),
        )
        .children(verification.map(|address| {
            spoken::line(address);
            line(address, BODY.size, REGULAR, p.ink).wrap_anywhere()
        }))
        .children(code.map(|code| {
            spoken::line(code);
            line(code, 30., SEMIBOLD, p.ink)
                .font(TextStyle::new(30., SEMIBOLD).mono())
                .min_w(0.)
                .wrap_anywhere()
        }))
        .child(
            row()
                .min_w(0.)
                .flex_wrap()
                .center_y()
                .gap(7.)
                .children(retry.map(|label| {
                    action_with_hint(
                        s,
                        super::list::waiting_command(
                            s,
                            (label, "Signing in…"),
                            ENDS,
                            true,
                            retry_wait,
                            move |s: &mut App, tx: &mut Tx| {
                                if let Some(id) = id {
                                    start_again(s, id, tx);
                                }
                            },
                        )
                        .key(RETRY),
                        Some("s"),
                    )
                }))
                .children((edit.is_some() && retry.is_none()).then(|| {
                    let label = if key_face {
                        words::SAVE_KEY
                    } else {
                        words::CONTINUE
                    };
                    let disabled = submit.is_none()
                        || (!sample_key
                            && (!s.panes.sign_ins.secret.belongs_to(id)
                                || s.panes.sign_ins.secret.empty()));
                    action_with_hint(
                        s,
                        super::list::waiting_command(
                            s,
                            (label, "Saving…"),
                            ENDS,
                            !disabled,
                            submit_wait,
                            move |s: &mut App, tx: &mut Tx| {
                                if let Some(id) = id {
                                    submit_secret(s, id, tx);
                                }
                            },
                        )
                        .key(SUBMIT),
                        key_face.then_some("Return"),
                    )
                }))
                // Opening or copying the link and copying the code help with the sign-in
                // rather than end it, so they stay compact.
                .children(
                    code.map(|_| {
                        control(words::COPY_CODE, COPY, HELPS, Some("c"), false, copy_code)
                    }),
                )
                .children(
                    page.then(|| control(words::OPEN_PAGE, PAGE, HELPS, None, false, open_page)),
                )
                .children(
                    can_copy_link.then(|| {
                        control(words::COPY_LINK, COPY_LINK, HELPS, None, false, copy_link)
                    }),
                )
                .child(action(
                    s,
                    dismiss,
                    CLOSE,
                    DISMISSES,
                    Some("Esc"),
                    false,
                    move |s, tx| {
                        actions::cancel_panel(s, pane, tx);
                    },
                )),
        )
}

/// The box a sign-in's or a single key's step is drawn in, with its title.
pub(super) fn step_box(s: &App, key: String, title: &str) -> El {
    spoken::line(title);
    let p = &s.palette;
    col()
        .key(key)
        .role("group")
        .label(title)
        .w_full()
        .min_w(0.)
        .gap(9.)
        .px(13.)
        .py(S10)
        .radius(8.)
        // On the pane's own ground: a button that can't be pressed yet has a
        // grey fill, and on a grey box it would look like plain words.
        .fill(p.sheet)
        .border(1., p.rule)
        .border_layout()
        .child(
            line(title, 14., SEMIBOLD, p.ink)
                .wrap_anywhere()
                .role("heading"),
        )
}

pub(super) fn problem_line(s: &App, message: &str) -> El {
    spoken::line(message);
    line(message, 12.5, REGULAR, s.palette.danger)
        .min_w(0.)
        .wrap_anywhere()
        .role("status")
}

fn note(s: &App, words: &str) -> El {
    spoken::line(words);
    super::note(s, words)
}

pub(super) fn input(s: &App, edit: &TextEdit, key: &str, label: &str, placeholder: &str) -> El {
    let p = &s.palette;
    text_input(edit, TextStyle::new(13., REGULAR).lh(13. * LINE_HEIGHT))
        .key(key.to_owned())
        .label(label.to_owned())
        .single_line()
        .placeholder(placeholder.to_owned(), p.ink_3)
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .grow(1.)
        .min_w(0.)
        .no_focus_ring()
}

pub(super) fn input_row(s: &App, field: El) -> El {
    let p = &s.palette;
    // Let the editor keep its line height so the frame can center the text.
    row()
        .grow(1.)
        .min_w(0.)
        .h(34.)
        .center_y()
        .px(S10)
        .radius(RADIUS_CONTROL)
        .fill(p.sheet)
        .border(1., p.control_rule)
        .border_layout()
        .focus_visible_within_ring(2., 0., p.control_ring)
        .child(field)
}

pub(super) fn field_line(s: &App, label: &str, field: El) -> El {
    field_line_with(s, label, field, None)
}

/// [`field_line`] with `link` at the row's right end, after the field so Tab
/// reaches it straight after the field. Without `link` it is `field_line`.
pub(super) fn field_line_with(s: &App, label: &str, field: El, link: Option<El>) -> El {
    let row = row()
        .min_w(0.)
        .center_y()
        .gap(S8)
        .child(super::note(s, label).w(94.).shrink())
        .child(field);
    match link {
        Some(link) => row.child(link),
        None => row,
    }
}

/// How a panel's or form's command stands: the main command that ends it,
/// the command that dismisses it, and a helper beside them that ends
/// nothing, such as Copy the code.
pub(super) const ENDS: (Weight, Size) = (Weight::Primary, Size::Form);
pub(super) const DISMISSES: (Weight, Size) = (Weight::Plain, Size::Form);
const HELPS: (Weight, Size) = (Weight::Plain, Size::Compact);

/// A command of a sign-in panel or form, with the key that presses it shown
/// beside it as `hint`.
pub(super) fn action(
    s: &App,
    label: &str,
    key: &'static str,
    (weight, size): (Weight, Size),
    hint: Option<&str>,
    disabled: bool,
    pick: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    if disabled {
        spoken::line(label);
    }
    if let Some(key) = hint {
        spoken::line(key);
    }
    action_with_hint(
        s,
        command(s, label, weight, size, !disabled, pick).key(key),
        hint,
    )
}

pub(super) fn action_with_hint(s: &App, control: El, hint: Option<&str>) -> El {
    row()
        .min_w(0.)
        .center_y()
        .gap(S6)
        .child(control)
        .children(hint.map(|key| key_cap(key, &s.palette).a11y_hidden()))
}

pub(super) fn key(s: &mut App, pane: u64, event: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(panel) = s.panes.sign_ins.vault.panel() else {
        return false;
    };
    let id = panel.id();
    match &event.key {
        Key::Escape => {
            if !tx.key_repeat() {
                actions::escape_panel(s, pane, tx);
            }
            true
        }
        Key::Text(letter) if tx.focused() != Some(SECRET) => {
            let pick = match letter.as_str() {
                "c" if panel.device_code().is_some() => copy_code,
                "s" if panel.start_again_label().is_some() => start_again,
                _ => return false,
            };
            if !tx.key_repeat() {
                pick(s, id, tx);
            }
            true
        }
        _ => false,
    }
}

pub(super) fn submit_secret(s: &mut App, id: WriteId, tx: &mut Tx) {
    if s.panes
        .sign_ins
        .vault
        .panel()
        .is_none_or(|panel| panel.id() != id)
    {
        return;
    }
    let Some(secret) = s.panes.sign_ins.secret.take(id) else {
        return;
    };
    actions::control(s, SUBMIT, tx, move |state, input| {
        let now = input.now;
        let previous = state
            .vault
            .panel()
            .and_then(Panel::problem)
            .map(str::to_owned);
        state.vault.set_secret(id, secret);
        let effect = state.vault.submit(id, input);
        if matches!(
            effect,
            Some(alfonso_core::sign_ins::state::Effect::Write {
                kind: alfonso_core::sign_ins::state::WriteKind::Complete,
                ..
            })
        ) {
            super::row_feedback::submitted(state, id, previous, now);
        }
        effect
    });
}

pub(super) fn start_again(s: &mut App, id: WriteId, tx: &mut Tx) {
    actions::control(s, RETRY, tx, |state, input| {
        use alfonso_core::sign_ins::state::{Effect, WriteKind};
        let now = input.now;
        let at = actions::opened(state);
        let retry = state
            .vault
            .panel()
            .filter(|panel| {
                panel.id() == id && panel.row_id() == at.as_ref().map(|at| at.id.as_str())
            })
            .and_then(|panel| RetryFace::of(panel, state.vault.panel_key_note(panel)));
        let effect = state.vault.start_again(id, input);
        if let (
            Some(at),
            Some(retry),
            Some(Effect::Write {
                id,
                kind: WriteKind::Start,
                ..
            }),
        ) = (at, retry, &effect)
        {
            super::row_feedback::started(
                state,
                at.clone(),
                *id,
                Some(at),
                super::row_feedback::From::Retry(Box::new(retry)),
                now,
            );
        }
        effect
    });
}

pub(super) fn copy_link(s: &mut App, id: WriteId, tx: &mut Tx) {
    actions::control(s, COPY_LINK, tx, |state, input| {
        state.vault.press_copy_link(id, input)
    });
}

pub(super) fn open_page(s: &mut App, id: WriteId, tx: &mut Tx) {
    actions::control(s, PAGE, tx, |state, input| {
        let effect = state.vault.press_page(id, input);
        if effect.is_none() && state.vault.panel().is_some_and(|panel| panel.id() == id) {
            state.secret.clear();
        }
        effect
    });
}

pub(super) fn copy_code(s: &mut App, id: WriteId, tx: &mut Tx) {
    actions::control(s, COPY, tx, |state, input| {
        state.vault.press_copy_code(id, input)
    });
}
