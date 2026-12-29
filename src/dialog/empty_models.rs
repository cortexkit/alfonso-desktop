//! What a form draws while the program a chat runs in has no model to offer.
//! New quick session, New Fonso and a project's page in the import from Magic
//! Context all draw it with [`draw`]; the words are
//! `alfonso_core::panes::empty_models`'s and the import's own rules'.

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::Hash;

use alfonso_core::panes::empty_models::{Notice, Open};
use rune::{El, Tx, col, row, text};

use super::BODY_TAB;
use crate::state::App;
use crate::ui::action::{self, Size, Weight};
use crate::ui::keys_withheld::{self, Parts, Place};
use crate::ui::scale::{CONTROL_REGULAR, S6, S8, TEXT};

#[cfg(test)]
tests_in! { dialogs: pub(crate) mod tests; }

/// Why there is no model.
#[derive(Default)]
pub(crate) struct Why {
    /// The key of the words.
    pub key: Option<String>,
    pub words: String,
    /// Whether that is a failure rather than how things stand.
    pub failed: bool,
    /// What leads on, made with [`button`].
    pub button: Option<El>,
    /// What else stands under the words and the button, over the whole width.
    pub under: Vec<El>,
}

impl Why {
    /// The vault of this computer keeps `groups` of keys from routing: the
    /// button, keyed `button`, asks to allow them, and what became of that
    /// request stands under it.
    pub(crate) fn withheld(s: &App, words: String, button: &str, groups: &[String]) -> Self {
        let place = Place {
            key: button,
            size: Size::Form,
            tab: Some(BODY_TAB),
        };
        let Parts {
            button,
            line,
            set_up,
        } = keys_withheld::parts(s, place, groups);
        Self {
            words,
            button,
            under: line.into_iter().chain(set_up).collect(),
            ..Self::default()
        }
    }
}

/// The program's field `program`, which has the whole width with no model
/// beside it, and under it one line over the same width: why there is none,
/// and at its end the button. Where the two don't fit on one line, the
/// button goes under the words.
pub(crate) fn draw(s: &App, program: El, why: Why) -> El {
    let p = &s.palette;
    let words = text(why.words)
        .font(TEXT)
        .color(if why.failed { p.danger } else { p.ink_2 })
        .role("status")
        .min_w(0.)
        .shrink()
        .wrap();
    let words = match why.key {
        Some(key) => words.key(key),
        None => words,
    };
    col()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .child(program.w_full())
        .child(
            row()
                .w_full()
                .min_w(0.)
                .flex_wrap()
                .gaps(S6, S8)
                .justify_between()
                .center_y()
                .child(words)
                .children(why.button),
        )
        .children(why.under)
}

/// What leads on from the words about a missing model.
pub(crate) enum Leads<'a> {
    Nowhere,
    /// The button that says this.
    Button(&'a str),
    /// The button that asks to let routing see these groups of keys
    /// ([`Why::withheld`]).
    Allow(&'a [String]),
}

/// How much higher [`draw`] stands than a program's field with a model beside
/// it, where the form gives it `width`.
pub(crate) fn added(s: &App, words: &str, leads: Leads<'_>, width: f32) -> f32 {
    let (button, under) = match leads {
        Leads::Nowhere => (None, 0.),
        Leads::Button(label) => (Some(label), 0.),
        Leads::Allow(groups) => keys_withheld::measured(s, groups, width),
    };
    let measure = |room| rune::text::measure(words, &[], TEXT, room);
    let (_, high) = measure(Some(width));
    let line = match button {
        None => high,
        Some(label) => {
            let button = action::width(label, Weight::Plain, Size::Form, false);
            if measure(None).0.ceil() + S8 + button <= width {
                CONTROL_REGULAR.max(high)
            } else {
                high + S6 + CONTROL_REGULAR
            }
        }
    };
    S8 + line + under
}

/// How much room the line took under each program that had no model, by what
/// the form knows the program by, for as long as the form is open. A program
/// can offer its models at any moment, for example minutes after it was
/// installed, while the person writes in another field. The line goes then,
/// and the room it took stays, so that nothing under it moves.
#[derive(Debug)]
pub(crate) struct Rooms<K>(RefCell<HashMap<K, f32>>);

impl<K> Default for Rooms<K> {
    fn default() -> Self {
        Self(RefCell::default())
    }
}

impl<K: Clone + Eq + Hash> Rooms<K> {
    /// The room under the program that `of` names: `now` while the line is
    /// there, and as much as it last took once it isn't.
    pub(crate) fn under(&self, of: &K, now: Option<f32>) -> f32 {
        let mut held = self.0.borrow_mut();
        match now {
            Some(room) => {
                held.insert(of.clone(), room);
                room
            }
            None => held.get(of).copied().unwrap_or_default(),
        }
    }

    /// Forgets every program but `of`, for a form that shows one at a time:
    /// the person picked another, which changes the form anyway.
    pub(crate) fn keep_only(&self, of: &K) {
        self.0.borrow_mut().retain(|held, _| held == of);
    }
}

/// The button of [`Why`].
pub(crate) fn button(
    s: &App,
    key: impl Into<String>,
    label: &str,
    press: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    action::button(&s.palette, label, Weight::Plain, Size::Form, true)
        .key(key.into())
        .press_on_return()
        .on_press(press)
}

/// What `notice` says where no page opens from it and, where the vault keeps
/// keys from routing, the button that asks to allow them, keyed `button`.
pub(crate) fn words(s: &App, notice: Notice, button: &str) -> El {
    let said = text(notice.in_full())
        .font(TEXT)
        .color(s.palette.ink_2)
        .role("status")
        .min_w(0.)
        .shrink()
        .wrap();
    match asks(s, &notice.withheld, button) {
        Some(asks) => col().w_full().min_w(0.).gap(S8).child(said).child(asks),
        None => said,
    }
}

/// The button alone, for a place that draws the sentence in its own style.
pub(crate) fn asks(s: &App, withheld: &[String], button: &str) -> Option<El> {
    let place = Place {
        key: button,
        size: Size::Compact,
        tab: Some(BODY_TAB),
    };
    keys_withheld::element(s, place, withheld)
}

pub(crate) fn open(s: &mut App, page: Open, tx: &mut Tx) {
    match page {
        Open::SignIns => s.press_view(crate::panes::sign_ins::TITLE, tx),
        Open::Routing => crate::panes::settings::open(
            s,
            alfonso_core::panes::settings::Page::Module(
                alfonso_core::wire::Op::RoutingSettingsPage.module().into(),
            ),
            tx,
        ),
    }
    tx.instant();
}

/// Gives a scene or a test the running version without calling the daemon.
pub(crate) fn sample_routing_version(s: &mut App, version: &str) {
    use alfonso_core::wire::health::ModuleNames;
    let catalog = serde_json::from_value(serde_json::json!({
        "op": "catalog.list", "generation": 1, "modules": [{
            "module_id": "striatum", "module_version": version, "state": "running",
            "ready": true, "roles": [], "control_ops": []
        }]
    }))
    .expect("a module list");
    s.data
        .apply_module_names(ModuleNames::from_catalog(&catalog));
}
