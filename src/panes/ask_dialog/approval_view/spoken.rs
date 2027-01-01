//! Collect the words as a card draws them, before it draws its answer buttons.

use std::cell::{Cell, RefCell};

use super::{Opened, shown_computer};
use crate::state::InWindow;
use alfonso_core::panes::ask_dialog::approval;

#[derive(Default)]
struct Reading {
    title: String,
    asker: Option<String>,
    heading: String,
    facts: Vec<String>,
    expiry: Option<String>,
}

#[derive(Default)]
pub(in crate::panes::ask_dialog) struct Expiry(RefCell<Option<Dated>>);

struct Dated {
    round: u64,
    at: Option<i64>,
    words: String,
}

thread_local! {
    static READING: RefCell<Option<Reading>> = const { RefCell::new(None) };
    static OMIT: Cell<bool> = const { Cell::new(false) };
}

/// A card opens one scope while building its own contents. Drop clears it
/// even if drawing stops before the description is attached to the dialog.
pub(super) struct Scope;

impl Drop for Scope {
    fn drop(&mut self) {
        READING.with_borrow_mut(|reading| *reading = None);
    }
}

impl Scope {
    pub(super) fn begin(s: &InWindow, opened: &Opened, title: &str, heading: &str) -> Self {
        let held = opened.approval_card.borrow();
        let card = held.as_ref();
        let name = card
            .and_then(|card| {
                super::spend::media_agent(s, card).or_else(|| s.model.agent(card.agent.as_deref()?))
            })
            .map(|agent| agent.name.as_str());
        let who = approval::who_asks(card, name, shown_computer(s, opened).as_deref());
        READING.with_borrow_mut(|reading| {
            assert!(reading.is_none(), "approval descriptions cannot nest");
            *reading = Some(Reading {
                title: title.into(),
                asker: who,
                heading: heading.to_owned(),
                ..Reading::default()
            });
        });
        Self
    }

    pub(super) fn heading(&self, heading: &str) {
        record(|read| heading.clone_into(&mut read.heading));
    }

    /// Keep the request’s spoken deadline after the visible countdown is
    /// replaced by the expiry status.
    pub(super) fn keep_expiry(
        &self,
        s: &InWindow,
        opened: &Opened,
        round: u64,
        at: Option<i64>,
        deadline: Option<&(String, bool)>,
    ) {
        record(|read| {
            let mut held = opened.approval_expiry_words.0.borrow_mut();
            if let Some(known) = held
                .as_ref()
                .filter(|known| known.round == round && known.at == at)
            {
                read.expiry = Some(known.words.clone());
                return;
            }
            let words = read
                .expiry
                .clone()
                .or_else(|| deadline.map(|(relative, _)| deadline_words(s, opened, relative)));
            *held = words.map(|words| Dated { round, at, words });
        });
    }

    pub(super) fn finish(
        self,
        s: &InWindow,
        opened: &Opened,
        deadline: Option<&(String, bool)>,
        silence: Option<&str>,
    ) -> String {
        let mut read =
            READING.with_borrow_mut(|reading| reading.take().expect("approval description"));
        if let Some(expiry) = read.expiry {
            read.facts.push(expiry);
        } else if let Some((relative, _)) = deadline {
            read.facts.push(deadline_words(s, opened, relative));
        }
        if let Some(silence) = silence {
            read.facts.push(punctuate(bounded(silence)));
        }
        let lead = read
            .asker
            .as_deref()
            .map_or_else(|| bounded(&read.heading), asks);
        describe(&read.title, std::iter::once(lead).chain(read.facts))
    }
}

fn deadline_words(s: &InWindow, opened: &Opened, relative: &str) -> String {
    let absolute = opened
        .approval_card
        .borrow()
        .as_ref()
        .and_then(|c| c.expires_at)
        .and_then(|at| s.zone().at(opened.card_clock(s).our_time(at)));
    match absolute {
        Some(at) => format!("Expires at {}.", at.format("%H:%M")),
        None => punctuate(relative.to_owned()),
    }
}

fn record(put: impl FnOnce(&mut Reading)) {
    if !OMIT.get() {
        READING.with_borrow_mut(|held| {
            if let Some(reading) = held {
                put(reading);
            }
        });
    }
}

pub(in crate::panes) fn active() -> bool {
    READING.with_borrow(Option::is_some)
}

pub(in crate::panes) fn line(words: &str) {
    record(|read| {
        let words = words.trim();
        if !words.is_empty() && words != "·" && words != read.title {
            read.facts.push(punctuate(bounded(words)));
        }
    });
}

/// Keep every otherwise unnamed value whole, as one list with the same
/// introduction that the person sees over it.
pub(super) fn raw_values(note: &str, values: &[String]) {
    record(|read| {
        let values = values
            .iter()
            .map(|value| alfonso_core::visible_text::spoken(value))
            .collect::<Vec<_>>()
            .join(", ");
        read.facts.push(punctuate(format!("{note}: {values}")));
    });
}

pub(in crate::panes) fn fact(name: &str, value: &str) {
    record(|read| {
        read.facts
            .push(punctuate(format!("{name}: {}", bounded(value))))
    });
}

pub(in crate::panes) fn warning(words: &str) {
    line(words);
}

pub(super) fn expiry(words: &str) {
    record(|read| read.expiry = Some(punctuate(bounded(words))));
}

/// A row that already supplied label and value still draws them as separate
/// elements, but neither element adds a second copy to the description.
pub(super) fn without<T>(draw: impl FnOnce() -> T) -> T {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            OMIT.set(self.0);
        }
    }
    let _restore = Restore(OMIT.replace(true));
    draw()
}

fn punctuate(mut words: String) -> String {
    if !words.ends_with(['.', '?', '!', '…', ':']) {
        words.push('.');
    }
    words
}

pub(in crate::panes::ask_dialog) fn asks(name: &str) -> String {
    format!("{} asks.", bounded(&name.replace('\'', "’")))
}

/// Orca can discard the entire description if it includes the dialog name.
/// The name is already spoken separately, so omit even copies embedded in
/// prose supplied by the requester, without dropping the surrounding facts.
pub(in crate::panes::ask_dialog) fn describe(
    title: &str,
    lines: impl IntoIterator<Item = String>,
) -> String {
    let mut description = lines
        .into_iter()
        .filter(|line| !line.trim().is_empty())
        .map(punctuate)
        .collect::<Vec<_>>()
        .join(" ");
    let title_key: String = title
        .chars()
        .filter(|ch| ch.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    if title_key.is_empty() {
        return description;
    }
    description = description.replace(title, " ");
    loop {
        let mut key = String::new();
        let mut spans = Vec::new();
        for (start, ch) in description
            .char_indices()
            .filter(|(_, ch)| ch.is_alphanumeric())
        {
            let at = key.len();
            key.extend(ch.to_lowercase());
            spans.extend(std::iter::repeat_n(
                start..start + ch.len_utf8(),
                key.len() - at,
            ));
        }
        let Some(at) = key.find(&title_key) else {
            break;
        };
        description.replace_range(spans[at].start..spans[at + title_key.len() - 1].end, " ");
    }
    description.trim().to_owned()
}

fn bounded(words: &str) -> String {
    // Omit direction and wrapping marks added for painting, not the visible
    // names the card uses for control characters in a command.
    let mut characters = words.chars().filter(|ch| {
        !matches!(
            ch,
            '\u{200b}' | '\u{202d}' | '\u{202c}' | '\u{2068}' | '\u{2069}'
        )
    });
    let mut spoken: String = characters.by_ref().take(600).collect();
    if characters.next().is_some() {
        spoken.push_str(" and more, read it in the card");
    }
    spoken
}
