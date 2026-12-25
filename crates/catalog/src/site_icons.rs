//! A website's own icon, for the Secrets page's rows that name a website:
//! an API key's host ("Used on app.example.com") and a site login's origin
//! ("Signs in at https://www.example.org"). Each Alfonso app downloads the
//! icon itself, from the website, with no outside icon service.
//!
//! The rules here have no network and no window: which names may be asked
//! at all and which addresses may be connected to (`host`), where a page
//! names its icon (`links`), the order the places are tried in (`find`),
//! which answers count as an icon (`body`), how long a saved icon or a miss
//! is kept (`record`), and how many downloads run at once (`queue`). The app
//! runs the requests, turns the icon into a small picture and saves it.

pub mod body;
pub mod find;
pub mod host;
pub mod links;
pub mod queue;
pub mod record;

use std::time::Duration;

/// How long one request may take, from connecting to the last byte.
pub const TIMEOUT: Duration = Duration::from_secs(10);
/// How many redirects one request may follow.
pub const MAX_REDIRECTS: usize = 3;
/// How much of a website's front page is read for its icon links, which sit
/// in its head; the rest is never read.
pub const PAGE_LIMIT: usize = 512 * 1024;
/// The largest icon file taken. A larger one is not an icon.
pub const ICON_LIMIT: usize = 256 * 1024;
/// How many downloads run at once, across every website.
pub const AT_ONCE: usize = 4;
/// The user agent sent: plain, naming neither the app nor the person.
pub const USER_AGENT: &str = "Mozilla/5.0";
/// The side of the saved picture in pixels: twice the row's 27 point tile,
/// so it stays sharp on a high-density screen.
pub const PIXELS: u32 = 54;

#[cfg(test)]
mod tests;
