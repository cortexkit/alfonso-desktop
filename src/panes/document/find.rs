//! The reader's field, marks and scroll requests. Search never reads a file or saves state.

use std::{cell::Cell, ops::Range, rc::Rc};

use alfonso_core::panes::document::{self, find as rules};
use rune::{El, Key, KeyEvent, LiveRegion, TextEdit, TextHighlight, Tx, row};
use rune_kit::{
    TextInput,
    markdown::{Case, Highlight, Rendered},
};

use super::{Body, Opened, active, active_mut};
use crate::state::{InWindow, Which};
use crate::ui::scale::S2;
use crate::{
    dialog::{SURFACE, frame_text, head_icon_button},
    icons,
    shown::Shown,
    state::App,
    ui::{MARKDOWN_DIALECT, REGULAR},
};

pub(super) const MARKDOWN_SCROLL: &str = "reader-markdown";
pub(super) const LINK_BLOCK: &str = "document-linked-block";
const LINK_MARK: &str = "document-linked-lines";
const FIELD: &str = "document-find-field";
// Three 28-point header buttons, with a gap before each one.
pub(super) const BUTTON_WIDTH: f32 = 3. * (28. + 2.);

#[derive(Default)]
pub(super) struct Find {
    edit: TextEdit,
    query: String,
    matches: rules::Matches,
    markdown: Vec<Vec<Range<usize>>>,
    source: Rc<[rules::SourceMatch]>,
    replaces_title: Cell<bool>,
}

pub(super) struct LinkedLines {
    pub(super) block_start: usize,
    pub(super) marks: Vec<Range<usize>>,
}

impl LinkedLines {
    pub(super) fn new(
        source: &str,
        first: u32,
        last: Option<u32>,
        cache: &mut Option<Rendered>,
    ) -> Option<Self> {
        #[cfg(all(test, tests_in = "document", not(debug_assertions)))]
        super::markdown_link_tests::timing::checkpoint(
            super::markdown_link_tests::timing::Stage::Parsing,
        );
        let target = document::markdown_line::target(source, first, last)?;
        let markdown = document::markdown_line::formatted_source(source);
        let rendered = cache.get_or_insert_with(|| Rendered::new_with(&markdown, MARKDOWN_DIALECT));
        let visible = rendered
            .texts()
            .enumerate()
            .flat_map(|(block, text)| rendered.source_ranges(&markdown, block, 0..text.len()));
        let link = Self {
            block_start: target.block_start,
            marks: target.marks(source, visible)?,
        };
        #[cfg(all(test, tests_in = "document", not(debug_assertions)))]
        super::markdown_link_tests::timing::checkpoint(
            super::markdown_link_tests::timing::Stage::Parsed,
        );
        Some(link)
    }
}

impl Opened {
    pub(super) fn sample_find(&mut self, query: &str, current: usize) {
        *self.find = Some(Find {
            edit: TextEdit::new(query),
            ..Find::default()
        });
        self.refresh_find();
        let find = self
            .find
            .as_mut()
            .expect("the sample document is searchable");
        find.edit.focused = true;
        for _ in 0..current {
            find.matches.step(rules::Step::Next);
        }
    }

    pub(super) fn searchable(&self) -> bool {
        let body = match self.body {
            Body::Markdown(_) => rules::Body::Markdown,
            Body::Source { .. } => rules::Body::Source,
            _ => rules::Body::Other,
        };
        body.searchable(
            !self.source_face && self.page_source().is_some(),
            self.compare_from.is_some(),
        )
    }

    pub(crate) fn find_hints(&self, focused: bool) -> rules::Hints {
        if !self.searchable() {
            rules::Hints::Unavailable
        } else if self.find.is_some() && focused {
            rules::Hints::Field
        } else {
            rules::Hints::Reader
        }
    }

    pub(crate) fn field_focused(&self) -> bool {
        self.find.as_ref().is_some_and(|find| find.edit.focused)
    }

    pub(super) fn refresh_find(&mut self) {
        if !self.searchable() {
            if self.find.is_some() {
                *self.find = None;
            }
            return;
        }
        if self.find.is_none() {
            return;
        }
        let Some(find) = self.find.as_mut() else {
            return;
        };
        find.query = find.edit.text.to_owned();
        match &self.body {
            Body::Markdown(source) => {
                let markdown = document::markdown_line::formatted_source(source);
                let rendered = self
                    .rendered
                    .get_or_insert_with(|| Rendered::new_with(&markdown, MARKDOWN_DIALECT));
                find.markdown = rendered.find(&markdown, &find.query, Case::Insensitive);
                find.matches
                    .replace(find.markdown.iter().map(|ranges| ranges[0].start));
                find.source = Rc::default();
            }
            Body::Source { text, .. } => {
                find.source = rules::source_matches(text, &find.query).into();
                find.matches
                    .replace(find.source.iter().map(|hit| hit.offset));
                find.markdown.clear();
            }
            _ => unreachable!("the reader checked whether the body is searchable"),
        }
    }

    pub(super) fn reveal_find(&self, tx: &mut Tx) {
        let Some(find) = self.find.as_ref() else {
            if matches!(self.body, Body::Markdown(_)) && self.markdown_link().is_some() {
                tx.scroll_key_to(LINK_BLOCK, 0.);
            }
            return;
        };
        let Some(at) = find.matches.current() else {
            return;
        };
        let mark = mark_key(at);
        if let Some(hit) = find.source.get(at) {
            let Body::Source { rows, .. } = &self.body else {
                return;
            };
            let block = rows.row_of(hit.line, hit.bytes.start);
            // A row/mark path tells Rune to mount the virtual block first, then reveal
            // the mark itself (which may sit on a wrapped line inside the block).
            tx.scroll_into_view_in(
                source_scroll(self.serial),
                format!("source-block-{block}/{mark}"),
            );
        } else {
            tx.scroll_into_view_in(MARKDOWN_SCROLL, mark);
        }
    }

    pub(super) fn markdown_link(&self) -> Option<&LinkedLines> {
        self.markdown.as_ref()?.link.as_ref()
    }

    pub(super) fn markdown_marks(
        &self,
    ) -> impl Iterator<Item = (Vec<Range<usize>>, Highlight)> + '_ {
        let linked = self.markdown_link().filter(|link| !link.marks.is_empty());
        self.find
            .as_ref()
            .into_iter()
            .flat_map(Find::markdown_marks)
            .chain(
                linked
                    .into_iter()
                    .map(|link| (link.marks.clone(), Highlight::current().key(LINK_MARK))),
            )
    }
}

pub(super) fn source_scroll(serial: u64) -> String {
    format!("document-source-{serial}")
}

fn mark_key(at: usize) -> String {
    format!("document-find-match-{at}")
}

impl Find {
    pub(super) fn markdown_marks(
        &self,
    ) -> impl Iterator<Item = (Vec<Range<usize>>, Highlight)> + '_ {
        self.matches.marked().map(|at| {
            let mark = if self.matches.current() == Some(at) {
                Highlight::current()
            } else {
                Highlight::new()
            };
            (self.markdown[at].clone(), mark.key(mark_key(at)))
        })
    }

    pub(super) fn source_marks(&self) -> SourceMarks {
        SourceMarks {
            hits: self.source.clone(),
            marked: self.matches.marked(),
            current: self.matches.current(),
        }
    }

    pub(super) fn source_version(&self) -> (&str, Option<usize>) {
        (&self.query, self.matches.current())
    }
}

#[derive(Default)]
pub(super) struct SourceMarks {
    hits: Rc<[rules::SourceMatch]>,
    marked: Range<usize>,
    current: Option<usize>,
}

impl SourceMarks {
    /// The marks in `part` of `line`, counted from where that part starts.
    /// A mark over the end of one part goes on in the next, and is known by
    /// its key in the first.
    pub(super) fn within<'a>(
        &'a self,
        s: &'a App,
        line: usize,
        part: Range<usize>,
    ) -> impl Iterator<Item = TextHighlight> + 'a {
        let hits = &self.hits[self.marked.clone()];
        let start = hits.partition_point(|hit| (hit.line, hit.bytes.end) <= (line, part.start));
        let end = part.end;
        hits[start..]
            .iter()
            .take_while(move |hit| hit.line == line && hit.bytes.start < end)
            .enumerate()
            .map(move |(i, hit)| {
                let at = self.marked.start + start + i;
                let p = &s.palette;
                let from = hit.bytes.start.max(part.start) - part.start;
                let bytes = from..hit.bytes.end.min(part.end) - part.start;
                let mark = if self.current == Some(at) {
                    TextHighlight::new(bytes, p.found_current).ring(p.ink, 1.)
                } else {
                    TextHighlight::new(bytes, p.found_text)
                };
                if hit.bytes.start < part.start {
                    mark
                } else {
                    mark.key(mark_key(at))
                }
            })
    }
}

pub(super) fn command(s: &App, ev: &KeyEvent, tx: &Tx) -> Option<rules::Command> {
    let mods = ev.mods;
    // Rune sets `cmd` for the platform's primary shortcut key and keeps the
    // underlying Ctrl/Logo bits too.
    if mods.alt
        || if cfg!(target_os = "macos") {
            mods.ctrl
        } else {
            mods.logo
        }
    {
        return None;
    }
    let primary = mods.cmd || (!cfg!(target_os = "macos") && mods.ctrl);
    let key = match &ev.key {
        Key::Command(c) => rules::Key::Letter(*c),
        Key::Text(letter) if primary && letter.len() == 1 => {
            rules::Key::Letter(letter.as_bytes()[0] as char)
        }
        Key::Enter => rules::Key::Return,
        Key::Escape => rules::Key::Escape,
        _ => return None,
    };
    let view = active(s, tx.window_key())?;
    rules::key(
        key,
        primary,
        mods.shift,
        view.find_hints(has_focus(tx)),
        view.find.is_some(),
    )
}

pub(super) fn has_focus(tx: &Tx) -> bool {
    tx.focus_within(FIELD)
}

/// The Open in menu needs a visible anchor when its button gives way to find.
pub(super) fn replacing_field(view: &Opened) -> Option<&'static str> {
    view.find
        .as_ref()
        .is_some_and(|find| find.replaces_title.get())
        .then_some(FIELD)
}

fn view_mut(s: &mut App, which: impl Which) -> Option<&mut Opened> {
    // The search has its own tracked cell. A keystroke must not invalidate
    // panes that read which dialog is open.
    active_mut(Shown::quiet(&mut s.windows.get_mut(which).dialog))
}

pub(super) fn act(s: &mut App, command: rules::Command, tx: &mut Tx) {
    match command {
        rules::Command::Open => {
            if active(s, tx.window_key()).is_some_and(|view| view.find.is_none())
                && let Some(view) = view_mut(s, tx.window_key())
            {
                if let Some(link) = view.markdown.as_mut().and_then(|face| face.link.as_mut()) {
                    link.marks.clear();
                }
                *view.find = Some(Find::default());
                view.refresh_find();
            } else if let Some(view) = active(s, tx.window_key())
                && let Some(find) = view.find.as_ref()
                && !find.query.is_empty()
                && let Some(view) = view_mut(s, tx.window_key())
                && let Some(find) = view.find.as_mut()
            {
                find.edit.set_selection(0, find.query.len());
            }
            crate::ui::focus(tx, FIELD);
        }
        rules::Command::Step(step) => {
            if !active(s, tx.window_key()).is_some_and(|view| {
                view.find
                    .as_ref()
                    .is_some_and(|find| find.matches.current().is_some())
            }) {
                return;
            }
            let view = view_mut(s, tx.window_key()).expect("a reader held the matches");
            view.find
                .as_mut()
                .expect("the find bar was open")
                .matches
                .step(step);
            view.reveal_find(tx);
        }
        rules::Command::Close => {
            if active(s, tx.window_key()).is_some_and(|view| view.find.is_some())
                && let Some(view) = view_mut(s, tx.window_key())
            {
                *view.find = None;
                crate::ui::focus(tx, SURFACE);
            }
        }
    }
}

fn edited(s: &mut App, tx: &mut Tx) {
    if active(s, tx.window_key())
        .and_then(|view| view.find.as_ref())
        .is_some_and(|find| find.edit.text != find.query)
        && let Some(view) = view_mut(s, tx.window_key())
    {
        view.refresh_find();
        view.reveal_find(tx);
    }
}

pub(super) fn bar(s: &InWindow, view: &Opened, replacing: bool) -> Option<El> {
    let window = s.id();
    let find = view.find.as_ref().filter(|_| view.searchable())?;
    if find.replaces_title.get() != replacing {
        find.replaces_title.set(replacing);
    }
    let count = find.matches.count_words(find.query.is_empty());
    let status = frame_text(
        count.as_deref().unwrap_or_default(),
        11.,
        14.,
        REGULAR,
        s.palette.ink_3,
    )
    .key("document-find-count")
    .nowrap()
    .role("status")
    .label(count.unwrap_or_default())
    .live_region(LiveRegion::Polite);
    let field = TextInput::new(&find.edit)
        .width(Some(300.))
        .leading_icon(&icons::SEARCH)
        .leading_icon_size(14.)
        .label(rules::FIELD_LABEL)
        .trailing(status)
        .on_edit(move |s: &mut App| {
            s.editor_or_spare(|s| {
                let find = view_mut(s, window)?.find.as_mut()?;
                Some(&mut find.edit)
            })
        })
        .on_change(edited)
        .build(&s.kit)
        .key(FIELD)
        .min_w(if replacing {
            0.
        } else {
            rules::FIELD_MIN_WIDTH
        })
        .shrink();
    let field = if replacing {
        let open = s
            .windows
            .get(window)
            .menu
            .as_ref()
            .is_some_and(|menu| menu.anchored_to(FIELD));
        crate::menu::trigger(field.grow(1.), open)
    } else {
        field
    };
    let disabled = find.matches.current().is_none();
    let bar = row()
        .key("document-find")
        .min_w(if replacing {
            BUTTON_WIDTH
        } else {
            BUTTON_WIDTH + rules::FIELD_MIN_WIDTH
        })
        .shrink()
        .center_y()
        .gap(S2)
        .child(field)
        .child(head_icon_button(
            s,
            "document-find-previous",
            rules::PREVIOUS_LABEL,
            &icons::CHEVRON_UP,
            disabled,
            |s, tx| act(s, rules::Command::Step(rules::Step::Previous), tx),
        ))
        .child(head_icon_button(
            s,
            "document-find-next",
            rules::NEXT_LABEL,
            &icons::CHEVRON_DOWN,
            disabled,
            |s, tx| act(s, rules::Command::Step(rules::Step::Next), tx),
        ))
        .child(head_icon_button(
            s,
            "document-find-close",
            rules::CLOSE_LABEL,
            &icons::X,
            false,
            |s, tx| act(s, rules::Command::Close, tx),
        ));
    Some(if replacing { bar.grow(1.) } else { bar })
}
