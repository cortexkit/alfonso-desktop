//! The local check is modal but not a reading the window can reopen from history.

use alfonso_core::doctor::FromContext;
use alfonso_core::panes::doctor::fix::{self as fix_rules, Action, Display, Outcome, Panel};
use alfonso_core::panes::doctor::{self as rules, Body, CalledFrom, Card, Fold, Row};
use rune::{Cursor, Cx, El, Key, KeyEvent, Mods, Tx, col, el, row};

use super::one_holder::Held;
use super::{CLOSE_BUTTON, Foot, Frame, Ground, Head, SURFACE, frame_text};
use crate::icons;
use crate::instance::Run;
use crate::source::doctor::Recording;
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::{MEDIUM, REGULAR, SEMIBOLD, icon, pressable};

mod context_file;
use crate::ui::scale::{S8, S16};
use context_file::ContextFile;
mod findings;
mod fix;
#[cfg(any(feature = "tooling", test))]
pub(crate) mod scenes;
mod talk;
pub(crate) use talk::poll as poll_talk;
#[cfg(any(feature = "tooling", test))]
pub(crate) use talk::scenes as talk_scenes;
#[cfg(test)]
mod tests;
pub(super) use fix::{close, key_up};

pub(super) fn release_fix_hold(s: &mut App, tx: &mut Tx) {
    fix::release(s, None, tx);
}

const CHECK: &str = "doctor-check-again";
const TABS: [&str; 2] = ["doctor-findings-tab", "doctor-talk-tab"];
const MARGIN_X: f32 = 44.;
const MARGIN_Y: f32 = 36.;
const NARROW: f32 = 860.;
const INSET: f32 = 20.;

#[derive(Clone)]
pub(crate) enum ReturnTo {
    Chat {
        pane: u64,
        agent: String,
        message: String,
    },
    Notice,
    PaneNotice(String),
}

impl ReturnTo {
    pub(super) fn focus(self, s: &mut App, tx: &mut Tx) {
        match self {
            Self::Chat {
                pane,
                agent,
                message,
            } => crate::chat::pane::return_from_doctor(s, pane, &agent, &message, tx),
            Self::Notice if crate::module_health::offers_doctor(s) => {
                crate::ui::focus_when_shown(tx, crate::module_health::DOCTOR_BUTTON);
            }
            Self::Notice => {}
            Self::PaneNotice(key) => crate::ui::focus_when_shown(tx, key),
        }
    }
}

pub struct Opened {
    from: CalledFrom,
    pub(super) return_to: Option<ReturnTo>,
    context_file: Option<ContextFile>,
    recording: Option<(Recording, i64)>,
    tab: usize,
    folded_open: [bool; 3],
    cursor: Option<usize>,
    copied_step: Option<findings::CopiedStep>,
    fix: fix::Controls,
    talk: talk::Fields,
}

impl Opened {
    pub(super) fn holds_changes(&self) -> bool {
        self.talk.holds_changes()
    }
}

impl Opened {
    fn new(
        from: CalledFrom,
        recording: Option<(Recording, i64)>,
        context_file: Option<ContextFile>,
        return_to: Option<ReturnTo>,
    ) -> Self {
        Self {
            from,
            context_file,
            return_to,
            recording,
            tab: 0,
            folded_open: [false; 3],
            cursor: None,
            copied_step: None,
            fix: Default::default(),
            talk: Default::default(),
        }
    }

    fn open(&self, fold: Fold) -> bool {
        self.folded_open[fold_slot(fold)]
    }

    fn context_path(&self) -> Option<&str> {
        self.context_file.as_ref().map(ContextFile::path)
    }
}

pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let changed = fix::poll(s, tx);
    let window = tx.window_key();
    let expired = matches!(
        &*s.windows.get(window).dialog,
        Some(super::Dialog::Doctor(opened)) if opened.copied_step.as_ref().is_some_and(|step|
            crate::shared_clock::now(s, tx).seconds() >= step.until)
    );
    if expired && let Some(opened) = active_mut(s, window) {
        opened.copied_step = None;
    }
    changed || expired
}

const fn fold_slot(fold: Fold) -> usize {
    match fold {
        Fold::Fine => 0,
        Fold::NoChecks => 1,
        Fold::NotChecked => 2,
    }
}

fn active_mut(s: &mut App, which: impl Which) -> Option<&mut Opened> {
    if matches!(
        &*s.windows.get(which).dialog,
        Some(super::Dialog::Doctor(_))
    ) && let Some(super::Dialog::Doctor(opened)) = &mut *s.windows.get_mut(which).dialog
    {
        Some(opened)
    } else {
        None
    }
}

/// The window `window` closes, and a Doctor it shows ends with it: its check,
/// its conversation, and the app's part in a fix.
pub(crate) fn window_closing(s: &mut App, window: WindowId) {
    if s.window_holds(&Held::Doctor, window) {
        close(s, window);
    }
}

impl App {
    /// Opens the Doctor for a press in the window `tx` runs in. Where another
    /// window shows it, that window comes forward and nothing opens here.
    pub(crate) fn press_doctor(
        &mut self,
        from: CalledFrom,
        context: Option<FromContext<'_>>,
        return_to: Option<ReturnTo>,
        tx: &mut Tx,
    ) {
        if !self.forward_to_holder(&Held::Doctor, tx) {
            self.open_doctor(tx.window_key(), from, context, return_to);
        }
    }

    pub(crate) fn open_doctor(
        &mut self,
        which: impl Which,
        from: CalledFrom,
        context: Option<FromContext<'_>>,
        return_to: Option<ReturnTo>,
    ) {
        self.open_doctor_in(
            which,
            from,
            context,
            return_to,
            Run::current(),
            dirs::cache_dir,
        );
    }

    fn open_doctor_in(
        &mut self,
        which: impl Which,
        from: CalledFrom,
        context: Option<FromContext<'_>>,
        return_to: Option<ReturnTo>,
        run: Run,
        cache: impl FnOnce() -> Option<std::path::PathBuf>,
    ) {
        let recording = self.doctor_recording.take();
        let window = self.windows.id_of(which);
        if matches!(
            &*self.windows.get(window).dialog,
            Some(super::Dialog::Doctor(_))
        ) || self.holder_of(&Held::Doctor, window).is_some()
        {
            return;
        }
        let context = if matches!(from, CalledFrom::RefusedMessage { .. }) {
            context
        } else {
            None
        };
        let context_file = ContextFile::for_open(run, cache, context);
        let path = context_file.as_ref().map(ContextFile::path);
        let started =
            self.doctor_check
                .start(&mut self.data, self.live.as_ref(), run, recording, path);
        if started {
            let parent = crate::source::doctor::agent::parent_window(self);
            self.doctor_check
                .agent
                .start(&mut self.data, self.live.as_ref(), run, parent, path);
        }
        // The dialog opens even when nothing was started: a look-only window
        // starts neither the check nor the conversation with the doctor's
        // assistant, and still shows the doctor.
        if started || run.desktop(|| ()).is_none() {
            let doctor = super::Dialog::Doctor(Box::new(Opened::new(
                from,
                recording,
                context_file,
                return_to,
            )));
            self.open_over_page(window, doctor);
        }
        if started {
            self.doctor_check.take(&mut self.data);
        }
    }
}

fn can_check(s: &App) -> bool {
    s.data
        .doctor
        .as_ref()
        .is_some_and(|read| !read.running() && !read.fix.running())
}

fn check_again(s: &mut App, tx: &mut Tx) {
    let Some(super::Dialog::Doctor(opened)) = &*s.windows.get(tx.window_key()).dialog else {
        return;
    };
    if !s.doctor_check.start(
        &mut s.data,
        s.live.as_ref(),
        crate::instance::Run::current(),
        opened.recording,
        opened.context_path(),
    ) {
        return;
    }
    fix::release(s, None, tx);
    if let Some(opened) = active_mut(s, tx.window_key()) {
        opened.cursor = None;
        opened.folded_open = [false; 3];
        opened.tab = 0;
        opened.fix = Default::default();
    }
    s.doctor_check.take(&mut s.data);
    tx.scroll_to_y(findings::VIEWPORT, 0.);
    crate::ui::focus(tx, SURFACE);
}

fn projection(s: &App, opened: &Opened) -> Panel {
    let read = s.data.doctor.as_ref();
    let empty = Default::default();
    let session = Default::default();
    let zone = if opened.recording.is_some() {
        alfonso_core::clock::Zone::Utc
    } else {
        s.clock.zone()
    };
    // A moment in the doctor's words: the time alone today, with its day
    // before that.
    let now = s.fleet_model().now;
    let when = |at| {
        let words = alfonso_core::model::written_at(at, now, zone);
        (!words.is_empty()).then_some(words)
    };
    read.map_or(&session, |read| &read.fix.session).panel(
        Display {
            before: read.map_or(&empty, |read| &read.state),
            failed: read.and_then(|read| read.start_failure()),
            from: &opened.from,
            checked_at: read.and_then(|read| read.ended_at).and_then(when),
            opened: opened.fix.steps.as_deref(),
            run: read
                .and_then(|read| read.fix.active.as_ref())
                .filter(|run| !run.exited),
        },
        when,
    )
}

fn width(window: f32) -> f32 {
    (window - 2. * MARGIN_X).max(0.)
}

pub(super) fn narrow(window: f32) -> bool {
    width(window) < NARROW
}

pub(super) fn backdrop(s: &App, cx: &Cx<App>, sheet: El) -> El {
    if cx.system_reduced_motion() || cx.system_reduced_transparency() || cx.renderer_kind().is_cpu()
    {
        sheet.fill(s.palette.paper)
    } else {
        sheet.backdrop_blur(12.).fill(s.palette.paper.alpha(0.30))
    }
}

pub(super) fn draw(s: &InWindow, opened: &Opened, window: [f32; 2]) -> Frame {
    let mut panel = projection(s, opened);
    let p = &s.palette;
    let narrow = narrow(window[0]);
    let width = width(window[0]);
    let can_check = can_check(s);
    let results = (!narrow || opened.tab == 0)
        && (panel
            .view
            .body
            .results()
            .is_some_and(|results| !results.rows.is_empty())
            || !panel.retained.is_empty());
    let mut head = Head::new(s, rules::TITLE).title_content(
        frame_text(rules::TITLE, 15., 19., SEMIBOLD, p.ink)
            .role("heading")
            .min_w(0.)
            .shrink()
            .truncate(),
    );
    head.tile = Some(
        row()
            .size(32., 32.)
            .center()
            .radius(16.)
            .fill(p.sheet_2)
            .child(icon(&icons::STETHOSCOPE, 18., p.ink))
            .a11y_hidden(),
    );
    head.subtitle = panel.view.quiet.take();
    head.close_on_return = true;
    let running = s
        .data
        .doctor
        .as_ref()
        .is_some_and(|read| read.fix.running());
    head.commands.push(again_button(s, can_check, running));
    let active = opened
        .fix
        .steps
        .as_deref()
        .and_then(|key| panel.action(key))
        .or_else(|| {
            s.data
                .doctor
                .as_ref()
                .and_then(|read| read.fix.active.as_ref())
                .and_then(|run| panel.action(&run.selected.finding().key))
        });
    let in_box = opened.talk.message.focused;
    let in_talk = in_box || opened.talk.provider_focused;
    // The foot names the keys of what has the keyboard: the talk's message
    // box or provider chips when one of them does, otherwise the findings,
    // where an open fix changes what Return does.
    let hints = match s.data.doctor_talk.as_ref() {
        Some(column) if in_talk => column.key_hints(
            in_box,
            opened.talk.provider_focused,
            narrow,
            results,
            can_check,
        ),
        _ => fix_rules::key_hints(narrow, results, can_check, active),
    };
    let mut foot = Foot::new(hints);
    foot.escape_action(if in_box {
        "Leave the message box"
    } else {
        fix_rules::escape_action(active)
    });
    let body_height = (window[1] - 2. * MARGIN_Y - head.height(width) - super::FOOT_HEIGHT).max(0.);
    let column_width = if narrow { width } else { (width - 1.) / 2. };
    let body = col()
        .w_full()
        .h(body_height)
        .min_h(0.)
        .shrink()
        .children(
            panel
                .view
                .called_from
                .take()
                .map(|from| called_from(s, from)),
        )
        .children(narrow.then(|| tabs(s, opened.tab)))
        .child(
            row()
                .w_full()
                .min_h(0.)
                .grow(1.)
                .shrink()
                .children(
                    (!narrow || opened.tab == 0)
                        .then(|| findings::column(s, opened, panel, column_width)),
                )
                .children((!narrow).then(|| el().w(1.).h_full().fill(p.rule).a11y_hidden()))
                .children(
                    (!narrow || opened.tab == 1).then(|| talk::column(s, opened, column_width)),
                ),
        );
    Frame {
        width,
        label: rules::TITLE.into(),
        ground: Ground::Flat(p.sheet),
        focus_surface: true,
        scroll: false,
        head,
        body,
        foot,
    }
}

fn again_button(s: &App, enabled: bool, fix_running: bool) -> El {
    let button = action::button(
        &s.palette,
        rules::CHECK_AGAIN,
        Weight::Plain,
        Size::Form,
        enabled,
    )
    .key(CHECK)
    .label(if fix_running {
        fix_rules::CHECK_DISABLED
    } else {
        rules::CHECK_AGAIN
    });
    if enabled {
        pressable(button, check_again)
    } else {
        button
    }
}

fn called_from(s: &App, from: String) -> El {
    let p = &s.palette;
    row()
        .key("doctor-from")
        .w_full()
        .min_w(0.)
        .shrink()
        .px(INSET)
        .py(S8)
        .gap(S8)
        .center_y()
        .fill(p.sheet_2)
        .border_sides([0., 0., 1., 0.], p.rule)
        .border_layout()
        .child(icon(&icons::CORNER_DOWN_RIGHT, 14., p.ink_3).a11y_hidden())
        .child(
            frame_text(from, 12., 16., REGULAR, p.ink_2)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
}

fn tabs(s: &App, picked: usize) -> El {
    let p = &s.palette;
    row()
        .key("doctor-tabs")
        .role("tablist")
        .label(rules::TITLE)
        .w_full()
        .px(INSET)
        .gap(S16)
        .border_sides([0., 0., 1., 0.], p.rule)
        .border_layout()
        .children(rules::TABS.into_iter().enumerate().map(|(at, name)| {
            let on = at == picked;
            let tab = col()
                .key(TABS[at])
                .role("tab")
                .label(name)
                .focusable(true)
                .focus_selected(on)
                .keyboard_focus_only()
                .cursor(Cursor::Pointer)
                .min_w(0.)
                .shrink()
                .pt(S8)
                .gap(S8)
                .child(
                    frame_text(name, 12., 16., MEDIUM, if on { p.ink } else { p.ink_3 })
                        .min_w(0.)
                        .shrink()
                        .truncate()
                        .a11y_hidden(),
                )
                .child(
                    el().w_full()
                        .h(2.)
                        .fill(if on { p.ink } else { rune::Color::TRANSPARENT })
                        .a11y_hidden(),
                );
            pressable(tab, move |s, tx| pick_tab(s, tx, at))
        }))
}

fn pick_tab(s: &mut App, tx: &mut Tx, at: usize) {
    if matches!(&*s.windows.get(tx.window_key()).dialog, Some(super::Dialog::Doctor(opened)) if opened.tab != at)
        && let Some(opened) = active_mut(s, tx.window_key())
    {
        opened.tab = at;
    }
    crate::ui::focus(tx, TABS[at]);
}

fn toggle(s: &mut App, which: impl Which, kind: Fold) {
    if let Some(opened) = active_mut(s, which) {
        let i = fold_slot(kind);
        opened.folded_open[i] = !opened.folded_open[i];
    }
}

struct Control {
    key: String,
    row: Option<String>,
    viewport: &'static str,
}

enum FindingRow<'a> {
    Card(&'a Card, Option<&'a Outcome>),
    Fold(Fold),
}

impl FindingRow<'_> {
    fn place(&self, index: usize) -> String {
        match self {
            Self::Card(card, _) => findings::card_row_key(&card.key),
            Self::Fold(_) => findings::result_key(index),
        }
    }
}

fn finding_rows(panel: &Panel) -> Vec<FindingRow<'_>> {
    let mut rows: Vec<_> = panel
        .retained
        .iter()
        .map(|item| FindingRow::Card(&item.card, Some(&item.outcome)))
        .collect();
    if let Some(results) = panel.view.body.results() {
        rows.extend(results.rows.iter().map(|row| match row {
            Row::Card(card) => FindingRow::Card(card, panel.outcomes.get(&card.key)),
            Row::Fold(fold) => FindingRow::Fold(fold.kind),
        }));
    }
    rows
}

fn action_keys(action: &Action, key: &str) -> Vec<String> {
    match action {
        Action::Offered {
            disabled: false, ..
        } => vec![fix::offer_key(key)],
        Action::Steps { .. } => vec![fix::apply_key(key), fix::cancel_key(key)],
        Action::Waiting {
            cancel: Some(_), ..
        } => vec![fix::cancel_key(key)],
        _ => Vec::new(),
    }
}

fn tab(s: &App, opened: &Opened, tx: &mut Tx, narrow: bool, previous: bool) {
    let mut controls = Vec::new();
    let mut fixed = |key: &str| {
        controls.push(Control {
            key: key.into(),
            row: None,
            viewport: findings::VIEWPORT,
        })
    };
    if can_check(s) {
        fixed(CHECK);
    }
    fixed(CLOSE_BUTTON);
    if narrow {
        TABS.into_iter().for_each(fixed);
    }
    if !narrow || opened.tab == 0 {
        let panel = projection(s, opened);
        if matches!(&panel.view.body, Body::CantRun { notice, .. } if notice.command.is_some()) {
            controls.push(Control {
                key: findings::NOTICE_COPY.into(),
                row: None,
                viewport: findings::VIEWPORT,
            });
        }
        let mut back = panel.back.as_ref();
        for (i, row) in finding_rows(&panel).iter().enumerate() {
            if matches!(row, FindingRow::Fold(_)) && back.take().is_some() {
                controls.push(Control {
                    key: fix::BACK_KEY.into(),
                    row: Some(findings::BACK_ROW.into()),
                    viewport: findings::VIEWPORT,
                });
            }
            let mut push = |key| {
                controls.push(Control {
                    key,
                    row: Some(row.place(i)),
                    viewport: findings::VIEWPORT,
                })
            };
            match row {
                FindingRow::Card(card, Some(Outcome::Fixed { .. })) => {
                    let _ = card;
                }
                FindingRow::Card(card, _) => {
                    if let Some(action) = panel.action(&card.key) {
                        action_keys(action, &card.key)
                            .into_iter()
                            .for_each(&mut push);
                    }
                    for (j, step) in card.steps.iter().enumerate() {
                        if rules::command_copyable(step) {
                            push(findings::step_copy_key(i, j));
                        }
                    }
                    for (j, advice) in card.commands.iter().enumerate() {
                        if rules::command_copyable(&advice.command) {
                            push(findings::copy_key(i, j));
                        }
                    }
                }
                FindingRow::Fold(kind) => push(findings::fold_key(*kind).into()),
            }
        }
        if back.is_some() {
            controls.push(Control {
                key: fix::BACK_KEY.into(),
                row: Some(findings::BACK_ROW.into()),
                viewport: findings::VIEWPORT,
            });
        }
    }
    if !narrow || opened.tab == 1 {
        controls.extend(talk::stops(s, opened));
    }
    let len = controls.len();
    let at = controls.iter().position(|control| {
        Some(control.key.as_str()) == tx.focused() || tx.focus_within(&control.key)
    });
    let next = if previous {
        at.map_or(len - 1, |i| if i == 0 { len - 1 } else { i - 1 })
    } else {
        at.map_or(0, |i| (i + 1) % len)
    };
    let control = &controls[next];
    if let Some(row) = &control.row {
        tx.scroll_into_view_in(control.viewport, row.clone());
    }
    // The next control may be inside a row the list has yet to mount.
    crate::ui::focus_when_shown(tx, control.key.clone());
}

pub(super) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx, narrow: bool) -> bool {
    if talk::radio_key(s, ev, tx) {
        return true;
    }
    let Some(super::Dialog::Doctor(opened)) = &*s.windows.get(tx.window_key()).dialog else {
        return false;
    };
    if ev.key == Key::Tab
        && (ev.mods == Mods::default()
            || ev.mods
                == (Mods {
                    shift: true,
                    ..Mods::default()
                }))
    {
        tab(s, opened, tx, narrow, ev.mods.shift);
        return true;
    }
    let doctor_field = tx.focus_within(talk::MESSAGE) || tx.focus_within("doctor-talk-key");
    if doctor_field {
        if ev.key == Key::Escape && ev.mods == Mods::default() {
            crate::ui::focus(tx, SURFACE);
            return true;
        }
        return false;
    }
    if ev.mods != Mods::default() {
        return false;
    }
    if ev.key == Key::Escape {
        return !tx.key_repeat() && fix::escape(s, tx);
    }
    if narrow
        && TABS.contains(&tx.focused().unwrap_or(""))
        && matches!(ev.key, Key::Left | Key::Right)
    {
        let focused = usize::from(tx.focused() == Some(TABS[1]));
        pick_tab(s, tx, 1 - focused);
        return true;
    }
    if matches!(&ev.key, Key::Text(key) if key == "r") && !tx.focus_within("doctor-talk") {
        if !tx.key_repeat() {
            check_again(s, tx);
        }
        return true;
    }
    if narrow && opened.tab == 1 {
        return false;
    }
    if !matches!(ev.key, Key::Down | Key::Up | Key::Enter) {
        return false;
    }
    let panel = projection(s, opened);
    let rows = finding_rows(&panel);
    if tx.focus_within("doctor-talk") {
        return false;
    }
    match ev.key {
        Key::Down | Key::Up => {
            let next = rules::step(opened.cursor, rows.len(), ev.key == Key::Down);
            if let Some(next) = next {
                if opened.cursor != Some(next)
                    && let Some(opened) = active_mut(s, tx.window_key())
                {
                    opened.cursor = Some(next);
                }
                crate::ui::focus(tx, SURFACE);
                tx.scroll_into_view_in(findings::VIEWPORT, rows[next].place(next));
                true
            } else {
                false
            }
        }
        Key::Enter if !tx.key_repeat() => {
            let picked = if tx.focused() == Some(SURFACE) {
                opened.cursor.and_then(|i| rows.get(i))
            } else {
                rows.iter().find(|row| matches!(row, FindingRow::Card(card, _) if Some(findings::card_key(&card.key).as_str()) == tx.focused()))
            };
            match picked {
                Some(FindingRow::Fold(kind)) => toggle(s, tx.window_key(), *kind),
                Some(FindingRow::Card(card, outcome)) => {
                    let key = &card.key;
                    match panel.action(key) {
                        Some(Action::Offered {
                            disabled: false, ..
                        }) => fix::open(s, key, tx),
                        Some(Action::Steps { risky: Some(_), .. }) => {
                            let press = s.press_kind(&fix::apply_key(key), tx);
                            fix::down(s, key, fix::Input::Return, press, tx);
                        }
                        Some(Action::Steps { .. }) => fix::apply_press(s, key, tx),
                        Some(Action::Waiting {
                            cancel: Some(_), ..
                        }) => fix::cancel(s, tx),
                        _ if !matches!(outcome, Some(Outcome::Fixed { .. })) => {
                            if let Some(action) = card.commands.first()
                                && rules::command_copyable(&action.command)
                            {
                                crate::panes::document::copy_text(s, action.command.clone(), tx);
                            }
                        }
                        _ => {}
                    }
                }
                None => return false,
            }
            true
        }
        _ => false,
    }
}
