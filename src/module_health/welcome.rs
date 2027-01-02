//! The welcome: the whole window on a computer where CortexKit isn't set
//! up, in place of the window's frame (title bar, rail, status bar), since
//! none of it works before CortexKit runs. Its Set up CortexKit opens setup
//! as the whole window too (`crate::dialog::setup::full`). Which computers
//! get it is core's rule, [`alfonso_core::panes::welcome::welcome`].

use alfonso_core::panes::welcome::{self as rules, Welcome};
use rune::{
    Align, Color, Cursor, Cx, El, Icon, Key, KeyEvent, Mods, TextStyle, Tx, col, el, row, text,
};

use crate::palette::Palette;
use crate::shell::TITLE_BAR;
use crate::state::{App, InWindow, Which};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{BODY, RADIUS_CONTROL, S2, S4, S8, S16, S24};
use crate::ui::{REGULAR, SEMIBOLD, app_icon, icon, pressable};

#[cfg(test)]
mod tests;

/// Set up CortexKit.
pub(crate) const SET_UP_BUTTON: &str = "welcome-set-up";
/// Download Alfonso Setup, in its place.
pub(crate) const DOWNLOAD_BUTTON: &str = "welcome-download";
pub(crate) const WELCOME: &str = "welcome";

// Sizes of the screens that stand alone in the window, larger than the rest
// of the app's: the welcome, and the pages drawn by `whole.rs`.
const TITLE_SIZE: f32 = 26.;
pub(super) const REASON_SIZE: f32 = 15.;
/// These lines stand closer than the app's usual line height.
const LINE: f32 = 1.4;
const TILE: f32 = 64.;
const TILE_RADIUS: f32 = 18.;
const TILE_GLYPH: f32 = 30.;
/// The most the welcome's words take across, their inset included.
const WIDTH: f32 = 520.;

/// What the welcome offers, when it is the whole window: on a computer
/// where CortexKit isn't set up, from the first frame when the files said
/// so at startup, and after a failed try when `ck`'s status read says so.
/// A link that connects always shows the usual frame instead.
pub(crate) fn shows(s: &App) -> Option<Welcome> {
    rules::welcome(super::unlinked(s), *s.data.stack_hint, s.data.stack.here)
}

/// Whether the window `which` stands without its frame: setup as the whole
/// window, which stays until it closes, or a page that takes every window.
pub(crate) fn covers(s: &App, which: impl Which) -> bool {
    crate::dialog::setup::full(s, which) || super::takes_window(s)
}

/// The whole window when it stands without its frame, or none. Setup in
/// place of the window comes first, and closes before anything else shows.
/// Then comes the page that takes every window ([`super::page`]), with the
/// dialog that may stand over it in `layer`. Setup is itself the window's
/// dialog, drawn in place of its sheet.
pub(crate) fn window(s: &InWindow, cx: &mut Cx<App>, layer: &mut Vec<El>) -> Option<El> {
    let whole = match crate::dialog::setup::full::draw(s, cx) {
        // A question over it takes the keyboard and the pointer.
        Some(setup) if crate::dialog::draw_over_setup(s, cx, layer) => setup.inert().a11y_hidden(),
        Some(setup) => setup,
        None => super::draw(s, cx, super::page(s)?, layer),
    };
    Some(stand_alone(s, whole))
}

/// `whole` as the whole window, in place of the frame.
pub(crate) fn stand_alone(s: &InWindow, whole: El) -> El {
    let which = s.id();
    // No pane is drawn, so none wants a picture read.
    crate::chat::files::keep_drawn(s, which, None);
    // The whole window's place on the screen is the window's: the input
    // gate is told when that changes, as the frame tells it.
    whole.on_screen_layout(move |s: &mut App, rect| crate::gate::placed(s, which, rect))
}

pub(super) fn draw(s: &InWindow, welcome: Welcome) -> El {
    #[cfg(test)]
    if let Some(preview) = tests::machine::preview(s) {
        return preview;
    }
    let download = download(s, welcome).is_some();
    let note = if s.run().is_setup() && !welcome.can_set_up() {
        // Nothing else keeps the setup program from setting up.
        alfonso_core::setup::program::MISPLACED
    } else if download {
        rules::UPDATE_ONLY
    } else {
        welcome.note()
    };
    let main = if download {
        Some((DOWNLOAD_BUTTON, rules::DOWNLOAD))
    } else {
        welcome
            .can_set_up()
            .then_some((SET_UP_BUTTON, rules::SET_UP))
    };
    page(
        s,
        Page {
            key: WELCOME,
            title: rules::TITLE,
            reason: reason(s, rules::REASON),
            trouble: None,
            buttons: vec![button(s, welcome)],
            note: Some(note),
            first: main.map(|(key, _)| key),
            hints: main
                .map(|(_, words)| (&["Return"][..], words))
                .into_iter()
                .collect(),
        },
    )
}

/// A page that stands as the whole window, as the welcome does: Alfonso's
/// icon, its title, one paragraph and its buttons in the middle, with
/// nothing around them.
pub(crate) struct Page {
    pub(crate) key: &'static str,
    pub(crate) title: &'static str,
    /// The paragraph, made with [`reason`].
    pub(crate) reason: El,
    /// What went wrong with the last press, made with [`trouble`].
    pub(crate) trouble: Option<El>,
    /// The main button comes last.
    pub(crate) buttons: Vec<El>,
    /// The muted line under the buttons.
    pub(crate) note: Option<&'static str>,
    /// The key of the button the keyboard starts on.
    pub(crate) first: Option<&'static str>,
    /// The keys that press the buttons, and what each does.
    pub(crate) hints: Vec<(&'static [&'static str], &'static str)>,
}

/// A page's paragraph.
pub(crate) fn reason(s: &App, words: impl Into<String>) -> El {
    centered(&words.into(), REASON_SIZE, REGULAR, s.palette.ink_2)
}

/// Why the last press on a page didn't do what it said, read out when it
/// comes up.
pub(crate) fn trouble(s: &App, words: &str) -> El {
    centered_in(words, BODY, s.palette.danger)
        .role("status")
        .label(words.to_owned())
}

pub(crate) fn page(s: &InWindow, page: Page) -> El {
    let p = &s.palette;
    let column = col()
        .w_full()
        .max_w(WIDTH)
        .px(S24)
        .items_center()
        .gap(S16)
        .child(app_icon::page())
        .child(
            centered(page.title, TITLE_SIZE, SEMIBOLD, p.ink)
                .role("heading")
                .label(page.title),
        )
        .child(page.reason)
        .children(page.trouble)
        .child(el().h(S2))
        .child(row().gap(S8).children(page.buttons))
        .children(
            page.note
                .map(|note| centered_in(note, BODY, p.ink_3).key("welcome-note")),
        )
        .children((!page.hints.is_empty()).then(|| {
            col().items_center().child(el().h(S4)).child(
                row().gap(S16).children(
                    page.hints
                        .iter()
                        .map(|hint| crate::dialog::hint_line(s, *hint)),
                ),
            )
        }));
    let first = page.first;
    col()
        .key(page.key)
        .role("group")
        .label(page.title)
        // The page itself can hold the keyboard while its main button takes
        // no press ([`hold_keyboard`]). Tab never stops on it.
        .focusable(true)
        .tab_index(-1)
        .no_focus_ring()
        .w_full()
        .h_full()
        .center()
        .fill(p.paper)
        // The keyboard starts on the page's main button, each time the page
        // comes up in the window.
        .on_mount(move |_: &mut App, tx: &mut Tx| {
            if let Some(key) = first {
                crate::ui::focus_when_shown(tx, key);
            }
        })
        .child(drag_bar("welcome-bar"))
        .child(column)
        .children(s.run().is_setup().then(|| licenses(s)))
}

/// At the lower edge of the setup program's pages, which are all a person
/// sees of it.
fn licenses(s: &InWindow) -> El {
    let words = alfonso_core::setup::program::LICENSES;
    let link = row()
        .key("setup-licenses")
        .px(S8)
        .py(S4)
        .radius(RADIUS_CONTROL)
        .role("button")
        .label(words)
        .focusable(true)
        .keyboard_focus_only()
        .cursor(Cursor::Pointer)
        .child(text(words).font(BODY).color(s.palette.ink_3));
    row()
        .pin(None, Some(0.), Some(S16), Some(0.))
        .center()
        .child(pressable(link, crate::setup_licenses::open))
}

/// Gives the keyboard to the page `key` itself, for a main button that stops
/// taking presses while it works. It would otherwise go on to the next
/// button, Close, where a second Return would end the window.
pub(crate) fn hold_keyboard(tx: &mut Tx, key: &'static str) {
    crate::ui::focus(tx, key);
}

/// The mark over the title of a screen that stands alone in the window and
/// is about something else than Alfonso itself.
pub(super) fn tile(p: &Palette, glyph: &'static Icon) -> El {
    row()
        .size(TILE, TILE)
        .center()
        .radius(TILE_RADIUS)
        .fill(p.sheet)
        .border(1., p.rule)
        .border_layout()
        .a11y_hidden()
        .child(icon(glyph, TILE_GLYPH, p.ink))
}

/// One of such a screen's lines, in the middle of its column.
pub(super) fn centered(line: &str, size: f32, weight: f32, ink: Color) -> El {
    centered_in(
        line,
        TextStyle::new(size, weight).lh((size * LINE).round()),
        ink,
    )
}

fn centered_in(line: &str, style: TextStyle, ink: Color) -> El {
    text(line)
        .font(style)
        .color(ink)
        .w_full()
        .align(Align::Center)
        .wrap()
}

/// The room the system's window buttons take at the top of such a screen,
/// which moves the window as a title bar would.
pub(super) fn drag_bar(key: impl Into<String>) -> El {
    el().key(key.into())
        .absolute(0., 0.)
        .w_full()
        .h(TITLE_BAR)
        .window_drag()
}

/// Where to get Alfonso Setup, when this is the regular app on a computer
/// that has nothing to run a setup with.
fn download(s: &App, welcome: Welcome) -> Option<String> {
    (!welcome.can_set_up() && !s.run().is_setup())
        .then(rules::setup_download)
        .flatten()
}

/// Opens the download in the browser. Nothing is installed by itself.
fn get_setup(s: &mut App, tx: &mut Tx) {
    if let Some(url) = shows(s).and_then(|welcome| download(s, welcome))
        && s.windows.get(tx.window_key()).dialog.is_none()
    {
        crate::panes::document::web(s, url, tx);
    }
}

fn button(s: &App, welcome: Welcome) -> El {
    if download(s, welcome).is_some() {
        let button = action::pointer_focus(
            &s.palette,
            rules::DOWNLOAD,
            Weight::Primary,
            Size::Form,
            None,
            true,
        );
        return pressable(button.key(DOWNLOAD_BUTTON), get_setup);
    }
    let enabled = welcome.can_set_up();
    let button = action::pointer_focus(
        &s.palette,
        rules::SET_UP,
        Weight::Primary,
        Size::Form,
        None,
        enabled,
    )
    .key(SET_UP_BUTTON);
    if enabled {
        pressable(button, set_up)
    } else {
        button
    }
}

/// Set up CortexKit, by its button or by Return anywhere in the welcome:
/// the input gate admits the press, then setup starts as the whole window.
fn set_up(s: &mut App, tx: &mut Tx) {
    if shows(s).is_some_and(Welcome::can_set_up) && s.windows.get(tx.window_key()).dialog.is_none()
    {
        crate::dialog::setup::set_up(s, SET_UP_BUTTON, tx);
    }
}

/// Return where the welcome has no control focused presses its button, as the
/// hint under it says.
pub(crate) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(welcome) = shows(s).filter(|_| ev.key == Key::Enter && ev.mods == Mods::default())
    else {
        return false;
    };
    let press: fn(&mut App, &mut Tx) = if welcome.can_set_up() {
        set_up
    } else if download(s, welcome).is_some() {
        get_setup
    } else {
        return false;
    };
    if !tx.key_repeat() {
        press(s, tx);
    }
    true
}
