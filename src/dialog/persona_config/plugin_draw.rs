//! The Plugins tab: the line saying what a plugin does for the Alfonso; then a
//! card of the plugins installed on the Alfonso's computer, under a heading
//! naming that computer and counting how many are on in the draft, each with
//! its switch and its title. A plugin on this computer has the catalog's
//! description and counts too, and the arrow that opens it in the Catalog; one
//! on a paired computer has neither, since this computer's catalog knows
//! nothing of it. With none installed, the card says so, beside the button that
//! opens the Catalog on this computer; before the list is read, or for an
//! Alfonso whose computer can't be read now, it says the list isn't read.
//! Neither has a heading. The hire form, before the Alfonso exists, has no such
//! tab.

use std::rc::Rc;

use alfonso_core::panes::persona_config::plugins::{self as rules, Body, Catalog, PluginRow};
use alfonso_core::panes::persona_config::{Check, Tab};
use rune::{Cursor, El, col, el, row};

use super::draw::{about_line, card, checkbox, heading, nearby_rows, words};
use super::{
    AccessAt, Opened, PLUGINS_CATALOG, install, open_plugin, plugin_key, plugin_key_at,
    plugin_read, toggle_plugin,
};
use crate::dialog::frame_text;
use crate::icons;
use crate::state::{App, InWindow};
use crate::ui::scale::{S2, S4, S8, S12, S16};
use crate::ui::{MEDIUM, REGULAR, icon};

/// The tab's content for the Alfonso named `name`; none before a hire.
pub(super) fn section(s: &InWindow, opened: &Opened, name: &str) -> Option<El> {
    let agent = opened.agent.as_deref()?;
    let held = s.data.configurations.of(agent);
    let place = super::plugin_place(s, opened);
    let (read, read_at) = plugin_read(held, place.as_ref());
    let cloud = &s.data.cloud_catalog;
    let connected = crate::panes::catalog::connected_plugins(s);
    let catalog = Catalog {
        packages: cloud.packages.as_deref(),
        directory: &cloud.directory,
        connected: &connected,
    };
    let switches = opened.switches_over(place.as_ref().map(|place| &place.at));
    let shown = rules::section(&read, &catalog, switches);
    let body = match (shown.body, read_at) {
        (Body::Unread(line), _) => card(s, [unread(s, &line)]),
        (Body::NoneInstalled, _) => card(s, [none_installed(s)]),
        (Body::NoneOn(line), _) => card(s, [none_on(s, &line)]),
        (Body::Rows(rows), Some(at)) => {
            let rows = Rc::new(rows);
            let keys = rows.clone();
            let at = at.clone();
            let drawn_at = at.clone();
            nearby_rows(
                rows.len(),
                move |_, i| plugin_key_at(&at, &keys[i].package, "slice"),
                move |s, i| plugin_row(s, &rows[i], &drawn_at),
            )
        }
        // Rows come only from a list, which says where it was read.
        (Body::Rows(_), None) => card(s, [unread(s, rules::NOT_READ_YET)]),
    };
    let about = rules::about(name);
    // Only a list with plugins in it has a count, and the heading it
    // stands beside.
    let top = match &shown.count {
        Some(count) => heading(
            s,
            &shown.heading,
            Some(count.as_str()),
            Some(about.as_str()),
        ),
        None => col().px(S4).child(about_line(s, &about, &[])),
    };
    Some(
        col()
            .key("persona-config-plugins")
            .w_full()
            .min_w(0.)
            .gap(S8)
            .child(top)
            .child(body),
    )
}

/// The line in place of the rows: not read yet, or why the read failed.
fn unread(s: &App, line: &str) -> El {
    col()
        .key("persona-config-plugins-unread")
        .w_full()
        .min_w(0.)
        .px(S16)
        .py(14.)
        .child(words(line, 12.5, 17., REGULAR, s.palette.ink_3))
}

/// No plugin is installed: they come from the Catalog, which the button
/// beside the words opens, a compact plain button in the Ask dialog's flat
/// style.
fn none_installed(s: &App) -> El {
    use crate::ui::action::{self, Size, Weight};
    let open = action::button(
        &s.palette,
        rules::OPEN_CATALOG,
        Weight::Plain,
        Size::Compact,
        true,
    )
    .on_press(|s: &mut App, tx: &mut rune::Tx| install(s, Tab::Plugins, tx))
    .key(PLUGINS_CATALOG)
    .press_on_return();
    none_row(s, rules::NONE_INSTALLED, Some(open))
}

/// No plugin is installed on the paired computer the Alfonso is on: the
/// words alone, in the same place and type as on this computer. This
/// computer's Catalog installs nothing there, so no button opens it.
fn none_on(s: &App, line: &str) -> El {
    none_row(s, line, None).key("persona-config-plugins-none-there")
}

/// The card's one row when no plugin is installed: `line`, and beside it
/// `open`, the way to the Catalog, where there is one.
fn none_row(s: &App, line: &str, open: Option<El>) -> El {
    row()
        .w_full()
        .min_w(0.)
        .px(S16)
        .py(14.)
        .gap(S12)
        .center_y()
        .child(
            words(line, 12.5, 17., REGULAR, s.palette.ink_2)
                .grow(1.)
                .shrink(),
        )
        .children(open)
}

/// One plugin of the list read at `at`: its switch and title, and for a
/// plugin on this computer the catalog's description and counts; under
/// them, once it is switched on in the draft, that Save asks this computer
/// to confirm, or why Save's call for it didn't switch it. A refused plugin
/// stands on a faint danger-coloured fill, a switched one on the picked
/// wash.
fn plugin_row(s: &App, shown: &PluginRow, at: &AccessAt) -> El {
    let p = &s.palette;
    let key = |part: &str| plugin_key_at(at, &shown.package, part);
    let (package, drawn) = (shown.package.clone(), at.clone());
    let check = checkbox(
        s,
        key("check"),
        shown.title.clone(),
        shown.check,
        shown.checkable,
        move |s, tx| toggle_plugin(s, &package, &drawn, tx),
    )
    .tab_index(0);
    let fill = if shown.refused.is_some() {
        p.danger.alpha(0.08)
    } else if shown.changed {
        p.picked_wash
    } else {
        p.sheet
    };
    let refused = shown.refused.clone().map(|why| {
        row()
            .key(key("refused"))
            .w_full()
            .min_w(0.)
            .gap(S4)
            .pt(S2)
            .items_start()
            .child(
                el().pt(S2)
                    .child(icon(&icons::CIRCLE_ALERT, 12., p.danger).a11y_hidden()),
            )
            .child(words(why, 12., 17., REGULAR, p.danger).grow(1.).shrink())
    });
    let text_side = col()
        .grow(1.)
        .min_w(200.)
        .shrink()
        .gap(S2)
        .opacity(if shown.check == Check::Greyed {
            0.6
        } else {
            1.
        })
        .child(
            frame_text(shown.title.clone(), 13., 18., MEDIUM, p.ink)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .children(
            shown
                .line
                .clone()
                .map(|line| words(line, 12., 17., REGULAR, p.ink_3)),
        )
        .children(
            shown
                .confirm
                .clone()
                .map(|note| words(note, 12., 17., REGULAR, p.ink_2)),
        )
        .children(refused);
    col()
        .key(key("row"))
        .w_full()
        .min_w(0.)
        .px(S16)
        .py(S12)
        .fill(fill)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .gap(S12)
                .items_start()
                .child(el().pt(1.).child(check))
                .child(text_side)
                .children(shown.opens.then(|| opener(s, shown))),
        )
}

/// The arrow that opens the plugin in the Catalog, where its own pane says
/// what it does.
fn opener(s: &App, shown: &PluginRow) -> El {
    let p = &s.palette;
    let package = shown.package.clone();
    crate::ui::pressable(
        row()
            .key(plugin_key(&shown.package, "open"))
            .size(20., 20.)
            .center()
            .radius(4.)
            .role("button")
            .label(rules::open_label(&shown.title))
            .focusable(true)
            .keyboard_focus_only()
            .press_on_return()
            .hover(p.sheet_3)
            .cursor(Cursor::Pointer)
            .child(icon(&icons::CHEVRON_RIGHT, 14., p.ink_4)),
        move |s, tx| open_plugin(s, &package, tx),
    )
}
