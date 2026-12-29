//! What the Usage place shows from the daemon's provider quota readings.

use crate::clock::Zone;
use crate::phrases::capitalized;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use cortexkit_provider_usage::{Amount, PoolFunding, RateWindow};

use crate::gate::{EXPIRY, Gate, Press};
use crate::model::percent;
use crate::wire::quota::{Charge, Entry, QuotaState, Quotas, UnmeteredPool};
use crate::wire::saved_reset::{self, Attempt, CLAUDE, Target, Tone as ResetTone};

/// How much room a limit or a provider has left, least pressing first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tone {
    Plenty,
    /// 80% or more used.
    Tight,
    /// All of it used.
    UsedUp,
}

fn tone(used_percent: f64) -> Tone {
    if used_percent >= 100. {
        Tone::UsedUp
    } else if used_percent >= 80. {
        Tone::Tight
    } else {
        Tone::Plenty
    }
}

/// One limit of one account.
#[derive(Clone, Debug, PartialEq)]
struct Window {
    /// `primary`, `secondary`, `tertiary`, or `extra:<id>` for a named window.
    id: String,
    /// The provider's own name for a named window.
    title: Option<String>,
    used_percent: f64,
    resets_at: Option<i64>,
    minutes: Option<i64>,
    kind: Option<String>,
}

/// What the provider reported, as `ck quota` shows it. When an account has
/// a saved reset it could spend, insula lowers `usedPercent` and keeps the
/// provider's figure in `rawUsedPercent`; the person is shown the provider's.
fn used(window: &RateWindow) -> f64 {
    window.raw_used_percent.unwrap_or(window.used_percent)
}

fn millis(time: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(time)
        .ok()
        .map(|t| t.timestamp_millis())
}

/// An account's limits: its slots in order, then its named windows. A named
/// window insula could not give a figure for has nothing to draw.
fn windows(entry: &Entry) -> Vec<Window> {
    let Some(usage) = &entry.usage else {
        return Vec::new();
    };
    let of = |id: String, title: Option<String>, window: &RateWindow| Window {
        id,
        title,
        used_percent: used(window),
        resets_at: window.resets_at.as_deref().and_then(millis),
        minutes: window.window_minutes,
        kind: window.window_kind.clone(),
    };
    let mut list: Vec<Window> = [
        ("primary", &usage.primary),
        ("secondary", &usage.secondary),
        ("tertiary", &usage.tertiary),
    ]
    .into_iter()
    .filter_map(|(slot, window)| window.as_ref().map(|w| of(slot.to_string(), None, w)))
    .collect();
    for extra in usage.extra_rate_windows.iter().flatten() {
        if let Some(window) = &extra.window {
            let id = extra.id.clone().unwrap_or_default();
            list.push(of(
                format!("extra:{id}"),
                extra.title.clone().or(Some(id)),
                window,
            ));
        }
    }
    list
}

/// A limit's name: the provider's own for a named window, else its length.
fn window_name(window: &Window) -> String {
    if let Some(title) = window
        .title
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
    {
        return title.to_string();
    }
    match window.kind.as_deref() {
        Some("five_hour") => return "5 hours".into(),
        Some("daily") => return "Day".into(),
        Some("weekly") => return "Week".into(),
        Some("monthly") => return "Month".into(),
        _ => {}
    }
    match window.minutes {
        Some(1) => "1 minute".into(),
        Some(60) => "1 hour".into(),
        Some(1_440) => "Day".into(),
        Some(10_080) => "Week".into(),
        Some(m) if m > 0 && m % 1_440 == 0 => format!("{} days", m / 1_440),
        Some(m) if m > 0 && m % 60 == 0 => format!("{} hours", m / 60),
        Some(m) if m > 0 => format!("{m} minutes"),
        _ => "Limit".into(),
    }
}

/// The name `ck quota` groups a limit under when it sums accounts: its
/// length, else its slot, and a named window's own title.
fn capacity_key(window: &Window) -> String {
    if window.id.starts_with("extra:") {
        return window.title.clone().unwrap_or_else(|| window.id.clone());
    }
    match window.minutes {
        Some(10_080) => "week".into(),
        Some(1_440) => "day".into(),
        Some(m) if m > 0 && m % 1_440 == 0 => format!("{}d", m / 1_440),
        Some(m) if m > 0 && m % 60 == 0 => format!("{}h", m / 60),
        Some(m) if m > 0 => format!("{m}m"),
        _ => window.id.clone(),
    }
}

/// The same limit summed across a provider's accounts, as `ck quota`'s
/// capacity line does, told by what is used, as every figure and bar of the
/// page is: "Week · 2.8 of 5 used".
#[derive(Clone, Debug, PartialEq)]
struct Pooled {
    name: String,
    /// How many accounts carry this limit.
    accounts: usize,
    /// The accounts' used fractions added up, each capped at one.
    used: f64,
    /// Each account's used fraction, most used first, for a segmented bar.
    segments: Vec<f64>,
    /// When each account's limit starts over, for those that say.
    resets: Vec<i64>,
}

impl Pooled {
    fn left(&self) -> f64 {
        (self.accounts as f64 - self.used).max(0.)
    }

    fn left_fraction(&self) -> f64 {
        if self.accounts == 0 {
            0.
        } else {
            self.left() / self.accounts as f64
        }
    }

    fn tone(&self) -> Tone {
        if self.left() <= 0. {
            Tone::UsedUp
        } else if self.left_fraction() <= 0.25 {
            Tone::Tight
        } else {
            Tone::Plenty
        }
    }

    fn used_fraction(&self) -> f64 {
        if self.accounts == 0 {
            1.
        } else {
            (self.used / self.accounts as f64).clamp(0., 1.)
        }
    }

    /// "Week · 2.8 of 5 used", or for one account "Week · 62% used". Like
    /// [`percent`], a figure short of either end never reads as that end:
    /// "<0.1 of 3 used", ">2.9 of 3 used".
    fn line(&self) -> String {
        if self.accounts == 1 {
            return format!("{} \u{b7} {}", self.name, self.figure());
        }
        let (used, all) = (self.used, self.accounts as f64);
        let used = if used > 0. && used < 0.05 {
            "<0.1".to_string()
        } else if used < all && used >= all - 0.05 {
            format!(">{:.1}", all - 0.1)
        } else {
            format!("{used:.1}")
        };
        format!("{} \u{b7} {used} of {} used", self.name, self.accounts)
    }

    /// "62% used".
    fn figure(&self) -> String {
        format!("{} used", percent(self.used_fraction()))
    }

    /// The line under the figure on a tile: "Week · resets in 3d 4h". Where
    /// the accounts start over at different times, the first of those is the
    /// next reset. While no account says when, what is used of all of them.
    fn tile_line(&self, now: i64) -> String {
        let mut ahead: Vec<String> = Vec::new();
        let mut resets = self.resets.clone();
        resets.sort_unstable();
        for when in resets.into_iter().filter_map(|at| countdown(at, now)) {
            if !ahead.contains(&when) {
                ahead.push(when);
            }
        }
        match ahead.as_slice() {
            [when] => format!("{} \u{b7} resets {when}", self.name),
            [first, ..] => format!("{} \u{b7} next reset {first}", self.name),
            [] if self.accounts == 1 => self.name.clone(),
            [] => self.line(),
        }
    }
}

/// The providers to show, in the order insula served them, each with its
/// accounts in [`order_accounts`]'s order. A provider with no visible
/// accounts has no tile of its own.
fn groups(entries: &[Entry]) -> Vec<(String, Vec<&Entry>)> {
    let mut groups: Vec<(String, Vec<&Entry>)> = Vec::new();
    for entry in entries.iter().filter(|entry| shows_account(entry)) {
        match groups
            .iter_mut()
            .find(|(provider, _)| *provider == entry.provider)
        {
            Some((_, list)) => list.push(entry),
            None => groups.push((entry.provider.clone(), vec![entry])),
        }
    }
    for (_, accounts) in &mut groups {
        order_accounts(accounts);
    }
    groups
}

fn shows_account(entry: &Entry) -> bool {
    // A working login without a quota plan needs no attention. A rejected
    // sign-in or a failed reading still does, even with no usage figures.
    !matches!(
        entry.error_class.as_deref(),
        Some("credential_absent" | "no_quota_reported")
    )
}

/// Puts a provider's accounts in the order of the segments of its first
/// shared limit's bar: most used first, then by name, then by vault id, so
/// a fresh reading that changes nothing keeps the order insula's own may
/// shuffle. An account that doesn't report that limit comes after those that
/// do.
fn order_accounts(accounts: &mut [&Entry]) {
    let first = pooled_keys(accounts).into_iter().next();
    let used = |entry: &Entry| first.as_ref().and_then(|key| used_in(entry, key));
    let name = |entry: &Entry| account_name(entry).map(|n| n.to_lowercase());
    accounts.sort_by(|a, b| {
        let (used_a, used_b) = (used(a), used(b));
        // Reporting the limit first, then the larger fraction used first.
        used_b
            .is_some()
            .cmp(&used_a.is_some())
            .then_with(|| used_b.unwrap_or(0.).total_cmp(&used_a.unwrap_or(0.)))
            .then_with(|| name(a).cmp(&name(b)))
            .then_with(|| a.account.cmp(&b.account))
            .then_with(|| a.person_id.cmp(&b.person_id))
            .then_with(|| a.key_label.cmp(&b.key_label))
            .then_with(|| a.credential_ref.cmp(&b.credential_ref))
    });
}

/// The keys of the limits two or more of `accounts` report, in the order
/// [`pooled`] shows them.
fn pooled_keys(accounts: &[&Entry]) -> Vec<String> {
    let mut keys: Vec<(String, usize)> = Vec::new();
    for entry in accounts.iter().filter(|e| e.account.is_some()) {
        let mut mine: Vec<String> = Vec::new();
        for key in windows(entry).iter().map(capacity_key) {
            if !mine.contains(&key) {
                mine.push(key);
            }
        }
        for key in &mine {
            match keys.iter_mut().find(|(k, _)| k == key) {
                Some((_, count)) => *count += 1,
                None => keys.push((key.clone(), 1)),
            }
        }
    }
    keys.into_iter()
        .filter(|(_, count)| *count >= 2)
        .map(|(key, _)| key)
        .collect()
}

/// The fraction of the limit `key` names that `entry` has used, capped at
/// one, the larger when it has two limits under that key, as [`pooled`]
/// counts it. None when it doesn't report that limit.
fn used_in(entry: &Entry, key: &str) -> Option<f64> {
    windows(entry)
        .iter()
        .filter(|window| capacity_key(window) == key)
        .map(|window| (window.used_percent / 100.).clamp(0., 1.))
        .reduce(f64::max)
}

/// Each limit two or more of a provider's accounts report, in the order it
/// first appears, by `ck quota`'s rule: grouped by [`capacity_key`], each
/// account counting its fraction used capped at one (the larger, when it has
/// two limits in one group), and only the accounts that report the limit.
fn pooled(accounts: &[&Entry]) -> Vec<Pooled> {
    let mut order: Vec<(String, String)> = Vec::new();
    let mut fractions: Vec<Vec<f64>> = Vec::new();
    let mut resets: Vec<Vec<i64>> = Vec::new();
    // Two keys can read one account. Without an account identity, even
    // identical windows are no evidence of two separate allowances.
    for entry in accounts.iter().filter(|e| e.account.is_some()) {
        let mut mine: Vec<(String, f64)> = Vec::new();
        for window in windows(entry) {
            let key = capacity_key(&window);
            let fraction = (window.used_percent / 100.).clamp(0., 1.);
            match mine.iter_mut().find(|(k, _)| *k == key) {
                Some((_, held)) => *held = held.max(fraction),
                None => mine.push((key.clone(), fraction)),
            }
            let at = order.iter().position(|(k, _)| *k == key);
            let at = at.unwrap_or_else(|| {
                order.push((key, window_name(&window)));
                fractions.push(Vec::new());
                resets.push(Vec::new());
                order.len() - 1
            });
            resets[at].extend(window.resets_at);
        }
        for (key, fraction) in mine {
            if let Some(at) = order.iter().position(|(k, _)| *k == key) {
                fractions[at].push(fraction);
            }
        }
    }
    order
        .into_iter()
        .zip(fractions)
        .zip(resets)
        .filter(|((_, values), _)| values.len() >= 2)
        .map(|(((_, name), mut values), resets)| {
            values.sort_by(|a, b| b.total_cmp(a));
            Pooled {
                name,
                accounts: values.len(),
                used: values.iter().sum(),
                segments: values,
                resets,
            }
        })
        .collect()
}

/// A provider's tightest shared limit, for its tile; when no limit is shared,
/// its most used limit. None for a provider with credit only.
fn headline(accounts: &[&Entry]) -> Option<Pooled> {
    let shared = pooled(accounts);
    if let Some(tightest) = shared
        .into_iter()
        .min_by(|a, b| a.left_fraction().total_cmp(&b.left_fraction()))
    {
        return Some(tightest);
    }
    let windows: Vec<Window> = accounts.iter().flat_map(|e| windows(e)).collect();
    windows
        .iter()
        .max_by(|a, b| a.used_percent.total_cmp(&b.used_percent))
        .map(|w| {
            let used = (w.used_percent / 100.).clamp(0., 1.);
            Pooled {
                name: window_name(w),
                accounts: 1,
                used,
                segments: vec![used],
                resets: w.resets_at.into_iter().collect(),
            }
        })
}

/// The person's name for each account, by provider and account id, so other
/// places name an account as Usage does. A workspace whose seats have
/// different names has none here: those places read the workspace as one
/// account, and one seat's name would misname the others.
pub fn account_names(quotas: &Quotas) -> HashMap<(String, String), String> {
    let mut names: HashMap<(String, String), Option<String>> = HashMap::new();
    for entry in &quotas.entries {
        let (Some(account), Some(name)) = (entry.account.clone(), account_name(entry)) else {
            continue;
        };
        names
            .entry((entry.provider.clone(), account))
            .and_modify(|held| {
                if held.as_ref() != Some(&name) {
                    *held = None;
                }
            })
            .or_insert(Some(name));
    }
    names
        .into_iter()
        .filter_map(|(key, name)| Some((key, name?)))
        .collect()
}

/// The app's one rule for naming a provider.
fn provider_name(provider: &str) -> String {
    crate::analytics::provider_name(provider)
}

/// The account's name: its email, else its organisation, else its vault id,
/// shortened to its first eight characters when it is a UUID. None for an
/// account insula names by none of these, such as one read by an API key.
fn account_name(entry: &Entry) -> Option<String> {
    let info = entry.account_info.as_ref();
    for candidate in [
        info.and_then(|i| i.email.as_deref()),
        info.and_then(|i| i.org_name.as_deref()),
    ] {
        if let Some(name) = candidate.map(str::trim).filter(|n| !n.is_empty()) {
            return Some(name.to_string());
        }
    }
    let account = entry
        .account
        .as_deref()
        .map(str::trim)
        .filter(|a| !a.is_empty())?;
    let uuid = account.len() == 36 && account.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
    Some(if uuid {
        account.chars().take(8).collect()
    } else {
        account.to_string()
    })
}

/// A label belongs to the key even when it is the only one. Older readings
/// without a label use the name from Sign-ins & keys to distinguish siblings.
fn key_name(entry: &Entry, beside: &[&Entry]) -> Option<String> {
    if let Some(label) = &entry.key_label {
        return Some(format!("{} · {label}", provider_name(&entry.provider)));
    }
    let key = entry.credential_ref.as_deref()?;
    is_one_of_several_keys(entry, beside)
        .then(|| crate::sign_ins::names::of_id(key))
        .flatten()
}

fn is_one_of_several_keys(entry: &Entry, beside: &[&Entry]) -> bool {
    entry.account.is_none()
        && entry.credential_ref.is_some()
        && beside.iter().any(|other| {
            other.account.is_none()
                && other.credential_ref.is_some()
                && other.credential_ref != entry.credential_ref
        })
}

fn key_count(entries: &[&Entry]) -> Option<usize> {
    (entries.len() > 1
        && entries
            .iter()
            .all(|e| e.account.is_none() && e.credential_ref.is_some()))
    .then_some(entries.len())
}

/// Said once in a card whose keys may all belong to one account: most providers
/// don't say whose a key is.
const MAY_BE_ONE_ACCOUNT: &str = "This key may belong to the same account as the one above, so their balances aren\u{2019}t added up.";

/// "in 4d 15h", "in 3h 53m", "in 7m", "in under a minute". None once the time
/// has passed: the next reading shows the new window.
fn countdown(to: i64, now: i64) -> Option<String> {
    let seconds = (to - now) / 1000;
    if seconds <= 0 {
        return None;
    }
    let minutes = seconds / 60;
    let hours = minutes / 60;
    Some(match () {
        _ if minutes < 1 => "in under a minute".into(),
        _ if minutes < 60 => format!("in {minutes}m"),
        _ if hours < 24 && minutes % 60 == 0 => format!("in {hours}h"),
        _ if hours < 24 => format!("in {hours}h {}m", minutes % 60),
        _ if hours % 24 == 0 => format!("in {}d", hours / 24),
        _ => format!("in {}d {}h", hours / 24, hours % 24),
    })
}

/// "5 min ago", "2 h ago", for how old a reading is.
fn age(then: i64, now: i64) -> String {
    let minutes = ((now - then) / 60_000).max(0);
    match minutes {
        0 => "just now".into(),
        m if m < 60 => format!("{m} min ago"),
        m if m < 1_440 => format!("{} h ago", m / 60),
        m => format!("{} d ago", m / 1_440),
    }
}

/// "$192.19", "$0.00", "55,598.24 credits", "1,200 tokens": money always
/// with its cents, other units with at most two decimals, grouped.
fn amount(amount: &Amount) -> String {
    let value = amount.minor as f64 / 10f64.powi(i32::from(amount.exponent));
    let rounded = (value.abs() * 100.).round() / 100.;
    let whole = crate::model::number(rounded.trunc());
    let cents = ((rounded.fract() * 100.).round()) as i64;
    let with_cents = format!("{whole}.{cents:02}");
    let sign = if value < 0. && rounded > 0. { "-" } else { "" };
    match amount.unit.to_uppercase().as_str() {
        "USD" => format!("{sign}${with_cents}"),
        "EUR" => format!("{sign}\u{20ac}{with_cents}"),
        "GBP" => format!("{sign}\u{a3}{with_cents}"),
        code if code.len() == 3
            && code.chars().all(|c| c.is_ascii_uppercase())
            && amount.unit == code =>
        {
            format!("{sign}{with_cents} {code}")
        }
        _ => {
            let digits = if cents == 0 { whole } else { with_cents };
            let unit = amount.unit.to_lowercase();
            let unit = if rounded == 1. || unit.ends_with('s') {
                unit
            } else {
                format!("{unit}s")
            };
            format!("{sign}{digits} {unit}")
        }
    }
}

/// What spending a pool costs, in words.
fn funding(funding: PoolFunding) -> Option<&'static str> {
    match funding {
        PoolFunding::Granted => Some("free"),
        PoolFunding::Purchased => Some("bought"),
        PoolFunding::Subscription => Some("in the plan"),
        PoolFunding::Unknown => None,
    }
}

/// Older readings only classify the failure. Their diagnostic text is for
/// logs, and an unusable credential may mean several keys, not a missing one.
fn reason(class: &str) -> String {
    match class {
        "upstream_failed" => "the provider isn\u{2019}t answering".into(),
        "auth_failed" | "credential_rejected" => "the sign-in was refused".into(),
        "credential_unusable" => "the saved sign-in or key can’t be used".into(),
        "network" => "the connection failed".into(),
        "rate_limited" => "the provider is limiting reads".into(),
        _ => "the usage figures aren’t available".into(),
    }
}

/// "1 Feb", with the year when it is not this year.
fn date(then: i64, now: i64, zone: Zone) -> String {
    use chrono::Datelike as _;
    match (zone.at(then), zone.at(now)) {
        (Some(then), Some(now)) if then.year() == now.year() => then.format("%-d %b").to_string(),
        (Some(then), _) => then.format("%-d %b %Y").to_string(),
        _ => String::new(),
    }
}

/// Gap between the provider tiles, also used to work out how many fit.
pub const TILE_GAP: f32 = 8.;
/// Gap between provider cards, also used to work out how many fit.
pub const CARD_GAP: f32 = 12.;
const TILE_MIN: f32 = 160.;
const COLUMN: f32 = 780.;
const CARD_MIN: f32 = 460.;
const MAX_CARD_COLUMNS: usize = 4;

/// How many tiles a row holds for `count` providers across `width`: as many
/// as fit, then spread evenly over the rows that takes, so the last row isn't
/// left with one tile under full ones.
fn tiles_per_row(count: usize, width: f32) -> u16 {
    let fit = (((width + TILE_GAP) / (TILE_MIN + TILE_GAP)).floor() as usize).max(1);
    let rows = count.max(1).div_ceil(fit);
    count.max(1).div_ceil(rows) as u16
}

/// How many columns of provider cards fit `width`.
fn card_columns(width: f32) -> usize {
    (((width + CARD_GAP) / (CARD_MIN + CARD_GAP)).floor() as usize).clamp(1, MAX_CARD_COLUMNS)
}

/// The least width of the column the limits' names stand in, beside their
/// bars.
const LIMIT_NAME: f32 = 96.;
/// The least width a limit's bar keeps beside its name and words. A shorter
/// one can't be read as a share.
const LIMIT_BAR_MIN: f32 = 48.;
/// The width of a limit's words beside its bar: "38% used · resets in 3h 25m".
pub const LIMIT_WORDS: f32 = 190.;
/// The gap between a limit's name, bar and words on one line.
pub const LIMIT_GAP: f32 = 10.;

/// How a pane lays out its limits, all of them alike.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LimitForm {
    /// A limit's name, bar and words side by side, with the names in a
    /// column `name` points wide so that the bars line up.
    Line { name: f32 },
    /// A limit's name and used share over its bar, and its reset under it.
    Stacked,
}

/// The form of the limits in a pane whose rows are `row` points wide and
/// whose longest limit's name takes `longest` points: side by side while
/// every name is whole and the bars keep [`LIMIT_BAR_MIN`]. A name longer
/// than [`LIMIT_NAME`] widens the column of names, up to a third of the row,
/// so one long name can't take the room of every bar.
pub fn limit_form(row: f32, longest: f32) -> LimitForm {
    let name = longest.ceil().max(LIMIT_NAME);
    let names_fit = name <= LIMIT_NAME.max(row / 3.);
    let bars_fit = row >= name + LIMIT_GAP + LIMIT_BAR_MIN + LIMIT_GAP + LIMIT_WORDS;
    if names_fit && bars_fit {
        LimitForm::Line { name }
    } else {
        LimitForm::Stacked
    }
}

/// About how many lines a provider's card takes, to set cards in the column
/// that is shortest so far: its name, two per shared limit, and per account
/// its name, notes and a line per limit and credit pool.
fn card_lines(accounts: &[&Entry]) -> usize {
    1 + 2 * pooled(accounts).len()
        + accounts
            .iter()
            .map(|entry| {
                1 + usize::from(entry.stale.is_some() || entry.earlier_key)
                    + usize::from(entry.usage.is_none() && entry.error_class.is_some())
                    + windows(entry).len()
                    + entry.unmetered.len()
                    + entry.spend.as_ref().map_or(0, Vec::len)
            })
            .sum::<usize>()
}

/// What a provider's tile says when it has no limit, and no one pool with an
/// amount, to show: how many accounts or pools hold credit, which the card
/// below spells out; that a pool's amount isn't reported; why a reading
/// failed; or that nothing was reported.
fn quiet_line(accounts: &[&Entry], pools: usize, now: i64, zone: Zone) -> String {
    let with_credit = accounts
        .iter()
        .filter(|e| e.spend.as_ref().is_some_and(|p| !p.is_empty()))
        .count();
    if with_credit > 1 {
        // Keys without an account may all belong to one.
        let keys = accounts
            .iter()
            .any(|entry| is_one_of_several_keys(entry, accounts));
        let what = if keys { "keys" } else { "accounts" };
        return format!("Credit on {with_credit} {what}");
    }
    if pools > 1 {
        return format!("{pools} credit pools");
    }
    if pools == 1 {
        return "Credit, amount not reported".into();
    }
    match accounts
        .iter()
        .find_map(|e| Some((e, e.error_class.as_deref()?)))
    {
        Some((entry, class)) => entry
            .explanation(now, zone, false)
            .unwrap_or_else(|| format!("No reading: {}", reason(class))),
        None => "Nothing reported".into(),
    }
}

/// What a pool the provider doesn't measure says, where a limit says how much
/// is used: the plan has an allowance whose use isn't reported.
pub const QUOTA_UNKNOWN: &str = "Quota unknown";
/// What such a pool says when each use is billed, or its charge is one this
/// app doesn't know.
pub const PAY_AS_YOU_GO: &str = "Pay as you go";

fn charge_words(charge: &Charge) -> &'static str {
    if charge.billed() {
        PAY_AS_YOU_GO
    } else {
        QUOTA_UNKNOWN
    }
}

fn unmetered(pool: &UnmeteredPool) -> Unmetered {
    Unmetered {
        name: pool.title.clone().unwrap_or_else(|| pool.id.clone()),
        line: charge_words(&pool.charge),
    }
}

/// What a provider's tile and strip say when its accounts have no limit and
/// no credit, only pools the provider doesn't measure: [`QUOTA_UNKNOWN`]
/// while any of them comes with the plan, else [`PAY_AS_YOU_GO`]. None when
/// no account has such a pool.
fn unmetered_line(accounts: &[&Entry]) -> Option<&'static str> {
    let mut pools = accounts
        .iter()
        .flat_map(|entry| &entry.unmetered)
        .peekable();
    pools.peek()?;
    Some(if pools.any(|pool| !pool.charge.billed()) {
        QUOTA_UNKNOWN
    } else {
        PAY_AS_YOU_GO
    })
}

/// The saved resets an account offers to use, one per Claude kind it holds
/// or one for a Codex account, as [`saved_reset::targets`] reads them.
fn account_targets(provider: &str, entry: &Entry) -> Vec<Target> {
    match (entry.account.as_deref(), entry.saved_resets.as_ref()) {
        (Some(account), Some(saved)) => {
            saved_reset::targets(provider, account, entry.person_id.as_deref(), saved)
        }
        _ => Vec::new(),
    }
}

/// The title of the Usage place's pane, including in its short strip: the
/// place's own name.
pub const CAPTION: &str = "Usage";

/// What the window says if the open account is no longer in the readings.
pub const ACCOUNT_GONE: &str = "This account is no longer available.";

/// The row's identity, including provider rows without a named account.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct AccountId {
    pub provider: String,
    pub account: Option<String>,
    /// The person of one seat of a workspace insula serves one row per
    /// person (the row's `personId`). Absent says the person isn't known,
    /// never that two rows are the same person.
    pub person: Option<String>,
    // Two API keys without account identities can each have a reading.
    credential: Option<String>,
}

impl From<&Entry> for AccountId {
    fn from(entry: &Entry) -> Self {
        Self {
            provider: entry.provider.clone(),
            account: entry.account.clone(),
            person: entry.person_id.clone(),
            credential: if entry.account.is_none() {
                entry.credential_ref.clone()
            } else {
                None
            },
        }
    }
}

impl AccountId {
    pub fn named(provider: &str, account: &str) -> Self {
        Self {
            provider: provider.into(),
            account: Some(account.into()),
            person: None,
            credential: None,
        }
    }

    /// An internal row key, not an account's displayed name.
    pub fn key(&self) -> String {
        format!(
            "{:?}/{:?}/{:?}/{:?}",
            self.provider, self.account, self.person, self.credential
        )
    }

    fn entry<'a>(&self, quotas: &'a Quotas) -> Option<&'a Entry> {
        quotas.entries.iter().find(|entry| {
            shows_account(entry)
                && entry.provider == self.provider
                && entry.account == self.account
                && entry.person_id == self.person
                && (self.account.is_some() || entry.credential_ref == self.credential)
        })
    }

    pub fn exists(&self, quotas: &Quotas) -> bool {
        self.entry(quotas).is_some()
    }

    pub fn offers(&self, quotas: &Quotas, target: &Target) -> bool {
        self.entry(quotas).is_some_and(|entry| {
            !missing_reading(entry) && account_targets(&self.provider, entry).contains(target)
        })
    }
}

/// How much of a quota bar to fill and how pressing to make it look.
#[derive(Debug, PartialEq)]
pub struct Bar {
    pub fraction: f64,
    pub tone: Tone,
}

/// What the pane says in place of provider readings.
#[derive(Debug, PartialEq, Eq)]
pub enum Notice {
    /// The daemon has not answered yet.
    Reading,
    /// The daemon could not be read and no earlier reply is held.
    Unavailable(String),
    /// The daemon answered but has no readings to show.
    Empty,
}

impl Notice {
    /// The notice's complete sentence as shown in the pane.
    pub fn text(&self) -> &str {
        match self {
            Self::Reading => "Reading…",
            Self::Unavailable(line) => line,
            Self::Empty => concat!(crate::module_name!(INSULA), " has no quota readings yet."),
        }
    }
}

/// One provider's text in the short form, without its tile or card.
#[derive(Debug, PartialEq)]
pub struct StripItem {
    pub text: String,
    /// None for providers shown as having credit rather than a limit.
    pub tone: Option<Tone>,
}

/// A provider's summary above the detailed cards.
#[derive(Debug, PartialEq)]
pub struct Tile {
    pub name: String,
    /// A headline figure, omitted when there is no single figure to show.
    pub figure: Option<String>,
    pub line: String,
    /// Fills with what is used, as the bars in the detail cards do.
    pub bar: Option<Bar>,
}

/// A limit that two or more of a provider's accounts share.
#[derive(Debug, PartialEq)]
pub struct SharedLimit {
    pub line: String,
    /// The tone of the limit overall, independent of its segments.
    pub tone: Tone,
    /// One bar per account reporting this limit, most used first.
    pub segments: Vec<Bar>,
}

/// A provider card below the summary tiles.
#[derive(Debug, PartialEq)]
pub struct Card {
    /// The daemon's provider identifier, stable across readings.
    pub provider: String,
    pub name: String,
    /// Text beside the provider name for multiple accounts or stored keys.
    pub count: String,
    pub shared: Vec<SharedLimit>,
    pub accounts: Vec<Account>,
}

/// An account's section of a provider card, in the order it is read.
#[derive(Debug, PartialEq)]
pub struct Account {
    pub id: AccountId,
    pub name: String,
    pub plan: Option<String>,
    /// Reasons the reading is stale or missing.
    pub notes: Vec<String>,
    pub limits: Vec<Limit>,
    /// The pools the provider doesn't measure, after the limits and in
    /// their place: no bar and no figure.
    pub unmetered: Vec<Unmetered>,
    pub credit: Vec<Credit>,
    pub reset_mark: Option<String>,
}

/// A pool the provider doesn't measure: its name and [`QUOTA_UNKNOWN`] or
/// [`PAY_AS_YOU_GO`]. Never a percentage, since nothing says how much of it
/// is used.
#[derive(Debug, PartialEq)]
pub struct Unmetered {
    pub name: String,
    pub line: &'static str,
}

/// A single account's limit, percentage used and reset countdown.
#[derive(Debug, PartialEq)]
pub struct Limit {
    pub name: String,
    /// The share used and the countdown in one line, which is also what a
    /// screen reader hears where the two are drawn apart:
    /// "38% used · resets in 3h 25m".
    pub line: String,
    /// The share used alone: "38% used".
    pub share: String,
    /// The countdown alone: "Resets in 3h 25m". None where the reading has
    /// no reset still to come.
    pub resets: Option<String>,
    pub bar: Bar,
}

/// The current account reading in the dialog, in the order it is shown.
#[derive(Debug, PartialEq)]
pub struct AccountDialog {
    pub name: String,
    pub provider: Option<String>,
    pub note: Option<String>,
    /// How the last saved reset on a row that is gone ended, shown alone
    /// (see [`split_into_seats`]).
    pub result: Option<ResetResult>,
    pub limits: Vec<DialogLimit>,
    /// Shown under the limits' caption, after them.
    pub unmetered: Vec<Unmetered>,
    pub saved: Vec<SavedBlock>,
    pub reading: Vec<(&'static str, String)>,
}

impl AccountDialog {
    pub fn first_control(&self) -> Option<&ResetControl> {
        self.saved
            .iter()
            .find_map(|block| block.control.as_ref().filter(|control| control.enabled()))
    }
}

pub const LIMITS_CAPTION: &str = "Limits";
pub const SAVED_CAPTION: &str = "Saved resets";
pub const READING_CAPTION: &str = "Reading";

#[derive(Debug, PartialEq)]
pub struct DialogLimit {
    pub limit: Limit,
    pub starts_over: Option<String>,
}

#[derive(Debug, PartialEq)]
pub struct SavedBlock {
    pub count: String,
    pub expires: Option<String>,
    pub control: Option<ResetControl>,
    pub result: Option<ResetResult>,
}

/// One credit pool's label, amount, funding and expiry as shown in a card.
#[derive(Debug, PartialEq)]
pub struct Credit {
    pub name: &'static str,
    pub line: String,
}

/// A saved-reset control, with its warning and the latest result if any.
#[derive(Debug, PartialEq)]
pub struct ResetControl {
    pub target: Target,
    /// The spoken name stays the same while a reset is in progress.
    pub label: String,
    pub shown: String,
    pub warning: String,
    pub resetting: bool,
    /// Another kind of reset on this account is already in progress.
    pub held_back: bool,
    pub result: Option<ResetResult>,
}

impl ResetControl {
    pub fn enabled(&self) -> bool {
        !self.resetting && !self.held_back
    }
}

/// The sentence and tone for an attempt to use a saved reset that has ended.
#[derive(Debug, PartialEq)]
pub struct ResetResult {
    pub text: String,
    pub tone: ResetTone,
}

/// The full form of the pane, with provider summaries above their details.
#[derive(Debug, PartialEq)]
pub struct Cards {
    /// The width the centred tile and card area may grow to, including its gutters.
    pub width: f32,
    pub tiles_per_row: u16,
    pub tiles: Vec<Tile>,
    /// Each column in left-to-right order, and its cards from top to bottom.
    pub columns: Vec<Vec<Card>>,
    /// Explains why the pane is keeping the most recent good reading.
    pub behind: Option<String>,
}

/// What to draw in the Usage pane at its measured size.
#[derive(Debug, PartialEq)]
pub enum View {
    /// No provider rows are available to show.
    Notice(Notice),
    /// The pane is too short for cards and uses a line of provider summaries.
    Strip(Vec<StripItem>),
    /// The pane has room for tiles and scrollable provider cards.
    Cards(Cards),
}

/// Accounts in card order, crossing columns before going further down.
pub fn account_rows(quotas: &Quotas) -> Vec<AccountId> {
    groups(&quotas.entries)
        .into_iter()
        .flat_map(|(_, accounts)| accounts.into_iter().map(AccountId::from))
        .collect()
}

/// Keeps the same account picked when a reading changes the order.
pub fn picked<'a>(rows: &'a [AccountId], selected: Option<&AccountId>) -> Option<&'a AccountId> {
    selected
        .and_then(|selected| rows.iter().find(|id| *id == selected))
        .or_else(|| rows.first())
}

/// Moves up or down through the accounts, stopping at either end.
pub fn step<'a>(
    rows: &'a [AccountId],
    selected: Option<&AccountId>,
    by: isize,
) -> Option<&'a AccountId> {
    let at = selected
        .and_then(|id| rows.iter().position(|row| row == id))
        .unwrap_or_default();
    rows.get(
        at.saturating_add_signed(by)
            .min(rows.len().saturating_sub(1)),
    )
}

/// How long a saved-reset control stays ready after a screen reader's first
/// activation. A screen reader has to speak the new label before the person
/// can act on it, and five seconds can end while it is still speaking, so
/// this is as long as the input gate keeps an authorization.
pub const RESET_READY_FOR: Duration = EXPIRY;
/// What a ready control is called to a screen reader, in place of its usual
/// label, so the person hears that a second activation spends the reset.
pub const RESET_READY_LABEL: &str = "Activate again to use this saved reset";

/// The saved-reset control waiting for a second assistive activation.
#[derive(Default)]
pub struct ResetConfirmation(Option<(Target, Instant)>);

/// What a screen reader's activation of a saved-reset control does.
#[derive(Debug, PartialEq, Eq)]
pub enum ResetActivation {
    /// Nothing happens: a reset for this account is already on its way, or
    /// the input gate does not count this activation.
    Ignored,
    /// The control is now ready and says so; nothing is asked of the module.
    Ready,
    /// The second activation: the gate has taken the reset's operation, and
    /// the caller sends it.
    Submit,
}

impl ResetConfirmation {
    /// Whether `target`'s control is the one waiting for its second
    /// activation at `now`.
    pub fn ready(&self, target: &Target, now: Instant) -> bool {
        self.0
            .as_ref()
            .is_some_and(|(ready, until)| ready == target && now < *until)
    }

    /// Forgets the waiting control once its time has run out.
    pub fn expire(&mut self, now: Instant) {
        if self.0.as_ref().is_some_and(|(_, until)| now >= *until) {
            self.clear();
        }
    }

    /// No control waits for a second activation any more.
    pub fn clear(&mut self) {
        self.0 = None;
    }

    /// A screen reader activated `target`'s control. Such an activation has
    /// no release, so it cannot be held: the first one only readies the
    /// control, and the second, on the same control and in time, passes the
    /// input gate with the reset's operation. The gate has the computer ask
    /// the person first; the activation after that is the one that sends, and
    /// needs no other before it. `busy` says a reset for this account is
    /// already on its way.
    pub fn activate(
        &mut self,
        target: &Target,
        busy: bool,
        gate: &mut Gate,
        now: Instant,
    ) -> ResetActivation {
        if busy || gate.check_press(Press::Assistive, now).is_err() {
            return ResetActivation::Ignored;
        }
        if !self.ready(target, now) && !gate.confirms(&target.operation(), now) {
            self.0 = Some((target.clone(), now + RESET_READY_FOR));
            return ResetActivation::Ready;
        }
        if gate
            .press(&target.operation(), Press::Assistive, now)
            .is_err()
        {
            return ResetActivation::Ignored;
        }
        self.clear();
        ResetActivation::Submit
    }
}

#[cfg(test)]
#[test]
fn assistive_reset_confirmation_is_for_one_control_and_never_skips_the_gate() {
    use crate::gate::Operation;
    use ResetActivation::*;

    let now = Instant::now();
    let mut gate = Gate::settled(now);
    let mut confirmation = ResetConfirmation::default();
    let target = Target {
        provider: "claude".into(),
        account: "alice".into(),
        person: None,
        kind: Some("weekly".into()),
    };
    let other_kind = Target {
        kind: Some("session".into()),
        ..target.clone()
    };
    let operation = Operation {
        kind: "usage.use_saved_reset",
        target: "claude/alice/weekly".into(),
        choice: String::new(),
    };
    assert_eq!(target.operation(), operation);

    assert_eq!(
        confirmation.activate(&target, true, &mut gate, now),
        Ignored
    );
    assert!(!confirmation.ready(&target, now));
    gate.authorize(operation.clone(), Press::Direct, now)
        .unwrap();
    assert_eq!(confirmation.activate(&target, false, &mut gate, now), Ready);
    assert!(confirmation.ready(&target, now));
    assert!(
        gate.consume(&operation, now).is_ok(),
        "arming consumed the held authorization"
    );
    // The second one is asked about, and the one after the answer sends.
    assert_eq!(
        confirmation.activate(&target, false, &mut gate, now),
        Ignored
    );
    let asked = gate.take_unconfirmed();
    assert_eq!(asked.as_slice(), std::slice::from_ref(&operation));
    confirmation.clear();
    gate.confirm_assistive(asked, now);
    assert_eq!(
        confirmation.activate(&target, false, &mut gate, now),
        Submit
    );
    assert!(
        gate.consume(&operation, now).is_err(),
        "the authorization was not single-use"
    );
    assert!(!confirmation.ready(&target, now));

    assert_eq!(confirmation.activate(&target, false, &mut gate, now), Ready);
    assert_eq!(
        confirmation.activate(&other_kind, false, &mut gate, now),
        Ready
    );
    assert!(!confirmation.ready(&target, now));
    confirmation.clear();
    assert!(!confirmation.ready(&other_kind, now));
    assert_eq!(confirmation.activate(&target, false, &mut gate, now), Ready);
    let later = now + Duration::from_secs(10);
    assert!(!confirmation.ready(&target, later));
    assert_eq!(
        confirmation.activate(&target, false, &mut gate, later),
        Ready
    );
    confirmation.expire(later);
    assert!(
        confirmation.ready(&target, later),
        "an older timer cleared a newer press"
    );
    gate.look_only();
    assert_eq!(
        confirmation.activate(&target, false, &mut gate, later),
        Ignored
    );
}

/// Lays out the quota readings and formats their words for the given clock
/// (Unix milliseconds) and measured pane size, with `gutter` on each side.
pub fn view(quotas: &Quotas, now: i64, [width, height]: [f32; 2], gutter: f32, zone: Zone) -> View {
    match &quotas.state {
        QuotaState::Reading => return View::Notice(Notice::Reading),
        QuotaState::Unavailable(reason) => {
            return View::Notice(Notice::Unavailable(format!(
                "Quotas are unavailable: {reason}"
            )));
        }
        QuotaState::Live | QuotaState::Behind(_) => {}
    }
    let groups = groups(&quotas.entries);
    if groups.is_empty() {
        return View::Notice(Notice::Empty);
    }
    if height < 84. {
        return View::Strip(
            groups
                .into_iter()
                .map(|(provider, accounts)| {
                    let name = provider_name(&provider);
                    if let Some(n) = key_count(&accounts) {
                        return StripItem {
                            text: format!("{name} · {n} keys"),
                            tone: None,
                        };
                    }
                    let credit = accounts
                        .iter()
                        .any(|e| e.spend.as_ref().is_some_and(|p| !p.is_empty()));
                    match headline(&accounts) {
                        Some(top) => StripItem {
                            text: format!("{name} {}", top.figure()),
                            tone: Some(top.tone()),
                        },
                        None => StripItem {
                            text: match unmetered_line(&accounts).filter(|_| !credit) {
                                Some(line) => format!("{name} {}", line.to_lowercase()),
                                None if !credit => {
                                    format!("{name} · {}", quiet_line(&accounts, 0, now, zone))
                                }
                                None => format!("{name} credit"),
                            },
                            tone: None,
                        },
                    }
                })
                .collect(),
        );
    }

    let columns = card_columns(width - 2. * gutter);
    let width = if columns > 1 {
        width
    } else {
        width.min(COLUMN)
    };
    let per_row = tiles_per_row(groups.len(), width - 2. * gutter);
    let mut tiles = Vec::with_capacity(groups.len());
    let mut stacks: Vec<(usize, Vec<Card>)> = (0..columns).map(|_| (0, Vec::new())).collect();
    for (provider, accounts) in groups {
        // Each card goes to the shortest column, keeping the daemon's order
        // across and down without leaving one column much longer than another.
        let (lines, stack) = stacks
            .iter_mut()
            .min_by_key(|(lines, _)| *lines)
            .expect("at least one column");
        *lines += card_lines(&accounts);
        tiles.push(tile(&provider, &accounts, now, zone));
        stack.push(card(provider, &accounts, now, zone));
    }
    View::Cards(Cards {
        width,
        tiles_per_row: per_row,
        tiles,
        columns: stacks.into_iter().map(|(_, stack)| stack).collect(),
        behind: match &quotas.state {
            QuotaState::Behind(reason) => Some(format!(
                "Showing the last reading. The latest refresh failed: {reason}"
            )),
            _ => None,
        },
    })
}

fn tile(provider: &str, accounts: &[&Entry], now: i64, zone: Zone) -> Tile {
    if let Some(n) = key_count(accounts)
        && accounts.iter().any(|entry| entry.usage.is_some())
    {
        return Tile {
            name: provider_name(provider),
            figure: None,
            line: format!("{n} keys"),
            bar: None,
        };
    }
    let pools: Vec<_> = accounts
        .iter()
        .flat_map(|e| e.spend.iter().flatten())
        .collect();
    let (figure, line, bar) = match headline(accounts) {
        Some(top) => (
            Some(top.figure()),
            top.tile_line(now),
            Some(Bar {
                fraction: top.used_fraction(),
                tone: top.tone(),
            }),
        ),
        None => match (pools.as_slice(), unmetered_line(accounts)) {
            ([pool], _) if pool.remaining.is_some() => {
                let mut words = vec!["Credit left"];
                words.extend(funding(pool.funding));
                (pool.remaining.as_ref().map(amount), words.join(" · "), None)
            }
            // No figure and no bar: an unmetered pool is never 0% or 100%.
            ([], Some(line)) => (None, line.into(), None),
            _ => (None, quiet_line(accounts, pools.len(), now, zone), None),
        },
    };
    Tile {
        name: provider_name(provider),
        figure,
        line,
        bar,
    }
}

fn card(provider: String, accounts: &[&Entry], now: i64, zone: Zone) -> Card {
    let count = match accounts.iter().filter(|e| e.account.is_some()).count() {
        0 => key_count(accounts)
            .map(|n| format!("{n} keys"))
            .unwrap_or_default(),
        1 => String::new(),
        n => format!("{n} accounts"),
    };
    let shared = pooled(accounts)
        .into_iter()
        .map(|pool| SharedLimit {
            line: format!("Shared · {}", pool.line()),
            tone: pool.tone(),
            segments: pool
                .segments
                .into_iter()
                .map(|used| Bar {
                    fraction: used,
                    tone: tone(used * 100.),
                })
                .collect(),
        })
        .collect();
    Card {
        name: provider_name(&provider),
        count,
        shared,
        accounts: {
            let has_balance = |entry: &Entry| entry.spend.as_ref().is_some_and(|p| !p.is_empty());
            let mut seen = false;
            let rows = accounts.iter().map(|entry| {
                let mut row = account(&provider, entry, now, zone);
                if let Some(name) = key_name(entry, accounts) {
                    row.name = name;
                }
                if is_one_of_several_keys(entry, accounts)
                    && has_balance(entry)
                    && std::mem::replace(&mut seen, true)
                {
                    row.notes.push(MAY_BE_ONE_ACCOUNT.into());
                }
                row
            });
            rows.collect()
        },
        provider,
    }
}

fn limit(window: &Window, now: i64) -> Limit {
    let fraction = window.used_percent / 100.;
    let share = format!("{} used", percent(fraction));
    let when = window.resets_at.and_then(|at| countdown(at, now));
    Limit {
        name: window_name(window),
        line: match &when {
            Some(when) => format!("{share} · resets {when}"),
            None => share.clone(),
        },
        share,
        resets: when.map(|when| format!("Resets {when}")),
        bar: Bar {
            fraction: fraction.clamp(0., 1.),
            tone: tone(window.used_percent),
        },
    }
}

fn credit(pool: &cortexkit_provider_usage::Pool, now: i64, zone: Zone) -> Credit {
    let mut parts = Vec::new();
    if let Some(remaining) = &pool.remaining {
        parts.push(format!("{} left", amount(remaining)));
    }
    parts.extend(funding(pool.funding).map(str::to_string));
    if let Some(at) = pool.expires_at.as_deref().and_then(millis) {
        parts.push(format!("expires {}", date(at, now, zone)));
    }
    Credit {
        name: "Credit",
        line: format!("{}: {}", pool.label, parts.join(" · ")),
    }
}

fn ended(attempt: &Attempt) -> Option<ResetResult> {
    match attempt {
        Attempt::Ended { text, tone } => Some(ResetResult {
            text: text.clone(),
            tone: *tone,
        }),
        _ => None,
    }
}

fn plan(entry: &Entry) -> Option<String> {
    let plan = entry.account_info.as_ref()?.plan_type.as_deref()?.trim();
    (!plan.is_empty()).then(|| capitalized(plan))
}

fn reset_mark(count: u32) -> Option<String> {
    match count {
        0 => None,
        1 => Some("+1 reset".into()),
        n => Some(format!("+{n} resets")),
    }
}

fn missing_reading(entry: &Entry) -> bool {
    entry.usage.is_none() && entry.error_class.is_some()
}

fn account(provider: &str, entry: &Entry, now: i64, zone: Zone) -> Account {
    let mut notes: Vec<String> = Vec::new();
    if let Some(stale) = &entry.stale {
        let since =
            millis(&entry.fetched_at.clone().unwrap_or_default()).or_else(|| millis(&stale.since));
        let why = entry
            .explanation(now, zone, false)
            .or_else(|| stale.class.as_deref().map(reason));
        notes.push(match (since, why) {
            (Some(at), Some(why)) => format!("Reading from {}: {why}", age(at, now)),
            (Some(at), None) => format!("Reading from {}", age(at, now)),
            (None, Some(why)) => format!("Old reading: {why}"),
            (None, None) => "Old reading".into(),
        });
    } else if entry.earlier_key {
        notes.push("Older reading".into());
    }
    if entry.usage.is_none()
        && let Some(class) = entry.error_class.as_deref()
    {
        notes.push(
            entry
                .explanation(now, zone, false)
                .unwrap_or_else(|| format!("No reading: {}", reason(class))),
        );
    }
    let limits = windows(entry);
    Account {
        id: AccountId::from(entry),
        name: account_name(entry).unwrap_or_else(|| provider_name(provider)),
        plan: plan(entry),
        notes,
        limits: limits.iter().map(|window| limit(window, now)).collect(),
        unmetered: entry.unmetered.iter().map(unmetered).collect(),
        credit: entry
            .spend
            .iter()
            .flatten()
            .map(|pool| credit(pool, now, zone))
            .collect(),
        reset_mark: entry
            .saved_resets
            .as_ref()
            .and_then(|saved| reset_mark(saved.available_count)),
    }
}

/// Follows the current reading rather than keeping a copy taken at open time.
pub fn account_dialog(
    quotas: &Quotas,
    id: &AccountId,
    attempts: &HashMap<String, Attempt>,
    now: i64,
    zone: Zone,
) -> Option<AccountDialog> {
    let Some(entry) = id.entry(quotas) else {
        return split_into_seats(quotas, id, attempts);
    };
    let provider = provider_name(&id.provider);
    let beside = quotas.entries.iter();
    let beside: Vec<&Entry> = beside
        .filter(|other| shows_account(other) && other.provider == id.provider)
        .collect();
    let name = key_name(entry, &beside)
        .or_else(|| account_name(entry))
        .unwrap_or_else(|| provider.clone());
    let note = missing_reading(entry).then(|| {
        if let Some(words) = entry.explanation(now, zone, true) {
            return words;
        }
        let class = entry.error_class.as_deref().unwrap_or_default();
        let why = if class == "credential_unusable" {
            format!("this computer’s {provider} login can’t be used.")
        } else {
            reason(class)
        };
        format!("No reading: {why}")
    });
    let mut dialog = AccountDialog {
        provider: (name != provider).then_some(provider),
        name,
        note,
        result: None,
        limits: Vec::new(),
        unmetered: Vec::new(),
        saved: Vec::new(),
        reading: Vec::new(),
    };
    if dialog.note.is_some() {
        return Some(dialog);
    }
    dialog.limits = windows(entry)
        .iter()
        .map(|window| DialogLimit {
            limit: limit(window, now),
            starts_over: window
                .resets_at
                .and_then(|at| zone.at(at))
                .map(|at| format!("Starts over {}", at.format("%-d %b %Y at %H:%M"))),
        })
        .collect();
    dialog.unmetered = entry.unmetered.iter().map(unmetered).collect();
    dialog.saved = saved_blocks(entry, attempts, zone);
    if let Some(plan) = plan(entry) {
        dialog.reading.push(("Plan", plan));
    }
    if let Some(at) = entry.fetched_at.as_deref().and_then(millis) {
        dialog.reading.push(("Read", age(at, now)));
    }
    if let Some(stale) = &entry.stale {
        let refresh = millis(&stale.since).map_or_else(
            || "failing".into(),
            |since| format!("failing since {}", age(since, now)),
        );
        dialog.reading.push(("Refresh", refresh));
        if let Some(why) = entry
            .explanation(now, zone, true)
            .or_else(|| stale.class.as_deref().map(reason))
        {
            dialog.reading.push(("Why", why));
        }
    } else if entry.earlier_key {
        dialog.reading.push(("Refresh", "Older reading".into()));
    }
    Some(dialog)
}

/// The dialog of a workspace's one-row form once insula serves the same
/// workspace one row per person instead. This happens when a saved reset on
/// the one row was refused for naming no person, and the read that followed
/// brought the seats. The account is still there, so the dialog keeps
/// showing how that reset ended, and offers no reset of its own. None when
/// the row was a seat, no seat of the workspace is left, or no attempt on the
/// one row has ended: then the account is gone as far as the dialog can say.
fn split_into_seats(
    quotas: &Quotas,
    id: &AccountId,
    attempts: &HashMap<String, Attempt>,
) -> Option<AccountDialog> {
    let account = id.account.as_deref().filter(|_| id.person.is_none())?;
    let seats = quotas.entries.iter().any(|entry| {
        shows_account(entry)
            && entry.provider == id.provider
            && entry.account.as_deref() == Some(account)
            && entry.person_id.is_some()
    });
    if !seats {
        return None;
    }
    let one_row = Target {
        provider: id.provider.clone(),
        account: account.to_string(),
        person: None,
        kind: None,
    };
    let result = attempts.get(&one_row.key()).and_then(ended)?;
    Some(AccountDialog {
        name: provider_name(&id.provider),
        provider: None,
        note: None,
        result: Some(result),
        limits: Vec::new(),
        unmetered: Vec::new(),
        saved: Vec::new(),
        reading: Vec::new(),
    })
}

fn saved_blocks(entry: &Entry, attempts: &HashMap<String, Attempt>, zone: Zone) -> Vec<SavedBlock> {
    let targets = account_targets(&entry.provider, entry);
    let block = |kind: Option<&str>, count: u32, expires: Option<&str>| {
        let noun = kind.map_or_else(|| "saved".into(), saved_reset::kind_words);
        let control = targets
            .iter()
            .find(|target| target.kind.as_deref() == kind)
            .map(|target| reset_control(target, entry, attempts));
        let result = if control.is_none() {
            entry
                .account
                .as_ref()
                .and_then(|account| {
                    attempts.get(
                        &Target {
                            provider: entry.provider.clone(),
                            account: account.clone(),
                            person: entry.person_id.clone(),
                            kind: kind.map(str::to_owned),
                        }
                        .key(),
                    )
                })
                .and_then(ended)
        } else {
            None
        };
        SavedBlock {
            count: match count {
                0 => format!("No {noun} reset left"),
                1 => format!("1 {noun} reset"),
                n => format!("{n} {noun} resets"),
            },
            expires: expires
                .and_then(millis)
                .and_then(|at| zone.at(at))
                .map(|at| format!("Expires {}", at.format("%-d %b"))),
            control,
            result,
        }
    };
    let kinds = entry.saved_resets.iter().flat_map(|saved| &saved.kinds);
    let mut blocks = Vec::new();
    // A reply may omit a spent kind completely. Keep its result where the
    // account's available resets can still be read alongside it.
    if let Some(account) = &entry.account {
        let prefix = format!(
            "{}/",
            saved_reset::allowance_key(&entry.provider, account, entry.person_id.as_deref())
        );
        let mut spent: Vec<_> = attempts
            .iter()
            .filter_map(|(key, attempt)| {
                let kind = key.strip_prefix(&prefix)?;
                (matches!(attempt, Attempt::Ended { .. })
                    && !kinds.clone().any(|known| known.kind == kind))
                .then_some(kind)
            })
            .collect();
        spent.sort_unstable();
        blocks.extend(spent.into_iter().map(|kind| block(Some(kind), 0, None)));
    }
    let mut kinds = kinds.peekable();
    if kinds.peek().is_some() {
        blocks.extend(kinds.map(|kind| {
            block(
                Some(&kind.kind),
                kind.available_count,
                kind.soonest_expires_at.as_deref(),
            )
        }));
    } else {
        let saved = entry.saved_resets.as_ref();
        let count = saved.map_or(0, |saved| saved.available_count);
        let untyped = block(
            None,
            count,
            saved.and_then(|saved| saved.soonest_expires_at.as_deref()),
        );
        if count > 0 || untyped.result.is_some() {
            blocks.push(untyped);
        }
    }
    blocks
}

fn reset_control(
    target: &Target,
    entry: &Entry,
    attempts: &HashMap<String, Attempt>,
) -> ResetControl {
    let saved = entry.saved_resets.as_ref();
    let (count, of) = match &target.kind {
        None => (saved.map_or(0, |s| s.available_count), String::new()),
        Some(kind) => (
            saved
                .and_then(|s| s.kinds.iter().find(|k| &k.kind == kind))
                .map_or(0, |k| k.available_count),
            format!("{} ", saved_reset::kind_words(kind)),
        ),
    };
    let attempt = attempts.get(&target.key());
    let resetting = attempt == Some(&Attempt::Resetting);
    // Another reset on this allowance resetting holds this one back, since
    // insula takes one reset per allowance at a time.
    let held_back = !resetting
        && attempts
            .iter()
            .any(|(key, attempt)| attempt == &Attempt::Resetting && target.held_by(key));
    let company = if target.provider == CLAUDE {
        "Claude"
    } else {
        "Codex"
    };
    let (limits, _) = target.restores();
    let warning = if count == 1 {
        format!(
            "Resets this {company} account\u{2019}s {limits} now, using your last {of}saved reset. This can\u{2019}t be undone."
        )
    } else {
        format!(
            "Resets this {company} account\u{2019}s {limits} now, using 1 of your {count} {of}saved resets. This can\u{2019}t be undone."
        )
    };
    let label = match &target.kind {
        None => "Hold to reset now".to_string(),
        Some(_) => format!("Hold to reset the {limits}"),
    };
    let shown = if resetting {
        "Resetting…".into()
    } else {
        label.clone()
    };
    ResetControl {
        target: target.clone(),
        label,
        shown,
        warning,
        resetting,
        held_back,
        result: attempt.and_then(ended),
    }
}

#[cfg(test)]
mod seat_tests;

#[cfg(test)]
mod unmetered_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quota_view_distinguishes_unread_failure_and_empty_and_keeps_the_last_cards() {
        use crate::wire::quota::{Event, reply};

        let mut quotas = Quotas::default();
        let show = |quotas: &Quotas| view(quotas, 0, [1000., 600.], 14., crate::clock::Zone::Local);
        assert_eq!(show(&quotas), View::Notice(Notice::Reading));
        quotas.apply(Event::Failed("Usage Limits isn’t running right now".into()));
        assert_eq!(
            show(&quotas),
            View::Notice(Notice::Unavailable(
                "Quotas are unavailable: Usage Limits isn’t running right now".into()
            ))
        );
        quotas.apply(Event::Read(reply(br#"{"result":[]}"#).unwrap()));
        assert_eq!(show(&quotas), View::Notice(Notice::Empty));
        quotas.apply(Event::Read(
            reply(fixture_bytes!("quota-wire-v1/usage-get.json")).unwrap(),
        ));
        let View::Cards(before) = show(&quotas) else {
            panic!("expected cards")
        };
        assert_eq!(before.columns.len(), 2);
        assert_eq!(before.columns[0][0].name, "Codex");
        assert_eq!(before.columns[1][0].name, "Claude");

        quotas.apply(Event::Failed("Usage Limits didn’t answer in time".into()));
        let View::Cards(after) = show(&quotas) else {
            panic!("expected the last good cards")
        };
        assert_eq!(after.columns, before.columns);
        assert_eq!(after.tiles, before.tiles);
        assert_eq!(
            after.behind.as_deref(),
            Some(
                "Showing the last reading. The latest refresh failed: Usage Limits didn’t answer in time"
            )
        );
    }

    #[test]
    fn limits_stand_on_one_line_only_while_every_name_and_bar_has_its_room() {
        use LimitForm::{Line, Stacked};

        // 96 for the name, 48 for the bar, 190 for the words and two gaps.
        for (row, longest, form) in [
            (166., 40., Stacked),
            (353., 40., Stacked),
            (354., 40., Line { name: 96. }),
            (354., 96., Line { name: 96. }),
            // A longer name widens the column of names, and the bar keeps
            // its room.
            (375., 117.4, Stacked),
            (376., 117.4, Line { name: 118. }),
            // No name takes more than a third of the row.
            (600., 200., Line { name: 200. }),
            (600., 200.1, Stacked),
        ] {
            assert_eq!(
                limit_form(row, longest),
                form,
                "a row of {row} with a name of {longest}"
            );
        }
    }

    #[test]
    fn a_reset_no_longer_offered_has_no_control_but_keeps_its_ended_result() {
        use crate::wire::quota::{Event, reply};

        let mut row: serde_json::Value =
            serde_json::from_slice(fixture_bytes!("quota-wire-v2/usage-get-row-after.json"))
                .unwrap();
        let report = |row| {
            Event::Read(
                reply(
                    serde_json::json!({ "result": [row] })
                        .to_string()
                        .as_bytes(),
                )
                .unwrap(),
            )
        };
        let show_account = |quotas: &Quotas, attempts: &HashMap<String, Attempt>| {
            account_dialog(
                quotas,
                &AccountId::from(&quotas.entries[0]),
                attempts,
                0,
                Zone::Utc,
            )
            .unwrap()
        };

        let mut quotas = Quotas::default();
        quotas.apply(report(row.clone()));
        let key = account_targets("codex", &quotas.entries[0])[0].key();
        let mut attempts = HashMap::from([(key.clone(), Attempt::Resetting)]);
        let shown = show_account(&quotas, &attempts);
        assert_eq!(shown.saved.len(), 1);
        let control = shown.saved[0].control.as_ref().unwrap();
        assert_eq!(control.label, "Hold to reset now");
        assert_eq!(control.shown, "Resetting…");

        // The refreshed quota can lose its last reset before the request's
        // outcome reaches the app. Only an ended attempt has words to show.
        row.as_object_mut().unwrap().remove("savedResets");
        quotas.apply(report(row));
        let shown = show_account(&quotas, &attempts);
        assert!(shown.saved.is_empty());

        let text = "The saved reset was used.".to_string();
        attempts.insert(
            key,
            Attempt::Ended {
                text: text.clone(),
                tone: ResetTone::Done,
            },
        );
        let shown = show_account(&quotas, &attempts);
        assert_eq!(shown.saved.len(), 1);
        assert_eq!(shown.saved[0].count, "No saved reset left");
        assert!(shown.saved[0].control.is_none());
        assert_eq!(
            shown.saved[0].result.as_ref(),
            Some(&ResetResult {
                text,
                tone: ResetTone::Done
            })
        );
    }

    #[test]
    fn account_reset_mark_is_absent_singular_or_plural() {
        assert_eq!(reset_mark(0), None);
        assert_eq!(reset_mark(1).as_deref(), Some("+1 reset"));
        assert_eq!(reset_mark(2).as_deref(), Some("+2 resets"));
    }

    #[test]
    fn account_rows_step_through_every_account_in_card_order() {
        let quotas = Quotas {
            entries: sample(),
            state: QuotaState::Live,
        };
        let rows = account_rows(&quotas);
        let order: Vec<_> = rows.iter().map(|row| row.provider.as_str()).collect();
        assert_eq!(
            order,
            [
                "codex",
                "codex",
                "codex",
                "claude",
                "deepseek",
                "antigravity"
            ]
        );
        assert_eq!(picked(&rows, None), rows.first());
        assert_eq!(step(&rows, None, -1), rows.first());
        assert_eq!(step(&rows, None, 1), rows.get(1));
        assert_eq!(step(&rows, rows.get(2), 1), rows.get(3));
        assert_eq!(step(&rows, rows.get(3), -1), rows.get(2));
        assert_eq!(step(&rows, rows.last(), 1), rows.last());
        assert_eq!(step(&[], None, 1), None);
    }

    #[test]
    fn account_dialog_follows_the_right_credential_before_an_account_is_known() {
        let entries = serde_json::from_value(serde_json::json!([
            {"provider": "grok", "credentialRef": "one", "usage": {"primary": {"usedPercent": 10.0}}},
            {"provider": "grok", "credentialRef": "two", "usage": {"primary": {"usedPercent": 30.0}}}
        ])).unwrap();
        let quotas = Quotas {
            entries,
            state: QuotaState::Live,
        };
        let rows = account_rows(&quotas);
        assert_ne!(rows[0], rows[1]);
        let id = AccountId::from(&quotas.entries[1]);
        assert!(rows.contains(&id));
        let shown = account_dialog(&quotas, &id, &HashMap::new(), 0, Zone::Utc).unwrap();
        assert_eq!(shown.limits[0].limit.line, "30% used");
    }

    fn dialog_for(row: serde_json::Value, attempts: HashMap<String, Attempt>) -> AccountDialog {
        let entry = serde_json::from_value(row).unwrap();
        let id = AccountId::from(&entry);
        let quotas = Quotas {
            entries: vec![entry],
            state: QuotaState::Live,
        };
        let now = millis("2026-12-02T21:52:00Z").unwrap();
        account_dialog(&quotas, &id, &attempts, now, Zone::Utc).unwrap()
    }

    #[test]
    fn codex_account_dialog_has_limit_reset_and_reading_words() {
        let shown = dialog_for(
            serde_json::json!({
                "provider": "codex", "account": "sample",
                "accountInfo": {"email": "lena@example.com", "planType": "pro"},
                "fetchedAt": "2026-12-02T21:51:00Z",
                "usage": {
                    "primary": {"usedPercent": 35.0, "windowMinutes": 10080, "resetsAt": "2026-12-09T05:52:00Z"},
                    "secondary": {"usedPercent": 42.0, "windowMinutes": 300}
                },
                "savedResets": {"availableCount": 1, "soonestExpiresAt": "2026-12-26T19:00:00Z"}
            }),
            HashMap::new(),
        );
        assert_eq!(shown.provider.as_deref(), Some("Codex"));
        assert_eq!(shown.name, "lena@example.com");
        assert_eq!(shown.note, None);
        assert_eq!(shown.limits[0].limit.name, "Week");
        assert_eq!(shown.limits[0].limit.line, "35% used · resets in 6d 8h");
        assert_eq!(
            shown.limits[0].starts_over.as_deref(),
            Some("Starts over 9 Dec 2026 at 05:52")
        );
        assert_eq!(shown.limits[1].limit.line, "42% used");
        assert_eq!(shown.limits[1].starts_over, None);
        assert_eq!(shown.saved[0].count, "1 saved reset");
        assert_eq!(shown.saved[0].expires.as_deref(), Some("Expires 26 Dec"));
        let control = shown.first_control().unwrap();
        assert_eq!(control.label, "Hold to reset now");
        assert_eq!(
            control.warning,
            "Resets this Codex account’s usage limit now, using your last saved reset. This can’t be undone."
        );
        assert_eq!(
            shown.reading,
            [("Plan", "Pro".into()), ("Read", "1 min ago".into())]
        );
    }

    #[test]
    fn claude_account_dialog_keeps_each_kinds_expiry_and_last_result() {
        let mut row = serde_json::json!({
            "provider": "claude", "account": "example", "usage": {},
            "savedResets": {"availableCount": 3, "kinds": [
                {"kind": "weekly", "availableCount": 1, "soonestExpiresAt": "2026-12-10T18:52:00Z"},
                {"kind": "model_weekly", "availableCount": 2, "soonestExpiresAt": "2026-12-14T18:52:00Z"}
            ]}
        });
        let shown = dialog_for(row.clone(), HashMap::new());
        assert_eq!(shown.saved[0].count, "1 weekly reset");
        assert_eq!(shown.saved[0].expires.as_deref(), Some("Expires 10 Dec"));
        assert_eq!(
            shown.first_control().unwrap().label,
            "Hold to reset the weekly limit"
        );
        assert_eq!(shown.saved[1].count, "2 model weekly resets");
        assert_eq!(shown.saved[1].expires.as_deref(), Some("Expires 14 Dec"));
        assert_eq!(
            shown.saved[1].control.as_ref().unwrap().label,
            "Hold to reset the model weekly limit"
        );
        row["savedResets"]["kinds"]
            .as_array_mut()
            .unwrap()
            .remove(0);
        row["savedResets"]["availableCount"] = 2.into();
        let text = "Reset. This account’s weekly limit starts over now.";
        let shown = dialog_for(
            row,
            HashMap::from([(
                "claude/example/weekly".into(),
                Attempt::Ended {
                    text: text.into(),
                    tone: ResetTone::Done,
                },
            )]),
        );
        assert_eq!(shown.saved[0].count, "No weekly reset left");
        assert_eq!(shown.saved[0].expires, None);
        assert!(shown.saved[0].control.is_none());
        assert_eq!(shown.saved[0].result.as_ref().unwrap().text, text);
        assert_eq!(
            shown.first_control().unwrap().target.kind.as_deref(),
            Some("model_weekly")
        );
    }

    #[test]
    fn a_web_sign_in_stored_like_a_key_never_asks_for_a_new_key() {
        for (code, main, help) in [
            ("web_login_ended", "web sign-in", "Sign in on its website"),
            ("key_refused", "doesn’t accept this key", "Save a new key."),
        ] {
            let row = serde_json::json!({
                "provider":"openai-platform", "credentialRef":"apikey:openai-platform:example",
                "errorClass":"credential_rejected", "error":"for the log only",
                "causes":[{"code":code,"group":"sign_in","values":{"provider":{"id":"openai-platform"}}}]
            });
            let note = dialog_for(row.clone(), HashMap::new()).note.unwrap();
            assert!(note.contains(main) && note.contains(help), "{note}");
            assert_eq!(note.contains("Save a new key"), code == "key_refused");
            let entry: Entry = serde_json::from_value(row).unwrap();
            let small = tile("openai-platform", &[&entry], 0, Zone::Utc);
            assert!(
                small.line.contains(main) && !small.line.contains(help),
                "{}",
                small.line
            );
            let details = account("openai-platform", &entry, 0, Zone::Utc);
            assert_eq!(details.notes, [small.line]);
            let held = Quotas {
                entries: vec![entry],
                state: QuotaState::Live,
            };
            let View::Strip(strip) = view(&held, 0, [800., 60.], 0., Zone::Utc) else {
                panic!("expected a usage strip")
            };
            assert!(strip[0].text.contains(main) && !strip[0].text.contains("credit"));
        }
    }

    #[test]
    fn the_latest_refresh_failure_explains_the_old_figures_without_replacing_them() {
        let mut held = Quotas::default();
        let reply =
            crate::wire::quota::reply(fixture_bytes!("quota-wire-v7/usage-get.json")).unwrap();
        held.apply(crate::wire::quota::Event::Read(reply));
        let entry = held.entries.iter().find(|row| row.stale.is_some()).unwrap();
        let shown = account("claude", entry, 0, Zone::Utc);
        assert!(!shown.limits.is_empty());
        assert!(
            shown
                .notes
                .iter()
                .any(|note| note.ends_with("Claude has a problem at the moment.")),
            "{:?}",
            shown.notes
        );
    }

    #[test]
    fn account_dialog_explains_stale_or_missing_readings() {
        let shown = dialog_for(
            serde_json::json!({
                "provider": "claude", "account": "example", "usage": {},
                "accountInfo": {"planType": "max"}, "fetchedAt": "2026-11-30T21:52:00Z",
                "stale": {"class": "upstream_failed", "since": "2026-12-02T19:52:00Z"}
            }),
            HashMap::new(),
        );
        assert_eq!(
            shown.reading,
            [
                ("Plan", "Max".into()),
                ("Read", "2 d ago".into()),
                ("Refresh", "failing since 2 h ago".into()),
                ("Why", "the provider isn’t answering".into())
            ]
        );
        let shown = dialog_for(
            serde_json::json!({"provider": "codex", "usage": {}, "stale": {"since": ""}}),
            HashMap::new(),
        );
        assert_eq!(shown.reading, [("Refresh", "failing".into())]);
        let shown = dialog_for(
            serde_json::json!({"provider": "codex", "errorClass": "credential_unusable"}),
            HashMap::new(),
        );
        assert_eq!(shown.name, "Codex");
        assert_eq!(shown.provider, None);
        assert_eq!(
            shown.note.as_deref(),
            Some("No reading: this computer’s Codex login can’t be used.")
        );
        assert!(shown.limits.is_empty() && shown.saved.is_empty() && shown.reading.is_empty());
    }

    #[test]
    fn an_older_row_with_no_account_does_not_repeat_the_log_or_suggest_adding_a_third_key() {
        let row = serde_json::json!({"provider": "codex", "errorClass": "credential_unusable",
                                     "error": "Two keys are stored for this provider. Keep one."});
        let shown = dialog_for(row.clone(), HashMap::new());
        assert_eq!(
            shown.note.as_deref(),
            Some("No reading: this computer’s Codex login can’t be used.")
        );
        let entry: Entry = serde_json::from_value(row).unwrap();
        let note = "No reading: the saved sign-in or key can’t be used";
        assert_eq!(account("codex", &entry, 0, Zone::Utc).notes, [note]);
        assert_eq!(tile("codex", &[&entry], 0, Zone::Utc).line, note);
        assert_eq!(
            reason("unknown_class"),
            "the usage figures aren’t available"
        );
    }

    fn sample() -> Vec<Entry> {
        let value: serde_json::Value = serde_json::from_slice(include_bytes!(
            "../../../../fixtures/quota-wire-v1/usage-get.json"
        ))
        .unwrap();
        serde_json::from_value(value["result"].clone()).unwrap()
    }

    #[test]
    fn tiles_spread_evenly_over_the_rows_they_take() {
        let wide = 7. * TILE_MIN + 6. * TILE_GAP;
        assert_eq!(
            tiles_per_row(15, wide),
            5,
            "15 in rows of 7 leaves one alone"
        );
        assert_eq!(tiles_per_row(14, wide), 7);
        assert_eq!(tiles_per_row(3, wide), 3);
        assert_eq!(tiles_per_row(15, TILE_MIN), 1);
        assert_eq!(card_columns(2. * CARD_MIN + CARD_GAP), 2);
        assert_eq!(card_columns(2. * CARD_MIN), 1);
        assert_eq!(card_columns(10_000.), MAX_CARD_COLUMNS);
    }

    #[test]
    fn providers_keep_insulas_order_and_share_their_limits() {
        let entries = sample();
        let groups = groups(&entries);
        let names: Vec<&str> = groups.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(names, ["codex", "claude", "deepseek", "antigravity"]);
        // Two of codex's three accounts read their limits; the third has
        // no reading, so it adds to neither shared limit.
        let shared = pooled(&groups[0].1);
        let lines: Vec<String> = shared.iter().map(Pooled::line).collect();
        assert_eq!(
            lines,
            ["5 hours \u{b7} 1.4 of 2 used", "Week \u{b7} 1.2 of 2 used"]
        );
        // The tightest shared limit heads the tile.
        assert_eq!(
            headline(&groups[0].1).map(|p| p.name),
            Some("5 hours".into())
        );
    }

    /// Accounts follow their bar's segments, most used first, and accounts
    /// used alike by name, whatever order insula serves them in.
    #[test]
    fn accounts_keep_one_order_most_used_first_then_by_name() {
        // Vault ids in the opposite order to the names, so only the names
        // can put the two fully used accounts in order.
        let row = |email: &str, used: f64| {
            let id = match email {
                "b@example.com" => "vault-9",
                "z@example.net" => "vault-1",
                _ => "vault-5",
            };
            serde_json::json!({
                "provider": "codex",
                "account": id,
                "accountInfo": {"email": email},
                "usage": {"secondary": {"usedPercent": used, "windowMinutes": 10080}}
            })
        };
        let names = |rows: Vec<serde_json::Value>| -> Vec<String> {
            let entries: Vec<Entry> =
                serde_json::from_value(serde_json::Value::Array(rows)).unwrap();
            groups(&entries)[0]
                .1
                .iter()
                .map(|e| account_name(e).unwrap())
                .collect()
        };
        let expected = ["b@example.com", "z@example.net", "a@example.net"];
        assert_eq!(
            names(vec![
                row("a@example.net", 59.),
                row("z@example.net", 100.),
                row("b@example.com", 100.),
            ]),
            expected
        );
        assert_eq!(
            names(vec![
                row("b@example.com", 100.),
                row("a@example.net", 59.),
                row("z@example.net", 100.),
            ]),
            expected,
            "another order from insula changes nothing"
        );
    }

    #[test]
    fn the_providers_own_figure_shows_and_unset_credentials_do_not() {
        let entries: Vec<Entry> = serde_json::from_value(serde_json::json!([
            // The account has a saved reset, so insula lowered its figure;
            // the provider's own stays in rawUsedPercent.
            {"provider": "codex", "account": "a", "usage": {"primary": {"usedPercent": 0.0, "rawUsedPercent": 80.0}}},
            {"provider": "kimi", "errorClass": "credential_absent"}
        ]))
        .unwrap();
        assert_eq!(windows(&entries[0])[0].used_percent, 80.);
        let names: Vec<String> = groups(&entries).into_iter().map(|(p, _)| p).collect();
        assert_eq!(names, ["codex"]);
    }

    #[test]
    fn no_plan_hides_only_that_account_and_keeps_sign_in_problems() {
        let entries: Vec<Entry> = serde_json::from_value(serde_json::json!([
            {"provider": "jetbrains", "errorClass": "no_quota_reported"},
            {"provider": "mixed", "account": "free", "errorClass": "no_quota_reported"},
            {"provider": "mixed", "account": "expired", "errorClass": "credential_rejected"},
            {"provider": "other", "errorClass": "credential_unusable"},
            {"provider": "offline", "errorClass": "network"}
        ]))
        .unwrap();
        let shown = groups(&entries);
        let providers: Vec<_> = shown.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(providers, ["mixed", "other", "offline"]);
        assert_eq!(shown[0].1.len(), 1);
        assert_eq!(
            shown[0].1[0].error_class.as_deref(),
            Some("credential_rejected")
        );
    }

    #[test]
    fn a_tile_without_a_limit_says_where_its_credit_is_or_why_nothing_was_read() {
        let line = |rows: serde_json::Value| {
            let entries: Vec<Entry> = serde_json::from_value(rows).unwrap();
            let accounts: Vec<&Entry> = entries.iter().collect();
            let pools = accounts
                .iter()
                .flat_map(|e| e.spend.iter().flatten())
                .count();
            quiet_line(&accounts, pools, 0, Zone::Utc)
        };
        let credit = |id: &str| serde_json::json!({"id": id, "label": "Credit", "basis": "reported", "funding": "unknown"});
        assert_eq!(
            line(serde_json::json!([
                {"provider": "claude-console", "account": "a", "spend": [credit("one")]},
                {"provider": "claude-console", "account": "b", "spend": [credit("two")]},
            ])),
            "Credit on 2 accounts"
        );
        assert_eq!(
            line(serde_json::json!([
                {"provider": "deepseek", "spend": [credit("granted"), credit("topped_up")]},
            ])),
            "2 credit pools"
        );
        // A provider insula couldn't read never reads as one that bills by
        // credit.
        assert!(
            line(serde_json::json!([
                {"provider": "jetbrains", "errorClass": "network"},
            ]))
            .starts_with("No reading: ")
        );
        assert_eq!(
            line(serde_json::json!([{"provider": "quiet", "account": "a"}])),
            "Nothing reported"
        );
    }

    #[test]
    fn two_stored_keys_are_never_one_shared_limit() {
        use crate::wire::quota::{Event, reply};
        let mut here = Quotas::default();
        let read = |q: &mut Quotas, current: &str, bytes: &[u8]| {
            assert!(q.apply(Event::Read(reply(bytes).unwrap())));
            let (provider, entries) = groups(&q.entries)
                .into_iter()
                .find(|(p, _)| p == current)
                .unwrap();
            card(provider, &entries, 0, Zone::Utc)
        };
        let both = read(
            &mut here,
            "deepseek",
            fixture_bytes!("quota-wire-v6/usage-get-two-keys.json"),
        );
        assert_eq!(both.accounts.len(), 2);
        assert_eq!(both.count, "2 keys");
        assert!(both.shared.is_empty());
        let [bare, named] = &both.accounts[..] else {
            panic!()
        };
        assert_ne!(bare.id, named.id);
        assert_eq!(bare.name, "DeepSeek");
        assert_eq!(named.name, "DeepSeek · server");
        assert_eq!(bare.limits[0].name, "1 hour");
        assert_eq!(bare.limits[0].share, "10% used");
        assert_eq!(named.limits[0].share, "70% used");
        let entries = groups(&here.entries).pop().unwrap().1;
        assert!(pooled_keys(&entries).is_empty());
        let tile = tile("deepseek", &entries, 0, Zone::Utc);
        assert_eq!(tile.line, "2 keys");
        assert!(tile.bar.is_none() && tile.figure.is_none());
        let View::Strip(items) = view(&here, 0, [900., 60.], 0., Zone::Utc) else {
            panic!()
        };
        assert_eq!(items[0].text, "DeepSeek · 2 keys");
        let failed = read(
            &mut here,
            "deepseek",
            fixture_bytes!("quota-wire-v6/usage-get-one-failing.json"),
        );
        assert_eq!(failed.accounts.len(), 2);
        assert_eq!(failed.accounts[0].id, bare.id);
        assert_eq!(failed.accounts[0].limits, bare.limits);
        assert_eq!(failed.accounts[1].id, named.id);
        assert!(failed.accounts[1].limits.is_empty() && !failed.accounts[1].notes.is_empty());
        let dialog = account_dialog(&here, &named.id, &HashMap::new(), 0, Zone::Utc).unwrap();
        assert_eq!(dialog.name, named.name);
        assert!(dialog.note.is_some());

        // Usage reads one computer. Never carry the first computer's name
        // or reading to a differently named key from another computer.
        let mut there = Quotas::default();
        let remote = read(
            &mut there,
            "deepseek",
            fixture_bytes!("quota-wire-v6/usage-get-other-computer.json"),
        );
        assert_eq!(remote.accounts.len(), 1);
        assert_eq!(remote.accounts[0].name, "DeepSeek · desktop-copy");
        assert!(!bare.id.exists(&there));
        let unresolved = read(
            &mut here,
            "claude",
            fixture_bytes!("quota-wire-v6/usage-get-unnamed-sign-in.json"),
        );
        assert_eq!(unresolved.accounts.len(), 1);
        assert!(unresolved.accounts[0].id.account.is_none());
        assert_eq!(unresolved.provider, "claude");
        // This read says nothing about DeepSeek. Both of its rows stay,
        // marked as older, rather than taking the Claude row's place.
        let (_, prior) = groups(&here.entries)
            .into_iter()
            .find(|(p, _)| p == "deepseek")
            .unwrap();
        let prior = card("deepseek".to_owned(), &prior, 0, Zone::Utc);
        assert_eq!(prior.accounts.len(), 2);
        assert!(
            prior
                .accounts
                .iter()
                .all(|row| row.notes.iter().any(|note| note == "Older reading"))
        );
    }

    #[test]
    fn a_key_label_comes_from_the_reading_not_the_reference() {
        let mut rows: Vec<Entry> = serde_json::from_value(serde_json::json!([
            {"provider":"deepseek", "credentialRef":"opaque", "label":"Office"},
            {"provider":"deepseek", "label":"hidden"},
            {"provider":"deepseek", "account":"a", "credentialRef":"opaque", "label":"unrelated"},
            {"provider":"deepseek", "credentialRef":"opaque", "label":"ä".repeat(257)},
            {"provider":"deepseek", "credentialRef":"opaque", "label":"ä".repeat(256)},
        ]))
        .unwrap();
        assert!(rows[1].key_label.is_none());
        assert!(rows[2].key_label.is_none());
        assert!(rows[3].key_label.is_none());
        assert_eq!(rows[4].key_label.as_ref().unwrap().len(), 512);
        let first = rows.remove(0);
        assert_eq!(
            key_name(&first, &[&first]).as_deref(),
            Some("DeepSeek · Office")
        );
    }

    /// Usage Limits reads each key a person stored. Most providers don't say whose
    /// it is, so two keys can be one account with one balance.
    #[test]
    fn two_keys_of_one_provider_have_names_of_their_own_and_are_never_added_up() {
        let balance = serde_json::json!([{
            "id": "balance", "label": "Balance", "basis": "reported", "funding": "unknown",
        }]);
        let key = |name: &str| {
            serde_json::json!({
                "provider": "deepseek", "credentialRef": name, "source": "vault", "spend": balance,
            })
        };
        let rows = |keys: serde_json::Value| {
            let entries: Vec<Entry> = serde_json::from_value(keys).unwrap();
            let accounts: Vec<&Entry> = entries.iter().collect();
            let shown = card("deepseek".into(), &accounts, 0, Zone::Utc);
            let tile = tile("deepseek", &accounts, 0, Zone::Utc).line;
            let rows = shown.accounts.into_iter().map(|row| (row.name, row.notes));
            (rows.collect::<Vec<_>>(), tile)
        };
        let (one, _) = rows(serde_json::json!([key("apikey:deepseek:server")]));
        assert_eq!(one, [("DeepSeek".to_owned(), vec![])]);
        let (two, tile) = rows(serde_json::json!([
            key("apikey:deepseek"),
            key("apikey:deepseek:server"),
        ]));
        assert_eq!(
            two,
            [
                ("DeepSeek".to_owned(), vec![]),
                (
                    "DeepSeek (server)".to_owned(),
                    vec![MAY_BE_ONE_ACCOUNT.to_owned()]
                ),
            ]
        );
        assert_eq!(tile, "Credit on 2 keys");
    }

    #[test]
    fn a_used_up_limit_is_the_most_pressing() {
        assert!(tone(100.) > tone(85.) && tone(85.) > tone(10.));
        let used_up = Pooled {
            name: "Week".into(),
            accounts: 2,
            used: 2.,
            segments: vec![1., 1.],
            resets: Vec::new(),
        };
        assert_eq!(used_up.tone(), Tone::UsedUp);
    }

    #[test]
    fn a_figure_short_of_either_end_never_rounds_onto_it() {
        let almost = |used: f64| Pooled {
            name: "Week".into(),
            accounts: 3,
            used,
            segments: Vec::new(),
            resets: Vec::new(),
        };
        assert_eq!(almost(2.996).line(), "Week \u{b7} >2.9 of 3 used");
        assert_eq!(almost(3.).line(), "Week \u{b7} 3.0 of 3 used");
        assert_eq!(almost(0.004).line(), "Week \u{b7} <0.1 of 3 used");
        assert_eq!(almost(0.).line(), "Week \u{b7} 0.0 of 3 used");
        assert_eq!(almost(0.8).line(), "Week \u{b7} 0.8 of 3 used");
        let one = Pooled {
            accounts: 1,
            used: 0.997,
            ..almost(0.)
        };
        assert_eq!(one.line(), "Week \u{b7} >99% used");
    }

    /// A tile says when its limit starts over. Accounts that start over at
    /// different times have a next reset, and a time gone by says nothing.
    #[test]
    fn a_tile_says_when_its_limit_starts_over() {
        const HOUR: i64 = 3_600_000;
        let now = 1_000 * HOUR;
        let pool = |accounts: usize, resets: &[i64]| Pooled {
            name: "5 hours".into(),
            accounts,
            used: 0.69 * accounts as f64,
            segments: Vec::new(),
            resets: resets.iter().map(|hours| now + hours * HOUR).collect(),
        };
        for (accounts, resets, line) in [
            (1, &[3][..], "5 hours \u{b7} resets in 3h"),
            (2, &[3, 3], "5 hours \u{b7} resets in 3h"),
            (2, &[4, 3], "5 hours \u{b7} next reset in 3h"),
            (2, &[4, -1], "5 hours \u{b7} resets in 4h"),
            (2, &[], "5 hours \u{b7} 1.4 of 2 used"),
            (1, &[], "5 hours"),
        ] {
            assert_eq!(pool(accounts, resets).tile_line(now), line);
        }
        assert_eq!(pool(2, &[]).figure(), "69% used");
    }

    #[test]
    fn amounts_and_names_read_as_ck_quota_writes_them() {
        let money = |minor, exponent, unit: &str| Amount {
            minor,
            exponent,
            unit: unit.into(),
        };
        assert_eq!(amount(&money(19_219, 2, "USD")), "$192.19");
        assert_eq!(amount(&money(-2, 2, "USD")), "-$0.02");
        assert_eq!(
            amount(&money(55_598_241_861_500, 9, "credits")),
            "55,598.24 credits"
        );
        assert_eq!(amount(&money(2_402, 2, "CNY")), "24.02 CNY");
        assert_eq!(amount(&money(0, 2, "USD")), "$0.00");
        assert_eq!(amount(&money(1_200, 0, "token")), "1,200 tokens");
        assert_eq!(provider_name("kimi-for-coding"), "Kimi For Coding");
        assert_eq!(provider_name("openai"), "OpenAI");
        assert_eq!(provider_name("openai-platform"), "OpenAI Platform");
        assert_eq!(
            provider_name("cloudflare-workers-ai"),
            "Cloudflare Workers AI"
        );
        assert_eq!(provider_name("xai"), "xAI");
        assert_eq!(provider_name("elevenlabs"), "ElevenLabs");
        // Only a whole word of the id takes a special spelling.
        assert_eq!(provider_name("ais"), "Ais");
        assert_eq!(
            countdown(3 * 3_600_000 + 53 * 60_000 + 5_000, 0).as_deref(),
            Some("in 3h 53m")
        );
        assert_eq!(countdown(0, 1), None);
    }
}
