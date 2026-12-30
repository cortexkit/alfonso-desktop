//! The approvals that wait on the person, and what their title-bar list opens.

use std::borrow::Cow;

use crate::model::{Agent, Ask, AskKind, Model, left_phrase};
use crate::panes::ask_dialog::approval::{
    NO_ASKER, ON_YOUR_PHONE_ROW, headline, phone_only, who_asks,
};
use crate::panes::settings::approval;
use crate::panes::settings::file_change::{self, ApprovalRow};
use crate::wire::{
    consent::{Approvals, served_time::Clock},
    device_approvals::Card,
};

pub const TITLE: &str = "Approvals";
pub const CAPTION: &str = "APPROVALS";
pub const ORDER: &str = "Priority first";
pub const HIGH: &str = "High priority";
pub const REVIEW: &str = "Review";
pub const COMPUTERS: &str = "Answer in Computers";
const SOON_MS: i64 = 5 * 60_000;

#[derive(Clone, Copy)]
pub enum Approval<'a> {
    Card(&'a Ask),
    Device(&'a Card),
    /// A change made in a module's settings file outside the app, which
    /// waits for approval with no deadline.
    Settings(&'a ApprovalRow),
    /// The offer to have changes of the settings wait for the person, on a
    /// computer where that was never turned on or off.
    ProtectSettings,
    /// A paired computer's presence request closed without an answer.
    Presence(&'a PresenceRow),
}

/// A paired computer's request to confirm the person is here, closed with
/// Esc before it was answered: it waits here until it expires, and opens
/// "Confirm it's you" again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresenceRow {
    /// The computer's fingerprint, which picks the link to it.
    pub computer: String,
    pub request_id: String,
    /// "‹who› on ‹computer›", as the dialog names the asker.
    pub who: String,
    pub summary: String,
    pub expires_at_ms: i64,
    /// Short requests use the filing computer's clock; full reviews keep
    /// their existing deadline handling.
    pub clock: Clock,
}

/// A device never shares a keyboard position with a card from a module,
/// even if their producers happen to give the two cards the same id.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Target {
    Ask(String),
    Computers(String),
    /// The waiting settings change, by its plan's digest.
    Settings(String),
    /// The review that turns the settings' protection on.
    ProtectSettings,
    /// A presence request, by its computer and request id.
    Presence(String, String),
}

impl Target {
    pub fn matches(&self, approval: Approval<'_>) -> bool {
        match (self, approval) {
            (Self::Ask(id), Approval::Card(ask)) => *id == ask.id,
            (Self::Computers(id), Approval::Device(card)) => *id == card.id,
            (Self::Settings(digest), Approval::Settings(row)) => *digest == row.digest,
            (Self::ProtectSettings, Approval::ProtectSettings) => true,
            (Self::Presence(computer, id), Approval::Presence(row)) => {
                *computer == row.computer && *id == row.request_id
            }
            _ => false,
        }
    }
}

impl Approval<'_> {
    pub fn high_priority(self) -> bool {
        matches!(self, Self::Card(ask) if ask.approval.as_ref().is_some_and(|info| info.high_priority))
    }

    /// Keep a deadline about to lapse above even a high-priority request.
    /// Within a group the earliest deadline wins, then the oldest filing.
    fn priority(self, now: i64) -> impl Ord + use<> {
        let deadline = self.deadline();
        let created = self.created();
        let group = match deadline {
            Some(at) if at.saturating_sub(now) < SOON_MS => 0,
            _ if self.high_priority() => 1,
            Some(_) => 2,
            None => 3,
        };
        (
            group,
            deadline.is_none(),
            deadline,
            created.is_none(),
            created,
        )
    }

    pub fn target(self) -> Target {
        match self {
            Self::Card(ask) => Target::Ask(ask.id.clone()),
            Self::Device(card) => Target::Computers(card.id.clone()),
            Self::Settings(row) => Target::Settings(row.digest.clone()),
            Self::ProtectSettings => Target::ProtectSettings,
            Self::Presence(row) => Target::Presence(row.computer.clone(), row.request_id.clone()),
        }
    }

    fn deadline(self) -> Option<i64> {
        match self {
            Self::Card(ask) => ask.expires,
            Self::Device(card) => card.due_at,
            Self::Settings(_) | Self::ProtectSettings => None,
            Self::Presence(row) => Some(row.clock.our_time(row.expires_at_ms)),
        }
    }

    fn created(self) -> Option<i64> {
        match self {
            Self::Card(ask) => Some(ask.at),
            Self::Device(card) => card.created_at,
            Self::Settings(_) | Self::ProtectSettings | Self::Presence(_) => None,
        }
    }
}

/// The account may postpone automatically adding or removing a
/// device, so its card stays open until the account stops listing it.
/// `protect` is whether to offer the settings' protection.
pub fn ordered<'a>(
    model: &'a Model,
    devices: &'a [Card],
    settings: Option<&'a ApprovalRow>,
    protect: bool,
    presence: &'a [PresenceRow],
) -> Vec<Approval<'a>> {
    let mut approvals: Vec<_> = model
        .asks
        .iter()
        .filter(|ask| {
            // A head's hire or retire proposal is a question to the person in
            // Prefrontal's asks, but it is decided like an approval.
            (ask.kind == AskKind::Approval || ask.hire.is_some())
                && ask.expires.is_none_or(|at| at > model.now)
        })
        .map(Approval::Card)
        .chain(devices.iter().map(Approval::Device))
        .chain(settings.map(Approval::Settings))
        .chain(protect.then_some(Approval::ProtectSettings))
        .chain(presence.iter().map(Approval::Presence))
        .collect();
    approvals.sort_by_key(|card| card.priority(model.now));
    approvals
}

/// Navigation only. The identity excludes the countdown and number of
/// other approvals: neither changes which request a press would open.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Review {
    pub agent: String,
    pub computer: Option<String>,
    pub id: String,
    pub round: u64,
    pub created: i64,
}

impl Review {
    /// Whether this is still a card the person can open, while this
    /// computer's clock says `now`.
    pub fn is_current(&self, cards: &Approvals, now: i64) -> bool {
        let now = cards.clock_of(&self.id).their_time(now);
        cards.computer_of(&self.id) == self.computer.as_deref()
            && cards.cards.get(&self.id).is_some_and(|card| {
                let asker = card.agent.as_deref().or(card.author_agent.as_deref());
                asker == Some(self.agent.as_str())
                    && card.round == self.round
                    && card.created_at == self.created
                    && card.state == "pending"
                    && card.expires_at.map_or(card.high_priority, |at| at > now)
            })
    }
}

pub struct Header {
    pub review: Review,
    pub title: String,
    pub target: Option<String>,
    pub time: Option<Time>,
    pub more: Option<String>,
}

impl Header {
    pub fn spoken_label(&self) -> String {
        let mut words = format!("Review approval: {}", self.title);
        for part in [
            self.target.as_deref(),
            self.time.as_ref().map(|t| t.words.as_str()),
            self.more.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            words.push_str(", ");
            words.push_str(part);
        }
        words
    }
}

/// A chat shows just its first timed or high-priority approval, in panel order.
/// No per-chat copy of the sorted fleet list is needed.
pub fn for_chat(model: &Model, agent: &str) -> Option<Header> {
    if agent.is_empty() {
        return None;
    }
    let mut count = 0;
    let ask = model
        .asks
        .iter()
        .filter(|ask| {
            ask.kind == AskKind::Approval
                && ask.agent == agent
                && ask.approval.as_ref().is_some_and(|info| {
                    ask.expires
                        .map_or(info.high_priority, |deadline| deadline > model.now)
                })
        })
        .inspect(|_| count += 1)
        .min_by_key(|ask| Approval::Card(ask).priority(model.now))?;
    let info = ask.approval.as_ref()?;
    let title = ask
        .label
        .as_deref()
        .filter(|title| !title.trim().is_empty())
        .unwrap_or(&ask.q)
        .to_owned();
    let target = info
        .target
        .as_ref()
        .filter(|value| !value.trim().is_empty() && **value != title)
        .cloned();
    Some(Header {
        review: Review {
            agent: agent.to_owned(),
            computer: info.computer.clone(),
            id: ask.id.clone(),
            round: info.round,
            created: ask.at,
        },
        title,
        target,
        time: ask.expires.map(|at| time(at, model.now)),
        more: match count {
            1 => None,
            2 => Some("1 more approval".into()),
            _ => Some(format!("{} more approvals", count - 1)),
        },
    })
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct Time {
    pub words: String,
    pub soon: bool,
}

fn time(at: i64, now: i64) -> Time {
    Time {
        words: left_phrase(at, now),
        soon: at.saturating_sub(now) < SOON_MS,
    }
}

/// Only a deadline still to come can make the title-bar button urgent.
pub fn soonest(approvals: &[Approval<'_>], now: i64) -> Option<Time> {
    approvals
        .iter()
        .filter_map(|approval| approval.deadline())
        .find(|&at| at > now && at.saturating_sub(now) < SOON_MS)
        .map(|at| time(at, now))
}

pub fn ask_label(count: usize) -> String {
    format!("{count} {}", if count == 1 { "Ask" } else { "Asks" })
}

pub fn button_label(count: usize) -> String {
    format!("{count} {}", if count == 1 { "Approval" } else { TITLE })
}

pub fn spoken_label(count: usize, soon: Option<&Time>) -> String {
    let approvals = if count == 1 { "approval" } else { "approvals" };
    let label = format!("{count} {approvals} waiting");
    soon.map_or_else(|| label.clone(), |time| format!("{label}, {}", time.words))
}

/// The reached card is identified by id, not by its place in deadline order.
#[derive(Default)]
pub struct Panel {
    pub reached: Option<Target>,
}

impl Panel {
    pub fn new(approvals: &[Approval<'_>], keyboard: bool) -> Self {
        Self {
            reached: approvals
                .first()
                .filter(|_| keyboard)
                .map(|approval| approval.target()),
        }
    }

    pub fn index(&self, approvals: &[Approval<'_>]) -> Option<usize> {
        let reached = self.reached.as_ref()?;
        approvals
            .iter()
            .position(|&approval| reached.matches(approval))
    }

    pub fn step(&mut self, approvals: &[Approval<'_>], by: isize) -> Option<usize> {
        let at = super::notices_panel::step_from_index(approvals.len(), self.index(approvals), by)?;
        self.reached = Some(approvals[at].target());
        Some(at)
    }

    pub fn pick(&self, approvals: &[Approval<'_>]) -> Option<Target> {
        self.index(approvals).map(|at| approvals[at].target())
    }
}

/// The mark and words on a row. It only navigates; answering takes place
/// with the full card in view.
pub enum Mark<'a> {
    Alfonso(&'a Agent),
    Flow,
    Device,
    Module,
    /// The app's own Settings.
    Settings,
    /// A paired computer's request to confirm the person is here.
    Presence,
}

pub struct Row<'a> {
    pub mark: Mark<'a>,
    pub who: std::borrow::Cow<'a, str>,
    pub kind: &'a str,
    pub question: std::borrow::Cow<'a, str>,
    /// Who asks for what, on a request for access: every such card asks the
    /// same question. On a change of the settings, that it waits.
    pub about: Option<String>,
    pub time: Option<Time>,
    pub high_priority: bool,
    /// Where the row takes the person, when that isn't the card itself:
    /// [`COMPUTERS`] or [`file_change::ROW_LINK`].
    pub link: Option<&'static str>,
}

impl Row<'_> {
    /// The row's first line: who asks, then what kind of approval it is,
    /// unless the question below already says it in the same words.
    pub fn byline(&self) -> String {
        if self.repeats_kind() {
            self.who.to_string()
        } else {
            format!("{} \u{b7} {}", self.who, self.kind)
        }
    }

    fn repeats_kind(&self) -> bool {
        self.kind.trim() == self.question.trim()
    }

    pub fn spoken_label(&self) -> String {
        let mut words = if self.repeats_kind() {
            format!("{}: {}", self.who, self.question)
        } else {
            format!("{}, {}: {}", self.who, self.kind, self.question)
        };
        if let Some(about) = &self.about {
            words.push_str(if words.ends_with(['?', '.', '!']) {
                " "
            } else {
                ". "
            });
            words.push_str(about);
        }
        if let Some(time) = &self.time {
            words.push_str(", ");
            words.push_str(&time.words);
        }
        if self.high_priority {
            words.push_str(", ");
            words.push_str(HIGH);
        }
        if let Some(link) = self.link {
            // A question's own mark ends it; anything else takes a full stop.
            words.push_str(if words.ends_with(['?', '.', '!']) {
                " "
            } else {
                ". "
            });
            words.push_str(link);
        }
        words
    }
}

/// `there` is the paired computer whose list holds the approval, by the name
/// the app shows for it: none for this computer's. `lines` counts the lines
/// a text takes at the approval dialog's headline size and width, so a
/// card's row shows the headline its dialog shows. `settings_here` says
/// whether this computer can approve the settings plan of a card.
pub fn row<'a>(
    model: &'a Model,
    cards: &'a Approvals,
    approval: Approval<'a>,
    zone: crate::clock::Zone,
    there: Option<&str>,
    lines: &dyn Fn(&str) -> usize,
    settings_here: &dyn Fn(&str) -> bool,
) -> Row<'a> {
    let time = approval
        .deadline()
        .filter(|&at| at > model.now)
        .map(|at| time(at, model.now));
    match approval {
        Approval::Card(ask) => {
            let card = cards.cards.get(&ask.id);
            let agent = model.agent(&ask.agent);
            let mark = if let Some(agent) = agent {
                Mark::Alfonso(agent)
            } else if card.is_some_and(|card| card.kind.starts_with("flow_")) {
                Mark::Flow
            } else {
                Mark::Module
            };
            // Who asks, in the words the card's dialog and notification use.
            let who = who_asks(card, agent.map(|agent| agent.name.as_str()), there)
                .map_or(Cow::Borrowed(NO_ASKER), Cow::Owned);
            // A permission's kind is the question of its review, which says
            // more of a saved login than the title the card came with.
            let kind = card
                .map(|card| {
                    card.grant_text()
                        .map_or(card.title.as_str(), |(title, _)| title)
                })
                .or(ask.label.as_deref())
                .filter(|title| !title.trim().is_empty())
                .or_else(|| ask.hire.as_ref().map(proposal_kind))
                .unwrap_or("Approval");
            // The card's headline, as its dialog shows it: a prompt too long
            // to be the headline gives way to the card's title. A card with
            // lists asks its title there.
            let question = match card {
                // A command card's dialog always asks the same question.
                Some(card) if card.sandbox_escape.is_some() => {
                    crate::wire::consent::sandbox_escape::TITLE
                }
                Some(card)
                    if card.kind == crate::recovery_transfer_card::KIND
                        && card.recovery_transfer.is_some() =>
                {
                    card.title.as_str()
                }
                Some(card) if ask.q == card.prompt && card.picks.is_some() => card.title.as_str(),
                // A typed-text ask names the field, not the action. Use
                // the same headline here as in the dialog.
                Some(card) if ask.q == card.prompt || !card.inputs.is_empty() => {
                    headline(card, lines).headline
                }
                _ => ask.q.as_str(),
            };
            // A card only the phone can answer says so where the time left
            // would be.
            let time = match card.and_then(|card| phone_only(card, settings_here(&card.id))) {
                Some(_) => Some(Time {
                    words: ON_YOUR_PHONE_ROW.into(),
                    soon: false,
                }),
                None => time,
            };
            Row {
                mark,
                who,
                kind,
                question: question.into(),
                about: card
                    .and_then(|card| card.grant_review())
                    .and_then(|review| access(review.rows())),
                time,
                high_priority: approval.high_priority(),
                link: None,
            }
        }
        Approval::Device(card) => {
            let (kind, reason) = super::needs::account_words(card);
            let question = format!("{} {reason}", super::device_approvals::quoted(card));
            let time = time.or_else(|| {
                card.hold.as_ref()?;
                super::device_approvals::deadline(card, model.now, zone)
                    .map(|words| Time { words, soon: false })
            });
            Row {
                mark: Mark::Device,
                who: "Your account".into(),
                kind,
                question: question.into(),
                about: None,
                time,
                high_priority: false,
                link: Some(COMPUTERS),
            }
        }
        Approval::Settings(change) => Row {
            mark: change
                .agent
                .as_deref()
                .and_then(|agent| model.agent(agent))
                .map_or(Mark::Settings, Mark::Alfonso),
            // The question names who changed them, so the line above it only
            // says what kind of approval this is.
            who: file_change::ROW_KIND.into(),
            kind: &change.question,
            question: change.question.as_str().into(),
            about: Some(change.about.to_owned()),
            time: None,
            high_priority: false,
            link: Some(file_change::ROW_LINK),
        },
        Approval::ProtectSettings => Row {
            mark: Mark::Settings,
            who: file_change::ROW_WHO.into(),
            // The question says what kind of row it is.
            kind: approval::INVITE_TITLE,
            question: approval::INVITE_TITLE.into(),
            about: Some(approval::INVITE_ABOUT.to_owned()),
            time: None,
            high_priority: false,
            link: Some(file_change::ROW_LINK),
        },
        Approval::Presence(request) => Row {
            mark: Mark::Presence,
            who: request.who.as_str().into(),
            kind: super::approval_key::DIALOG_TITLE,
            question: request.summary.as_str().into(),
            about: None,
            time,
            high_priority: false,
            link: None,
        },
    }
}

/// What a request for access is about: who gets it, as whom and where, from
/// the same checked rows its dialog lists. Several are only counted, over
/// every record the card carries.
fn access<'a>(mut rows: impl Iterator<Item = &'a crate::grant_review::CardRow>) -> Option<String> {
    let row = rows.next()?;
    let others = rows.count();
    if others > 0 {
        return Some(format!("{} permissions", others + 1));
    }
    let mut names = vec![row.holder.name.as_str(), row.subject.name.as_str()];
    names.extend(
        row.resource
            .as_ref()
            .map(|resource| resource.label.as_str()),
    );
    names.retain(|name| !name.trim().is_empty());
    names.dedup();
    (!names.is_empty()).then(|| names.join(" \u{b7} "))
}

/// What a proposal's row calls it.
fn proposal_kind(decision: &crate::wire::hire::Decision) -> &'static str {
    match decision {
        crate::wire::hire::Decision::Hire(_) => "Proposes a hire",
        crate::wire::hire::Decision::Retire { .. } => "Proposes a retirement",
    }
}

#[cfg(test)]
mod clock_tests;
#[cfg(test)]
mod elsewhere_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::NeedsOrder;
    use crate::panes::needs::{self, Body, NeedsLayout, NeedsSettings, ReadState, Room};
    use crate::wire::device_approvals::tests::sample_cards;

    fn waiting() -> (Model, Vec<Card>) {
        let mut model = Model::sample(0);
        model.now = 1_000;
        let agent = &mut model.agents[0];
        agent.pending = Some(104);
        let mut base = model.asks[0].clone();
        base.agent = agent.id.clone();
        let ask = |id: &str, kind, at, expires, owned: bool| {
            let mut ask = base.clone();
            ask.id = id.into();
            ask.kind = kind;
            ask.at = at;
            ask.expires = expires;
            if !owned {
                ask.agent.clear();
            }
            ask
        };
        use AskKind::{Approval, Ask};
        model.asks = vec![
            ask("ordinary", Ask, 500, None, true),
            ask("owned-approval", Approval, 200, Some(361_000), true),
            ask("soon", Approval, 600, Some(181_000), false),
            ask("no-deadline-older", Approval, 300, None, false),
            ask("no-deadline-newer", Approval, 400, None, false),
        ];
        let mut devices = sample_cards();
        devices[0].id = "device".into();
        devices[0].due_at = Some(301_000);
        devices[1].id = "removal".into();
        devices[1].due_at = Some(481_000);
        (model, devices)
    }

    #[test]
    fn asks_total_excludes_approvals_but_rail_need_keeps_them() {
        let (mut model, _) = waiting();
        let mut unplaced = model.asks[0].clone();
        unplaced.agent.clear();
        model.asks.push(unplaced);
        let agent = model.agents[0].id.as_str();
        assert_eq!(model.asks_total(), 105);
        assert_eq!(model.needs(agent), 105);
        assert_eq!(model.need_counts()[agent], 105);
        assert_eq!(model.needs_total(), 109);
    }

    #[test]
    fn the_panel_and_chat_share_one_priority_order_and_only_real_deadlines_count_down() {
        use crate::wire::consent::{self, Update};
        use serde_json::json;
        let mut model = Model::sample(0);
        model.now = 1_000;
        let mut approvals = Approvals::default();
        let mut all = Vec::new();
        for (id, agent, at, urgency, expiry) in [
            ("routine", "first", 1, None, None),
            ("routine2", "first", 2, Some("normal"), None),
            ("earliest", "first", 8, None, Some(99_000)),
            ("later", "first", 7, Some("normal"), Some(301_000)),
            ("new", "first", 9, Some("high"), None),
            ("original", "first", 3, Some("high"), None),
            ("unknown", "first", 4, Some("future"), None),
            ("ended", "first", 5, Some("high"), Some(1_000)),
            ("unrelated", "second", 10, Some("high"), Some(100_000)),
            ("service", "", 6, Some("normal"), Some(120_000)),
        ] {
            let mut raw = json!({"elicitationId":id,"kind":"consent","title":id,"state":"pending",
                "subject":{"agentId":agent},"createdAtMs":at,"options":[], "expiresAtMs":expiry});
            if let Some(value) = urgency {
                raw["urgency"] = json!(value);
            }
            all.push(consent::card(&raw).unwrap());
        }
        approvals.apply(Update::All(all));
        model.asks = approvals
            .cards
            .values()
            .map(crate::live::tests_approval)
            .collect();
        let ids = |model: &Model| {
            ordered(model, &[], None, false, &[])
                .into_iter()
                .map(|a| a.target())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            ids(&model),
            [
                "earliest",
                "unrelated",
                "service",
                "original",
                "new",
                "later",
                "routine",
                "routine2",
                "unknown"
            ]
            .map(|s| Target::Ask(s.into()))
        );
        let header = for_chat(&model, "first").unwrap();
        assert_eq!(header.review.id, "earliest");
        assert_eq!(header.more.as_deref(), Some("3 more approvals"));
        assert!(header.time.unwrap().soon);
        assert!(for_chat(&model, "").is_none());
        assert_eq!(for_chat(&model, "second").unwrap().review.id, "unrelated");
        assert!(for_chat(&model, "third").is_none());
        model
            .asks
            .retain(|ask| ask.expires.is_none_or(|at| at >= 301_000));
        let header = for_chat(&model, "first").unwrap();
        assert_eq!(header.review.id, "original");
        assert!(header.time.is_none());
        assert_eq!(header.more.as_deref(), Some("2 more approvals"));
        assert_eq!(ids(&model)[0], Target::Ask("original".into()));
        model.now += 1;
        assert_eq!(ids(&model)[0], Target::Ask("later".into()));
        assert_eq!(for_chat(&model, "first").unwrap().review.id, "later");
    }

    #[test]
    fn approvals_are_ordered_by_deadline_not_age() {
        let (model, devices) = waiting();
        let shown = ordered(&model, &devices, None, false, &[]);
        use Target::{Ask, Computers};
        assert_eq!(
            shown.iter().map(|card| card.target()).collect::<Vec<_>>(),
            [
                Ask("soon".into()),
                Computers("device".into()),
                Ask("owned-approval".into()),
                Computers("removal".into()),
                Ask("no-deadline-older".into()),
                Ask("no-deadline-newer".into()),
            ]
        );
        assert_eq!(soonest(&shown, model.now).unwrap().words, "3m left");
    }

    /// A change made in a settings file waits with no deadline, after every
    /// card that has one, and its row says where it opens.
    #[test]
    fn a_waiting_settings_change_is_one_row_with_no_deadline() {
        let (model, devices) = waiting();
        let change = ApprovalRow {
            digest: "sha256:change".into(),
            question: "Cedar changed 3 settings".into(),
            about: "They don\u{2019}t count until you approve them.",
            agent: None,
        };
        let shown = ordered(&model, &devices, Some(&change), false, &[]);
        assert_eq!(
            shown.last().map(|approval| approval.target()),
            Some(Target::Settings("sha256:change".into()))
        );
        assert_eq!(
            shown
                .iter()
                .filter(|approval| matches!(approval, Approval::Settings(_)))
                .count(),
            1
        );
        let cards = Approvals::default();
        let row = row(
            &model,
            &cards,
            *shown.last().unwrap(),
            crate::clock::Zone::Utc,
            None,
            &|_| 1,
            &|_| false,
        );
        assert!(matches!(row.mark, Mark::Settings));
        assert_eq!(row.time, None);
        assert_eq!(row.byline(), "Settings change");
        assert_eq!(
            row.spoken_label(),
            "Settings change: Cedar changed 3 settings. They don\u{2019}t count until \
             you approve them. Review in Settings"
        );
        assert_eq!(soonest(&shown, model.now).unwrap().words, "3m left");

        // The Fonso that made the change alone has its creature on the row.
        let mut change = change;
        change.agent = Some(model.agents[0].id.clone());
        let shown = ordered(&model, &devices, Some(&change), false, &[]);
        let by_one = row_of(&model, &cards, *shown.last().unwrap());
        assert!(matches!(by_one.mark, Mark::Alfonso(agent) if agent.id == model.agents[0].id));
    }

    fn row_of<'a>(model: &'a Model, cards: &'a Approvals, approval: Approval<'a>) -> Row<'a> {
        let zone = crate::clock::Zone::Utc;
        row(model, cards, approval, zone, None, &|_| 1, &|_| false)
    }

    #[test]
    fn the_offer_to_protect_the_settings_is_the_last_row_and_names_itself_once() {
        let (model, devices) = waiting();
        let shown = ordered(&model, &devices, None, true, &[]);
        let last = *shown.last().unwrap();
        assert_eq!(last.target(), Target::ProtectSettings);
        assert!(last.target().matches(last));
        let cards = Approvals::default();
        let row = row_of(&model, &cards, last);
        assert_eq!(row.byline(), "Settings");
        assert_eq!(
            row.spoken_label(),
            "Settings: Protect your settings? Programs and Fonsos can change them on this \
             computer without asking you. Review in Settings"
        );
        assert!(row.time.is_none());
        let without = ordered(&model, &devices, None, false, &[]);
        assert_eq!(without.len() + 1, shown.len());
    }

    #[test]
    fn a_heads_proposal_waits_among_the_approvals() {
        let (mut model, _) = waiting();
        model.asks[0].hire = Some(crate::wire::hire::Decision::Retire {
            agent: "agent_00000004".into(),
            name: "hiree".into(),
        });
        let shown = ordered(&model, &[], None, false, &[]);
        let proposal = shown
            .iter()
            .find(|card| card.target() == Target::Ask("ordinary".into()))
            .copied()
            .expect("the proposal is listed");
        let cards = Approvals::default();
        let row = row(
            &model,
            &cards,
            proposal,
            crate::clock::Zone::Utc,
            None,
            &|_| 1,
            &|_| false,
        );
        assert_eq!(row.kind, "Proposes a retirement");
    }

    #[test]
    fn a_request_for_access_says_who_asks_for_what() {
        let suite: serde_json::Value =
            serde_json::from_str(fixture!("grant-card-v2.3/cases.json")).unwrap();
        let about = |case: usize| {
            let reply = serde_json::to_vec(&suite["cases"][case]["get"]["reply"]).unwrap();
            let card = crate::wire::consent::card_from_bytes(&reply).unwrap();
            let review = card.grant_review().expect("the card can be reviewed");
            let about = access(review.rows());
            let rows: Vec<_> = review.rows().collect();
            (about.unwrap(), rows.len(), rows[0].clone())
        };
        let (words, rows, only) = about(2);
        assert_eq!(rows, 1);
        let place = only.resource.unwrap().label;
        assert_eq!(
            words,
            format!(
                "{} \u{b7} {} \u{b7} {place}",
                only.holder.name, only.subject.name
            )
        );
        let (words, rows, _) = about(0);
        assert_eq!(words, format!("{rows} permissions"));
        assert!(rows > 1);

        let row = Row {
            mark: Mark::Module,
            who: "Credential Vault".into(),
            kind: "Allow this access?",
            question: "Allow this access?".into(),
            about: Some("Bot \u{b7} repository".into()),
            time: None,
            high_priority: false,
            link: None,
        };
        assert_eq!(
            row.spoken_label(),
            "Credential Vault: Allow this access? Bot \u{b7} repository"
        );
    }

    #[test]
    fn the_reached_approval_stays_selected_when_a_nearer_card_arrives() {
        let (model, devices) = waiting();
        let mut shown = ordered(&model, &devices, None, false, &[]);
        let first = shown.remove(0);
        let mut panel = Panel::new(&shown, true);
        let picked = panel.pick(&shown);
        shown.insert(0, first);
        assert_eq!(panel.index(&shown), Some(1));
        assert_eq!(panel.pick(&shown), picked);
        panel.step(&shown, 1);
        assert_eq!(
            panel.pick(&shown),
            Some(Target::Ask("owned-approval".into()))
        );
    }

    #[test]
    fn every_asks_form_and_its_navigation_exclude_approvals() {
        let (model, _) = waiting();
        let mut state = needs::State::default();
        state.pick(0);
        for (height, layout) in [
            (60., NeedsLayout::Columns),
            (150., NeedsLayout::Columns),
            (500., NeedsLayout::Columns),
            (500., NeedsLayout::Grouped),
        ] {
            let settings = NeedsSettings {
                layout,
                order: NeedsOrder::OldestFirst,
            };
            let view = needs::shown(
                &model,
                settings,
                &state,
                Room {
                    size: [1100., height],
                    head: 32.,
                    end: 14.,
                    gutter: 14.,
                    gap: 10.,
                    card_y: 10.,
                },
                ReadState {
                    read: true,
                    failed: None,
                },
            );
            assert_eq!(view.count.as_deref(), Some("1"));
            assert_eq!(view.navigation.account_cards, 0);
            assert_eq!(
                state.picked(&model, settings.order, &view.navigation),
                Some(needs::Pick::Ask("ordinary"))
            );
            match view.body {
                Body::Counts(counts) => {
                    assert_eq!(counts.total, "1");
                    assert_eq!(counts.by_alfonso.len(), 1);
                    assert_eq!(counts.by_alfonso[0].1, "104");
                }
                Body::Strip { cards, .. } => assert_eq!(cards.len(), 1),
                Body::Tall { groups, .. } => {
                    assert_eq!(groups.len(), 1, "no group made up only of approvals");
                    assert_eq!(groups[0].cards.len(), 1);
                }
            }
        }
    }

    #[test]
    fn expired_module_cards_leave_but_the_account_may_hold_a_device_open() {
        let (mut model, mut devices) = waiting();
        model.now = 301_000;
        devices[0].hold = Some("held".into());
        let approvals = ordered(&model, &devices, None, false, &[]);
        assert!(
            !approvals
                .iter()
                .any(|approval| approval.target() == Target::Ask("soon".into()))
        );
        let store = Approvals::default();
        let view = row(
            &model,
            &store,
            approvals[0],
            crate::clock::Zone::Local,
            None,
            &|_| 1,
            &|_| false,
        );
        assert_eq!(view.link, Some(COMPUTERS));
        assert!(view.time.unwrap().words.contains("at the earliest"));
        assert_eq!(soonest(&approvals, model.now).unwrap().words, "1m left");
    }
}
