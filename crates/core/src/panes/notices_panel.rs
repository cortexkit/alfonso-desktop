//! The notices panel’s rows, words and responses to the person’s input.
//!
//! Notices are kept by Prefrontal, the module that runs the Alfonsos' work.
//! It gives them their order, and for some kinds of system notice it sends a
//! label: its own words for that kind, which read better than the kind's key.
//! A row leads with its sender's creature, the small drawn figure each
//! Alfonso has, where the sender has one.

use crate::clock::Zone;
use std::collections::HashSet;

use crate::gate::Operation;
use crate::model::{clock, day};
use crate::panes::empty::{Empty, Quiet};
use crate::wire::user_notices::{Action, Attachment, For, Mute, Notice, Notices, Severity, State};

/// The Notices panel's width in points, when the window has room for it.
pub const WIDTH: f32 = 546.;
/// The panel's width in a window `window` points wide that keeps `inset`
/// points clear at each side: its full width, or all the room there is in a
/// narrower window, as the Approvals panel in the title bar narrows.
pub fn width_in(window: f32, inset: f32) -> f32 {
    WIDTH.min((window - 2. * inset).max(0.))
}
/// The tallest the panel may draw, at most 82% of the window or 240 points.
pub fn max_height(window: f32) -> f32 {
    (window * 0.82).max(240.)
}

/// The title of the panel and its button.
pub const TITLE: &str = "Notices";
/// The panel's heading.
pub const CAPTION: &str = "NOTICES";
/// The filter that shows every notice held.
pub const ALL: &str = "All";
/// The filter that shows only notices the person hasn't read.
pub const UNREAD: &str = "Unread";
/// The control that reads every unread notice not covered by a mute.
pub const MARK_ALL: &str = "Mark all read";
/// What the Mark all read button and its confirmation say aloud.
pub const MARK_ALL_SPOKEN: &str = "Mark all notices read";
/// The control that asks for another page of notices.
pub const OLDER: &str = "Show older notices";
/// The row control that marks one notice read.
pub const MARK_READ: &str = "Mark read";
/// The row control that puts a notice away.
pub const DISMISS: &str = "Dismiss";
/// The row control that offers the notice's mutes.
pub const MUTE: &str = "Mute";
/// The foot's control that ends a mute.
pub const UNMUTE: &str = "Unmute";
/// The row control that shows the chat message a notice came from.
pub const OPEN_CHAT: &str = "Open in chat";
const TODAY: &str = "TODAY";

/// The heading above notices last changed on this day or before it.
pub fn heading(notice: &Notice, today: &str, zone: Zone) -> &'static str {
    if day(notice.updated_ms.max(notice.created_ms), zone) == today {
        TODAY
    } else {
        "EARLIER"
    }
}

/// A heading just when the group of notices changes, followed by its row.
pub fn rows<'a>(
    shown: &'a [Notice],
    today: &str,
    zone: Zone,
) -> impl Iterator<Item = (Option<&'static str>, &'a Notice)> {
    let mut last = None;
    shown.iter().map(move |notice| {
        let here = heading(notice, today, zone);
        let starts = (last != Some(here)).then_some(here);
        last = Some(here);
        (starts, notice)
    })
}

/// The words in place of a list that is empty or hasn't been read yet. The
/// unread notices alone keep one line: read ones may still be there.
pub fn empty_words(read: bool, empty: bool, unread_only: bool) -> Option<Quiet> {
    match (read, empty, unread_only) {
        (false, _, _) => Some(Quiet::Line("Reading your notices\u{2026}")),
        (true, true, true) => Some(Quiet::Line("Nothing unread.")),
        (true, true, false) => Some(Quiet::Empty(Empty::new(
            "No notices",
            "Messages your Fonsos send you show here.",
            "No notices.",
        ))),
        _ => None,
    }
}

/// The service's unread count can include notices outside the panel's loaded pages.
pub fn mark_all_shown(service_unread: bool, notices: &Notices) -> bool {
    service_unread || notices.has_unread(true)
}

/// While looking for older unread notices, keep saying that notices are being read.
pub fn unread_search_words(searching: bool) -> Option<Quiet> {
    if searching {
        empty_words(false, true, true)
    } else {
        None
    }
}

/// The mark beside a notice that hasn't been read, and the weight of its title.
pub fn unread(notice: &Notice) -> bool {
    notice.state == State::Unread
}

/// Whether the unread mark and tag draw attention to an urgent notice.
pub fn urgent(notice: &Notice) -> bool {
    notice.severity == Severity::Urgent
}

/// A tag's tone and the words it carries.
pub enum Tag {
    /// An urgent notice.
    Urgent(&'static str),
    /// A resolution, with its reason when one was given.
    Resolved(String),
    /// A mute or a limit on how many notices could be sent.
    Quiet(&'static str),
}

/// Tags below the text, in the order the row draws them.
pub fn tags(notice: &Notice) -> Vec<Tag> {
    let mut tags = Vec::new();
    if urgent(notice) {
        tags.push(Tag::Urgent("Urgent"));
    }
    if notice.state == State::Resolved {
        // A resolution is a plain paragraph, even when the sender used
        // Markdown or appended blank lines.
        let words = match notice
            .resolution
            .as_deref()
            .map(|reason| spaced(&markdown_words(reason, false, false)))
        {
            Some(why) if !why.is_empty() => format!("Resolved \u{b7} {why}"),
            _ => "Resolved".into(),
        };
        tags.push(Tag::Resolved(words));
    }
    if notice.muted {
        tags.push(Tag::Quiet("Muted"));
    }
    if notice.rate_limited != "none" {
        let words = if notice.rate_limited == "daily" {
            "Too many notices from this sender today"
        } else {
            "Too many urgent notices from this sender this hour"
        };
        tags.push(Tag::Quiet(words));
    }
    tags
}

/// The sender's kind, as the second part of the sender line prints it.
pub fn kind_line(notice: &Notice) -> Option<String> {
    notice.label.as_ref().map(|label| format!("\u{b7} {label}"))
}

/// The row's spoken label names its sender, title, and whether it is unread.
pub fn row_label(notice: &Notice) -> String {
    format!(
        "{}{}: {}",
        if unread(notice) { "Unread, " } else { "" },
        from_line(notice),
        notice.title
    )
}

/// The sender mark when the row has no creature to show.
pub enum SenderMark {
    /// A gear for a notice from the system.
    System,
    /// The first two characters of the sender's name.
    Initials(String),
}

/// The mark the row uses when it cannot draw the sender's creature.
pub fn sender_mark(notice: &Notice) -> SenderMark {
    if notice.sender.kind == "system" {
        SenderMark::System
    } else {
        SenderMark::Initials(notice.sender.name.chars().take(2).collect())
    }
}

/// The count in a closed row with attachments, with its singular or plural name.
pub fn attachment_count(notice: &Notice, open: bool) -> Option<String> {
    let count = notice.attachments.len();
    (!open && count != 0)
        .then(|| format!("{count} attachment{}", if count == 1 { "" } else { "s" }))
}

/// Whether the notice came from a message an Alfonso sent with `say`, so its
/// row offers to show that message in the Alfonso's chat.
pub fn opens_chat(notice: &Notice) -> bool {
    notice.message.is_some()
}

/// Whether the body is Markdown, drawn formatted as the chat draws the same
/// words. A notice that came from `say` carries the message's own text,
/// which is Markdown; Prefrontal's other notices have plain bodies.
pub fn body_is_markdown(notice: &Notice) -> bool {
    notice.message.is_some()
}

/// Whether the body is the title's own words carried on, so the row shows
/// them once. A notice an Alfonso sent with `say` carries its text twice:
/// whole as the body, and as the title, cut to a fixed length (often in the
/// middle of a word). Drawing both repeats the start of the message.
///
/// Such a body is Markdown, and the title may be cut from its source with the
/// marks (`**`, a list item's `-`) still in it, or from the words as they
/// read, with none. So only letters and digits are compared, and the title
/// must start the body either as its source or as its drawn words. A plain
/// body is drawn as it is, marks and all, so it is compared word for word.
/// Either way, runs of spaces and line breaks count as one space, since a
/// title made from several lines may join them either way.
pub fn title_repeats_body(notice: &Notice) -> bool {
    let title = notice.title.trim().trim_end_matches('\u{2026}');
    let Some(body) = notice.body.as_deref() else {
        return false;
    };
    if !body_is_markdown(notice) {
        let title = spaced(title);
        return !title.is_empty() && spaced(body).starts_with(&title);
    }
    let title = letters(title);
    !title.is_empty()
        && (letters(body).starts_with(&title)
            || letters(&markdown_words(body, false, false)).starts_with(&title))
}

/// The letters and digits of `text`, in order, with everything else left out.
fn letters(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).collect()
}

/// A closed row's preview of a Markdown body: its words as one plain
/// paragraph, as they read once drawn. A list item keeps the bullet or number
/// the drawing gives it, so items don't run into each other.
pub fn preview_words(body: &str) -> String {
    spaced(&markdown_words(body, true, false))
}

/// [`preview_words`] of a message that a Fonso said, whose display tags the chat
/// draws as cards and badges: here only their words can stand.
pub fn said_preview(body: &str) -> String {
    let words = super::reply_text::without_tags(body);
    preview_words(words.as_deref().unwrap_or(body))
}

/// A question or form can have more than one line even without its Markdown.
pub fn words_with_lines(body: &str) -> String {
    let mut words = markdown_words(body, true, true);
    words.truncate(words.trim_end().len());
    words
}

/// `text` with each run of white space made one space, and none at its ends.
fn spaced(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The words of Markdown `source` as they read once it is drawn: its text and
/// code, without the marks around them, and a space where a block such as a
/// paragraph or a list item ends. With `bullets`, each list item starts with
/// "• ", or its number in a numbered list.
fn markdown_words(source: &str, bullets: bool, keep_lines: bool) -> String {
    use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
    let options =
        Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS;
    let mut words = String::new();
    let line = if keep_lines { '\n' } else { ' ' };
    // The next number of each open list, innermost last; `None` for a
    // bulleted list.
    let mut lists: Vec<Option<u64>> = Vec::new();
    for event in Parser::new_ext(source, options) {
        match event {
            Event::Start(Tag::List(first)) => lists.push(first),
            Event::End(TagEnd::List(_)) => {
                lists.pop();
                if !keep_lines || !words.ends_with(line) {
                    words.push(line);
                }
            }
            Event::Start(Tag::Item) if bullets => match lists.last_mut() {
                Some(Some(next)) => {
                    words.push_str(&format!("{next}. "));
                    *next += 1;
                }
                _ => words.push_str("\u{2022} "),
            },
            Event::Text(text) | Event::Code(text) => words.push_str(&text),
            Event::SoftBreak | Event::HardBreak => words.push(line),
            // Inline marks end inside a line; anything else ends a block.
            Event::End(
                TagEnd::Emphasis
                | TagEnd::Strong
                | TagEnd::Strikethrough
                | TagEnd::Superscript
                | TagEnd::Subscript
                | TagEnd::Link
                | TagEnd::Image,
            ) => {}
            Event::End(TagEnd::Paragraph) if keep_lines => words.push_str("\n\n"),
            Event::End(_) if !keep_lines || !words.ends_with(line) => words.push(line),
            _ => {}
        }
    }
    words
}

/// The fold control for a body that can run past its preview.
pub fn fold_words(body: &str, open: bool) -> Option<&'static str> {
    long_body(body).then_some(fold_label(open))
}

/// Words for both a fold predicted by the body and one found by layout.
pub fn fold_label(open: bool) -> &'static str {
    if open { "Show less" } else { "Show all" }
}

/// How many mutes are in force, as the panel's foot says it.
pub fn mute_count(count: usize) -> String {
    match count {
        0 => "No notices are muted".into(),
        1 => "1 mute in force".into(),
        n => format!("{n} mutes in force"),
    }
}

/// The foot's control for showing or hiding the mutes in force.
pub fn mutes_control(shown: bool) -> &'static str {
    if shown { "Hide mutes" } else { "Show mutes" }
}

/// The exact operation a press must authorize to act on a notice or a mute.
pub fn operation(action: &Action) -> Operation {
    Operation {
        kind: match action {
            Action::Read(_) => "notice.read",
            Action::Dismiss(_) => "notice.dismiss",
            Action::Mute { .. } => "notice.mute",
            Action::Unmute(_) => "notice.unmute",
        },
        target: match action {
            Action::Read(id) | Action::Dismiss(id) => id.to_string(),
            Action::Mute { notice, .. } => notice.to_string(),
            Action::Unmute(id) => format!("mute {id}"),
        },
        choice: format!("{action:?}"),
    }
}

/// One press covers the bulk mark and its older-service fallback, at this cutoff only.
pub fn read_all_operation(through_ms: i64) -> Operation {
    Operation {
        kind: "notice.read_all",
        target: String::new(),
        choice: through_ms.to_string(),
    }
}

/// The next row, starting at the first and never stepping past either end.
pub fn step(shown: &[Notice], cursor: Option<u64>, by: isize) -> Option<usize> {
    step_from_index(
        shown.len(),
        cursor.and_then(|id| shown.iter().position(|n| n.id == id)),
        by,
    )
}

pub(super) fn step_from_index(count: usize, at: Option<usize>, by: isize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    Some(match at {
        Some(at) => at.saturating_add_signed(by).min(last),
        None => 0,
    })
}

/// Whether reaching this row asks for the next older page.
pub fn wants_older(at: usize, count: usize) -> bool {
    at + 5 >= count
}

/// The attachment reached by Tab, wrapping within the open notice.
pub fn step_attachment(count: usize, at: Option<usize>, backwards: bool) -> Option<usize> {
    (count != 0).then(|| match (at, backwards) {
        (Some(at), true) => (at + count - 1) % count,
        (None, true) => count - 1,
        (Some(at), false) => (at + 1) % count,
        (None, false) => 0,
    })
}

/// What a panel control asks to do, whether reached by key or by pointer.
pub enum Input {
    /// Move to the next or previous notice.
    Step(isize),
    /// Move to the next or previous attachment on the open, reached notice.
    Tab {
        /// Whether Shift was held.
        backwards: bool,
    },
    /// Close the offered mutes first, otherwise close the panel.
    Escape,
    /// Open the reached attachment, or open or close the reached notice.
    Enter,
    /// Open the reached notice's first attachment.
    FirstAttachment,
    /// Open or close the named notice, as a press on its row or fold does.
    Toggle(u64),
    /// Open the named attachment.
    Attachment(u64, usize),
    /// Mark the named notice (or the reached notice) read, if unread.
    Read(Option<u64>),
    /// Dismiss the named notice, or the reached notice.
    Dismiss(Option<u64>),
    /// Offer mutes for the named notice, or the reached notice.
    Mutes(Option<u64>),
    /// Show the chat message the named notice, or the reached notice, came
    /// from, if it came from one.
    OpenChat(Option<u64>),
    /// Take the mute that was offered.
    ChooseMute(Action),
    /// End a mute in force.
    Unmute(u64),
    /// Mark every unread notice up through the timestamp shown at the press.
    ReadAll(i64),
    /// Show all notices or only unread ones.
    Filter {
        /// Whether the person picked Unread instead of All.
        unread_only: bool,
    },
    /// Show or hide the mutes in force.
    ToggleMutes,
    /// Ask for the next older page.
    Older,
}

/// A key in the panel, using the lower-case name shared by the front ends.
pub fn key(name: &str, shift: bool) -> Option<Input> {
    Some(match name {
        "down" | "j" => Input::Step(1),
        "up" | "k" => Input::Step(-1),
        "tab" => Input::Tab { backwards: shift },
        "escape" => Input::Escape,
        "enter" => Input::Enter,
        "o" => Input::FirstAttachment,
        "r" => Input::Read(None),
        "d" => Input::Dismiss(None),
        "m" => Input::Mutes(None),
        "c" => Input::OpenChat(None),
        _ => return None,
    })
}

/// The panel's filter, reached row, open text and mutes for this showing.
#[derive(Default)]
pub struct Panel {
    /// The notice the keyboard reached.
    pub cursor: Option<u64>,
    /// The attachment the keyboard reached within that notice.
    pub attachment: Option<usize>,
    /// Whether the list shows only unread notices.
    pub unread_only: bool,
    /// Notices whose whole text shows.
    pub open: HashSet<u64>,
    /// Notices opened under the present filter. Opening one marks it read,
    /// and it must not leave the unread ones from under the person's eyes.
    pub kept: HashSet<u64>,
    /// The notice whose mutes are offered.
    pub menu_for: Option<u64>,
    /// Whether the mutes in force are shown.
    pub show_mutes: bool,
}

/// What the front end must do after applying a control to the panel.
#[derive(Default)]
pub struct Response {
    /// A key only counts as handled if the panel had somewhere to take it.
    pub handled: bool,
    /// The list should bring the reached row into sight.
    pub reveal: bool,
    /// The panel asks to close.
    pub close: bool,
    /// The panel asks for another page.
    pub older: bool,
    /// The actions the same press sends, if the gate allows them.
    pub actions: Vec<Action>,
    /// The cutoff of a bulk mark, if the button still names the current list.
    pub read_all: Option<i64>,
    /// The attachment to open. Its read is only sent if the app opens it.
    pub attachment: Option<(Attachment, Option<Action>)>,
    /// The notice whose chat message to show. Showing it sends nothing, so
    /// it reads nothing either.
    pub chat: Option<Notice>,
}

impl Panel {
    /// Starts a showing of the panel, with a named notice open if given one.
    pub fn new(at: Option<u64>) -> Self {
        Self {
            cursor: at,
            open: at.into_iter().collect(),
            ..Self::default()
        }
    }

    /// Notices that pass the filter, in the order Prefrontal gave them.
    pub fn shown(&self, notices: &Notices) -> Vec<Notice> {
        notices
            .list()
            .into_iter()
            .filter(|notice| !self.unread_only || unread(notice) || self.kept.contains(&notice.id))
            .collect()
    }

    /// Applies a control and returns its effects; does no reading or sending.
    pub fn apply(&mut self, input: Input, notices: &Notices) -> Response {
        let mut response = Response {
            handled: true,
            ..Response::default()
        };
        let shown = self.shown(notices);
        let find = |id: Option<u64>| id.and_then(|id| shown.iter().find(|n| n.id == id));
        let reached = find(self.cursor);
        let toggle = |panel: &mut Self, notice: &Notice| {
            panel.cursor = Some(notice.id);
            panel.attachment = None;
            if panel.open.remove(&notice.id) {
                None
            } else {
                panel.open.insert(notice.id);
                panel.kept.insert(notice.id);
                read_action(notice)
            }
        };
        let attach = |notice: &Notice, at| {
            notice
                .attachments
                .get(at)
                .cloned()
                .map(|attachment| (attachment, read_action(notice)))
        };
        match input {
            Input::Step(by) => {
                if let Some(at) = step(&shown, self.cursor, by) {
                    self.cursor = Some(shown[at].id);
                    self.attachment = None;
                    response.reveal = true;
                    response.older = wants_older(at, shown.len());
                }
            }
            Input::Tab { backwards } => {
                let at = reached
                    .filter(|notice| self.open.contains(&notice.id))
                    .and_then(|notice| {
                        step_attachment(notice.attachments.len(), self.attachment, backwards)
                    });
                if at.is_some() {
                    self.attachment = at;
                } else {
                    response.handled = false;
                }
            }
            Input::Escape => response.close = self.menu_for.take().is_none(),
            Input::Enter => {
                if let Some(notice) = reached {
                    if let Some(at) = self.attachment.filter(|_| self.open.contains(&notice.id)) {
                        response.attachment = attach(notice, at);
                    } else {
                        response.actions.extend(toggle(self, notice));
                    }
                }
            }
            Input::FirstAttachment => {
                response.attachment = reached.and_then(|notice| attach(notice, 0))
            }
            Input::Toggle(id) => {
                if let Some(notice) = find(Some(id)) {
                    response.actions.extend(toggle(self, notice));
                }
            }
            Input::Attachment(id, at) => {
                response.attachment = find(Some(id)).and_then(|notice| attach(notice, at))
            }
            Input::Read(id) => response
                .actions
                .extend(find(id.or(self.cursor)).and_then(read_action)),
            Input::Dismiss(id) => response
                .actions
                .extend(find(id.or(self.cursor)).map(|n| Action::Dismiss(n.id))),
            Input::Mutes(id) => {
                if let Some(notice) = find(id.or(self.cursor)) {
                    self.menu_for = (self.menu_for != Some(notice.id)).then_some(notice.id);
                }
            }
            Input::OpenChat(id) => {
                response.chat = find(id.or(self.cursor))
                    .filter(|notice| opens_chat(notice))
                    .cloned()
            }
            Input::ChooseMute(action) => {
                self.menu_for = None;
                response.actions.push(action);
            }
            Input::Unmute(id) => response.actions.push(Action::Unmute(id)),
            Input::ReadAll(through) => {
                response.read_all = (Some(through) == notices.newest_update()).then_some(through);
            }
            Input::Filter { unread_only } => {
                self.unread_only = unread_only;
                self.kept.clear();
                self.attachment = None;
            }
            Input::ToggleMutes => self.show_mutes = !self.show_mutes,
            Input::Older => response.older = true,
        }
        response
    }
}

fn read_action(notice: &Notice) -> Option<Action> {
    unread(notice).then_some(Action::Read(notice.id))
}

/// When `notice` was last changed, as its row says it: the time today, the
/// date before.
pub fn when(notice: &Notice, today: &str, zone: Zone) -> String {
    if heading(notice, today, zone) == TODAY {
        clock(notice.updated_ms.max(notice.created_ms), zone)
    } else {
        day(notice.updated_ms.max(notice.created_ms), zone)
    }
}

/// What a mute covers, as the person reads it.
pub fn mute_words(mute: &Mute, zone: Zone) -> String {
    // Prefrontal's words for a system kind read better than its key's prefix.
    let what = match mute.label.as_ref().or(mute.prefix.as_ref()) {
        Some(kind) => format!("\u{201c}{kind}\u{201d} notices"),
        None => "everything".into(),
    };
    let until = match mute.until_ms {
        Some(ms) => format!("until {} {}", day(ms, zone), clock(ms, zone)),
        None => "until you unmute it".into(),
    };
    format!("{} \u{b7} {what}, {until}", mute.sender.name)
}

/// Who a notice is from, as its row names it: the sender, and for a system
/// notice of a kind Prefrontal has words for, those words after it.
pub fn from_line(notice: &Notice) -> String {
    match &notice.label {
        Some(label) => format!("{} \u{b7} {label}", notice.sender.name),
        None => notice.sender.name.clone(),
    }
}

/// The mutes offered for `notice`: its sender, when an agent sent it, and its
/// kind, when it has one, each for a day, a week or for good.
pub fn mute_choices(notice: &Notice) -> Vec<(String, Action)> {
    let lengths = [
        (For::Day, "for a day"),
        (For::Week, "for a week"),
        (For::Good, "until I unmute"),
    ];
    let mut choices = Vec::new();
    if notice.sender.kind != "system" {
        for (length, words) in lengths {
            choices.push((
                format!("Mute {} {words}", notice.sender.name),
                Action::Mute {
                    notice: notice.id,
                    kind: false,
                    length,
                },
            ));
        }
    }
    if let Some(kind) = notice.kind_words() {
        for (length, words) in lengths {
            choices.push((
                format!(
                    "Mute \u{201c}{kind}\u{201d} notices from {} {words}",
                    notice.sender.name
                ),
                Action::Mute {
                    notice: notice.id,
                    kind: true,
                    length,
                },
            ));
        }
    }
    choices
}

/// The mark beside an attachment’s words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttachmentGlyph {
    /// A file on this computer.
    File,
    /// A web address.
    Link,
    /// A saved artifact.
    FileText,
}

/// An attachment’s glyph, title, and detail line.
pub fn attachment_words(attachment: &Attachment) -> (AttachmentGlyph, String, String) {
    let (icon, title, fallback, detail) = match attachment {
        Attachment::Path { path, title, .. } => {
            let (folder, name) = path.rsplit_once(['/', '\\']).unwrap_or(("", path));
            let detail = if folder.chars().count() > 48 {
                let tail: String = folder.chars().rev().take(48).collect();
                format!("\u{2026}{}", tail.chars().rev().collect::<String>())
            } else {
                folder.to_string()
            };
            (AttachmentGlyph::File, title, name.to_string(), detail)
        }
        Attachment::Url { url, title, .. } => {
            let address = url.split_once("://").map_or(url.as_str(), |(_, rest)| rest);
            let end = address.find(['/', '?', '#']).unwrap_or(address.len());
            let host = address[..end].rsplit('@').next().unwrap_or_default();
            let path = address[end..].split(['?', '#']).next().unwrap_or_default();
            (
                AttachmentGlyph::Link,
                title,
                host.to_string(),
                format!("{host}{path}"),
            )
        }
        Attachment::Artifact { id, title, .. } => (
            AttachmentGlyph::FileText,
            title,
            "Artifact".into(),
            id.clone(),
        ),
    };
    let title = title
        .as_ref()
        .filter(|title| !title.trim().is_empty())
        .cloned()
        .unwrap_or(fallback);
    (icon, title, detail)
}

/// Whether to offer a fold before the panel knows how many lines the body needs.
pub fn long_body(body: &str) -> bool {
    body.contains('\n') || body.chars().count() > 110
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::snapshot::Update;
    use crate::wire::user_notices::{FirstPage, Page, SaidIn, Sender};

    #[test]
    fn notice_fold_guess_and_measured_fold_share_the_same_labels() {
        assert_eq!(fold_words("x\nx", false), Some("Show all"));
        assert_eq!(fold_words(&"x".repeat(111), true), Some("Show less"));
        assert_eq!(fold_words(&"x".repeat(110), false), None);
        assert_eq!(fold_label(false), "Show all");
        assert_eq!(fold_label(true), "Show less");
    }

    #[test]
    fn no_notices_is_empty_but_reading_and_nothing_unread_keep_one_line() {
        assert_eq!(
            empty_words(false, true, false),
            Some(Quiet::Line("Reading your notices…"))
        );
        assert_eq!(
            empty_words(true, true, true),
            Some(Quiet::Line("Nothing unread."))
        );
        assert_eq!(
            empty_words(true, true, false),
            Some(Quiet::Empty(Empty::new(
                "No notices",
                "Messages your Fonsos send you show here.",
                "No notices.",
            )))
        );
        assert_eq!(empty_words(true, false, false), None);
    }

    #[test]
    fn opening_or_reading_marks_only_an_unread_notice_read() {
        let unread = notice("agent", "report", None);
        let mut read = unread.clone();
        read.id = 2;
        read.state = State::Read;
        let mut held = Notices::default();
        held.apply(Update::All {
            rows: vec![FirstPage(Page {
                notices: vec![unread, read],
                ..Page::default()
            })],
            at: None,
        });
        let mut panel = Panel::default();
        panel.apply(Input::Step(1), &held);
        assert_eq!(panel.apply(Input::Enter, &held).actions, [Action::Read(1)]);
        assert!(panel.open.contains(&1));
        assert!(panel.apply(Input::Enter, &held).actions.is_empty());
        assert!(!panel.open.contains(&1));
        panel.apply(Input::Step(1), &held);
        assert!(
            panel.apply(Input::Enter, &held).actions.is_empty(),
            "opening a read notice does not mark it read again"
        );
        assert!(panel.open.contains(&2));
        assert!(panel.apply(Input::Read(None), &held).actions.is_empty());
    }

    #[test]
    fn a_notice_opened_among_the_unread_ones_stays_until_the_filter_changes() {
        let first = notice("agent", "report", None);
        let mut second = first.clone();
        second.id = 2;
        let mut held = Notices::default();
        held.apply(Update::All {
            rows: vec![FirstPage(Page {
                notices: vec![first, second],
                ..Page::default()
            })],
            at: None,
        });
        let ids = |panel: &Panel, held: &Notices| -> Vec<u64> {
            panel.shown(held).iter().map(|notice| notice.id).collect()
        };
        let mut panel = Panel::default();
        panel.apply(Input::Filter { unread_only: true }, &held);
        for action in panel.apply(Input::Toggle(1), &held).actions {
            held.took(&action);
        }
        assert!(held.unread().iter().all(|notice| notice.id != 1));
        assert_eq!(ids(&panel, &held), [1, 2]);
        // Closed again it still stands there, and can be opened once more.
        panel.apply(Input::Toggle(1), &held);
        assert_eq!(ids(&panel, &held), [1, 2]);
        assert!(panel.apply(Input::Toggle(1), &held).actions.is_empty());
        assert!(panel.open.contains(&1));
        // One put aside with its own button leaves.
        for action in panel.apply(Input::Read(Some(2)), &held).actions {
            held.took(&action);
        }
        assert_eq!(ids(&panel, &held), [1]);
        panel.apply(Input::Filter { unread_only: true }, &held);
        assert!(ids(&panel, &held).is_empty());
    }

    fn notice(kind: &str, key: &str, label: Option<&str>) -> Notice {
        Notice {
            id: 1,
            sender: Sender {
                kind: kind.into(),
                id: kind.into(),
                name: kind.into(),
                subject: None,
            },
            title: "Something".into(),
            body: None,
            key: Some(key.into()),
            severity: Severity::Attention,
            requested_severity: Severity::Attention,
            state: State::Unread,
            muted: false,
            rate_limited: "none".into(),
            created_ms: 0,
            updated_ms: 0,
            read_ms: None,
            resolved_ms: None,
            resolution: None,
            label: label.map(str::to_string),
            attachments: Vec::new(),
            message: None,
        }
    }

    /// A said message's title is its own text, sometimes cut in mid-word; the
    /// row then shows the text once. A title of its own still shows above the
    /// body.
    #[test]
    fn a_title_that_starts_the_body_is_shown_once() {
        let with = |title: &str, body: Option<&str>| Notice {
            title: title.into(),
            body: body.map(str::to_string),
            ..notice("agent", "k", None)
        };
        for (title, body) in [
            ("Report is saved", "Report is saved"),
            (
                "Since the reboot, Fonsos a",
                "Since the reboot, Fonsos aren\u{2019}t woken.",
            ),
            ("Since the reboot\u{2026}", "Since the reboot, nothing."),
        ] {
            assert!(title_repeats_body(&with(title, Some(body))), "{title}");
        }
        assert!(!title_repeats_body(&with(
            "Build needs input",
            Some("Run it again.")
        )));
        assert!(!title_repeats_body(&with("Build needs input", None)));
        assert!(!title_repeats_body(&with("", Some("Anything"))));
    }

    fn said_in() -> SaidIn {
        SaidIn {
            runner: "broca".into(),
            harness: "broca".into(),
            session: "session".into(),
            call_key: "say".into(),
            deliver: "desktop".into(),
        }
    }

    /// A said message's body is Markdown, and its title is the plain words
    /// it starts with. The marks the drawing turns into bold or code don't
    /// make the two differ, so the words still show once.
    #[test]
    fn a_said_title_is_compared_with_its_markdown_body_s_words_without_marks() {
        let said = |title: &str, body: &str| Notice {
            title: title.into(),
            body: Some(body.into()),
            message: Some(said_in()),
            ..notice("agent", "k", None)
        };
        for (title, body) in [
            ("x y", "**x** y"),
            (
                "Maps 2.14.0 is published.",
                "**Maps 2.14.0 is published.**\n\nUpdate with `npm i -g maps`.",
            ),
            (
                "Install maps-mac and then re\u{2026}",
                "Install `maps-mac` and\nthen restart.",
            ),
            ("Steps: run it", "Steps:\n\n- run *it*\n- check it"),
            // A title cut from the source keeps its list dashes.
            (
                "Two walks nearly full: - lake: until tonight - r",
                "Two walks nearly full:\n- lake: until tonight\n- ridge: until Tue",
            ),
        ] {
            assert!(title_repeats_body(&said(title, body)), "{title}");
        }
        assert!(!title_repeats_body(&said("x z", "**x** y")));
        // A plain notice's body is drawn as it is, marks and all, so a title
        // without the marks is not its start.
        let plain = Notice {
            message: None,
            ..said("x y", "**x** y")
        };
        assert!(!title_repeats_body(&plain));
    }

    /// A closed row previews a said message as one plain paragraph: no marks,
    /// and each list item keeps its bullet or number so items stay apart.
    #[test]
    fn a_said_body_previews_as_its_words_with_list_bullets() {
        assert_eq!(
            preview_words(
                "**Done.**\n\nTwo walks:\n- `lake`: tonight\n- ridge: Tue\n\nThat's all."
            ),
            "Done. Two walks: \u{2022} lake: tonight \u{2022} ridge: Tue That's all."
        );
        assert_eq!(
            preview_words("Steps:\n\n3. build\n4. check"),
            "Steps: 3. build 4. check"
        );
    }

    /// The chat draws a display tag as a card. Where only text can stand, a
    /// notice shows the card's words, never the tag.
    #[test]
    fn a_said_body_previews_a_card_as_its_words() {
        let card = "Out now.\n\n<LinkCard href=\"https://example.com/maps\" title=\"Maps 2.14\" />\n\nEnjoy.";
        let words = said_preview(card);
        assert!(words.starts_with("Out now. "), "{words}");
        assert!(
            words.contains("Maps 2.14") && words.ends_with(" Enjoy."),
            "{words}"
        );
        assert!(!words.contains('<') && !words.contains("href"), "{words}");
        // Words that only look like a tag stay as they were written.
        assert_eq!(
            said_preview("Use <T> here."),
            preview_words("Use <T> here.")
        );
    }

    /// Only a notice that came from a `say` message has a chat message to
    /// show; the key and the row's control ask for it, and it sends nothing.
    #[test]
    fn only_a_notice_from_a_said_message_offers_its_chat() {
        let said = Notice {
            message: Some(said_in()),
            ..notice("agent", "k", None)
        };
        let plain = Notice {
            id: 2,
            ..notice("agent", "k", None)
        };
        assert!(opens_chat(&said) && body_is_markdown(&said));
        assert!(!opens_chat(&plain) && !body_is_markdown(&plain));
        assert!(matches!(key("c", false), Some(Input::OpenChat(None))));
        let mut held = Notices::default();
        held.apply(Update::All {
            rows: vec![FirstPage(Page {
                notices: vec![said, plain],
                ..Page::default()
            })],
            at: None,
        });
        let mut panel = Panel::default();
        assert!(panel.apply(Input::OpenChat(None), &held).chat.is_none());
        panel.apply(Input::Step(1), &held);
        let response = panel.apply(Input::OpenChat(None), &held);
        assert_eq!(response.chat.map(|notice| notice.id), Some(1));
        assert!(response.actions.is_empty() && !response.close);
        panel.apply(Input::Step(1), &held);
        assert!(panel.apply(Input::OpenChat(None), &held).chat.is_none());
        assert_eq!(
            panel
                .apply(Input::OpenChat(Some(1)), &held)
                .chat
                .map(|notice| notice.id),
            Some(1)
        );
    }

    /// A resolution's reason is one line on its tag: line breaks the sender
    /// left in it, at its end or inside, read as spaces, and a reason of only
    /// white space leaves the tag without one.
    #[test]
    fn a_resolution_s_reason_is_one_line() {
        let resolved = |reason: &str| {
            let notice = Notice {
                state: State::Resolved,
                resolution: Some(reason.into()),
                ..notice("agent", "k", None)
            };
            match tags(&notice).as_slice() {
                [Tag::Resolved(words)] => words.clone(),
                _ => panic!("no resolved tag for {reason:?}"),
            }
        };
        assert_eq!(resolved("Done.\n\n\n"), "Resolved \u{b7} Done.");
        assert_eq!(
            resolved("Released.\nChecks passed."),
            "Resolved \u{b7} Released. Checks passed."
        );
        assert_eq!(resolved(" \n "), "Resolved");
        assert_eq!(
            resolved(
                "Restored **only on request**.\n\nUse `net_status` in [Settings](https://example.com)."
            ),
            "Resolved · Restored only on request. Use net_status in Settings."
        );
    }

    /// The panel keeps its width where the window has room, and in a narrow
    /// window takes the room between the insets, never less than nothing.
    #[test]
    fn the_panel_narrows_only_when_the_window_does() {
        assert_eq!(width_in(1440., 16.), WIDTH);
        assert_eq!(width_in(WIDTH + 32., 16.), WIDTH);
        assert_eq!(width_in(400., 16.), 368.);
        assert_eq!(width_in(20., 16.), 0.);
    }

    /// A system notice of a kind Prefrontal has words for is named and muted by
    /// those words, not by its key's prefix; one without keeps the prefix.
    #[test]
    fn a_system_notice_reads_and_mutes_by_prefrontal_s_words_for_its_kind() {
        let stuck = notice("system", "exec:task:1", Some("stuck work"));
        assert_eq!(from_line(&stuck), "system \u{b7} stuck work");
        let offered: Vec<String> = mute_choices(&stuck).into_iter().map(|(w, _)| w).collect();
        assert!(
            offered[0].starts_with("Mute \u{201c}stuck work\u{201d} notices"),
            "{offered:?}"
        );
        let muted = Mute {
            id: 1,
            sender: stuck.sender.clone(),
            prefix: Some("exec".into()),
            label: Some("stuck work".into()),
            until_ms: None,
        };
        assert_eq!(
            mute_words(&muted, crate::clock::Zone::Local),
            "system \u{b7} \u{201c}stuck work\u{201d} notices, until you unmute it"
        );
        let plain = notice("agent", "host:restart", None);
        assert_eq!(from_line(&plain), "agent");
        assert!(
            mute_choices(&plain)
                .iter()
                .any(|(w, _)| w.starts_with("Mute \u{201c}host\u{201d} notices"))
        );
    }
}
