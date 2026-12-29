use std::collections::BTreeSet;

use super::busy_fleet::{EIGHT_CHATS, FOUR_BOARDS, REARRANGED_FOCUS};

/// These panes have inputs that range over the fleet, rather than over the
/// Alfonso shown by a pane group. A change outside the page can reach them.
fn fleet_readers(page: &str) -> &'static [&'static str] {
    match page {
        "Fleet" => &["Asks #1", "Fonsos #2"],
        "Rooms" => &["Members #3"],
        "Flows" => &["Automations #1", "Automation #2"],
        "Computers" => &["Device approvals #2"],
        "Permissions" => &["Permissions #2"],
        "Settings" => &["Settings #1"],
        "Asks" => &["Asks #1"],
        _ => &[],
    }
}

/// The first group's panes share its Alfonso's model token. A write to that
/// token can rebuild its holder as well as the pane drawing the changed data.
fn first_group(page: &str) -> &'static [&'static str] {
    match page {
        "Focus" => &[
            "Fonso #1",
            "Board #2",
            "Cache #3",
            "Chat #4",
            "Context #5",
            "Context breakdown #6",
            "Asks #7",
            "Timeline #8",
            "Notes #9",
        ],
        REARRANGED_FOCUS => &[
            "Fonso #1",
            "Board #2",
            "Timeline #3",
            "Cache #4",
            "Chat #5",
            "Context #6",
            "Context breakdown #7",
            "Asks #8",
            "Step log #9",
            "Delegated work #10",
        ],
        "Transcripts" | EIGHT_CHATS => &["Cache #1", "Chat #2"],
        FOUR_BOARDS => &["Board #1", "Asks #2"],
        _ => &[],
    }
}

pub(super) fn may_build<'a>(
    page: &str,
    case: &str,
    other: bool,
    mounted: impl Iterator<Item = &'a str>,
) -> BTreeSet<&'a str> {
    let mut may = BTreeSet::new();
    if case.starts_with("same ") {
        return may;
    }
    let model = matches!(
        case,
        "fleet activity"
            | "fleet need count"
            | "ask opens"
            | "approval card"
            | "approval read refused"
            | "approval read recovered"
            | "approval list emptied"
            | "board read"
            | "delegated work and timeline"
            | "model step"
            | "placement read"
            | "Fonso forgotten"
    );
    if model {
        may.extend(["rail", "title-bar"]);
        may.extend(fleet_readers(page));
        if !other {
            may.extend(first_group(page));
        }
        return may;
    }
    let extra: &[&str] = match case {
        "forced quiet commit" | "queued retry wake" | "context watch refresh" => &[][..],
        "notice" => &["title-bar"],
        "link answer" => match page {
            "Fleet" => &["status", "Fonsos #2"],
            _ => &["status"],
        },
        // The inline retry notice shows only when the link is unavailable.
        "link try started" | "link try completed" => &[],
        // A flow's Add key is offered only while this computer is connected.
        // The list beside it names modules, and what is known of those is
        // marked as read before the connection went.
        "transport dropped" | "transport restored" if page == "Flows" => {
            &["Automations #1", "Automation #2", "status"]
        }
        // A permission names the module that keeps it, from the same list.
        "transport dropped" | "transport restored" if page == "Permissions" => {
            &["Permissions #2", "status"]
        }
        // Settings lists the modules, and says so while they are listed again
        // after the connection went.
        "transport dropped" | "transport restored" if page == "Settings" => {
            &["Settings #1", "status"]
        }
        "module health read"
        | "health read refused"
        | "transport dropped"
        | "transport restored" => &["status"],
        "Magic Context breakdown" if !other => match page {
            "Focus" => &["Cache #3", "Context #5", "Context breakdown #6"],
            REARRANGED_FOCUS => &["Cache #4", "Context #6", "Context breakdown #7"],
            "Transcripts" | EIGHT_CHATS => &["Cache #1"],
            _ => &[],
        },
        "Magic Context meta" if !other => match page {
            "Focus" => &["Cache #3", "Context #5"],
            REARRANGED_FOCUS => &["Cache #4", "Context #6"],
            "Transcripts" | EIGHT_CHATS => &["Cache #1"],
            _ => &[],
        },
        "stored transcript message" | "streamed word" | "paced word reveal" if !other => match page
        {
            "Focus" => &["Chat #4"],
            REARRANGED_FOCUS => &["Chat #5", "Step log #9"],
            "Transcripts" | EIGHT_CHATS => &["Chat #2"],
            _ => &[],
        },
        "Magic Context breakdown"
        | "Magic Context meta"
        | "stored transcript message"
        | "streamed word"
        | "map states read" => &[],
        "room event off the Rooms page" => &["rail"],
        "room list read" | "room counts read" if page == "Rooms" => {
            &["Room #2", "Rooms #1", "Members #3", "rail", "status"]
        }
        "room list read" | "room counts read" => &["rail"],
        "device approvals read" if page == "Computers" => &["Device approvals #2", "title-bar"],
        "device approvals read" => &["title-bar"],
        "shown room feed read" => &["Room #2", "Members #3"],
        "shown room list event" | "unshown room list event" => {
            &["Room #2", "Rooms #1", "Members #3", "rail", "status"]
        }
        // Names and creature pictures are shared across pane groups.
        "fleet identity read" | "genome read" => return mounted.collect(),
        "context sessions read" | "context runner read" => return mounted.collect(),
        "quota read" | "quota read refused" | "quota read recovered" | "quota list emptied" => {
            if page == "Usage" {
                &["Usage #1"]
            } else {
                &[]
            }
        }
        "flows overview read" => &["Automations #1", "Automation #2"],
        // The keys the status bar names on that page follow what the account
        // says of this computer.
        "account computers read" | "inventory read keeping names" if page == "Computers" => {
            &["Computers #1", "status"]
        }
        // The list held computers, and this read of it has none, so their names
        // go for the permissions that count on them.
        "account computers read" if page == "Permissions" => &["Permissions #2"],
        // Settings names the account's computers.
        "account computers read" | "inventory read keeping names" if page == "Settings" => {
            &["Settings #1"]
        }
        "account computers read" | "inventory read keeping names" => &["Computers #1"],
        // It gives this computer its name, which any pane may show.
        "computer inventory read" => return mounted.collect(),
        "computer inventory watch ended" => &[],
        "permission inventory read" if page == "Permissions" => &["Permissions #2"],
        "permission inventory read" => &[],
        "place artifact list read" => &["Artifacts #1", "Reader #2"],
        "reader content" => &["Artifacts #1", "Reader #2"],
        "review reading" | "review file list" => &["Reader #2"],
        "artifact watch ended" => &[],
        "settings page read refused" => &["Settings #1"],
        // The minute changes the clock for every reader, not just one Alfonso.
        "minute clock" => return mounted.collect(),
        _ => panic!("{page}: no allowed build set for {case}"),
    };
    may.extend(extra);
    may
}
