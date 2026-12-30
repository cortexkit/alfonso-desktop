//! File heads and rows share a single reader action and keyboard group.

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
};

use alfonso_core::{
    panes::{
        call_dialog::Tab,
        call_view::file_open::{GrepLines, LocalFiles},
        details_dialog::shown_source::ShownSource,
        document::line_anchor::Anchor,
    },
    wire::{quick_chat::listed_computer, transcript::Part},
};
use rune::{Cursor, El, Key, KeyEvent, Mods, Tracked, Tx, row, text};
use serde_json::Value;

use super::{Opened, files::project_folder};
use crate::{
    dialog::Dialog,
    icons,
    palette::Palette,
    panes::document,
    state::{App, InWindow, WindowId},
    ui::{
        icon,
        scale::{FILE_OPEN_ICON, FILE_OPEN_LABEL, S2, S4, S6},
    },
};

type Anchors = Rc<[Option<Anchor>]>;
struct CursorAt {
    value: Cell<Option<(u64, usize)>>,
    changed: Tracked<()>,
}

impl Default for CursorAt {
    fn default() -> Self {
        Self {
            value: Cell::new(None),
            changed: Tracked::new(()),
        }
    }
}

impl CursorAt {
    fn get(&self) -> Option<(u64, usize)> {
        let _: &() = &self.changed;
        self.value.get()
    }

    fn set(&self, value: Option<(u64, usize)>) {
        if self.value.get() != value {
            self.value.set(value);
            Tracked::touch(&self.changed);
        }
    }
}

/// A row above a file card can add its own line or note to that card's head.
#[derive(Clone, Copy)]
pub(in crate::dialog::call) struct RowHead<'a> {
    pub line: Option<u64>,
    pub about: Option<&'a str>,
}

#[derive(Default)]
pub(super) struct State {
    cursor: Rc<CursorAt>,
    hover: Rc<CursorAt>,
    press: Cell<Option<(u64, Option<usize>)>>,
    groups: RefCell<BTreeMap<String, (u64, Anchors)>>,
}

impl State {
    pub(super) fn clear(&self) {
        self.cursor.set(None);
        self.press.set(None);
        self.groups.borrow_mut().clear();
    }
}

pub(in crate::dialog) fn wants_computer(s: &App) -> bool {
    if s.data.project_computers.this_computer().is_some() {
        return false;
    }
    s.windows.ids().into_iter().any(|id| {
        if s.windows.get(id).gate.looks_only() {
            return false;
        }
        let Some(Dialog::Call(opened)) = &*s.windows.get(id).dialog else {
            return false;
        };
        if opened.tab.is_some_and(|tab| tab != Tab::View) || opened.read_notice(s).is_some() {
            return false;
        }
        let Part::Tool { call_key, tool, .. } = opened.view_part(s) else {
            return false;
        };
        if !matches!(
            alfonso_core::tool_label::view_key(tool),
            "aft_search"
                | "grep"
                | "read"
                | "aft_outline"
                | "aft_zoom"
                | "edit"
                | "patch"
                | "apply_patch"
                | "write"
                | "glob"
        ) {
            return false;
        }
        let Some((chat, call)) = opened.chat.as_ref().zip(call_key.as_deref()) else {
            return false;
        };
        let display = &opened.reads.display;
        display
            .kept_detail(chat, call)
            .and_then(|detail| detail.get("root_computer"))
            .or_else(|| {
                display
                    .record(chat, call)?
                    .record
                    .as_ref()?
                    .get("root_computer")
            })
            .and_then(Value::as_str)
            .is_some_and(|machine| !machine.is_empty() && !s.data.quick_sessions.is_here(machine))
    })
}

pub(super) struct Scope<'a> {
    opened: &'a Opened,
    local: LocalFiles<'a>,
    tool: &'a str,
    written: bool,
}

impl<'a> Scope<'a> {
    pub(super) fn new(s: &'a App, opened: &'a Opened) -> Option<Self> {
        let Part::Tool { call_key, tool, .. } = opened.view_part(s) else {
            return None;
        };
        let (detail, publication) = opened.chat.as_ref().zip(call_key.as_deref()).map_or(
            (&Value::Null, None),
            |(chat, call)| {
                let display = &opened.reads.display;
                (
                    display.kept_detail(chat, call).unwrap_or(&Value::Null),
                    display.record(chat, call),
                )
            },
        );
        let record = publication
            .and_then(|record| record.record.as_ref())
            .unwrap_or(&Value::Null);
        let completion = publication
            .and_then(|record| record.completion.as_ref())
            .unwrap_or(&Value::Null);
        let tool = alfonso_core::tool_label::view_key(tool);
        if tool == "read"
            && (detail.get("isRevision").and_then(Value::as_bool) == Some(true)
                || [completion, record].iter().any(|publication| {
                    publication
                        .get("revision")
                        .is_some_and(|revision| !revision.is_null())
                })
                || [completion, record].iter().any(|publication| {
                    matches!(
                        publication.get("readKind").and_then(Value::as_str),
                        Some("github_issue" | "github_pull_request" | "folder")
                    )
                }))
        {
            return None;
        }
        let here = s.data.project_computers.this_computer().or_else(|| {
            let machine = detail
                .get("root_computer")
                .or_else(|| record.get("root_computer"))?
                .as_str()?;
            s.data.quick_sessions.is_here(machine).then_some(machine)
        });
        let agent = opened
            .agent
            .as_deref()
            .or(opened.worker_agent())
            .or_else(|| {
                opened
                    .chat
                    .as_ref()
                    .and_then(|chat| s.data.chat_agent(chat))
            });
        let chat = opened.chat.as_ref();
        let owner = opened
            .quick()
            .map(|quick| quick.computer())
            .or_else(|| chat.and_then(listed_computer));
        let legacy_here = if let Some(owner) = owner {
            here == Some(owner) || s.data.quick_sessions.is_here(owner)
        } else {
            chat.is_some()
                && agent.is_some_and(|agent| {
                    s.data
                        .place_of(agent)
                        .is_some_and(|place| !place.stale && place.status == "held_here")
                        && matches!(s.data.shown_source(agent), ShownSource::Local)
                })
                && s.data.words_elsewhere(&opened.origin()).is_none()
        };
        let root = project_folder(s, opened, agent).and_then(|folder| folder.to_str());
        let local = LocalFiles::from_call(detail, record, here, legacy_here, root)?;
        let outcome = completion
            .get("outcome")
            .or_else(|| record.get("outcome"))
            .and_then(Value::as_str);
        Some(Self {
            opened,
            local,
            tool,
            written: tool == "write" && outcome == Some("success"),
        })
    }

    pub(super) fn active(s: &'a App, window: WindowId) -> Option<Self> {
        let Some(Dialog::Call(opened)) = &*s.windows.get(window).dialog else {
            return None;
        };
        Self::new(s, opened)
    }

    pub(super) fn symbols_only(&self) -> bool {
        self.tool == "aft_outline"
    }

    pub(super) fn single_path(&self) -> Option<&str> {
        self.local.single_path()
    }

    pub(super) fn zoom_symbols(&self) -> bool {
        self.tool == "aft_zoom"
    }

    pub(super) fn reading(&self) -> bool {
        self.tool == "read"
    }

    pub(super) fn whole_matches(&self, path: &str) -> Option<GrepLines> {
        // Ranked search displays snippets, not necessarily even a line of code.
        (self.tool == "grep").then(|| self.local.grep_lines(path))
    }

    pub(super) fn written_path(&self) -> Option<&str> {
        self.written.then(|| self.single_path()).flatten()
    }

    pub(super) fn path(&self, raw: &str) -> Option<String> {
        if self.local.deleted(raw) {
            return None;
        }
        self.local.resolve(raw)?.into_os_string().into_string().ok()
    }

    pub(super) fn group<'b>(
        &self,
        s: &InWindow,
        key: &str,
        raw: &str,
        lines: impl Iterator<Item = (Option<u64>, Option<&'b str>)> + Clone,
    ) -> Option<Group> {
        let path = self.path(raw)?;
        let mut hash = DefaultHasher::new();
        key.hash(&mut hash);
        path.hash(&mut hash);
        for line in lines.clone() {
            line.hash(&mut hash);
        }
        let id = hash.finish();
        let mut groups = self.opened.file_open.groups.borrow_mut();
        let lines = if let Some((_, anchors)) = groups.get(key).filter(|(kept, _)| *kept == id) {
            anchors.clone()
        } else {
            let lines: Anchors = lines
                .map(|(line, text)| {
                    let line = u32::try_from(line?).ok().filter(|n| *n != 0)?;
                    Some(Anchor {
                        line,
                        text: text.map(str::to_owned),
                    })
                })
                .collect();
            groups.insert(key.to_owned(), (id, lines.clone()));
            lines
        };
        Some(Group {
            raw: raw.into(),
            path,
            name: alfonso_core::paths::name(raw).into(),
            key: key.into(),
            id,
            window: s.id(),
            call: self.opened.call.clone(),
            cursor: self.opened.file_open.cursor.clone(),
            hover: self.opened.file_open.hover.clone(),
            lines,
            virtual_lines: false,
            head_at: None,
        })
    }
}

#[derive(Clone)]
pub(super) struct Group {
    raw: String,
    path: String,
    name: String,
    key: String,
    id: u64,
    window: WindowId,
    call: alfonso_core::panes::call_dialog::CallRef,
    cursor: Rc<CursorAt>,
    hover: Rc<CursorAt>,
    lines: Anchors,
    virtual_lines: bool,
    head_at: Option<Anchor>,
}

impl Group {
    pub(super) fn head_at(mut self, line: Option<u64>) -> Self {
        self.head_at = line
            .and_then(|line| u32::try_from(line).ok())
            .filter(|line| *line > 0)
            .map(|line| {
                self.lines
                    .iter()
                    .flatten()
                    .find(|anchor| anchor.line == line)
                    .cloned()
                    .unwrap_or(Anchor { line, text: None })
            });
        self
    }

    pub(super) fn virtual_lines(mut self, is_virtual: bool) -> Self {
        self.virtual_lines = is_virtual;
        self
    }

    pub(super) fn version(&self) -> (u64, Option<usize>) {
        (self.id, self.selected())
    }

    fn selected(&self) -> Option<usize> {
        self.cursor
            .get()
            .filter(|(id, _)| *id == self.id)
            .map(|(_, row)| row)
    }

    fn first(&self) -> Option<usize> {
        self.lines.iter().position(Option::is_some)
    }

    fn anchor(&self, index: Option<usize>) -> Option<&Anchor> {
        index.and_then(|index| self.lines.get(index)?.as_ref())
    }

    fn label(&self, index: Option<usize>) -> String {
        match self
            .anchor(index)
            .or(self.head_at.as_ref())
            .or_else(|| self.anchor(self.first()))
        {
            Some(anchor) => format!("Open {} at line {}", self.name, anchor.line),
            None => format!("Open {}", self.name),
        }
    }

    fn row_key(&self, index: usize) -> String {
        format!("{}-line-{index}", self.key)
    }

    pub(super) fn button(&self, p: &Palette) -> El {
        // The entire head is the button and the one Tab stop; the small
        // outlined face tells a pointer user what a press there does.
        row()
            .center_y()
            .gap(S4)
            .px(S6)
            .py(S2)
            .radius(S6)
            .border(1., p.rule)
            .border_layout()
            .fill(p.sheet)
            .a11y_hidden()
            .child(icon(&icons::EXTERNAL_LINK, FILE_OPEN_ICON, p.ink_3))
            .child(
                text("Open")
                    .font(FILE_OPEN_LABEL)
                    .color(p.ink)
                    .selectable(true)
                    .nowrap(),
            )
    }

    pub(super) fn head(&self, head: El, p: &Palette) -> El {
        let keys = self.clone();
        let focus = self.clone();
        self.control(head.key(format!("{}-open", self.key)), None, p)
            .focusable(true)
            .keyboard_focus_only()
            .label(self.label(self.selected()))
            .on_key(move |s: &mut App, ev: &KeyEvent, tx: &mut Tx| keys.key(s, ev, tx))
            .on_focus_change(move |_: &mut App, on, _| {
                if !on && focus.selected().is_some() {
                    focus.cursor.set(None);
                }
            })
    }

    pub(super) fn line(&self, line: El, index: usize, p: &Palette) -> El {
        let key = self.row_key(index);
        let line = line.key(key.clone());
        if self.anchor(Some(index)).is_none() {
            return line;
        }
        let row_id = Some((self.id, index));
        let selected = self.selected() == Some(index);
        let line = if selected || self.hover.get() == row_id {
            // The arrow covers the right end without shortening the code or
            // adding space to this line. Its fill masks any code beneath it.
            line.fill(p.sheet_3).child(
                row()
                    .absolute(0., 0.)
                    .w_full()
                    .h_full()
                    .justify_end()
                    .a11y_hidden()
                    .child(
                        row()
                            .key(format!("{key}-arrow"))
                            .h_full()
                            .center_y()
                            .px(S6)
                            .fill(p.sheet_3)
                            .child(icon(&icons::EXTERNAL_LINK, FILE_OPEN_ICON, p.ink_3)),
                    ),
            )
        } else {
            line
        };
        let hover = self.hover.clone();
        let line = line.on_hover_change(move |_: &mut App, over, _| {
            if over {
                hover.set(row_id);
            } else if hover.get() == row_id {
                hover.set(None);
            }
        });
        self.control(
            line.label(self.label(Some(index)))
                .focusable(false)
                .tab_index(-1),
            Some(index),
            p,
        )
    }

    fn control(&self, control: El, index: Option<usize>, p: &Palette) -> El {
        let press = self.clone();
        let started = self.clone();
        control
            .role("button")
            .cursor(Cursor::Pointer)
            .hover(p.sheet_3)
            .on_pressing_change(move |s: &mut App, down, _| {
                if down && let Some(opened) = started.active(s) {
                    opened.file_open.press.set(Some((started.id, index)));
                }
            })
            .on_press(move |s: &mut App, tx: &mut Tx| press.open(s, index, tx))
    }

    fn active<'a>(&self, s: &'a App) -> Option<&'a Opened> {
        let Some(Dialog::Call(opened)) = &*s.windows.get(self.window).dialog else {
            return None;
        };
        (opened.call == self.call && opened.tab.is_none_or(|tab| tab == Tab::View))
            .then_some(opened.as_ref())
    }

    fn open(&self, s: &mut App, index: Option<usize>, tx: &mut Tx) {
        if s.live.is_some() && s.windows.get(self.window).gate.looks_only() {
            return;
        }
        let Some(opened) = self.active(s) else { return };
        if opened.read_notice(s).is_some() {
            return;
        }
        let pointer = tx.press_point().is_some();
        if pointer
            && (opened.file_open.press.take() != Some((self.id, index))
                || index.is_some()
                    && tx
                        .text_selection()
                        .is_some_and(|selection| !selection.text().is_empty()))
        {
            return;
        }
        let Some(path) = Scope::new(s, opened).and_then(|scope| scope.path(&self.raw)) else {
            return;
        };
        if path != self.path {
            return;
        }
        let index = index.or_else(|| (!pointer).then(|| self.selected()).flatten());
        let anchor = self
            .anchor(index)
            .or(self.head_at.as_ref())
            .or_else(|| self.anchor(self.first()));
        document::open_call_file(s, path, anchor.cloned(), tx);
    }

    fn key(&self, s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if ev.mods != Mods::default() || !tx.key_on_focused() {
            return false;
        }
        let at = self.selected().or_else(|| self.first());
        match ev.key {
            Key::Enter => {
                if !tx.key_repeat() {
                    self.open(s, self.selected(), tx);
                }
            }
            Key::Down | Key::Up => {
                let next = at.and_then(|at| {
                    if ev.key == Key::Down {
                        (at + 1..self.lines.len()).find(|&at| self.lines[at].is_some())
                    } else {
                        (0..at).rev().find(|&at| self.lines[at].is_some())
                    }
                });
                if let Some(next) = next.or(at) {
                    self.cursor.set(Some((self.id, next)));
                    let row = self.row_key(next);
                    if self.virtual_lines {
                        tx.scroll_into_view(format!("{}-lines/{row}", self.key));
                    } else {
                        tx.scroll_into_view(row);
                    }
                }
            }
            _ => return false,
        }
        true
    }
}
