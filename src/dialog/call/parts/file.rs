//! A written file, or a Markdown file that was read, is shown as a document,
//! rather than as the tool's input or its answer.

use std::collections::BTreeMap;

use alfonso_core::panes::{call_dialog::page::FileContent, call_view::ReadMarkdown};
use rune::{El, Key, KeyEvent, Mods, Tx, col, row};

use super::Props;
use crate::state::{InWindow, Which};
use crate::ui::scale::{S6, S8, S10, S12, S16};
use crate::{
    dialog::call::{
        Dialog, Opened, active_mut, copy,
        draw::{caption, card, expand_bar, icon_button, source_code},
        view::note_bar,
    },
    icons,
    panes::document,
    source_syntax::SourceSyntax,
    state::App,
    ui::kit,
};

/// How the person has a file's card, by the path of its part.
pub(in crate::dialog::call) type Faces = BTreeMap<Vec<usize>, Face>;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::dialog::call) struct Face {
    /// The side the person picked. Until then the file decides.
    source: Option<bool>,
    expanded: bool,
}

impl Face {
    /// The face of a card on which the person picked Source.
    pub(in crate::dialog::call) fn on_source() -> Self {
        Self {
            source: Some(true),
            expanded: false,
        }
    }

    /// The face of a card whose fold the person opened.
    pub(in crate::dialog::call) fn unfolded() -> Self {
        Self {
            source: None,
            expanded: true,
        }
    }

    pub(super) fn expanded(opened: &Opened, part: &[usize]) -> bool {
        Self::held(&opened.file_faces, part).expanded
    }

    pub(super) fn expand(s: &mut App, which: impl Which, part: &[usize]) {
        change(s, which, part, |face| face.expanded = true);
    }

    fn held(faces: &Faces, part: &[usize]) -> Self {
        faces.get(part).copied().unwrap_or_default()
    }
}

fn change(s: &mut App, which: impl Which, part: &[usize], pick: impl FnOnce(&mut Face)) {
    let Some(Dialog::Call(opened)) = &*s.windows.get(which).dialog else {
        return;
    };
    let held = Face::held(&opened.file_faces, part);
    let mut next = held;
    pick(&mut next);
    if next != held
        && let Some(opened) = active_mut(s, which)
    {
        opened.file_faces.insert(part.to_vec(), next);
    }
}

pub(super) fn draw(
    s: &InWindow,
    opened: &Opened,
    props: &Props,
    part: &[usize],
    row_head: Option<super::super::file_open::RowHead<'_>>,
) -> El {
    let file = FileContent::from_props(props);
    let shown = FileCard {
        key: format!("call-file-content-{part:?}"),
        part,
        face: Face::held(&opened.file_faces, part),
        about: file.line_count(),
        opening_fence: None,
        note: None,
        file,
    };
    let open = super::super::file_open::Scope::new(s, opened);
    shown.draw(s, |shown| {
        let file = &shown.file;
        let (text, _) = shown.preview();
        if let Some(opened) = open.as_ref().and_then(|scope| {
            super::super::view::written_file(
                s,
                &format!("{}-written", shown.key),
                file.path,
                text,
                scope,
                row_head,
            )
        }) {
            return shown.expander(s, opened);
        }
        let syntax = if file.is_markdown() {
            Vec::new()
        } else {
            // The whole excerpt is one text element, so its spans start at
            // byte zero even when they cover more than one line.
            SourceSyntax::new(file.path, [file.text]).spans(
                &crate::palette::syntax_theme(&s.kit),
                0,
                text.len(),
            )
        };
        let source = source_code(s, text, syntax).key(format!("{}-source", shown.key));
        shown.folded(s, source, S12)
    })
}

/// A Markdown file that was read. Its Source is `numbered`, the card that any
/// other file's lines have.
pub(in crate::dialog::call) fn read(
    s: &InWindow,
    (key, part, faces): (&str, &[usize], &Faces),
    file: &ReadMarkdown,
    note: Option<&str>,
    numbered: impl FnOnce() -> El,
) -> El {
    let shown = FileCard {
        key: format!("{key}-file"),
        part,
        face: Face::held(faces, part),
        file: file.content(),
        about: file.about.clone(),
        opening_fence: file.opening_fence.as_deref(),
        note,
    };
    shown.draw(s, |_| numbered())
}

/// A file's caption with its buttons, over the card of its text.
struct FileCard<'a> {
    key: String,
    part: &'a [usize],
    face: Face,
    file: FileContent<'a>,
    /// How many lines these are, or which ones.
    about: String,
    opening_fence: Option<&'a str>,
    note: Option<&'a str>,
}

impl FileCard<'_> {
    fn on_source(&self) -> bool {
        self.face.source.unwrap_or(self.opening_fence.is_some())
    }

    /// The text in sight, and how many lines the fold hides.
    fn preview(&self) -> (&str, usize) {
        if self.face.expanded {
            (self.file.text, 0)
        } else {
            self.file.preview()
        }
    }

    /// `source` draws the card of a file that isn't formatted, or whose
    /// Source was picked.
    fn draw(&self, s: &InWindow, source: impl FnOnce(&Self) -> El) -> El {
        let content = if self.file.is_markdown() && !self.on_source() {
            // The height comes from layout: the same number of lines can be a
            // heading, a table, or several paragraphs.
            let preview = self.preview().0;
            let source = match self.opening_fence {
                Some(fence) => format!("{fence}\n{preview}"),
                None => preview.to_owned(),
            };
            let text = document::markdown(s, source, crate::dialog::call::open_link)
                .key(format!("{}-formatted", self.key));
            self.folded(s, text, S16)
                .children(self.note.map(|note| note_bar(&s.palette, note)))
        } else {
            source(self)
        };
        col()
            .key(self.key.as_str())
            .label(format!("File, {}", self.about))
            .w_full()
            .min_w(0.)
            .gap(S6)
            .child(caption(
                "File",
                &self.about,
                Some(self.actions(s)),
                &s.palette,
            ))
            .child(content)
    }

    fn actions(&self, s: &InWindow) -> El {
        let window = s.id();
        let copy_text = self.file.text.to_owned();
        row()
            .center_y()
            .gap(S8)
            .children(self.file.is_markdown().then(|| {
                let on_source = self.on_source();
                let (pressed, moved) = (self.part.to_vec(), self.part.to_vec());
                kit::choice(
                    s,
                    format!("{}-face", self.key),
                    "File",
                    &[kit::Choice::text("Formatted"), kit::Choice::text("Source")],
                    usize::from(on_source),
                    move |s, picked, _| {
                        change(s, window, &pressed, |face| face.source = Some(picked == 1));
                    },
                )
                // While the choice has the keyboard, ← and → switch it. The
                // dialog would go to the call before or after with them.
                .on_key(move |s: &mut App, event: &KeyEvent, tx: &mut Tx| {
                    if event.mods != Mods::default() || !matches!(event.key, Key::Left | Key::Right)
                    {
                        return false;
                    }
                    if !tx.key_repeat() {
                        change(s, window, &moved, |face| face.source = Some(!on_source));
                    }
                    true
                })
            }))
            .child(icon_button(
                format!("{}-copy", self.key),
                &icons::COPY,
                "Copy",
                s.windows.get(window).gate.looks_only(),
                &s.palette,
                move |s, tx| copy(s, copy_text.clone(), tx),
            ))
    }

    /// The card of `content`, which shows the lines of [`Self::preview`].
    fn folded(&self, s: &InWindow, content: El, side: f32) -> El {
        self.expander(
            s,
            card(&s.palette, 8.).child(col().w_full().min_w(0.).px(side).py(S10).child(content)),
        )
    }

    fn expander(&self, s: &InWindow, content: El) -> El {
        let window = s.id();
        let p = &s.palette;
        let (_, hidden) = self.preview();
        content.children((hidden > 0).then(|| {
            let part = self.part.to_vec();
            let unit = if hidden == 1 { "line" } else { "lines" };
            expand_bar(
                p,
                format!("{hidden} more {unit}"),
                format!("{}-all", self.key),
                move |s, _| {
                    Face::expand(s, window, &part);
                },
            )
        }))
    }
}
