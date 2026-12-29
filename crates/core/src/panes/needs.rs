//! The fleet's Asks pane: what fits, what it says and where its keys go.

use crate::model::{Agent, Ask, Model, NeedsOrder, Source, ago};
use crate::panes::empty::Empty;
use crate::wire::asks::Asks;
use crate::wire::consent::Approvals;
use crate::wire::device_approvals::{Card as DeviceCard, DeviceApprovals, Kind};

use super::asks::CardFit;

pub const TITLE: &str = "Asks";
/// The id saved files and window history use for the Asks place. It keeps the
/// earlier display name so a window that showed it still resolves, while the
/// place itself shows [`TITLE`].
pub const SAVED_PLACE_ID: &str = "Needs you";
/// A permission request can still be waiting in Approvals when Asks is empty.
pub fn no_questions() -> Empty {
    Empty::new(
        "No open questions",
        "Your Fonsos’ questions and reviews appear here. For permission requests, open Approvals.",
        "No open questions.",
    )
}

fn nothing_waits() -> Empty {
    Empty::new(
        "Nothing waits on you",
        "Asks, approvals and reviews your Fonsos send you show here.",
        "Nothing waits on you.",
    )
}
pub const SETTINGS_FILE: &str = "needs.json";
pub const LAYOUT_KEY: &str = "c";
pub const ORDER_KEY: &str = "o";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NeedsLayout {
    #[default]
    Columns,
    Grouped,
}

/// The choices are shared by all Needs panes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NeedsSettings {
    /// A file without a layout starts with one column per Alfonso.
    #[serde(default)]
    pub layout: NeedsLayout,
    /// A file without an order keeps the oldest ordinary asks first.
    #[serde(default)]
    pub order: NeedsOrder,
}

#[derive(Clone, Copy)]
pub enum Switch {
    Layout,
    Order,
}

impl NeedsSettings {
    pub fn toggle(&mut self, switch: Switch) {
        match switch {
            Switch::Layout => {
                self.layout = match self.layout {
                    NeedsLayout::Columns => NeedsLayout::Grouped,
                    NeedsLayout::Grouped => NeedsLayout::Columns,
                };
            }
            Switch::Order => {
                self.order = match self.order {
                    NeedsOrder::OldestFirst => NeedsOrder::NewestFirst,
                    NeedsOrder::NewestFirst => NeedsOrder::OldestFirst,
                };
            }
        }
    }

    pub fn options(self, switch: Switch) -> [(&'static str, bool); 2] {
        match switch {
            Switch::Layout => [
                ("Columns", self.layout == NeedsLayout::Columns),
                ("Grouped", self.layout == NeedsLayout::Grouped),
            ],
            Switch::Order => [
                ("Oldest first", self.order == NeedsOrder::OldestFirst),
                ("Newest first", self.order == NeedsOrder::NewestFirst),
            ],
        }
    }
}

/// The measured pane and the space its front end gives the header and padding.
#[derive(Clone, Copy)]
pub struct Room {
    pub size: [f32; 2],
    pub head: f32,
    pub end: f32,
    pub gutter: f32,
    pub gap: f32,
    pub card_y: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Counts,
    Strip,
    Columns,
    Grouped,
}

impl Form {
    pub fn for_room(room: Room, layout: NeedsLayout) -> Self {
        if room.row_height() < CardFit::min_height(room.card_y) {
            Self::Counts
        } else if room.size[1] < 300. {
            Self::Strip
        } else {
            match layout {
                NeedsLayout::Columns => Self::Columns,
                NeedsLayout::Grouped => Self::Grouped,
            }
        }
    }

    pub fn lists_account(self) -> bool {
        matches!(self, Self::Columns | Self::Grouped)
    }
}

const STRIP_CARD_MIN: f32 = 280.;
const GRID_CARD_MIN: f32 = 260.;
const COLUMN_WIDTH: f32 = 300.;

impl Room {
    fn row_height(self) -> f32 {
        // The row loses its header, the bottom padding, and the pane border.
        self.size[1] - self.head - self.end - 2.
    }

    /// Spread whole cards evenly so the last card ends at the gutter.
    fn shared_width(self, min: f32) -> f32 {
        let room = (self.size[0] - 2. * self.gutter).max(min);
        let fit = ((room + self.gap) / (min + self.gap)).floor().max(1.);
        (room - (fit - 1.) * self.gap) / fit
    }

    fn strip_card_width(self) -> f32 {
        self.shared_width(STRIP_CARD_MIN)
    }
}

#[derive(Clone, Copy, Default)]
pub struct Readings<'a> {
    pub asks: ReadState<'a>,
    pub approvals: ReadState<'a>,
    pub account: ReadState<'a>,
}

impl<'a> Readings<'a> {
    pub fn held(asks: &'a Asks, approvals: &'a Approvals, account: &'a DeviceApprovals) -> Self {
        Self {
            asks: ReadState::asks(asks),
            approvals: ReadState {
                read: approvals.read,
                failed: approvals.failed.as_deref(),
            },
            account: ReadState {
                read: matches!(account.read, Some(Ok(_))),
                failed: account
                    .failed
                    .as_deref()
                    .or_else(|| account.read.as_ref()?.as_ref().err().map(String::as_str)),
            },
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct ReadState<'a> {
    pub read: bool,
    pub failed: Option<&'a str>,
}

impl<'a> ReadState<'a> {
    pub fn asks(asks: &'a Asks) -> Self {
        Self {
            read: asks.pending.read,
            failed: asks.pending.failed.as_deref(),
        }
    }
}

/// Words to use instead of claiming an empty result. When more than one source
/// fails, name the first one in list order. A sample needs no reads.
pub fn pending_notice<'a>(source: Source, reads: &[ReadState<'a>]) -> Option<&'a str> {
    if source == Source::Sample {
        return None;
    }
    reads
        .iter()
        .find_map(|read| read.failed)
        .or_else(|| reads.iter().any(|read| !read.read).then_some("Reading…"))
}

pub struct View {
    pub body: Body,
    pub count: Option<String>,
    pub empty: Option<Empty>,
    /// Only an otherwise empty pane replaces its body with these words.
    pub notice: Option<String>,
    pub navigation: Navigation,
}

pub enum Body {
    Counts(Counts),
    Strip {
        width: f32,
        fit: CardFit,
        cards: Vec<Item>,
    },
    Tall {
        form: Form,
        width: f32,
        fit: CardFit,
        groups: Vec<Group>,
    },
}

pub struct Counts {
    pub total: String,
    pub by_alfonso: Vec<(Agent, String)>,
    pub oldest: Option<String>,
}

pub struct Group {
    pub key: String,
    pub heading: Heading,
    pub cards: Vec<Item>,
}

pub enum Heading {
    Alfonso {
        agent: Box<Agent>,
        count: String,
        open: &'static str,
        label: String,
    },
    Caption(String),
}

pub struct Item {
    pub index: usize,
    pub reached: bool,
    pub card: Card,
}

pub enum Card {
    Ask { ask: Box<Ask>, who: bool },
    Account(AccountCard),
}

pub struct AccountCard {
    pub index: usize,
    pub name: String,
    pub reason: &'static str,
    pub open: &'static str,
    pub label: String,
}

impl AccountCard {
    fn new(index: usize, card: &DeviceCard) -> Self {
        // The device's name was chosen by whoever enrolled it, not by the app.
        let name = super::device_approvals::quoted(card);
        let (_, reason) = account_words(card);
        let open = "Answer in Computers ›";
        let label = format!("{name} {reason}. {open}");
        Self {
            index,
            name,
            reason,
            open,
            label,
        }
    }
}

pub(super) fn account_words(card: &DeviceCard) -> (&'static str, &'static str) {
    match card.kind {
        Kind::Join if card.computer_pair => ("New computer", "wants to join your account"),
        Kind::Join => ("New device", "wants to join your account"),
        Kind::Removal => ("Approval", "is being removed from your account"),
    }
}

/// Forms below a full column still use a single list of cursor positions,
/// even when a grouped section wraps across two or more visual rows.
#[derive(Default)]
pub struct Navigation {
    columns: Vec<usize>,
    pub account_cards: usize,
    include_approvals: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reached {
    pub index: usize,
    pub column: Option<usize>,
    pub row: usize,
}

/// What the reached position opens. Any account card opens Computers.
#[derive(Debug, PartialEq, Eq)]
pub enum Pick<'a> {
    Ask(&'a str),
    Account,
}

pub fn item_count(model: &Model, order: NeedsOrder, nav: &Navigation) -> usize {
    nav.asks(model, order).len() + nav.account_cards
}

#[derive(Default)]
pub struct State {
    cursor: Option<usize>,
}

impl State {
    pub fn index(&self) -> Option<usize> {
        self.cursor
    }

    pub fn clear(&mut self) {
        self.cursor = None;
    }

    pub fn pick(&mut self, index: usize) {
        self.cursor = Some(index);
    }

    pub fn picked<'a>(
        &self,
        model: &'a Model,
        order: NeedsOrder,
        nav: &Navigation,
    ) -> Option<Pick<'a>> {
        let at = self.cursor?;
        let asks = nav.asks(model, order);
        if let Some(ask) = asks.get(at) {
            Some(Pick::Ask(&ask.id))
        } else if at - asks.len() < nav.account_cards {
            Some(Pick::Account)
        } else {
            None
        }
    }

    /// In columns, vertical keys stay in the column, and horizontal keys
    /// keep the row when it exists. Elsewhere either axis moves one place.
    /// Home and End always reach across the whole pane.
    pub fn step(
        &mut self,
        nav: &Navigation,
        count: usize,
        by: isize,
        vertical: bool,
    ) -> Option<Reached> {
        let count = if nav.columns.is_empty() {
            count
        } else {
            nav.columns.iter().sum()
        };
        let last = count.checked_sub(1)?;
        let index = match (by, self.cursor) {
            (isize::MIN, _) => 0,
            (isize::MAX, _) => last,
            (by, None) if by > 0 => 0,
            (_, None) => last,
            (_, Some(at)) if nav.columns.is_empty() => {
                (at as isize + by).clamp(0, last as isize) as usize
            }
            (_, Some(at)) => {
                let (col, start) = nav
                    .column_at(at.min(last))
                    .expect("the cursor is in a column");
                let row = at.min(last) - start;
                if vertical {
                    start + (row as isize + by).clamp(0, nav.columns[col] as isize - 1) as usize
                } else {
                    let col = (col as isize + by).clamp(0, nav.columns.len() as isize - 1) as usize;
                    nav.columns[..col].iter().sum::<usize>() + row.min(nav.columns[col] - 1)
                }
            }
        };
        self.pick(index);
        let (column, row) = nav
            .column_at(index)
            .map_or((None, index), |(col, start)| (Some(col), index - start));
        Some(Reached { index, column, row })
    }
}

impl Navigation {
    fn asks<'a>(&self, model: &'a Model, order: NeedsOrder) -> Vec<&'a Ask> {
        if self.include_approvals {
            model.needs_in_order(order)
        } else {
            model.asks_in_order(order)
        }
    }

    fn column_at(&self, index: usize) -> Option<(usize, usize)> {
        let mut start = 0;
        for (column, &len) in self.columns.iter().enumerate() {
            if index < start + len {
                return Some((column, start));
            }
            start += len;
        }
        None
    }
}

pub fn shown(
    model: &Model,
    settings: NeedsSettings,
    state: &State,
    room: Room,
    reading: ReadState<'_>,
) -> View {
    view(model, settings, state, room, reading, None)
}

/// Builds a combined view of asks and device approvals.
pub fn shown_with_approvals(
    model: &Model,
    account: &[DeviceCard],
    settings: NeedsSettings,
    state: &State,
    room: Room,
    readings: Readings<'_>,
) -> View {
    view(
        model,
        settings,
        state,
        room,
        readings.asks,
        Some((account, readings)),
    )
}

fn view(
    model: &Model,
    settings: NeedsSettings,
    state: &State,
    room: Room,
    reading: ReadState<'_>,
    combined: Option<(&[DeviceCard], Readings<'_>)>,
) -> View {
    let form = Form::for_room(room, settings.layout);
    let mut nav = Navigation {
        include_approvals: combined.is_some(),
        ..Navigation::default()
    };
    let groups = if nav.include_approvals {
        model.needs_by_alfonso(settings.order)
    } else {
        model.asks_by_alfonso(settings.order)
    };
    let count: usize = groups.iter().map(|(_, asks)| asks.len()).sum();
    let mut reads = vec![reading];
    let account = combined.map_or(&[][..], |(account, readings)| {
        reads.push(readings.approvals);
        if form.lists_account() {
            reads.push(readings.account);
            account
        } else {
            &[]
        }
    });
    nav.account_cards = account.len();
    let empty = count + nav.account_cards == 0;
    let notice = empty
        .then(|| pending_notice(model.source, &reads))
        .flatten()
        .map(str::to_owned);
    let mut index = 0;
    let mut item = |card| {
        let next = Item {
            index,
            reached: state.index() == Some(index),
            card,
        };
        index += 1;
        next
    };
    let body = match form {
        Form::Counts => {
            let counts = if nav.include_approvals {
                model.need_counts()
            } else {
                model.ask_counts()
            };
            let oldest = groups
                .iter()
                .flat_map(|(_, asks)| asks)
                .map(|ask| ask.at)
                .min();
            Body::Counts(Counts {
                total: count.to_string(),
                by_alfonso: model
                    .by_need()
                    .into_iter()
                    .filter_map(|agent| {
                        let n = counts[agent.id.as_str()];
                        (n > 0).then(|| (agent.clone(), n.to_string()))
                    })
                    .collect(),
                oldest: oldest.map(|at| format!("oldest {}", ago(model.now, at))),
            })
        }
        Form::Strip => Body::Strip {
            width: room.strip_card_width(),
            fit: CardFit::for_height(room.row_height(), room.card_y),
            cards: groups
                .into_iter()
                .flat_map(|(_, asks)| asks)
                .map(|ask| {
                    item(Card::Ask {
                        ask: Box::new(ask.clone()),
                        who: true,
                    })
                })
                .collect(),
        },
        Form::Columns | Form::Grouped => {
            let mut groups: Vec<_> = groups
                .into_iter()
                .map(|(agent, asks)| {
                    let count = asks.len();
                    let (key, heading) = match agent {
                        Some(agent) => (
                            format!("agent:{}", agent.id),
                            Heading::Alfonso {
                                agent: Box::new(agent.clone()),
                                count: count.to_string(),
                                open: "Open ›",
                                label: format!("Open {}", agent.name),
                            },
                        ),
                        None => (
                            "unplaced".into(),
                            Heading::Caption(format!("Not from a Fonso · {count}")),
                        ),
                    };
                    Group {
                        key,
                        heading,
                        cards: asks
                            .into_iter()
                            .map(|ask| {
                                item(Card::Ask {
                                    ask: Box::new(ask.clone()),
                                    who: false,
                                })
                            })
                            .collect(),
                    }
                })
                .collect();
            if !account.is_empty() {
                groups.push(Group {
                    key: "account".into(),
                    heading: Heading::Caption(format!("Your account · {}", account.len())),
                    cards: account
                        .iter()
                        .enumerate()
                        .map(|(i, card)| item(Card::Account(AccountCard::new(i, card))))
                        .collect(),
                });
            }
            let (width, fit) = if form == Form::Columns {
                nav.columns = groups.iter().map(|group| group.cards.len()).collect();
                (COLUMN_WIDTH, CardFit::FULL)
            } else {
                (
                    room.shared_width(GRID_CARD_MIN),
                    CardFit {
                        fill: true,
                        ..CardFit::FULL
                    },
                )
            };
            Body::Tall {
                form,
                width,
                fit,
                groups,
            }
        }
    };
    View {
        body,
        count: (count != 0).then(|| count.to_string()),
        empty: empty.then(|| {
            if nav.include_approvals {
                nothing_waits()
            } else {
                no_questions()
            }
        }),
        notice,
        navigation: nav,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::snapshot::Update;

    const GUTTER: f32 = 14.;
    const CARD_GAP: f32 = 10.;

    fn room(w: f32, h: f32) -> Room {
        Room {
            size: [w, h],
            head: 32.,
            end: 14.,
            gutter: GUTTER,
            gap: CARD_GAP,
            card_y: 10.,
        }
    }

    #[test]
    fn needs_settings_default_each_missing_choice_and_round_trip() {
        assert_eq!(
            serde_json::from_str::<NeedsSettings>("{}").unwrap(),
            NeedsSettings::default()
        );
        let grouped = serde_json::from_str::<NeedsSettings>(r#"{"layout":"grouped"}"#).unwrap();
        assert_eq!(grouped.layout, NeedsLayout::Grouped);
        assert_eq!(grouped.order, NeedsOrder::OldestFirst);
        let newest = serde_json::from_str::<NeedsSettings>(r#"{"order":"newest_first"}"#).unwrap();
        assert_eq!(newest.layout, NeedsLayout::Columns);
        assert_eq!(newest.order, NeedsOrder::NewestFirst);
        let choices = NeedsSettings {
            layout: NeedsLayout::Grouped,
            order: NeedsOrder::NewestFirst,
        };
        assert_eq!(
            serde_json::from_str::<NeedsSettings>(&serde_json::to_string(&choices).unwrap())
                .unwrap(),
            choices
        );
    }

    #[test]
    fn needs_columns_arrows_keep_the_row_and_stop_at_column_edges() {
        let navigation = Navigation {
            columns: vec![3, 2, 4],
            ..Default::default()
        };
        let mut state = State::default();
        let mut step = |cursor, by, vertical| {
            state.cursor = cursor;
            state
                .step(&navigation, 9, by, vertical)
                .map(|reached| reached.index)
        };
        assert_eq!(step(None, 1, false), Some(0));
        assert_eq!(step(Some(2), 1, false), Some(4));
        assert_eq!(step(Some(4), 1, false), Some(6));
        assert_eq!(step(Some(6), -1, false), Some(4));
        assert_eq!(step(Some(3), -1, true), Some(3));
        assert_eq!(step(Some(4), 1, true), Some(4));
        assert_eq!(step(Some(4), -1, true), Some(3));
        assert_eq!(step(Some(2), isize::MAX, false), Some(8));
        assert_eq!(step(Some(8), isize::MIN, false), Some(0));
    }

    #[test]
    fn the_strips_cards_share_the_row_evenly() {
        let w = 1300.;
        let card = room(w, 150.).strip_card_width();
        let fit = ((w - 2. * GUTTER + CARD_GAP) / (card + CARD_GAP)).round();
        assert!(card >= STRIP_CARD_MIN);
        assert!(
            (fit * card + (fit - 1.) * CARD_GAP - (w - 2. * GUTTER)).abs() < 0.01,
            "the row ends on a card's edge"
        );
    }

    #[test]
    fn the_grids_columns_reach_the_right_gutter() {
        // The Needs you view at the default window: four columns of the old
        // fixed width left a wide strip empty on the right.
        let w = 1320.;
        let card = room(w, 420.).shared_width(GRID_CARD_MIN);
        let width = w - 2. * GUTTER;
        let fit = ((width + CARD_GAP) / (card + CARD_GAP)).round();
        assert!(card >= GRID_CARD_MIN);
        assert!((fit * card + (fit - 1.) * CARD_GAP - width).abs() < 0.01);
        // A pane narrower than one card still shows one, at the minimum.
        assert_eq!(room(200., 420.).shared_width(GRID_CARD_MIN), GRID_CARD_MIN);
    }

    #[test]
    fn a_failed_prefrontal_snapshot_keeps_the_last_good_rows() {
        use crate::wire::asks::Pending;

        let mut asks = Asks::default();
        let refuse = || Update::Failed("Agent Coordination can’t be reached right now.".into());
        assert!(!asks.pending.read);
        assert_eq!(asks.pending.failed, None);
        asks.apply(refuse());
        assert!(!asks.pending.read);
        assert_eq!(
            asks.pending.failed.as_deref(),
            Some("Agent Coordination can’t be reached right now.")
        );
        let ask = Model::sample(0).asks[0].clone();
        asks.apply(Update::All {
            rows: vec![Pending {
                ask,
                hire_decision: None,
                asker_session: None,
                asker_agent: None,
                head_agent: None,
                settled: false,
                deliver: None,
                revision: 1,
                reply_deliver: Vec::new(),
                revision_deliver: None,
                review_notice: None,
            }],
            at: None,
        });
        assert!(asks.pending.read);
        assert_eq!(asks.pending.failed, None);
        asks.apply(refuse());
        assert!(asks.pending.read);
        assert_eq!(
            asks.pending.failed.as_deref(),
            Some("Agent Coordination can’t be reached right now.")
        );
        assert_eq!(asks.waiting().len(), 1);
    }

    #[test]
    fn no_open_questions_does_not_rule_out_pending_approvals() {
        let mut model = Model::sample(0);
        let mut approval = model.asks[0].clone();
        approval.kind = crate::model::AskKind::Approval;
        model.asks = vec![approval];
        let settings = NeedsSettings::default();
        assert_eq!(model.needs_in_order(settings.order).len(), 1);
        let view = shown(
            &model,
            settings,
            &State::default(),
            room(800., 420.),
            ReadState::asks(&Asks::default()),
        );
        assert_eq!(view.notice, None);
        assert_eq!(
            view.empty,
            Some(Empty::new(
                "No open questions",
                "Your Fonsos’ questions and reviews appear here. For permission requests, open Approvals.",
                "No open questions.",
            ))
        );
    }

    #[test]
    fn needs_only_says_empty_after_every_shown_source_answers() {
        let model = Model::live(0, Vec::new(), Default::default());
        let mut asks = Asks::default();
        let mut approvals = Approvals::default();
        approvals.read = true;
        let mut account = DeviceApprovals::default();
        let view = |asks: &Asks, account: &DeviceApprovals, height| {
            shown_with_approvals(
                &model,
                &[],
                NeedsSettings::default(),
                &State::default(),
                room(800., height),
                Readings::held(asks, &approvals, account),
            )
        };
        assert_eq!(
            view(&asks, &account, 420.).notice.as_deref(),
            Some("Reading…")
        );
        asks.apply(Update::All {
            rows: Vec::new(),
            at: None,
        });
        assert_eq!(
            view(&asks, &account, 150.).notice,
            None,
            "the strip does not list account approvals"
        );
        assert_eq!(
            view(&asks, &account, 420.).notice.as_deref(),
            Some("Reading…")
        );
        account.landed(Err("The account didn’t answer in time.".into()));
        assert_eq!(
            view(&asks, &account, 420.).notice.as_deref(),
            Some("The account didn’t answer in time.")
        );
        account.landed(Ok((Vec::new().into(), Vec::new())));
        let read = view(&asks, &account, 420.);
        assert_eq!(read.notice, None);
        assert_eq!(
            read.empty,
            Some(Empty::new(
                "Nothing waits on you",
                "Asks, approvals and reviews your Fonsos send you show here.",
                "Nothing waits on you.",
            ))
        );
    }
}
