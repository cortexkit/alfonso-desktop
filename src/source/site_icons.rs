//! The websites' own icons: the Secrets page's rows show them in place of
//! the generic key or globe, and Sign-ins & keys on the rows of servers the
//! person added by their address ([`alfonso_core::site_icons`] has the rules).
//!
//! A row in sight names its website as it is drawn ([`picture`]); the
//! next poll queues the website for a turn ([`job`]). At most four turns
//! run at once, one per website, each on the app's runtime: it reads the
//! website's saved icon and record from the app's cache folder ([`cache`])
//! and, when the record is missing or due, asks the website ([`client`]),
//! makes the small picture ([`picture`](mod@picture)) and saves both. Every
//! file and decode runs on a thread for slow work, never the window's. A
//! failure is logged once, recorded, and not tried again until the record
//! is due. An icon that can't be read, or a saved picture that can't be
//! drawn, leaves the row's generic glyph.
//!
//! Only the person's own live window downloads. A window drawn for a
//! picture, a script, a test or the review copy reads the cache and never
//! asks a website anything.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

use alfonso_core::site_icons::queue::Queue;
use alfonso_core::site_icons::record::Outcome;
use rune::Image;

use crate::{shown::Shown, state::App};

mod cache;
mod client;
mod job;
mod picture;
#[cfg(test)]
pub(crate) mod tests;

use job::{Arrival, Picture, Tools, Turn};
pub(crate) use picture::picture as icon_png;

/// What the app knows of one website asked for since it started.
#[derive(Default)]
struct Known {
    /// The saved icon, as a PNG of [`PIXELS`](alfonso_core::site_icons::PIXELS)
    /// a side.
    png: Option<Arc<[u8]>>,
    /// When a row in sight may ask for the website again: once its record
    /// is due, and only in a window that may download. None while its turn
    /// waits or runs.
    again_at: Option<i64>,
}

/// The icons every window shares.
#[derive(Default)]
pub(crate) struct Held {
    /// Each website's icon as the rows draw it, once the window's image
    /// cache has it.
    shown: HashMap<String, Image>,
    known: HashMap<String, Known>,
    queue: Queue,
    /// The websites rows in sight named since the last poll. A draw adds to
    /// it, so it can't need a mutable borrow.
    asked: RefCell<BTreeSet<String>>,
    /// What the turns handed back, waiting for the poll.
    arrivals: Vec<Arrival>,
    /// A saved icon has no picture yet: the window's image cache didn't
    /// exist when it arrived.
    unmade: bool,
    /// Stands in for the runtime, the cache folder and the websites in a
    /// test.
    #[cfg(test)]
    pub(crate) stand_in: Option<tests::StandIn>,
}

/// The icon of the website `host` for a row in sight, when one is saved.
/// A website the app hasn't read yet, or is due to ask again, is named for
/// the next poll.
pub(crate) fn picture(s: &App, host: &str) -> Option<Image> {
    let held = &*s.data.site_icons;
    let ask = match held.known.get(host) {
        None => true,
        Some(known) => known.again_at.is_some_and(|at| s.fleet_model().now >= at),
    };
    if ask && held.asked.borrow_mut().insert(host.to_owned()) {
        s.wake_for_poll();
    }
    held.shown.get(host).cloned()
}

/// The icon of `host` when one is already saved. Asks nothing, so a name an
/// agent wrote never makes this computer contact the site.
pub(crate) fn saved(s: &App, host: &str) -> Option<Image> {
    s.data.site_icons.shown.get(host).cloned()
}

/// Shows `png` as `host`'s saved icon, as if read from the cache, for a
/// picture of the page that reads no cache folder.
pub(crate) fn show_saved(s: &mut App, host: &str, png: Vec<u8>) {
    let held = &mut *s.data.site_icons;
    held.known.insert(
        host.to_owned(),
        Known {
            png: Some(png.into()),
            again_at: None,
        },
    );
    let removed = held.shown.remove(host).is_some();
    held.unmade = true;
    show_pictures(s, removed);
}

/// The app's cache folder for the icons. None in a run drawing the sample
/// fleet, whose websites are invented.
fn folder(s: &App) -> Option<PathBuf> {
    #[cfg(test)]
    {
        Shown::peek(&s.data.site_icons)
            .stand_in
            .as_ref()
            .and_then(|stand_in| stand_in.folder.clone())
    }
    #[cfg(not(test))]
    {
        (!s.sample())
            .then(dirs::cache_dir)
            .flatten()
            .filter(|folder| folder.is_absolute())
            .map(|folder| folder.join("Alfonso").join("site-icons"))
    }
}

/// Whether this run may download icons: the person's own live window, with
/// no window that only looks (a picture, a script, the review copy). A
/// test's stand-in websites count as live only when it says so.
fn may_download(s: &App) -> bool {
    let run = s.run();
    #[cfg(not(test))]
    let live = run.desktop(|| ()).is_some() && s.live.is_some();
    #[cfg(test)]
    let live = Shown::peek(&s.data.site_icons)
        .stand_in
        .as_ref()
        .is_some_and(|stand_in| stand_in.downloads);
    live && !run.draws_pictures()
        && !s.sample()
        && !s.windows.iter().any(|window| window.gate.looks_only())
}

/// Takes what the turns handed back, queues the websites the rows in sight
/// asked for, and starts the turns that may start. Nothing here waits on a
/// file, a decoder or a website. True when a row's icon changed.
pub(crate) fn poll(s: &mut App) -> bool {
    let held = Shown::quiet(&mut s.data.site_icons);
    let asked = std::mem::take(&mut *held.asked.borrow_mut());
    #[allow(unused_mut)]
    let mut arrivals = std::mem::take(&mut held.arrivals);
    #[cfg(test)]
    if let Some(stand_in) = &held.stand_in {
        arrivals.extend(stand_in.take());
    }
    if asked.is_empty() && arrivals.is_empty() && !held.unmade {
        return false;
    }
    let now = s.app_clock_ms();
    let download = may_download(s);
    let folder = folder(s);
    let held = Shown::quiet(&mut s.data.site_icons);
    // Whether a picture the rows drew was dropped.
    let mut removed = false;
    for arrival in arrivals {
        match arrival {
            Arrival::Saved { host, png } => {
                let known = held.known.entry(host).or_default();
                if known.png.is_none() {
                    known.png = Some(png.into());
                    held.unmade = true;
                }
            }
            Arrival::Ended {
                host,
                record,
                picture,
            } => {
                held.queue.done(&host);
                let known = held.known.entry(host.clone()).or_default();
                known.again_at = record
                    .filter(|_| download)
                    .map(|record| record.fetched_at_ms + keep_ms(record.outcome));
                match picture {
                    Picture::Kept => {}
                    Picture::Made(png) => {
                        known.png = Some(png.into());
                        removed |= held.shown.remove(&host).is_some();
                        held.unmade = true;
                    }
                    Picture::Dropped => {
                        known.png = None;
                        removed |= held.shown.remove(&host).is_some();
                    }
                }
            }
        }
    }
    for host in asked {
        match held.known.get_mut(&host) {
            None => {
                held.known.insert(host.clone(), Known::default());
                held.queue.ask(&host);
            }
            // Asked again once its record fell due.
            Some(known) if download && known.again_at.is_some_and(|at| now >= at) => {
                known.again_at = None;
                held.queue.ask(&host);
            }
            Some(_) => {}
        }
    }
    while let Some(host) = Shown::quiet(&mut s.data.site_icons).queue.start_next() {
        let turn = Turn {
            host,
            now,
            folder: folder.clone(),
            download,
        };
        start(s, turn);
    }
    show_pictures(s, removed)
}

fn keep_ms(outcome: Outcome) -> i64 {
    match outcome {
        Outcome::Found => alfonso_core::site_icons::record::FOUND_FOR_MS,
        Outcome::None | Outcome::Failed => alfonso_core::site_icons::record::MISSED_FOR_MS,
    }
}

/// Makes the window's picture of each saved icon it doesn't show yet.
/// `removed` says a picture the rows drew was already dropped. True when
/// what the rows draw changed; only then is the shared value written, so
/// the panes that draw it are built again.
fn show_pictures(s: &mut App, removed: bool) -> bool {
    let creatures = Shown::peek(&s.creatures);
    let held = Shown::peek(&s.data.site_icons);
    let mut unmade = false;
    let mut made = Vec::new();
    if held.unmade {
        for (host, known) in &held.known {
            let Some(png) = &known.png else { continue };
            if held.shown.contains_key(host) {
                continue;
            }
            match creatures.picture(png.clone()) {
                Some(image) => made.push((host.clone(), image)),
                None => unmade = true,
            }
        }
    }
    Shown::quiet(&mut s.data.site_icons).unmade = unmade;
    if made.is_empty() && !removed {
        return false;
    }
    s.data.site_icons.shown.extend(made);
    true
}

/// Starts `turn` on the app's runtime, or a test's.
fn start(s: &mut App, turn: Turn) {
    #[cfg(test)]
    if let Some(stand_in) = &Shown::peek(&s.data.site_icons).stand_in {
        stand_in.start(turn);
        return;
    }
    let Some(live) = s.live.as_ref() else {
        // No runtime to read the cache on: the website keeps the generic
        // glyph, and its place in the queue is free again.
        Shown::quiet(&mut s.data.site_icons).queue.done(&turn.host);
        return;
    };
    let out = live.out.clone();
    let deliver = move |arrival| {
        out.change(move |data| Shown::quiet(&mut data.site_icons).arrivals.push(arrival));
    };
    live.runtime.spawn(job::run(turn, Tools::app(), deliver));
}
