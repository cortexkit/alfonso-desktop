use alfonso_core::wire::flows::{Scope, Tab};
use rune::{Cursor, El, Key, Mods, TextEdit, TextStyle, Tx, col, row, text_input};

use super::{App, GUTTER, LINE_HEIGHT, Palette, REGULAR, clear_end, line, list_key, rules};
use crate::icons;
use crate::state::{InWindow, Which};
use crate::ui::icon;
use crate::ui::picker::{self, Lead, Words};
use crate::ui::scale::{RADIUS_CONTROL, S6, S8};

pub(super) fn search_key(pane: u64) -> String {
    format!("flows-{pane}-search")
}
pub(super) fn scope_key(pane: u64) -> String {
    format!("flows-{pane}-alfonso")
}

pub(super) fn pick_tab(s: &mut App, pane: u64, tab: Tab, tx: &mut Tx) {
    if s.data.flows.tab != tab {
        s.data.flows.tab = tab;
        s.data.disarm_flows();
        clear_end(s);
        tx.scroll_to_y(list_key(pane), 0.);
    }
}

/// The Flows place's controls: its Flows and Templates switch, the search,
/// and on the Flows tab the state filter beside the Alfonso picker.
pub(super) fn draw(s: &InWindow, pane: u64) -> El {
    let held = &s.data.flows;
    let p = &s.palette;
    let tabs = crate::ui::switch(p).children(
        [(Tab::Flows, "Automations"), (Tab::Templates, "Templates")].map(|(tab, name)| {
            segment(
                format!("flows-{pane}-tab-{name}"),
                name,
                "tab",
                held.tab == tab,
                p,
            )
            .on_press(move |s: &mut App, tx: &mut Tx| pick_tab(s, pane, tab, tx))
        }),
    );
    let bar = bar()
        .child(row().child(tabs))
        .child(search(s, pane, held.tab));
    if held.tab == Tab::Flows {
        bar.child(filter_row(s, pane).child(scope_button(s, pane)))
    } else {
        bar
    }
}

/// The controls of a Flows pane in an Alfonso's group: the search and the
/// state filter. It has no Alfonso picker, since the group says whose flows
/// show, and no Templates tab, since templates are the whole computer's and
/// the Flows place shows them.
pub(super) fn narrowing(s: &InWindow, pane: u64) -> El {
    bar()
        .child(search(s, pane, Tab::Flows))
        .child(filter_row(s, pane))
}

fn bar() -> El {
    col().w_full().min_w(0.).px(GUTTER).pb(S8).gap(S6)
}

/// The state filter, in a row that wraps whatever stands beside it onto a
/// line of its own when the pane is narrow.
fn filter_row(s: &InWindow, pane: u64) -> El {
    let held = &s.data.flows;
    let p = &s.palette;
    let filters = crate::ui::switch(p).children(rules::STATE_FILTERS.map(|(filter, name)| {
        segment(
            format!("flows-{pane}-filter-{name}"),
            name,
            "radio",
            held.filter == filter,
            p,
        )
        .on_press(move |s: &mut App, tx: &mut Tx| {
            if s.data.flows.filter != filter {
                s.data.flows.filter = filter;
                clear_end(s);
                tx.scroll_to_y(list_key(pane), 0.);
            }
        })
    }));
    row()
        .w_full()
        .min_w(0.)
        .gap(S6)
        .center_y()
        .justify_between()
        .flex_wrap()
        .child(filters)
}

fn segment(key: String, label: &'static str, role: &'static str, picked: bool, p: &Palette) -> El {
    crate::ui::switch_segment(
        row()
            .key(key)
            .role(role)
            .label(label)
            .focusable(true)
            .focus_selected(picked)
            .cursor(Cursor::Pointer)
            .child(line(
                label,
                12.,
                crate::ui::MEDIUM,
                if picked { p.ink } else { p.ink_2 },
            )),
        picked,
        p,
    )
}

fn edit(s: &mut App, which: impl Which, tab: Tab) -> &mut TextEdit {
    let state = &mut s.windows.get_mut(which).panes.flows;
    match tab {
        Tab::Flows => &mut state.query,
        Tab::Templates => &mut state.template_query,
    }
}

fn clear(s: &mut App, pane: u64, tab: Tab, tx: &mut Tx) {
    *edit(s, tx.window_key(), tab) = TextEdit::new("");
    // Only this window's list changed, so only its end record goes.
    *s.windows.get(tx.window_key()).panes.flows.end.borrow_mut() = None;
    crate::ui::focus(tx, search_key(pane));
    tx.scroll_to_y(list_key(pane), 0.);
}

fn search(s: &InWindow, pane: u64, tab: Tab) -> El {
    let p = &s.palette;
    let window = s.id();
    let state = &s.window().panes.flows;
    let (value, label) = match tab {
        Tab::Flows => (&state.query, "Search automations"),
        Tab::Templates => (&state.template_query, "Search templates"),
    };
    let field = text_input(value, TextStyle::new(13., REGULAR).lh(13. * LINE_HEIGHT))
        .key(search_key(pane))
        .label(label)
        .single_line()
        .placeholder(label, p.ink_3)
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .min_w(0.)
        .grow(1.)
        .no_focus_ring()
        .on_edit(move |s: &mut App| edit(s, window, tab))
        .on_input_key(move |s: &mut App, ev, tx| {
            if ev.key == Key::Escape && ev.mods == Mods::default() {
                if edit(s, tx.window_key(), tab).text.is_empty() {
                    crate::ui::focus(tx, crate::holder::pane_key(pane));
                } else {
                    clear(s, pane, tab, tx);
                }
                true
            } else {
                false
            }
        });
    let field = if state.search_scene && tab == Tab::Flows {
        field.autofocus()
    } else {
        field
    };
    row()
        .w_full()
        .min_w(0.)
        .h(30.)
        .center_y()
        .gap(S6)
        .px(S8)
        .radius(RADIUS_CONTROL)
        .fill(p.sheet)
        .border(
            1.,
            if state.search_scene && tab == Tab::Flows {
                p.control_ring
            } else {
                p.control_rule
            },
        )
        .border_layout()
        .focus_visible_within_ring(2., 0., p.control_ring)
        .child(field)
        .children((!value.text.is_empty()).then(|| {
            row()
                .key(format!("flows-{pane}-clear-search"))
                .role("button")
                .label("Clear search")
                .focusable(true)
                .cursor(Cursor::Pointer)
                .child(icon(&icons::X, 13., p.ink_3).a11y_hidden())
                .on_press(move |s: &mut App, tx: &mut Tx| clear(s, pane, tab, tx))
        }))
}

/// Opens the Alfonso picker under its button.
pub(super) fn open_scope(s: &mut App, pane: u64, tx: &mut Tx) {
    let opened = scope_picker(s, pane);
    picker::open(s, opened, tx);
}

/// The Alfonso picker of pane `pane`, as it opens: every Alfonso, then
/// each Alfonso in the rail's order, the current pick checked.
pub(super) fn scope_picker(s: &App, pane: u64) -> picker::Opened {
    let scope = &s.data.flows.scope;
    let order = crate::rail::order(&s.model, None);
    let choices = rules::scope_choices(&order, scope, &s.model);
    let picked = choices.iter().position(|choice| &choice.scope == scope);
    let rows = choices
        .iter()
        .map(|choice| picker::Row {
            line: None,
            label: choice.label.to_owned(),
            lead: match &choice.scope {
                Some(agent) => Lead::Creature(agent.clone()),
                None => Lead::Mark(&icons::USERS),
            },
            mark: None,
        })
        .collect();
    let scopes: Vec<Scope> = choices.into_iter().map(|choice| choice.scope).collect();
    let words = Words {
        list: rules::ALFONSOS,
        find: rules::FIND_ALFONSO,
        none: rules::NO_ALFONSO_MATCHES,
    };
    picker::Opened::new(scope_key(pane), words, rows, picked, move |s, at, tx| {
        if let Some(scope) = scopes.get(at) {
            pick_scope(s, pane, scope.clone(), tx);
        }
    })
}

/// Reads the list for `scope`, unless it is read for it already.
fn pick_scope(s: &mut App, pane: u64, scope: Scope, tx: &mut Tx) {
    if s.data.flows.scope != scope {
        s.data.disarm_flows();
        rules::change_scope(&mut s.data.flows, scope);
        clear_end(s);
        tx.scroll_to_y(list_key(pane), 0.);
    }
}

fn scope_button(s: &InWindow, pane: u64) -> El {
    let scope = &s.data.flows.scope;
    let key = scope_key(pane);
    let open = picker::open_from(s, s.id(), &key);
    picker::button(
        s,
        key,
        rules::scope_label(scope, &s.model),
        scope.clone().map(Lead::Creature),
        rules::scope_spoken(scope, &s.model),
        open,
        move |s: &mut App, tx| open_scope(s, pane, tx),
    )
}
