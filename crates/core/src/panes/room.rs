//! What the picked room shows while the person reads its posts.

use crate::clock::Zone;
use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

use crate::panes::empty::Empty;
use crate::panes::words::Machine;
use crate::spoken;
use crate::wire::rooms::{EventMember, Happening, Room, RoomEvent, RoomFeed, RoomRead, Rooms};

mod text;
pub use alfonso_chat::clock::day_of;
pub use text::*;

pub mod dialog;
pub mod links;
/// The names a message box offers at an `@`.
pub mod mention_picker;
pub mod mentions;
pub mod posting;
/// The writing and quoted passages held in a message box.
pub mod quote_box;
pub mod shared;

/// The name of a room's list of posts. A room without a title has its id in the
/// title's place, which nobody wants read out.
pub fn list_name(room: &Room) -> String {
    if room.title == room.id {
        "Messages in this room".into()
    } else {
        format!("Messages in {}", room.title)
    }
}

/// The heading shown while the room list itself is being read in the desktop app.
pub const READING_ROOMS: &str = "Reading the rooms…";
/// No room is picked after the room list has answered.
pub const NO_ROOMS: &str = "No rooms.";
/// The standard message while a pane has not had its first answer.
pub const READING: &str = "Reading…";
/// The room could not be followed, so there is no history to show.
pub const UNREADABLE_ROOM: &str = "The room can’t be read.";
/// The empty message for a room whose posts have been read.
pub const NOTHING_POSTED: &str = "Nothing posted yet.";
/// The message box's fallback prompt when the room name does not fit.
pub const MESSAGE_ROOM: &str = "Message the room";
/// The label of the room menu's button, and its tooltip.
pub const ROOM_ACTIONS: (&str, &str) = ("Room actions", "Join, leave or adjourn the room");
/// The label and tooltip of the post button.
pub const SEND: &str = "Post";

pub fn send_tip(send: &str, newline: &str) -> String {
    format!("Post as you · {send}. {newline} starts a new line.")
}
/// The label of a post's Agree button, and of the command in its menu.
pub const AGREE_LABEL: &str = "Agree";
/// The label of a post's button that opens its menu, and its tooltip.
pub const MORE: &str = "More";
/// The label of the button a person outside an active room can press.
pub const JOIN: &str = "Join the room";
/// The reply line when the post being answered is not held.
pub const EARLIER_REPLY: &str = "Reply to an earlier post";
/// The badge shown on a post sent as urgent.
pub const URGENT: &str = "urgent";
/// How long to mark the post the reader was taken to by its number.
pub const MARKED_FOR: Duration = Duration::from_millis(1500);
const SEEK_READS: u32 = 40;

/// What the room shows beside its history. A picked room uses the same form
/// at every size, with the title taking only the space the other parts leave.
pub struct Chrome<'a> {
    pub title: &'a str,
    /// The kind of room, its state when not active, and its member count when known.
    pub detail: String,
    /// Meetings have a person badge rather than a channel's hash sign.
    pub meeting: bool,
    /// Whether the room still offers the actions menu.
    pub menu: bool,
    pub footer: Footer,
}

/// What sits below the room's history.
pub enum Footer {
    /// The message box.
    Composer { placeholder: String },
    /// Why the person cannot post, and whether the room offers to let them join.
    Closed { message: &'static str, join: bool },
}

/// Supplies the title, badge, actions and message box of a picked room.
pub fn chrome(room: &Room) -> Chrome<'_> {
    let meeting = room.mode == "meeting";
    let active = room.state == "active";
    let mut detail = vec![if meeting {
        "Meeting".into()
    } else {
        "Channel".into()
    }];
    if !active {
        detail.push(room.state.clone());
    }
    if let Some(count) = room.member_count {
        detail.push(if count == 1 {
            "1 member".into()
        } else {
            format!("{count} members")
        });
    }
    let footer = if room.can_post {
        Footer::Composer {
            placeholder: placeholder(&room.title),
        }
    } else {
        Footer::Closed {
            message: if active {
                "You aren’t in this room."
            } else {
                "This room is closed to new posts."
            },
            join: active,
        }
    };
    Chrome {
        title: &room.title,
        detail: detail.join(" · "),
        meeting,
        menu: active,
        footer,
    }
}

/// The notice before the pane can show a picked room, if it needs one.
pub fn before_room(rooms: &Rooms, picked: bool) -> Option<&str> {
    if !rooms.read {
        Some(rooms.failed.as_deref().unwrap_or(READING))
    } else if !picked {
        Some(NO_ROOMS)
    } else {
        None
    }
}

/// What replaces the list until a room's first read, on failure, or after an empty reply.
/// The store keeps earlier good reads, so a failed refresh does not hide their posts.
pub fn history_notice(feed: Option<&RoomFeed>, has_rows: bool) -> Option<&str> {
    match feed.and_then(|feed| feed.read.as_ref()) {
        None => Some(READING),
        Some(Err(reason)) => Some(reason),
        Some(Ok(_)) if !has_rows => Some(NOTHING_POSTED),
        Some(Ok(_)) => None,
    }
}

/// What a room whose posts have been read says while it holds none, where
/// [`history_notice`] gives [`NOTHING_POSTED`], which stays its one line.
pub fn no_posts() -> Empty {
    Empty::new(
        "No messages yet",
        "Posts in this room show here.",
        NOTHING_POSTED,
    )
}

/// The words of the older posts button before and during a read.
pub fn earlier_label(reading: bool) -> &'static str {
    if reading {
        "Reading earlier posts…"
    } else {
        "Show earlier posts"
    }
}

/// An action in the room's reading history, with no framework-specific key type.
pub enum Navigation {
    /// Move the viewport by this many points, negative toward older posts.
    Scroll(f32),
    /// Reach the top of the rows held and ask for the next older page.
    Oldest,
    /// Go to the end and resume following new posts.
    Newest,
    /// Show all posts whole, or restore the individual folds.
    FoldAll,
}

/// Room reading keys, including the app-wide navigation shortcuts.
pub fn navigation(key: &str, height: f32) -> Option<Navigation> {
    Some(match key {
        "down" | "j" => Navigation::Scroll(60.),
        "up" | "k" => Navigation::Scroll(-60.),
        "pagedown" | "space" | " " => Navigation::Scroll(height * 0.85),
        "pageup" => Navigation::Scroll(-height * 0.85),
        "home" => Navigation::Oldest,
        "end" => Navigation::Newest,
        "m" => Navigation::FoldAll,
        _ => return None,
    })
}

/// Records one press on a post's fold control.
pub fn toggle_fold(unfolded: &mut HashSet<String>, key: &str) {
    if !unfolded.remove(key) {
        unfolded.insert(key.into());
    }
}

/// The next step when following a link to a post, possibly several pages back.
pub enum SeekStep {
    /// The feed is still reading; look again when the answer arrives.
    Wait,
    /// Show and mark the row at this index.
    Go(usize),
    /// Request an older page. Carries the number of pages requested including this one.
    Read(u32),
    /// The link cannot be followed. These words say why.
    Stop(String),
}

/// Resolves a post link against the held rows, limiting the number of older-page reads.
pub fn seek_step(keys: &[String], feed: &RoomFeed, seq: u64, reads: u32) -> SeekStep {
    let Some(Ok(read)) = &feed.read else {
        return SeekStep::Wait;
    };
    if feed.reading_older {
        return SeekStep::Wait;
    }
    match seek(keys, read, seq) {
        Seek::Row(ix) => SeekStep::Go(ix),
        Seek::Older if reads < SEEK_READS => SeekStep::Read(reads + 1),
        Seek::Older => SeekStep::Stop(format!(
            "Post #{seq} is further back than the room has read. Show earlier posts to read more."
        )),
        Seek::Missing => SeekStep::Stop(format!("#{seq} isn’t a post in this room.")),
    }
}

/// The value identifying the person's posts and actions in a room, where
/// they are shown as "You".
pub const PERSON: &str = "ck-operator";
/// Posts by one author that follow each other with nothing between them and
/// no further apart than this share a header.
const RUN_GAP_MS: i64 = 10 * 60 * 1000;
/// Room events of these kinds merge into one line when they follow each
/// other, so a room's first minute, when every member joins, is one line
/// rather than thirty.
const MERGEABLE: [&str; 5] = ["enter", "joined", "invite", "rsvp", "leave"];

/// The kind a room event merges under. Entering and joining read as the same
/// sentence, "… joined", so they merge with each other: Prefrontal records
/// the person's first opening of a room as a `joined` and then an `enter`,
/// which would otherwise be the same line twice.
fn merges_as(kind: &str) -> &str {
    match kind {
        "enter" => "joined",
        other => other,
    }
}

/// Who wrote something, as the room shows them.
#[derive(Clone, Debug, PartialEq)]
pub struct Who {
    pub name: String,
    /// The registered Alfonso whose portrait and colour the author uses.
    pub agent: Option<String>,
    /// The key used to choose a colour if there is no registered portrait.
    pub key: String,
    /// The person, whose posts sit on the right.
    pub mine: bool,
}

impl Who {
    /// The letter on the author's badge when the app has no creature portrait.
    pub fn initial(&self) -> String {
        self.name
            .chars()
            .next()
            .map_or_else(String::new, |c| c.to_uppercase().to_string())
    }
}

/// The earlier post a reply answers.
#[derive(Clone, Debug, PartialEq)]
pub enum Quote {
    /// The post answered, which the room holds: its author and first words.
    Post { who: Who, excerpt: String },
    /// A post older than what the room has read.
    Earlier,
}

/// One kind of reaction on a post, and who gave it.
#[derive(Clone, Debug, PartialEq)]
pub struct Reaction {
    /// The room's reaction kind, such as agreement.
    pub kind: String,
    /// Who gave the reaction, in order.
    pub names: Vec<String>,
}

impl Reaction {
    /// The names written on this reaction's chip.
    pub fn caption(&self) -> String {
        names(&self.names)
    }
}

/// The mark beside a reaction, on a post or on its own line.
pub enum ReactionMark {
    Agree,
    Disagree,
    Abstain,
    Acknowledge,
}

/// Which mark represents the kind of reaction the room recorded.
pub fn reaction_mark(kind: &str) -> ReactionMark {
    match kind {
        "ACK_AGREE" => ReactionMark::Agree,
        "ACK_DISAGREE" => ReactionMark::Disagree,
        "ACK_ABSTAIN" => ReactionMark::Abstain,
        _ => ReactionMark::Acknowledge,
    }
}

/// One message on the room's timeline and the parts that accompany it.
#[derive(Clone, Debug, PartialEq)]
pub struct Post {
    /// The room-assigned post number; zero for a post on its way.
    pub seq: u64,
    pub who: Who,
    /// The computer the author was on when it wrote the post, when that is
    /// known: a path in its words is one there.
    pub written_on: Option<Machine>,
    /// The first of a run of posts by one author, which carries the author's
    /// face, name and time.
    pub first: bool,
    /// The last of a run, under which a run of the person's own posts shows
    /// its time.
    pub last: bool,
    /// When the post arrived, in Unix milliseconds.
    pub at: Option<i64>,
    /// The text without the author's name in front.
    pub text: String,
    pub quote: Option<Quote>,
    pub verified: Vec<VerifiedQuote>,
    pub urgent: bool,
    pub reactions: Vec<Reaction>,
    /// The notes reactions carried: who and what.
    pub notes: Vec<(String, String)>,
    /// The person agreed with this post, from this computer or another of
    /// theirs. Prefrontal has no way to take an agreement back.
    pub agreed: bool,
    /// For the person's post on its way to the room, the id of its request,
    /// which stands in for the sequence Prefrontal hasn't given it yet.
    pub sending: Option<String>,
}

impl Post {
    /// Whether another post from this author belongs under the same header.
    pub fn continues(&self, who: &Who, at: Option<i64>) -> bool {
        self.who == *who && matches!((self.at, at), (Some(a), Some(b)) if b - a <= RUN_GAP_MS)
    }

    /// The name of the post's row, as a conversation between two Fonsos names
    /// its messages: who, when, and the first line of what was said. A post on
    /// its way has no time yet.
    pub fn spoken(&self, zone: Zone) -> String {
        let mut spoken = self.who.name.clone();
        if let Some(at) = self.at.filter(|_| self.sending.is_none()) {
            spoken.push_str(", ");
            spoken.push_str(&crate::model::clock(at, zone));
        }
        if self.urgent {
            spoken.push_str(", ");
            spoken.push_str(URGENT);
        }
        spoken::about_text(
            &spoken,
            &excerpt(&self.text, &[]),
            sentences::Language::English,
        )
    }

    /// The post's row key: its sequence, or the request of a post on its way.
    pub fn key(&self) -> String {
        match &self.sending {
            Some(id) => format!("sending-{id}"),
            None => format!("post-{}", self.seq),
        }
    }

    /// The post number as written and spoken. A post on its way has no number.
    pub fn number(&self) -> Option<(String, String)> {
        self.sending
            .is_none()
            .then(|| (format!("#{}", self.seq), format!("Post {}", self.seq)))
    }

    /// For a post on its way, the number it will most likely get: the one
    /// after the newest the room has served (`served`). Its card keeps that
    /// much room where the number goes, so the words don't wrap again when
    /// the real number arrives.
    pub fn awaited_number(&self, served: u64) -> Option<String> {
        self.sending
            .is_some()
            .then(|| format!("#{}", served.saturating_add(1)))
    }

    /// The clock below the person's last post in a run, or beside another author's first.
    pub fn time(&self, zone: Zone) -> Option<String> {
        let shows = if self.who.mine { self.last } else { self.first };
        self.at
            .filter(|_| shows)
            .map(|at| crate::model::clock(at, zone))
    }

    /// The text and optional control caption after applying the room's fold settings.
    pub fn shown<'a>(
        &'a self,
        unfolded: &HashSet<String>,
        all: bool,
    ) -> (std::borrow::Cow<'a, str>, Option<&'static str>) {
        let whole = || std::borrow::Cow::Borrowed(self.text.as_str());
        if all {
            return (whole(), None);
        }
        match folded(&self.text) {
            Some(_) if unfolded.contains(&self.key()) => (whole(), Some("Show less")),
            Some(short) => (short.into(), Some("Show more")),
            None => (whole(), None),
        }
    }

    /// The project for references in this post: the author's, never the person's.
    pub fn project<'a>(
        &self,
        project: Option<&'a crate::references::Project>,
    ) -> Option<&'a crate::references::Project> {
        if self.who.mine { None } else { project }
    }

    /// The sentences printed underneath the reaction chips.
    pub fn reaction_notes(&self) -> impl Iterator<Item = String> + '_ {
        self.notes
            .iter()
            .map(|(name, text)| format!("{name}: {text}"))
    }
}

/// The display copy of a post's Markdown, with mention, project and earlier-post links.
pub fn linked_text(text: &str, project: Option<&crate::references::Project>, below: u64) -> String {
    crate::room_refs::linked(&crate::references::linked(text, project), below)
}

/// One line of the room.
#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    /// Reads the room's history before the oldest event held.
    Earlier,
    Day(String),
    Post(Box<Post>),
    /// A run of room events of one kind, in one quiet line.
    Events {
        kind: String,
        authors: Vec<String>,
        targets: Vec<String>,
        reasons: Vec<String>,
    },
    /// A reaction that is not on a post the room holds: one that names no
    /// post, or one on a post older than what was read.
    Reaction {
        kind: String,
        text: String,
    },
}

/// Where going to a post by its number leads.
#[derive(Debug, PartialEq)]
pub enum Seek {
    /// To this row.
    Row(usize),
    /// The post is older than the events held, so earlier ones must be read.
    Older,
    /// No post has the number: an event that isn't a post, or none at all.
    Missing,
}

/// Where going to post `seq` leads, given the rows' keys and the events
/// held.
pub fn seek(keys: &[String], read: &RoomRead, seq: u64) -> Seek {
    let key = format!("post-{seq}");
    if let Some(ix) = keys.iter().position(|held| *held == key) {
        return Seek::Row(ix);
    }
    let older = read.events.first().is_some_and(|first| first.seq > seq);
    if older && !read.has_start() {
        Seek::Older
    } else {
        Seek::Missing
    }
}

/// What the empty composer says: the room's name when it is short enough to
/// read in the field.
pub fn placeholder(title: &str) -> String {
    let title = title.trim();
    if title.is_empty() || title.chars().count() > 24 {
        "Message the room".into()
    } else {
        format!("Message {title}")
    }
}

/// The person's name in the room, when it appears on the member list.
pub fn person_name(read: &RoomRead) -> Option<&str> {
    read.members
        .iter()
        .find(|member| member.identity.harness == PERSON)
        .map(|member| member.name.as_str())
}

/// The name in a post that becomes a mention chip instead of ordinary text.
pub enum Mention<'a> {
    /// Everyone in the room (`@all`).
    Everyone,
    /// One of the registered agents the window knows by name.
    Alfonso(&'a crate::model::Agent),
    /// The person, whose name comes from the room's members.
    Person(&'a str),
}

/// Looks up a written mention without regard to case. A name matching no one
/// stays exactly as written rather than taking a chip.
pub fn mention<'a>(
    name: &str,
    agents: &'a [crate::model::Agent],
    person: Option<&'a str>,
) -> Option<Mention<'a>> {
    if name.eq_ignore_ascii_case("all") {
        return Some(Mention::Everyone);
    }
    if let Some(agent) = agents
        .iter()
        .find(|agent| agent.name.eq_ignore_ascii_case(name))
    {
        return Some(Mention::Alfonso(agent));
    }
    person
        .map(str::trim)
        .filter(|person| !person.is_empty() && person.eq_ignore_ascii_case(name))
        .map(Mention::Person)
}

/// The rows of what was read of a room, each with its stable key. `fleet`
/// names a registry agent, for a post that starts with the fleet's name for
/// its author.
pub fn rows_of(
    read: &RoomRead,
    now: i64,
    fleet: &dyn Fn(&str) -> Option<String>,
    zone: Zone,
) -> Vec<(String, Row)> {
    let who = |participant: Option<&EventMember>| -> Who {
        match participant {
            Some(p) if p.identity.harness == PERSON => Who {
                name: "You".into(),
                agent: None,
                key: PERSON.into(),
                mine: true,
            },
            Some(p) => {
                // A member's session can change. When the event names the
                // member by agent id, the old address no longer identifies them.
                let id = &p.identity;
                let member = read.members.iter().find(|m| match &p.agent {
                    Some(agent) => m.agent.as_ref() == Some(agent),
                    None => m.identity == *id,
                });
                let agent = p
                    .agent
                    .as_ref()
                    .or_else(|| member.and_then(|m| m.agent.as_ref()));
                let name = p
                    .label
                    .as_ref()
                    .or_else(|| member.map(|m| &m.name))
                    .cloned()
                    .or_else(|| agent.and_then(|a| fleet(a)))
                    .unwrap_or_else(|| {
                        if agent.is_some() {
                            "Someone".into()
                        } else {
                            id.session.clone()
                        }
                    });
                Who {
                    name,
                    agent: agent.cloned(),
                    key: format!("{}/{}", id.harness, id.session),
                    mine: false,
                }
            }
            None => Who {
                name: "Someone".into(),
                agent: None,
                key: String::new(),
                mine: false,
            },
        }
    };
    // The names a post may start with: the room's name for its author and
    // the fleet's.
    let names_of = |who: &Who| -> Vec<String> {
        let mut names = vec![who.name.clone()];
        names.extend(who.agent.as_deref().and_then(fleet));
        names
    };
    let person = person_name(read);
    let posts: HashMap<u64, &RoomEvent> = read
        .events
        .iter()
        .filter(|e| matches!(e.what, Happening::Post { .. }))
        .map(|e| (e.seq, e))
        .collect();
    // The reactions on each post held, oldest first: their kind, who gave
    // them and the note they carried. Only a reaction that names its post
    // goes on one: one that names none answered the room, and putting it on
    // the post Prefrontal happened to file it under would be a guess.
    let mut reactions: HashMap<u64, Vec<(String, String, Option<String>)>> = HashMap::new();
    let mut agreed: HashSet<u64> = HashSet::new();
    for event in &read.events {
        if let Happening::Signal {
            kind,
            target: Some(target),
            note,
        } = &event.what
            && posts.contains_key(target)
        {
            let by = who(event.author.as_ref());
            if by.mine && kind == posting::AGREE {
                agreed.insert(*target);
            }
            reactions
                .entry(*target)
                .or_default()
                .push((kind.clone(), by.name, note.clone()));
        }
    }
    let mut rows: Vec<(String, Row)> = Vec::new();
    if !read.has_start() {
        rows.push(("earlier".into(), Row::Earlier));
    }
    let mut last_day = None;
    let mut previous_post: Option<u64> = None;
    for event in &read.events {
        if let Some(at) = event.at
            && let Some(day) = day_of(at, zone)
            && last_day != Some(day)
        {
            rows.push((format!("day-{day}"), Row::Day(text::day(at, now, zone))));
            last_day = Some(day);
        }
        let author = who(event.author.as_ref());
        match &event.what {
            Happening::Post {
                text,
                reply_to,
                urgent,
                verified_words,
            } => {
                let continues = match rows.last_mut() {
                    Some((_, Row::Post(previous))) if previous.continues(&author, event.at) => {
                        previous.last = false;
                        true
                    }
                    _ => false,
                };
                // A reply to the post right above it needs no quote.
                let quote = reply_to
                    .filter(|&target| previous_post != Some(target))
                    .map(|target| {
                        match posts
                            .get(&target)
                            .map(|answered| (answered, who(answered.author.as_ref())))
                        {
                            Some((answered, by)) => {
                                let Happening::Post { text, .. } = &answered.what else {
                                    return Quote::Earlier;
                                };
                                Quote::Post {
                                    excerpt: excerpt(text, &names_of(&by)),
                                    who: by,
                                }
                            }
                            None => Quote::Earlier,
                        }
                    });
                let mut kinds: Vec<Reaction> = Vec::new();
                let mut notes = Vec::new();
                for (kind, name, note) in reactions.remove(&event.seq).unwrap_or_default() {
                    match kinds.iter_mut().find(|reaction| reaction.kind == kind) {
                        Some(reaction) => reaction.names.push(name.clone()),
                        None => kinds.push(Reaction {
                            kind,
                            names: vec![name.clone()],
                        }),
                    }
                    if let Some(note) = note {
                        notes.push((name, note));
                    }
                }
                let text = body_text(text, &names_of(&author)).to_string();
                let verified = verified_words
                    .iter()
                    .map(|words| verified_quote(words, person, &author.name, zone))
                    .collect();
                rows.push((
                    format!("post-{}", event.seq),
                    Row::Post(Box::new(Post {
                        seq: event.seq,
                        who: author,
                        written_on: event.written_on.clone(),
                        first: !continues,
                        last: true,
                        at: event.at,
                        text,
                        quote,
                        verified,
                        urgent: *urgent,
                        reactions: kinds,
                        notes,
                        agreed: agreed.contains(&event.seq),
                        sending: None,
                    })),
                ));
                previous_post = Some(event.seq);
            }
            Happening::Signal { kind, target, note } => {
                // A reaction to a post held is drawn on that post.
                if target.is_some_and(|target| posts.contains_key(&target)) {
                    continue;
                }
                let mut text = format!("{} {}", author.name, reaction_verb(kind));
                if let Some(note) = note {
                    text.push_str(&format!(": {note}"));
                }
                rows.push((
                    format!("signal-{}", event.seq),
                    Row::Reaction {
                        kind: kind.clone(),
                        text,
                    },
                ));
            }
            other => {
                let (kind, target, reason) = match other {
                    Happening::Joined => ("joined".to_string(), None, None),
                    Happening::Invited(target) => (
                        "invite".into(),
                        target.as_ref().map(|t| who(Some(t)).name),
                        None,
                    ),
                    Happening::Left(reason) => ("leave".into(), None, reason.clone()),
                    Happening::Other(kind) => (kind.clone(), None, None),
                    _ => ("enter".into(), None, None),
                };
                let by = event.author.is_some().then(|| author.name.clone());
                if let Some((
                    _,
                    Row::Events {
                        kind: held,
                        authors,
                        targets,
                        reasons,
                    },
                )) = rows.last_mut()
                    && merges_as(held) == merges_as(&kind)
                    && MERGEABLE.contains(&kind.as_str())
                {
                    authors.extend(by);
                    targets.extend(target);
                    reasons.extend(reason);
                    continue;
                }
                rows.push((
                    format!("events-{}", event.seq),
                    Row::Events {
                        kind,
                        authors: by.into_iter().collect(),
                        targets: target.into_iter().collect(),
                        reasons: reason.into_iter().collect(),
                    },
                ));
            }
        }
    }
    rows
}

#[cfg(test)]
mod tests;
