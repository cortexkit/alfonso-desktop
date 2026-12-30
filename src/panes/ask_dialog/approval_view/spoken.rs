//! Collect the words as a card draws them, before it draws its answer buttons.

use std::cell::{Cell, RefCell};

use super::{Opened, shown_computer};
use crate::state::InWindow;
use alfonso_core::panes::ask_dialog::approval;

#[derive(Default)]
struct Reading {
    title: String,
    facts: Vec<String>,
    warnings: Vec<String>,
    expiry: Option<String>,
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
    pub(super) fn begin(s: &InWindow, opened: &Opened, title: &str) -> Self {
        let held = opened.approval_card.borrow();
        let card = held.as_ref();
        let name = card
            .and_then(|card| {
                super::spend::media_agent(s, card).or_else(|| s.model.agent(card.agent.as_deref()?))
            })
            .map(|agent| agent.name.as_str());
        let who = approval::who_asks(card, name, shown_computer(s, opened).as_deref());
        let lead = match who.as_deref() {
            Some(who) if !title.starts_with(who) => {
                punctuate(format!("{}: {}", bounded(who), bounded(title)))
            }
            _ => punctuate(bounded(title)),
        };
        READING.with_borrow_mut(|reading| {
            assert!(reading.is_none(), "approval descriptions cannot nest");
            *reading = Some(Reading {
                title: title.into(),
                facts: vec![lead],
                ..Reading::default()
            });
        });
        Self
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
        read.facts.append(&mut read.warnings);
        if let Some(expiry) = read.expiry {
            read.facts.push(expiry);
        } else if let Some((relative, _)) = deadline {
            let absolute = opened
                .approval_card
                .borrow()
                .as_ref()
                .and_then(|c| c.expires_at)
                .and_then(|at| s.zone().at(opened.card_clock(s).our_time(at)));
            read.facts.push(match absolute {
                Some(at) => format!("Expires at {}.", at.format("%H:%M")),
                None => punctuate(relative.clone()),
            });
        }
        if let Some(silence) = silence {
            read.facts.push(punctuate(bounded(silence)));
        }
        read.facts.join(" ")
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

pub(in crate::panes) fn fact(name: &str, value: &str) {
    record(|read| {
        read.facts
            .push(punctuate(format!("{name}: {}", bounded(value))))
    });
}

pub(in crate::panes) fn warning(words: &str) {
    record(|read| read.warnings.push(punctuate(bounded(words))));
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
