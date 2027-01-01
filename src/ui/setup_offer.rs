//! The one shared element for a refusal that says this computer can't check
//! that it's the person: the sentence with a "Set up…" button under it. Every
//! place that offers to set this computer's check up draws this element so
//! they look and act alike. The button's press is one input-gate operation
//! that starts `ck setup operator-prompt --stream` in the setup sheet; a
//! look-only window's gate refuses it.

use alfonso_core::panes::setup::operator_prompt as rules;
use alfonso_core::setup::inputs::Entry;
use alfonso_core::wire::settings::lifecycle::OperatorPromptState;
use rune::{El, Tx, col};

use crate::state::{App, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::S8;

/// Whether this computer's service can offer that setup now: it says
/// `setup_required` (other than `rule_outdated`), and `server.describe`
/// listed the part-alone capability.
pub fn can_offer(s: &App) -> bool {
    rules::service_offers(
        s.data.operator_prompt(),
        s.data.operator_prompt_setup_capability(),
    )
}

/// For a scene: this computer can't ask yet and the service can set that up,
/// as its recorded reply says.
pub fn show_as_required(s: &mut App) {
    crate::dialog::setup::scenes::service_setup_required(s);
}

/// What stands above and with the button for one refusal, decided from the
/// refusal's own facts and the service's current state.
pub struct OfferedLine {
    pub words: String,
    pub button: bool,
}

impl OfferedLine {
    /// Today's plain words, with no button.
    pub fn unchanged(words: impl Into<String>) -> Self {
        Self {
            words: words.into(),
            button: false,
        }
    }
}

/// A local refusal matched by `projects::cannot_ask`: `first` is the app's
/// own sentence before the service's advice and `today` is the words shown
/// today (with that advice). Without the button, `today` stays.
pub(crate) fn cannot_ask(s: &App, first: &str, today: &str) -> OfferedLine {
    let (words, button) = rules::cannot_ask_line(first, s.data.operator_prompt(), can_offer(s));
    if button {
        OfferedLine {
            words: words.into_owned(),
            button,
        }
    } else {
        OfferedLine {
            words: today.to_owned(),
            button,
        }
    }
}

/// A refusal whose existing words do not say why the computer couldn't ask.
pub fn unavailable(s: &App, today: &str) -> OfferedLine {
    use alfonso_core::wire::projects::{PRESENCE_UNAVAILABLE, presence_words};
    cannot_ask(
        s,
        presence_words(PRESENCE_UNAVAILABLE).unwrap_or(today),
        today,
    )
}

/// A local Callosum `operator_confirmation` refusal whose sentence is
/// `sentence`: `setup_required` says its `detail.reason` was `setup_required`
/// (never read from the sentence's text). Its `sentence` is today's words.
pub(crate) fn confirmation(s: &App, sentence: &str, setup_required: bool) -> OfferedLine {
    let (words, button) = rules::confirmation_setup_line(sentence, setup_required, can_offer(s));
    OfferedLine {
        words: words.into_owned(),
        button,
    }
}

/// The one shared element: `sentence` and, when `line.button` is true, the
/// one "Set up…" button under it. When `line.button` is false, `sentence` is
/// returned unchanged so places without the button draw what they draw today.
pub fn element(
    s: &App,
    button_key: &str,
    line: &OfferedLine,
    sentence: impl FnOnce(&str) -> El,
) -> El {
    let text = sentence(&line.words);
    if !line.button {
        return text;
    }
    let button = action::button(
        &s.palette,
        rules::BUTTON,
        Weight::Plain,
        Size::Compact,
        true,
    )
    .key(button_key.to_owned())
    .focus_on_press();
    let control = button_key.to_owned();
    let button = crate::ui::pressable(button, move |s: &mut App, tx: &mut Tx| {
        crate::dialog::setup::start(s, Entry::OperatorPrompt, &control, tx);
    });
    col()
        .w_full()
        .min_w(0.)
        .items_start()
        .gap(S8)
        .child(text)
        .child(button)
}

/// Marks the `server.describe` re-read after an operator-prompt sheet
/// closed (`setup::close` has set `operator_prompt_due` too). The window is
/// recorded so only refusals under it are cleared once the service can ask.
pub(crate) fn mark_for_recheck(s: &mut App, window: WindowId) {
    s.data.mark_operator_setup_recheck(window);
}

/// Once the service says this computer can ask (`operator_prompt` is
/// `ready`) after that sheet closed, drops the old refusals under that
/// window, so the refused controls stand as before. Nothing is pressed
/// again for the person. Returns whether anything changed.
pub(crate) fn poll_recheck(s: &mut App, tx: &mut rune::Tx) -> bool {
    if s.data.operator_setup_recheck_windows().is_empty() {
        return false;
    }
    let ready = s
        .data
        .operator_prompt()
        .is_some_and(|prompt| prompt.state == OperatorPromptState::Ready);
    if !ready {
        return false;
    }
    let windows = s.data.take_operator_setup_recheck();
    let mut changed = crate::panes::projects::drop_cannot_ask_feedback(s);
    let before = crate::shown::write_stamp();
    crate::shown::Shown::apply(&mut s.data.device_approvals, |held| {
        held.clear_setup_refusals()
    });
    crate::shown::Shown::apply(&mut s.data.harness_programs, |held| {
        held.programs.put_away_cannot_ask()
    });
    crate::source::device_access::drop_cannot_ask(&mut s.data);
    changed |= crate::shown::write_stamp() != before;
    changed |= crate::source::catalog_reads::automatic::clear_cannot_ask(s);
    for window in windows {
        changed |= crate::dialog::details::drop_cannot_ask_refusals(s, window);
        changed |= crate::panes::projects::removal::after_operator_setup(s, window);
        changed |= crate::dialog::restore::drop_cannot_ask_refusal(s, window);
        changed |= crate::panes::catalog::review::drop_cannot_ask_refusals(s, window);
        let state = &mut *s.windows.get_mut(window);
        if state
            .vault_lock_notice
            .as_ref()
            .is_some_and(|(_, note)| note.cannot_ask)
        {
            changed |= state.clear_vault_lock_notice();
        }
        if let Some(opened) = state.import049.as_deref_mut() {
            changed |= crate::dialog::import049::drop_cannot_ask(opened);
        }
        for dialog in state
            .dialog
            .iter_mut()
            .chain(state.covered_dialogs.iter_mut().map(|(dialog, _)| dialog))
        {
            if let crate::dialog::Dialog::DeviceApproval(opened) = dialog {
                changed |= crate::panes::device_approvals::dialog::clear_setup_refusal(opened);
            }
            if let crate::dialog::Dialog::Import049(opened) = dialog {
                changed |= crate::dialog::import049::drop_cannot_ask(opened);
            }
            if let crate::dialog::Dialog::Hire(opened) = dialog {
                changed |= crate::dialog::hire::drop_cannot_ask(opened);
            }
        }
    }
    // If the Set up… button the person last focused is now gone because its
    // refusal was dropped, keep the keyboard on the dialog it stood in.
    let win_id = s.windows.id_of(tx.window_key());
    if changed
        && !matches!(
            &*s.windows.get(win_id).dialog,
            Some(crate::dialog::Dialog::Setup(_))
        )
        && tx
            .focused()
            .is_some_and(|key| key.contains("setup-operator-prompt"))
        && s.windows.get(win_id).dialog.is_some()
    {
        crate::ui::focus(tx, crate::dialog::SURFACE);
    }
    // After the keyboard's place above, because an area says itself where the
    // keyboard goes from a button of its own.
    let areas = crate::area::run(crate::area::table().can_ask_again, s, tx);
    changed | areas.iter().any(|(_, drew)| *drew)
}
