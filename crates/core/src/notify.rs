//! Which of the things that need the person raise a system notification on
//! this desktop.
//!
//! Prefrontal decides where each ask, approval card, room mention and pushed
//! notice goes when it arrives ([`crate::wire::delivery`]). This keeps what the app
//! has already seen and shown, so that:
//! - what was already waiting when the app started raises nothing: Prefrontal
//!   sent it before this desktop could show it;
//! - each new item raises at most one notification, and only when Prefrontal
//!   sent it to the desktop;
//! - an ask waiting already raises again when Prefrontal pushes something new
//!   of it to the desktop: its agent's reply to the person's question, a
//!   form's further questions, or what the agent did with the person's notes on
//!   its files;
//! - an item that stops waiting, because it was answered here, on the phone
//!   or by its agent, takes its notification away;
//! - an approval card that replaces one whose notification was raised here
//!   raises none: the person knows that something waits.
//!
//! The app turns what this decides into its system's notifications.

use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

use crate::computer_permissions::{Feature, Hint, Hints};
use crate::model::{Agent, Ask, AskKind, Model};
use crate::panes::ask_dialog::{approval, file_news};
use crate::panes::notices_panel;

use crate::wire::asks::Pending;
use crate::wire::consent::{Approvals, Card};
use crate::wire::delivery::{self, Deliver, Kind, MAX_IDS};
use crate::wire::user_notices::{Notice, Sender, Severity, State};

/// Identifies the item to picture, independent of why it raised a notification.
pub enum PictureFor<'a> {
    /// The model's row for an ask, reply, revision or approval card.
    Ask(&'a Ask),
    Notice(&'a Sender),
}

/// Returns the fleet member whose creature to show. A former member or an item
/// that names no Alfonso keeps the app icon instead.
pub fn pictured_alfonso<'a>(model: &'a Model, item: PictureFor<'_>) -> Option<&'a Agent> {
    let id = match item {
        PictureFor::Ask(ask) => ask.agent.as_str(),
        PictureFor::Notice(sender) => match sender.kind.as_str() {
            "agent" => &sender.id,
            "flow" => sender.subject.as_deref()?,
            _ => return None,
        },
    };
    if id.is_empty() {
        return None;
    }
    model.agents.iter().find(|agent| agent.id == id)
}

#[cfg(test)]
mod picture_tests;

/// The ids one kind of item has had, learned from each list the app holds.
#[derive(Default)]
struct Seen {
    /// Whether a first list was learned.
    primed: bool,
    ids: HashSet<String>,
}

impl Seen {
    /// Of `present`, the ids not seen before, in their order. The first list
    /// is only learned: it raises nothing.
    fn arrived<'a>(&mut self, present: impl IntoIterator<Item = &'a str>) -> Vec<String> {
        let mut new = Vec::new();
        for id in present {
            if self.ids.insert(id.to_string()) && self.primed {
                new.push(id.to_string());
            }
        }
        self.primed = true;
        new
    }
}

/// What a notification opens, and the identifier the system keeps it under,
/// so the app can take it away again.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Opens {
    /// The ask with this id.
    Ask(String),
    /// The approval card with this id.
    Card(String),
    /// The notice with this id.
    Notice(u64),
    ComputerAdded(String),
    /// Settings' Computer permissions page, at what a Fonso needs there.
    ComputerPermissions(Feature),
}

impl Opens {
    /// The system notification's identifier.
    pub fn key(&self) -> String {
        match self {
            Opens::Ask(id) => format!("ask:{id}"),
            Opens::Card(id) => format!("card:{id}"),
            Opens::Notice(id) => format!("notice:{id}"),
            Opens::ComputerAdded(request) => format!("computer-added:{request}"),
            Opens::ComputerPermissions(feature) => format!("permission:{}", feature.key()),
        }
    }

    /// The item a notification's identifier names.
    pub fn of_key(key: &str) -> Option<Opens> {
        match key.split_once(':')? {
            ("ask", id) => Some(Opens::Ask(id.to_string())),
            ("card", id) => Some(Opens::Card(id.to_string())),
            ("notice", id) => id.parse().ok().map(Opens::Notice),
            ("computer-added", request) if !request.is_empty() => {
                Some(Opens::ComputerAdded(request.into()))
            }
            ("permission", key) => Feature::of_key(key).map(Opens::ComputerPermissions),
            _ => None,
        }
    }
}

/// Why an ask raises a notification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// It arrived.
    Asked,
    /// Its agent replied to the person's question in its thread: the reply's
    /// text, and the time it was written.
    Replied { text: String, at_ms: i64 },
    /// Its agent added questions to its form.
    AskedMore,
    /// Its agent answered the person's notes on one of its files, replaced one,
    /// or both.
    Reviewed { answered: bool, changed: bool },
}

/// How long a reply waits before its notification shows. The person may be
/// reading the ask as the reply lands; an open ask marks a reply seen once it
/// is on screen, and a reply seen by then raises nothing.
pub const REPLY_GRACE: Duration = Duration::from_millis(1500);

/// The words a notification for `ask` shows, given `why` it shows: who asks
/// and the question, or who replied and the reply. An approval names who
/// asks as its dialog and its row in the Approvals list do
/// ([`crate::panes::ask_dialog::approval::who_asks`]), from its card
/// (`card`) and the paired computer whose list holds it (`computer`), by
/// the name the app shows for it.
pub fn ask_words(
    ask: &Ask,
    why: &Why,
    model: &Model,
    card: Option<&Card>,
    computer: Option<&str>,
) -> (String, String) {
    let alfonso = model
        .agents
        .iter()
        .find(|agent| agent.id == ask.agent)
        .map(|agent| agent.name.as_str())
        .filter(|name| !name.is_empty());
    let name = alfonso.unwrap_or("A Fonso");
    let program = ask.vault.as_ref().and_then(|vault| {
        let [item] = vault.items.as_slice() else {
            return None;
        };
        item.program_input.as_ref()?;
        Some((vault.header.as_deref()?, item.use_lines.first()?.as_str()))
    });
    if let (Why::Asked, AskKind::Approval, Some((title, warning))) = (why, &ask.kind, program) {
        return (
            cut_at_word(title, TITLE_MOST),
            cut_at_word(warning, BODY_MOST),
        );
    }
    let (title, text) = match (why, &ask.kind) {
        (Why::Replied { text, .. }, _) => (format!("{name} replied"), text.as_str()),
        (Why::AskedMore, _) => (format!("{name} asks more"), ask.q.as_str()),
        (Why::Reviewed { answered, changed }, _) => (
            file_news::words(name, *answered, *changed)
                .unwrap_or_else(|| format!("{name} changed the document")),
            ask.q.as_str(),
        ),
        (Why::Asked, AskKind::Approval) => (
            approval::who_asks(card, alfonso, computer).map_or_else(
                || approval::NO_ASKER.to_owned(),
                |who| {
                    if card.is_some_and(|c| {
                        c.kind == crate::settings_card_approval::KIND && c.agent.is_none()
                    }) {
                        who
                    } else {
                        format!("{who} asks for approval")
                    }
                },
            ),
            card.filter(|card| {
                card.kind == crate::recovery_transfer_card::KIND && card.recovery_transfer.is_some()
            })
            .map_or(ask.q.as_str(), |card| card.title.as_str()),
        ),
        (Why::Asked, AskKind::Ask) => (format!("{name} asks"), ask.q.as_str()),
    };
    let body = match why {
        Why::Replied { .. } => {
            let shown: String = text.chars().take(BODY_MOST).collect();
            if shown.len() < text.len() {
                format!("{}\u{2026}", shown.trim_end())
            } else {
                shown
            }
        }
        _ => cut_at_word(&notices_panel::preview_words(text), BODY_MOST),
    };
    (title, body)
}

/// The most characters of a notice's title and of its body a notification
/// shows.
const TITLE_MOST: usize = 120;
const BODY_MOST: usize = 240;

/// The words a notification for `notice` shows: who sends it and its title,
/// then its body. As in the Notices panel, a title that only repeats the
/// start of the body is left out, and a Markdown body reads as its words,
/// without the marks. Either ends at a word when it is longer than a
/// notification takes.
pub fn notice_words(notice: &Notice) -> (String, String) {
    let name = if notice.sender.name.is_empty() {
        "A Fonso"
    } else {
        notice.sender.name.as_str()
    };
    // The system draws no Markdown.
    let plain = |text: &str| {
        if notices_panel::body_is_markdown(notice) {
            notices_panel::said_preview(text)
        } else {
            text.to_owned()
        }
    };
    let title = if notices_panel::title_repeats_body(notice) {
        name.to_owned()
    } else {
        let title = plain(&notice.title);
        format!("{name} \u{b7} {}", cut_at_word(title.trim(), TITLE_MOST))
    };
    let body = plain(notice.body.as_deref().unwrap_or(""));
    (title, cut_at_word(body.trim(), BODY_MOST))
}

/// `text`, or as many of its whole words as `most` characters hold, and "…".
/// A first word longer than that is cut inside.
fn cut_at_word(text: &str, most: usize) -> String {
    let Some((end, next)) = text.char_indices().nth(most) else {
        return text.to_owned();
    };
    let held = &text[..end];
    let whole = if next.is_whitespace() {
        held
    } else {
        held.rfind(char::is_whitespace)
            .map(|at| held[..at].trim_end())
            .filter(|words| !words.is_empty())
            .unwrap_or(held)
    };
    format!("{}\u{2026}", whole.trim_end())
}

/// What Prefrontal pushed of one ask that this app has learned: by the entry's
/// place in the thread, the replies whose push was decided, and by revision
/// where the newest push of each went. A push that went to a phone can go to
/// the desktop later, as when no phone can ring.
#[derive(Default)]
struct Pushed {
    replies: HashSet<usize>,
    revisions: HashMap<u64, Deliver>,
    /// The last notice about the person's reviews that this app knows of.
    reviews: Option<u64>,
    /// Where the ask itself went when this app first saw it.
    arrived: Option<Deliver>,
}

/// What the app has seen and shown.
#[derive(Default)]
pub struct Notifier {
    asks: Seen,
    /// By ask id. An ask's decisions are learned when the ask is first seen
    /// and raise nothing then: the ask itself raises, or was waiting before
    /// the app started. Each decided after that raises once, if Prefrontal
    /// pushed it to the desktop.
    pushed: HashMap<String, Pushed>,
    cards: Seen,
    /// The paired computer whose list holds each waiting card (none for this
    /// computer), by card id, as the last list said.
    cards_on: HashMap<String, Option<String>>,
    /// The cards that raised a notification here, or replaced one that did,
    /// each with its computer: two computers can give two cards the same id.
    cards_raised: HashSet<(Option<String>, String)>,
    notices: Seen,
    /// The new cards and notices Prefrontal hasn't said the destination of yet,
    /// in the order they arrived: those the delivery watch follows.
    cards_awaiting: Vec<String>,
    notices_awaiting: Vec<u64>,
    /// The `say` call behind each notice whose update came from one, by
    /// notice id: a keyed notice that moves to a new message alerts again.
    said: HashMap<u64, String>,
    /// The requests for a permission on this Mac, by request id.
    permissions: Seen,
    /// The notifications showing now.
    shown: HashSet<Opens>,
}

impl Notifier {
    /// Which items of `kind` still need a delivery decision, by their wire ids.
    pub fn followed(&self, kind: Kind) -> Vec<String> {
        match kind {
            Kind::Card => self.cards_followed(),
            Kind::Notice => self
                .notices_followed()
                .into_iter()
                .map(delivery::notice_id)
                .collect(),
            _ => Vec::new(),
        }
    }

    /// Applies the decisions from one delivery watch and returns what to show.
    pub fn decided(&mut self, kind: Kind, decisions: &[(String, Deliver)]) -> Vec<Opens> {
        match kind {
            Kind::Card => self.cards_decided(decisions),
            Kind::Notice => {
                let notices = decisions
                    .iter()
                    .filter_map(|(id, deliver)| Some((delivery::notice_of(id)?, *deliver)))
                    .collect::<Vec<_>>();
                self.notices_decided(&notices)
            }
            _ => Vec::new(),
        }
    }

    /// Learns `waiting` as asks already seen, with every revision and reply
    /// pushed so far, raising nothing for them: a paired computer's first
    /// list holds what waited there before the app could read it, as this
    /// computer's first list does.
    pub fn learn_asks<'a>(&mut self, waiting: impl IntoIterator<Item = &'a Pending>) {
        for pending in waiting {
            self.asks.ids.insert(pending.ask.id.clone());
            let pushed = self.pushed.entry(pending.ask.id.clone()).or_default();
            pushed.arrived = pending.deliver_on_arrival();
            pushed.revisions.extend(pending.revision_deliver);
            pushed.reviews = pending.review_notice.map(|notice| notice.seq);
            for (at, deliver) in pending.reply_deliver.iter().enumerate() {
                if deliver.is_some() {
                    pushed.replies.insert(at);
                }
            }
        }
    }

    /// The asks of `waiting` that should raise a notification, and why:
    /// those new since the last list that Prefrontal sent to the desktop, and
    /// those already waiting with a reply or further questions Prefrontal
    /// pushed to the desktop since. Settled asks raise nothing. Each is marked
    /// shown; an ask raises once per list, for the newest thing pushed.
    pub fn asks<'a>(
        &mut self,
        waiting: impl IntoIterator<Item = &'a Pending>,
    ) -> Vec<(Opens, Why)> {
        let waiting: Vec<&Pending> = waiting.into_iter().collect();
        let held: HashSet<&str> = waiting.iter().map(|p| p.ask.id.as_str()).collect();
        let primed = self.asks.primed;
        let new = self.asks.arrived(waiting.iter().map(|p| p.ask.id.as_str()));
        let mut raised = Vec::new();
        for pending in waiting {
            let id = &pending.ask.id;
            let fresh = !primed || new.contains(id);
            let pushed = self.pushed.entry(id.clone()).or_default();
            let mut why = None;
            if fresh {
                pushed.arrived = pending.deliver_on_arrival();
                if pushed.arrived == Some(Deliver::Desktop) {
                    why = Some(Why::Asked);
                }
            }
            if let Some((revision, deliver)) = pending.revision_deliver {
                let before = pushed.revisions.insert(revision, deliver);
                // Further questions, or a push that had gone elsewhere, or
                // nowhere yet, when the app last looked.
                let news = match before {
                    None => revision > 1 || pushed.arrived != Some(Deliver::Desktop),
                    Some(before) => before != Deliver::Desktop,
                };
                if news && !fresh && deliver == Deliver::Desktop {
                    why = Some(if revision > 1 {
                        Why::AskedMore
                    } else {
                        Why::Asked
                    });
                }
            }
            for (at, deliver) in pending.reply_deliver.iter().enumerate() {
                let Some(deliver) = deliver else { continue };
                if pushed.replies.insert(at)
                    && !fresh
                    && *deliver == Deliver::Desktop
                    && let Some(entry) = pending.ask.thread.get(at)
                {
                    why = Some(Why::Replied {
                        text: entry.text.clone(),
                        at_ms: entry.at_ms,
                    });
                }
            }
            if let Some(notice) = pending.review_notice {
                let before = pushed.reviews.replace(notice.seq);
                if before.is_none_or(|before| notice.seq > before)
                    && !fresh
                    && notice.deliver == Deliver::Desktop
                {
                    why = Some(Why::Reviewed {
                        answered: notice.answered,
                        changed: notice.changed,
                    });
                }
            }
            if let Some(why) = why.filter(|_| !pending.settled && primed) {
                raised.push((Opens::Ask(id.clone()), why));
            }
        }
        // An ask that stopped waiting can't raise again.
        self.pushed.retain(|id, _| held.contains(id.as_str()));
        self.shown
            .extend(raised.iter().map(|(opens, _)| opens.clone()));
        raised
    }

    /// Learns the approval cards waiting, `present`: the new ones wait for
    /// Prefrontal to say where it sent them before they can raise anything,
    /// and a card that stopped waiting no longer does. The first list is
    /// only learned.
    pub fn cards<'a>(&mut self, present: impl IntoIterator<Item = &'a str>) {
        let present: Vec<&str> = present.into_iter().collect();
        let new = self.cards.arrived(present.iter().copied());
        self.cards_awaiting.extend(new);
        self.cards_awaiting
            .retain(|id| present.contains(&id.as_str()));
    }

    /// [`Self::cards`], of every card `approvals` holds. A new card that
    /// replaces one already raised here never awaits a destination. One whose
    /// old card had raised nothing yet, as in quiet hours, does like any other.
    pub fn cards_of(&mut self, approvals: &Approvals) {
        self.cards_on = approvals
            .cards
            .keys()
            .map(|id| (id.clone(), approvals.computer_of(id).map(str::to_owned)))
            .collect();
        for card in approvals.cards.values() {
            let on = &self.cards_on[&card.id];
            let raised = |id: &String| self.cards_raised.contains(&(on.clone(), id.clone()));
            if !self.cards.ids.contains(&card.id) && card.replaces.iter().any(raised) {
                self.cards.ids.insert(card.id.clone());
                self.cards_raised.insert((on.clone(), card.id.clone()));
            }
        }
        self.cards(approvals.cards.keys().map(String::as_str));
    }

    /// The cards whose destination the app follows now: the first
    /// [`MAX_IDS`] still awaiting it, as one watch holds at most that many.
    pub fn cards_followed(&self) -> Vec<String> {
        self.cards_awaiting.iter().take(MAX_IDS).cloned().collect()
    }

    /// The cards of `decisions` that should raise a notification: those
    /// awaiting a decision that Prefrontal sent to the desktop. Each decided
    /// card stops awaiting, and each raised one is marked shown, so a card
    /// raises once however often its decision is told.
    pub fn cards_decided(&mut self, decisions: &[(String, Deliver)]) -> Vec<Opens> {
        let mut raised = Vec::new();
        for (id, deliver) in decisions {
            let Some(at) = self
                .cards_awaiting
                .iter()
                .position(|awaiting| awaiting == id)
            else {
                continue;
            };
            self.cards_awaiting.remove(at);
            if *deliver == Deliver::Desktop {
                let on = self.cards_on.get(id).cloned().flatten();
                self.cards_raised.insert((on, id.clone()));
                raised.push(Opens::Card(id.clone()));
            }
        }
        self.shown.extend(raised.iter().cloned());
        raised
    }

    /// Learns the notices held: the new ones Prefrontal pushes (unread, not
    /// muted, urgent or attention) wait for Prefrontal to say where it sent
    /// them, and one the person read, dismissed or that was resolved no longer
    /// does. The first list is only learned.
    ///
    /// A notice that came from a `say` message names on itself the one
    /// device that alerts for it, so it waits for nothing: it raises a
    /// notification when it is new, or a keyed notice moved to a newer
    /// message, and prefrontal chose this desktop. Those are returned, and
    /// marked shown.
    pub fn notices(&mut self, held: &[Notice]) -> Vec<Opens> {
        let ids: Vec<String> = held.iter().map(|notice| notice.id.to_string()).collect();
        let new = self.notices.arrived(ids.iter().map(String::as_str));
        let mut raised = Vec::new();
        for notice in held {
            let Some(said) = &notice.message else {
                continue;
            };
            let before = self.said.insert(notice.id, said.call_key.clone());
            let fresh = new.contains(&notice.id.to_string())
                || before.is_some_and(|before| before != said.call_key);
            if fresh && said.alerts_here() && !notice.muted && notice.state == State::Unread {
                raised.push(Opens::Notice(notice.id));
            }
        }
        self.notices_awaiting.extend(
            held.iter()
                .filter(|notice| new.contains(&notice.id.to_string()))
                .filter(|notice| notice.message.is_none())
                .filter(|notice| !notice.muted)
                .filter(|notice| matches!(notice.severity, Severity::Urgent | Severity::Attention))
                .map(|notice| notice.id),
        );
        self.notices_awaiting.retain(|id| {
            held.iter()
                .any(|notice| notice.id == *id && notice.state == State::Unread)
        });
        self.said
            .retain(|id, _| held.iter().any(|notice| notice.id == *id));
        self.shown.extend(raised.iter().cloned());
        raised
    }

    /// The notices whose destination the app follows now, by notice id: the
    /// first [`MAX_IDS`] still awaiting it.
    pub fn notices_followed(&self) -> Vec<u64> {
        self.notices_awaiting
            .iter()
            .take(MAX_IDS)
            .copied()
            .collect()
    }

    /// The notices of `decisions`, by notice id, that should raise a
    /// notification: those awaiting a decision that Prefrontal sent to the
    /// desktop. Each decided notice stops awaiting, and each raised one is
    /// marked shown.
    pub fn notices_decided(&mut self, decisions: &[(u64, Deliver)]) -> Vec<Opens> {
        let mut raised = Vec::new();
        for (id, deliver) in decisions {
            let Some(at) = self
                .notices_awaiting
                .iter()
                .position(|awaiting| awaiting == id)
            else {
                continue;
            };
            self.notices_awaiting.remove(at);
            if *deliver == Deliver::Desktop {
                raised.push(Opens::Notice(*id));
            }
        }
        self.shown.extend(raised.iter().cloned());
        raised
    }

    /// The notifications showing for notices the person has read, dismissed,
    /// or that were resolved: of `unread`, those still unread. Each is taken
    /// off the shown list.
    pub fn notices_settled(&mut self, unread: &[u64]) -> Vec<Opens> {
        let gone: Vec<Opens> = self
            .shown
            .iter()
            .filter(|opens| matches!(opens, Opens::Notice(id) if !unread.contains(id)))
            .cloned()
            .collect();
        for opens in &gone {
            self.shown.remove(opens);
        }
        gone
    }

    /// The notifications showing for items that no longer wait, given the
    /// asks and cards waiting now. Each is taken off the shown list.
    pub fn withdrawn<'a>(
        &mut self,
        asks: impl IntoIterator<Item = &'a str>,
        cards: impl IntoIterator<Item = &'a str>,
    ) -> Vec<Opens> {
        let waiting: HashSet<Opens> = asks
            .into_iter()
            .map(|id| Opens::Ask(id.to_string()))
            .chain(cards.into_iter().map(|id| Opens::Card(id.to_string())))
            .collect();
        // Notices are taken away by [`Self::notices_settled`], and hints
        // about permissions by [`Self::permissions`].
        let gone: Vec<Opens> = self
            .shown
            .iter()
            .filter(|opens| matches!(opens, Opens::Ask(_) | Opens::Card(_)))
            .filter(|opens| !waiting.contains(*opens))
            .cloned()
            .collect();
        for opens in &gone {
            self.shown.remove(opens);
        }
        gone
    }

    /// Learns the hints that a Fonso needs a permission on this Mac. Returns
    /// the ones to raise a notification for, each once: those with a request
    /// that is new, while no window of the app is in front (`in_front`) and
    /// none shows for that feature yet. Then the ones to take away, whose
    /// hint no longer shows. The first list is only learned, and a watch
    /// that is lost takes its hints away without forgetting their requests.
    pub fn permissions(&mut self, hints: &Hints, in_front: bool) -> (Vec<Opens>, Vec<Opens>) {
        let shown: Vec<Hint> = hints.shown();
        let new = if hints.known() {
            self.permissions.arrived(shown.iter().flat_map(Hint::ids))
        } else {
            Vec::new()
        };
        let raised: Vec<Opens> = shown
            .iter()
            .filter(|hint| !in_front && hint.ids().any(|id| new.iter().any(|new| new == id)))
            .map(|hint| Opens::ComputerPermissions(hint.feature))
            .filter(|opens| self.shown.insert(opens.clone()))
            .collect();
        let gone: Vec<Opens> = self
            .shown
            .iter()
            .filter(|opens| {
                matches!(opens, Opens::ComputerPermissions(feature)
                    if !shown.iter().any(|hint| hint.feature == *feature))
            })
            .cloned()
            .collect();
        for opens in &gone {
            self.shown.remove(opens);
        }
        (raised, gone)
    }

    /// Forgets that `opens` shows, as when the person opens it.
    pub fn opened(&mut self, opens: &Opens) {
        self.shown.remove(opens);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Ask, AskKind};

    #[test]
    fn questions_keep_code_and_literal_punctuation_in_the_list_and_notification() {
        let mut ask = pending("trail", None, false).ask;
        let source = "Publish **the new plan** for trail_map*?\nCheck `new_route` first.";
        ask.q = source.into();
        let shown = "Publish the new plan for trail_map*? Check new_route first.";
        let quiet = (&crate::model::Thread::Quiet, Default::default());
        let card = crate::panes::asks::ask_card(&ask, None, quiet, false, false, 0);
        assert_eq!(card.label, shown);
        assert_eq!(
            ask_words(&ask, &Why::Asked, &Model::sample(0), None, None).1,
            shown
        );
        assert_eq!(
            notices_panel::words_with_lines(source),
            "Publish the new plan for trail_map*?\nCheck new_route first."
        );
        assert_eq!(ask.q, source);
    }

    fn pending(id: &str, deliver: Option<Deliver>, settled: bool) -> Pending {
        Pending {
            ask: Ask {
                id: id.into(),
                agent: String::new(),
                kind: AskKind::Ask,
                at: 0,
                expires: None,
                q: "Proceed?".into(),
                will: None,
                machine: None,
                context: None,
                why: None,
                scope: None,
                attachments: Vec::new(),
                reviews: Vec::new(),
                answer_photos: false,
                answer: None,
                answer_artifact_ids: Vec::new(),
                answer_attachments: Vec::new(),
                options: Vec::new(),
                default: None,
                form: None,
                thread: Vec::new(),
                facts: Vec::new(),
                recipient: None,
                author_texts: Vec::new(),
                laid_out: Default::default(),
                approval: None,
                label: None,
                secret: None,
                vault: None,
                hire: None,
                kept: None,
                reopening: Default::default(),
            },
            hire_decision: None,
            asker_session: None,
            asker_agent: None,
            head_agent: None,
            settled,
            deliver,
            revision: 1,
            reply_deliver: Vec::new(),
            revision_deliver: None,
            review_notice: None,
        }
    }

    /// Prefrontal tells a burst of answers once and counts its notices, so each
    /// count raises once, and what stood when the app started raises nothing.
    #[test]
    fn answered_notes_raise_once_for_each_notice_sent_to_the_desktop() {
        let with = |seq: u64, deliver| {
            let mut ask = pending("a", Some(Deliver::Desktop), false);
            ask.review_notice = Some(crate::wire::asks::ReviewNotice {
                seq,
                deliver,
                answered: true,
                changed: seq > 2,
            });
            ask
        };
        let raised = |notifier: &mut Notifier, ask: Pending| {
            let raised = notifier.asks([&ask]);
            raised.into_iter().map(|(_, why)| why).collect::<Vec<_>>()
        };
        let mut notifier = Notifier::default();
        assert_eq!(raised(&mut notifier, with(1, Deliver::Desktop)), []);
        assert_eq!(raised(&mut notifier, with(1, Deliver::Desktop)), []);
        let why = Why::Reviewed {
            answered: true,
            changed: false,
        };
        assert_eq!(
            raised(&mut notifier, with(2, Deliver::Desktop)).as_slice(),
            std::slice::from_ref(&why)
        );
        assert_eq!(raised(&mut notifier, with(2, Deliver::Desktop)), []);
        assert_eq!(raised(&mut notifier, with(3, Deliver::Phone)), []);
        let both = Why::Reviewed {
            answered: true,
            changed: true,
        };
        assert_eq!(raised(&mut notifier, with(4, Deliver::Desktop)), [both]);

        let model = Model::sample(0);
        let mut ask = pending("a", None, false).ask;
        ask.agent = model.agents[0].id.clone();
        let (title, body) = ask_words(&ask, &why, &model, None, None);
        assert_eq!(
            title,
            format!("{} answered your notes", model.agents[0].name)
        );
        assert_eq!(body, "Proceed?");
    }

    /// An ask as Prefrontal's read serves it in prefrontal's tagged
    /// `ask-thread-deliver-v1` sample `name`.
    fn served(name: &str) -> Pending {
        let file = match name {
            "reply-undecided" => fixture!("ask-thread-deliver-v1/reply-undecided.json"),
            "reply-phone" => fixture!("ask-thread-deliver-v1/reply-phone.json"),
            "reply-desktop" => fixture!("ask-thread-deliver-v1/reply-desktop.json"),
            "revision-desktop" => fixture!("ask-thread-deliver-v1/revision-desktop.json"),
            "revision-undecided" => fixture!("ask-thread-deliver-v1/revision-undecided.json"),
            _ => panic!("no sample {name}"),
        };
        let sample: serde_json::Value = serde_json::from_str(file).unwrap();
        let body = serde_json::to_vec(&serde_json::json!({ "result": [sample["get"]] })).unwrap();
        let (mut rows, unreadable) = crate::wire::asks::pending(&body).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        rows.remove(0)
    }

    /// A reply Prefrontal pushed to the desktop raises its ask again, once,
    /// with the reply's words. One pushed to the phone, or not decided yet,
    /// raises nothing, and a decision made later still raises.
    #[test]
    fn a_reply_core_pushed_here_raises_its_ask_again() {
        let mut notifier = Notifier::default();
        assert!(notifier.asks(&[]).is_empty());
        // Its arrival went to the phone, and no reply is decided yet.
        assert!(notifier.asks(&[served("reply-undecided")]).is_empty());
        assert!(
            notifier.asks(&[served("reply-phone")]).is_empty(),
            "the second reply went to the phone"
        );
        let desktop = served("reply-desktop");
        assert_eq!(
            notifier.asks(std::slice::from_ref(&desktop)),
            [(
                Opens::Ask(desktop.ask.id.clone()),
                Why::Replied {
                    text: "placeholder-agent-entry-one".into(),
                    at_ms: 1_700_000_000_000,
                }
            )],
            "the first reply, decided last, went to the desktop"
        );
        assert!(notifier.asks(&[desktop]).is_empty(), "a reply raises once");
    }

    /// What Prefrontal pushed before the app saw the ask raises nothing more: a
    /// reply already decided at startup, or one on an ask that raises as it
    /// arrives.
    #[test]
    fn replies_decided_before_the_ask_was_seen_raise_nothing_more() {
        let desktop = served("reply-desktop");
        let mut at_startup = Notifier::default();
        assert!(at_startup.asks(std::slice::from_ref(&desktop)).is_empty());
        assert!(at_startup.asks(std::slice::from_ref(&desktop)).is_empty());
        let mut later = Notifier::default();
        later.asks(&[]);
        assert_eq!(
            later.asks(std::slice::from_ref(&desktop)),
            [(Opens::Ask(desktop.ask.id), Why::Asked)]
        );
    }

    /// Further questions Prefrontal pushed to the desktop raise the ask again;
    /// a change in place pushes nothing, so the decision on the revision
    /// before it raises nothing more.
    #[test]
    fn further_questions_core_pushed_here_raise_the_ask_again() {
        let pushed = served("revision-desktop");
        let mut before = pushed.clone();
        before.revision = 1;
        before.revision_deliver = Some((1, Deliver::Phone));
        let mut notifier = Notifier::default();
        notifier.asks(&[]);
        assert!(
            notifier.asks(&[before]).is_empty(),
            "it arrived on the phone"
        );
        assert_eq!(
            notifier.asks(std::slice::from_ref(&pushed)),
            [(Opens::Ask(pushed.ask.id.clone()), Why::AskedMore)]
        );
        let edited = served("revision-undecided");
        assert_eq!(edited.revision, 3);
        assert!(notifier.asks(&[edited]).is_empty());
    }

    /// A new question can go to a phone for a moment and to the desktop right
    /// after, when no phone can ring. It raises then, once, and never when it
    /// goes the other way.
    #[test]
    fn a_question_sent_here_after_all_raises_then() {
        let sent = |deliver: Option<Deliver>| {
            let mut ask = pending("late", deliver, false);
            ask.revision_deliver = deliver.map(|deliver| (1, deliver));
            ask
        };
        for first in [None, Some(Deliver::Phone), Some(Deliver::Nowhere)] {
            let mut notifier = Notifier::default();
            notifier.asks(&[]);
            assert!(notifier.asks(&[sent(first)]).is_empty(), "{first:?}");
            let here = [sent(Some(Deliver::Desktop))];
            assert_eq!(
                notifier.asks(&here),
                [(Opens::Ask("late".into()), Why::Asked)],
                "{first:?}"
            );
            assert!(notifier.asks(&here).is_empty(), "once, {first:?}");
            assert!(notifier.asks(&[sent(Some(Deliver::Phone))]).is_empty());
        }
        // The first look had its word only on the ask, not by revision.
        let mut notifier = Notifier::default();
        notifier.asks(&[]);
        assert!(
            notifier
                .asks(&[pending("late", Some(Deliver::Phone), false)])
                .is_empty()
        );
        assert_eq!(notifier.asks(&[sent(Some(Deliver::Desktop))]).len(), 1);
        // One that raised as it arrived says nothing more when the same push
        // is told by revision.
        let mut notifier = Notifier::default();
        notifier.asks(&[]);
        assert_eq!(
            notifier
                .asks(&[pending("late", Some(Deliver::Desktop), false)])
                .len(),
            1
        );
        assert!(notifier.asks(&[sent(Some(Deliver::Desktop))]).is_empty());
    }

    /// A card stays followed until Prefrontal decides it or it stops waiting,
    /// and one watch follows at most as many as one lookup may name.
    #[test]
    fn a_card_is_followed_until_core_decides_it() {
        let mut notifier = Notifier::default();
        notifier.cards([]);
        notifier.cards(["decided", "not yet", "answered"]);
        assert_eq!(
            notifier.cards_followed(),
            ["decided", "not yet", "answered"]
        );
        notifier.cards_decided(&[("decided".into(), Deliver::Phone)]);
        assert_eq!(notifier.cards_followed(), ["not yet", "answered"]);
        notifier.cards(["decided", "not yet"]);
        assert_eq!(notifier.cards_followed(), ["not yet"], "answered elsewhere");
        // A decision told again, or one for a card no longer followed,
        // raises nothing.
        assert!(
            notifier
                .cards_decided(&[("decided".into(), Deliver::Desktop)])
                .is_empty()
        );
        let many: Vec<String> = (0..MAX_IDS + 5).map(|n| format!("card-{n}")).collect();
        notifier.cards(many.iter().map(String::as_str));
        assert_eq!(notifier.cards_followed().len(), MAX_IDS);
        assert_eq!(notifier.cards_followed()[0], "card-0", "oldest first");
    }

    #[test]
    fn only_a_new_ask_core_sent_to_the_desktop_raises_one() {
        let mut notifier = Notifier::default();
        let waiting = [pending("old", Some(Deliver::Desktop), false)];
        // What was waiting at startup raises nothing.
        assert!(notifier.asks(&waiting).is_empty());
        let waiting = [
            pending("old", Some(Deliver::Desktop), false),
            pending("here", Some(Deliver::Desktop), false),
            pending("phone", Some(Deliver::Phone), false),
            pending("none", Some(Deliver::Nowhere), false),
            pending("unrecorded", None, false),
            pending("settled", Some(Deliver::Desktop), true),
        ];
        assert_eq!(
            notifier.asks(&waiting),
            [(Opens::Ask("here".into()), Why::Asked)]
        );
        // The same list again raises nothing more.
        assert!(notifier.asks(&waiting).is_empty());
    }

    #[test]
    fn a_new_card_is_looked_up_and_raises_one_only_if_sent_here() {
        let mut notifier = Notifier::default();
        notifier.cards(["old"]);
        assert!(notifier.cards_followed().is_empty(), "waiting at startup");
        notifier.cards(["old", "a", "b"]);
        assert_eq!(notifier.cards_followed(), ["a", "b"]);
        let raised =
            notifier.cards_decided(&[("a".into(), Deliver::Desktop), ("b".into(), Deliver::Phone)]);
        assert_eq!(raised, [Opens::Card("a".into())]);
        assert!(notifier.cards_followed().is_empty());
    }

    /// The recorded cards that replace each other raise once in all, on this
    /// computer and on a paired one, when the first one raised.
    #[test]
    fn a_card_that_replaces_a_raised_one_raises_nothing() {
        use crate::wire::consent::{self, Item, Update};
        let sample: serde_json::Value =
            serde_json::from_str(fixture!("config-plan-waiting-v1/replaced-card.json")).unwrap();
        let sent = |at: usize| {
            let item = serde_json::to_vec(&sample["open_page"]["items"][at]).unwrap();
            match consent::item(&item).unwrap() {
                Item::Changed { card, .. } => Update::Changed(card),
                other => panic!("{other:?}"),
            }
        };
        let list = |approvals: &mut Approvals, computer: Option<&str>, update| {
            match computer {
                Some(at) => approvals.apply_there(at, update),
                None => approvals.apply(update),
            };
        };
        let desktop = |id: &str| [(id.to_owned(), Deliver::Desktop)];
        for computer in [None, Some("studio")] {
            for raised in [true, false] {
                let (mut notifier, mut approvals) = (Notifier::default(), Approvals::default());
                notifier.cards_of(&approvals);
                list(&mut approvals, computer, sent(0));
                notifier.cards_of(&approvals);
                assert_eq!(notifier.cards_followed(), ["el_1"]);
                if raised {
                    assert_eq!(notifier.cards_decided(&desktop("el_1")).len(), 1);
                }
                // The old card goes first, and its notification with it.
                list(&mut approvals, computer, sent(1));
                notifier.cards_of(&approvals);
                assert_eq!(notifier.withdrawn([], []).len(), usize::from(raised));
                let mut told = raised;
                for (at, id) in [(2, "el_2"), (4, "el_3")] {
                    list(&mut approvals, computer, sent(at));
                    notifier.cards_of(&approvals);
                    let expected: &[&str] = if told { &[] } else { &[id] };
                    assert_eq!(notifier.cards_followed(), expected, "{computer:?}");
                    let news = notifier.cards_decided(&desktop(id));
                    assert_eq!(news.is_empty(), told, "{computer:?} {id}");
                    // Once a card raised, the ones after it are quiet.
                    told = true;
                    if at == 2 {
                        list(&mut approvals, computer, sent(3));
                        notifier.cards_of(&approvals);
                    }
                }
            }
        }
        // A card of another computer that names the same id is news.
        let (mut notifier, mut approvals) = (Notifier::default(), Approvals::default());
        notifier.cards_of(&approvals);
        list(&mut approvals, None, sent(0));
        notifier.cards_of(&approvals);
        notifier.cards_decided(&desktop("el_1"));
        list(&mut approvals, Some("studio"), sent(2));
        notifier.cards_of(&approvals);
        assert_eq!(notifier.cards_followed(), ["el_2"]);
    }

    #[test]
    fn an_item_that_stops_waiting_takes_its_notification_away() {
        let mut notifier = Notifier::default();
        notifier.asks(&[]);
        let shown = notifier.asks(&[pending("a", Some(Deliver::Desktop), false)]);
        assert_eq!(shown.len(), 1);
        notifier.cards([]);
        notifier.cards(["c"]);
        notifier.cards_decided(&[("c".into(), Deliver::Desktop)]);
        // Still waiting: nothing to take away.
        assert!(notifier.withdrawn(["a"], ["c"]).is_empty());
        assert_eq!(notifier.withdrawn([], ["c"]), [Opens::Ask("a".into())]);
        assert_eq!(notifier.withdrawn([], []), [Opens::Card("c".into())]);
        assert!(notifier.withdrawn([], []).is_empty());
    }

    /// In prefrontal's `say` notice sample, a notice from a `say` message
    /// alerts here only when prefrontal chose the desktop, without asking
    /// where it went: not for the phone's, not for an info notice, and not
    /// for a keyed update shown in the chat already. Its resolution takes
    /// the notification away.
    #[test]
    fn a_say_notice_alerts_only_where_prefrontal_chose() {
        let sample: serde_json::Value =
            serde_json::from_str(fixture!("say-notice-app-v1/say-notice-app.json")).unwrap();
        let mut notifier = Notifier::default();
        assert!(notifier.notices(&[]).is_empty(), "the watch opens empty");
        let mut raised = Vec::new();
        let mut held = Vec::new();
        for change in sample["watch"]["changes"].as_array().unwrap() {
            held = crate::wire::user_notices::watched_page(change)
                .unwrap()
                .notices;
            raised.push(notifier.notices(&held));
        }
        assert_eq!(
            raised,
            [vec![Opens::Notice(1)], vec![], vec![], vec![], vec![]]
        );
        assert!(
            notifier.notices_followed().is_empty(),
            "a say notice waits on no delivery lookup"
        );
        let unread: Vec<u64> = held
            .iter()
            .filter(|notice| notice.state == State::Unread)
            .map(|notice| notice.id)
            .collect();
        assert_eq!(notifier.notices_settled(&unread), [Opens::Notice(1)]);
        // The list reply names each notice's message. This sample records
        // the handler's body; prefrontal's live reply wraps it in `result`,
        // as the other notice samples show.
        let listed = crate::wire::user_notices::page(
            serde_json::to_string(&serde_json::json!({ "result": sample["list"]["reply"] }))
                .unwrap()
                .as_bytes(),
        )
        .unwrap();
        let said = listed.notices[2].message.as_ref().unwrap();
        assert_eq!(
            (
                said.call_key.as_str(),
                said.deliver.as_str(),
                said.session.as_str()
            ),
            ("say-phone", "phone", "session-example")
        );
        // A keyed notice that moves to a newer message prefrontal sends here
        // alerts again.
        let mut moved = held.clone();
        let message = moved[0].message.as_mut().unwrap();
        message.call_key = "say-again".into();
        message.deliver = "desktop".into();
        moved[0].state = State::Unread;
        assert_eq!(notifier.notices(&moved), [Opens::Notice(1)]);
    }

    /// The recorded `say` notice that Prefrontal chose the desktop for.
    fn said() -> Notice {
        let sample: serde_json::Value =
            serde_json::from_str(fixture!("say-notice-app-v1/say-notice-app.json")).unwrap();
        sample["watch"]["changes"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|change| {
                crate::wire::user_notices::watched_page(change)
                    .unwrap()
                    .notices
            })
            .find(|notice| {
                let message = notice.message.as_ref();
                message.is_some_and(|message| message.deliver == "desktop")
            })
            .unwrap()
    }

    #[test]
    fn a_say_notification_says_its_words_once_and_without_marks() {
        let mut notice = said();
        assert_eq!(
            notice_words(&notice),
            ("release-head".into(), "Review is ready".into())
        );
        let body = "**The release is out.** Three things changed:\n\n- the *order page* takes \
            cards\n- `pickup_days` counts holidays\n- the photos load first\n\nOpen the \
            [notes](https://example.com/notes) when you have a minute; I will watch the numbers \
            tonight and write again tomorrow morning before you start work.";
        notice.title = body.chars().take(60).collect();
        notice.body = Some(body.into());
        let (title, shown) = notice_words(&notice);
        assert_eq!(title, "release-head");
        assert_eq!(
            shown,
            "The release is out. Three things changed: \u{2022} the order page takes cards \
             \u{2022} pickup_days counts holidays \u{2022} the photos load first Open the notes \
             when you have a minute; I will watch the numbers tonight and write again tomorrow \
             morning before you\u{2026}"
        );
        // A title of its own stays, without its marks.
        notice.title = "**Tonight** at nine".into();
        assert_eq!(
            notice_words(&notice).0,
            "release-head \u{b7} Tonight at nine"
        );
    }

    #[test]
    fn a_plain_notification_keeps_its_marks_and_ends_at_a_word() {
        let mut notice = said();
        notice.message = None;
        notice.title = "Build **114** needs input".into();
        notice.body = Some("Line one\nLine two".into());
        assert_eq!(
            notice_words(&notice),
            (
                "release-head \u{b7} Build **114** needs input".into(),
                "Line one\nLine two".into()
            )
        );
        assert_eq!(cut_at_word("one two three", 13), "one two three");
        assert_eq!(cut_at_word("one two three", 12), "one two\u{2026}");
        assert_eq!(cut_at_word("one two three", 7), "one two\u{2026}");
        assert_eq!(cut_at_word("one two three", 8), "one two\u{2026}");
        assert_eq!(cut_at_word("unbroken", 3), "unb\u{2026}");
    }

    #[test]
    fn a_new_pushed_notice_is_looked_up_and_raises_one_only_if_sent_here() {
        let page = crate::wire::user_notices::page(
            &serde_json::to_vec(
                &serde_json::from_str::<serde_json::Value>(fixture!(
                    "notice-app-v1/notice-app.json"
                ))
                .unwrap()["samples"][0]["reply"],
            )
            .unwrap(),
        )
        .unwrap();
        let base = page.notices[0].clone();
        let notice = |id: u64, severity: Severity, state: State, muted: bool| Notice {
            id,
            severity,
            state,
            muted,
            ..base.clone()
        };
        let mut notifier = Notifier::default();
        // What was held at startup raises nothing.
        notifier.notices(&[notice(1, Severity::Urgent, State::Unread, false)]);
        assert!(notifier.notices_followed().is_empty());
        let held = [
            notice(1, Severity::Urgent, State::Unread, false),
            notice(2, Severity::Urgent, State::Unread, false),
            notice(3, Severity::Attention, State::Unread, false),
            notice(4, Severity::Info, State::Unread, false),
            notice(5, Severity::Urgent, State::Unread, true),
            notice(6, Severity::Urgent, State::Read, false),
        ];
        notifier.notices(&held);
        assert_eq!(
            notifier.notices_followed(),
            [2, 3],
            "info, muted and read ones aren't pushed"
        );
        notifier.notices(&held);
        assert_eq!(notifier.notices_followed(), [2, 3], "each is followed once");
        let raised = notifier.notices_decided(&[(2, Deliver::Desktop), (3, Deliver::Phone)]);
        assert_eq!(raised, [Opens::Notice(2)]);
        assert!(notifier.notices_followed().is_empty());
        // One read before Prefrontal decides stops being followed.
        let later = [
            notice(7, Severity::Urgent, State::Unread, false),
            notice(8, Severity::Urgent, State::Unread, false),
        ];
        notifier.notices(&later);
        notifier.notices(&[
            notice(7, Severity::Urgent, State::Read, false),
            notice(8, Severity::Urgent, State::Unread, false),
        ]);
        assert_eq!(notifier.notices_followed(), [8]);
        // An ask list without it doesn't take a notice's notification away.
        assert!(notifier.withdrawn([], []).is_empty());
        assert!(notifier.notices_settled(&[2, 3]).is_empty());
        assert_eq!(notifier.notices_settled(&[3]), [Opens::Notice(2)]);
    }

    #[test]
    fn a_notifications_key_names_what_it_opens() {
        for opens in [
            Opens::Ask("ask-1".into()),
            Opens::Card("card:x".into()),
            Opens::Notice(7),
            Opens::ComputerPermissions(Feature::MailAndMessages),
        ] {
            assert_eq!(Opens::of_key(&opens.key()), Some(opens));
        }
        assert_eq!(Opens::of_key("room:1"), None);
        assert_eq!(Opens::of_key("permission:photos"), None);
    }

    /// A request for a permission raises once, only while no window is in
    /// front, and never for what waited when the app started. Its
    /// notification goes when the request does, or when the person closes
    /// the hint.
    #[test]
    fn a_request_for_a_permission_raises_once_while_no_window_is_in_front() {
        use crate::computer_permissions::test_support::requests;
        let opens = Opens::ComputerPermissions(Feature::ComputerUse);
        let none: (Vec<Opens>, Vec<Opens>) = Default::default();
        let mut hints = Hints::default();
        let mut notifier = Notifier::default();
        assert_eq!(notifier.permissions(&hints, false), none, "no watch yet");
        hints.take(Some(&requests(&[("old", "calendar", &["calendars"])])));
        assert_eq!(notifier.permissions(&hints, false), none, "waited already");
        let old = ("old", "calendar", ["calendars"].as_slice());
        let first = ("r1", "computer-use", ["accessibility"].as_slice());
        hints.take(Some(&requests(&[old, first])));
        assert_eq!(
            notifier.permissions(&hints, false),
            (vec![opens.clone()], vec![])
        );
        assert_eq!(notifier.permissions(&hints, false), none, "once");
        // Another request for the same feature stands behind the same hint.
        let second = ("r2", "computer-use", ["accessibility"].as_slice());
        hints.take(Some(&requests(&[old, first, second])));
        assert_eq!(notifier.permissions(&hints, false), none);
        // The lost watch takes the hint away; the same requests come back
        // without a second notification.
        hints.take(None);
        assert_eq!(
            notifier.permissions(&hints, false),
            (vec![], vec![opens.clone()])
        );
        hints.take(Some(&requests(&[old, first, second])));
        assert_eq!(notifier.permissions(&hints, false), none);
        // The person sees the hint itself while a window is in front, so a
        // request that came then raises nothing later either.
        let third = ("r3", "computer-use", ["accessibility"].as_slice());
        hints.take(Some(&requests(&[old, third])));
        assert_eq!(notifier.permissions(&hints, true), none);
        assert_eq!(notifier.permissions(&hints, false), none);
        let fourth = ("r4", "computer-use", ["accessibility"].as_slice());
        hints.take(Some(&requests(&[old, fourth])));
        assert_eq!(
            notifier.permissions(&hints, false),
            (vec![opens.clone()], vec![])
        );
        // Lists of asks and cards say nothing of it.
        assert!(notifier.withdrawn([], []).is_empty());
        hints.close(Feature::ComputerUse);
        assert_eq!(notifier.permissions(&hints, false), (vec![], vec![opens]));
    }
}
