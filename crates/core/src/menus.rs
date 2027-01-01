//! The menus both desktop apps show: which entries each menu
//! offers, in what order, with which words, and where a line separates two
//! groups. An app supplies what is selected and what was clicked, and runs a
//! picked entry through the same function its key runs.

use crate::clock::Zone;
use crate::dnd::{HoldKind, Refused, When, hold_end, personal_layer, sleep_claim_words};
use crate::model::Agent;
use crate::wire::dnd::Change;

mod window_rail;
pub use window_rail::{
    RailGroup, RailGroupAction, WindowRailAction, resolve_rail_group, window_rail,
};

/// One line of a menu: a command, a note, or the rule between groups.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row<A> {
    Command(A),
    CommandWithEnd(A, String),
    Text(String),
    Separator,
}

/// Commands on a quick session's sidebar row. Opening its delete sheet
/// doesn't open the session or send the request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuickSessionAction {
    Open,
    Rename,
    AutomaticName,
    Delete,
}

pub fn quick_session(
    can_rename: bool,
    named: bool,
) -> impl Iterator<Item = Row<QuickSessionAction>> {
    [Row::Command(QuickSessionAction::Open)]
        .into_iter()
        .chain(can_rename.then_some(Row::Command(QuickSessionAction::Rename)))
        .chain((can_rename && named).then_some(Row::Command(QuickSessionAction::AutomaticName)))
        .chain([Row::Separator, Row::Command(QuickSessionAction::Delete)])
}

/// The entry that copies the selected words, in every menu that has it.
pub const COPY: &str = "Copy";
pub const COPY_PAIRING_ID: &str = "Copy pairing id";

/// The rows after the app list in an Open in menu. Only app choices get a
/// separator after them, not the status text shown when no apps are listed.
pub fn open_in_file(
    has_apps: bool,
) -> impl Iterator<Item = Row<crate::panes::document::FileCommand>> {
    use crate::panes::document::FileCommand::*;
    has_apps.then_some(Row::Separator).into_iter().chain([
        Row::Command(OpenInDefaultApp),
        Row::Command(ShowInFolder),
        Row::Separator,
        Row::Command(CopyPath),
        Row::Command(CopyFolderPath),
    ])
}

/// The selected text when it holds any words. A selection of blank space
/// alone offers no Copy or Quote. What is copied is the selection as it is,
/// with the space around it.
pub fn selection(text: &str) -> Option<&str> {
    (!text.trim().is_empty()).then_some(text)
}

fn with_copy<A>(selected: bool, copy: A) -> Vec<Row<A>> {
    if selected {
        vec![Row::Command(copy), Row::Separator]
    } else {
        Vec::new()
    }
}

/// An entry of the menu on an Alfonso (one of the person's agents) in the
/// rail at the window's left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RailAction {
    Show,
    Details,
    ToggleGroup,
    HoldFor(HoldKind),
    ClearHold(HoldKind),
    StopEverything,
}

impl RailAction {
    /// The entry's words for the Alfonso named `name`. `has_group` says
    /// whether the page already shows a group of panes for it.
    pub fn label(self, name: &str, has_group: bool) -> String {
        match self {
            Self::Show => format!("Show {name}"),
            Self::Details => "Details…".into(),
            Self::ToggleGroup => rail_group_label(name, has_group),
            Self::HoldFor(HoldKind::DoNotDisturb) => "Do not disturb for…".into(),
            Self::ClearHold(HoldKind::DoNotDisturb) => "Turn off Do not disturb".into(),
            Self::HoldFor(HoldKind::Sleep) => "Sleep for…".into(),
            Self::ClearHold(HoldKind::Sleep) => format!("Wake {name}"),
            Self::StopEverything => crate::panes::stop_all::command_words(name),
        }
    }
}

fn rail_group_label(name: &str, removing: bool) -> String {
    if removing {
        format!("Remove {name}\u{2019}s group from this page")
    } else {
        format!("Add {name} to this page as a group")
    }
}

/// The right-click menu of one agent in the rail, the column at the window's
/// left that lists the person's agents (their Alfonsos). "Stop everything it
/// started" opens a dialog that needs the agent's session, so the command
/// and the line over it are offered only when `can_open_stop` says that
/// dialog can open.
pub fn rail(
    agent: &Agent,
    can_open_stop: bool,
    now_ms: i64,
    zone: Zone,
    refusals: impl IntoIterator<Item = Refused>,
) -> Vec<Row<RailAction>> {
    rail_with_words(agent, can_open_stop, now_ms, zone, refusals, |refused| {
        refused.words(&agent.name)
    })
}

fn rail_with_words(
    agent: &Agent,
    can_open_stop: bool,
    now_ms: i64,
    zone: Zone,
    refusals: impl IntoIterator<Item = Refused>,
    words: impl Fn(&Refused) -> String,
) -> Vec<Row<RailAction>> {
    use RailAction::*;
    let mut rows = vec![
        Row::Command(Show),
        Row::Command(Details),
        Row::Command(ToggleGroup),
        Row::Separator,
    ];
    let order = if agent.sleep().is_some() {
        // Sleep takes precedence over Do not disturb, so show sleep first.
        [HoldKind::Sleep, HoldKind::DoNotDisturb]
    } else {
        HoldKind::ALL
    };
    let refusals = refusals.into_iter().collect::<Vec<_>>();
    for kind in order {
        rows.extend(
            refusals
                .iter()
                .filter(|refused| refused.change.hold() == kind)
                .map(|refused| Row::Text(words(refused))),
        );
        match kind {
            HoldKind::DoNotDisturb => quiet_rows(&mut rows, agent, now_ms, zone),
            HoldKind::Sleep => sleep_rows(&mut rows, agent, zone),
        }
    }
    if can_open_stop {
        rows.extend([Row::Separator, Row::Command(StopEverything)]);
    }
    rows
}

fn quiet_rows(rows: &mut Vec<Row<RailAction>>, agent: &Agent, now_ms: i64, zone: Zone) {
    use RailAction::*;
    let kind = HoldKind::DoNotDisturb;
    if let Some(personal) = personal_layer(&agent.dnd) {
        let end = hold_end(personal, now_ms, zone);
        rows.push(Row::CommandWithEnd(ClearHold(kind), format!("on {end}")));
    } else if let Some(fleet) = agent.dnd.iter().find(|hold| hold.layer == "user_fleet") {
        let end = hold_end(fleet, now_ms, zone);
        rows.push(Row::Text(format!("All Fonsos are quiet {end}.")));
    } else if let Some(own) = agent.dnd.iter().find(|hold| hold.layer == "agent_self") {
        let end = hold_end(own, now_ms, zone);
        rows.push(Row::Text(format!("{} quieted itself {end}.", agent.name)));
    }
    rows.push(Row::Command(HoldFor(kind)));
}

fn sleep_rows(rows: &mut Vec<Row<RailAction>>, agent: &Agent, zone: Zone) {
    let kind = HoldKind::Sleep;
    let sleep_for = Row::Command(RailAction::HoldFor(kind));
    let Some(sleep) = agent.sleep() else {
        rows.push(sleep_for);
        return;
    };
    let words = sleep.words(zone);
    if sleep.person().is_some() {
        rows.push(Row::CommandWithEnd(RailAction::ClearHold(kind), words));
        rows.push(sleep_for);
        if let Some(other) = sleep.other() {
            rows.push(Row::Text(format!(
                "Also {}.",
                sleep_claim_words(other, zone)
            )));
        }
    } else {
        rows.push(Row::Text(format!("{} is {words}.", agent.name)));
        if sleep.other().is_some_and(|claim| claim.claim == "restart") {
            rows.push(Row::Command(RailAction::ClearHold(kind)));
        }
        rows.push(sleep_for);
    }
}

/// A hold's time menu, including the deadline each entry will send.
pub fn hold_times(kind: HoldKind, name: &str, now_ms: i64, zone: Zone) -> Vec<Row<(When, Change)>> {
    let mut rows = match kind {
        HoldKind::DoNotDisturb => vec![Row::Text(format!(
            "Do not disturb {name}. Your own messages still reach it."
        ))],
        HoldKind::Sleep => vec![
            Row::Text(format!(
                "{name} ends its turn and gets nothing until it wakes."
            )),
            Row::Text("Sending it a message wakes it.".into()),
        ],
    };
    rows.extend(When::ALL.into_iter().filter_map(|when| {
        let (change, end) = when.choice(kind, now_ms, zone)?;
        let action = (when, change);
        Some(match end {
            Some(end) => Row::CommandWithEnd(action, end),
            None => Row::Command(action),
        })
    }));
    rows
}

/// An entry of the menu on a pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaneAction {
    Copy,
    SplitRight,
    SplitDown,
    Replace,
    Zoom,
    TakeOutTab,
    Close,
}

impl PaneAction {
    /// The entry's words.
    pub fn label(self) -> &'static str {
        match self {
            Self::Copy => COPY,
            Self::SplitRight => "Split right",
            Self::SplitDown => "Split down",
            Self::Replace => "Show something else here\u{2026}",
            Self::Zoom => "Zoom",
            Self::TakeOutTab => "Take this tab out",
            Self::Close => "Close this pane",
        }
    }
}

/// A pane's menu. Copy leads when words are selected. The layout entries
/// follow unless the page's layout is `fixed`, and taking a tab out is
/// offered only for a pane that sits among tabs.
pub fn pane(selected: bool, tabbed: bool, fixed: bool) -> Vec<Row<PaneAction>> {
    use PaneAction::*;
    let mut rows = with_copy(selected, Copy);
    if !fixed {
        rows.extend([SplitRight, SplitDown, Replace, Zoom].map(Row::Command));
        if tabbed {
            rows.push(Row::Command(TakeOutTab));
        }
        rows.extend([Row::Separator, Row::Command(Close)]);
    }
    rows
}

pub const COPY_DIAGRAM_CODE: &str = "Copy diagram code";

/// An entry of the menu on a piece of conversation: a message in a chat or
/// in an ask's thread, or a post in a room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAction {
    Copy,
    CopyMessage,
    CopyPost,
    NextLink,
    Quote,
    QuoteMessage,
    QuotePost,
    /// Agrees with a room post as the person.
    Agree,
}

impl TextAction {
    /// The entry's words.
    pub fn label(self) -> &'static str {
        match self {
            Self::Copy => COPY,
            Self::CopyMessage => "Copy message",
            Self::CopyPost => "Copy post",
            Self::NextLink => "Next link",
            Self::Quote => "Quote",
            Self::QuoteMessage => "Quote message",
            Self::QuotePost => "Quote post",
            Self::Agree => crate::panes::room::AGREE_LABEL,
        }
    }
}

/// What was clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextTarget {
    /// A message in a chat or in an ask's thread.
    Message,
    /// A post in a room.
    Post,
    /// An ask's dialog outside its thread, which has no whole message to
    /// copy or quote.
    AskDialog,
}

/// The menu on `target`. Copy leads when words are selected; then the
/// entries for the whole message or post; then, where the person can write
/// (`quotes`), the entries that quote the selected words or the whole.
pub fn text(target: TextTarget, selected: bool, quotes: bool) -> Vec<Row<TextAction>> {
    use TextAction::*;
    let mut rows = with_copy(selected, Copy);
    let whole = match target {
        TextTarget::Message => {
            rows.push(Row::Command(CopyMessage));
            Some(QuoteMessage)
        }
        TextTarget::Post => {
            rows.extend([CopyPost, NextLink].map(Row::Command));
            Some(QuotePost)
        }
        TextTarget::AskDialog => None,
    };
    if quotes {
        if whole.is_some() {
            rows.push(Row::Separator);
        }
        if selected {
            rows.push(Row::Command(Quote));
        }
        rows.extend(whole.map(Row::Command));
    }
    rows
}

/// The menu on a room post: [`text`]'s, then Agree last among what the
/// person can write, where the post offers it (`agree`).
pub fn post(selected: bool, quotes: bool, agree: bool) -> Vec<Row<TextAction>> {
    let mut rows = text(TextTarget::Post, selected, quotes);
    if agree {
        rows.push(Row::Command(TextAction::Agree));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::DndLayer;
    use chrono::{TimeZone, Utc};

    fn at(hour: u32, minute: u32) -> i64 {
        Utc.with_ymd_and_hms(2026, 11, 30, hour, minute, 0)
            .unwrap()
            .timestamp_millis()
    }

    fn agent(layers: &[&str]) -> Agent {
        Agent {
            dnd: layers
                .iter()
                .map(|layer| DndLayer::until(layer, at(21, 40)))
                .collect(),
            ..crate::dnd::test_agent()
        }
    }

    #[test]
    fn dnd_rail_keeps_the_hold_group_between_page_actions_and_stop() {
        use RailAction::*;
        let rest = [
            Row::Command(Show),
            Row::Command(Details),
            Row::Command(ToggleGroup),
            Row::Separator,
            Row::Command(HoldFor(HoldKind::DoNotDisturb)),
            Row::Command(HoldFor(HoldKind::Sleep)),
        ];
        assert_eq!(rail(&agent(&[]), false, at(19, 42), Zone::Utc, None), rest);
        let mut expected = rest.to_vec();
        expected.extend([Row::Separator, Row::Command(StopEverything)]);
        assert_eq!(
            rail(&agent(&["unrecognized"]), true, at(19, 42), Zone::Utc, None),
            expected
        );
    }

    #[test]
    fn dnd_agent_self_alone_cannot_be_turned_off() {
        let rows = rail(&agent(&["agent_self"]), true, at(19, 42), Zone::Utc, None);
        assert!(
            !rows
                .iter()
                .any(|row| matches!(row, Row::CommandWithEnd(RailAction::ClearHold(_), _))),
            "Turn off must not be offered for the Fonso's own hold"
        );
        assert_eq!(
            &rows[4..6],
            [
                Row::Text("Clio quieted itself until 21:40.".into()),
                Row::Command(RailAction::HoldFor(HoldKind::DoNotDisturb)),
            ]
        );
    }

    #[test]
    fn dnd_only_the_personal_layer_offers_a_clear_and_owns_its_end_words() {
        for (layers, row) in [
            (
                &["user_fleet"][..],
                Row::Text("All Fonsos are quiet until 21:40.".into()),
            ),
            (
                &["user_fleet", "agent_self"],
                Row::Text("All Fonsos are quiet until 21:40.".into()),
            ),
            (
                &["user_agent"],
                Row::CommandWithEnd(
                    RailAction::ClearHold(HoldKind::DoNotDisturb),
                    "on until 21:40".into(),
                ),
            ),
            (
                &["user_fleet", "user_agent", "agent_self", "other"],
                Row::CommandWithEnd(
                    RailAction::ClearHold(HoldKind::DoNotDisturb),
                    "on until 21:40".into(),
                ),
            ),
        ] {
            let mut agent = agent(layers);
            // A later fleet layer must not be named as the one Turn off ends.
            if layers.contains(&"user_agent") {
                for hold in &mut agent.dnd {
                    if hold.layer != "user_agent" {
                        hold.until_ms = Some(at(23, 0));
                    }
                }
            }
            assert_eq!(
                &rail(&agent, false, at(19, 42), Zone::Utc, None)[4..6],
                [
                    row,
                    Row::Command(RailAction::HoldFor(HoldKind::DoNotDisturb))
                ]
            );
        }
        // A timed hold a year ahead says its date. Only a layer Prefrontal
        // sends with no deadline lasts until the person turns it off; this
        // replaces reading a personal hold over 30 days ahead as one with no
        // end.
        let quiet_end = |layer: &str, until_ms: Option<i64>| {
            let mut agent = agent(&[layer]);
            agent.dnd[0].until_ms = until_ms;
            rail(&agent, false, at(19, 42), Zone::Utc, None)[4].clone()
        };
        let turn_off = |end: &str| {
            Row::CommandWithEnd(RailAction::ClearHold(HoldKind::DoNotDisturb), end.into())
        };
        assert_eq!(
            quiet_end("user_agent", Some(at(19, 42) + 365 * 24 * 60 * 60 * 1000)),
            turn_off("on until 30 Nov")
        );
        assert_eq!(
            quiet_end("user_agent", None),
            turn_off("on until you turn it off")
        );
        assert_eq!(
            quiet_end("user_fleet", None),
            Row::Text("All Fonsos are quiet until you turn it off.".into())
        );
    }

    #[test]
    fn dnd_times_are_a_note_followed_by_three_choices() {
        let now = at(19, 42);
        let rows = hold_times(HoldKind::DoNotDisturb, "Clio", now, Zone::Utc);
        assert_eq!(
            rows[0],
            Row::Text("Do not disturb Clio. Your own messages still reach it.".into())
        );
        assert_eq!(
            rows[1],
            Row::CommandWithEnd(
                (When::Hour, Change::Set(Some(at(20, 42)))),
                "until 20:42".into()
            )
        );
        assert!(
            matches!(&rows[2], Row::CommandWithEnd((When::Morning, Change::Set(Some(_))), end) if end == "tomorrow")
        );
        assert_eq!(rows[3], Row::Command((When::TurnOff, Change::Set(None))));
        assert_eq!(rows.len(), 4);
    }

    #[test]
    fn dnd_sleep_menu_names_claims_and_offers_wake_for_the_person_and_a_restart() {
        use crate::model::HoldClaim;
        use RailAction::{ClearHold, HoldFor};
        let sleep = HoldKind::Sleep;
        let for_sleep = Row::Command(HoldFor(sleep));
        let quiet = Row::Command(HoldFor(HoldKind::DoNotDisturb));
        let wake = |end: &str| Row::CommandWithEnd(ClearHold(sleep), end.into());
        let wake_it = Row::Command(ClearHold(sleep));
        let note = |text: &str| Row::Text(text.into());
        let now = at(19, 42);
        for (claims, rows) in [
            (vec![], vec![quiet.clone(), for_sleep.clone()]),
            (
                vec![("person", Some(at(8, 0)))],
                vec![wake("asleep until 08:00"), for_sleep.clone(), quiet.clone()],
            ),
            (
                vec![("person", None)],
                vec![
                    wake("asleep until you wake it"),
                    for_sleep.clone(),
                    quiet.clone(),
                ],
            ),
            (
                vec![("restart", Some(at(21, 40)))],
                vec![
                    note("Clio is paused while CortexKit restarts, until 21:40."),
                    wake_it.clone(),
                    for_sleep.clone(),
                    quiet.clone(),
                ],
            ),
            (
                vec![("restart", None)],
                vec![
                    note("Clio is paused while CortexKit restarts."),
                    wake_it.clone(),
                    for_sleep.clone(),
                    quiet.clone(),
                ],
            ),
            (
                vec![("move", None)],
                vec![note("Clio is moving."), for_sleep.clone(), quiet.clone()],
            ),
            (
                vec![("future", None)],
                vec![note("Clio is asleep."), for_sleep.clone(), quiet.clone()],
            ),
            (
                vec![("restart", Some(at(21, 40))), ("person", None)],
                vec![
                    wake("asleep until you wake it"),
                    for_sleep.clone(),
                    note("Also paused while CortexKit restarts, until 21:40."),
                    quiet.clone(),
                ],
            ),
        ] {
            let mut agent = agent(&[]);
            if !claims.is_empty() {
                agent.dnd.push(DndLayer {
                    layer: "move_hold".into(),
                    until_ms: None,
                    held_by: claims
                        .into_iter()
                        .map(|(claim, until_ms)| HoldClaim {
                            claim: claim.into(),
                            until_ms,
                        })
                        .collect(),
                });
            }
            assert_eq!(
                rail(&agent, false, now, Zone::Utc, None)[4..],
                rows,
                "claim rows: {:?}",
                agent.dnd
            );
        }
        let legacy = agent(&["move_hold", "user_agent"]);
        assert_eq!(
            rail(&legacy, false, now, Zone::Utc, None)[4..],
            [
                note("Clio is asleep until 21:40."),
                for_sleep,
                Row::CommandWithEnd(ClearHold(HoldKind::DoNotDisturb), "on until 21:40".into()),
                quiet,
            ]
        );
    }

    #[test]
    fn dnd_sleep_times_use_the_pinned_clock_and_can_have_no_end() {
        let tomorrow = Utc
            .with_ymd_and_hms(2026, 12, 1, 8, 0, 0)
            .unwrap()
            .timestamp_millis();
        assert_eq!(
            hold_times(HoldKind::Sleep, "Clio", at(19, 42), Zone::Utc),
            [
                Row::Text("Clio ends its turn and gets nothing until it wakes.".into()),
                Row::Text("Sending it a message wakes it.".into()),
                Row::CommandWithEnd(
                    (When::Hour, Change::Sleep(Some(at(20, 42)))),
                    "until 20:42".into()
                ),
                Row::CommandWithEnd(
                    (When::Morning, Change::Sleep(Some(tomorrow))),
                    "tomorrow".into()
                ),
                Row::Command((When::TurnOff, Change::Sleep(None))),
            ]
        );
    }

    #[test]
    fn fixed_panes_offer_only_selected_text_copy() {
        assert!(pane(false, true, true).is_empty());
        assert_eq!(
            pane(true, true, true),
            [Row::Command(PaneAction::Copy), Row::Separator]
        );
        assert_eq!(selection("  hello  "), Some("  hello  "));
        assert_eq!(selection(" \n "), None);
    }

    #[test]
    fn post_menu_offers_link_navigation_even_when_quoting_is_unavailable() {
        use Row::*;
        use TextAction::*;
        assert_eq!(
            text(TextTarget::Post, false, false),
            [Command(CopyPost), Command(NextLink)]
        );
        assert_eq!(
            text(TextTarget::Post, true, true),
            [
                Command(Copy),
                Separator,
                Command(CopyPost),
                Command(NextLink),
                Separator,
                Command(Quote),
                Command(QuotePost)
            ]
        );
    }
}
