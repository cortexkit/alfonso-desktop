use alfonso_core::gate::Press;
use alfonso_core::panes::computers::desktop::{Action, COPY_FEEDBACK, Joining, Mark, Way};
use rune::{El, Icon, Tx};

use crate::palette::Palette;
use crate::panes::document::outside::copy_text_then;
use crate::state::App;
use crate::{icons, ui};

include!(concat!(env!("OUT_DIR"), "/sign_in_marks.rs"));
/// Google's own logo in its colours, as Google asks for beside its name.
pub(crate) static GOOGLE: Icon = Icon::svg(
    "signin-google",
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/assets/signin/google.svg"
    )),
);

pub(super) fn mark(mark: Mark, p: &Palette) -> El {
    ui::icon(glyph(mark), 14., p.ink).a11y_hidden()
}

/// The icon a button's mark draws: a sign-in way's own logo, or Copy's.
pub(super) fn glyph(mark: Mark) -> &'static Icon {
    match mark {
        Mark::Way(Way::GitHub) => &GITHUB,
        Mark::Way(Way::Google) => &GOOGLE,
        Mark::Way(Way::Email) => &icons::MAIL,
        Mark::Way(Way::Apple) => &APPLE,
        Mark::Way(Way::Passkey) => &icons::KEY_ROUND,
        Mark::Copy => &icons::COPY,
        Mark::Copied => &icons::CHECK,
    }
}

pub(super) fn act(
    s: &mut App,
    joining: Joining,
    action: Action,
    control: &str,
    press: Press,
    tx: &mut Tx,
) {
    match (action, joining) {
        (Action::Copy, Joining::Browser { way, code, .. }) => {
            copy(s, code, action, control, way, press, tx);
        }
        (
            Action::CopyAndOpen,
            Joining::Browser {
                way,
                code,
                opened: false,
                ..
            },
        ) if s.panes.computers.account.page.is_some() => {
            copy(s, code, action, control, way, press, tx);
        }
        (
            Action::Open,
            Joining::Browser { opened: true, .. } | Joining::TypeCode { page: true, .. },
        ) => {
            if let Some(page) = s.panes.computers.account.page.clone()
                && s.allows_press(
                    tx.window_key(),
                    control,
                    &action.operation(&page).unwrap(),
                    press,
                )
            {
                let _ = tx.open_url(&page);
            }
        }
        _ => {}
    }
}

fn copy(
    s: &mut App,
    code: String,
    action: Action,
    control: &str,
    way: Way,
    press: Press,
    tx: &mut Tx,
) {
    let Some(attempt) = s.panes.computers.account.browser_attempt() else {
        return;
    };
    if !s.allows_press(
        tx.window_key(),
        control,
        &action.operation(way.name()).unwrap(),
        press,
    ) {
        return;
    }
    copy_text_then(s, code, tx, move |s, window, result, tx| {
        // A clipboard answer can arrive after Cancel or after account state
        // changed. It answers the press in the window the copy started in.
        if s.windows.get(window).gate.looks_only()
            || s.panes.computers.account.browser_attempt() != Some(attempt)
            || !matches!(super::joining(s), Some(Joining::Browser { .. }))
        {
            return;
        }
        if let Err(error) = &result {
            alfonso_core::log_line!("account: couldn’t copy the sign-in code: {error}");
        }
        if action == Action::CopyAndOpen {
            s.panes.computers.account.open_with_code(result.is_ok(), tx);
        } else {
            s.panes.computers.account.code_copied(result.is_ok());
            let clock = crate::shared_clock::now(s, tx);
            let until = result
                .is_ok()
                .then(|| clock.seconds() + COPY_FEEDBACK.as_secs_f64());
            if s.panes.computers.desktop.copied_until != until {
                s.panes.computers.desktop.copied_until = until;
            }
            if let Some(until) = until {
                tx.wake_at(clock.wake(until));
            }
        }
    });
}
