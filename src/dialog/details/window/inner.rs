//! A page inside the shown one: changing the persona, the harness or the
//! computer, adding a folder on a paired computer, its own GitHub bot,
//! archiving and retiring. Each has a body and a foot of its own; the window
//! gives it its title, the way back and its place.

use alfonso_core::model::Agent;
use alfonso_core::panes::details_dialog::{self as rules, Page, window};
use rune::El;

use super::super::draw::{personas, retirement};
use super::super::{archive, browse, computer, harness};
use super::cards::card;
use super::{Opened, over};
use crate::dialog::{Foot, FootAction, Hint};
use crate::state::InWindow;
use crate::ui::scale::S16;

/// How tall the list of models may grow before it scrolls by itself.
const MODELS: f32 = 280.;

/// What the folder picker, the archive and the bot's making put on such a page.
pub(in crate::dialog) struct Content {
    pub title: String,
    /// Where a finished archive is.
    pub subtitle: Option<String>,
    pub body: El,
    pub foot: Foot,
}

pub(super) struct Inner {
    pub title: String,
    /// Where a finished archive is.
    pub subtitle: Option<String>,
    pub body: El,
    pub foot: Foot,
    /// What stays in sight over the foot however long the body is, such as the
    /// notice before a switch to another harness: the request that starts the
    /// switch tells Prefrontal that the person was shown that notice.
    pub said: Vec<El>,
    /// The body fills the page and scrolls inside itself.
    pub fills: bool,
    /// The page can be left for the one it opened from.
    pub back: bool,
}

pub(super) fn of(s: &InWindow, opened: &Opened, agent: &Agent) -> Option<Inner> {
    let back = !over(s, opened);
    let name = &agent.name;
    if let Some(form) = &opened.archive {
        let back = back && !archive::can_resume(s, opened.agent());
        return Some(on_card(s, archive::content(s, opened, form, agent), back));
    }
    if let Some(bot) = opened.own_bot() {
        return Some(on_card(s, crate::dialog::own_bot::draw(s, bot), true));
    }
    if let Some(review) = super::permissions::shown_review(opened) {
        return Some(on_card(
            s,
            crate::dialog::permission_review::inside(s, review),
            true,
        ));
    }
    let choice = |title: String, body: El, hints: &[Hint], actions: Vec<FootAction>| {
        let mut foot = Foot::new(hints.iter().copied());
        foot.escape_action(rules::CANCEL);
        foot.actions = actions;
        Inner {
            title,
            subtitle: None,
            body: card(s).child(body.px(S16).py(S16)),
            foot,
            said: Vec::new(),
            fills: false,
            back: true,
        }
    };
    Some(match &opened.page {
        Page::Persona(browser) => {
            let mut foot = Foot::new([
                (&["\u{2191}", "\u{2193}"][..], rules::PERSONA),
                (&["Return"][..], rules::BROWSE_HINT),
            ]);
            foot.escape_action(window::BACK);
            Inner {
                title: rules::browser_title(name),
                subtitle: None,
                body: card(s)
                    .grow(1.)
                    .shrink()
                    .min_h(0.)
                    .child(personas(s, opened, browser, name).h_full()),
                foot,
                said: Vec::new(),
                fills: true,
                back: true,
            }
        }
        Page::Harness(chooser) => {
            let (body, said, actions) = harness::choice(s, opened, chooser, name, MODELS);
            let page = choice(
                window::harness_title(name),
                body,
                &[
                    (&["\u{2190}", "\u{2192}"], rules::harness::HARNESS_HINT),
                    (&["\u{2191}", "\u{2193}"], rules::harness::MODEL_HINT),
                ],
                actions,
            );
            Inner { said, ..page }
        }
        Page::Computer(picker) => {
            let (body, actions) = computer::choice(s, opened, picker, name);
            choice(
                window::computer_title(name),
                body,
                &[(&["\u{2190}", "\u{2192}"], rules::computer::HINT)],
                actions,
            )
        }
        Page::Browse(picker) => on_card(s, browse::content(s, opened, picker, agent), true),
        Page::Retire(retire) => {
            let (body, foot) = retirement(s, s.id(), opened, retire, name);
            Inner {
                title: if back {
                    rules::question(name)
                } else {
                    window::RETIREMENT.to_owned()
                },
                subtitle: None,
                body: card(s).child(body),
                foot,
                said: Vec::new(),
                fills: false,
                back,
            }
        }
        Page::Rows | Page::Rename(_) | Page::Avatar(_) | Page::Purpose(_) => return None,
    })
}

/// A page whose content one part draws, on a white card.
fn on_card(s: &InWindow, content: Content, back: bool) -> Inner {
    Inner {
        title: content.title,
        subtitle: content.subtitle,
        body: card(s).child(content.body),
        foot: content.foot,
        said: Vec::new(),
        fills: false,
        back,
    }
}
