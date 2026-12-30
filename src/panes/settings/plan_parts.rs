//! What a settings card asks for besides changed settings, drawn as the rows
//! of `file_change.rs` are: a file replaced because nobody can read it, a
//! safety level, CortexKit's own settings, settings files in a project's or
//! workspace's folder, and the projects the plan reaches. The words are
//! core's (`alfonso_core::panes::settings::plan_parts`).

use alfonso_core::panes::settings::plan_parts::{self as rules, Told};
use rune::{El, TextStyle, col, row, text};

use crate::panes::ask_dialog::approval_view::spoken;
use crate::state::App;
use crate::ui::icon;
use crate::ui::scale::{
    BODY, PLAN_INSET, PLAN_PATH, PLAN_RADIUS, PLAN_SAYS, PLAN_TITLE, S4, S8, S10, TEXT,
};

/// The cards for `told`, above those of the settings the plan changes. All
/// of a path or a value shows, however long, since the person approves
/// exactly that; every line can be selected.
pub(crate) fn cards(s: &App, told: &Told) -> Vec<El> {
    let p = &s.palette;
    let line = |words: &str, style: TextStyle, ink| {
        spoken::line(words);
        text(words.to_owned())
            .font(style)
            .color(ink)
            .min_w(0.)
            .shrink()
            .wrap_anywhere()
            .selectable(true)
            .selection_color(s.kit.selection())
    };
    let note = |words: &str| line(words, TEXT, p.ink_3);
    let mut cards = Vec::new();

    let replaced = told.replaced.as_ref().map(|replaced| {
        let spoken = std::iter::once(&replaced.sentence).chain(&replaced.path);
        item("settings-plan-replaced".into(), spoken.map(String::as_str))
            .child(line(&replaced.sentence, PLAN_SAYS, p.ink))
            .children(
                replaced
                    .path
                    .as_deref()
                    .map(|path| line(path, PLAN_PATH, p.ink_3)),
            )
    });
    let level = told.safety_level.as_deref().map(|level| {
        item("settings-plan-level".into(), [level]).child(line(level, PLAN_SAYS, p.ink))
    });
    let first: Vec<El> = replaced.into_iter().chain(level).collect();
    if !first.is_empty() {
        cards.push(boxed(s, first).key("settings-plan-first"));
    }
    if let Some(own) = &told.own {
        spoken::line(rules::OWN_SETTINGS);
        let spoken = own.lines.iter().map(String::as_str);
        let spoken = spoken.chain(own.notes.iter().copied());
        let lines = item("settings-plan-own".into(), spoken)
            .children(own.lines.iter().map(|words| line(words, PLAN_SAYS, p.ink)))
            .children(own.notes.iter().map(|words| note(words)));
        cards.push(titled(s, rules::OWN_SETTINGS, "settings", vec![lines]));
    }
    let affected = || {
        told.affected
            .as_deref()
            .map(|words| note(words).key("settings-plan-affected").px(PLAN_INSET))
    };
    if told.files.is_empty() {
        cards.extend(affected());
    } else {
        spoken::line(rules::FILES);
        let rows = told.files.iter().enumerate().map(|(at, file)| {
            let spoken = [&*file.module, &*file.says, &*file.place];
            item(format!("settings-plan-file-{at}"), spoken)
                .child(line(&file.module, BODY, p.ink))
                .child(line(&file.says, PLAN_SAYS, p.ink))
                .child(note(&file.place))
        });
        cards.push(titled(s, rules::FILES, "file-pen-line", rows.collect()).children(affected()));
    }
    cards
}

/// One row, with the room a changed setting's row has, read aloud as
/// `spoken`.
fn item<'a>(key: String, spoken: impl IntoIterator<Item = &'a str>) -> El {
    let spoken: Vec<&str> = spoken.into_iter().collect();
    col()
        .key(key)
        .role("group")
        .label(alfonso_core::visible_text::spoken(&spoken.join(" ")))
        .w_full()
        .min_w(0.)
        .px(PLAN_INSET)
        .py(S10)
        .gap(S4)
}

fn boxed(s: &App, rows: Vec<El>) -> El {
    let p = &s.palette;
    col()
        .w_full()
        .min_w(0.)
        .fill(p.raised)
        .radius(PLAN_RADIUS)
        .border(1., p.rule)
        .border_layout()
        .children(rows.into_iter().enumerate().map(|(at, item)| {
            if at == 0 {
                item
            } else {
                item.border_sides([1., 0., 0., 0.], p.rule).border_layout()
            }
        }))
}

fn titled(s: &App, title: &'static str, mark: &'static str, rows: Vec<El>) -> El {
    let p = &s.palette;
    col()
        .key(format!("settings-plan-{mark}"))
        .w_full()
        .min_w(0.)
        .gap(S8)
        .child(
            row()
                .min_w(0.)
                .shrink()
                .gap(S8)
                .center_y()
                .child(icon(crate::icons::module_icon(Some(mark)), 14., p.ink_2).a11y_hidden())
                .child(
                    text(title)
                        .font(PLAN_TITLE)
                        .color(p.ink)
                        .nowrap()
                        .role("heading")
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                ),
        )
        .child(boxed(s, rows))
}
