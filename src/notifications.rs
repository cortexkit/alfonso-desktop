//! Watches where waiting items were sent and turns those routed here into
//! system notifications. The window's poll handles clicks as navigation only.

use std::{collections::HashSet, path::PathBuf, sync::mpsc::Receiver};

use alfonso_core::{
    model::Model,
    notify::{
        Notifier, Opens, PictureFor, REPLY_GRACE, Why, ask_words, notice_words, pictured_alfonso,
    },
    panes::settings::computer_permissions::{Hint, Hints},
    wire::{
        asks::Pending,
        delivery::{Deliver, Kind, Watched},
        user_notices::{Notice, State},
    },
};
use rune::Tx;

use crate::{
    source::{Data, Live},
    state::App,
};

pub(crate) mod creature;
mod open;
mod platform;
#[cfg(test)]
mod tests;

pub(crate) use platform::identify;
#[cfg(target_os = "linux")]
pub(crate) use platform::post_startup_failure;

struct Click {
    key: String,
    run: String,
    /// The desktop's permission to bring a window forward for this press. Only
    /// Linux sends one, and Wayland leaves the window behind without it.
    token: Option<String>,
}

/// A press delivered to its window. Only navigation waits for a frame.
pub(crate) struct Pressed {
    opens: Opens,
}

impl From<Opens> for Pressed {
    fn from(opens: Opens) -> Self {
        Self { opens }
    }
}

struct Post {
    key: String,
    run: String,
    title: String,
    body: String,
    picture: Option<PathBuf>,
}

trait Poster {
    fn post(&mut self, post: Post) -> bool;
    fn remove(&mut self, key: &str);
}

struct Reply {
    due: f64,
    opens: Opens,
    why: Why,
}

/// Separate from the operating system so a list change, a delivery decision
/// and a click can be played back without a notification center or a link.
#[derive(Default)]
struct Policy {
    notifier: Notifier,
    off: bool,
    replies: Vec<Reply>,
    posted: HashSet<Opens>,
    /// The paired computers whose first list of asks was learned.
    computers_read: HashSet<String>,
    run: String,
    pictures: Option<creature::Cache>,
}

struct Items<'a> {
    asks: Option<Vec<&'a Pending>>,
    /// Each paired computer whose list of asks has been read, with the asks
    /// it holds waiting.
    computers: Vec<(&'a str, Vec<&'a Pending>)>,
    cards: Option<Vec<&'a str>>,
    notices: Option<Vec<Notice>>,
    /// The permissions a Fonso needs on this Mac.
    hints: &'a Hints,
    model: &'a Model,
    /// The approval cards and the paired computers that list them, so an
    /// approval's notification names who asks as its dialog does; none in a
    /// test that plays back asks alone.
    data: Option<&'a Data>,
}

impl<'a> Items<'a> {
    fn of(data: &'a Data, model: &'a Model) -> Self {
        let asks = data.asks.pending.read.then(|| data.asks.waiting());
        let computers = data
            .asks
            .read_computers()
            .map(|computer| {
                let listed = asks
                    .iter()
                    .flatten()
                    .filter(|p| data.asks.computer_of(&p.ask.id) == Some(Some(computer)))
                    .copied()
                    .collect();
                (computer, listed)
            })
            .collect();
        Self {
            asks,
            computers,
            cards: data
                .approvals
                .read
                .then(|| data.approvals.cards.keys().map(String::as_str).collect()),
            notices: data.notices.read().then(|| data.notices.list()),
            hints: &data.permission_setup.hints,
            model,
            data: Some(data),
        }
    }

    /// Whether the person already read what a notice about their notes would
    /// tell: the answers stood beside a document they have open.
    fn shows_already(&self, opens: &Opens, why: &Why) -> bool {
        let (Opens::Ask(id), Why::Reviewed { changed: false, .. }, Some(data)) =
            (opens, why, self.data)
        else {
            return false;
        };
        let mut listed = self.asks.iter().flatten();
        listed.find(|held| held.ask.id == *id).is_some_and(|held| {
            !held.ask.reviews.iter().any(|review| {
                (review.answered_at).is_some_and(|at| data.seen_reviews.is_new(&review.id, at))
            })
        })
    }
}

impl Policy {
    fn lists(&mut self, items: &Items, clock: f64, poster: &mut impl Poster) -> Option<f64> {
        let mut next: Option<f64> = None;
        if let Some(asks) = &items.asks {
            // A paired computer's first list is learned, as this computer's
            // first list is: what waited there before raises nothing.
            self.computers_read
                .retain(|held| items.computers.iter().any(|(computer, _)| computer == held));
            for (computer, listed) in &items.computers {
                if self.computers_read.insert((*computer).to_owned()) {
                    self.notifier.learn_asks(listed.iter().copied());
                }
            }
            for (opens, why) in self.notifier.asks(asks.iter().copied()) {
                if matches!(why, Why::Replied { .. }) {
                    let due = clock + REPLY_GRACE.as_secs_f64();
                    self.replies.push(Reply { due, opens, why });
                    next = Some(due);
                } else if items.shows_already(&opens, &why) {
                    // The person has the document open and read the answers there.
                } else {
                    self.post(&opens, &why, items, poster);
                }
            }
        }
        match (&items.cards, items.data) {
            (Some(_), Some(data)) => self.notifier.cards_of(&data.approvals),
            (Some(cards), None) => self.notifier.cards(cards.iter().copied()),
            (None, _) => {}
        }
        if let (Some(asks), Some(cards)) = (&items.asks, &items.cards) {
            for opens in self.notifier.withdrawn(
                asks.iter().map(|p| p.ask.id.as_str()),
                cards.iter().copied(),
            ) {
                self.remove(&opens, poster);
            }
        }
        if let Some(notices) = &items.notices {
            let raised = self.notifier.notices(notices);
            let unread = notices
                .iter()
                .filter(|n| n.state == State::Unread && !n.muted)
                .map(|n| n.id)
                .collect::<Vec<_>>();
            for opens in self.notifier.notices_settled(&unread) {
                self.remove(&opens, poster);
            }
            for opens in raised {
                self.post(&opens, &Why::Asked, items, poster);
            }
        }
        next
    }

    fn decisions(
        &mut self,
        kind: Kind,
        decisions: &[(String, Deliver)],
        items: &Items,
        poster: &mut impl Poster,
    ) {
        for opens in self.notifier.decided(kind, decisions) {
            self.post(&opens, &Why::Asked, items, poster);
        }
    }

    /// Raises and takes away the hints that a Fonso needs a permission on
    /// this Mac. While a window of the app is in front the person sees the
    /// hint itself, so none is raised.
    fn permissions(&mut self, items: &Items, in_front: bool, poster: &mut impl Poster) {
        let (raised, gone) = self.notifier.permissions(items.hints, in_front);
        for opens in gone {
            self.remove(&opens, poster);
        }
        for opens in raised {
            self.post(&opens, &Why::Asked, items, poster);
        }
    }

    fn due_replies(
        &mut self,
        clock: f64,
        items: &Items,
        seen: impl Fn(&str, i64) -> bool,
        poster: &mut impl Poster,
    ) {
        for reply in std::mem::take(&mut self.replies) {
            if reply.due > clock {
                self.replies.push(reply);
            } else if let (Opens::Ask(id), Why::Replied { at_ms, .. }) = (&reply.opens, &reply.why)
                && !seen(id, *at_ms)
                && items
                    .asks
                    .as_ref()
                    .is_some_and(|rows| rows.iter().any(|p| &p.ask.id == id))
            {
                self.post(&reply.opens, &reply.why, items, poster);
            }
        }
    }

    fn post(&mut self, opens: &Opens, why: &Why, items: &Items, poster: &mut impl Poster) {
        if self.off {
            return;
        }
        let item = match opens {
            Opens::Ask(id) | Opens::Card(id) => items
                .model
                .asks
                .iter()
                .find(|ask| &ask.id == id)
                .map(|ask| {
                    let computer = items.data.and_then(|data| {
                        let computer = data.approvals.computer_of(&ask.id)?;
                        Some(data.approval_computer_name(computer))
                    });
                    let card = items
                        .data
                        .and_then(|data| data.approvals.cards.get(&ask.id));
                    let words = ask_words(ask, why, items.model, card, computer.as_deref());
                    (words, Some(PictureFor::Ask(ask)))
                }),
            Opens::Notice(id) => items
                .notices
                .as_ref()
                .and_then(|held| held.iter().find(|n| n.id == *id))
                .map(|notice| {
                    let picture = PictureFor::Notice(&notice.sender);
                    (notice_words(notice), Some(picture))
                }),
            // Connected Devices' news is posted separately from the service's
            // approval and notice feeds.
            Opens::ComputerAdded(_) => None,
            // Subconscious doesn't say which Fonso asked, so it has no
            // picture.
            Opens::ComputerPermissions(feature) => items
                .hints
                .shown()
                .iter()
                .find(|hint| hint.feature == *feature)
                .map(|hint| ((hint.words(), Hint::notification_body()), None)),
        };
        if let Some(((title, body), subject)) = item
            && poster.post(Post {
                key: opens.key(),
                run: self.run.clone(),
                title,
                body,
                picture: self.pictures.as_ref().and_then(|cache| {
                    let agent = pictured_alfonso(items.model, subject?)?;
                    cache.path(agent.creature.as_deref()?, items.model.mood(agent))
                }),
            })
        {
            self.posted.insert(opens.clone());
        }
    }

    fn remove(&mut self, opens: &Opens, poster: &mut impl Poster) {
        self.replies.retain(|reply| &reply.opens != opens);
        if self.posted.remove(opens) {
            poster.remove(&opens.key());
        }
    }

    fn clicked(&mut self, click: Click) -> Option<(Opens, Option<String>)> {
        if click.run != self.run {
            return None;
        }
        let opens = Opens::of_key(&click.key)?;
        if !self.posted.remove(&opens) {
            return None;
        }
        self.notifier.opened(&opens);
        Some((opens, click.token))
    }
}

pub(crate) struct Driver {
    policy: Policy,
    pub(crate) creature_writer: Option<creature::Writer>,
    platform: platform::System,
    listed: bool,
    checked: Option<f64>,
    permission: Option<Receiver<Option<bool>>>,
    following: [Following; 2],
}

#[derive(Default)]
struct Following {
    ids: Vec<String>,
    reports: Option<tokio::sync::mpsc::UnboundedReceiver<Watched>>,
}

impl Following {
    fn set(&mut self, kind: Kind, ids: Vec<String>, live: &Live) {
        if self.ids != ids {
            self.reports = (!ids.is_empty())
                .then(|| live.follow_delivery(kind, ids.clone()))
                .flatten();
            if ids.is_empty() || self.reports.is_some() {
                self.ids = ids;
            } else {
                self.ids.clear();
            }
        }
    }
}

impl Driver {
    pub(crate) fn start(
        live: &Live,
        pictures: Option<creature::Cache>,
        app: rune::AppHandle<App>,
    ) -> Self {
        use std::hash::{BuildHasher as _, Hasher as _, RandomState};
        let run = format!("{:016x}", RandomState::new().build_hasher().finish());
        let platform = platform::System::new(live, move |click| {
            // Wayland can withhold frames from a covered window. Ask for
            // focus on the event loop, not in the frame that focus enables.
            app.update_if(move |s, _| {
                let Some(driver) = crate::shown::Shown::quiet(&mut s.notifications).as_mut() else {
                    return false;
                };
                let Some((opens, token)) = driver.policy.clicked(click) else {
                    return false;
                };
                open::activate(s, opens, token, platform::focus);
                true
            });
        });
        Self {
            creature_writer: pictures.as_ref().map(|cache| cache.start(live)),
            policy: Policy {
                run,
                pictures,
                ..Policy::default()
            },
            platform,
            listed: false,
            checked: None,
            permission: None,
            following: Default::default(),
        }
    }

    fn check_permission(&mut self, clock: f64, live: &Live) {
        const RECHECK: f64 = 60.;
        if let Some(answer) = &self.permission
            && let Ok(allowed) = answer.try_recv()
        {
            self.permission = None;
            let off = allowed == Some(false);
            if off != self.policy.off {
                self.policy.off = off;
                alfonso_core::log_line!(
                    "notifications: the system has them {}",
                    if off { "off" } else { "on" }
                );
            }
        }
        if self.checked.is_none_or(|last| clock >= last + RECHECK) {
            self.checked = Some(clock);
            self.permission = platform::allowed(live);
        }
    }
}

impl App {
    pub(crate) fn poll_notifications(&mut self, changed: bool, tx: &mut Tx) -> bool {
        // Only this window can navigate to what the click named.
        let left = open::run_clicks(self, tx);
        let now = crate::shared_clock::now(self, tx);
        let clock = now.seconds();
        if self.notifications.is_none() || self.live.is_none() {
            return left;
        }
        let zone = self.zone();
        // The driver's state (what it follows, when it last asked for the
        // system's permission, the replies it waits to announce) is
        // bookkeeping: no draw reads `notifications`. What a draw shows of it,
        // whether notifications are off, is its own cell, written below only
        // when it changes.
        let (Some(driver), Some(live)) = (
            crate::shown::Shown::quiet(&mut self.notifications).as_mut(),
            &*self.live,
        ) else {
            return left;
        };
        driver.check_permission(clock, live);
        let permission_changed = *self.notifications_off != driver.policy.off;
        if permission_changed {
            *self.notifications_off = driver.policy.off;
        }
        // Apply the lists first, so an old watch can't show an item that
        // stopped waiting in the same poll. The first poll learns lists
        // already available when the driver started.
        let items = Items::of(&self.data, &self.model);
        let first = !std::mem::replace(&mut driver.listed, true);
        if (first || changed)
            && let Some(due) = driver.policy.lists(&items, clock, &mut driver.platform)
        {
            tx.wake_at(now.wake(due));
        }
        let in_front = self.windows.iter().any(|window| *window.window_active);
        driver
            .policy
            .permissions(&items, in_front, &mut driver.platform);
        for (following, kind) in driver.following.iter_mut().zip([Kind::Card, Kind::Notice]) {
            if let Some(reports) = &mut following.reports {
                while let Ok(report) = reports.try_recv() {
                    match report {
                        Watched::Decided(rows) => {
                            driver
                                .policy
                                .decisions(kind, &rows, &items, &mut driver.platform)
                        }
                        Watched::Down(reason) => alfonso_core::log_line!(
                            "notifications: following where prefrontal sent {kind:?}s: {reason}"
                        ),
                    }
                }
            }
            following.set(kind, driver.policy.notifier.followed(kind), live);
        }
        driver.policy.due_replies(
            clock,
            &items,
            |id, at| self.panes.needs.reply_seen(id, at),
            &mut driver.platform,
        );
        if self.windows.iter().any(|window| !window.gate.looks_only()) {
            let news = &*self.data.computer_add_news;
            let current: std::collections::HashSet<_> =
                news.announcements().map(|row| &row.request).collect();
            let withdrawn: Vec<_> = driver
                .policy
                .posted
                .iter()
                .filter_map(|opens| match opens {
                    Opens::ComputerAdded(request) if !current.contains(request) => {
                        Some(opens.clone())
                    }
                    _ => None,
                })
                .collect();
            for opens in withdrawn {
                driver.policy.remove(&opens, &mut driver.platform);
            }
            let pending: Vec<_> = news
                .announcements()
                .filter(|row| !news.announced(&row.request))
                .map(|row| row.request.clone())
                .collect();
            let mut announced = Vec::new();
            for request in pending {
                let opens = Opens::ComputerAdded(request.clone());
                if !driver.policy.off && !driver.policy.posted.contains(&opens) {
                    // This news comes from Connected Devices, not from an Alfonso.
                    let Some(row) = news.announcements().find(|row| row.request == request) else {
                        continue;
                    };
                    let (title, body, _) =
                        crate::source::computer_add::news::words_of(row, self.model.now, &zone);
                    if driver.platform.post(Post {
                        key: opens.key(),
                        run: driver.policy.run.clone(),
                        title,
                        body,
                        picture: None,
                    }) {
                        driver.policy.posted.insert(opens);
                        announced.push(request);
                    }
                }
            }
            let news = crate::shown::Shown::quiet(&mut self.data.computer_add_news);
            for request in announced {
                news.announce(&request);
            }
        }
        permission_changed || left
    }
}
