//! The open call and its place in the chat. A new tab doesn't start a read;
//! opening or stepping to a call gives the read driver a new target.
//!
//! The chat is read as one list, told as messages
//! ([`crate::source::Data::messages`]), and the dialog holds on to its call by
//! the name of the call's entry, which stays when the reply is stored. In each
//! poll it finds its call there again ([`follow`]) and says which part of the
//! chat it reads ([`say_what_is_read`]).

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use alfonso_chat::list::{
    follow::{Found, Target as Goal},
    messages::Messages,
    shared::Kind,
    shown::Edge,
    words,
};
use alfonso_core::wire::{
    quick_chat::{QuickChatKey, listed_session},
    transcript::NotReadable,
};
use alfonso_core::{
    history::Shown,
    panes::{
        call_dialog::{self as rules, CallId, CallRef, Command, Position, Tab, page},
        call_view::{
            self, Body,
            page::{PagePart, PageParts},
        },
        shells,
        words::LinkOrigin,
    },
    wire::{
        context::CallMark,
        shells::Target,
        tool_display::{Call as Pinned, Slot, page_reads},
        transcript::{Key as ChatKey, Message, Part},
    },
};
use rune::{Key, KeyEvent, Live, Mods, Tx};

use super::{Dialog, SURFACE};
use crate::chat::signs::picture;
use crate::state::Which;
use crate::{
    chat::{
        items::{Call as Row, Trailing},
        live,
        subject::Subject,
        tools,
    },
    source::{
        Data,
        call_dialog::{Over, Pending, Reads},
        chat_list::FindId,
        chat_messages::Around,
        quick_sessions::area::{self, visit::At},
        reach::quick_chat_link,
    },
    state::{
        App,
        chat_screens::{ChatScreens, Spot, SpotPlace},
    },
};

mod draw;
mod file_open;
pub(crate) mod files;
mod parts;
pub(crate) mod scenes;
#[cfg(test)]
tests_in! { call: mod tests; }
pub(super) mod view;
pub(super) use draw::draw;

pub(crate) fn wants_file_computer(s: &App) -> bool {
    file_open::wants_computer(s)
}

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

/// What the reader says of a call that isn't in its chat, opened from a row or
/// through history. A command's from the Shells pane has words of its own
/// ([`shells::CALL_GONE`]).
const CALL_GONE: &str = "This call isn\u{2019}t in its chat any more.";

/// The line under the tabs when the call's step was written again without it.
const TRIED_AGAIN: &str = "This step was tried again. This is the call as it was before.";

/// What Magic Context did to the stored call `part` of message `message` in
/// chat `chat`, read the same way as the chat's row for the call reads it.
/// `None` while Magic Context's states for the chat are not known.
fn context_mark(s: &App, chat: &ChatKey, message: &str, part: &Part) -> Option<Mark> {
    s.data
        .call_mark(chat, message, part.call_name()?)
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
            finished_at_ms,
            unanswered,
            ..
        } = part
        else {
            unreachable!("only a call can be opened")
        };
        let parsed = if input.is_none() {
            arguments
                .as_deref()
                .and_then(|args| serde_json::from_str(args).ok())
        } else {
            None
        };
        // Made from the call alone, this head doesn't know whose chat the
        // call is in, so an ask reads as one to the person, and a Fonso has
        // no name here. A call opened from its row takes the row's own head
        // instead (`From<&Row>`).
        let ask_to = &tools::AskTo::Person;
        let language = sentences::Language::English;
        let head = match input.as_deref().or(parsed.as_ref()) {
            Some(input) => tools::row(tool, input, ask_to, &|_| None, language),
            None => tools::row_without_input(
                tool,
                finished_at_ms.is_some() || unanswered.is_some(),
                ask_to,
                language,
            ),
        };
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
            && let Some(note) = live::ended_note(
                unanswered.as_deref(),
                heading.failed,
                sentences::Language::English,
            )
        {
            heading.trailing = Some(note);
        }
        heading.mark = context_mark(s, chat, message, part).unwrap_or_default();
        heading
    }
}

pub struct Opened {
    /// The visit to a quick session whose chat it was opened from: the page
    /// closes with it, as every dialog its panes open.
    at: Option<At>,
    /// The folder a quick session runs in, as its row names it.
    folder: Option<String>,
    /// What a quick session's call was last read over.
    pub(crate) over: Over,
    /// The chat the call is in. A quick session's has its computer in its name.
    pub(crate) chat: Option<ChatKey>,
    /// What the call is opened with. Its entry's name once it was found.
    pub(crate) call: CallRef,
    /// The part of the chat that is read: what lies around an entry, or the
    /// chat's end.
    around: Around,
    /// Set while the call isn't in that part of the chat.
    seeking: Option<Seeking>,
    /// Where the call is stored, as the chat last had it.
    pub(crate) id: CallId,
    /// Whether it ran when the chat last had it.
    pub(crate) runs: bool,
    /// It ran while it was open, and its result isn't read yet. The chat never
    /// has the result, so until then the dialog shows the call as it ran, and
    /// nothing goes from it in between.
    pub(crate) ran: bool,
    /// Where it stood among the others when the chat last had it.
    place: Position,
    /// The step was tried again, and the call isn't part of it any more.
    pub(crate) tried_again: bool,
    /// The version of the messages the four above were taken from.
    told: Option<u64>,
    pub(crate) reads: Reads,
    pub(crate) pending_step: Option<Step>,
    /// The nearest calls, each by its entry.
    pub(crate) ahead: Vec<(String, Option<Reads>)>,
    pub(crate) visit: Option<crate::source::call_dialog::Visit>,
    pub(super) return_focus: Option<String>,
    pub(crate) part: Part,
    heading: Heading,
    /// The heading is the call's own, and not only its tool's.
    headed: bool,
    files: files::Files,
    file_open: file_open::State,
    author: String,
    pub(crate) agent: Option<String>,
    /// The chat the call was opened in, as the window shows it: an
    /// Alfonso's own, or the transcript of a run, a chart step or a delegated
    /// worker. A worker's reader is covered once its call opens, so this also
    /// keeps which Alfonso the worker belongs to. While the call is open, its
    /// chat counts as shown under this subject, so the chat goes on being
    /// read even where no pane shows it ([`App::shown_chats`]).
    pub(crate) subject: Option<Subject>,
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
    file_faces: parts::file::Faces,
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
    /// is a resumed web search ([`crate::source::call_dialog::dialog_heads`]).
    /// Only the poll reads it.
    pub(crate) titled: Option<crate::source::call_dialog::SearchStamp>,
}

pub(crate) struct Step {
    pub(crate) entry: String,
    pub(crate) id: CallId,
    pub(crate) part: Part,
    pub(crate) runs: bool,
    heading: Heading,
    pub(crate) reads: Reads,
    pub(crate) refresh: bool,
}

/// How far the search is for a call that isn't in the part of the chat that the
/// dialog reads.
struct Seeking {
    /// When the call's command started, in milliseconds. The chat is read back
    /// until it has a message from before then.
    since_ms: Option<u64>,
    /// How many of the [`goals`] were gone to without finding it.
    tried: usize,
    step: SeekStep,
}

enum SeekStep {
    /// Look in what is read.
    Look,
    /// The chat goes to one of the [`goals`], under this number.
    Going(FindId),
    /// The chat couldn't go there when its list had this revision.
    Failed(u64),
    /// Read on above. With the first entry that was read when it last looked.
    Back(Option<String>),
    /// The call isn't in the chat.
    Gone,
}

impl Seeking {
    fn new(since_ms: Option<u64>) -> Self {
        Self {
            since_ms,
            tried: 0,
            step: SeekStep::Look,
        }
    }
}

/// The open call as the chat has it now.
pub(crate) struct Held<'a> {
    /// The name of its entry.
    pub(crate) entry: &'a str,
    pub(crate) id: CallId,
    pub(crate) message: &'a Message,
    pub(crate) part: &'a Part,
    pub(crate) runs: bool,
}

impl<'a> Held<'a> {
    pub(crate) fn of(messages: &'a Messages, entry: &str) -> Option<Self> {
        let call = messages.call(entry)?;
        Some(Self {
            entry: call.entry,
            id: CallId::of(messages, &call),
            message: call.message,
            part: call.part,
            runs: call.runs,
        })
    }
}

impl Opened {
    /// None until the person picks a tab. The poll can rule out Raw and
    /// Tool without evaluating the page again just to see whether it is shown.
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
        self.headed = false;
        self.told = None;
        self.heading.title.clear();
        self.heading.subtitle.clear();
        self.heading.trailing = None;
        self.heading.mark.tokens = 0;
        self.files.clear();
        self.file_open.clear();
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

    /// The name of the call's entry, once it was found.
    pub(crate) fn entry(&self) -> Option<&str> {
        match &self.call {
            CallRef::Entry(entry) if self.holds_read_content() => Some(entry),
            _ => None,
        }
    }

    /// What stands in place of the call while there is nothing of it to show.
    fn read_notice(&self, s: &App) -> Option<Cow<'static, str>> {
        if let Some(chat) = &self.chat {
            if closed_to_apps(&s.data, chat) || s.data.chat_refused(chat) {
                return Some(Cow::Owned(NotReadable::words(sentences::Language::English)));
            }
            if self.holds_read_content() {
                return None;
            }
            let refused = s
                .data
                .chat_list(chat)
                .is_some_and(|it| it.refused().is_some());
            if let Some(words) = refused.then(|| s.data.chat_list_words(chat)).flatten() {
                return Some(words.into());
            }
        }
        if self.holds_read_content() {
            return None;
        }
        Some(match &self.seeking {
            Some(Seeking {
                since_ms,
                step: SeekStep::Gone,
                ..
            }) => match since_ms {
                Some(_) => shells::CALL_GONE.into(),
                None => CALL_GONE.into(),
            },
            _ => "Reading the chat…".into(),
        })
    }

    /// The line under the tabs about what became of the call.
    fn note(&self) -> Option<&'static str> {
        self.tried_again.then_some(TRIED_AGAIN)
    }

    fn new(chat: Option<ChatKey>, id: CallId, part: Part, heading: Heading) -> Self {
        Self {
            at: None,
            folder: None,
            over: Over::default(),
            chat,
            call: CallRef::Key {
                key: String::new(),
                message: None,
            },
            around: None,
            seeking: None,
            id,
            runs: false,
            ran: false,
            place: Position::default(),
            tried_again: false,
            told: None,
            reads: Reads::default(),
            pending_step: None,
            ahead: Vec::new(),
            visit: None,
            return_focus: None,
            part,
            heading,
            headed: true,
            files: files::Files::new(),
            author: String::new(),
            agent: None,
            subject: None,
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
            file_faces: parts::file::Faces::new(),
            page_folds: BTreeSet::new(),
            page_heights: BTreeMap::new(),
            page_syntax: view::page::SyntaxCache::default(),
            page_drawn: view::page::Drawn::default(),
            page_press: std::cell::Cell::new(None),
            view_scroll: Live::new(0.),
            file_open: file_open::State::default(),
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

    /// The quick session's visit that opened it, if one did.
    pub(super) fn at(&self) -> Option<At> {
        self.at
    }

    /// The quick session whose call it is, if it is one's.
    fn quick(&self) -> Option<&QuickChatKey> {
        self.subject.as_ref()?.quick_chat()
    }

    /// Whose words the page's are, for the links and the files in it.
    fn origin(&self) -> LinkOrigin {
        let agent = self.agent.as_deref().or(self.worker_agent());
        LinkOrigin {
            chat: self.chat.clone(),
            agent: agent.map(str::to_owned),
            ..LinkOrigin::default()
        }
    }

    /// Takes what a quick session's call has of the visit it is opened in: the
    /// page closes with the visit, and says whose call it is by the session's
    /// own title.
    fn take_visit(&mut self, s: &App, which: impl Which) {
        if self.quick().is_none() {
            return;
        }
        let Some(visit) = area::visit(s, which) else {
            return;
        };
        self.at = Some(visit.at());
        self.folder = visit.known.as_ref().map(|known| known.folder.clone());
        if let Some(title) = s.data.quick_sessions.title(&visit.shown.row) {
            self.author = title;
        }
    }

    /// How history shows the call again. A quick session's is in no page's
    /// history.
    pub(super) fn reading(&self) -> Option<Shown> {
        if self.at.is_some() {
            return None;
        }
        Some(Shown::Call {
            chat: self.chat.clone()?,
            call: self.call.clone(),
        })
    }

    /// The part of the chat it reads. Whoever draws from it is drawn again when
    /// that changes.
    fn messages<'a>(&self, s: &'a App) -> Option<&'a Messages> {
        s.data.messages(self.chat.as_ref()?, self.around.as_deref())
    }

    /// [`Self::messages`] for the poll. It marks nothing.
    pub(crate) fn told<'a>(&self, data: &'a Data) -> Option<&'a Messages> {
        data.peek_messages(self.chat.as_ref()?, self.around.as_deref())
    }

    pub(crate) fn around(&self) -> Option<&str> {
        self.around.as_deref()
    }

    /// The call as `messages` has it now.
    pub(crate) fn held<'a>(&self, messages: &'a Messages) -> Option<Held<'a>> {
        Held::of(messages, self.entry()?)
    }

    /// The call as the chat has it now, while the window doesn't step to
    /// another one.
    fn current<'a>(&self, s: &'a App) -> Option<Held<'a>> {
        if self.pending_step.is_some() {
            return None;
        }
        self.held(self.messages(s)?)
    }

    fn part<'a>(&'a self, s: &'a App) -> &'a Part {
        self.current(s).map_or(&self.part, |held| held.part)
    }

    /// Whether it is shown as a call that runs: until its result is read, also
    /// when it has ended.
    fn shows_running(&self, s: &App) -> bool {
        let Some(held) = self.current(s) else {
            return self.runs;
        };
        // The poll didn't look at this yet, and will ask for the result then.
        let is_new = self.messages(s).map(Messages::version) != self.told;
        held.runs || self.ran && (is_new || self.reads.reads_the_result())
    }

    /// A shortened chat can omit both the pictures and earlier parts. Find
    /// the same call as `raw` rather than taking the old position in the reply.
    fn view_part<'a>(&'a self, s: &'a App) -> &'a Part {
        let part = self.part(s);
        let whole = self.reads.exact_message();
        whole
            .and_then(|exact| self.stored_at(s).in_whole(part, &exact.message))
            .unwrap_or(part)
    }

    /// Where the call is stored. While its reply isn't, under the name the
    /// reply has until then.
    fn stored_at(&self, s: &App) -> CallId {
        self.current(s)
            .map_or_else(|| self.id.clone(), |held| held.id)
    }

    fn position(&self, s: &App) -> Position {
        let messages = self.messages(s);
        let stepped = self.pending_step.as_ref().map(|step| step.entry.as_str());
        let position = messages
            .zip(stepped.or(self.entry()))
            .and_then(|(messages, entry)| Position::of(messages, entry));
        if let Some(position) = position {
            return position;
        }
        if let Some((number, total)) = self.scene_step {
            return Position {
                number,
                total,
                ..Position::default()
            };
        }
        if self.place.number == 0 {
            return Position {
                number: 1,
                total: 1,
                ..Position::default()
            };
        }
        // The call isn't there any more. Its neighbours can be.
        let still = |entry: &Option<String>| {
            let there = |entry: &&String| messages.is_some_and(|it| it.call(entry).is_some());
            entry.as_ref().filter(there).cloned()
        };
        Position {
            before: still(&self.place.before),
            after: still(&self.place.after),
            reads_on: false,
            ..self.place
        }
    }

    /// What Magic Context did to the call. It is read afresh on every draw
    /// while Magic Context's states for the chat are known, so a count, a
    /// stamp or a drop that arrives or changes after the call opened, or
    /// after a step, reaches the head. Until they are known, it is what the
    /// call was opened with.
    fn mark(&self, s: &App) -> Mark {
        let held = self.messages(s).and_then(|messages| self.held(messages));
        self.chat
            .as_ref()
            .zip(held)
            .and_then(|(chat, held)| context_mark(s, chat, &held.message.message_id, held.part))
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
        let Held { message, part, .. } = self.current(s)?;
        // The names a page reads by are those the call is stored under.
        message.ordinal?;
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

    /// The page lowered to the dialog's parts, when it holds a newer part or
    /// a returned picture: what its View draws, copies and says, and which pictures it reads.
    /// A fact that only repeats the dialog's own title is left out, and a
    /// picture shows only one this call returned.
    pub(super) fn lowered(&self, s: &App, tree: &page::Tree) -> Option<PageParts> {
        let media = match self.view_part(s) {
            Part::Tool { media, .. } => media.as_slice(),
            _ => &[],
        };
        if !call_view::page::needs_projection(tree, media) {
            return None;
        }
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
                runs: self.shows_running(s),
                counted: self.counts_since(s).is_some(),
                now: now(s),
                zone: s.zone(),
                reading_whole: self.reads.reading_whole() && !self.ran,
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
                        session: listed_session(self.chat.as_ref()?).to_owned(),
                        message: self.stored_at(s).message,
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
                shell.row.matches(
                    listed_session(self.chat.as_ref()?),
                    &self.stored_at(s).message,
                    call_id,
                )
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

    /// When began what the page shows as running, in Unix milliseconds, for the
    /// time that counts in its head: the call itself, or once that has ended the
    /// command it left running.
    fn counts_since(&self, s: &App) -> Option<i64> {
        let Part::Tool { started_at_ms, .. } = self.part(s) else {
            return None;
        };
        let shell = self.reads.live_shell();
        let command = shell.filter(|shell| shell.row.running());
        let command = command.map(|shell| shell.row.started_at_ms);
        let began = match self.shows_running(s) {
            true => started_at_ms.or(command),
            // Without a row of its own, all that is known of the command is when
            // the call began.
            false if call_view::aft::is_bash(self.tool_name(s)) => {
                command.or(started_at_ms.filter(|_| shell.is_none()))
            }
            false => None,
        };
        i64::try_from(began?).ok().filter(|began| *began > 0)
    }

    /// What the command is called that the call waits for, looks at, writes to
    /// or stops, where the part of the chat that is read says so.
    fn command_name<'a>(&self, s: &'a App) -> Option<&'a str> {
        let Part::Tool {
            tool, arguments, ..
        } = self.part(s)
        else {
            return None;
        };
        self.messages(s)?.command_of(tool, arguments.as_deref()?)
    }

    fn raw(&self, s: &App) -> rules::Raw {
        let id = self.stored_at(s);
        rules::raw(&id, self.part(s), self.reads.exact.as_ref())
            .expect("opened part is a tool call")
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
            // Read only the pictures the page has room to draw.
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
    budget
        .drawn
        .into_iter()
        .filter_map(|at| {
            let file = view.parts[at].picture()?;
            let digest = file.sha256.as_ref()?;
            (file.bytes.is_none() && s.data.chat_thumbs.due(digest, now))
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

fn report_description_height(s: &mut App, call: &CallRef, height: f32, tx: &mut Tx) {
    if matches!(&*s.windows.get(tx.window_key()).dialog, Some(Dialog::Call(opened)) if opened.call == *call && opened.description_height != Some(height))
        && let Some(opened) = active_mut(s, tx.window_key())
    {
        opened.description_height = Some(height);
    } else {
        tx.live_only();
    }
}

/// Whether the chat's owner lets no app read it. What was read of it goes.
pub(crate) fn closed_to_apps(data: &Data, chat: &ChatKey) -> bool {
    let list = data.chat_list(chat);
    list.and_then(|it| it.refused())
        .is_some_and(words::is_forbidden)
}

pub(crate) fn forget_refused_contents(s: &mut App, which: impl Which) -> bool {
    let refused = |dialog: &Dialog| {
        matches!(dialog, Dialog::Call(opened) if opened.holds_read_content()
        && opened.chat.as_ref().is_some_and(|key| {
            closed_to_apps(&s.data, key) || s.data.chat_refused(key)
        }))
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

/// A chat's row already has its own title, author and keyboard target.
/// `chat` is the key of the row's [`Subject`], and `call` what names the row's
/// call.
pub(crate) fn open_row(s: &mut App, chat: &str, name: &str, call: CallRef, row: &Row, tx: &mut Tx) {
    let read = chat_of_row(s, chat, tx);
    let heading = Heading::from(row);
    let recorded = s.chat_is_recorded(chat);
    let found = read
        .as_ref()
        .map(|(_, key)| open_at(s, key, call, None, Some(heading.clone())))
        .filter(|opened| !recorded || opened.entry().is_some());
    let mut opened = match found {
        Some(opened) => opened,
        None => {
            // Only the row is known of the call.
            let mut part = placeholder("");
            if let Part::Tool {
                is_error,
                started_at_ms,
                finished_at_ms,
                ..
            } = &mut part
            {
                *is_error = row.failed.then_some(true);
                *started_at_ms = (row.at > 0).then_some(row.at as u64);
                *finished_at_ms = (row.end > 0).then_some(row.end as u64);
            }
            let id = CallId {
                message: row.id.clone(),
                part: 0,
            };
            Opened::new(read.as_ref().map(|(_, key)| key.clone()), id, part, heading)
        }
    };
    opened.author = name.into();
    opened.agent = s.agent(chat).map(|agent| agent.id.clone());
    opened.subject = read.map(|(subject, _)| subject);
    opened.take_visit(s, tx.window_key());
    opened.reads.offline = recorded;
    show(s, opened, tx);
}

/// Opens the link `href` in the call on top of the window `tx` runs in.
pub(crate) fn open_link(s: &mut App, href: &str, tx: &mut Tx) {
    let origin = match &*s.windows.get(tx.window_key()).dialog {
        Some(Dialog::Call(opened)) => opened.origin(),
        _ => LinkOrigin::default(),
    };
    crate::panes::document::open_link(s, href, origin, None, tx);
}

/// The chat a row is in, by the key of its subject.
fn chat_of_row(s: &App, chat: &str, tx: &Tx) -> Option<(Subject, ChatKey)> {
    if let Some(key) = s.data.chat_of(chat) {
        return Some((Subject::Alfonso(chat.to_owned()), key));
    }
    let which = tx.window_key();
    let quick = s.shown_quick_chats(which).into_iter();
    let quick = quick.map(|(subject, key)| (subject, key.listed()));
    let mut chats = s.shown_chats(which).into_iter().chain(quick);
    chats.find(|(subject, _)| subject.key() == chat)
}

/// The call `call` of `chat`, with what is held of it. When that isn't there
/// yet, the reader is open all the same and looks for it ([`follow`]).
/// `heading` is that of the row it is opened from.
fn open_at(
    s: &mut App,
    chat: &ChatKey,
    call: CallRef,
    since_ms: Option<u64>,
    heading: Option<Heading>,
) -> Opened {
    let mut around = None;
    s.data.tell_chat(chat, &around);
    let mut entry = found_in(&s.data, chat, &around, &call);
    if entry.is_none()
        && let CallRef::Entry(name) = &call
        && s.data.holds_entry(chat, name)
    {
        around = Some(name.clone());
        s.data.tell_chat(chat, &around);
        entry = found_in(&s.data, chat, &around, &call);
    }
    let headed = heading.is_some();
    let heading = heading.unwrap_or_else(|| Heading::of(&placeholder("bash")));
    let mut opened = Opened::new(
        Some(chat.clone()),
        CallId {
            message: String::new(),
            part: 0,
        },
        Part::Unreadable,
        heading,
    );
    opened.headed = headed;
    opened.around = around;
    match entry {
        Some(entry) => opened.finds(s, entry),
        None => {
            opened.call = call;
            opened.seeking = Some(Seeking::new(since_ms));
        }
    }
    opened
}

fn found_in(data: &Data, chat: &ChatKey, around: &Around, call: &CallRef) -> Option<String> {
    let messages = data.peek_messages(chat, around.as_deref())?;
    rules::find(messages, call).map(str::to_owned)
}

fn show(s: &mut App, mut opened: Opened, tx: &mut Tx) {
    // A call not yet found in its chat has no id to read by yet.
    if let (Some(chat), Some(entry)) = (opened.chat.as_ref(), opened.entry())
        && !opened.reads.offline
        && !s.data.chat_refused(chat)
    {
        let entry = entry.to_owned();
        let (mut reads, refresh) = Reads::prepare(s, chat, &entry, (&opened.id, &opened.part));
        // A call opened from the reply still being written has no stored
        // message to read whole yet.
        reads.unstored = opened
            .told(&s.data)
            .and_then(|messages| opened.held(messages))
            .is_none_or(|held| held.message.ordinal.is_none());
        reads.follow_row(chat, &opened.id, &opened.part);
        let ready = refresh.is_none()
            && reads.ready_to_draw(
                chat,
                (&opened.id, &opened.part, opened.runs),
                now(s),
                s.zone(),
            );
        opened.visit = Some(crate::source::call_dialog::Visit::new(
            tx.clock(),
            "open",
            ready,
        ));
        opened.reads = reads;
        opened.pending_step = refresh.map(|reads| Step {
            entry,
            id: opened.id.clone(),
            part: opened.part.clone(),
            runs: opened.runs,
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

/// Opens a call again through history. False when it isn't held and nothing
/// can be read to find it.
pub(crate) fn reopen(s: &mut App, chat: &ChatKey, call: &CallRef, tx: &mut Tx) -> bool {
    let which = tx.window_key();
    let quick = s
        .shown_quick_chats(which)
        .into_iter()
        .find(|(_, key)| key.listed() == *chat)
        .map(|(subject, _)| subject);
    // Which computer a quick session is on is known only while it is shown.
    if quick.is_none() && listed_session(chat) != chat.1 {
        return false;
    }
    let mut opened = open_at(s, chat, call.clone(), None, None);
    if opened.entry().is_none() && s.live.is_none() {
        return false;
    }
    if let Some(agent) = s
        .model
        .agents
        .iter()
        .find(|a| s.data.chat_of(&a.id).as_ref() == Some(chat))
    {
        opened.author.clone_from(&agent.name);
        opened.agent = Some(agent.id.clone());
        opened.subject = Some(Subject::Alfonso(agent.id.clone()));
    } else if let Some(subject) = quick {
        opened.author = subject.quick_name().unwrap_or_default().into();
        opened.subject = Some(subject);
        opened.take_visit(s, which);
    } else if let Some((subject, _)) = s
        .shown_chats(which)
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

/// [`reopen`] for a test that knows where the call is stored.
#[cfg(test)]
pub(crate) fn reopen_stored(s: &mut App, chat: &ChatKey, id: &CallId, tx: &mut Tx) -> bool {
    s.data.tell_chat(chat, &None);
    let entry = s.data.peek_messages(chat, None).and_then(|messages| {
        let mut calls = messages.calls();
        let call = calls.find(|call| CallId::of(messages, call) == *id)?;
        Some(call.entry.to_owned())
    });
    entry.is_some_and(|entry| reopen(s, chat, &CallRef::Entry(entry), tx))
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
/// it reads the chat, and finds the call by AFT's key once that arrives,
/// reading on above until it reaches back before the command started.
pub(crate) fn open_shell(s: &mut App, call: ShellCall, tx: &mut Tx) {
    let ShellCall {
        chat,
        key,
        started_ms,
        subject,
        agent,
        author,
    } = call;
    let call = CallRef::Key { key, message: None };
    let mut opened = open_at(s, &chat, call, Some(started_ms), None);
    opened.author = author;
    opened.agent = Some(agent);
    opened.subject = Some(subject);
    show(s, opened, tx);
}

/// A call with nothing known of it but its tool.
fn placeholder(tool: &str) -> Part {
    Part::Tool {
        tool: tool.into(),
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

impl Opened {
    /// The call is in the part of the chat that is read now, under this name.
    fn finds(&mut self, s: &App, entry: String) {
        let Some(messages) = self.told(&s.data) else {
            return;
        };
        let Some(held) = Held::of(messages, &entry) else {
            return;
        };
        if !self.holds_read_content() && !self.headed {
            let chat = self.chat.as_ref().expect("it was found in a chat");
            self.heading = Heading::stored(s, chat, &held.id.message, held.part);
            self.headed = true;
        }
        self.told = Some(messages.version());
        self.place = Position::of(messages, &entry).unwrap_or_default();
        self.id = held.id;
        self.part = held.part.clone();
        self.runs = held.runs;
        self.ran |= held.runs;
        self.call = CallRef::Entry(entry);
        self.seeking = None;
        self.tried_again = false;
    }

    /// The step was written again without the call. It stays as it was, and
    /// doesn't run any more.
    fn loses(&mut self) -> bool {
        let is_new = !self.tried_again;
        self.tried_again = true;
        self.runs = false;
        self.ran = false;
        self.seeking = None;
        is_new
    }
}

/// Finds the open call in what is held of its chat now, and notes how it is
/// there, so that the dialog still has it when the chat hasn't. A call that
/// isn't there is looked for. Returns whether the dialog changed beyond what a
/// draw reads from the chat itself.
pub(crate) fn follow(s: &mut App, which: impl Which) -> bool {
    let Some(Dialog::Call(opened)) = crate::shown::Shown::peek(&s.windows.get(which).dialog) else {
        return false;
    };
    let (Some(chat), Some(messages)) = (opened.chat.clone(), opened.told(&s.data)) else {
        return false;
    };
    if closed_to_apps(&s.data, &chat) || s.data.chat_refused(&chat) {
        return false;
    }
    if let Some(entry) = rules::find(messages, &opened.call) {
        let held = opened.holds_read_content() && opened.seeking.is_none() && !opened.tried_again;
        if held && opened.told == Some(messages.version()) {
            return false;
        }
        let entry = entry.to_owned();
        let dialog = &mut s.windows.get_mut(which).dialog;
        // Taken out so that it can read the rest of the app meanwhile.
        let Some(Dialog::Call(mut opened)) = crate::shown::Shown::quiet(dialog).take() else {
            return false;
        };
        opened.finds(s, entry);
        *crate::shown::Shown::quiet(&mut s.windows.get_mut(which).dialog) =
            Some(Dialog::Call(opened));
        return !held;
    }
    let step = seek(s, opened, messages, &chat);
    fn quiet(s: &mut App, which: impl Which) -> &mut Opened {
        match crate::shown::Shown::quiet(&mut s.windows.get_mut(which).dialog) {
            Some(Dialog::Call(opened)) => opened,
            _ => unreachable!("the call is open"),
        }
    }
    match step {
        Sought::Same => false,
        Sought::TriedAgain => quiet(s, which).loses(),
        Sought::Step(step) => {
            let changed = matches!(step, SeekStep::Gone);
            let opened = quiet(s, which);
            let seeking = opened.seeking.get_or_insert(Seeking::new(None));
            seeking.step = step;
            s.wake_for_poll();
            changed
        }
        Sought::Around(entry) => {
            let opened = quiet(s, which);
            opened.around = Some(entry);
            let seeking = opened.seeking.get_or_insert(Seeking::new(None));
            seeking.step = SeekStep::Look;
            s.wake_for_poll();
            false
        }
        Sought::Next => {
            let opened = quiet(s, which);
            let seeking = opened.seeking.get_or_insert(Seeking::new(None));
            seeking.tried += 1;
            seeking.step = SeekStep::Look;
            s.wake_for_poll();
            false
        }
        Sought::Go(goal) => {
            let live = crate::shown::Shown::peek(&s.live).as_ref();
            let id = live.map(|live| live.find_in_chat_list(&mut s.data, &chat, goal));
            if let Some(id) = id {
                let opened = quiet(s, which);
                let seeking = opened.seeking.get_or_insert(Seeking::new(None));
                seeking.step = SeekStep::Going(id);
            }
            false
        }
    }
}

/// Where in its chat a call can be looked for, one after the other. A key that
/// the chat has no call of can be the bare id the model gave the call, and then
/// the message it is in leads there, where that is known.
fn goals(call: &CallRef) -> Vec<Goal> {
    match call {
        CallRef::Entry(entry) => vec![Goal::Entry(entry.clone())],
        CallRef::Key { key, message } => {
            let message = message.clone().map(Goal::Message);
            [Goal::Call(key.clone())]
                .into_iter()
                .chain(message)
                .collect()
        }
    }
}

/// What to do about a call that isn't in the part of the chat that is read.
enum Sought {
    /// Nothing before something else arrives.
    Same,
    TriedAgain,
    Step(SeekStep),
    /// Read around this entry from now on.
    Around(String),
    Go(Goal),
    /// It isn't where it was looked for.
    Next,
}

fn seek(s: &App, opened: &Opened, messages: &Messages, chat: &ChatKey) -> Sought {
    if opened.tried_again || messages.above() == Edge::Unknown {
        return Sought::Same;
    }
    let looks = SeekStep::Look;
    let step = opened.seeking.as_ref().map_or(&looks, |it| &it.step);
    if let CallRef::Entry(entry) = &opened.call {
        // The list knows it under that name, taken back or as something else
        // than a call.
        match s.data.entry_kind(chat, entry) {
            Some(None) => return Sought::TriedAgain,
            Some(Some(kind)) if kind != Kind::Call => return Sought::TriedAgain,
            Some(_) if opened.around.as_deref() != Some(entry) => {
                return Sought::Around(entry.clone());
            }
            _ => {}
        }
    }
    if !opened.holds_read_content() && s.data.holds_all_of(chat) {
        return match step {
            SeekStep::Gone => Sought::Same,
            _ => Sought::Step(SeekStep::Gone),
        };
    }
    let tried = opened.seeking.as_ref().map_or(0, |it| it.tried);
    let goal = goals(&opened.call).into_iter().nth(tried);
    // It is nowhere the chat could go to. A call that was open is no longer
    // part of its step. One that only a key names can still stand further up,
    // if the key is a bare id.
    let not_there = || match &opened.call {
        CallRef::Entry(_) if opened.holds_read_content() => Sought::TriedAgain,
        CallRef::Entry(_) => Sought::Step(SeekStep::Gone),
        CallRef::Key { .. } => Sought::Step(SeekStep::Back(None)),
    };
    match step {
        SeekStep::Gone => Sought::Same,
        SeekStep::Look => goal.map_or_else(not_there, Sought::Go),
        SeekStep::Failed(at) if *at == s.data.chat_list_revision(chat) => Sought::Same,
        SeekStep::Failed(_) => Sought::Step(SeekStep::Look),
        SeekStep::Going(id) => match s.data.chat_list_found(chat) {
            // Somebody else went elsewhere in this chat meanwhile.
            Some((last, _)) if last > *id => Sought::Step(SeekStep::Look),
            Some((last, found)) if last == *id => match found {
                Found::Here(entry) if opened.around.as_ref() != Some(entry) => {
                    Sought::Around(entry.clone())
                }
                Found::Here(_) | Found::Gone => Sought::Next,
                Found::Failed(_) => Sought::Step(SeekStep::Failed(s.data.chat_list_revision(chat))),
            },
            _ => Sought::Same,
        },
        SeekStep::Back(top) => {
            // More than an app holds of a chat may stand between the end and
            // the place the search has come to. It goes on from there.
            if let Some(top) = top.as_ref().filter(|top| !messages.has(top)) {
                return Sought::Around(top.clone());
            }
            let since = opened.seeking.as_ref().and_then(|it| it.since_ms);
            match shells::seek(messages, since) {
                shells::Seek::Wait => Sought::Same,
                shells::Seek::Gone => Sought::Step(SeekStep::Gone),
                shells::Seek::ReadOlder => {
                    let first = first_entry(messages);
                    match first == *top {
                        true => Sought::Same,
                        false => Sought::Step(SeekStep::Back(first)),
                    }
                }
            }
        }
    }
}

fn first_entry(messages: &Messages) -> Option<String> {
    let first = messages.all().first()?;
    let (first, _) = messages.entries_of(&first.message_id)?;
    Some(first.to_owned())
}

/// Says which part of its chat every open call reads, in every window and also
/// under another dialog, and which entries it has in sight: the call and the
/// ones before and after it. Whoever says nothing in a poll isn't read for any
/// more.
pub(crate) fn say_what_is_read(s: &App, screens: &mut ChatScreens) {
    use crate::shown::Shown;
    for window in s.windows.ids() {
        let state = s.windows.get(window);
        let covered = Shown::peek(&state.covered_dialogs).iter();
        let dialogs = covered.map(|(dialog, _)| dialog);
        let dialogs = dialogs.chain(Shown::peek(&state.dialog));
        for (depth, dialog) in dialogs.enumerate() {
            let Dialog::Call(opened) = dialog else {
                continue;
            };
            let Some(chat) = &opened.chat else {
                continue;
            };
            if let Some(Subject::Quick(quick)) = &opened.subject {
                let quick = &quick.chat;
                screens.quick(quick, quick_chat_link(s, quick));
            }
            let place = SpotPlace::Dialog(depth);
            let around = opened.around.clone();
            screens.reads(
                Spot { window, place },
                chat.clone(),
                around,
                opened.sees(&s.data),
                false,
            );
        }
    }
}

impl Opened {
    /// The first and the last entry in sight.
    fn sees(&self, data: &Data) -> Option<(String, String)> {
        let messages = self.told(data)?;
        if let Some(Seeking {
            step: SeekStep::Back(Some(top)),
            ..
        }) = &self.seeking
        {
            return Some((top.clone(), top.clone()));
        }
        let entry = self.pending_step.as_ref().map(|step| step.entry.as_str());
        let entry = entry.or(self.entry())?;
        let place = Position::of(messages, entry);
        let place = place.as_ref().unwrap_or(&self.place);
        let there = |entry: &&String| messages.has(entry);
        let before = place.before.as_ref().filter(there).map(String::as_str);
        let after = place.after.as_ref().filter(there).map(String::as_str);
        let own = messages.has(entry).then_some(entry);
        let first = before.or(own).or(after)?;
        let last = after.or(own).or(before)?;
        Some((first.to_owned(), last.to_owned()))
    }
}

fn step(s: &mut App, tx: &mut Tx, after: bool) {
    let which = tx.window_key();
    let Some(Dialog::Call(opened)) = &*s.windows.get(which).dialog else {
        return;
    };
    let position = opened.position(s);
    let Some(entry) = (if after {
        position.after
    } else {
        position.before
    }) else {
        return;
    };
    let (Some(chat), Some(messages)) = (opened.chat.clone(), opened.messages(s)) else {
        return;
    };
    let Some(Held { id, part, runs, .. }) = Held::of(messages, &entry) else {
        return;
    };
    let part = part.clone();
    let heading = Heading::stored(s, &chat, &id.message, &part);
    let nearby: Vec<String> = messages
        .neighbours(&entry)
        .near
        .into_iter()
        .map(str::to_owned)
        .collect();
    let offline = opened.reads.offline;
    let (at, zone) = (now(s), s.zone());
    let promoted = active_mut(s, which).and_then(|opened| {
        let index = opened.ahead.iter().position(|(key, _)| *key == entry)?;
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
        Reads::prepare(s, &chat, &entry, (&id, &part))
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
    let ready = reads.ready_to_draw(&chat, (&id, &part, runs), at, zone);
    opened.visit = (!offline).then(|| {
        crate::source::call_dialog::Visit::new(tx.clock(), "step", ready && refresh.is_none())
    });
    let step = Step {
        entry,
        id,
        part,
        runs,
        heading,
        reads,
        refresh: false,
    };
    if ready {
        opened.pending_step = refresh.map(|reads| Step {
            entry: step.entry.clone(),
            id: step.id.clone(),
            part: step.part.clone(),
            runs: step.runs,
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
            entry,
            id,
            part,
            runs,
            heading,
            mut reads,
            ..
        } = step;
        reads.keep_context_from(&mut self.reads);
        let same = self.entry() == Some(entry.as_str());
        if same && reads.shell.is_none() {
            // A fresh read of the same call goes on following its command.
            reads.shell = self.reads.shell.take();
        }
        self.reads = reads;
        if same {
            return;
        }
        self.call = CallRef::Entry(entry);
        self.id = id;
        self.runs = runs;
        self.ran = runs;
        self.told = None;
        self.seeking = None;
        self.tried_again = false;
        self.headed = true;
        *self.page_shell.get_mut() = None;
        self.part = part;
        self.heading = heading;
        self.files.clear();
        self.file_open.clear();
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
