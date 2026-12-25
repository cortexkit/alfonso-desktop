//! A schedule setting: text a module marks `"x-ck-kind": "schedule"`. It
//! holds "" while the job is off, or a cron expression of five fields
//! (minute, hour, day of month, month, day of week) in this computer's
//! local time.
//!
//! The control reads the two simple forms, every day at a time and every
//! week on one day at a time, and shows any other expression as the text
//! it is. It checks nothing more of that text: the module judges it when
//! the change is reviewed, and its refusal shows as any other.

use super::words;
use crate::wire::settings::{Field, FieldKind};

/// The `x-ck-kind` a module gives a schedule setting.
pub const KIND: &str = "schedule";

/// Whether `field` is a schedule: text marked with [`KIND`].
pub fn marks(field: &Field) -> bool {
    field.kind == FieldKind::String && field.ck_kind.as_deref() == Some(KIND)
}

/// The choices of a schedule's picker, in the order it lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Off,
    Daily,
    Weekly,
    Custom,
}

impl Choice {
    pub const ALL: [Self; 4] = [Self::Off, Self::Daily, Self::Weekly, Self::Custom];

    pub fn name(self) -> &'static str {
        match self {
            Self::Off => words::SCHEDULE_OFF,
            Self::Daily => words::SCHEDULE_DAILY,
            Self::Weekly => words::SCHEDULE_WEEKLY,
            Self::Custom => words::SCHEDULE_CUSTOM,
        }
    }
}

/// A time of day on the 24-hour clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Time {
    hour: u8,
    minute: u8,
}

impl Time {
    /// Where a time starts when nothing gives one: three in the morning.
    pub const START: Self = Self { hour: 3, minute: 0 };

    /// `text` as a time when it is exactly "HH:MM": two digits for the
    /// hour, 00 to 23, a colon, and two for the minute, 00 to 59.
    pub fn parse(text: &str) -> Option<Self> {
        let (hour, minute) = text.split_once(':')?;
        let two_digits = |part: &str| part.len() == 2 && part.bytes().all(|b| b.is_ascii_digit());
        if !two_digits(hour) || !two_digits(minute) {
            return None;
        }
        let (hour, minute) = (hour.parse().ok()?, minute.parse().ok()?);
        (hour < 24 && minute < 60).then_some(Self { hour, minute })
    }

    /// The time as its field shows it, "HH:MM".
    pub fn text(self) -> String {
        format!("{:02}:{:02}", self.hour, self.minute)
    }
}

/// The days a weekly schedule's day picker lists, Monday first, each by
/// its number in a cron expression (Sunday is 0).
pub const WEEK: [u8; 7] = [1, 2, 3, 4, 5, 6, 0];

/// The name of the day numbered `day` in a cron expression; 7 is Sunday
/// as 0 is.
pub fn day_name(day: u8) -> &'static str {
    words::WEEKDAYS[usize::from(day % 7)]
}

/// What a saved schedule says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Schedule {
    Off,
    Daily(Time),
    /// The day by its number in a cron expression, 0 to 6 (Sunday is 0).
    Weekly(u8, Time),
    /// Any other text, kept exactly as it was written.
    Custom(String),
}

/// What the saved text `saved` says. Only "" is Off, and only exactly
/// `M H * * *` or `M H * * D`, single spaces between and each number
/// written plainly, is every day or every week; anything else, odd spacing
/// included, is a custom schedule holding the text as saved.
pub fn read(saved: &str) -> Schedule {
    if saved.is_empty() {
        return Schedule::Off;
    }
    let fields: Vec<&str> = saved.split(' ').collect();
    if let [minute, hour, "*", "*", day] = fields[..]
        && let (Some(minute), Some(hour)) = (plain(minute, 59), plain(hour, 23))
    {
        let time = Time { hour, minute };
        if day == "*" {
            return Schedule::Daily(time);
        }
        if let Some(day) = plain(day, 7) {
            return Schedule::Weekly(day % 7, time);
        }
    }
    Schedule::Custom(saved.to_owned())
}

/// `piece` as a number no more than `max`, when it is written the one
/// plain way: digits only, with no leading zero.
fn plain(piece: &str, max: u8) -> Option<u8> {
    let digits = !piece.is_empty() && piece.len() <= 2 && piece.bytes().all(|b| b.is_ascii_digit());
    if !digits || (piece.len() > 1 && piece.starts_with('0')) {
        return None;
    }
    piece.parse().ok().filter(|n| *n <= max)
}

impl Schedule {
    /// The text written back for the schedule: Sunday as 0, and a custom
    /// schedule's text without the spaces around it.
    pub fn cron(&self) -> String {
        match self {
            Self::Off => String::new(),
            Self::Daily(time) => format!("{} {} * * *", time.minute, time.hour),
            Self::Weekly(day, time) => format!("{} {} * * {}", time.minute, time.hour, day % 7),
            Self::Custom(text) => text.trim().to_owned(),
        }
    }

    pub fn choice(&self) -> Choice {
        match self {
            Self::Off => Choice::Off,
            Self::Daily(_) => Choice::Daily,
            Self::Weekly(..) => Choice::Weekly,
            Self::Custom(_) => Choice::Custom,
        }
    }
}

/// What a schedule's control holds: the choice its picker shows, and the
/// piece each other choice adds. A piece is kept while another choice is
/// shown, so going back to that choice finds it as it was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Control {
    pub choice: Choice,
    /// The weekly day, by its number in a cron expression.
    pub day: u8,
    /// The time field's text, which may not be a time yet.
    pub time: String,
    /// The custom schedule's text, as typed.
    pub custom: String,
}

impl Control {
    /// The control showing `value`, a saved or drafted schedule. Pieces
    /// the value doesn't give start at Monday and 03:00.
    pub fn of(value: &str) -> Self {
        let schedule = read(value);
        let (day, time) = match &schedule {
            Schedule::Weekly(day, time) => (*day, *time),
            Schedule::Daily(time) => (1, *time),
            Schedule::Off | Schedule::Custom(_) => (1, Time::START),
        };
        Self {
            choice: schedule.choice(),
            day,
            time: time.text(),
            custom: value.to_owned(),
        }
    }

    /// The control once `choice` is picked. Every day or every week picked
    /// from a custom schedule takes that schedule's time when its first two
    /// fields give one plainly, and otherwise starts at 03:00; every week
    /// also takes its day when the fifth field is one plain day. A custom
    /// schedule picked from every day or every week starts from the text
    /// that one would write.
    pub fn choose(&self, choice: Choice) -> Self {
        let mut next = self.clone();
        next.choice = choice;
        match (self.choice, choice) {
            (Choice::Custom, Choice::Daily | Choice::Weekly) => {
                let fields: Vec<&str> = self.custom.split_whitespace().collect();
                let time = match fields[..] {
                    [minute, hour, _, _, _] => plain(minute, 59)
                        .zip(plain(hour, 23))
                        .map(|(minute, hour)| Time { hour, minute }),
                    _ => None,
                };
                next.time = time.unwrap_or(Time::START).text();
                if let [_, _, _, _, day] = fields[..]
                    && let Some(day) = plain(day, 7)
                {
                    next.day = day % 7;
                }
            }
            (Choice::Daily | Choice::Weekly, Choice::Custom) => {
                if let Ok(text) = self.value() {
                    next.custom = text;
                }
            }
            _ => {}
        }
        next
    }

    /// The text the control drafts, or why it drafts none: a time field
    /// that doesn't hold a time.
    pub fn value(&self) -> Result<String, &'static str> {
        let time = || Time::parse(&self.time).ok_or(words::SCHEDULE_TIME);
        Ok(match self.choice {
            Choice::Off => Schedule::Off,
            Choice::Daily => Schedule::Daily(time()?),
            Choice::Weekly => Schedule::Weekly(self.day % 7, time()?),
            Choice::Custom => Schedule::Custom(self.custom.clone()),
        }
        .cron())
    }

    /// Whether the control shows something `value` alone would not show
    /// it as: another choice, or the shown choice's piece written another
    /// way. A draft keeps such a control beside the value it drafts.
    pub fn differs_from(&self, value: &str) -> bool {
        let shown = Self::of(value);
        self.choice != shown.choice
            || match self.choice {
                Choice::Off => false,
                Choice::Daily => self.time != shown.time,
                Choice::Weekly => self.time != shown.time || self.day % 7 != shown.day,
                Choice::Custom => self.custom != shown.custom,
            }
    }
}

#[cfg(test)]
mod tests;
