//! The sheet's first page: what Magic Context's scan found. The old store,
//! then one card per harness with how many chats it lists, how many can come
//! and why the rest can't. A listing that didn't answer says so, and comes
//! back on Scan again.

use crate::wire::mc_import::{
    Chat, Failure, OH_MY_PI, OPENCODE2, PI, Reason, Scan, StoreState, Subagent,
};

use super::setup::{Listing, Models};
use super::{count, harness_words, runner_of};
use crate::wire::head_model::EmptyReason;

pub const SCAN_AGAIN: &str = "Scan again";
pub const PICK_CHATS: &str = "Pick chats";
pub const NEED_SIGN_INS: &str =
    "No sign-in or key here works with the programs your Fonsos need. Add one, or sign in again.";
pub const READING: &str = "Looking for Legacy Magic Context’s chats\u{2026}";
pub const AFTER: &str = "Subagent chats are never offered. Projects with knowledge but no chat you bring are left as they are.";
/// The same, where a project can come with its memories and notes alone.
pub const AFTER_MEMORIES: &str = "Subagent chats are never offered. Projects without a chat you bring are left as they are, unless you tick their memories.";
pub const STORE_PLUGIN: &str =
    "Legacy Magic Context’s store, as the old plugin left it. It is only read.";
pub const STORE_NONE: &str = "There’s no Legacy Magic Context store on this computer.";
pub const STORE_UNREADABLE: &str = "The Legacy Magic Context database on this computer can’t be read, so its chats and memories can’t be brought over.";
pub const SCAN_LATER: &str = "Scan again to check.";
pub const OPENCODE1: &str = "OpenCode 1";
pub const COUNT_UNKNOWN: &str =
    "Magic Context couldn’t check which chats OpenCode 2 already converted.";
/// OpenCode 2 converts OpenCode 1's chats the first time it is opened, and
/// never again: those begun in OpenCode 1 after that stay as they are.
pub const CONVERT: &str = "Open OpenCode 2 once to convert these, then scan again. If you have opened it before, these can’t come yet.";
/// The code Thalamus's listing gives a chat begun on an OpenCode release
/// before the ones this release can import.
pub const UNPROVEN: &str = "unproven_version";
pub(super) const EXTERNAL_ATTACHMENT: &str = "opencode_media_blob";
pub(super) const ATTACHMENT_REASON: &str = "This chat has an attachment this version can’t import.";

/// Why a chat can't be picked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Off {
    /// Its harness's listing can't read it whole yet, with the listing's
    /// code.
    Unsupported(Option<String>),
    /// An Alfonso continues it already, by id.
    Imported(Option<String>),
    Retired,
}

/// Whether `chat` can be picked, and why not. Only the scan decides: a chat
/// in a project that already has a head can come too, as a hire under that
/// head.
pub fn off(chat: &Chat) -> Option<Off> {
    match &chat.reason {
        Some(Reason::Imported) => Some(Off::Imported(
            chat.imported.as_ref().map(|one| one.agent_id.clone()),
        )),
        Some(Reason::Retired) => Some(Off::Retired),
        Some(Reason::Unsupported | Reason::Other(_)) => Some(Off::Unsupported(chat.code.clone())),
        None if !chat.importable => Some(Off::Unsupported(chat.code.clone())),
        None => None,
    }
}

/// The lists to ask routing for before the person picks chats. An excluded
/// program cannot continue its chats on this computer, so its list cannot help.
pub fn model_harnesses(scan: &Scan, excluded: &[&str]) -> Vec<&'static str> {
    let mut harnesses = Vec::new();
    for chat in scan.chats.iter().filter(|chat| off(chat).is_none()) {
        if super::programs::program_of(&chat.harness).is_some_and(|p| excluded.contains(&p)) {
            continue;
        }
        if let Some((_, harness)) = runner_of(&chat.harness)
            && !harnesses.contains(&harness)
        {
            harnesses.push(harness);
        }
    }
    harnesses
}

/// Only an explicit answer about every eligible program can say signing in
/// will help. A missing, failed or pending list is not that answer.
pub fn needs_sign_ins(harnesses: &[&str], models: &Models) -> bool {
    !harnesses.is_empty()
        && harnesses.iter().all(|harness| {
            matches!(models.get(*harness), Some(Listing::Read(list))
                if list.is_empty() && list.empty_reason() == Some(EmptyReason::NoLoginFits))
        })
}

/// One harness's card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub name: String,
    /// Chats actually found, even if another page of the listing failed.
    pub count: Option<String>,
    pub lines: Vec<String>,
    /// A quieter line under them.
    pub say: Option<&'static str>,
    /// Whether nothing on it can come, so it is drawn quieter.
    pub quiet: bool,
}

/// What the page shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Page {
    Reading,
    /// The scan couldn't be read, in words.
    Failed(String),
    Found {
        store: &'static str,
        cards: Vec<Card>,
    },
}

/// A scan's failure in words for the person.
pub fn failure(failure: &Failure) -> String {
    match failure {
        Failure::Refused(code) if code == "busy" => {
            "Magic Context is busy. Scan again in a moment.".into()
        }
        Failure::Refused(code) if code == "caller_forbidden" => {
            "Magic Context doesn’t let this app read its old store.".into()
        }
        Failure::Unreachable(words) => words.clone(),
        Failure::Refused(_) | Failure::Unreadable => {
            "Magic Context’s answer couldn’t be read. Scan again in a moment.".into()
        }
    }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// The lines of one harness's card from the chats it lists.
fn lines(chats: &[&Chat]) -> Vec<String> {
    let mut can = 0;
    let mut maybe = 0;
    let mut attachments = 0;
    let (mut unproven, mut unsupported, mut imported, mut retired) = (0, 0, 0, 0);
    for chat in chats {
        match off(chat) {
            None => {
                can += 1;
                if chat.subagent == Subagent::Maybe {
                    maybe += 1;
                }
            }
            Some(Off::Unsupported(Some(code))) if code == UNPROVEN => unproven += 1,
            Some(Off::Unsupported(Some(code))) if code == EXTERNAL_ATTACHMENT => attachments += 1,
            Some(Off::Unsupported(_)) => unsupported += 1,
            Some(Off::Imported(_)) => imported += 1,
            Some(Off::Retired) => retired += 1,
        }
    }
    let mut lines = Vec::new();
    if can > 0 {
        lines.push(match maybe {
            0 => format!("{can} can come now."),
            _ => format!(
                "{can} can come now; {}.",
                plural(
                    maybe,
                    "may be a subagent and is marked",
                    "may be subagents and are marked"
                )
            ),
        });
    }
    if unproven > 0 {
        lines.push(format!(
            "{unproven} started on a release before 2.4 and can’t come yet."
        ));
    }
    // When none can be picked, this card is the only place to see why.
    if attachments > 0 {
        lines.push(plural(
            attachments,
            "chat has an attachment this version can’t import.",
            "chats have attachments this version can’t import.",
        ));
    }
    if unsupported > 0 {
        lines.push(format!("{unsupported} can’t come yet."));
    }
    if imported > 0 {
        lines.push(format!(
            "{}.",
            plural(imported, "was imported before", "were imported before")
        ));
    }
    if retired > 0 {
        lines.push(format!(
            "{}.",
            plural(
                retired,
                "was imported once and retired",
                "were imported once and retired"
            )
        ));
    }
    lines
}

/// The card of a harness whose chats weren't listed. Magic Context says the
/// same of a module that didn't answer and of one that answered without a
/// list, so the words claim neither.
fn unreached(name: String, who: &str) -> Card {
    Card {
        name,
        count: None,
        lines: vec![format!("{who} couldn’t list these chats.")],
        say: Some(SCAN_LATER),
        quiet: true,
    }
}

/// The chats only OpenCode 1 has had, from a listing that names them. It names
/// all of them, and they are converted as they are imported, so nothing is
/// left for the person to convert, whatever `Scan::opencode1_chats` counts.
fn opencode1(scan: &Scan) -> Vec<&Chat> {
    let chats = scan.chats.iter();
    chats.filter(|chat| chat.from_opencode1()).collect()
}

/// The card of a program whose chats were listed.
fn listed(name: String, chats: &[&Chat], incomplete: bool) -> Card {
    Card {
        name,
        count: Some(count(chats.len(), "chat", "chats")),
        lines: lines(chats),
        say: incomplete.then_some("Some chats may be missing. Scan again to check."),
        quiet: chats.iter().all(|chat| off(chat).is_some()),
    }
}

/// The cards: OpenCode 2, Pi and Oh My Pi, then any harness this app doesn't
/// know, then OpenCode 1. A harness whose listing answered with no chats has
/// no card.
pub fn cards(scan: &Scan) -> Vec<Card> {
    let mut harnesses: Vec<&str> = vec![OPENCODE2, PI, OH_MY_PI];
    for chat in &scan.chats {
        if !harnesses.contains(&chat.harness.as_str()) {
            harnesses.push(&chat.harness);
        }
    }
    let mut cards = Vec::new();
    for harness in harnesses {
        let listing = match harness {
            OPENCODE2 | PI => Some(crate::module_names::THALAMUS),
            OH_MY_PI => Some(crate::module_names::BROCA),
            _ => None,
        }
        .and_then(|who| Some((scan.listings.of(harness)?, who)));
        // A listing can fail on just one page. The picker still has the
        // rows from the other pages, so count those before reporting a gap.
        let incomplete = listing.filter(|(status, _)| !status.answered());
        let chats: Vec<&Chat> = scan
            .chats
            .iter()
            .filter(|chat| chat.harness == harness && !chat.from_opencode1())
            .collect();
        if chats.is_empty() {
            if let Some((crate::wire::mc_import::Listing::Unavailable, who)) = incomplete {
                cards.push(unreached(harness_words(harness), who));
            }
            continue;
        }
        cards.push(listed(harness_words(harness), &chats, incomplete.is_some()));
    }
    let older = opencode1(scan);
    if !older.is_empty() {
        let incomplete = (scan.listings.of(OPENCODE2)).is_some_and(|status| !status.answered());
        cards.push(listed(OPENCODE1.into(), &older, incomplete));
        return cards;
    }
    match scan.opencode1_chats {
        Some(0) => {}
        Some(n) => cards.push(Card {
            name: OPENCODE1.into(),
            count: Some(count(n as usize, "chat", "chats")),
            lines: vec![CONVERT.into()],
            say: None,
            quiet: true,
        }),
        None => cards.push(Card {
            name: OPENCODE1.into(),
            count: None,
            lines: vec![COUNT_UNKNOWN.into()],
            say: Some("Scan again to check."),
            quiet: true,
        }),
    }
    cards
}

/// The page for the scan as it stands: none read yet, failed, or found.
pub fn page(scan: Option<&Result<Scan, Failure>>) -> Page {
    match scan {
        None => Page::Reading,
        Some(Err(why)) => Page::Failed(failure(why)),
        Some(Ok(scan)) => Page::Found {
            store: match scan.store.state {
                StoreState::Plugin => STORE_PLUGIN,
                StoreState::None => STORE_NONE,
                StoreState::Unreadable | StoreState::Other(_) => STORE_UNREADABLE,
            },
            cards: cards(scan),
        },
    }
}

/// Whether Pick chats leads anywhere: the scan found a chat that can come.
pub fn can_pick(scan: Option<&Result<Scan, Failure>>) -> bool {
    matches!(scan, Some(Ok(scan)) if scan.chats.iter().any(|chat| off(chat).is_none()))
}

/// Whether Settings and the Projects place offer the sheet: the scan found
/// something not yet imported, an import is running, which the sheet shows
/// again, or the scan couldn't look everywhere. A failed scan, an old store
/// it couldn't read, or a harness listing that didn't answer can't say there
/// is nothing to import, so the entry stays and the sheet says why; hiding
/// it left a computer with old chats showing no way to import them.
pub fn offered(scan: Option<&Result<Scan, Failure>>, running: bool) -> bool {
    running
        || match scan {
            Some(Ok(scan)) => {
                (scan.opencode1_chats != Some(0) && opencode1(scan).is_empty())
                    || scan.chats.iter().any(|chat| {
                        !matches!(chat.reason, Some(Reason::Imported | Reason::Retired))
                    })
                    || incomplete(scan)
            }
            Some(Err(_)) => true,
            None => false,
        }
}

/// A store is there, but the scan couldn't read it or a listing of its
/// chats didn't answer. With no store at all there is nothing to look for.
fn incomplete(scan: &Scan) -> bool {
    match scan.store.state {
        StoreState::None => false,
        StoreState::Plugin => !scan.listings.answered(),
        StoreState::Unreadable | StoreState::Other(_) => true,
    }
}
