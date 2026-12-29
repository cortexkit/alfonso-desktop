//! The editor's preview of a persona's instructions: a pair of previews
//! that differ in one thing (an option's value or whether a tool is
//! available), or one preview of a named Fonso's own setup ([`pair`]);
//! the settings of what it renders against ([`settings`]); and the problem
//! a template has instead of instructions ([`error`]). The service renders
//! each preview with `persona.preview` ([`source`]); the rules of what is
//! asked for and set side by side are core's
//! (`alfonso_core::panes::persona_template::preview`), and which answers
//! may show is the editor opening's preview freshness.
//!
//! A preview only reads: it starts no chat, saves nothing and changes no
//! Fonso. Every press acts only on the dialog it was drawn for, over the
//! editor opening it was opened from: a press that reaches a preview or an
//! editor opened again since changes nothing.

mod error;
mod pair;
mod settings;
pub(crate) mod source;
#[cfg(test)]
tests_in! { persona: mod tests; }

use std::sync::atomic::{AtomicU64, Ordering};

use alfonso_core::panes::persona_authoring::{
    ComputerId, Dimension, OpeningToken, PreviewTicket, ShownPreview,
};
use alfonso_core::panes::persona_template::options::Options;
use alfonso_core::panes::persona_template::preview::{
    BLOCKED, NOT_CONNECTED, OUTDATED, Pair, Problem, Setup, flat_draft, inputs, problem, subjects,
    unknown_words,
};
use alfonso_core::panes::persona_template::vocabulary::Served;
use alfonso_core::wire::persona_authoring::OptionDef;
use alfonso_core::wire::persona_authoring::preview::{ContextKeys, Preview};
use rune::{Color, El, Key, Mods, TextStyle, Tx, row, text};

use super::persona_editor::{Opened as Editor, held_mut};
use super::{BODY_TAB, Dialog, Frame};
use crate::dialog::persona_save::source::give_installed;
use crate::icons;
use crate::panes::catalog::personas::HERE;
use crate::shown::Shown;
use crate::state::{App, InWindow, WindowId};
use crate::ui::scale::{RADIUS_CONTROL, S10};
use crate::ui::{REGULAR, icon};

/// The dialog as it is open: over which opening of the editor, what it
/// shows, and what the person set.
pub struct Opened {
    token: OpeningToken,
    /// This preview's own number among the previews opened this run, so a
    /// press drawn for an earlier preview over the same editor finds
    /// another number and changes nothing.
    serial: u64,
    /// "Preview Reviewer's instructions".
    title: String,
    view: View,
    /// There is nothing to edit or compare until this opening has received
    /// the sample that Agent Coordination actually rendered with.
    setup: Option<Setup>,
    /// What the pair compares and each side's value; `None` when there is
    /// nothing to compare, or against a named Fonso.
    pair: Option<Pair>,
    /// Why nothing was asked for, or why it can't come back, when so.
    said: Option<&'static str>,
    /// The context keys the last answer rendered against, for the tools
    /// Compare offers.
    keys: Option<ContextKeys>,
    /// What an outstanding or displayed preview was asked against. A reply
    /// names the base but does not tell us which installed version it used.
    issued: Option<Issued>,
}

#[derive(Clone, Copy)]
struct Issued {
    freshness: u64,
    generation: u64,
    catalog: Option<Catalog>,
}

/// Cheap comparison on a frame. Only a change calls for rebuilding the
/// selection. A catalog icon can change the cell but not the selection.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Catalog {
    version: u64,
    inventory: Option<u64>,
}

impl Catalog {
    fn current(s: &App) -> Self {
        Self {
            version: Shown::version(&s.data.cloud_catalog),
            inventory: crate::source::catalog_reads::persona_inventory(s),
        }
    }
}

/// What the dialog shows.
pub(in crate::dialog) enum View {
    /// The preview, alone or as a pair.
    Preview,
    /// Preview settings, with the setup being changed.
    Settings(Box<Setup>),
    /// A problem with the instructions, in place of a preview.
    Problem(Problem),
}

/// The count of previews this run of the app opened, so no two share a
/// number.
static PREVIEWS: AtomicU64 = AtomicU64::new(0);

impl Opened {
    fn new(token: OpeningToken, title: String) -> Self {
        Self {
            token,
            serial: PREVIEWS.fetch_add(1, Ordering::Relaxed) + 1,
            title,
            view: View::Preview,
            setup: None,
            pair: None,
            said: None,
            keys: None,
            issued: None,
        }
    }
}

pub(super) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    match &opened.view {
        View::Preview => pair::draw(s, opened),
        View::Settings(setup) => settings::draw(s, opened, setup),
        View::Problem(problem) => error::draw(s, opened, problem),
    }
}

/// The key of control `control` of preview `serial`.
fn key(serial: u64, control: &str) -> String {
    format!("persona-preview-{serial}-{control}")
}

// --- Opening and asking -------------------------------------------------------------

/// Opens the preview titled `title` over the editor of opening `token` in
/// window `window`, when that editor is on top, and asks for it. Closing it
/// gives the keyboard back to `back`.
pub(crate) fn open(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    title: String,
    back: String,
) {
    if editor_on_top(s, window, token).is_none() {
        return;
    }
    let opened = Opened::new(token, title);
    let serial = opened.serial;
    s.cover_with_reader(window, Dialog::PersonaPreview(Box::new(opened)), Some(back));
    ask(s, window, token, serial);
}

/// The pair a preview starts on: the first thing Compare offers, at its
/// first values.
fn first_pair(own: &[OptionDef], keys: Option<&ContextKeys>, setup: &Setup) -> Option<Pair> {
    if !setup.compares() {
        return None;
    }
    subjects(own, keys, &setup.sample)
        .into_iter()
        .find_map(|subject| Pair::first(subject, own))
}

/// The persona's own options, or none while they aren't known.
fn own(options: &Options) -> &[OptionDef] {
    options.own().unwrap_or_default()
}

/// Asks for preview `serial` over the editor of opening `token` as it is
/// set now: the pair when it has one, else one preview. Each change of
/// what is asked for moves the opening's preview freshness, so an answer
/// to an earlier ask never shows.
fn ask(s: &mut App, window: WindowId, token: OpeningToken, serial: u64) {
    let Some(opened) = dialog_mut(s, window, token, serial) else {
        return;
    };
    let setup = opened.setup.clone();
    let dimension = opened.pair.as_ref().map(Pair::dimension);
    let result = issue(s, window, token, serial, setup.as_ref(), dimension);
    if let Some(opened) = dialog_mut(s, window, token, serial) {
        opened.issued = result.ok();
        opened.said = result.err();
    }
}

/// A picker needs only the first answer. A comparison is requested only
/// by the Preview window, never as a side effect of opening a picker.
fn issue(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    serial: u64,
    setup: Option<&Setup>,
    dimension: Option<Dimension>,
) -> Result<Issued, &'static str> {
    give_installed(s, window, token);
    let editor = covered_editor_mut(s, window, token).ok_or(OUTDATED)?;
    // Only this computer's own connection carries a preview: the editor
    // opens on this computer's personas.
    let local = editor.opening.binding().computer == ComputerId::new(HERE);
    let asked = flat_draft(
        editor.draft(),
        &editor.lists,
        &editor.options,
        &editor.instructions.rules,
    )
    .map_err(|unknown| unknown_words(&unknown))
    .and_then(|draft| inputs(draft, editor.opening.installed(), setup).map_err(|_| BLOCKED));
    let tickets: Result<Vec<PreviewTicket>, &'static str> = asked.and_then(|inputs| {
        editor.opening.set_preview(Some(inputs));
        match dimension {
            Some(dimension) => editor
                .opening
                .issue_comparison(dimension)
                .map(|pair| vec![pair.left, pair.right])
                .map_err(|_| BLOCKED),
            None => editor
                .opening
                .issue_preview()
                .map(|ticket| vec![ticket])
                .map_err(|_| BLOCKED),
        }
    });
    let freshness = editor.opening.preview_freshness();
    let uses_catalog = editor
        .opening
        .preview_inputs()
        .is_some_and(|inputs| inputs.draft.selection_revision().is_some());
    let tickets = tickets.inspect_err(|_| editor.opening.set_preview(None))?;
    if !local
        || !tickets
            .into_iter()
            .all(|ticket| source::send(s, token, serial, ticket))
    {
        if let Some(editor) = covered_editor_mut(s, window, token) {
            editor.opening.cancel_preview();
        }
        return Err(NOT_CONNECTED);
    }
    Ok(Issued {
        freshness,
        generation: s.data.persona_list.generation,
        catalog: uses_catalog.then(|| Catalog::current(s)),
    })
}

/// One opening of a template control, independent of the editor's lifetime.
/// Reopening the same control while a reply is on the way starts a new read.
#[derive(Clone, Copy)]
pub(super) struct InputRead {
    pub(super) token: OpeningToken,
    pub(super) serial: u64,
    request: Result<Issued, &'static str>,
}

impl InputRead {
    pub(super) fn start(s: &mut App, window: WindowId, token: OpeningToken) -> Self {
        let serial = PREVIEWS.fetch_add(1, Ordering::Relaxed) + 1;
        let request = issue(s, window, token, serial, None, None);
        Self {
            token,
            serial,
            request,
        }
    }

    pub(super) fn problem(self) -> Option<&'static str> {
        self.request.err()
    }

    fn finish(
        self,
        s: &mut App,
        window: WindowId,
        ticket: &PreviewTicket,
        answer: Result<&[u8], &subc_client_rs::CallError>,
    ) -> Result<(), &'static str> {
        let issued = self.request?;
        if issued.catalog.is_some_and(|was| was != Catalog::current(s)) {
            give_installed(s, window, self.token);
        }
        let generation = s.data.persona_list.generation;
        let editor = covered_editor_mut(s, window, self.token).ok_or(OUTDATED)?;
        if generation != issued.generation || editor.opening.preview_freshness() != issued.freshness
        {
            editor.opening.cancel_preview();
            return Err(OUTDATED);
        }
        if editor.opening.preview_landed(ticket, answer)
            != alfonso_core::panes::persona_authoring::PreviewLanded::Shown
        {
            return Err(OUTDATED);
        }
        let served = editor
            .opening
            .shown_preview()
            .and_then(|shown| previews_of(shown).first().map(|p| Served::of(p)));
        editor.served = Some(served.ok_or("Couldn’t read the template inputs.")?);
        Ok(())
    }
}

/// Check both while the preview is on screen and before taking an answer.
/// The Catalog and the preview use separate queues, in either arrival order.
pub(crate) fn follow(s: &mut App, window: WindowId) -> bool {
    let Some(Dialog::PersonaPreview(opened)) = s.windows.get(window).dialog.as_ref() else {
        return false;
    };
    let Some(issued) = opened.issued else {
        return false;
    };
    let (token, serial) = (opened.token, opened.serial);
    let catalog = issued.catalog.map(|_| Catalog::current(s));
    if catalog != issued.catalog {
        give_installed(s, window, token);
    }
    let Some(editor) = editor_of(s, window, token) else {
        return false;
    };
    if issued.generation == s.data.persona_list.generation
        && issued.freshness == editor.opening.preview_freshness()
    {
        if catalog != issued.catalog
            && let Some(opened) = dialog_mut(s, window, token, serial)
        {
            opened.issued = Some(Issued { catalog, ..issued });
        }
        return false;
    }
    if let Some(editor) = covered_editor_mut(s, window, token) {
        editor.opening.set_preview(None);
        editor.served = None;
    }
    if let Some(opened) = dialog_mut(s, window, token, serial) {
        opened.keys = None;
        opened.issued = None;
        opened.said = Some(OUTDATED);
        if matches!(opened.view, View::Problem(_)) {
            opened.view = View::Preview;
        }
    }
    true
}

/// An answer to preview `serial` landed on the editor of opening `token`:
/// what it served is offered to Insert value and Insert condition, and a
/// problem with the instructions shows in place of the preview.
fn answered(s: &mut App, window: WindowId, token: OpeningToken, serial: u64) {
    let Some(editor) = covered_editor_mut(s, window, token) else {
        return;
    };
    let Some(shown) = editor.opening.shown_preview() else {
        return;
    };
    let previews = previews_of(shown);
    let found = previews
        .iter()
        .find(|preview| !preview.diagnostics().is_empty())
        .and_then(|preview| {
            problem(
                preview.diagnostics(),
                editor.instructions.rules.text().unwrap_or_default(),
            )
        });
    let served = previews.first().map(|preview| Served::of(preview));
    // Only the first single preview can supply a default. In particular a
    // named Fonso's own setup must never become the comparison sample.
    let initial = previews.first().and_then(|preview| {
        let setup = Setup::from_sample(preview.default_context()?.clone());
        let pair = first_pair(own(&editor.options), Some(preview.context_keys()), &setup);
        Some((setup, pair))
    });
    let keys = previews
        .first()
        .map(|preview| preview.context_keys().clone());
    if let Some(served) = served
        && editor.served.as_ref() != Some(&served)
    {
        editor.served = Some(served);
    }
    let Some(opened) = dialog_mut(s, window, token, serial) else {
        return;
    };
    if keys.is_some() && opened.keys != keys {
        opened.keys = keys;
    }
    // Settings owns an unapplied draft. Back can show a problem with the
    // previous setup; Preview instead asks for the edited setup.
    if let Some(found) = found
        && matches!(opened.view, View::Preview)
    {
        opened.view = View::Problem(found);
    } else if let Some((setup, pair)) = initial
        && opened.setup.is_none()
    {
        opened.setup = Some(setup);
        opened.pair = pair;
        if opened.pair.is_some() {
            ask(s, window, token, serial);
        }
    }
}

/// The previews `shown` holds, left before right.
fn previews_of(shown: &ShownPreview) -> Vec<&Preview> {
    match shown {
        ShownPreview::Single(read) => read.as_ref().as_ref().ok().into_iter().collect(),
        ShownPreview::Pair(pair) => [pair.left(), pair.right()]
            .into_iter()
            .filter_map(|side| side.as_ref().ok())
            .collect(),
    }
}

// --- Finding the dialog and the editor ---------------------------------------------

/// Preview `serial` over opening `token`, when it is the dialog on top of
/// window `window`.
fn dialog_mut(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    serial: u64,
) -> Option<&mut Opened> {
    match s.windows.get_mut(window).dialog.as_mut() {
        Some(Dialog::PersonaPreview(opened))
            if opened.token == token && opened.serial == serial =>
        {
            Some(opened)
        }
        _ => None,
    }
}

/// The editor of opening `token` when it is on top of window `window`.
fn editor_on_top(s: &App, window: WindowId, token: OpeningToken) -> Option<&Editor> {
    match s.windows.get(window).dialog.as_ref() {
        Some(Dialog::PersonaEditor(opened)) if opened.token() == token => Some(opened),
        _ => None,
    }
}

/// The editor of opening `token` in window `window`, on top or under the
/// preview.
fn editor_of(s: &App, window: WindowId, token: OpeningToken) -> Option<&Editor> {
    let held = s.windows.get(window);
    held.dialog
        .as_ref()
        .into_iter()
        .chain(held.covered_dialogs.iter().map(|(dialog, _)| dialog))
        .find_map(|dialog| match dialog {
            Dialog::PersonaEditor(opened) if opened.token() == token => Some(&**opened),
            _ => None,
        })
}

/// The editor of opening `token` under the dialog in window `s`.
fn editor_under<'a>(s: &'a InWindow, token: OpeningToken) -> Option<&'a Editor> {
    s.window()
        .covered_dialogs
        .iter()
        .rev()
        .find_map(|(dialog, _)| match dialog {
            Dialog::PersonaEditor(opened) if opened.token() == token => Some(&**opened),
            _ => None,
        })
}

/// The editor of opening `token` in window `window`, under the preview.
fn covered_editor_mut(s: &mut App, window: WindowId, token: OpeningToken) -> Option<&mut Editor> {
    held_mut(s, window, token)
}

// --- Shared by the views ------------------------------------------------------------

/// The dialog's words.
const WORDS_SIZE: f32 = 13.;
const BODY: TextStyle = TextStyle::new(WORDS_SIZE, REGULAR).lh(17.);
/// A picker's height and its chevron.
const FIELD_HEIGHT: f32 = 31.;
const CHEVRON: f32 = 13.;
/// The widest a foot button may draw.
const BUTTON_MAX: f32 = 240.;

fn words(words: impl Into<String>, style: TextStyle, color: Color) -> El {
    text(words.into()).font(style).color(color)
}

/// A picker: what is picked and a chevron, with the key `anchor`. A press,
/// or Return or Space while it holds the keyboard, opens its menu with
/// `opens`.
fn picker(
    s: &InWindow,
    anchor: String,
    label: &str,
    shown: &str,
    opens: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> El {
    let p = &s.palette;
    let menu_open = s
        .window()
        .menu
        .as_ref()
        .is_some_and(|menu| menu.anchored_to(&anchor));
    let on_key = opens.clone();
    crate::menu::trigger(
        row()
            .h(FIELD_HEIGHT)
            .center_y()
            .px(S10)
            .radius(RADIUS_CONTROL)
            .fill(p.raised)
            .border(1., p.control_rule)
            .border_layout()
            .key(anchor)
            .role("button")
            .label(format!("{label}, {shown}"))
            .focusable(true)
            .tab_index(BODY_TAB)
            .cursor(rune::Cursor::Pointer)
            .focus_visible_within_ring(2., 0., p.control_ring)
            .justify_between()
            .gap(S10)
            .child(
                words(shown, BODY, p.ink)
                    .min_w(0.)
                    .shrink()
                    .truncate()
                    .a11y_hidden(),
            )
            .child(icon(&icons::CHEVRON_DOWN, CHEVRON, p.ink_3).a11y_hidden())
            .on_press(move |s: &mut App, tx: &mut Tx| opens(s, tx))
            .on_key(move |s: &mut App, ev, tx| {
                let opening = matches!(&ev.key, Key::Enter)
                    || matches!(&ev.key, Key::Text(typed) if typed == " ");
                if !opening || ev.mods != Mods::default() {
                    return false;
                }
                if !tx.key_repeat() {
                    on_key(s, tx);
                }
                true
            }),
        menu_open,
    )
}

/// One item of a picker's menu: its words, whether it is the one picked,
/// and what picking it does.
type MenuItem = (String, bool, Box<dyn Fn(&mut App)>);

/// Shows a menu anchored at `anchor`, spoken as `label`, with `items`.
fn show_menu(s: &mut App, tx: &mut Tx, anchor: String, label: &'static str, items: Vec<MenuItem>) {
    if items.is_empty() {
        return;
    }
    let checked = items.iter().position(|(_, checked, _)| *checked);
    let items = items
        .into_iter()
        .map(|(words, _, act)| {
            crate::menu::Item::action(words, move |s: &mut App, _: &mut Tx| act(s))
        })
        .collect::<Vec<_>>();
    crate::menu::Opened::new(anchor, label, items)
        .checked(checked)
        .highlight_checked()
        .align_start()
        .show(s, tx);
}

// --- Sample states ---

pub(crate) use source::{context_scene, preview_scene, template_error_scene, tool_preview_scene};

// --- Presses as they would arrive from what was drawn, for tests -------------------

#[cfg(test)]
impl Opened {
    pub(super) fn serial(&self) -> u64 {
        self.serial
    }

    pub(super) fn view(&self) -> &View {
        &self.view
    }

    pub(super) fn pair(&self) -> Option<&Pair> {
        self.pair.as_ref()
    }

    pub(super) fn said(&self) -> Option<&'static str> {
        self.said
    }

    pub(super) fn setup(&self) -> &Setup {
        self.setup.as_ref().expect("sample received")
    }
}
