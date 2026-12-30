//! Drawing an install card's Connect rows: the service's logo, or a tile
//! with its first letter where the app has none, its name with, for a generic MCP server, its
//! whole address and then what it needs or what it is connected with under
//! it, and at the row's end a button, a waiting line
//! or "Connected". Under a row stands the step the row opened: its key
//! form, the voice-and-media question before a single key, or the
//! Sign-ins & keys place's own sign-in step for a pasted code or a single
//! key.

use alfonso_core::connect::{self, End, Need, Row};
use alfonso_core::panes::catalog::review::after_install::Step;
use alfonso_core::sign_ins::add_permission::Phase;
use alfonso_core::sign_ins::state::{Close, PanelPhase};
use alfonso_core::sign_ins::words;
use alfonso_core::wire::login::Mode;
use alfonso_core::wire::login::create::GOOGLE_WORKSPACE;
use rune::{El, Key, Mods, TextStyle, Tx, col, text};

use super::super::add::media_switch;
use super::super::flow_key;
use super::super::key_form as key_link;
use super::super::list;
use super::super::session::{self, Face};
use super::{CARD_PANE, KeyForm, Value, need_key};
use crate::dialog::Dialog;
use crate::icons;
use crate::panes::ask_dialog::approval_view::{self as sheet_view, INSET, SMALL, sections};
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{Size, Weight};
use crate::ui::scale::{CLEAR, GROUP_BELOW, REVIEW_CARD_INSET, S2, S4, S6, S8, S10, S12};
use crate::ui::{SEMIBOLD, icon};

/// How far the step under a row stands in: past the row's tile and the
/// room beside it, so the step lines up with the row's name.
pub(super) const STEP_INSET: f32 = 40.;

/// The section, keyed so tests and scenes find it.
pub(crate) const SECTION: &str = "connect-section";
/// The note under its rows.
pub(crate) const NOTE: &str = "connect-note";
/// The test ids of a row's tile: with the service's logo, or with a letter.
pub(crate) const LOGO_TEST: &str = "connect-logo";
pub(crate) const LETTER_TEST: &str = "connect-letter";
/// A row's tile, its corner, and a logo drawn inside it.
const TILE: f32 = 28.;
const TILE_CORNER: f32 = 7.;
const MARK: f32 = 18.;

/// Whose key form, or voice-and-media step before a single key, is drawn.
/// Both look and work alike; each acts only on its own form and writes.
#[derive(Clone)]
pub(in crate::panes::sign_ins) enum Of {
    /// The one under an install card's row, by its need.
    Card(Need),
    /// The one that adds a key an automation waits for, in its details in
    /// Flows, by the form's number.
    Flow(u64),
}

/// How a key form stands with the vault.
struct Standing {
    /// Its write's answer was lost, so its button tries again.
    lost: bool,
    /// Its button can be pressed.
    sends: bool,
    /// What went wrong, in the words to show.
    problem: Option<String>,
    /// Why the name typed can't be used.
    name_problem: Option<String>,
    /// Why a name is wanted, while the one typed can be used.
    name_caption: Option<String>,
    /// The answer about voice and media was sent and can't change.
    media_answered: bool,
    /// The words of the button that leaves it.
    leave: &'static str,
    /// Another sign-in is open, so its button can't be pressed yet.
    waits: bool,
}

impl Of {
    fn part(&self, part: &str) -> String {
        match self {
            Self::Card(need) => format!("connect-{}-{part}", need_key(need)),
            Self::Flow(opening) => format!("connect-flow-{opening}-{part}"),
        }
    }

    pub(in crate::panes::sign_ins) fn field_key(&self, at: usize) -> String {
        self.part(&format!("field-{at}"))
    }

    pub(in crate::panes::sign_ins) fn label_key(&self) -> String {
        self.part("label")
    }

    pub(in crate::panes::sign_ins) fn add_key(&self) -> String {
        self.part("add")
    }

    pub(in crate::panes::sign_ins) fn cancel_key(&self) -> String {
        self.part("cancel")
    }

    pub(in crate::panes::sign_ins) fn media_key(&self) -> String {
        self.part("media")
    }

    pub(in crate::panes::sign_ins) fn continue_key(&self) -> String {
        self.part("continue")
    }

    /// How far the form stands in. The details in Flows have no tile for it
    /// to line up past.
    fn inset(&self) -> f32 {
        match self {
            Self::Card(_) => STEP_INSET,
            Self::Flow(_) => 0.,
        }
    }

    /// A text field of the form, at `tab` in its dialog's Tab order; a pane
    /// has none. A dialog closes on Esc wherever in it the keyboard is, and
    /// in Flows the form itself does.
    fn typed(&self, field: El, tab: Option<i32>) -> El {
        let field = match tab {
            Some(tab) => field.tab_index(tab),
            None => field,
        };
        match self {
            Self::Card(_) => field,
            Self::Flow(opening) => {
                let opening = *opening;
                field.on_input_key(move |s: &mut App, event, tx| {
                    flow_key::form_escape(s, opening, event, tx)
                })
            }
        }
    }

    /// Whether the vault takes this form's press now: no other place holds
    /// the one sign-in or new key it takes at a time.
    fn free(&self, s: &App) -> bool {
        let vault = &s.panes.sign_ins.vault;
        match self {
            Self::Card(need) => !vault.another_open(need),
            Self::Flow(opening) => vault.flow_key_may_send(*opening),
        }
    }

    /// Whether another sign-in is what keeps this form from sending.
    fn waits(&self, s: &App) -> bool {
        let vault = &s.panes.sign_ins.vault;
        match self {
            Self::Card(need) => vault.another_open(need),
            Self::Flow(_) => vault.sign_in_open(),
        }
    }

    fn standing(&self, s: &App, form: &KeyForm) -> Standing {
        let vault = &s.panes.sign_ins.vault;
        match self {
            Self::Card(need) => {
                let creation = vault.creation().filter(|creation| {
                    creation.connect() == Some((need.provider.as_str(), need.connect_ref.as_str()))
                });
                let sending = creation.is_some_and(|creation| creation.sending());
                let lost = creation.is_some_and(|creation| creation.lost());
                Standing {
                    lost,
                    sends: ((form.complete() && !sending) || lost) && self.free(s),
                    problem: creation
                        .and_then(|creation| creation.problem())
                        .map(str::to_owned),
                    name_problem: None,
                    name_caption: None,
                    media_answered: false,
                    leave: connect::CANCEL,
                    waits: self.waits(s),
                }
            }
            Self::Flow(opening) => {
                let held = vault.flow_key().filter(|held| held.opening() == *opening);
                Standing {
                    lost: held.is_some_and(|held| held.retry_label().is_some()),
                    sends: flow_key::can_add(s, *opening),
                    problem: held.and_then(|held| held.problem()).map(str::to_owned),
                    name_problem: held
                        .and_then(|held| held.name_problem(&form.label.text))
                        .map(|words| words.into_owned()),
                    name_caption: held.and_then(|held| held.name_caption()),
                    media_answered: flow_key::media_answered(s, *opening),
                    leave: held.map_or(connect::CANCEL, |held| held.leave_label()),
                    waits: self.waits(s),
                }
            }
        }
    }

    fn text_edit<'a>(&self, s: &'a mut App, at: usize) -> Option<&'a mut rune::TextEdit> {
        match self {
            Self::Card(need) => text_edit(s, need, at),
            Self::Flow(opening) => flow_key::text_edit(s, *opening, at),
        }
    }

    fn label_edit<'a>(&self, s: &'a mut App) -> Option<&'a mut rune::TextEdit> {
        match self {
            Self::Card(need) => label_edit(s, need),
            Self::Flow(opening) => flow_key::label_edit(s, *opening),
        }
    }

    fn choose_file(&self, s: &mut App, at: usize, tx: &mut Tx) {
        match self {
            Self::Card(need) => super::choose_file(s, need, at, tx),
            Self::Flow(opening) => flow_key::choose_file(s, *opening, at, tx),
        }
    }

    fn toggle_form(&self, s: &mut App) {
        match self {
            Self::Card(need) => super::toggle_form(s, need),
            Self::Flow(opening) => flow_key::toggle_media(s, *opening),
        }
    }

    fn toggle_step(&self, s: &mut App) {
        match self {
            Self::Card(need) => super::toggle_step(s, need),
            Self::Flow(opening) => flow_key::toggle_media(s, *opening),
        }
    }

    fn close_form(&self, s: &mut App, tx: &mut Tx) {
        match self {
            Self::Card(need) => super::close_form(s, need, tx),
            Self::Flow(opening) => flow_key::dismiss(s, *opening, Close::Panel, tx),
        }
    }

    fn close_step(&self, s: &mut App, tx: &mut Tx) {
        match self {
            Self::Card(need) => super::close_step(s, need, tx),
            Self::Flow(opening) => flow_key::dismiss(s, *opening, Close::Panel, tx),
        }
    }

    fn continue_step(&self, s: &mut App, tx: &mut Tx) {
        match self {
            Self::Card(need) => super::continue_step(s, need, tx),
            Self::Flow(opening) => flow_key::proceed(s, *opening, tx),
        }
    }

    fn add(&self, s: &mut App, tx: &mut Tx) {
        match self {
            Self::Card(need) => super::add_key(s, need, tx),
            Self::Flow(opening) => flow_key::create(s, *opening, tx),
        }
    }

    fn retry(&self, s: &mut App, tx: &mut Tx) {
        match self {
            Self::Card(need) => super::retry_key(s, need, tx),
            Self::Flow(opening) => flow_key::retry(s, *opening, tx),
        }
    }

    /// The page where the key's provider makes it and the provider's name.
    fn key_page(&self, s: &App) -> Option<(String, String)> {
        match self {
            Self::Card(need) => s
                .panes
                .sign_ins
                .connect
                .key_page(&need.provider)
                .map(|(url, name)| (url.to_owned(), name.to_owned())),
            Self::Flow(opening) => {
                let vault = &s.panes.sign_ins.vault;
                let form = vault.flow_key().filter(|form| form.opening() == *opening)?;
                Some((
                    vault.flow_key_url(form.provider())?.to_owned(),
                    form.service().to_owned(),
                ))
            }
        }
    }

    /// The key of the link on the first field's label line, while that link
    /// is drawn. `form_stops` walks the same keys so Tab finds it too.
    pub(in crate::panes::sign_ins) fn first_link_key(&self, s: &App) -> Option<String> {
        self.key_page(s)?;
        Some(key_link::link_key(&self.field_key(0)))
    }

    /// The link on the first field's label line, at `tab` in a dialog's Tab
    /// order, after the first field.
    fn first_link(&self, s: &InWindow, tab: Option<i32>) -> Option<El> {
        let (url, name) = self.key_page(s)?;
        let for_check = url.clone();
        let of = self.clone();
        key_link::link(
            s,
            key_link::link_key(&self.field_key(0)),
            Some(&url),
            &name,
            tab,
            move |s: &App| of.key_page(s).is_some_and(|(now, _)| now == for_check),
        )
    }
}

pub(super) fn row_key(need: &Need) -> String {
    format!("connect-{}-row", need_key(need))
}

/// The line under a row, or in what it opened, while another sign-in is open.
pub(super) fn waits_key(need: &Need) -> String {
    Of::Card(need.clone()).part("waits")
}

pub(super) fn field_key(need: &Need, at: usize) -> String {
    Of::Card(need.clone()).field_key(at)
}

pub(super) fn add_key(need: &Need) -> String {
    Of::Card(need.clone()).add_key()
}

/// The voice-and-media switch on a row's step or key form.
pub(super) fn media_key(need: &Need) -> String {
    Of::Card(need.clone()).media_key()
}

pub(super) fn continue_key(need: &Need) -> String {
    Of::Card(need.clone()).continue_key()
}

/// A button at `tab` in its dialog's Tab order. In a dialog Return belongs
/// to the dialog's main command; in a pane, which has none, it presses the
/// button that has the keyboard.
fn button(button: El, tab: Option<i32>) -> El {
    match tab {
        Some(tab) => button.tab_index(tab),
        None => button.press_on_return(),
    }
}

/// Whether a key form or a voice-and-media step is open under `need`'s row,
/// whose own buttons then stand in for the row's.
fn opened(s: &App, need: &Need) -> bool {
    let connect = &s.panes.sign_ins.connect;
    connect.forms.iter().any(|(open, _)| open == need)
        || connect.steps.iter().any(|(open, _)| open == need)
}

/// Whether any of `needs`' rows offers a button now, so the dialog's foot
/// names Tab for reaching it.
pub(crate) fn hint_offered(s: &App, window: WindowId, needs: &[Need]) -> bool {
    super::rows(s, window, needs).rows.iter().any(|row| {
        matches!(row.end, End::SignIn | End::AddKey { .. })
            && !opened(s, &row.need)
            && !s.panes.sign_ins.vault.another_open(&row.need)
    })
}

/// Whether `row`'s own button waits for another sign-in to end. An open form
/// or step under the row, and the accounts it offers, say so themselves.
fn waits(s: &InWindow, row: &Row) -> bool {
    let offers = match row.end {
        End::SignIn | End::AddKey { .. } => !opened(s, &row.need),
        _ => super::after_install::step(s, s.id(), &row.need)
            .is_some_and(|step| !step.ask.picks && step.phase.offers(&step.ask)),
    };
    offers && s.panes.sign_ins.vault.another_open(&row.need)
}

/// The line that says another sign-in is open, keyed `key`.
pub(in crate::panes::sign_ins) fn another_open(s: &App, key: String) -> El {
    sheet_view::words(s, words::ANOTHER_OPEN, SMALL, s.palette.ink_2)
        .key(key)
        .role("status")
}

/// How a Connect section stands: as on an approval card, or inside a
/// Catalog review, whose cards keep the review's own inset and spacing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Look {
    Card,
    Review,
}

impl Look {
    /// How far the rows stand in from the card's edges.
    fn inset(self) -> f32 {
        match self {
            Self::Card => INSET,
            Self::Review => REVIEW_CARD_INSET,
        }
    }

    /// The room between the caption and the card, and between the card and
    /// the lines under it.
    fn caption_gap(self) -> f32 {
        match self {
            Self::Card => CLEAR,
            Self::Review => GROUP_BELOW,
        }
    }

    fn note_gap(self) -> f32 {
        match self {
            Self::Card => S6,
            Self::Review => GROUP_BELOW,
        }
    }

    /// The room between a row's name and the line under it.
    fn name_gap(self) -> f32 {
        match self {
            Self::Card => NAME_GAP_CARD,
            Self::Review => S2,
        }
    }
}

/// The room between a row's name and the line under it on an approval card.
const NAME_GAP_CARD: f32 = 1.;

/// The "Connect what it needs" section for a card's `needs`. Its controls
/// take `tab` as their place in the dialog's Tab order; `look` says whose
/// card it stands in.
pub(crate) fn section(s: &InWindow, needs: &[Need], tab: i32, look: Look) -> El {
    noted_section(s, needs, tab, look, true)
}

/// [`section`], where `note` says whether [`connect::NOTE`] may end it, as
/// it does while a row still waits to be connected. A section with nothing
/// under its caption yet draws no caption.
pub(crate) fn noted_section(s: &InWindow, needs: &[Need], tab: i32, look: Look, note: bool) -> El {
    let p = &s.palette;
    let shown = super::rows(s, s.id(), needs);
    let note = note && shown.note();
    if shown.rows.is_empty() && !shown.unchecked {
        return col().key(SECTION).w_full().min_w(0.);
    }
    let mut list = col().key("connect-rows").w_full().min_w(0.);
    for (at, row) in shown.rows.iter().enumerate() {
        let item = col()
            .key(row_key(&row.need))
            .w_full()
            .min_w(0.)
            .child(line(s, row, tab, look))
            .children(under(s, row, tab));
        let item = if look == Look::Review {
            item.test_id(sheet_view::CONTENT_TEST)
        } else {
            item
        };
        list = list.child(if at == 0 {
            item
        } else {
            sections::divide(item, p)
        });
    }
    let body = col()
        .w_full()
        .min_w(0.)
        .gap(look.note_gap())
        .children(
            (!shown.rows.is_empty())
                .then(|| sheet_view::panel(p).px(look.inset()).py(S4).child(list)),
        )
        .children(shown.unchecked.then(|| {
            sheet_view::words(s, connect::UNCHECKED, SMALL, p.ink_2)
                .px(S4)
                .key("connect-unchecked")
                .role("status")
        }))
        .children(note.then(|| {
            sheet_view::words(s, connect::NOTE, SMALL, p.ink_3)
                .px(S4)
                .key(NOTE)
        }));
    col()
        .key(SECTION)
        .w_full()
        .min_w(0.)
        // The caption keeps clear of the panel's edge under it.
        .gap(look.caption_gap())
        .child(sheet_view::caption(s, connect::CAPTION))
        .child(body)
}

/// The section a look-only picture draws from `rows` it supplies, standing
/// in for what the vault would say is connected: the caption and rows an
/// approval card's section draws, with no note and nothing under a row. A
/// row's button acts only on a need the window's own card shows, which a
/// picture's rows never are, so a press opens and sends nothing.
#[cfg(test)]
pub(crate) fn pictured_section(s: &InWindow, rows: &[Row], tab: i32) -> El {
    let p = &s.palette;
    let look = Look::Card;
    let mut list = col().key("connect-rows").w_full().min_w(0.);
    for (at, row) in rows.iter().enumerate() {
        let item = col()
            .key(row_key(&row.need))
            .w_full()
            .min_w(0.)
            .child(line(s, row, tab, look));
        list = list.child(if at == 0 {
            item
        } else {
            sections::divide(item, p)
        });
    }
    col()
        .key(SECTION)
        .w_full()
        .min_w(0.)
        .gap(look.caption_gap())
        .child(sheet_view::caption(s, connect::CAPTION))
        .child(sheet_view::panel(p).px(look.inset()).py(S4).child(list))
}

/// The section a look-only picture of a paired computer's card draws in
/// place of rows: one sentence for each key to add on that computer, stacked
/// as the section's own lines are. Nothing in it can be pressed.
#[cfg(test)]
pub(crate) fn elsewhere_section(s: &InWindow, lines: &[String]) -> El {
    let p = &s.palette;
    let look = Look::Card;
    col()
        .key(SECTION)
        .w_full()
        .min_w(0.)
        .gap(look.caption_gap())
        .child(sheet_view::caption(s, connect::CAPTION))
        .child(
            col()
                .key("connect-elsewhere")
                .w_full()
                .min_w(0.)
                .gap(look.note_gap())
                .children(
                    lines
                        .iter()
                        .map(|line| sheet_view::words(s, line, crate::ui::scale::BODY, p.ink)),
                ),
        )
}

/// What stands for a row's service: its logo wherever the app has one, else
/// its first letter. The Catalog's picture of the service's own plugin comes
/// first, then the logos built into the app.
fn tile(s: &InWindow, row: &Row) -> El {
    let p = &s.palette;
    if let Some(image) = catalog_picture(s, &row.need) {
        return crate::panes::catalog::mark::logo(p, image, TILE, TILE_CORNER).test_id(LOGO_TEST);
    }
    let tile = rune::row()
        .size(TILE, TILE)
        .shrink_by(0.)
        .radius(TILE_CORNER)
        .center()
        .fill(p.sheet_2)
        .border(1., p.rule)
        .border_layout()
        .a11y_hidden();
    // By this id a list of models means Gemini, whose star it shows. Here the
    // person signs in to their Google account.
    let glyph = match row.need.provider.as_str() {
        "google" => Some(&crate::panes::computers::desktop::GOOGLE),
        id => crate::service_marks::mark(id),
    };
    match glyph {
        Some(glyph) => tile.child(icon(glyph, MARK, p.ink)).test_id(LOGO_TEST),
        None => tile
            .child(
                text(row.initial.clone())
                    .font(TextStyle::new(13., SEMIBOLD))
                    .color(p.ink_2),
            )
            .test_id(LETTER_TEST),
    }
}

/// The Catalog's picture of the plugin for `need`'s service: the plugin the
/// review shown needs it for, or CortexKit's own for that provider. One
/// Google sign-in serves many plugins, each with the picture of one Google
/// app, so none of them stands for it. Plugins with different pictures
/// that share a sign-in don't either.
fn catalog_picture<'a>(s: &'a InWindow, need: &Need) -> Option<&'a rune::Image> {
    use crate::panes::catalog::mark;
    if need.provider == GOOGLE_WORKSPACE {
        return None;
    }
    let reviewed = match &*s.windows.get(s.id()).dialog {
        Some(Dialog::CatalogReview(opened)) => opened
            .dialog
            .reviewed()
            .map(|shown| connect::service_plugins(shown.review(), need)),
        _ => None,
    };
    let mut digests = reviewed
        .unwrap_or_default()
        .into_iter()
        .map(|package| mark::listed_digest(s, package));
    let digest = match digests.next() {
        Some(first) => first.filter(|_| digests.all(|other| other == first)),
        None => mark::listed_digest(s, &connect::provider_plugin(&need.provider)?),
    }?;
    mark::picture(s, digest)
}

/// One row: the tile, the name over a generic MCP server's whole address
/// and the row's line, and what stands at its end.
fn line(s: &InWindow, row: &Row, tab: i32, look: Look) -> El {
    let p = &s.palette;
    let aside = still_to_allow(s, row);
    let words = col()
        .grow(1.)
        .shrink()
        .min_w(0.)
        .gap(look.name_gap())
        .child(
            sheet_view::words(s, &row.name, TextStyle::new(13., SEMIBOLD).lh(18.), p.ink)
                .truncate()
                .min_w(0.)
                .shrink(),
        )
        .children(
            // The address wraps rather than shortens: two addresses on one
            // server may differ only at their very end.
            row.address
                .as_deref()
                .map(|address| sheet_view::words(s, address, SMALL, p.ink_2)),
        )
        .children(
            row.line
                .as_deref()
                .map(|line| sheet_view::words(s, line, SMALL, p.ink_3)),
        )
        .children(
            aside
                .as_deref()
                .map(|aside| sheet_view::words(s, aside, SMALL, p.ink_3)),
        )
        .children(waits(s, row).then(|| another_open(s, waits_key(&row.need))));
    rune::row()
        .w_full()
        .min_w(0.)
        .min_h(52.)
        .py(S8)
        .gap(S12)
        .center_y()
        .role("group")
        .label(spoken(row, aside.as_deref()))
        .child(tile(s, row))
        .child(words)
        .children(end(s, row, tab))
}

/// What a screen reader says for a row: its name, a server's address, its
/// line and what stands under that.
fn spoken(row: &Row, aside: Option<&str>) -> String {
    let named = match &row.address {
        Some(address) => format!("{}, {address}", row.name),
        None => row.name.clone(),
    };
    let said = match &row.line {
        Some(line) => format!("{named}: {line}"),
        None => named,
    };
    match aside {
        Some(aside) => format!("{said}. {aside}"),
        None => said,
    }
}

/// The line a signed-in row of a Catalog review adds: that the account may
/// still need to allow what a plugin's update newly asks for, or, once a
/// saved account took those permissions from the row, which one. Only a
/// row the vault says is connected says it, only under a review, and not
/// while the row offers its saved accounts in its place; being signed in
/// never says what the account granted.
///
/// After an installation it says instead that the plugin needs permissions
/// the saved sign-in may lack, or that they were just added.
fn still_to_allow(s: &InWindow, row: &Row) -> Option<String> {
    if let Some(Step { line, phase, .. }) = super::after_install::step(s, s.id(), &row.need) {
        return match phase {
            // The row's own line says these already.
            Phase::Running(_) => None,
            Phase::Asks | Phase::Failed(_) | Phase::Question => Some(line),
            Phase::Added(_) | Phase::SignedIn(_) | Phase::StillMissing(_) => {
                phase.line().map(str::to_owned)
            }
        };
    }
    if !matches!(row.end, End::Connected) || super::rescope::offer(s, s.id(), row).is_some() {
        return None;
    }
    if let Some(added) = super::rescope::added(s, row) {
        return Some(added);
    }
    match &*s.windows.get(s.id()).dialog {
        Some(Dialog::CatalogReview(opened)) => opened.dialog.reviewed().and_then(|shown| {
            alfonso_core::panes::catalog::review::present::still_to_allow(
                shown.assessment(),
                &row.need,
            )
        }),
        _ => None,
    }
}

/// What stands at the end of a connected row: its mark and "Connected".
/// A Catalog review whose every need is connected shows it at the end of
/// the card row that names the same address instead.
pub(crate) fn connected(s: &App) -> El {
    let p = &s.palette;
    rune::row()
        .gap(S6)
        .center_y()
        .child(icon(&icons::CIRCLE_CHECK, 15., p.ok).a11y_hidden())
        .child(sheet_view::words(s, connect::CONNECTED, SMALL, p.ok).nowrap())
}

fn end(s: &InWindow, row: &Row, tab: i32) -> Option<El> {
    let p = &s.palette;
    let form_open = opened(s, &row.need);
    match &row.end {
        End::Connected => match super::after_install::step(s, s.id(), &row.need) {
            // The question about another account comes first.
            Some(step) if step.phase == Phase::Question => None,
            Some(step) => super::after_install::part(s, row, &step, tab)
                .button
                .or_else(|| Some(connected(s))),
            None => Some(connected(s)),
        },
        End::Waiting => Some(sheet_view::words(s, connect::WAITING, SMALL, p.ink_3).nowrap()),
        End::Nothing => None,
        // While its form is open, the form's own buttons stand in for it.
        End::AddKey { .. } | End::SignIn if form_open => None,
        End::AddKey { .. } | End::SignIn => {
            let words = if matches!(row.end, End::SignIn) {
                connect::SIGN_IN
            } else {
                connect::ADD_KEY
            };
            let enabled = !s.panes.sign_ins.vault.another_open(&row.need);
            if !enabled {
                sheet_view::spoken::line(words);
            }
            let need = row.need.clone();
            let pressed_end = row.end.clone();
            Some(
                list::command(
                    s,
                    words,
                    Weight::Plain,
                    Size::Compact,
                    // The vault takes one sign-in or new key at a time.
                    enabled,
                    move |s: &mut App, tx: &mut rune::Tx| {
                        super::pressed(s, &need, &pressed_end, tx)
                    },
                )
                // Return presses the focused button as Space does. A plain
                // button otherwise passes Return on to the window's default,
                // so the row would ignore it; a held Return presses it once.
                .press_on_return()
                .key(super::button_key(&row.need))
                .tab_index(tab),
            )
        }
    }
}

/// What stands under a row: its open key form or voice-and-media step, the
/// saved accounts a connected row offers for a plugin update's new
/// permissions, or the Sign-ins & keys sign-in step when that step asks for
/// something typed here (a pasted code, or a single key).
fn under(s: &InWindow, row: &Row, tab: i32) -> Option<El> {
    // The question about another account comes before the accounts it is
    // about: they are offered again once it is answered.
    if asks_about_account(s, &row.need) {
        return Some(step(session_for(s, &row.need)?));
    }
    if let Some(offer) = super::rescope::offer(s, s.id(), row) {
        let need = row.need.clone();
        return Some(super::rescope::picker(
            s,
            &need.clone(),
            &offer.accounts,
            tab,
            words::CONTINUE,
            move |s: &mut App, tx: &mut Tx| super::rescope::continue_rescope(s, &need, tx),
        ));
    }
    if let Some(after) = super::after_install::step(s, s.id(), &row.need) {
        let part = super::after_install::part(s, row, &after, tab);
        return part.step.map(step).or(part.accounts);
    }
    let asks = matches!(row.end, End::AddKey { media: true, .. });
    if let Some((_, form)) = s
        .panes
        .sign_ins
        .connect
        .forms
        .iter()
        .find(|(open, _)| *open == row.need)
    {
        return Some(key_form(
            s,
            &Of::Card(row.need.clone()),
            form,
            asks,
            Some(tab),
        ));
    }
    if let Some((_, on)) = s
        .panes
        .sign_ins
        .connect
        .steps
        .iter()
        .find(|(open, _)| *open == row.need)
    {
        return Some(media_step(s, &Of::Card(row.need.clone()), *on, Some(tab)));
    }
    session_for(s, &row.need).map(step)
}

/// The Sign-ins & keys step under a row, lined up with the row's name.
fn step(session: El) -> El {
    col()
        .w_full()
        .min_w(0.)
        .pl(STEP_INSET)
        .pb(S10)
        .child(session)
}

/// Whether the sign-in `need`'s row started asks about another account.
pub(in crate::panes::sign_ins) fn asks_about_account(s: &App, need: &Need) -> bool {
    s.panes
        .sign_ins
        .vault
        .panel()
        .is_some_and(|panel| panel.connect() == Some(need) && panel.account_question().is_some())
}

/// Catalog, approval cards and added servers use the same sign-in step.
pub(crate) fn session_for(s: &InWindow, need: &Need) -> Option<El> {
    let panel = s
        .panes
        .sign_ins
        .vault
        .panel()
        .filter(|panel| panel.connect() == Some(need))
        .filter(|panel| {
            matches!(
                panel.phase(),
                PanelPhase::Live(Mode::Paste | Mode::Loopback | Mode::Device | Mode::Key)
                    | PanelPhase::Failed {
                        key_rejected: true,
                        ..
                    }
                    | PanelPhase::AccountChanged
            )
        })?;
    let (key_url, key_provider) = s
        .panes
        .sign_ins
        .connect
        .key_page(&need.provider)
        .map(|(url, name)| (Some(url), Some(name)))
        .unwrap_or((None, None));
    Some(session::draw(
        s,
        CARD_PANE,
        Face {
            key_url,
            key_provider,
            key_note: s.panes.sign_ins.vault.panel_key_note(panel),
            ..Face::from(panel)
        },
    ))
}

/// The key form: each field the vault lists, under the vault's label; a
/// file field's Choose file… with the chosen file's name; the optional
/// name; where the provider's key row `asks` it, the voice-and-media
/// switch; the vault's refusal, if any; Cancel and Add key.
pub(in crate::panes::sign_ins) fn key_form(
    s: &InWindow,
    of: &Of,
    form: &KeyForm,
    asks: bool,
    tab: Option<i32>,
) -> El {
    let p = &s.palette;
    let standing = of.standing(s, form);
    let lost = standing.lost;
    let mut body = col()
        .key(of.part("form"))
        .w_full()
        .min_w(0.)
        .gap(S8)
        .pl(of.inset())
        .pb(S12);
    for (at, (field, value)) in form.fields.iter().zip(&form.values).enumerate() {
        let control = match value {
            Value::Text(edit) => {
                let key = of.field_key(at);
                let owner = of.clone();
                session::input_row(
                    s,
                    of.typed(session::input(s, edit, &key, &field.label, ""), tab)
                        .on_edit(move |s: &mut App| s.editor_or_spare(|s| owner.text_edit(s, at))),
                )
            }
            Value::File {
                name,
                too_large,
                picker_problem,
                ..
            } => {
                let owner = of.clone();
                let choose = list::command(
                    s,
                    connect::CHOOSE_FILE,
                    Weight::Plain,
                    Size::Compact,
                    true,
                    move |s: &mut App, tx: &mut Tx| owner.choose_file(s, at, tx),
                )
                .key(of.field_key(at));
                let choose = if sheet_view::spoken::active() {
                    choose.label(format!("{}: {}", field.label, connect::CHOOSE_FILE))
                } else {
                    choose
                };
                col()
                    .grow(1.)
                    .min_w(0.)
                    .gap(S4)
                    .child(
                        rune::row()
                            .min_w(0.)
                            .gap(S8)
                            .center_y()
                            .child(button(choose, tab))
                            .children(name.as_deref().filter(|_| !too_large).map(|name| {
                                sheet_view::words(s, name, SMALL, p.ink_2)
                                    .truncate()
                                    .min_w(0.)
                                    .shrink()
                            })),
                    )
                    .children(
                        picker_problem
                            .map(str::to_owned)
                            .or_else(|| too_large.then(|| connect::too_large(field.max_bytes)))
                            .map(|words| {
                                sheet_view::words(s, &words, SMALL, p.danger).role("status")
                            }),
                    )
            }
        };
        body = body.child(session::field_line_with(
            s,
            &field.label,
            control,
            if at == 0 { of.first_link(s, tab) } else { None },
        ));
    }
    let owner = of.clone();
    let name = session::input(
        s,
        &form.label,
        &of.label_key(),
        connect::NAME_PLACEHOLDER,
        connect::NAME_PLACEHOLDER,
    );
    body = body.child(session::field_line(
        s,
        "",
        session::input_row(
            s,
            of.typed(name, tab)
                .on_edit(move |s: &mut App| s.editor_or_spare(|s| owner.label_edit(s))),
        ),
    ));
    if let Some(problem) = &standing.name_problem {
        body = body.child(
            sheet_view::words(s, problem, SMALL, p.danger)
                .key(of.part("name-problem"))
                .role("status"),
        );
    } else if let Some(caption) = &standing.name_caption {
        body =
            body.child(sheet_view::words(s, caption, SMALL, p.ink_3).key(of.part("name-caption")));
    }
    if asks {
        sheet_view::spoken::line(words::MEDIA_SWITCH);
        sheet_view::spoken::line(words::MEDIA_NOTE);
        let owner = of.clone();
        let changes = !standing.media_answered;
        body = body.child(session::field_line(
            s,
            "",
            media_switch(s, &of.media_key(), form.media, changes, tab, move |s| {
                owner.toggle_form(s)
            }),
        ));
    }
    if let Some(problem) = &standing.problem {
        body = body.child(
            sheet_view::words(s, problem, SMALL, p.danger)
                .key(of.part("problem"))
                .role("status"),
        );
    }
    if standing.waits {
        body = body.child(another_open(s, of.part("waits")));
    }
    let add_words = if lost { words::TRY_AGAIN } else { connect::ADD };
    if !standing.sends {
        sheet_view::spoken::line(add_words);
    }
    let (adding, cancelling) = (of.clone(), of.clone());
    body.child(
        rune::row()
            .min_w(0.)
            .flex_wrap()
            .gap(7.)
            .center_y()
            .child(button(
                list::command(
                    s,
                    standing.leave,
                    Weight::Plain,
                    Size::Form,
                    true,
                    move |s: &mut App, tx: &mut Tx| cancelling.close_form(s, tx),
                )
                .key(of.cancel_key()),
                tab,
            ))
            .child(button(
                list::command(
                    s,
                    add_words,
                    Weight::Primary,
                    Size::Form,
                    standing.sends,
                    move |s: &mut App, tx: &mut Tx| {
                        if lost {
                            adding.retry(s, tx);
                        } else {
                            adding.add(s, tx);
                        }
                    },
                )
                .key(of.add_key()),
                tab,
            )),
    )
}

/// The step before a single key's sign-in, where the provider's key row
/// asks whether a new key also serves voice and media: the switch the
/// Sign-ins & keys list shows, then Cancel and Continue. Esc anywhere in it
/// cancels it; Return on the switch continues, as Space turns it.
pub(in crate::panes::sign_ins) fn media_step(
    s: &InWindow,
    of: &Of,
    on: bool,
    tab: Option<i32>,
) -> El {
    sheet_view::spoken::line(words::MEDIA_SWITCH);
    sheet_view::spoken::line(words::MEDIA_NOTE);
    let (toggling, cancelling, continuing, keyed) =
        (of.clone(), of.clone(), of.clone(), of.clone());
    col()
        .key(of.part("step"))
        .w_full()
        .min_w(0.)
        .gap(S10)
        .pl(of.inset())
        .pb(S12)
        .child(media_switch(s, &of.media_key(), on, true, tab, move |s| {
            toggling.toggle_step(s)
        }))
        .children(of.waits(s).then(|| another_open(s, of.part("waits"))))
        .child(
            rune::row()
                .min_w(0.)
                .flex_wrap()
                .gap(7.)
                .center_y()
                .child(button(
                    list::command(
                        s,
                        connect::CANCEL,
                        Weight::Plain,
                        Size::Form,
                        true,
                        move |s: &mut App, tx: &mut Tx| cancelling.close_step(s, tx),
                    )
                    .key(of.cancel_key()),
                    tab,
                ))
                .child(button(
                    list::command(
                        s,
                        words::CONTINUE,
                        Weight::Primary,
                        Size::Form,
                        of.free(s),
                        move |s: &mut App, tx: &mut Tx| continuing.continue_step(s, tx),
                    )
                    .key(of.continue_key()),
                    tab,
                )),
        )
        .on_key(move |s: &mut App, event, tx| {
            if event.mods != Mods::default() {
                return false;
            }
            match event.key {
                Key::Escape => {
                    if !tx.key_repeat() {
                        keyed.close_step(s, tx);
                    }
                    true
                }
                _ => false,
            }
        })
}

/// The text of field `at` of `need`'s form, for its editor, while the form
/// is open.
fn text_edit<'a>(s: &'a mut App, need: &Need, at: usize) -> Option<&'a mut rune::TextEdit> {
    let state = &mut *s.panes.sign_ins;
    let form = &mut state
        .connect
        .forms
        .iter_mut()
        .find(|(open, _)| open == need)?
        .1;
    match form.values.get_mut(at)? {
        Value::Text(edit) => Some(edit),
        Value::File { .. } => None,
    }
}

fn label_edit<'a>(s: &'a mut App, need: &Need) -> Option<&'a mut rune::TextEdit> {
    let state = &mut *s.panes.sign_ins;
    let (_, form) = state
        .connect
        .forms
        .iter_mut()
        .find(|(open, _)| open == need)?;
    Some(&mut form.label)
}
