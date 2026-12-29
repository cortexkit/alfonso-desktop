//! Both forms show the computer's own list in its order. A press names
//! the program, not its position on a list that may have changed.

use super::{Item, Opened};
use crate::source::programs::{self, List};
use crate::source::reach::WritePlace;
use crate::state::App;
use alfonso_core::wire::quick_sessions::HostState;
use rune::Tx;

pub(crate) fn choices(
    anchor: &str,
    place: WritePlace,
    list: List,
    selected: Option<&str>,
    quick: bool,
    choose: impl Fn(&mut App, &mut Tx, &WritePlace, &'static str) + Clone + 'static,
) -> Opened {
    let mut checked = None;
    let mut ends = vec![];
    let mut refused = vec![];
    let mut items = vec![];
    if let List::Read(rows) = &list {
        for row in rows.iter() {
            let Some(name) = programs::program(row, quick) else {
                continue;
            };
            let at = items.len();
            if selected == Some(name) {
                checked = Some(at);
            }
            let note = match row.state {
                HostState::Ready => None,
                HostState::NotInstalled => Some("Not installed"),
                HostState::SwitchedOff => Some("Switched off"),
                HostState::Broken => Some("Can’t start"),
                HostState::NotAllowed => Some("Not allowed"),
                HostState::NoModels => Some("No models"),
                HostState::NotAnswering => Some("Not responding"),
                HostState::Unknown => Some("Unavailable"),
            };
            if let Some(reason) = note {
                ends.push((at, reason.to_owned()));
                refused.push(at);
            }
            let (place, listed, choose) = (place.clone(), list.clone(), choose.clone());
            items.push(Item::action(row.title.clone(), move |s, tx| {
                if listed.allows(name, quick) && programs::list(s, &place) == listed {
                    choose(s, tx, &place, name);
                }
            }));
        }
    }
    if items.is_empty() {
        let label = match list {
            List::Reading => "Checking programs…",
            List::Failed => "Couldn’t read programs",
            _ => "No programs available",
        };
        items.push(Item::action(label, |_, _| {}));
        refused.push(0);
    }
    if !matches!(list, List::Reading) && items.len() == refused.len() {
        items.push(Item::action("Check again", move |s, _| {
            programs::again(s, &place)
        }));
    }
    Opened::new(anchor.into(), "Runs on", items)
        .ends(ends)
        .refused(refused)
        .checked(checked)
        .highlight_checked()
        .align_start()
}
