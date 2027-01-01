//! One program list per connection in use by a new chat form. An older
//! service can lack this read; a failed read is never an older service.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use alfonso_core::panes::details_dialog::remote_actions::Offer;
use alfonso_core::wire::quick_sessions::{Host, HostState, decode_hosts, hosts};
use alfonso_core::wire::{Op, call_options};

use super::{Data, project_computers::offer_now, reach::WritePlace};
use crate::shown::Shown;
use crate::state::{App, WindowId};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum List {
    Older,
    Reading,
    Failed,
    Read(Arc<[Host]>),
}

impl List {
    /// Readiness is about the program. Routing still has to offer a model.
    /// With no ready program, Model Runner can explain how to add a model
    /// without inviting the person to install a different program first.
    pub(crate) fn first_for_hire(&self) -> Option<&'static str> {
        use alfonso_core::wire::harness_switch::MODEL_RUNNER;
        let Self::Read(rows) = self else { return None };
        rows.iter()
            .filter(|row| row.can_hire())
            .find_map(|row| program(row, false))
            .or_else(|| {
                rows.iter()
                    .any(|row| {
                        row.state == HostState::NoModels
                            && program(row, false) == Some(MODEL_RUNNER)
                    })
                    .then_some(MODEL_RUNNER)
            })
    }

    pub(crate) fn allows(&self, harness: &str, quick: bool) -> bool {
        match self {
            Self::Older => alfonso_core::wire::hire::HARNESSES.contains(&harness),
            Self::Read(rows) => rows.iter().any(|row| {
                row.harness == harness
                    && program(row, quick).is_some()
                    && if quick {
                        row.can_open()
                    } else {
                        row.can_hire()
                    }
            }),
            _ => false,
        }
    }

    pub(crate) fn label(&self, harness: &str, quick: bool) -> String {
        match self {
            Self::Older => alfonso_core::model::harness_name(harness),
            Self::Reading => "Checking programs…".into(),
            Self::Failed => "Couldn’t read programs".into(),
            Self::Read(rows) => rows
                .iter()
                .find(|row| row.harness == harness && program(row, quick).is_some())
                .map_or_else(|| "Choose a program…".into(), |row| row.title.clone()),
        }
    }
}

#[cfg(test)]
pub(crate) fn recorded_here(s: &mut App, body: serde_json::Value) {
    let rows =
        decode_hosts(&serde_json::to_vec(&serde_json::json!({"result":body})).unwrap()).unwrap();
    observe(&mut s.data, Some((0, true)));
    s.data
        .programs
        .by_place
        .insert(WritePlace::Here, (0, List::Read(rows.into())));
}

/// A name offered by the service must identify the same runner the
/// form would actually use. Pi supports quick sessions, not hiring a Fonso.
pub(crate) fn program(row: &Host, quick: bool) -> Option<&'static str> {
    use alfonso_core::wire::harness_switch::{PI, choices_runner};
    if quick && row.quick_session && row.harness == PI && row.runner == "thalamus-harness" {
        return Some(PI);
    }
    if !(if quick { row.quick_session } else { row.hire }) {
        return None;
    }
    alfonso_core::wire::hire::HARNESSES
        .into_iter()
        .find(|h| *h == row.harness && choices_runner(h) == Some(&row.runner))
}

#[derive(Default)]
pub(crate) struct Lists {
    local: Option<(u64, bool)>,
    /// Only the selected program's label can use a list from before a relist.
    local_drawn: Option<(u64, Arc<[Host]>)>,
    next: u64,
    by_place: HashMap<WritePlace, (u64, List)>,
    /// Lists to read again. What they hold stays in use until the answer.
    due: HashSet<WritePlace>,
    /// The window that was in front at the last look.
    front: Option<WindowId>,
}

pub(super) fn observe(data: &mut Data, local: Option<(u64, bool)>) {
    Shown::apply(&mut data.programs, |lists| {
        let changed = lists.local != local;
        if changed {
            lists.local = local;
            lists.by_place.remove(&WritePlace::Here);
        }
        let keep = lists
            .local_drawn
            .as_ref()
            .is_some_and(|(epoch, _)| local == Some((*epoch, true)));
        let forgotten = !keep && lists.local_drawn.take().is_some();
        changed || forgotten
    });
}

pub(super) fn relist_here(data: &mut Data) {
    Shown::apply(&mut data.programs, |lists| {
        let Some((epoch, _)) = lists.local.take() else {
            return false;
        };
        if let Some((_, List::Read(rows))) = lists.by_place.remove(&WritePlace::Here) {
            lists.local_drawn = Some((epoch, rows));
        }
        true
    });
}

fn offer(s: &App, place: &WritePlace) -> Offer {
    match place {
        WritePlace::Here => {
            let Some((epoch, offered)) = s.data.programs.local else {
                return if s
                    .live
                    .as_ref()
                    .and_then(|l| l.document_consumer())
                    .is_some()
                {
                    Offer::Unknown
                } else {
                    Offer::Absent
                };
            };
            if s.live
                .as_ref()
                .and_then(|l| l.document_consumer())
                .is_some_and(|c| c.current_epoch() != epoch)
            {
                Offer::Unknown
            } else if offered {
                Offer::Shared
            } else {
                Offer::Absent
            }
        }
        WritePlace::Paired { fingerprint, .. } if place.link_current(&s.data) => {
            offer_now(&s.data, fingerprint, Op::CoreChatHosts)
        }
        _ => Offer::Unknown,
    }
}

pub(crate) fn list(s: &App, place: &WritePlace) -> List {
    match offer(s, place) {
        Offer::Absent => List::Older,
        Offer::Shared => s
            .data
            .programs
            .by_place
            .get(place)
            .map_or(List::Reading, |(_, list)| list.clone()),
        _ => List::Reading,
    }
}

/// A caption for the program that was picked, not a list of programs that
/// can be picked or used now.
pub(super) fn label(s: &App, place: &WritePlace, harness: &str, quick: bool) -> String {
    let list = list(s, place);
    if matches!(list, List::Reading)
        && matches!(place, WritePlace::Here)
        && let Some(label) = local_label(s, harness, quick)
    {
        label
    } else {
        list.label(harness, quick)
    }
}

pub(super) fn local_label(s: &App, harness: &str, quick: bool) -> Option<String> {
    let (epoch, rows) = s.data.programs.local_drawn.as_ref()?;
    (s.data.sign_ins_transport_epoch == Some(*epoch))
        .then(|| List::Read(rows.clone()).label(harness, quick))
}

/// Installing or switching a program on invalidates pending replies too.
/// Paired computers have independent installations and lists.
pub(super) fn changed_here(data: &mut Data) {
    Shown::apply(&mut data.programs, |lists| {
        lists.by_place.remove(&WritePlace::Here).is_some() | lists.local_drawn.take().is_some()
    });
}

pub(crate) fn again(s: &mut App, place: &WritePlace) {
    if matches!(list(s, place), List::Read(_) | List::Failed) {
        s.data.programs.by_place.remove(place);
        s.wake_for_poll();
    }
}

/// Reads the list again and keeps what it holds until the answer, since the
/// person may have installed a program outside the app meanwhile.
pub(crate) fn look(s: &mut App, place: &WritePlace) {
    if matches!(list(s, place), List::Read(_) | List::Failed) {
        Shown::quiet(&mut s.data.programs).due.insert(place.clone());
        s.wake_for_poll();
    }
}

pub(crate) fn poll(s: &mut App) -> bool {
    let mut wanted = HashSet::new();
    crate::dialog::hire::program_places(s, &mut wanted);
    super::quick_sessions::forms::program_places(s, &mut wanted);
    wanted.retain(|place| offer(s, place) == Offer::Shared);
    let mut changed = false;
    Shown::apply(&mut s.data.programs, |lists| {
        let before = lists.by_place.len();
        lists.by_place.retain(|place, _| wanted.contains(place));
        changed = before != lists.by_place.len();
        changed
    });
    let front = s
        .windows
        .ids()
        .into_iter()
        .find(|window| *Shown::peek(&s.windows.get(*window).window_active));
    let lists = Shown::quiet(&mut s.data.programs);
    lists.due.retain(|place| wanted.contains(place));
    if front.is_some() && lists.front != front {
        lists.due.extend(wanted.iter().cloned());
    }
    lists.front = front;
    let Some(live) = Shown::peek(&s.live).as_ref() else {
        return changed;
    };
    for place in wanted {
        let lists = Shown::peek(&s.data.programs);
        if lists.by_place.contains_key(&place) && !lists.due.contains(&place) {
            continue;
        }
        let Some(link) = live.write_at(&mut s.data, &place) else {
            continue;
        };
        let lists = Shown::quiet(&mut s.data.programs);
        lists.next += 1;
        let number = lists.next;
        lists.due.remove(&place);
        lists
            .by_place
            .entry(place.clone())
            .or_insert((number, List::Reading))
            .0 = number;
        let out = live.out.clone();
        live.runtime.spawn(async move {
            let read = hosts();
            let answer = link.read(read.op(), read.params(), call_options()).await;
            let rows = answer.ok().and_then(|bytes| decode_hosts(&bytes).ok());
            out.change(move |data| {
                if !place.link_current(data) {
                    return;
                }
                let here = matches!(place, WritePlace::Here);
                Shown::apply(&mut data.programs, |lists| {
                    let Some((_, held)) = lists
                        .by_place
                        .get_mut(&place)
                        .filter(|(asked, _)| *asked == number)
                    else {
                        return false;
                    };
                    let list = match rows {
                        Some(rows) => List::Read(rows.into()),
                        // A second look that failed takes nothing away.
                        None if matches!(held, List::Read(_)) => return false,
                        None => List::Failed,
                    };
                    let changed = *held != list;
                    *held = list;
                    (here && lists.local_drawn.take().is_some()) | changed
                });
            });
        });
    }
    changed
}
