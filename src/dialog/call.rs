//! The open call and its place in the transcript. A new tab doesn't start a
//! read; opening or stepping to a call gives the read driver a new target.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::time::Instant;

use alfonso_core::{
    history::Shown,
    panes::{
        call_dialog::{self as rules, CallId, Command, Position, Tab, page},
        call_view::{
            self, Body,
            page::{PagePart, PageParts},
        },
        shells,
    },
    wire::{
        context::CallMark,
        shells::Target,
        tool_display::{Call as Pinned, Slot, page_reads},
        transcript::{Key as ChatKey, LiveCall, Message, Part, Phase, Transcript},
    },
};
use rune::{Key, KeyEvent, Live, Mods, Tx};

use super::{Dialog, SURFACE};
use crate::chat::signs::picture;
use crate::state::Which;
use crate::{
    chat::{
        call_row,
        items::{Call as Row, Trailing},
        live,
        subject::Subject,
        tools,
    },
    source::call_dialog::{Pending, Reads},
    state::App,
};

mod draw;
pub(crate) mod files;
mod parts;
pub(crate) mod scenes;
#[cfg(all(test, tests_in = "call"))]
mod tests;
pub(super) mod view;
pub(super) use draw::draw;

/// What Magic Context did to a call, as its head says it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Mark {
    tokens: u64,
    stamped: bool,
    dropped: bool,
    /// The model was never sent this call; the head says so in place of a
    /// token count.
    not_sent: bool,
}

impl Mark {
    fn of(mark: Option<CallMark<'_>>) -> Self {
        mark.map_or_else(Self::default, |mark| Self {
            tokens: mark.tokens.map_or(0, |count| count.tokens),
            stamped: mark.stamp.is_some(),
            dropped: mark.dropped,
            not_sent: mark.not_sent,
        })
    }
}

/// What Magic Context did to the stored call `part` of message `message` in
/// chat `chat`, read the same way as the chat's row for the call reads it.
/// `None` while Magic Context's states for the chat are not known.
fn context_mark(s: &App, chat: &ChatKey, message: &str, part: &Part) -> Option<Mark> {
    let Part::Tool { part_key, .. } = part else {
        return None;
    };
    s.data
        .call_mark(chat, message, part_key.as_deref())
        .map(Mark::of)
}

#[derive(Clone)]
struct Heading {
    title: String,
    subtitle: String,
    icon: &'static rune::Icon,
    trailing: Option<Trailing>,
    /// The marks the head was given when the call opened. While Magic
    /// Context's states for the chat are known, the head reads them afresh
    /// instead ([`Opened::mark`]).
    mark: Mark,
    failed: bool,
}

impl From<&Row> for Heading {
    fn from(row: &Row) -> Self {
        Self {
            title: row.title.clone(),
            subtitle: row.subtitle.clone(),
            icon: picture(row.icon),
            trailing: row.trailing.clone(),
            mark: Mark {
                tokens: row.tokens.map_or(0, |count| count.tokens),
                stamped: row.stamped,
                dropped: row.dropped,
                not_sent: row.not_sent,
            },
            failed: row.failed,
        }
    }
}

impl Heading {
    fn of(part: &Part) -> Self {
        let Part::Tool {
            tool,
            input,
            arguments,
            ..
        } = part
        else {
            unreachable!("only a call can be opened")
        };
        let parsed;
        let input = match input {
            Some(input) => input.as_ref(),
            None => {
                parsed = arguments
                    .as_deref()
                    .and_then(|args| serde_json::from_str(args).ok())
                    .unwrap_or_default();
                &parsed
            }
        };
        // Made from the call alone, this head doesn't know whose chat the
        // call is in, so an ask reads as one to the person. A call opened
        // from its row takes the row's own head instead (`From<&Row>`).
        let head = tools::row(tool, input, &tools::AskTo::Person);
        Self {
            title: head.title,
            subtitle: head.subtitle,
            icon: picture(head.icon),
            trailing: head.trailing,
            mark: Mark::default(),
            failed: false,
        }
    }

    /// The head of the stored call `part` of message `message` in chat
    /// `chat`, as the call's own row in that chat heads it: its tool's words,
    /// how it ended when it failed or had no answer, and what Magic Context
    /// did to it. Stepping to a call and opening one again through history
    /// both head it so, as opening it from its row does.
    fn stored(s: &App, chat: &ChatKey, message: &str, part: &Part) -> Self {
        let mut heading = Self::of(part);
        heading.failed = live::stored_failed(part);
        if let Part::Tool { unanswered, .. } = part
            && let Some(note) = live::ended_note(unanswered.as_deref(), heading.failed)
        {
            heading.trailing = Some(note);
        }
        heading.mark = context_mark(s, chat, message, part).unwrap_or_default();
        heading
    }
}

pub struct Opened {
    pub(crate) chat: Option<ChatKey>,
    pub(crate) id: CallId,
    pub(crate) reads: Reads,
    pub(crate) pending_step: Option<Step>,
    pub(crate) ahead: Vec<(CallId, Option<Reads>)>,
    pub(crate) visit: Option<crate::source::call_dialog::Visit>,
    pub(super) return_focus: Option<String>,
    pub(crate) part: Part,
    heading: Heading,
    files: files::Files,
    author: String,
    pub(crate) agent: Option<String>,
    /// The chat the call was opened in, as the window shows it: an
    /// Alfonso's own, or the transcript of a run, a chart step or a delegated
    /// worker. A worker's reader is covered once its call opens, so this also
    /// keeps which Alfonso the worker belongs to. While the call is open, its
    /// chat counts as shown under this subject, so the chat goes on being
    /// read even where no pane shows it ([`App::shown_chats`]).
    pub(crate) subject: Option<Subject>,
    /// Set while a call opened from the Shells pane is not yet found in its
    /// chat ([`open_shell`]).
    pub(crate) by_call_key: Option<ByCallKey>,
    live_id: Option<String>,
    tab: Option<Tab>,
    all_input: bool,
    all_output: bool,
    all_description: bool,
    description_height: Option<f32>,
    all_file: bool,
    expanded: BTreeSet<usize>,
    words_heights: BTreeMap<usize, f32>,
    syntax: view::SyntaxCache,
    provider_syntax: parts::diff::SyntaxCache,
    file_faces: BTreeMap<Vec<usize>, parts::file::Face>,
    /// The folds of a provider page's newer parts this window shows whole.
    /// Like the other folds they belong to the call this window shows, and
    /// are dropped when it steps to another.
    page_folds: BTreeSet<view::page::FoldAt>,
    /// The laid-out heights of those parts' folded words.
    page_heights: BTreeMap<view::page::FoldAt, f32>,
    page_syntax: view::page::SyntaxCache,
    /// The page blocks this window last drew, each numbered by its content.
    page_drawn: view::page::Drawn,
    /// The page control a pointer went down on, as it was drawn then.
    page_press: std::cell::Cell<Option<view::page::Held>>,
    view_scroll: Live<f32>,
    page_shell: RefCell<Option<Target>>,
    /// Some recorded scenes exercise the generic page parts with no link.
    scene_page: Option<page::Tree>,
    #[cfg(test)]
    test_page: Option<page::Tree>,
    scene_view: Option<call_view::View>,
    scene_width: Option<f32>,
    scene_step: Option<(usize, usize)>,
    /// What the head's title was last worked out from, while the call shown
    /// is a resumed web search ([`crate::source::call_dialog::search_titles`]).
    /// Only the poll reads it.
    pub(crate) titled: Option<crate::source::call_dialog::SearchStamp>,
}

pub(crate) struct Step {
    pub(crate) id: CallId,
    pub(crate) part: Part,
    heading: Heading,
    pub(crate) reads: Reads,
    pub(crate) refresh: bool,
}

impl Opened {
    /// None until the person picks a tab. The poll can rule out Raw and
    /// Tool without evaluating the page again just to decide what to watch.
    pub(crate) fn chosen_tab(&self) -> Option<Tab> {
        self.tab
    }

    pub(crate) fn holds_read_content(&self) -> bool {
        !matches!(self.part, Part::Unreadable)
    }

    pub(crate) fn forget_read_content(&mut self) {
        self.part = Part::Unreadable;
        self.reads = Reads::default();
        self.pending_step = None;
        self.ahead.clear();
        self.visit = None;
        self.heading.title.clear();
        self.heading.subtitle.clear();
        self.heading.trailing = None;
        self.heading.mark.tokens = 0;
        self.files.clear();
        self.scene_page = None;
        *self.page_shell.get_mut() = None;
        self.scene_view = None;
        self.file_faces.clear();
        self.page_folds.clear();
        self.page_heights.clear();
        self.page_syntax = view::page::SyntaxCache::default();
        self.page_drawn.clear();
        self.page_press.set(None);
        self.words_heights.clear();
        self.description_height = None;
    }

    pub(crate) fn restore_read_content(&mut self, part: &Part) {
        self.part = part.clone();
        self.heading = Heading::of(part);
    }

    /// The title the head shows when the call's View has no head of its
    /// own.
    pub(crate) fn heading_title(&self) -> &str {
        &self.heading.title
    }

    /// Heads a resumed web search with the query its stored record names,
    /// or with "Web search" while none does. Its icon and the rest stay.
    pub(crate) fn set_heading_title(&mut self, title: String) {
        self.heading.title = title;
    }

    fn read_notice(&self, s: &App) -> Option<&'static str> {
        use alfonso_core::wire::transcript::NotReadable;
        if self
            .chat
            .as_ref()
            .is_some_and(|key| s.data.chat_refused(key))
        {
            Some(NotReadable::WORDS)
        } else if self.by_call_key.as_ref().is_some_and(|by| by.gone) {
            Some(shells::CALL_GONE)
        } else if matches!(self.part(s), Part::Unreadable) {
            Some("Reading the chat…")
        } else {
            None
        }
    }

    fn new(chat: Option<ChatKey>, id: CallId, part: Part, heading: Heading) -> Self {
        Self {
            chat,
            id,
            reads: Reads::default(),
            pending_step: None,
            ahead: Vec::new(),
            visit: None,
            return_focus: None,
            part,
            heading,
            files: files::Files::new(),
            author: String::new(),
            agent: None,
            subject: None,
            by_call_key: None,
            live_id: None,
            tab: None,
            all_input: false,
            all_output: false,
            all_description: false,
            description_height: None,
            all_file: false,
            expanded: BTreeSet::new(),
            words_heights: BTreeMap::new(),
            syntax: view::SyntaxCache::default(),
            provider_syntax: parts::diff::SyntaxCache::default(),
            file_faces: BTreeMap::new(),
            page_folds: BTreeSet::new(),
            page_heights: BTreeMap::new(),
            page_syntax: view::page::SyntaxCache::default(),
            page_drawn: view::page::Drawn::default(),
            page_press: std::cell::Cell::new(None),
            view_scroll: Live::new(0.),
            page_shell: RefCell::default(),
            scene_page: None,
            #[cfg(test)]
            test_page: None,
            scene_view: None,
            scene_width: None,
            scene_step: None,
            titled: None,
        }
    }

    /// The Alfonso whose delegated worker made the call, when it is in a
    /// worker's transcript.
    pub(crate) fn worker_agent(&self) -> Option<&str> {
        match &self.subject {
            Some(Subject::Work { agent, .. }) => Some(agent),
            _ => None,
        }
    }

    /// The chat to count as shown while the call is open, under the subject
    /// it was opened in.
    pub(crate) fn shown_chat(&self) -> Option<(Subject, ChatKey)> {
        Some((self.subject.clone()?, self.chat.clone()?))
    }

    pub(super) fn reading(&self) -> Option<Shown> {
        Some(Shown::Call {
            chat: self.chat.clone()?,
            id: self.id.clone(),
        })
    }

    fn transcript<'a>(&self, s: &'a App) -> Option<&'a Transcript> {
        s.data.transcript(self.chat.as_ref()?)
    }

    pub(crate) fn stored<'a>(
        &self,
        transcript: &'a Transcript,
    ) -> Option<(
        CallId,
        &'a alfonso_core::wire::transcript::Message,
        &'a Part,
    )> {
        if let Some(by) = &self.by_call_key {
            let (message, index, part) = shells::find_call(&transcript.messages, &by.key)?;
            return Some((
                CallId {
                    message: message.message_id.clone(),
                    part: index,
                },
                message,
                part,
            ));
        }
        if let Some(live_id) = &self.live_id {
            // Opened from the stream: the row named the call by its id and
            // the name its reply streamed under, which Pi stores under
            // another id once the reply is saved.
            let key = match &self.part {
                Part::Tool { call_key, .. } => call_key.as_deref(),
                _ => None,
            };
            let reply = transcript.streamed_as(&self.id.message);
            let (message, index, part) = stored_call(transcript, reply, live_id, key)?;
            return Some((
                CallId {
                    message: message.message_id.clone(),
                    part: index,
                },
                message,
                part,
            ));
        }
        let (message, part) = self.id.find(&transcript.messages)?;
        Some((self.id.clone(), message, part))
    }

    fn part<'a>(&'a self, s: &'a App) -> &'a Part {
        if self.pending_step.is_some() {
            return &self.part;
        }
        self.transcript(s)
            .and_then(|t| self.stored(t))
            .map_or(&self.part, |(_, _, part)| part)
    }

    /// A shortened chat can omit both the pictures and earlier parts. Find
    /// the same call as `raw` rather than taking the old position in the reply.
    fn view_part<'a>(&'a self, s: &'a App) -> &'a Part {
        if let Some(exact) = self.reads.exact_message()
            && exact.message.message_id == self.message_id(s)
        {
            let part = if let Some(live_id) = &self.live_id {
                call_row::stored_part(&exact.message, live_id).map(|(_, part)| part)
            } else {
                self.id.in_whole(self.part(s), &exact.message)
            };
            if let Some(part) = part {
                return part;
            }
        }
        self.part(s)
    }

    /// The id of the message that stores the call, once the chat holds it:
    /// the id reads and links name. Until then, the id of the reply the
    /// call was opened from.
    fn message_id<'a>(&'a self, s: &'a App) -> &'a str {
        self.transcript(s)
            .and_then(|transcript| self.stored(transcript))
            .map_or(self.id.message.as_str(), |(_, message, _)| {
                message.message_id.as_str()
            })
    }

    fn position(&self, s: &App) -> Position {
        let position = self.transcript(s).and_then(|transcript| {
            if let Some(step) = &self.pending_step {
                return rules::position(&transcript.messages, &step.id);
            }
            let (id, _, _) = self.stored(transcript)?;
            rules::position(&transcript.messages, &id)
        });
        let (number, total) = self.scene_step.unwrap_or((1, 1));
        position.unwrap_or(Position {
            number,
            total,
            before: None,
            after: None,
        })
    }

    /// What Magic Context did to the call. It is read afresh on every draw
    /// while Magic Context's states for the chat are known, so a count, a
    /// stamp or a drop that arrives or changes after the call opened, or
    /// after a step, reaches the head. Until they are known, it is what the
    /// call was opened with.
    fn mark(&self, s: &App) -> Mark {
        self.chat
            .as_ref()
            .zip(self.transcript(s))
            .and_then(|(chat, transcript)| {
                let (_, message, part) = self.stored(transcript)?;
                context_mark(s, chat, &message.message_id, part)
            })
            .unwrap_or(self.heading.mark)
    }

    fn page(&self, s: &App) -> Option<(page::Tree, Vec<Slot>)> {
        if let Some(tree) = &self.scene_page {
            return Some((tree.clone(), Vec::new()));
        }
        page::evaluated_with_reads(
            &self.reads.display,
            self.chat.as_ref()?,
            &Pinned::of(self.part(s))?,
            self.reads.exact_message(),
            self.named_reads(s),
            now(s),
            &alfonso_core::analytics::spend::zone(),
        )
    }

    /// The stored message holding the call the View shows, with the named
    /// reads made for that very call and page: none while a step to
    /// another call is pending, or once the chat stores the call
    /// differently from what the reads were made for.
    fn named_reads<'a>(&'a self, s: &'a App) -> Option<(&'a Message, &'a page_reads::Opening)> {
        if self.pending_step.is_some() || self.reads.offline {
            return None;
        }
        let opening = self.reads.named.as_ref()?.opening();
        let chat = self.chat.as_ref()?;
        let (_, message, part) = self.stored(self.transcript(s)?)?;
        let identity = self.reads.display.page_read_identity(chat, message, part)?;
        (identity == *opening.identity()).then_some((message, opening))
    }

    /// Tells the poll whether the View now shows the provider page drawn
    /// with its named reads; only then does it send them. A page drawn
    /// for a scene or a test is never one.
    fn show_named_reads(&self, s: &App, page_shown: bool) {
        let Some(named) = &self.reads.named else {
            return;
        };
        let scripted = self.scene_page.is_some() || self.scene_view.is_some();
        #[cfg(test)]
        let scripted = scripted || self.test_page.is_some();
        let shown = page_shown && !scripted && self.named_reads(s).is_some();
        if named.show(shown) {
            s.wake_for_poll();
        }
    }

    /// Whether the reads that say if the call has a provider page, and what
    /// the page shows, are still due. A recorded chat starts no reads, so
    /// nothing is due in it.
    fn page_reading(&self, s: &App) -> bool {
        let (Some(chat), Some(call)) = (self.chat.as_ref(), Pinned::of(self.part(s))) else {
            return false;
        };
        !self.reads.offline && self.reads.page_due(chat, &call)
    }

    fn view(&self, s: &App) -> Body {
        self.view_with_raw(s, &self.raw(s))
    }

    /// The page lowered to the dialog's parts, when it holds a newer part:
    /// what its View draws, copies and says, and which pictures it reads.
    /// A fact that only repeats the dialog's own title is left out, and a
    /// picture shows only one this call returned.
    pub(super) fn lowered(&self, s: &App, tree: &page::Tree) -> Option<PageParts> {
        if !page::has_new_parts(tree) {
            return None;
        }
        let media = match self.view_part(s) {
            Part::Tool { media, .. } => media.as_slice(),
            _ => &[],
        };
        let shell = |output: page::ShellOutput<'_>| {
            self.page_output(s, output)
                .map(|shell| shell.text.to_owned())
        };
        call_view::page::project(
            tree,
            &call_view::page::Page {
                title: Some(self.heading.title.as_str()),
                media,
                shell: &shell,
            },
        )
        .ok()
    }

    /// The parts of the newer page block at `path` while this window's View
    /// shows it, for a control to check that what it acts on is still
    /// there.
    pub(super) fn shown_block(&self, s: &App, path: &[usize]) -> Option<Vec<PagePart>> {
        let view = self.view(s);
        if self.shown_tab(&view) != Tab::View {
            return None;
        }
        let Body::Page(tree, _) = view else {
            return None;
        };
        Some(self.lowered(s, &tree)?.block(path)?.to_vec())
    }

    fn view_with_raw(&self, s: &App, raw: &rules::Raw) -> Body {
        #[cfg(test)]
        if let Some(tree) = &self.test_page {
            return Body::Page(tree.clone(), Vec::new());
        }
        if let Some(view) = &self.scene_view {
            return Body::Built(view.clone());
        }
        let part = self.view_part(s);
        let held = self.chat.as_ref().zip(match part {
            Part::Tool { call_key, .. } => call_key.as_deref(),
            _ => None,
        });
        let display = &self.reads.display;
        let name_of = |id: &str| s.agent(id).map(|agent| agent.name.clone());
        call_view::choose_with_shell(
            &call_view::Call {
                part,
                author: Some(self.author.as_str()).filter(|name| !name.trim().is_empty()),
                raw,
                record: held.and_then(|(chat, call)| display.record(chat, call)),
                detail: held.and_then(|(chat, call)| display.kept_detail(chat, call)),
                now: now(s),
                zone: s.zone(),
                reading_whole: self.reads.reading_whole(),
                page_reading: self.page_reading(s),
                name_of: &name_of,
            },
            self.reads.shell_row(),
            || self.page(s),
        )
    }

    fn shown_tab(&self, view: &Body) -> Tab {
        self.tab
            .unwrap_or_else(|| rules::initial_tab(*view != Body::Nothing))
    }

    fn follows_output(&self) -> bool {
        self.reads
            .shell_row()
            .and_then(call_view::aft::ShellRow::held)
            .is_some_and(|shell| shell.row.running())
    }

    /// Only the page the window draws can request a shell, not a prefetched
    /// template or a page hidden by a built-in view. Each dialog follows one.
    fn show_page_shell(&self, s: &App, page: Option<&page::Tree>) {
        let target = page
            .filter(|_| !self.reads.offline)
            .and_then(|tree| page::ShellOutput::first(&tree.blocks))
            .and_then(|output| match output {
                page::ShellOutput::Task(task) => Some(Target::Task(task.into())),
                page::ShellOutput::Call => {
                    let Part::Tool { call_id, .. } = self.part(s) else {
                        return None;
                    };
                    Some(Target::Call {
                        session: self.chat.as_ref()?.1.clone(),
                        message: self.message_id(s).to_owned(),
                        call_id: call_id.as_deref()?.into(),
                    })
                }
            });
        if *self.page_shell.borrow() != target {
            self.page_shell.replace(target);
            s.wake_for_poll();
        }
    }

    pub(crate) fn page_shell(&self) -> Option<Target> {
        self.page_shell.borrow().clone()
    }

    fn page_output(
        &self,
        s: &App,
        output: page::ShellOutput<'_>,
    ) -> Option<call_view::aft::LiveShell<'_>> {
        let shell = self.reads.live_shell()?;
        let matches = match output {
            page::ShellOutput::Task(task) => shell.row.task_id == task,
            page::ShellOutput::Call => {
                let Part::Tool {
                    call_id: Some(call_id),
                    ..
                } = self.part(s)
                else {
                    return None;
                };
                shell
                    .row
                    .matches(&self.chat.as_ref()?.1, self.message_id(s), call_id)
            }
        };
        matches.then_some(shell)
    }

    /// Whether the call is a command whose state comes from the row AFT
    /// keeps for it, or will once the command list answers, rather than
    /// from what the runner says of the call.
    fn state_from_row(&self, s: &App) -> bool {
        call_view::aft::is_bash(self.tool_name(s)) && self.reads.shell_row().is_some()
    }

    fn raw(&self, s: &App) -> rules::Raw {
        let current = if self.pending_step.is_none() {
            self.transcript(s).and_then(|chat| self.stored(chat))
        } else {
            None
        };
        let (id, part) = current
            .as_ref()
            .map_or((&self.id, &self.part), |(id, _, part)| (id, *part));
        rules::raw(id, part, self.reads.exact.as_ref()).expect("opened part is a tool call")
    }

    fn tool_name<'a>(&'a self, s: &'a App) -> &'a str {
        match self.part(s) {
            Part::Tool { tool, .. } if !tool.is_empty() => tool,
            _ => "This tool",
        }
    }

    fn info<'a>(&'a self, s: &'a App) -> Option<rules::ToolInfo<'a>> {
        let Pending::Answer(Ok(plan)) = &self.reads.context else {
            return None;
        };
        rules::tool(plan, self.tool_name(s))
    }
}

/// Thumbnails due for pictures in the selected View of the call each open
/// window shows, each once.
pub(crate) fn thumbs_in_sight(s: &App) -> Vec<(ChatKey, String)> {
    s.in_sight(|window| thumbs_due(s, window))
}

/// Thumbnails due for pictures in the open call's selected View. The dialog,
/// rather than a tool adapter, decides when its references may be fetched.
pub(crate) fn thumbs_due(s: &App, which: impl Which) -> Vec<(ChatKey, String)> {
    let Some(Dialog::Call(opened)) = &*s.windows.get(which).dialog else {
        return Vec::new();
    };
    // Recorded scenes and saved transcripts never start live requests.
    if opened.reads.offline || opened.read_notice(s).is_some() {
        return Vec::new();
    }
    let selected = opened.view(s);
    if opened.shown_tab(&selected) != Tab::View {
        return Vec::new();
    }
    let Some(chat) = opened.chat.clone() else {
        return Vec::new();
    };
    let view = match selected {
        Body::Built(view) => view,
        Body::Page(tree, _) => {
            // A page's pictures are read once each, the first eight in
            // reading order, as a built view's are.
            let now = Instant::now();
            return opened
                .lowered(s, &tree)
                .map(|lowered| lowered.pictures().reads)
                .unwrap_or_default()
                .into_iter()
                .filter(|digest| s.data.chat_thumbs.due(digest, now))
                .map(|digest| (chat.clone(), digest))
                .collect();
        }
        Body::Reading | Body::Nothing => return Vec::new(),
    };
    let budget = call_view::picture_budget(&view);
    let now = Instant::now();
    let mut asked = HashSet::new();
    budget
        .drawn
        .into_iter()
        .filter_map(|at| {
            let call_view::Part::Picture(file) = &view.parts[at] else {
                return None;
            };
            let digest = file.sha256.as_ref()?;
            (file.bytes.is_none()
                && asked.insert(digest.clone())
                && s.data.chat_thumbs.due(digest, now))
            .then(|| (chat.clone(), digest.clone()))
        })
        .collect()
}

pub(crate) fn active_mut(s: &mut App, which: impl Which) -> Option<&mut Opened> {
    match &mut *s.windows.get_mut(which).dialog {
        Some(Dialog::Call(opened)) => Some(opened),
        _ => None,
    }
}

fn report_words_height(s: &mut App, part: usize, height: f32, tx: &mut Tx) {
    if matches!(&*s.windows.get(tx.window_key()).dialog, Some(Dialog::Call(opened)) if opened.words_heights.get(&part) != Some(&height))
        && let Some(opened) = active_mut(s, tx.window_key())
    {
        opened.words_heights.insert(part, height);
    } else {
        // Moving the card can produce a report without changing how its words fit.
        tx.live_only();
    }
}

fn report_description_height(s: &mut App, id: &CallId, height: f32, tx: &mut Tx) {
    if matches!(&*s.windows.get(tx.window_key()).dialog, Some(Dialog::Call(opened)) if opened.id == *id && opened.description_height != Some(height))
        && let Some(opened) = active_mut(s, tx.window_key())
    {
        opened.description_height = Some(height);
    } else {
        tx.live_only();
    }
}

pub(crate) fn forget_refused_contents(s: &mut App, which: impl Which) -> bool {
    let refused = |dialog: &Dialog| {
        matches!(dialog, Dialog::Call(opened) if opened.holds_read_content()
            && opened.chat.as_ref().is_some_and(|key| s.data.transcripts.is_not_readable(key)))
    };
    let covered = s
        .windows
        .get(which)
        .covered_dialogs
        .iter()
        .any(|(dialog, _)| refused(dialog));
    let current = s.windows.get(which).dialog.as_ref().is_some_and(refused);
    if covered {
        for (dialog, _) in &mut *s.windows.get_mut(which).covered_dialogs {
            if refused(dialog)
                && let Dialog::Call(opened) = dialog
            {
                opened.forget_read_content();
            }
        }
    }
    if current && let Some(opened) = active_mut(s, which) {
        opened.forget_read_content();
    }
    current || covered
}

fn now(s: &App) -> u64 {
    s.model.now.max(0) as u64
}

/// A display-stream call has not supplied its whole input or a stored result.
fn streamed(call: &LiveCall) -> Part {
    Part::Tool {
        tool: call.tool.clone(),
        arguments: call.input.clone(),
        content: None,
        media: Vec::new(),
        arguments_truncated: call.input.is_some(),
        output_bytes: call.output_bytes,
        status: Some(
            match call.phase {
                Phase::Running => "running",
                Phase::Answered => "completed",
                Phase::Unanswered => "unanswered",
            }
            .into(),
        ),
        is_error: Some(call.is_error),
        started_at_ms: call.started_at_ms,
        finished_at_ms: call.finished_at_ms,
        unanswered: call.unanswered.as_deref().map(Into::into),
        call_key: call.call_key.clone(),
        call_id: Some(call.call_id.clone().into()),
        schema_pin: None,
        input: None,
        input_truncated_fields: Vec::new(),
        part_key: None,
        provider_executed: false,
    }
}

fn row_call(transcript: &Transcript, row: &str) -> Option<(CallId, Part, Option<String>)> {
    if let Some((reply, call_id)) = call_row::parse(row) {
        return named_call(transcript, reply, call_id);
    }
    let (mid, place) = row.rsplit_once(':')?;
    let Some(order) = place.strip_prefix('o') else {
        let id = CallId {
            message: mid.into(),
            part: place.parse().ok()?,
        };
        let (_, part) = id.find(&transcript.messages)?;
        return Some((id, part.clone(), None));
    };
    // The row keeps its order through handover. The dialog's exact read
    // needs the actual stored index, not the order of the block. The row
    // names the reply as it first streamed, which Pi stores under another
    // id; reads use the stored id.
    let order = order.parse().ok()?;
    if let Some(message) = transcript
        .messages
        .iter()
        .find(|m| transcript.streamed_as(&m.message_id) == mid)
        && message.placement() == alfonso_core::wire::transcript::Placement::Ordered
        && let Some((index, part)) = message.part_at(order)
    {
        if !matches!(part, Part::Tool { .. }) {
            return None;
        }
        return Some((
            CallId {
                message: message.message_id.clone(),
                part: index,
            },
            part.clone(),
            None,
        ));
    }
    let reply = transcript
        .live
        .iter()
        .chain(&transcript.finished)
        .find(|reply| transcript.streamed_as(&reply.message_id) == mid)?;
    let call = reply.block(order)?.call.as_ref()?;
    Some((
        CallId {
            message: reply.message_id.clone(),
            part: usize::MAX,
        },
        streamed(call),
        Some(call.call_id.clone()),
    ))
}

/// The call a call's row names ([`call_row`]): its stored part once the
/// chat holds one, by the stored message's own id and the part's index;
/// until then, the call as the display stream shows it.
fn named_call(
    transcript: &Transcript,
    reply: &str,
    call_id: &str,
) -> Option<(CallId, Part, Option<String>)> {
    let live = live_call(transcript, reply, call_id);
    let key = live.and_then(|(_, call)| call.call_key.as_deref());
    if let Some((message, index, part)) = stored_call(transcript, reply, call_id, key) {
        let id = CallId {
            message: message.message_id.clone(),
            part: index,
        };
        return Some((id, part.clone(), None));
    }
    let (reply, call) = live?;
    Some((
        CallId {
            message: reply.message_id.clone(),
            part: usize::MAX,
        },
        streamed(call),
        Some(call.call_id.clone()),
    ))
}

/// The stored part of the call `call_id` in the reply first streamed as
/// `reply`, the message that holds it, and the part's index: the one
/// message the chat holds under that name, and its one part with the
/// call's id ([`call_row::stored_part`]). A part whose key isn't
/// `call_key`, when both have one, is another call whatever its id.
fn stored_call<'t>(
    transcript: &'t Transcript,
    reply: &str,
    call_id: &str,
    call_key: Option<&str>,
) -> Option<(&'t alfonso_core::wire::transcript::Message, usize, &'t Part)> {
    let mut named = transcript
        .messages
        .iter()
        .filter(|message| transcript.streamed_as(&message.message_id) == reply);
    let message = named.next()?;
    if named.next().is_some() {
        return None;
    }
    let (index, part) = call_row::stored_part(message, call_id)?;
    if let Part::Tool {
        call_key: Some(stored),
        ..
    } = part
        && let Some(shown) = call_key
        && !stored.is_empty()
        && !shown.is_empty()
        && stored != shown
    {
        return None;
    }
    Some((message, index, part))
}

/// The call `call_id` as the display stream shows it in the reply first
/// streamed as `reply`, and that reply; `None` while the stream shows no
/// progress of it, or shows it in two blocks.
fn live_call<'t>(
    transcript: &'t Transcript,
    reply: &str,
    call_id: &str,
) -> Option<(&'t alfonso_core::wire::transcript::Live, &'t LiveCall)> {
    let mut shown = transcript
        .live
        .iter()
        .chain(&transcript.finished)
        .filter(|live| transcript.streamed_as(&live.message_id) == reply)
        .flat_map(|live| {
            live.blocks
                .iter()
                .filter(|block| call_row::of_block(block) == Some(call_id))
                .map(move |block| (live, block))
        });
    let (live, block) = shown.next()?;
    if shown.next().is_some() {
        return None;
    }
    Some((live, block.call.as_ref()?))
}

/// A call row already has its own title, author and keyboard target. Its row
/// key names either a stored part or a call still on the display stream.
pub(crate) fn open_row(s: &mut App, chat: &str, name: &str, row: &Row, tx: &mut Tx) {
    let (subject, session) = match s.data.chat_of(chat) {
        Some(key) => (Some(Subject::Alfonso(chat.to_owned())), Some(key)),
        None => s
            .shown_chats(tx.window_key())
            .into_iter()
            .find(|(subject, _)| subject.key() == chat)
            .map_or((None, None), |(subject, key)| (Some(subject), Some(key))),
    };
    let data = session
        .as_ref()
        .and_then(|key| s.data.transcript(key))
        .and_then(|transcript| row_call(transcript, &row.id));
    let (id, part, live_id) = data.unwrap_or_else(|| {
        let part = alfonso_core::wire::transcript::Part::Tool {
            tool: String::new(),
            arguments: None,
            content: None,
            media: Vec::new(),
            arguments_truncated: false,
            output_bytes: None,
            status: None,
            is_error: row.failed.then_some(true),
            started_at_ms: (row.at > 0).then_some(row.at as u64),
            finished_at_ms: (row.end > 0).then_some(row.end as u64),
            unanswered: None,
            call_key: None,
            call_id: None,
            schema_pin: None,
            input: None,
            input_truncated_fields: Vec::new(),
            part_key: None,
            provider_executed: false,
        };
        (
            CallId {
                message: row.id.clone(),
                part: 0,
            },
            part,
            None,
        )
    });
    let mut opened = Opened::new(session, id, part, Heading::from(row));
    opened.live_id = live_id;
    opened.author = name.into();
    opened.agent = s.agent(chat).map(|agent| agent.id.clone());
    opened.subject = subject;
    opened.reads.offline = s.chats.get(chat).is_some_and(|chat| chat.recorded);
    show(s, opened, tx);
}

fn show(s: &mut App, mut opened: Opened, tx: &mut Tx) {
    // A call not yet found in its chat has no id to read by yet.
    if let Some(chat) = opened.chat.as_ref()
        && opened.by_call_key.is_none()
        && !opened.reads.offline
        && !s.data.transcripts.is_not_readable(chat)
    {
        let (mut reads, refresh) = Reads::prepare(s, chat, &opened.id, &opened.part);
        // A call opened from the reply still streaming in has no stored
        // message to read whole yet.
        reads.unstored = s
            .data
            .transcripts
            .of(chat)
            .is_some_and(|transcript| opened.stored(transcript).is_none());
        reads.follow_row(chat, &opened.id, &opened.part);
        opened.visit = Some(crate::source::call_dialog::Visit::new(
            tx.clock(),
            "open",
            refresh.is_none()
                && reads.ready_to_draw(chat, &opened.id, &opened.part, now(s), s.zone()),
        ));
        opened.reads = reads;
        opened.pending_step = refresh.map(|reads| Step {
            id: opened.id.clone(),
            part: opened.part.clone(),
            heading: opened.heading.clone(),
            reads,
            refresh: true,
        });
    }
    opened.return_focus = tx.focused().map(str::to_owned);
    let focus = opened.return_focus.clone();
    s.cover_with_reader(tx.window_key(), Dialog::Call(Box::new(opened)), focus);
    tx.instant();
    crate::ui::focus(tx, SURFACE);
    s.wake_for_poll();
}

pub(crate) fn reopen(s: &mut App, chat: &ChatKey, id: &CallId, tx: &mut Tx) -> bool {
    let Some((_, part)) = s
        .data
        .transcripts
        .of(chat)
        .and_then(|transcript| id.find(&transcript.messages))
    else {
        return false;
    };
    let mut opened = Opened::new(
        Some(chat.clone()),
        id.clone(),
        part.clone(),
        Heading::stored(s, chat, &id.message, part),
    );
    if let Some(agent) = s
        .model
        .agents
        .iter()
        .find(|a| s.data.chat_of(&a.id).as_ref() == Some(chat))
    {
        opened.author.clone_from(&agent.name);
        opened.agent = Some(agent.id.clone());
        opened.subject = Some(Subject::Alfonso(agent.id.clone()));
    } else if let Some((subject, _)) = s
        .shown_chats(tx.window_key())
        .into_iter()
        .find(|(_, key)| key == chat)
    {
        if let Some(name) = subject.work_name(s) {
            opened.author = name.into();
        }
        if let Some(reader) = subject.reader(s) {
            opened.author = reader.name;
        }
        opened.subject = Some(subject);
    }
    show(s, opened, tx);
    true
}

/// A call opened from the Shells pane by the key AFT keeps for it, while it
/// is not yet found in its chat.
pub(crate) struct ByCallKey {
    key: String,
    /// When the call's command started, in milliseconds: the chat is read
    /// back until it holds a message from before then.
    started_ms: u64,
    /// The chat was read back that far without finding the call.
    gone: bool,
}

/// A command from the Shells pane, and the chat its call is in.
#[derive(Clone)]
pub(crate) struct ShellCall {
    pub chat: ChatKey,
    /// AFT's key for the call that ran the command.
    pub key: String,
    pub started_ms: u64,
    /// The Alfonso's own chat, or its worker's transcript.
    pub subject: Subject,
    /// The Alfonso the command belongs to, itself or through its worker.
    pub agent: String,
    pub author: String,
}

/// Opens the call that ran a command of the Shells pane. A call the chat
/// holds opens as from the chat. Otherwise the dialog opens at once, saying
/// it reads the chat, which it counts as shown so the chat is read; it finds
/// the call by AFT's key once it arrives, reading older pages until one
/// reaches back before the command started ([`seek`]).
pub(crate) fn open_shell(s: &mut App, call: ShellCall, tx: &mut Tx) {
    let ShellCall {
        chat,
        key,
        started_ms,
        subject,
        agent,
        author,
    } = call;
    let found = s
        .data
        .transcripts
        .of(&chat)
        .and_then(|transcript| shells::find_call(&transcript.messages, &key))
        .map(|(message, part_at, part)| {
            let id = CallId {
                message: message.message_id.clone(),
                part: part_at,
            };
            (id, part.clone())
        });
    let mut opened = match found {
        Some((id, part)) => {
            let heading = Heading::stored(s, &chat, &id.message, &part);
            Opened::new(Some(chat), id, part, heading)
        }
        None => {
            // The head names the tool until the call is found; the call's
            // own words replace it then.
            let heading = Heading::of(&shell_placeholder());
            let mut opened = Opened::new(
                Some(chat),
                CallId {
                    message: String::new(),
                    part: 0,
                },
                Part::Unreadable,
                heading,
            );
            opened.by_call_key = Some(ByCallKey {
                key,
                started_ms,
                gone: false,
            });
            opened
        }
    };
    opened.author = author;
    opened.agent = Some(agent);
    opened.subject = Some(subject);
    show(s, opened, tx);
}

/// A bash call with nothing known of it but its tool.
fn shell_placeholder() -> Part {
    Part::Tool {
        tool: "bash".into(),
        arguments: None,
        content: None,
        media: Vec::new(),
        arguments_truncated: false,
        output_bytes: None,
        status: None,
        is_error: None,
        started_at_ms: None,
        finished_at_ms: None,
        unanswered: None,
        call_key: None,
        call_id: None,
        schema_pin: None,
        input: None,
        input_truncated_fields: Vec::new(),
        part_key: None,
        provider_executed: false,
    }
}

/// For a call opened from the Shells pane and not yet found in its chat:
/// reads the chat's next older page when the chat may still hold the call
/// further back, or says the call isn't there once the chat reaches back
/// before its command started, or has nothing older. Returns whether the
/// dialog changed.
pub(crate) fn seek(s: &mut App, which: impl Which) -> bool {
    let Some(Dialog::Call(opened)) = crate::shown::Shown::peek(&s.windows.get(which).dialog) else {
        return false;
    };
    let (Some(by), Some(chat)) = (
        opened.by_call_key.as_ref().filter(|by| !by.gone),
        opened.chat.clone(),
    ) else {
        return false;
    };
    let Some(transcript) = s.data.transcripts.of(&chat) else {
        return false;
    };
    if opened.stored(transcript).is_some() {
        return false;
    }
    match shells::seek(transcript, by.started_ms) {
        shells::Seek::Wait => false,
        shells::Seek::ReadOlder => {
            if let Some(live) = crate::shown::Shown::peek(&s.live).as_ref() {
                live.read_older(&mut s.data, &chat, false);
            }
            false
        }
        shells::Seek::Gone => {
            if let Some(by) = active_mut(s, which).and_then(|opened| opened.by_call_key.as_mut()) {
                by.gone = true;
            }
            true
        }
    }
}

impl Opened {
    /// Once a call opened from the Shells pane is found in its chat, it is
    /// read and stepped from as any call opened from the chat.
    pub(crate) fn found(&mut self, id: &CallId) {
        if self.by_call_key.take().is_some() {
            self.id = id.clone();
        }
    }
}

fn step(s: &mut App, tx: &mut Tx, after: bool) {
    let which = tx.window_key();
    let Some(Dialog::Call(opened)) = &*s.windows.get(which).dialog else {
        return;
    };
    let position = opened.position(s);
    let Some(id) = (if after {
        position.after
    } else {
        position.before
    }) else {
        return;
    };
    let Some(transcript) = opened.transcript(s) else {
        return;
    };
    let Some((_, part)) = id.find(&transcript.messages) else {
        return;
    };
    let part = part.clone();
    let Some(chat) = opened.chat.clone() else {
        return;
    };
    let heading = Heading::stored(s, &chat, &id.message, &part);
    let nearby = rules::neighbours(&transcript.messages, &id);
    let offline = opened.reads.offline;
    let (at, zone) = (now(s), s.zone());
    let promoted = active_mut(s, which).and_then(|opened| {
        let index = opened.ahead.iter().position(|(key, _)| *key == id)?;
        opened.ahead.remove(index).1
    });
    let (mut reads, refresh) = if offline {
        let mut reads = Reads::default();
        reads.offline = true;
        (reads, None)
    } else if let Some(mut reads) = promoted {
        reads.recheck_if_provisional(&mut s.data.call_cache, &chat, &id, &part);
        (reads, None)
    } else {
        Reads::prepare(s, &chat, &id, &part)
    };
    reads.promote();
    let opened = active_mut(s, which).expect("the call is open");
    if let Some(pending) = &mut opened.pending_step
        && pending.id.message == id.message
    {
        reads.share_message_from(&mut pending.reads, &id, &part);
    }
    if opened.id.message == id.message {
        reads.share_message_from(&mut opened.reads, &id, &part);
    }
    opened.ahead.retain(|(key, _)| nearby.contains(key));
    opened.pending_step = None;
    reads.follow_row(&chat, &id, &part);
    let ready = reads.ready_to_draw(&chat, &id, &part, at, zone);
    opened.visit = (!offline).then(|| {
        crate::source::call_dialog::Visit::new(tx.clock(), "step", ready && refresh.is_none())
    });
    let step = Step {
        id,
        part,
        heading,
        reads,
        refresh: false,
    };
    if ready {
        opened.pending_step = refresh.map(|reads| Step {
            id: step.id.clone(),
            part: step.part.clone(),
            heading: step.heading.clone(),
            reads,
            refresh: true,
        });
        opened.show_step(step);
    } else {
        opened.pending_step = Some(step);
    }
    tx.instant();
    s.wake_for_poll();
}

impl Opened {
    pub(crate) fn show_step(&mut self, step: Step) {
        let Step {
            id,
            part,
            heading,
            mut reads,
            ..
        } = step;
        reads.keep_context_from(&mut self.reads);
        if self.id == id && reads.shell.is_none() {
            // A fresh read of the same call goes on following its command.
            reads.shell = self.reads.shell.take();
        }
        self.reads = reads;
        if self.id == id {
            return;
        }
        self.id = id;
        *self.page_shell.get_mut() = None;
        self.part = part;
        self.heading = heading;
        self.files.clear();
        self.live_id = None;
        self.tab = None;
        self.all_input = false;
        self.all_output = false;
        self.all_description = false;
        self.description_height = None;
        self.all_file = false;
        self.expanded.clear();
        self.file_faces.clear();
        self.page_folds.clear();
        self.page_heights.clear();
        self.page_syntax = view::page::SyntaxCache::default();
        self.page_drawn.clear();
        self.page_press.set(None);
        self.words_heights.clear();
        self.view_scroll.set(0.);
    }
}

pub(super) fn retry_picture(s: &mut App, digest: String) {
    let mut changed = false;
    crate::shown::Shown::apply(&mut s.data.chat_thumbs, |thumbs| {
        changed = thumbs.retry(&digest);
        changed
    });
    if changed {
        s.wake_for_poll();
    }
}

pub(super) fn copy(s: &mut App, words: String, tx: &mut Tx) {
    crate::panes::document::copy_text(s, words, tx);
}

fn copy_tab(s: &mut App, tx: &mut Tx) {
    let Some(Dialog::Call(opened)) = &*s.windows.get(tx.window_key()).dialog else {
        return;
    };
    let view = opened.view(s);
    let tab = opened.shown_tab(&view);
    let words = crate::menu::selection(tx).or_else(|| match tab {
        Tab::Raw => {
            let raw = opened.raw(s);
            raw.output.value.or(raw.input.value)
        }
        Tab::Tool => opened.info(s)?.description.map(str::to_owned),
        Tab::View => match view {
            Body::Built(view) => view.copy_text(),
            Body::Page(tree, slots) => match opened.lowered(s, &tree) {
                Some(lowered) => lowered.copy_text(&tree, &slots, now(s)),
                None => page::copy_text_with_shell(&tree, &slots, now(s), |output| {
                    opened.page_output(s, output).map(|shell| shell.text)
                }),
            },
            Body::Reading | Body::Nothing => None,
        },
    });
    if let Some(words) = words {
        copy(s, words, tx);
    }
}

fn select(s: &mut App, which: impl Which, tab: Tab) {
    if let Some(opened) = active_mut(s, which) {
        opened.tab = Some(tab);
    }
}

pub(super) fn key(s: &mut App, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.mods != Mods::default()
        || matches!(&*s.windows.get(tx.window_key()).dialog, Some(Dialog::Call(opened)) if opened.read_notice(s).is_some())
    {
        return false;
    }
    let name = match &event.key {
        Key::Left => "Left",
        Key::Right => "Right",
        Key::Text(words) => words,
        _ => return false,
    };
    match rules::command(name) {
        Some(Command::Before) => step(s, tx, false),
        Some(Command::After) => step(s, tx, true),
        Some(Command::Tab(tab)) => select(s, tx.window_key(), tab),
        Some(Command::Copy) => {
            if !tx.key_repeat() {
                copy_tab(s, tx);
            }
        }
        _ => return false,
    }
    true
}
