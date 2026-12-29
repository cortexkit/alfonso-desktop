//! What uses the package an update replaces: each Fonso with its avatar
//! and name, in columns by name, so one person can find a Fonso among many.

use std::borrow::Cow;

use alfonso_core::panes::catalog::review::present::{self, UseName};
use alfonso_core::wire::projects::catalog_uses::{User, UserKind};
use rune::{El, row, text};

use super::{CONTENT_TEST, sheet, words};
use crate::icons;
use crate::state::InWindow;
use crate::ui::icon;
use crate::ui::scale::{
    BODY, REVIEW_CARD_INSET, S4, S8, S10, S16, S24, USED_BY_AVATAR, USED_BY_ROW,
};

/// How many stand side by side in the dialog, and in its narrow form.
const COLUMNS: usize = 4;
const NARROW_COLUMNS: usize = 3;

/// Keep the total even when the fleet has no picture for a Fonso. Details
/// still lists every name, including Fonsos outside the current workspace.
pub(super) fn strip(s: &InWindow, line: &str, users: &[String], narrow: bool) -> El {
    let p = &s.palette;
    let mut people: Vec<_> = users.iter().filter_map(|id| s.model.agent(id)).collect();
    people.sort_by_cached_key(|a| (a.name.to_lowercase(), a.id.clone()));
    let mut strip = row()
        .w_full()
        .min_w(0.)
        .flex_wrap()
        .center_y()
        .gap(S8)
        .px(S4)
        .child(words(s, line, BODY, p.ink_2));
    let visible = people.len().min(if narrow { 4 } else { 6 });
    if visible > 0 {
        for a in people.into_iter().take(visible) {
            strip = strip.child(
                crate::ui::avatar(s, a, S24)
                    .key(format!("catalog-use-avatar-{}", a.id))
                    .role("img")
                    .label(a.name.clone()),
            );
        }
        if users.len() > visible {
            strip = strip.child(
                text(format!("+{}", users.len() - visible))
                    .font(BODY)
                    .color(p.ink_2)
                    .a11y_hidden(),
            );
        }
    }
    strip
}

pub(super) fn card(s: &InWindow, names: &[UseName], more: u64, narrow: bool) -> El {
    let p = &s.palette;
    let panel = sheet::panel(p)
        .key("catalog-review-used-by")
        .px(REVIEW_CARD_INSET)
        .py(S10);
    if names.is_empty() && more == 0 {
        return panel.child(words(s, present::NO_USES, BODY, p.ink).test_id(CONTENT_TEST));
    }
    let mut users: Vec<(String, &UseName)> = names
        .iter()
        .map(|one| {
            let user = User {
                kind: one.kind,
                id: one.id.clone(),
            };
            (crate::panes::catalog::manage::user_name(s, &user), one)
        })
        .collect();
    // The service lists them in no order a person could look one up by.
    users.sort_by_cached_key(|(name, one)| (name.to_lowercase(), one.id.clone()));
    let mut cells: Vec<El> = users
        .into_iter()
        .map(|(name, one)| cell(s, name.into(), Some(one)))
        .collect();
    if more > 0 {
        cells.push(cell(s, format!("{more} more").into(), None));
    }
    let columns = if narrow { NARROW_COLUMNS } else { COLUMNS };
    let mut lines = Vec::with_capacity(cells.len().div_ceil(columns));
    let mut cells = cells.into_iter().peekable();
    while cells.peek().is_some() {
        let line: Vec<El> = cells.by_ref().take(columns).collect();
        let empty = columns - line.len();
        lines.push(
            row()
                .w_full()
                .min_w(0.)
                .h(USED_BY_ROW)
                .center_y()
                .gap(S10)
                .children(line)
                // A short last line keeps the columns of the lines above it.
                .children((0..empty).map(|_| row().w(0.).grow(1.))),
        );
    }
    panel.role("list").label(present::USED_BY).children(lines)
}

/// One user: a Fonso's avatar, or a mark for anything else, and its name.
/// `None` is the count of those the review doesn't list.
fn cell(s: &InWindow, name: Cow<'static, str>, one: Option<&UseName>) -> El {
    let p = &s.palette;
    let mark = one.map(|one| match (one.kind, s.model.agent(&one.id)) {
        (UserKind::Agent, Some(agent)) => crate::ui::avatar(s, agent, USED_BY_AVATAR),
        (kind, _) => row()
            .size(USED_BY_AVATAR, USED_BY_AVATAR)
            .center()
            .child(icon(
                match kind {
                    UserKind::Computer => &icons::MONITOR,
                    UserKind::Agent => &icons::USER,
                    UserKind::Project | UserKind::Kind | UserKind::Other => &icons::FOLDER,
                },
                S16,
                p.ink_3,
            )),
    });
    let ink = if one.is_some() { p.ink } else { p.ink_2 };
    row()
        .role("listitem")
        .label(name.clone())
        .test_id(CONTENT_TEST)
        .w(0.)
        .grow(1.)
        .min_w(0.)
        .center_y()
        .gap(S8)
        .children(mark.map(El::a11y_hidden))
        .child(
            text(name)
                .font(BODY)
                .color(ink)
                .min_w(0.)
                .shrink()
                .truncate()
                .a11y_hidden(),
        )
}
