//! The pictures of the Fonsos a sentence is about, which stand before it.

use alfonso_core::panes::lasting::Who;
use rune::{El, row};

use super::scale::{META, S2, S4};
use super::{avatar, icon};
use crate::icons;
use crate::state::App;

/// The side of each picture, one that a Fonso's avatar is drawn at.
pub(crate) const SIDE: f32 = 20.;
/// How much of a picture's box the sign for every Fonso fills. A Fonso's
/// own picture has its margins inside.
const EVERYONE: f32 = 0.75;

/// The pictures of `who`, then how many more there are; for every Fonso the
/// sign that stands for all of them elsewhere. None when no Fonso of theirs
/// is in the fleet. They are silent, since the sentence names them.
pub(crate) fn faces(s: &App, who: &Who) -> Option<El> {
    let p = &s.palette;
    if *who == Who::Everyone {
        return Some(everyone(s, SIDE));
    }
    let (ids, more) = who.pictured();
    let mut agents = ids.iter().filter_map(|id| s.agent(id)).peekable();
    agents.peek()?;
    Some(
        row()
            .shrink_by(0.)
            .center_y()
            .gap(S4)
            .a11y_hidden()
            .child(
                row()
                    .gap(S2)
                    .center_y()
                    .children(agents.map(|agent| avatar(s, agent, SIDE))),
            )
            .children((more > 0).then(|| {
                rune::text(format!("+ {more}"))
                    .font(META)
                    .color(p.ink_3)
                    .nowrap()
            })),
    )
}

/// The sign for every Fonso in the box of one picture.
pub(crate) fn everyone(s: &App, size: f32) -> El {
    row()
        .size(size, size)
        .shrink_by(0.)
        .center()
        .a11y_hidden()
        .child(icon(&icons::USERS, size * EVERYONE, s.palette.ink_3))
}
