//! Budgets' editing controls, as one window draws them: a row's Edit
//! budget, the fields of a row open in this window, the bar pinned under
//! the list while the draft holds changes, and Budget rules… beside the
//! tabs. What each does is in [`super::budget_edit`].

use alfonso_core::panes::spending::editors::Ticket;
use alfonso_core::panes::spending::review::named::words as list_words;
use alfonso_core::panes::spending::{self as rules, Row, Scope, money, review as words};
use rune::{Color, El, Key, Mods, TextEdit, TextStyle, Tx, col, row, text_input};

use super::budget_edit::{self as edit, Buffer, DAY, MONTH};
use super::budgets::Layout;
use crate::state::{App, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{
    BODY, CONTROL_REGULAR, LABEL, RADIUS_CARD, RADIUS_CONTROL, S2, S4, S8, S10, S12, TEXT, TITLE,
};

fn styled(words: impl Into<String>, style: TextStyle, ink: Color) -> El {
    rune::text(words.into()).font(style).color(ink)
}

/// An outlined command, or the filled one where `submit`, that may be off.
/// Return presses it as Space does. A control that is off takes no press.
fn button(
    s: &App,
    words: &str,
    submit: bool,
    size: Size,
    enabled: bool,
    press: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let weight = if submit {
        Weight::Primary
    } else {
        Weight::Plain
    };
    let button = action::button(&s.palette, words, weight, size, enabled).press_on_return();
    if enabled {
        button.on_press(press)
    } else {
        button
    }
}

/// The key of the bar's Review… in `pane`.
pub(crate) fn review_key(pane: u64) -> String {
    format!("analytics-{pane}-budgets-review")
}

/// The key of the bar's Discard in `pane`.
pub(crate) fn discard_key(pane: u64) -> String {
    format!("analytics-{pane}-budgets-discard")
}

/// The key of Budget rules… in `pane`.
pub(crate) fn rules_key(pane: u64) -> String {
    format!("analytics-{pane}-budgets-rules")
}

/// Budget rules…, beside the tabs: off while this window can't change the
/// draft.
pub(crate) fn rules_button(s: &App, window: WindowId, pane: u64) -> El {
    let blocked = edit::edit_blocked(s, window);
    let label = match &blocked {
        Some(why) => format!("{}, {why}", words::BUDGET_RULES),
        None => words::BUDGET_RULES.into(),
    };
    button(
        s,
        words::BUDGET_RULES,
        false,
        Size::Compact,
        blocked.is_none(),
        move |s, tx| edit::open_rules(s, pane, tx),
    )
    .key(rules_key(pane))
    .label(label)
}

/// A row's Edit budget, in its action column: off, saying why, while this
/// window can't change the draft or another window has the row open.
pub(crate) fn edit_button(s: &App, window: WindowId, pane: u64, data: &Row) -> El {
    let me = crate::source::settings_reads::Driver::owner(s, window);
    let elsewhere = edit::editors(s)
        .editor(&data.scope)
        .is_some_and(|editor| editor.window != me);
    let blocked = edit::edit_blocked(s, window).or_else(|| {
        elsewhere.then(|| alfonso_core::panes::spending::editors::OPEN_ELSEWHERE.to_owned())
    });
    let label = match &blocked {
        Some(why) => format!("{} {}, {why}", words::EDIT_BUDGET, data.name),
        None => format!("{} {}", words::EDIT_BUDGET, data.name),
    };
    let scope = data.scope.clone();
    button(
        s,
        words::EDIT_BUDGET,
        false,
        Size::Compact,
        blocked.is_none(),
        move |s, tx| edit::open_row(s, pane, &scope, tx),
    )
    .key(edit::edit_key(pane, &data.scope))
    .label(label)
}

/// Why another window keeps this row, under its name.
pub(crate) fn open_elsewhere(s: &App, window: WindowId, data: &Row) -> Option<El> {
    let me = crate::source::settings_reads::Driver::owner(s, window);
    edit::editors(s)
        .editor(&data.scope)
        .filter(|editor| editor.window != me)
        .map(|_| {
            styled(
                alfonso_core::panes::spending::editors::OPEN_ELSEWHERE,
                TEXT,
                s.palette.ink_3,
            )
            .min_w(0.)
            .wrap()
        })
}

/// What one of an open row's fields shows: what was typed in it, else the
/// saved limit (with any earlier change), which follows the saved settings
/// while the field is left alone.
fn shown_text(s: &App, held: &Buffer, scope: &Scope, at: usize) -> String {
    held.typed[at].clone().unwrap_or_else(|| {
        edit::editors(s)
            .seed(&s.data.settings, scope)
            .and_then(|(day, month)| if at == DAY { day } else { month })
            .map(money::typed)
            .unwrap_or_default()
    })
}

/// One dollar field of the row open in window `window`, with its label
/// over it. An empty field on an Alfonso's row takes the limit for every
/// Alfonso, which its placeholder shows.
fn money_field(
    s: &App,
    window: WindowId,
    pane: u64,
    data: &Row,
    held: &Buffer,
    at: usize,
    lay: Layout,
) -> El {
    let p = &s.palette;
    let scope = data.scope.clone();
    let name = edit::field_key(pane, &data.scope, at);
    let text = shown_text(s, held, &data.scope, at);
    let invalid = money::parse(&text).is_err();
    let (label, spoken) = if at == DAY {
        (words::DAILY_FIELD, rules::DAILY_LIMIT)
    } else {
        (words::MONTHLY_FIELD, rules::MONTHLY_LIMIT)
    };
    let inherits = data
        .inherits
        .map(|(day, month)| if at == DAY { day } else { month });
    let ticket = held.ticket;
    let slot = (data.scope.clone(), at, ticket);
    let fresh = TextEdit::new(&text);
    let views = &s.windows.get(window).panes.budgets;
    let buffer = views
        .inputs
        .get(&slot)
        .filter(|(seed, _)| *seed == text)
        .map_or(&fresh, |(_, buffer)| buffer);
    let seed = text.clone();
    let editing = slot.clone();
    let changed = slot;
    let submit = scope.clone();
    let keys = scope.clone();
    let input = text_input(buffer, BODY)
        .key(name.clone())
        .label(rules::field_label(spoken, inherits))
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .min_w(0.)
        .grow(1.)
        .no_focus_ring()
        .single_line()
        .align(rune::Align::End)
        .placeholder(
            inherits
                .flatten()
                .map_or_else(|| words::NO_LIMIT.to_owned(), money::typed),
            p.ink_3,
        )
        .on_edit(move |s: &mut App| {
            let inputs = &mut s.windows.get_mut(window).panes.budgets.inputs;
            let (held, buffer) = inputs
                .entry(editing.clone())
                .or_insert_with(|| (seed.clone(), TextEdit::new(&seed)));
            if *held != seed {
                *held = seed.clone();
                *buffer = TextEdit::new(&seed);
            }
            buffer
        })
        .on_input_change(move |s: &mut App, tx| {
            if super::budget_shared::selected(s, window, pane) {
                return;
            }
            let Some((held, buffer)) = s
                .windows
                .get_mut(window)
                .panes
                .budgets
                .inputs
                .get_mut(&changed)
            else {
                return;
            };
            let text = buffer.text.clone();
            held.clone_from(&text);
            edit::typed(s, window, &scope, ticket, at, text);
            // Holding the row can rebuild it around the field mid-keystroke.
            crate::ui::focus_when_shown(tx, edit::field_key(pane, &scope, at));
        })
        .on_submit(move |s: &mut App, tx| edit::done(s, pane, &submit, ticket, tx))
        .on_input_key(move |s: &mut App, ev, tx| field_key_press(s, pane, &keys, ticket, ev, tx));
    let field = row()
        .w_full()
        .min_w(0.)
        .h(CONTROL_REGULAR)
        .px(S8)
        .center_y()
        .radius(RADIUS_CONTROL)
        .fill(p.raised)
        .border(1., if invalid { p.danger } else { p.control_rule })
        .border_layout()
        .focus_visible_within_ring(2., 0., p.control_ring)
        .child(input);
    col()
        .w(lay.amount)
        .min_w(0.)
        .gap(S4)
        .child(styled(label, LABEL, p.ink_3).a11y_hidden())
        .child(field)
}

/// The keys of an open row's field, for the editor opened with `ticket`:
/// Return closes the row as Done does, Escape closes it (putting back a
/// row whose input isn't held), and the save shortcut opens the review.
fn field_key_press(
    s: &mut App,
    pane: u64,
    scope: &Scope,
    ticket: Ticket,
    ev: &rune::KeyEvent,
    tx: &mut Tx,
) -> bool {
    if edit::shortcut(s, pane, ev, tx) {
        return true;
    }
    if ev.mods != Mods::default() || !matches!(ev.key, Key::Enter | Key::Escape) {
        return false;
    }
    if !tx.key_repeat() {
        if ev.key == Key::Escape {
            edit::escape(s, pane, scope, ticket, tx);
        } else {
            edit::done(s, pane, scope, ticket, tx);
        }
    }
    true
}

/// The fields of a row open in window `window`: what an empty field means
/// or, on an Alfonso's row with limits of its own, Use the default; the
/// day's and the month's fields; Done; and why the input isn't held, until
/// it is.
pub(super) fn fields(
    s: &App,
    window: WindowId,
    pane: u64,
    data: &Row,
    held: &Buffer,
    lay: Layout,
) -> El {
    let p = &s.palette;
    let ticket = held.ticket;
    // Editing an entry of a shared list makes this computer's own copy of
    // it: that line takes the place of the one about empty fields, except
    // over an Alfonso's Use the default.
    let copy = super::budget_named::copy_lead(s, &data.scope);
    let lead = if matches!(data.scope, Scope::Alfonso(_)) {
        if data.own {
            let scope = data.scope.clone();
            // In a row of its own, so it stands at the start of the column.
            Some(
                row().w_full().min_w(0.).child(
                    button(
                        s,
                        rules::USE_DEFAULT,
                        false,
                        Size::Compact,
                        true,
                        move |s, tx| edit::use_default(s, pane, &scope, ticket, tx),
                    )
                    .key(edit::use_default_key(pane, &data.scope)),
                ),
            )
        } else {
            None
        }
    } else if copy.is_some() {
        None
    } else {
        Some(styled(words::EMPTY_REMOVES, TEXT, p.ink_3).min_w(0.).wrap())
    };
    let scope = data.scope.clone();
    let done = button(s, rules::DONE, false, Size::Form, true, move |s, tx| {
        edit::done(s, pane, &scope, ticket, tx)
    })
    .key(edit::done_key(pane, &data.scope));
    let unresolved = edit::editors(s)
        .editor(&data.scope)
        .and_then(|editor| editor.unresolved.as_ref())
        .map(|unresolved| unresolved.words());
    let names = col()
        .min_w(0.)
        .gap(S4)
        .children(copy)
        .children(lead)
        .children(unresolved.map(|words| {
            styled(words.clone(), TEXT, p.danger)
                .key(edit::error_key(pane, &data.scope))
                .role("status")
                .label(words)
                .min_w(0.)
                .wrap()
        }));
    let cells = [DAY, MONTH].map(|at| money_field(s, window, pane, data, held, at, lay));
    let action = row().w(lay.action).justify_end().child(done);
    let line = if lay.wrapped {
        col()
            .w_full()
            .min_w(0.)
            .gap(S8)
            .px(lay.pad)
            .pt(S2)
            .pb(S12)
            .child(names)
            .child(
                row()
                    .w_full()
                    .min_w(0.)
                    .flex_wrap()
                    .gaps(S8, lay.gap)
                    .items_end()
                    .children(cells)
                    .child(action),
            )
    } else {
        row()
            .w_full()
            .min_w(0.)
            .gap(lay.gap)
            .px(lay.pad)
            .pt(S2)
            .pb(S12)
            .items_end()
            .child(names.grow(1.).shrink())
            .children(cells)
            .child(action)
    };
    line.fill(p.picked_wash)
}

/// The bar pinned under the list while the draft holds changes: how many,
/// what the one change is or where they are saved, why Review… or Discard
/// waits, then Discard and Review….
pub(super) fn foot(s: &App, window: WindowId, pane: u64, lay: Layout) -> Option<El> {
    let p = &s.palette;
    let key = edit::key(s)?;
    let review = crate::source::settings_reads::Driver::level_review(&s.data);
    let count = edit::change_count(s);
    if count == 0 && !review.locked(&key) {
        return None;
    }
    // The window that shows a switch back to the shared list alone has its
    // review over the page; there is nothing more to say here.
    if super::budget_named::foot_hidden(s, window) {
        return None;
    }
    let changes = edit::changes(s);
    let media = super::budget_media::reviews(s);
    let lists = super::budget_named::holds_lists(s);
    let summary = match (changes.as_slice(), media.as_slice(), lists) {
        ([one], [], false) => {
            let name = match &one.scope {
                Some(scope) => super::budgets::row_name(s, scope),
                None => String::new(),
            };
            one.line(&name)
        }
        ([], [one], false) => one.line(),
        ([], [], true) => {
            super::budget_named::foot_line(s).unwrap_or_else(|| words::THIS_COMPUTER_ONLY.into())
        }
        _ => words::THIS_COMPUTER_ONLY.into(),
    };
    // A whole list is this computer's own copy: the count says where the
    // changes go.
    let unsaved = if lists {
        format!("{} \u{b7} {}", words::unsaved(count), list_words::HERE)
    } else {
        words::unsaved(count)
    };
    let review_blocked = edit::review_blocked(s, window);
    let discard_blocked = edit::discard_blocked(s, window);
    // The window whose review is open shows it over the page: its bar says
    // nothing more.
    let own_review = edit::reviewing(s).is_some_and(|(reviewer, _)| reviewer == window);
    let why = review_blocked
        .clone()
        .or_else(|| edit::set_aside(s))
        .or(discard_blocked.clone())
        .filter(|_| !own_review);
    // Nothing can be applied any more, and Alfonso waits for these changes to
    // go before it opens again.
    let reopens = crate::module_health::recovery::restarted::stands(s);
    let lead = if reopens {
        let words = alfonso_core::service_restart::DISCARD_FIRST;
        col()
            .min_w(0.)
            .role("status")
            .label(words)
            .child(styled(words, TITLE, p.ink).min_w(0.).wrap())
    } else {
        col()
            .min_w(0.)
            .gap(S2)
            .role("status")
            .label(match &why {
                Some(why) => format!("{unsaved}. {summary}. {why}"),
                None => format!("{unsaved}. {summary}."),
            })
            .child(styled(unsaved, TITLE, p.ink).min_w(0.).wrap())
            .child(styled(summary, TEXT, p.ink_3).min_w(0.).wrap())
            .children(why.map(|why| styled(why, TEXT, p.page_warning).min_w(0.).wrap()))
    };
    let buttons = row()
        .gap(S8)
        .center_y()
        .child(
            button(
                s,
                words::DISCARD,
                false,
                Size::Form,
                discard_blocked.is_none(),
                move |s, tx| edit::discard(s, pane, tx),
            )
            .key(discard_key(pane)),
        )
        .child(
            button(
                s,
                words::REVIEW,
                true,
                Size::Form,
                review_blocked.is_none() && !reopens,
                move |s, tx| edit::review(s, pane, tx),
            )
            .key(review_key(pane)),
        );
    let bar = if lay.wrapped {
        col()
            .w_full()
            .min_w(0.)
            .gap(S8)
            .child(lead.w_full())
            .child(row().w_full().justify_end().child(buttons))
    } else {
        row()
            .w_full()
            .min_w(0.)
            .gap(S12)
            .center_y()
            .child(lead.grow(1.).shrink())
            .child(buttons)
    };
    Some(
        col().w_full().min_w(0.).pt(S8).pb(S12).child(
            bar.px(S12)
                .py(S10)
                .radius(RADIUS_CARD)
                .fill(p.raised)
                .border(1., p.rule)
                .border_layout(),
        ),
    )
}
