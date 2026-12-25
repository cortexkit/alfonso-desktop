//! A written file is shown as a document, rather than as the tool's input.

use alfonso_core::panes::call_dialog::page::FileContent;
use rune::{El, col, row};

use super::Props;
use crate::state::{InWindow, Which};
use crate::ui::scale::{S6, S8, S10, S12, S16};
use crate::{
    dialog::call::{
        Dialog, Opened, active_mut, copy,
        draw::{caption, card, expand_bar, icon_button, source_code},
    },
    icons,
    panes::document,
    source_syntax::SourceSyntax,
    state::App,
    ui::kit,
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::dialog::call) struct Face {
    pub source: bool,
    expanded: bool,
}

impl Face {
    pub(super) fn expanded(opened: &Opened, part: &[usize]) -> bool {
        Self::held(opened, part).expanded
    }

    pub(super) fn expand(s: &mut App, which: impl Which, part: &[usize]) {
        change(s, which, part, |face| face.expanded = true);
    }

    fn held(opened: &Opened, part: &[usize]) -> Self {
        opened.file_faces.get(part).copied().unwrap_or_default()
    }
}

fn change(s: &mut App, which: impl Which, part: &[usize], pick: impl FnOnce(&mut Face)) {
    let Some(Dialog::Call(opened)) = &*s.windows.get(which).dialog else {
        return;
    };
    let held = Face::held(opened, part);
    let mut next = held;
    pick(&mut next);
    if next != held
        && let Some(opened) = active_mut(s, which)
    {
        opened.file_faces.insert(part.to_vec(), next);
    }
}

pub(super) fn draw(s: &InWindow, opened: &Opened, props: &Props, part: &[usize]) -> El {
    let window = s.id();
    let p = &s.palette;
    let file = FileContent::from_props(props);
    let face = Face::held(opened, part);
    let markdown = file.is_markdown();
    let formatted = markdown && !face.source;
    let key = format!("call-file-content-{part:?}");
    let copy_text = file.text.to_owned();
    let actions = row()
        .center_y()
        .gap(S8)
        .children(markdown.then(|| {
            let part = part.to_vec();
            kit::choice(
                s,
                format!("{key}-face"),
                "File",
                &[kit::Choice::text("Formatted"), kit::Choice::text("Source")],
                usize::from(face.source),
                move |s, picked, _| change(s, window, &part, |face| face.source = picked == 1),
            )
        }))
        .child(icon_button(
            format!("{key}-copy"),
            &icons::COPY,
            "Copy",
            s.windows.get(window).gate.looks_only(),
            p,
            move |s, tx| copy(s, copy_text.clone(), tx),
        ));

    let (shown, hidden) = if face.expanded {
        (file.text, 0)
    } else {
        file.preview()
    };
    // Both faces take their height from layout; the same number of source
    // lines can produce a heading, a table, or several paragraphs.
    let content = if formatted {
        let from = opened.chat.clone();
        document::markdown(s, shown.to_owned(), move |s, link, tx| {
            document::open_link(s, link, from.clone(), None, tx);
        })
        .key(format!("{key}-formatted"))
    } else {
        let syntax = if markdown {
            Vec::new()
        } else {
            // The whole excerpt is one text element, so its spans start at
            // byte zero even when they cover more than one line.
            SourceSyntax::new(file.path, [file.text]).spans(
                &crate::palette::syntax_theme(&s.kit),
                0,
                shown.len(),
            )
        };
        source_code(s, shown, syntax).key(format!("{key}-source"))
    };
    let body = card(p, 8.)
        .child(
            col()
                .w_full()
                .min_w(0.)
                .px(if formatted { S16 } else { S12 })
                .py(S10)
                .child(content),
        )
        .children((hidden > 0).then(|| {
            let part = part.to_vec();
            let unit = if hidden == 1 { "line" } else { "lines" };
            expand_bar(
                p,
                format!("{hidden} more {unit}"),
                format!("{key}-all"),
                move |s, _| {
                    Face::expand(s, window, &part);
                },
            )
        }));
    col()
        .key(key)
        .w_full()
        .min_w(0.)
        .gap(S6)
        .child(caption("File", &file.line_count(), Some(actions), p))
        .child(body)
}
