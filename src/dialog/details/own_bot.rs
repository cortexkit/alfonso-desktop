//! The GitHub row: whether the Fonso writes there as the person or through a
//! bot of its own, with the one button that helps. Its words are core's
//! ([`alfonso_core::panes::own_bot`]).

use alfonso_core::panes::own_bot::{self as rules, RowButton};
use rune::{Cursor, El, Tx};

use super::Opened;
use crate::source::own_bot::{self as source, Action, Intent};
use crate::state::{App, InWindow};
use crate::ui::action::{self, Weight};

pub(in crate::dialog) const BUTTON: &str = "details-github";

/// The most a button takes. It has the Fonso's name in it, so it may be wider
/// than the details' other buttons before its words are cut short.
const BUTTON_WIDTH: f32 = 320.;
/// As high as the row is with a line under its words, so that nothing moves as
/// the button or that line comes and goes.
const ROW_HEIGHT: f32 = 63.;

pub(super) fn shown(s: &App, opened: &Opened) -> Option<rules::Row> {
    let remote = source::elsewhere(s, opened.agent());
    let bot = s.data.own_bots.bots.get(opened.agent());
    if remote.is_none() && bot.is_some_and(|bot| bot.work == Some(rules::Work::Setup)) {
        return Some(rules::Row::setting_up());
    }
    let standing = remote.as_ref().or_else(|| bot?.standing.as_ref());
    let mut row = rules::row(standing)?;
    if matches!(standing, Some(rules::Standing::Unheard { .. })) {
        row.button = bot.and_then(|bot| bot.notice_issue.as_ref()?.button());
        if row.button == Some(RowButton::OpenUpdates) {
            row.quiet = Some(rules::NEEDS_UPDATE.into());
        }
    } else if remote.is_none()
        && row.button.is_some()
        && !s.sample()
        && bot.is_some_and(|bot| {
            bot.run
                .as_ref()
                .is_some_and(|run| run.end.is_some() && !run.over())
        })
    {
        // A stopped run still has its own next choice, even if a fresh read
        // doesn't have enough information to offer that choice on the row.
        row.button = Some(RowButton::Continue);
    }
    Some(row)
}

/// The row's button, for the arrows that go through the details' controls.
pub(super) fn button(s: &App, opened: &Opened) -> Option<RowButton> {
    shown(s, opened)?.button
}

/// The row on the window's GitHub page. Its icon has a coloured ground while
/// the bot's setup waits for the person.
pub(super) fn card_row(s: &InWindow, opened: &Opened, name: &str, tab: i32) -> Option<El> {
    use super::window::cards::{fact, glyph, under};
    let row = shown(s, opened)?;
    let button = row.button.map(|button| face(s, opened, button, name, tab));
    let quiet = row.quiet.map(|quiet| under(s, quiet));
    let p = &s.palette;
    let sign = if row.needs {
        glyph(s, &crate::icons::GITHUB).fill(p.ask_wash)
    } else {
        glyph(s, &crate::icons::GITHUB)
    };
    Some(fact(s, "details-github-row", sign, row.words, quiet, button).min_h(ROW_HEIGHT))
}

fn intent(s: &App, opened: &Opened, button: RowButton) -> Option<Intent> {
    let agent = opened.agent();
    let bot = s.data.own_bots.bots.get(agent)?;
    let action = match button {
        RowButton::Continue if bot.run.is_some() || source::running(s, agent) => return None,
        RowButton::Continue => Action::ContinueDetails(source::slug(bot)?.into()),
        RowButton::ShowRequest => Action::Approval(source::card(s, agent, bot)?),
        RowButton::OpenOnGitHub => Action::AppPage(bot.connection.as_ref()?.slug.clone()?),
        RowButton::ChooseRepositories => {
            Action::Repositories(bot.connection.as_ref()?.slug.clone()?)
        }
        RowButton::TryAgain => Action::RetryNotices(bot.connection.as_ref()?.slug.clone()?),
        RowButton::OpenUpdates => Action::NoticeUpdates(bot.connection.as_ref()?.slug.clone()?),
        RowButton::Give => return None,
    };
    Some(Intent::new(agent, bot, action))
}

fn face(s: &App, opened: &Opened, button: RowButton, name: &str, tab: i32) -> El {
    let agent = opened.agent().to_owned();
    let intent = intent(s, opened, button);
    let (face, _) = action::draw(
        &s.palette,
        &button.label(name),
        Weight::Plain,
        action::Size::Form,
        None,
        BUTTON_WIDTH,
    );
    face.key(BUTTON)
        .focusable(true)
        .tab_index(tab)
        .keyboard_focus_only()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut App, tx: &mut Tx| press(s, &agent, button, intent.as_ref(), tx))
}

fn press(s: &mut App, agent: &str, action: RowButton, drawn: Option<&Intent>, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let Some(opened) = super::opened(s, tx.window_key())
        .filter(|opened| opened.agent() == agent && button(s, opened) == Some(action))
    else {
        return;
    };
    if intent(s, opened, action).as_ref() != drawn {
        return;
    }
    if let Some(intent) = drawn.filter(|_| !s.sample()) {
        if source::perform(s, intent, BUTTON, tx) && action == RowButton::Continue {
            super::window::open_bot(s, tx);
        }
    } else if matches!(
        action,
        RowButton::Give | RowButton::Continue | RowButton::ShowRequest
    ) {
        super::window::open_bot(s, tx);
    }
}
