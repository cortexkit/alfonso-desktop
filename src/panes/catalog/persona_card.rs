//! A persona's card on the Catalog's side: its title, where it is kept or
//! its package name, its summary, its buttons, its facts, and, for a
//! private persona, who uses it.
//!
//! A private persona's card shows what this computer's `persona.list` says
//! of it, and who uses it when the list says so. An installed Catalog
//! persona's card keeps the Catalog's own parts below its facts (approval,
//! install, update and removal), which `side` draws.

use alfonso_core::panes::catalog::{self as rules, installed_row};
use alfonso_core::panes::persona_editor::{self as persona, Fact, renewals};
use alfonso_core::wire::cloud_catalog::browse::Package;
use alfonso_core::wire::persona_authoring::{Base, SlotReference};
use rune::{El, col, row};

use super::super::flows::{caption, line};
use super::{mark, personas};
use crate::palette::Palette;
use crate::state::InWindow;
use crate::ui::scale::{S6, S8, S10};
use crate::ui::{REGULAR, SEMIBOLD};

/// The key of the line saying who uses a private persona.
pub(super) const USED_BY_KEY: &str = "catalog-side-used-by";
/// Where the label column of a card's facts ends and the values begin.
const LABEL_WIDTH: f32 = 100.;
/// The reference sizes for a persona card: its title, the quiet lines under
/// the title and under the facts, and the facts and summary.
const TITLE_SIZE: f32 = 17.;
const QUIET_SIZE: f32 = 12.5;
const FACT_SIZE: f32 = 13.;
/// The room between the head with its buttons, the facts and the notes.
const PART_GAP: f32 = 33.;
/// The room above "Used by", under the facts, and above the notes under who
/// uses the persona.
const USED_BY_ABOVE: f32 = 29.5;
const NOTES_UNDER_USED_BY: f32 = 26.;
/// The room above the buttons, under the summary.
const BUTTONS_ABOVE: f32 = 14.;

/// The card's title, the line under it, and its summary. A package's card has
/// the icon of its kind before the title. `waits` is the line of a private
/// persona whose own base persona has an update that waits for an edit.
fn head(
    glyph: Option<El>,
    title: &str,
    under: &str,
    waits: Option<String>,
    summary: &str,
    p: &Palette,
) -> El {
    col()
        .w_full()
        .min_w(0.)
        .gap(1.)
        .child(
            row().min_w(0.).gap(S8).center_y().children(glyph).child(
                line(title, TITLE_SIZE, SEMIBOLD, p.ink)
                    .min_w(0.)
                    .wrap_anywhere(),
            ),
        )
        .child(
            // A package's full name has this key on every package's page.
            line(under, QUIET_SIZE, REGULAR, p.ink_3)
                .key("catalog-side-name")
                .min_w(0.)
                .wrap_anywhere(),
        )
        .children(waits.map(|waits| {
            line(waits, QUIET_SIZE, REGULAR, p.ink_3)
                .min_w(0.)
                .wrap_anywhere()
        }))
        // The persona's own words, drawn as plain text.
        .child(
            line(summary, FACT_SIZE, REGULAR, p.ink)
                .mt(6.)
                .min_w(0.)
                .wrap_anywhere(),
        )
}

/// "About" and the card's facts, each label beside its value.
fn facts(facts: &[Fact], p: &Palette) -> El {
    col()
        .w_full()
        .min_w(0.)
        .gap(S6)
        .child(caption(persona::ABOUT, p).mb(1.5))
        .children(facts.iter().map(|fact| {
            row()
                .role("label")
                .label(format!("{}: {}", fact.label, fact.value))
                .w_full()
                .min_w(0.)
                .items_baseline()
                .gap(S10)
                .child(line(fact.label, FACT_SIZE, REGULAR, p.ink_3).w(LABEL_WIDTH))
                .child(
                    line(fact.value.clone(), FACT_SIZE, REGULAR, p.ink)
                        .grow(1.)
                        .min_w(0.)
                        .shrink()
                        .wrap_anywhere(),
                )
        }))
}

/// "Used by" and who uses the persona, in the words the service's
/// `used_by` makes, wrapping at the card's width.
fn used_by(words: String, p: &Palette) -> El {
    col()
        .role("label")
        .label(format!("{}: {words}", persona::USED_BY))
        .w_full()
        .min_w(0.)
        .gap(S6)
        .child(caption(persona::USED_BY, p).mb(1.5))
        .child(
            line(words, FACT_SIZE, REGULAR, p.ink)
                .key(USED_BY_KEY)
                .min_w(0.)
                .wrap_anywhere(),
        )
}

/// The card's column: its parts apart from each other.
fn card() -> El {
    col().w_full().min_w(0.).gap(PART_GAP)
}

/// The Catalog title of `name`, when the list holds it.
fn catalog_title(s: &InWindow, name: &str) -> Option<String> {
    s.data
        .cloud_catalog
        .packages
        .iter()
        .flatten()
        .find(|package| package.name == name)
        .map(|package| rules::package_label(&package.name, package.title.as_deref()))
}

/// The card of the private persona `slot`, while the list shows it.
pub(super) fn private_side(s: &InWindow, pane: u64, slot: &SlotReference) -> Option<El> {
    let p = &s.palette;
    let row = personas::private_row(s, s.id(), slot)?;
    let drawn = personas::drawn_now(s, s.id())?;
    let original = match row.forked_from() {
        Some(Some(release)) => catalog_title(s, release.name.as_str()),
        _ => None,
    };
    let computer = personas::computer_name(s);
    let used_by_words = row.used_by_line();
    // The service made this version for an update of the base: the page's
    // own read of it says which.
    let renewed = s
        .data
        .persona_list
        .renewals
        .of(&slot.digest)
        .filter(|_| row.is_renewed());
    let base_title = renewed.and_then(|(package, _)| personas::base_title(s, package));
    let built_on = match row.extends() {
        Some(Some(Base::Catalog(package))) => personas::base_title(s, package),
        _ => None,
    };
    let version = renewals::version_words(row.version(), renewed, base_title);
    let notes_above = if used_by_words.is_some() {
        NOTES_UNDER_USED_BY
    } else {
        PART_GAP
    };
    Some(
        card()
            .child(
                col()
                    .w_full()
                    .min_w(0.)
                    .gap(BUTTONS_ABOVE)
                    .child(head(
                        None,
                        row.title(),
                        &persona::private_on(computer),
                        personas::waiting_line(s, row),
                        row.description(),
                        p,
                    ))
                    .children(personas::buttons(s, pane, &drawn)),
            )
            .child(
                // The facts, who uses the persona and the notes, spaced closer than the
                // card's other parts while who uses it stands between them.
                col()
                    .w_full()
                    .min_w(0.)
                    .child(facts(
                        &persona::private_facts(row, version, built_on, original.as_deref()),
                        p,
                    ))
                    // Left out whole when the service didn't say who uses
                    // the persona: that is unknown, not "Not used".
                    .children(used_by_words.map(|words| used_by(words, p).mt(USED_BY_ABOVE)))
                    .child(
                        col().w_full().min_w(0.).gap(1.).mt(notes_above).children(
                            persona::private_notes(
                                row,
                                original.as_deref(),
                                personas::publishes(s),
                            )
                            .into_iter()
                            .map(|note| line(note, QUIET_SIZE, REGULAR, p.ink_3).min_w(0.).wrap()),
                        ),
                    ),
            ),
    )
}

/// The top of an installed or listed Catalog persona's card: its title, its
/// package name and summary, Fork… while it is installed here at an exact
/// version, and its facts: those that every package's page has, and `here`,
/// how it stands on this computer. The Catalog's warning over a package it
/// hasn't reviewed comes between the summary and the buttons.
pub(super) fn package_top(
    s: &InWindow,
    pane: u64,
    package: &Package,
    here: Option<String>,
    warning: Option<El>,
) -> El {
    let p = &s.palette;
    let installed = installed_row(package, s.data.cloud_catalog.installed.as_ref());
    let version = installed.map_or(package.version.as_str(), |row| row.version.as_str());
    let buttons = personas::drawn_now(s, s.id())
        .filter(|drawn| drawn.subject.is_some())
        .and_then(|drawn| personas::buttons(s, pane, &drawn));
    let fact = |label, value| Fact { label, value };
    let about: Vec<Fact> = [
        fact("Kind", rules::kind_word(package.kind).into()),
        fact("Publisher", rules::publisher(package)),
    ]
    .into_iter()
    .chain(persona::installed_facts(version))
    .chain(here.map(|words| fact("Here", words)))
    .collect();
    card()
        .child(
            col()
                .w_full()
                .min_w(0.)
                .gap(BUTTONS_ABOVE)
                .child(head(
                    Some(mark::draw(
                        s,
                        package.kind,
                        package.icon.as_deref(),
                        mark::Mark::Side,
                    )),
                    super::side::title_of(package),
                    &package.name,
                    None,
                    &package.summary,
                    p,
                ))
                .children(warning)
                .children(buttons),
        )
        .child(facts(&about, p))
}
