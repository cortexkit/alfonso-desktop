//! Details and steps beside a read-only transcript.

use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
};

use alfonso_core::{
    context_parts::Row as ContextPart,
    panes::{
        ask_dialog::WidthChange,
        breakdown::Shown,
        work_side::{
            self as rules, Figure, SectionBody, SideAction, SideKey, SideTab, WorkLayout, Worker,
        },
    },
    wire::transcript,
};
use rune::{Color, El, Key, KeyEvent, Mods, ScrollSpec, TextStyle, Tx, col, el, row, text};
use rune_kit::ScrollBar as _;

use super::{GUTTER, HEAD, LINE_HEIGHT, breakdown::stack, flows::caption, step_log};
use crate::state::{InWindow, Which};
use crate::ui::scale::{LABEL, RADIUS_CONTROL, S2, S4, S6, S8, S12, S16};
use crate::{
    dialog::{Dialog, Foot, resize},
    palette::{Palette, PartColours},
    state::App,
    ui::{REGULAR, SEMIBOLD},
};

/// The room between the tabs and what the picked one shows, the same as
/// between two of its groups.
const BELOW_TABS: f32 = S16;

/// The saved work dialog sizes and the open side and tab for this run.
#[derive(Default)]
pub(crate) struct Preferences {
    pub(crate) layout: WorkLayout,
    file: Option<PathBuf>,
    pub(crate) tab: SideTab,
}

impl Preferences {
    pub(crate) fn load(config: Option<&Path>) -> Self {
        let (layout, file): (WorkLayout, _) = resize::load(config, rules::LAYOUT_FILE);
        Self {
            layout,
            file,
            ..Self::default()
        }
    }

    pub(crate) fn save(
        &self,
        saves: &crate::snapshot_writer::Saves,
        change: alfonso_core::panes::ask_dialog::WidthChange,
        looks_only: bool,
    ) {
        resize::save(
            saves,
            &self.layout,
            self.file.as_deref(),
            change,
            looks_only,
        );
    }

    pub(crate) fn open(&self) -> bool {
        self.layout.details_open()
    }

    pub(crate) fn set_open(&mut self, open: bool) {
        if self.open() != open {
            self.layout.details = Some(open);
        }
    }
}

/// A side's drawn demand and the part the keyboard has picked in it.
#[derive(Default)]
pub(crate) struct Side {
    fits: Cell<bool>,
    visible: RefCell<Option<(SideTab, transcript::Key)>>,
    part: Option<(transcript::Key, usize)>,
}

impl Side {
    /// Visibility can change on a resize without a key or a press to start a read.
    pub(crate) fn saw(&self, s: &App, width: f32, worker: Option<&Worker>) {
        self.saw_chat(s, width, worker.map(|worker| &worker.key));
    }

    /// [`Self::saw`] for a side that describes chat `chat`, when there is
    /// one, whoever's it is.
    pub(crate) fn saw_chat(&self, s: &App, width: f32, chat: Option<&transcript::Key>) {
        let fits = chat.is_some() && rules::side_fits(width);
        self.fits.set(fits);
        let next = chat
            .filter(|_| fits && s.work_side.open())
            .map(|chat| (s.work_side.tab, chat));
        let mut visible = self.visible.borrow_mut();
        if visible.as_ref().map(|(tab, key)| (*tab, key)) != next {
            *visible = next.map(|(tab, key)| (tab, key.clone()));
            s.wake_for_poll();
        }
    }

    pub(crate) fn fits(&self) -> bool {
        self.fits.get()
    }

    /// Reads belong to the session already drawn, not a selection awaiting its first frame.
    pub(crate) fn wanted(&self, prefs: &Preferences, worker: &Worker) -> Option<SideTab> {
        self.wanted_chat(prefs, &worker.key)
    }

    /// [`Self::wanted`] for a side that describes chat `chat`.
    pub(crate) fn wanted_chat(
        &self,
        prefs: &Preferences,
        chat: &transcript::Key,
    ) -> Option<SideTab> {
        self.visible
            .borrow()
            .as_ref()
            .filter(|(tab, key)| prefs.open() && *tab == prefs.tab && key == chat)
            .map(|(tab, _)| *tab)
    }

    pub(crate) fn reset_session(&mut self) {
        self.part = None;
        self.visible.take();
    }

    fn action(&self, prefs: &Preferences, ev: &KeyEvent, has_parts: bool) -> Option<SideAction> {
        let mut mods = ev.mods;
        mods.shift = false;
        if mods != Mods::default() {
            return None;
        }
        let key = match &ev.key {
            Key::Text(letter) if letter == "j" && !ev.mods.shift => SideKey::Move(1),
            Key::Text(letter) if letter == "k" && !ev.mods.shift => SideKey::Move(-1),
            Key::Text(letter) => {
                SideKey::Letter(if letter == "B" { "b" } else { letter }, ev.mods.shift)
            }
            _ if ev.mods.shift => return None,
            Key::Up => SideKey::Move(-1),
            Key::Down => SideKey::Move(1),
            Key::Enter => SideKey::Confirm,
            _ => return None,
        };
        rules::side_key(key, self.fits(), prefs.open(), prefs.tab, has_parts)
    }

    fn pick(&mut self, worker: &Worker, parts: &[String], by: isize, tx: &mut Tx) -> bool {
        let Some(at) = rules::pick_part(self.part_of(worker), by, parts.len()) else {
            return false;
        };
        self.part = Some((worker.key.clone(), at));
        tx.instant();
        tx.scroll_into_view_in("work-side-details-body", part_key(&parts[at]));
        true
    }

    fn part_of(&self, worker: &Worker) -> Option<usize> {
        let (key, at) = self.part.as_ref()?;
        (*key == worker.key).then_some(*at)
    }

    pub(crate) fn hints(&self, s: &App, worker: &Worker, foot: &mut Foot) {
        if self.fits() {
            foot.hints.push((&["i"], rules::SWITCH_TITLE));
        }
        if let Some(tab) = self.wanted(&s.work_side, worker) {
            let has_parts = tab == SideTab::Details && !parts(s, worker).is_empty();
            foot.hints
                .extend_from_slice(rules::side_hints(tab, has_parts));
        }
    }
}

pub(crate) fn toggle(s: &mut App, which: impl Which) {
    let side = &mut *s.work_side;
    side.set_open(!side.open());
    side.save(
        &s.saves,
        WidthChange::Commit,
        s.windows.get(which).gate.looks_only(),
    );
}

fn parts(s: &App, worker: &Worker) -> Vec<String> {
    rules::openable(
        worker
            .breakdown_session()
            .as_ref()
            .and_then(|session| s.data.work_breakdowns.of(session)),
    )
}

pub(crate) fn key(s: &mut App, pane: u64, worker: &Worker, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let side = match &*s.windows.get(tx.window_key()).dialog {
        Some(Dialog::Work(work)) => &work.side,
        Some(Dialog::RunChart(chart)) => &chart.side,
        _ => return false,
    };
    let parts = if side.wanted(&s.work_side, worker) == Some(SideTab::Details) {
        parts(s, worker)
    } else {
        Vec::new()
    };
    match side.action(&s.work_side, ev, !parts.is_empty()) {
        Some(SideAction::Toggle) => toggle(s, tx.window_key()),
        Some(SideAction::SwitchTab) => s.work_side.tab = s.work_side.tab.other(),
        Some(SideAction::PickPart(by)) => {
            let side = match &mut *s.windows.get_mut(tx.window_key()).dialog {
                Some(Dialog::Work(work)) => &mut work.side,
                Some(Dialog::RunChart(chart)) => &mut chart.side,
                _ => return false,
            };
            return side.pick(worker, &parts, by, tx);
        }
        Some(SideAction::PickStep(by)) => step_log::move_pick(s, pane, &worker.key, by, tx),
        Some(SideAction::OpenStep) => step_log::open_picked(s, pane, &worker.key, &worker.name, tx),
        Some(SideAction::OpenPart) => {
            let Some(row) = side
                .part_of(worker)
                .and_then(|at| parts.get(at))
                .and_then(|part| ContextPart::of_part(part))
            else {
                return false;
            };
            crate::dialog::context_part::open_worker(s, worker, row, tx);
        }
        None => return false,
    }
    true
}

/// The side's keys beside a run's transcript opened from Analytics' Runs,
/// whose Steps tab lists chat `key`'s steps under `name`. Until the reader
/// has found its run (`found`) there is no step to pick or open, and the
/// keys that would do so do nothing. Its Details tab has no parts.
pub(crate) fn run_key(
    s: &mut App,
    pane: u64,
    (key, name): (&transcript::Key, &str),
    found: bool,
    ev: &KeyEvent,
    tx: &mut Tx,
) -> bool {
    let Some(Dialog::RunTranscript(opened)) = &*s.windows.get(tx.window_key()).dialog else {
        return false;
    };
    match opened.side.action(&s.work_side, ev, false) {
        Some(SideAction::Toggle) => toggle(s, tx.window_key()),
        Some(SideAction::SwitchTab) => s.work_side.tab = s.work_side.tab.other(),
        Some(SideAction::PickStep(by)) if found => step_log::move_pick(s, pane, key, by, tx),
        Some(SideAction::OpenStep) if found => step_log::open_picked(s, pane, key, name, tx),
        Some(SideAction::PickStep(_) | SideAction::OpenStep) => {}
        Some(SideAction::PickPart(_) | SideAction::OpenPart) | None => return false,
    }
    true
}

/// The side's keys a run's transcript lists in its foot ([`run_key`]).
pub(crate) fn run_hints(s: &App, side: &Side, chat: &transcript::Key, foot: &mut Foot) {
    if side.fits() {
        foot.hints.push((&["i"], rules::SWITCH_TITLE));
    }
    if let Some(tab) = side.wanted_chat(&s.work_side, chat) {
        foot.hints.extend_from_slice(rules::side_hints(tab, false));
    }
}

/// A header switch with a fixed border so its pressed state does not change its size.
pub(crate) fn switch(s: &App) -> El {
    let on = s.work_side.open();
    let p = &s.palette;
    let ink = if on { p.ink } else { p.ink_3 };
    row()
        .key("work-details")
        .role("switch")
        .label(rules::SWITCH_LABEL)
        .checked(on)
        .focusable(true)
        .keyboard_focus_only()
        .cursor(rune::Cursor::Pointer)
        .h(22.)
        .px(7.)
        .gap(5.)
        .center_y()
        .radius(RADIUS_CONTROL)
        .border(1., if on { p.rule_2 } else { Color::TRANSPARENT })
        .border_layout()
        .fill(if on { p.sheet } else { Color::TRANSPARENT })
        .child(
            el().size(10., 9.)
                .radius(1.)
                .border(1., ink)
                .border_layout()
                .child(el().pin(None, Some(0.), Some(0.), Some(0.)).w(2.).fill(ink)),
        )
        .child(words(rules::SWITCH_TITLE, 11., SEMIBOLD, ink).nowrap())
        .on_press(|s: &mut App, tx: &mut Tx| toggle(s, tx.window_key()))
}

/// Draw the chosen tab, using the same message rows as the Step log pane.
pub(crate) fn draw(
    s: &InWindow,
    pane: u64,
    side: &Side,
    worker: Option<&Worker>,
    width: f32,
) -> El {
    let p = &s.palette;
    let body = match (worker, s.work_side.tab) {
        (None, _) => padded_note(rules::NO_SESSION, p),
        (Some(worker), SideTab::Details) => details(s, side, worker),
        (Some(worker), SideTab::Steps) => {
            step_log::session_rows(s, pane, &worker.key, &worker.name)
                .map_or_else(|why| padded_note(&why, p), |(body, _)| body)
        }
    };
    framed(s, body, width)
}

/// The side beside a run's transcript opened from Analytics' Runs: under
/// Details the execution's whole figures (`sections`), and under Steps
/// the run's whole session, which `steps` draws, or the words it gives in
/// place of the steps.
pub(crate) fn run_side(
    s: &InWindow,
    sections: Option<[rules::Section<'static>; 3]>,
    steps: impl FnOnce() -> Result<El, String>,
    width: f32,
) -> El {
    let p = &s.palette;
    let body = match (s.work_side.tab, sections) {
        (SideTab::Details, Some(sections)) => run_figures(s, sections),
        (SideTab::Details, None) => padded_note(rules::NO_SESSION, p),
        (SideTab::Steps, _) => col()
            .w_full()
            .grow(1.)
            .shrink()
            .min_h(0.)
            .child(
                el().px(GUTTER)
                    .pt(BELOW_TABS)
                    .pb(S4)
                    .child(caption(rules::WHOLE_SESSION, p)),
            )
            .child(steps().unwrap_or_else(|why| padded_note(&why, p))),
    };
    framed(s, body, width)
}

/// A run's Details tab: each section of figures under its caption, drawn
/// as a delegated worker's are.
fn run_figures(s: &InWindow, sections: [rules::Section<'static>; 3]) -> El {
    let p = &s.palette;
    col()
        .key("work-side-details-body")
        .grow(1.)
        .shrink()
        .min_h(0.)
        .w_full()
        .scroll(ScrollSpec::default())
        .child(
            col()
                .px(GUTTER)
                .pt(BELOW_TABS)
                .pb(S16)
                .gap(S16)
                .w_full()
                .children(
                    sections
                        .into_iter()
                        .filter(rules::Section::shown)
                        .map(|section| {
                            let body = match section.body {
                                SectionBody::Rows(rows) => figure_lines(rows, s),
                                SectionBody::Note(reason) => note(reason, p),
                                SectionBody::TimeWithReason(rows, _) => figure_lines(rows, s),
                                // A run's figures hold no context breakdown.
                                SectionBody::Breakdown(_) => el(),
                            };
                            captioned(section.caption, body, p)
                        }),
                ),
        )
        .scroll_bar(&s.kit)
}

/// The side's tabs over `body`, beside a transcript `width` points wide.
fn framed(s: &InWindow, body: El, width: f32) -> El {
    let p = &s.palette;
    let tab = s.work_side.tab;
    row()
        .key("work-side")
        .w(rules::side_width(width))
        .h_full()
        .min_h(0.)
        .child(el().w(1.).h_full().fill(p.rule))
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .min_h(0.)
                .h_full()
                .child(
                    row()
                        .h(HEAD)
                        .px(GUTTER)
                        .gap(14.)
                        .children(SideTab::ALL.map(|which| {
                            let selected = tab == which;
                            row()
                                .key(format!("work-side-{}", which.label().to_lowercase()))
                                .role("tab")
                                .label(which.label())
                                .focusable(true)
                                // Tells a screen reader which tab is showing.
                                .focus_selected(selected)
                                .keyboard_focus_only()
                                .cursor(rune::Cursor::Pointer)
                                .h_full()
                                .px(S2)
                                .center_y()
                                .child(
                                    text(which.label())
                                        .font(LABEL)
                                        .color(if selected { p.ink } else { p.ink_3 })
                                        .nowrap(),
                                )
                                .child(el().pin(Some(0.), None, Some(0.), Some(0.)).h(2.).fill(
                                    if selected {
                                        p.ink_2
                                    } else {
                                        Color::TRANSPARENT
                                    },
                                ))
                                .on_press(move |s: &mut App, _: &mut Tx| s.work_side.tab = which)
                        })),
                )
                .child(body),
        )
}

fn details(s: &InWindow, side: &Side, worker: &Worker) -> El {
    let p = &s.palette;
    let facts = if s.data.chat_refused(&worker.key) {
        Err(Some(rules::COUNTS_UNAVAILABLE))
    } else {
        s.data.work_facts.of(&worker.key)
    };
    let breakdown = worker.breakdown_session();
    let read = breakdown
        .as_ref()
        .and_then(|session| s.data.work_breakdowns.of(session));
    let now = if s.live.is_some() {
        *s.arrival_clock
    } else {
        s.fleet_model().now
    };
    col()
        .key("work-side-details-body")
        .grow(1.)
        .shrink()
        .min_h(0.)
        .w_full()
        .scroll(ScrollSpec::default())
        .child(
            col()
                .px(GUTTER)
                .pt(BELOW_TABS)
                .pb(S16)
                .gap(S16)
                .w_full()
                // A worker paused at a spending limit says so first, in the
                // words of a paused run's chat line.
                .children(
                    worker
                        .spend_limit_words(now, s.zone())
                        .map(|words| note(&words, p).key("work-side-spend-limit")),
                )
                .children(
                    rules::details(worker, facts, read, &s.data.model_names, now, s.zone())
                        .into_iter()
                        .filter(rules::Section::shown)
                        .map(|section| {
                            let body = match section.body {
                                SectionBody::Rows(rows) => figure_lines(rows, s),
                                SectionBody::Note(reason) => note(reason, p),
                                SectionBody::TimeWithReason(rows, reason) => {
                                    figure_lines(rows, s).child(ending_reason(reason, p))
                                }
                                SectionBody::Breakdown(shown) => {
                                    legend(&shown, side.part_of(worker), worker, p)
                                }
                            };
                            captioned(section.caption, body, p).key(section.caption)
                        }),
                )
                .children(
                    worker
                        .id
                        .as_ref()
                        .map(|id| words(id, 11., REGULAR, p.ink_3).truncate()),
                ),
        )
        .scroll_bar(&s.kit)
}

/// A Details section: its caption over `body`.
fn captioned(title: &str, body: El, p: &Palette) -> El {
    col().w_full().gap(5.).child(caption(title, p)).child(body)
}

/// A Details section's figures, one line each.
fn figure_lines(rows: Vec<Figure>, s: &InWindow) -> El {
    col()
        .gap(5.)
        .children(rows.into_iter().map(|figure| figure_line(figure, s)))
}

fn words(value: impl Into<String>, size: f32, weight: f32, colour: Color) -> El {
    text(value.into())
        .font(TextStyle::new(size, weight).lh(size * LINE_HEIGHT))
        .color(colour)
}

fn note(reason: &str, p: &Palette) -> El {
    words(reason, 12., REGULAR, p.ink_3).wrap_anywhere()
}

fn ending_reason(reason: rules::EndingReason, p: &Palette) -> El {
    let preview = text(reason.preview)
        .font(crate::ui::scale::TEXT)
        .color(if reason.failed { p.danger } else { p.ink_2 })
        .key("work-side-ending-reason")
        .min_w(0.)
        .wrap_anywhere()
        .max_lines(4);
    let Some(whole) = reason.whole else {
        return preview;
    };
    let copy = crate::ui::action::with_icon(
        p,
        "Copy reason",
        crate::ui::action::Weight::Plain,
        crate::ui::action::Size::Compact,
        Some(&crate::icons::COPY),
        true,
    )
    .key("work-side-copy-reason")
    .tab_index(crate::dialog::BODY_TAB)
    .focus_on_press()
    .press_on_return()
    .on_press({
        let whole = whole.clone();
        move |s: &mut App, tx: &mut Tx| {
            if !tx.key_repeat() {
                crate::panes::document::copy_text(s, whole.clone(), tx);
            }
        }
    });
    col()
        .min_w(0.)
        .gap(S4)
        .child(preview.help(whole))
        .child(copy.self_start())
}

fn padded_note(reason: &str, p: &Palette) -> El {
    el().px(GUTTER).pt(BELOW_TABS).child(note(reason, p))
}

fn figure_line(figure: Figure, s: &InWindow) -> El {
    let p = &s.palette;
    let counts = figure
        .counts
        .and_then(|(since, length)| s.dialogs_figure(since, length));
    let label = figure.spoken();
    let face = TextStyle::new(12., REGULAR).lh(12. * LINE_HEIGHT);
    let value = match &counts {
        // Only the number goes on. It isn't read out every second.
        Some(time) => text("")
            .font(face.features("'tnum' 1"))
            .live_text_reflow(time)
            .a11y_hidden(),
        None => text(figure.value).font(face),
    };
    let value = value.color(p.ink);
    row()
        .key(format!("work-side-{}", figure.label))
        .role("label")
        .label(label)
        .min_w(0.)
        .shrink()
        .gap(S8)
        .pl(if figure.inset { S12 } else { 0. })
        .child(words(figure.label, 12., REGULAR, p.ink_3).nowrap())
        .child(el().grow(1.).min_w(0.))
        .child(value.min_w(0.).shrink().truncate())
}

fn legend(shown: &Shown, cursor: Option<usize>, worker: &Worker, p: &Palette) -> El {
    let ink = &PartColours::new(p);
    let picked = rules::picked_part(shown, cursor);
    let line = |name: &str, value: String, share: String, colour: Option<Color>| {
        let words = |value: String, weight, colour| {
            text(value)
                .font(TextStyle::new(12., weight).lh(18.))
                .color(colour)
        };
        row()
            .min_w(0.)
            .shrink()
            .center_y()
            .gap(S8)
            .children(colour.map(|colour| el().size(8., 8.).radius(2.).fill(colour)))
            .child(
                words(name.into(), REGULAR, p.ink_2)
                    .grow(1.)
                    .min_w(0.)
                    .truncate(),
            )
            .child(words(value, SEMIBOLD, p.ink).nowrap())
            .child(
                words(share, REGULAR, p.ink_3)
                    .w(42.)
                    .align(rune::Align::End),
            )
    };
    let total = shown.side_total();
    col()
        .gap(S2)
        .child(el().pb(S6).child(stack(shown, ink, p)))
        .children(shown.kinds.iter().map(|kind| {
            let item = line(
                &kind.name,
                kind.size(),
                shown.share(kind),
                Some(ink.part(&kind.colour)),
            )
            .key(part_key(&kind.colour))
            .radius(4.)
            .fill(if picked == Some(kind.colour.as_str()) {
                p.sheet_3
            } else {
                Color::TRANSPARENT
            })
            .instant_changes();
            if shown.opens(kind, true)
                && let Some(part) = ContextPart::of_part(&kind.colour)
            {
                let worker = worker.clone();
                item.role("button")
                    .label(&kind.name)
                    .focusable(true)
                    .keyboard_focus_only()
                    .cursor(rune::Cursor::Pointer)
                    .hover_fill(p.sheet_3)
                    .on_press(move |s: &mut App, tx: &mut Tx| {
                        crate::dialog::context_part::open_worker(s, &worker, part, tx);
                    })
            } else {
                item
            }
        }))
        .children(
            shown
                .no_size_line()
                .map(|line| words(line, 11.5, REGULAR, p.ink_3).wrap_anywhere().pt(S4)),
        )
        .child(
            el().pt(S4)
                .child(line(total.name, total.words, String::new(), None)),
        )
}

fn part_key(part: &str) -> String {
    format!("breakdown-side-{part}")
}
