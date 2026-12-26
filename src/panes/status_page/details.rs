//! A module's details, opened from its row, its part of the brain or the
//! strip: its name and health, why it needs attention with the command its
//! health report gives, six figures, what it reports about itself, its
//! processes (`processes`), its recent starts and exits, and its live log
//! (`log`). In a wide page they stand beside the brain; in a narrow one
//! they cover the list and the brain, with a way back to the list.
//!
//! Every figure comes from one daemon read, and one the daemon didn't give
//! is a dash. Copying the command is the only thing the details do besides
//! reading: they send nothing.

use alfonso_core::status_page::card;
use alfonso_core::status_page::details::{self as says, Happening};
use alfonso_core::status_page::figures::{self, Figure};
use alfonso_core::status_page::supervisor_reads::{LastGood, Terminals};
use alfonso_core::status_page::{HealthWord, StatusPage};
use rune::{Color, Cursor, El, ScrollSpec, Span, TextStyle, col, el, rich, row, text};

use super::{Facts, READING, close_details, dot, word_ink, words};
use crate::icons;
use crate::palette::Palette;
use crate::panes::LINE_HEIGHT;
use crate::source::status_page::WindowReads;
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{self, CLEAR, S2, S6, S8, S10, S12, S16};
pub(super) use crate::ui::scrolled_by_keys;
use crate::ui::{MEDIUM, REGULAR, SEMIBOLD, icon, pressable};

/// The details' width beside the brain.
pub(super) const WIDTH: f32 = 448.;

/// The width of the facts beside the log when the details cover a narrow
/// page.
const NARROW_INFO: f32 = 390.;

/// The least room the log keeps beside the brain however much the facts
/// above it hold: the facts scroll first.
const LOG_LEAST: f32 = 150.;

/// How many starts and exits show before their list scrolls, and each
/// one's height.
const STARTS_SHOWN: usize = 4;
const STARTS_ROW: f32 = 18.;

/// The details' own key: the page's keys leave the controls inside to
/// themselves.
pub(super) fn panel_key(pane: u64) -> String {
    format!("status-details-panel-{pane}")
}

/// A section's key, by its name, for the order tests read.
pub(super) fn section_key(section: &str, pane: u64) -> String {
    format!("status-details-{section}-{pane}")
}

/// The details of `module` for the page's pane `pane`: beside the brain, or
/// over the list and the brain when `narrow`.
pub(super) fn draw(s: &InWindow, pane: u64, module: &Facts<'_>, narrow: bool) -> El {
    let p = &s.palette;
    let window = s.id();
    let id = module.row.module_id;
    // The window's reads are its open module's only after the poll that
    // follows an opening has started them over.
    let reads = s
        .data
        .status_page
        .window(&window)
        .filter(|reads| reads.module() == Some(id));
    let head = head(s, pane, module, narrow);
    let info = info(s, pane, module, reads, narrow);
    let log = super::log::draw(s, pane, reads, narrow);
    let panel = col()
        .key(panel_key(pane))
        .role("region")
        .label(format!("{}\u{2019}s details", module.row.name))
        .h_full()
        .min_h(0.)
        .min_w(0.)
        .fill(p.sheet)
        .child(head);
    if narrow {
        panel.w_full().grow(1.).child(
            row()
                .w_full()
                .grow(1.)
                .min_h(0.)
                .child(info.w(NARROW_INFO).h_full().pb(S12))
                .child(el().w(1.).h_full().fill(p.rule))
                .child(log.grow(1.).min_w(0.).h_full()),
        )
    } else {
        panel
            .w(WIDTH)
            .child(info.w_full().shrink())
            .child(el().w_full().h(1.).mt(12.).fill(p.rule))
            .child(log.w_full().grow(1.).min_h(LOG_LEAST))
    }
}

/// The controls of module `id`'s details in the order drawn: the ways out,
/// Copy where its health report gives a `command`, the lists that scroll, and
/// the log's chips, field and lines. `narrow` as [`draw`] takes it.
pub(super) fn stops(s: &InWindow, pane: u64, id: &str, command: bool, narrow: bool) -> Vec<String> {
    let reads = s
        .data
        .status_page
        .window(&s.id())
        .filter(|reads| reads.module() == Some(id));
    let may_run = StatusPage::new(&s.data.health, &s.data.module_names)
        .rows()
        .into_iter()
        .flatten()
        .any(|row| row.module_id == id && row.may_run());
    let mut keys = Vec::new();
    if narrow {
        keys.push(back_key(pane));
    }
    keys.push(close_key(pane));
    if command {
        keys.push(copy_key(pane));
    }
    if may_run && super::processes::scrolls(reads) {
        keys.push(super::processes::viewport(pane));
    }
    let happenings = happenings(s, reads, id, may_run);
    if happenings.is_some_and(|held| held.len() > STARTS_SHOWN) {
        keys.push(starts_viewport(pane));
    }
    keys.extend(super::log::stops(pane, reads));
    keys
}

fn back_key(pane: u64) -> String {
    format!("status-details-back-{pane}")
}

fn close_key(pane: u64) -> String {
    format!("status-details-close-{pane}")
}

fn copy_key(pane: u64) -> String {
    format!("status-details-copy-{pane}")
}

fn starts_viewport(pane: u64) -> String {
    format!("status-starts-{pane}")
}

/// The module's name and id with the way out, then its health word and
/// when its health was last checked.
fn head(s: &InWindow, pane: u64, module: &Facts<'_>, narrow: bool) -> El {
    let p = &s.palette;
    let window = s.id();
    let name = row()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .center_y()
        .children(narrow.then(|| back_button(window, pane, p)))
        .child(
            words(module.row.name, 15., SEMIBOLD, p.ink)
                .min_w(0.)
                .shrink()
                .truncate()
                .help_when_truncated(module.row.name.to_owned()),
        )
        .child(
            text(module.row.module_id.to_owned())
                .font(TextStyle::new(11., REGULAR).lh(14.).mono())
                .color(p.ink_3)
                .nowrap()
                .px(5.)
                .py(1.)
                .radius(4.)
                .border(1., p.rule_2)
                .border_layout(),
        )
        .child(el().grow(1.))
        .child(close_button(window, pane, p));
    let aside = says::health_aside(
        module.row.word,
        module.row.report.and_then(|report| report.last_probe_ms),
        s.fleet_model().now,
    );
    let health = row()
        .w_full()
        .min_w(0.)
        .gap(S6)
        .center_y()
        .child(dot(module.row.word, p))
        .child(words(
            module.row.word.label(),
            13.,
            SEMIBOLD,
            word_ink(module.row.word, p),
        ))
        .children(aside.map(|aside| {
            words(format!("\u{b7} {aside}"), 13., REGULAR, p.ink_3)
                .min_w(0.)
                .shrink()
                .truncate()
        }));
    col()
        .key(section_key("head", pane))
        .w_full()
        .min_w(0.)
        .pt(14.)
        .px(S16)
        .pb(S12)
        .gap(S6)
        .child(name)
        .child(health)
        .child(el().w_full().h(1.).mt(6.).fill(p.rule))
}

fn button(key: String, spoken: &str) -> El {
    row()
        .key(key)
        .role("button")
        .label(spoken)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .center_y()
}

fn close_button(window: WindowId, pane: u64, p: &Palette) -> El {
    pressable(
        button(close_key(pane), says::CLOSE)
            .size(26., 26.)
            .center()
            .radius(7.)
            .hover(p.sheet_2)
            .child(icon(&icons::X, 15., p.ink_3).a11y_hidden()),
        move |s: &mut App, tx| close_details(s, window, pane, tx),
    )
}

/// In a narrow page the details cover the list: this takes them away.
fn back_button(window: WindowId, pane: u64, p: &Palette) -> El {
    pressable(
        button(back_key(pane), says::BACK)
            .h(26.)
            .px(S6)
            .gap(S6)
            .radius(7.)
            .hover(p.sheet_2)
            .child(icon(&icons::CHEVRON_LEFT, 13., p.ink_2).a11y_hidden())
            .child(words(says::BACK, 12., MEDIUM, p.ink_2).a11y_hidden()),
        move |s: &mut App, tx| close_details(s, window, pane, tx),
    )
}

/// Everything above the log, top to bottom. It scrolls when the room is short,
/// so the log keeps its own.
fn info(
    s: &InWindow,
    pane: u64,
    module: &Facts<'_>,
    reads: Option<&WindowReads<WindowId>>,
    narrow: bool,
) -> El {
    let mut sections: Vec<El> = Vec::new();
    sections.extend(problem(s, pane, module));
    sections.push(figures_grid(s, pane, module));
    sections.extend(facts(s, pane, module, reads));
    if module.row.may_run() {
        sections.push(super::processes::draw(s, pane, reads));
    }
    sections.push(starts_and_exits(s, pane, module, reads));
    col()
        .key(format!("status-details-info-{pane}"))
        .min_w(0.)
        .min_h(0.)
        .scroll(ScrollSpec::default())
        .child(
            col()
                .w_full()
                .min_w(0.)
                .pt(S12)
                .px(S16)
                .pb(if narrow { 0. } else { S2 })
                .gap(S12)
                .children(sections),
        )
}

/// A section's heading, in small capitals.
pub(super) fn caption(said: &str, p: &Palette) -> El {
    words(said.to_uppercase(), 10.5, SEMIBOLD, p.ink_3)
}

/// A quiet line in place of a section's rows, or under them: it is being
/// read, why a read failed, or what the daemon doesn't give.
pub(super) fn note(said: &str, p: &Palette) -> El {
    text(said.to_owned())
        .font(TextStyle::new(12., REGULAR).lh(12. * LINE_HEIGHT))
        .color(p.ink_3)
        .w_full()
        .min_w(0.)
        .wrap()
        .wrap_anywhere()
}

/// Why the module needs attention, on its health's wash, with the command
/// its health report gives and a button that copies it. None for a module
/// that needs no attention.
fn problem(s: &InWindow, pane: u64, module: &Facts<'_>) -> Option<El> {
    let line = module.attention?;
    let p = &s.palette;
    let (wash, rule) = match module.row.word {
        HealthWord::Failing => (p.danger.alpha(0.08), p.danger.alpha(0.4)),
        _ => (p.warn.alpha(0.1), p.warn.alpha(0.45)),
    };
    let mut said = col()
        .key(section_key("problem", pane))
        .w_full()
        .min_w(0.)
        .py(S10)
        .px(S12)
        .gap(S6)
        .radius(10.)
        .fill(wash)
        .border(1., rule)
        .border_layout()
        .child(
            text(line.words().to_owned())
                .font(TextStyle::new(12., REGULAR).lh(17.))
                .color(p.ink)
                .w_full()
                .min_w(0.)
                .wrap()
                // A login or a path in the summary can be one long word.
                .wrap_anywhere(),
        );
    if let Some(command) = line.command() {
        said = said
            .child(words(says::RUN_THIS, 12., REGULAR, p.ink_2))
            .child(
                row()
                    .w_full()
                    .min_w(0.)
                    .gap(S8)
                    .center_y()
                    .py(S6)
                    .pl(S8)
                    .pr(S6)
                    .radius(7.)
                    .fill(p.sheet)
                    .border(1., rule)
                    .border_layout()
                    .child(
                        text(command.to_owned())
                            .font(TextStyle::new(11., REGULAR).lh(15.).mono())
                            .color(p.ink)
                            .grow(1.)
                            .min_w(0.)
                            .shrink()
                            .wrap()
                            .wrap_anywhere(),
                    )
                    .child(copy_button(command.to_owned(), pane, p)),
            );
    }
    Some(said)
}

/// Copies the command the module's health report gave. Copying writes
/// nothing to the daemon; a window that only looks copies nothing.
fn copy_button(command: String, pane: u64, p: &Palette) -> El {
    pressable(
        action::pointer_focus(
            p,
            says::COPY,
            Weight::Plain,
            Size::Compact,
            Some(&icons::COPY),
            true,
        )
        .key(copy_key(pane))
        .label("Copy the command"),
        move |s: &mut App, tx| crate::panes::document::copy_text(s, command.clone(), tx),
    )
}

/// The six figures under the name, three to a row, each from its read: CPU
/// now and memory as the module's row counts them, the last hour's cores,
/// how long its process has run, its build and its process's pid.
fn figures_grid(s: &InWindow, pane: u64, module: &Facts<'_>) -> El {
    let p = &s.palette;
    let driver = &s.data.status_page;
    let id = module.row.module_id;
    let fields = driver
        .list
        .fields
        .as_ref()
        .and_then(|fields| fields.modules.iter().find(|held| held.module_id == id));
    let hour = fields.and_then(|held| held.cpu_last_hour.as_ref());
    let spawns = driver
        .spawns
        .value
        .as_ref()
        .filter(|_| module.row.may_run());
    let [cpu, last_hour, _, running, build, process] = says::FIGURES;
    let cells: [(String, Figure); 4] = [
        (cpu.to_owned(), module.cpu.clone()),
        (
            last_hour.to_owned(),
            figures::last_hour(
                hour.and_then(|hour| hour.cpu_ms),
                hour.and_then(|hour| hour.covered_ms),
            ),
        ),
        (
            says::memory_label(says::memory_kind(fields)),
            module.memory.clone(),
        ),
        (
            running.to_owned(),
            card::running_for(s.fleet_model().now, spawns, id),
        ),
    ];
    let mut shown: Vec<(String, String, String)> = cells
        .into_iter()
        .map(|(label, figure)| (label, figure.text().to_owned(), figure.spoken().to_owned()))
        .collect();
    for (label, value) in [
        (build, says::build(driver.provenance.value.as_ref(), id)),
        (process, says::root_pid(spawns, id)),
    ] {
        let spoken = if value == Figure::default().text() {
            Figure::default().spoken().to_owned()
        } else {
            value.clone()
        };
        shown.push((label.to_owned(), value, spoken));
    }
    let cell = |(label, value, spoken): &(String, String, String)| {
        col()
            .role("label")
            .label(format!("{label}: {spoken}"))
            .w(0.)
            .grow(1.)
            .min_w(0.)
            .px(S10)
            .pt(S6)
            .pb(7.)
            .child(
                words(label.clone(), 11., REGULAR, p.ink_3)
                    .min_w(0.)
                    .shrink()
                    .truncate(),
            )
            .child(
                words(value.clone(), 13., MEDIUM, p.ink)
                    .min_w(0.)
                    .shrink()
                    .truncate(),
            )
    };
    let line = |cells: &[(String, String, String)]| {
        let mut line = row().w_full().min_w(0.);
        for (at, held) in cells.iter().enumerate() {
            if at > 0 {
                line = line.child(el().w(1.).h_full().fill(p.rule_2));
            }
            line = line.child(cell(held));
        }
        line
    };
    col()
        .key(section_key("figures", pane))
        .w_full()
        .min_w(0.)
        .radius(9.)
        .clip_rounded(9.)
        .border(1., p.rule_2)
        .border_layout()
        .child(line(&shown[..3]))
        .child(el().w_full().h(1.).fill(p.rule_2))
        .child(line(&shown[3..]))
}

/// What the module's health report says about itself: from the probe of
/// this module where one has answered, as it is the newer, and otherwise
/// from the health read. None when it says nothing.
fn facts(
    s: &InWindow,
    pane: u64,
    module: &Facts<'_>,
    reads: Option<&WindowReads<WindowId>>,
) -> Option<El> {
    let p = &s.palette;
    let id = module.row.module_id;
    let probe = reads
        .and_then(|reads| reads.probe_for(id))
        .and_then(|probe| probe.value.as_ref())
        .filter(|probe| probe.module_id == id);
    let metrics = match probe {
        Some(probe) => probe.metrics.as_ref(),
        None => module.row.report.and_then(|report| report.metrics.as_ref()),
    };
    let facts = says::facts(metrics);
    if facts.is_empty() {
        return None;
    }
    let fact = |(name, value): (String, String)| {
        let said = format!("{name} {value}");
        let spans = vec![
            Span::new(name.len() + 1, said.len())
                .weight(MEDIUM)
                .color(p.ink),
        ];
        rich(said, spans)
            .font(scale::TEXT)
            .color(p.ink_2)
            .min_w(0.)
            .shrink()
            .truncate()
    };
    Some(
        col()
            .key(section_key("facts", pane))
            .w_full()
            .min_w(0.)
            .gap(S6)
            .child(caption(says::WHAT_IT_REPORTS, p))
            .child(
                row()
                    .w_full()
                    .min_w(0.)
                    .flex_wrap()
                    .gaps(4., 14.)
                    .children(facts.into_iter().map(fact)),
            ),
    )
}

/// The starts and exits held for module `id`, or none before they are read.
fn happenings(
    s: &InWindow,
    reads: Option<&WindowReads<WindowId>>,
    id: &str,
    may_run: bool,
) -> Option<Vec<Happening>> {
    let held = reads?
        .terminals
        .value
        .as_ref()
        .filter(|terminals| terminals.module_id == id);
    let running = s.data.status_page.spawns.value.as_ref();
    Some(says::starts_and_exits(
        running.filter(|_| may_run),
        Some(held?),
        id,
    ))
}

/// The module's recent starts and exits, newest first, each with its age
/// on the model's minute clock. The list scrolls past a few.
fn starts_and_exits(
    s: &InWindow,
    pane: u64,
    module: &Facts<'_>,
    reads: Option<&WindowReads<WindowId>>,
) -> El {
    let p = &s.palette;
    let id = module.row.module_id;
    let terminals: Option<&LastGood<Terminals>> = reads.map(|reads| &reads.terminals);
    let held = terminals
        .and_then(|terminals| terminals.value.as_ref())
        .filter(|terminals| terminals.module_id == id);
    let failed = terminals.and_then(|terminals| terminals.failed.as_deref());
    let section = col()
        .key(section_key("starts", pane))
        .w_full()
        .min_w(0.)
        // The caption keeps clear of the first row, which fills under the
        // pointer.
        .gap(CLEAR)
        .child(caption(says::STARTS_AND_EXITS, p));
    let Some(held) = held else {
        return section.child(note(failed.unwrap_or(READING), p));
    };
    let happenings = happenings(s, reads, id, module.row.may_run()).unwrap_or_default();
    let section = if happenings.is_empty() {
        section.child(note(says::NO_STARTS_OR_EXITS, p))
    } else {
        let now = s.fleet_model().now;
        let viewport = starts_viewport(pane);
        let rows = happenings
            .iter()
            .map(|happening| happening_row(happening, now, p));
        let list = col()
            .key(viewport.clone())
            .role("list")
            .label(says::STARTS_AND_EXITS)
            .w_full()
            .min_w(0.)
            .h(happenings.len().min(STARTS_SHOWN) as f32 * STARTS_ROW)
            .scroll(ScrollSpec::default())
            .child(col().w_full().min_w(0.).children(rows));
        if happenings.len() > STARTS_SHOWN {
            section.child(scrolled_by_keys(list, viewport, STARTS_ROW))
        } else {
            section.child(list)
        }
    };
    section
        .children(says::dropped(held).map(|line| note(&line, p)))
        .children(failed.map(|why| note(why, p)))
}

fn happening_row(happening: &Happening, now: i64, p: &Palette) -> El {
    let age = figures::terminal_age(now, happening.at_ms);
    row()
        .role("label")
        .label(format!("{}, {}", age.spoken(), happening.words))
        .w_full()
        .min_w(0.)
        .h(STARTS_ROW)
        .gap(S8)
        .center_y()
        .child(words(age.text().to_owned(), 12., REGULAR, p.ink_3).w(60.))
        .child(
            words(happening.words.clone(), 12., REGULAR, p.ink_2)
                .grow(1.)
                .min_w(0.)
                .shrink()
                .truncate()
                .help_when_truncated(happening.words.clone()),
        )
}

/// The colour of a health word's wash, for the log's warning and error lines,
/// which take the warning wash and the danger wash.
pub(super) fn wash(tone: says::Tone, p: &Palette) -> Option<Color> {
    match tone {
        says::Tone::Warn => Some(p.warn.alpha(0.1)),
        says::Tone::Danger => Some(p.danger.alpha(0.08)),
        says::Tone::Quiet | says::Tone::Faint => None,
    }
}
