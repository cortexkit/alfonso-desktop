//! The page of a preferred account order where the order is routing's: on
//! the Routing page, with the accounts Routing lists, and read-only in a
//! module that declares routing without providing it. Every other list is
//! drawn as any list is (see `values`).
//!
//! Each saved entry is one numbered row in the stored order, never
//! reversed, named by the window's latest good read of Routing's accounts
//! and by its exact id before one. On the Routing page a row moves up or
//! down and goes, Add account… opens the sheet that adds an account
//! (`account_pick`), and a provider's own order can go back to the default
//! one. Every change goes through core's account-order rules.

use std::sync::Arc;

use alfonso_core::panes::settings::routing::accounts::{self as named, Position};
use alfonso_core::panes::settings::routing::{
    OrderPath, OrderRule, OrderView, Stored, order_path, order_words,
};

use super::*;
use crate::panes::settings::account_pick::{self, Drawn};
use crate::panes::settings::toolbar::styled;

/// The heading over the order's accounts.
pub(in crate::panes::settings) const HEADING: &str = "Preferred accounts";
/// What an order that prefers no account says in its card.
pub(in crate::panes::settings) const EMPTY_ABOUT: &str =
    "Alfonso chooses automatically. You can leave this list empty.";
/// The line under the accounts the person can remove.
pub(in crate::panes::settings) const REMOVE_NOTE: &str =
    "Removing an account from this list doesn’t sign you out.";
/// The button that takes a provider's own order out, so it follows the
/// default order again.
pub(in crate::panes::settings) const USE_DEFAULT_ORDER: &str = "Use default order";
const REMOVE: &str = "Remove";
/// A provider's mark beside a saved account, as the sheet draws it.
const MARK: f32 = 20.;

/// The key of the button that takes a provider's own order out.
pub(in crate::panes::settings) fn default_key(pane: u64, path: &str) -> String {
    format!("settings-order-default-{pane}-{path}")
}

/// The key of a saved account's row, which the keyboard moves with it.
pub(in crate::panes::settings) fn saved_key(pane: u64, path: &str, at: usize) -> String {
    format!("settings-order-row-{pane}-{}", item_path(path, at))
}

/// The key of a saved account's Remove, as a generic list's item names it.
pub(in crate::panes::settings) fn remove_key(pane: u64, path: &str, at: usize) -> String {
    format!("settings-item-remove-{pane}-{}", item_path(path, at))
}

/// What one saved row needs, shared by every row of the card.
struct Rows {
    pane: u64,
    path: String,
    ids: Vec<String>,
    /// The accounts of the window's latest good read, which name the rows.
    named: Option<Arc<[Position]>>,
    /// What a press on a row acts on; None while the rows can't change.
    drawn: Option<Rc<Drawn>>,
    /// Whether the rows are the default order a provider follows while it
    /// sets none of its own.
    inherited: bool,
    /// What the controls were drawn over ([`View::drawn_over`]).
    drawn_over: String,
}

impl View<'_> {
    /// The accounts of the order at `path`, what its rule allows with them,
    /// and the line that says what it holds. `enabled` says whether the
    /// person may change the setting here at all.
    pub(super) fn account_order(&self, path: &str, enabled: bool) -> El {
        let s = self.s;
        let p = &s.palette;
        let rule = super::super::routing::order_rule(s, self.key, path);
        let Some(view) = super::super::routing::order_view(s, self.key, path) else {
            return el();
        };
        let picker = rule == OrderRule::Picker;
        let changeable = picker && enabled && view.readable();
        let inherited = view.own == Stored::Unset && view.inherited.is_some();
        let named = picker
            .then(|| {
                Driver::accounts(&s.data, Driver::owner(s, self.window), self.key, path)
                    .and_then(|visit| visit.named.clone())
            })
            .flatten();
        let pane = self.pane;
        let drawn_over = self.drawn_over();
        let add = changeable.then(|| {
            let key = self.key.clone();
            let at = path.to_owned();
            row()
                .key(format!("{drawn_over}-add"))
                .min_w(0.)
                .child(activate(
                    add_action(account_pick::OPEN, p).label(account_pick::ADD_ACCOUNT),
                    control_key(pane, path),
                    move |s, tx| account_pick::open(s, &key, &at, control_key(pane, &at), tx),
                ))
        });
        let heading = row()
            .w_full()
            .min_w(0.)
            .gap(S12)
            .center_y()
            .child(
                styled(HEADING, scale::HEADING, p.ink)
                    .role("heading")
                    .label(HEADING)
                    .min_w(0.)
                    .grow(1.)
                    .shrink()
                    .wrap_anywhere(),
            )
            .children(add);
        let card = match view.shown() {
            Stored::Unreadable => self.unreadable(&view, path),
            Stored::Ids(ids) if !ids.is_empty() => {
                let rows = Rows {
                    pane,
                    path: path.to_owned(),
                    ids: ids.clone(),
                    named,
                    drawn: (changeable && !inherited)
                        .then(|| Drawn::now(s, self.key, path))
                        .flatten()
                        .map(Rc::new),
                    inherited,
                    drawn_over: drawn_over.clone(),
                };
                saved_rows(rows)
            }
            Stored::Ids(_) | Stored::Unset => no_preference(p, pane),
        };
        let own_rows = matches!(&view.own, Stored::Ids(ids) if !ids.is_empty());
        let caption = matches!(order_path(path), Some(OrderPath::Provider(_)))
            .then(|| secondary(order_words::caption(&view), p));
        let use_default = (changeable
            && matches!(order_path(path), Some(OrderPath::Provider(_)))
            && matches!(view.own, Stored::Ids(_)))
        .then(|| self.use_default(path))
        .flatten();
        col()
            .w_full()
            .min_w(0.)
            .gap(S10)
            .child(heading)
            // A provider's page says, in the caption its row on the page
            // above shows, whether it follows the default order or sets its
            // own; the default order's own page needs no such line.
            .children(caption)
            .child(card)
            .children((changeable && own_rows).then(|| secondary(REMOVE_NOTE, p)))
            .children(use_default.map(|button| {
                row()
                    .key(format!("{drawn_over}-default"))
                    .min_w(0.)
                    .child(button)
            }))
    }

    /// The key of the box a control of an order stands in. A pointer held on
    /// a control while the routing provider, the connection or the draft
    /// itself is replaced, even by one like it, comes up on no handler: Rune
    /// sends it to the path pressed, and the box's key names what its control
    /// was drawn over. Only the controls stand in one: the rows would be
    /// built anew with it, and be gone for a frame.
    fn drawn_over(&self) -> String {
        format!(
            "settings-order-{}-{}-{}-{}",
            self.pane,
            crate::shown::Shown::version(&self.s.data.module_names),
            // Counted on with every change of the connection.
            *self.s.data.preview_link,
            Driver::level_review(&self.s.data).round(self.key),
        )
    }

    /// "Use default order", while the provider has an order of its own.
    fn use_default(&self, path: &str) -> Option<El> {
        let drawn = Drawn::now(self.s, self.key, path)?;
        let pane = self.pane;
        let add = control_key(pane, path);
        Some(activate(
            command(
                &self.s.palette,
                USE_DEFAULT_ORDER,
                Weight::Plain,
                Size::Compact,
                true,
            ),
            default_key(pane, path),
            move |s, tx| {
                if drawn.reset(s, tx.window_key()) {
                    crate::ui::focus_when_shown(tx, add.clone());
                }
            },
        ))
    }

    /// An order that isn't a list of account ids, or that holds an item
    /// still being typed: its values as they read, under the tag that says
    /// it can't be used, with nothing to change them.
    fn unreadable(&self, view: &OrderView, path: &str) -> El {
        let s = self.s;
        let p = &s.palette;
        let at = if view.own == Stored::Unset {
            alfonso_core::panes::settings::routing::ORDER
        } else {
            path
        };
        let value = rows::LevelRows::new(
            &s.data.settings,
            Driver::level_reads(&s.data),
            self.key,
            &[],
        )
        .and_then(|level| level.value(at));
        let items: Vec<String> = match &value {
            Some(Value::Array(items)) => items.iter().map(rows::readable).collect(),
            Some(other) => vec![rows::readable(other)],
            None => Vec::new(),
        };
        let count = items.len().max(1);
        col()
            .w_full()
            .min_w(0.)
            .gap(S6)
            .children(tag_of(s, Some(&rows::Tag::Unreadable)).map(|tag| row().min_w(0.).child(tag)))
            .children(items.into_iter().enumerate().map(|(i, item)| {
                super::super::frame(
                    row()
                        .w_full()
                        .min_w(0.)
                        .min_h(SETTINGS_ROW_MIN)
                        .px(S16)
                        .py(S10)
                        .center_y()
                        .child(
                            styled(&item, scale::BODY, p.ink_2)
                                .label(&item)
                                .min_w(0.)
                                .wrap_anywhere(),
                        ),
                    super::super::Edge::at(i, count),
                    p,
                )
            }))
    }
}

/// The card of an order that prefers no account: an empty one, or one not
/// set where nothing else applies.
fn no_preference(p: &Palette, pane: u64) -> El {
    let (across, down) = super::super::row_room(pane);
    super::super::frame(
        col()
            .w_full()
            .min_w(0.)
            .min_h(SETTINGS_ROW_MIN)
            .px(across)
            .py(down)
            .gap(S2)
            .justify_center()
            .child(
                styled(order_words::NO_PREFERENCE, scale::SETTINGS_ROW_TITLE, p.ink)
                    .min_w(0.)
                    .wrap_anywhere(),
            )
            .child(secondary(EMPTY_ABOUT, p)),
        super::super::Edge::at(0, 1),
        p,
    )
}

/// The saved accounts, one numbered row each in the stored order, built
/// only near sight.
fn saved_rows(rows: Rows) -> El {
    let count = rows.ids.len();
    let (pane, list) = (rows.pane, rows.path.clone());
    let rows = Rc::new(rows);
    values::card(
        format!("settings-list-{pane}-{list}"),
        count,
        move |i| row_key(pane, &item_path(&list, i)),
        move |s, i| saved_row(s, &rows, i),
    )
}

/// One saved account: its place, its provider's mark, its title and
/// subtitle, which wrap rather than cut the end of an exact id off, its
/// status, and, where the order can change here, its moves and Remove. A
/// row of the default order a provider follows says so in their place.
fn saved_row(s: &App, rows: &Rows, at: usize) -> El {
    let p = &s.palette;
    let Some(stored) = rows.ids.get(at) else {
        return el();
    };
    let count = rows.ids.len();
    let pane = rows.pane;
    let path = rows.path.as_str();
    let shown = named::saved_row(stored, rows.named.as_deref());
    let providers = rows
        .named
        .as_deref()
        .and_then(|positions| positions.iter().find(|at| at.account_id == *stored))
        .map(|position| position.providers.as_slice());
    let mark = match providers {
        Some(providers) => account_pick::mark(providers, p.ink_2).a11y_hidden(),
        None => el().size(MARK, MARK),
    };
    let spoken = account_pick::spoken_row(at, &shown.title, shown.subtitle.as_deref());
    let words = col()
        .grow(1.)
        .min_w(0.)
        .shrink()
        .gap(S2)
        .a11y_hidden()
        .child(
            styled(&shown.title, scale::SETTINGS_ROW_TITLE, p.ink)
                .min_w(0.)
                .wrap_anywhere(),
        )
        .children(
            shown
                .subtitle
                .as_deref()
                .map(|subtitle| secondary(subtitle, p)),
        );
    let status = shown
        .status
        .map(|words| crate::ui::kit::tag(s, words, crate::ui::kit::Tone::Plain, None));
    let inherited = rows
        .inherited
        .then(|| tag_of(s, Some(&rows::Tag::Default)))
        .flatten();
    let controls = rows.drawn.as_ref().map(|drawn| {
        row()
            .key(format!("{}-{at}", rows.drawn_over))
            .gap(S12)
            .center_y()
            .children(row_controls(s, drawn, path, pane, at, count, &shown.title))
    });
    let (side, _) = super::super::row_room(pane);
    let line_row = row()
        .w_full()
        .min_w(0.)
        .min_h(SETTINGS_ROW_MIN)
        .px(side)
        .py(S10)
        .gap(S12)
        .center_y()
        .role("group")
        .label(spoken)
        .child(
            styled((at + 1).to_string(), scale::BODY, p.ink_3)
                .min_w(16.)
                .a11y_hidden(),
        )
        .child(mark)
        .child(words)
        .children(status)
        .children(inherited)
        .children(controls);
    let Some(drawn) = rows.drawn.clone() else {
        return line_row;
    };
    // Alt and Up or Down move the row the keyboard is on, as they move a
    // list's item anywhere in Settings.
    let list = path.to_owned();
    line_row
        .focusable(true)
        .key(saved_key(pane, path, at))
        .on_key(move |s: &mut App, ev: &rune::KeyEvent, tx: &mut Tx| {
            let alt = Mods {
                alt: true,
                ..Mods::default()
            };
            let by = match ev.key {
                Key::Up if ev.mods == alt => -1,
                Key::Down if ev.mods == alt => 1,
                _ => return false,
            };
            move_row(s, &drawn, &list, pane, at, count, by, tx);
            true
        })
}

/// A saved account's moves and Remove, the moves it can't make dimmed.
fn row_controls(
    s: &App,
    drawn: &Rc<Drawn>,
    path: &str,
    pane: u64,
    at: usize,
    count: usize,
    title: &str,
) -> Vec<El> {
    let p = &s.palette;
    let moves = [(true, -1isize), (false, 1)].map(|(up, by)| {
        let glyph = if up {
            &crate::icons::CHEVRON_UP
        } else {
            &crate::icons::CHEVRON_DOWN
        };
        let face = icon_button(glyph, p).label(account_pick::move_words(up, title));
        if forms::reorder_target(at, count, by).is_none() {
            return face
                .disabled(true)
                .focusable(false)
                .cursor(Cursor::Default)
                .opacity(0.4);
        }
        let drawn = drawn.clone();
        let list = path.to_owned();
        activate(face, move_key(pane, path, at, by), move |s, tx| {
            move_row(s, &drawn, &list, pane, at, count, by, tx)
        })
    });
    let drawn = drawn.clone();
    let add = control_key(pane, path);
    let remove = activate(
        command(p, REMOVE, Weight::Plain, Size::Compact, true).label(words::remove_named(title)),
        remove_key(pane, path, at),
        move |s, tx| {
            if drawn.edit(s, tx.window_key(), editing::ListEdit::Remove(at)) {
                crate::ui::focus_when_shown(tx, add.clone());
            }
        },
    );
    moves.into_iter().chain([remove]).collect()
}

/// Moves the saved account at `at` by `by` places through core's rules,
/// then keeps the keyboard and the view on it where it went.
#[allow(clippy::too_many_arguments)]
fn move_row(
    s: &mut App,
    drawn: &Rc<Drawn>,
    list: &str,
    pane: u64,
    at: usize,
    count: usize,
    by: isize,
    tx: &mut Tx,
) {
    let Some(to) = forms::reorder_target(at, count, by) else {
        return;
    };
    if drawn.edit(s, tx.window_key(), editing::ListEdit::Move { from: at, to }) {
        tx.scroll_into_view_in(
            super::super::scroll(pane, "page"),
            row_key(pane, &item_path(list, to)),
        );
        crate::ui::focus_when_shown(tx, saved_key(pane, list, to));
    }
}
