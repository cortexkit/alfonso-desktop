//! Programs, first on Third-Party Harnesses' settings page: each program
//! CortexKit can run chats in, how it stands on this computer and whose
//! copy it is, with the buttons that install one or remove CortexKit's own.
//! The rows are core's (`alfonso_core::panes::harness_install::rows`).

use alfonso_core::panes::harness_install::{self as rules, Opens, Row};
use alfonso_core::wire::harness_programs::{MODULE_ID, Write};
use alfonso_core::wire::settings::Level;
use rune::{El, Tx, col, el, row};

use super::toolbar::styled;
use super::{Edge, Page, shown_page, views};
use crate::state::{App, InWindow, Which};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{
    S2, S4, S6, S8, S10, S12, S16, SETTINGS_ROW_TITLE, UPDATES_DETAIL, UPDATES_ROW_END,
    UPDATES_ROW_START, UPDATES_SECTION,
};

/// The page's width under which a row's buttons go under its words.
const NARROW: f32 = 500.;

/// Whether window `which` shows the programs: Third-Party Harnesses' page
/// for this whole computer. A project's or a workspace's page holds only
/// its settings.
pub(crate) fn shown_in(s: &App, which: impl Which) -> bool {
    super::shows_settings(s, which)
        && matches!(shown_page(s, which), Page::Module(id) if id == MODULE_ID)
        && views(s, which).level == Level::User
}

/// The key of the button of the program `harness` that opens `opens`.
pub(crate) fn button_key(pane: u64, harness: &str, opens: Opens) -> String {
    let does = match opens {
        Opens::Install => "install",
        Opens::Remove => "remove",
        Opens::Settings => "settings",
    };
    format!("settings-program-{pane}-{harness}-{does}")
}

/// The part, once the programs were read. Before that the page shows its
/// settings alone rather than a list with nothing in it.
pub(super) fn part(s: &InWindow, pane: u64, module: &str, width: f32) -> Option<El> {
    if module != MODULE_ID || views(s, s.id()).level != Level::User {
        return None;
    }
    let p = &s.palette;
    let rows = rules::rows(&s.data.harness_programs.programs);
    if rows.is_empty() {
        return None;
    }
    let count = rows.len();
    let listed = super::rules::module_row(&s.data.settings, module).is_some();
    let rows = rows.into_iter().enumerate().map(|(i, program)| {
        let edge = Edge::at(i, count);
        super::frame_with_divider(card_row(s, pane, width, program, listed), edge, p, || {
            row()
                .w_full()
                .px(UPDATES_ROW_START)
                .child(el().w_full().h(1.).fill(p.rule))
        })
    });
    Some(
        col()
            .w_full()
            .min_w(0.)
            .gap(S8)
            .pt(S4)
            .pb(S12)
            .child(
                styled(rules::PROGRAMS, UPDATES_SECTION, p.ink)
                    .role("heading")
                    .label(rules::PROGRAMS)
                    .min_w(0.),
            )
            .child(
                col()
                    .w_full()
                    .min_w(0.)
                    .role("list")
                    .label(rules::PROGRAMS)
                    .children(rows),
            ),
    )
}

fn card_row(s: &InWindow, pane: u64, width: f32, program: Row, listed: bool) -> El {
    let p = &s.palette;
    let removing =
        s.data.harness_programs.programs.sending(&program.harness) == Some(Write::Remove);
    let spoken = format!("{}, {}", program.name, program.facts);
    let words = col()
        .min_w(0.)
        .shrink()
        .grow(1.)
        .gap(S2)
        .child(
            styled(program.name, SETTINGS_ROW_TITLE, p.ink)
                .min_w(0.)
                .wrap_anywhere(),
        )
        .child(
            styled(
                program.facts,
                UPDATES_DETAIL,
                if program.warns {
                    p.page_warning
                } else {
                    p.ink_3
                },
            )
            .key(format!("settings-program-{pane}-{}-facts", program.harness))
            .min_w(0.)
            .wrap_anywhere(),
        );
    let buttons: Vec<El> = program
        .buttons
        .into_iter()
        .map(|(label, opens)| {
            let key = button_key(pane, &program.harness, opens);
            let harness = program.harness.clone();
            let from = key.clone();
            let button = action::button(p, &label, Weight::Plain, Size::Compact, listed)
                .key(key)
                .label(format!("{label} {}", program.name));
            if !listed {
                return button.disabled(true).focusable(false);
            }
            if removing {
                return action::dim_waiting(button);
            }
            crate::ui::pressable(button, move |s: &mut App, tx: &mut Tx| {
                let write = match opens {
                    Opens::Remove => Write::Remove,
                    Opens::Install | Opens::Settings => Write::Install,
                };
                crate::dialog::harness_program::open(s, &harness, write, false, &from, tx);
            })
        })
        .collect();
    let controls = (!buttons.is_empty()).then(|| row().center_y().gap(S6).children(buttons));
    let content = if width < NARROW {
        col().gap(S10).child(words).children(controls)
    } else {
        row().center_y().gap(S16).child(words).children(controls)
    };
    content
        .role("listitem")
        .label(spoken)
        .w_full()
        .min_w(0.)
        .min_h(58.)
        .py(S10)
        .pl(UPDATES_ROW_START)
        .pr(UPDATES_ROW_END)
}

/// Third-Party Harnesses' page with its own settings, for a picture or a
/// test that gives the programs.
pub(crate) fn scene(s: &mut App) {
    super::scenes::capy::open(
        s,
        Page::Module(MODULE_ID.into()),
        alfonso_core::panes::settings::depth::Depth::Simple,
        true,
        true,
    );
}
