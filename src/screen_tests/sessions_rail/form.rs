//! The form that starts a quick session in a real window, driven as a person
//! drives it: opened from the New menu, its choices made by pointer and by
//! keyboard, its message typed and sent. Its computers are recording links;
//! every request is answered there and captured, and nothing reaches a real
//! link. The projects and models a computer offers are made up here, around
//! the project, folders and model the recorded opens name; its personas and
//! every open's answer are the recordings'.
//!
//! `choices` covers what a form starts with and what its choices do, `sends`
//! the message's one press and its retry, `outcomes` how a message ends,
//! `computers` the list of computers and what makes a paired one ready,
//! `no_project` a session without a project, `folders` the folders of a
//! paired computer it may work in,
//! `checks` what Check again reads and how the form waits for it,
//! `unresolved` how a form whose message led to no chat is kept and come
//! back to, `changes` what happens when a list, a link or a computer
//! changes under it, `model` the dialog its model is chosen in, `personas` the sheet that changes the three personas a
//! computer offers, and `keys` the whole form with no pointer.

use alfonso_core::panes::quick_sessions::OpenDraftId;
use alfonso_core::wire::computers::{Device, Inventory};

use super::chat::{connected, drawn_text, settle_gate, writes};
use super::*;
use crate::dialog::choose_model;
use crate::rail::panel::{NEW_BUTTON, QUICK_LINE};
use crate::rail::quick_form::{
    BAR, COMPOSER, COMPUTER, FOLDER, MODEL, NOTICE, PERSONA_LINE, PROJECT, RUNNER, persona_key,
    words_key,
};
use crate::source::quick_sessions::area::{Showing, showing};
use crate::source::quick_sessions::forms::send::SEND;
use crate::source::quick_sessions::forms::{self, Form};
use crate::source::quick_sessions::recorders::{
    MODELS, PROJECTS, Script, models_reply, projects_reply,
};
use crate::source::quick_sessions::tests::{HERE, key};
use crate::state::FIRST;

mod changes;
mod checks;
mod choices;
mod computers;
mod folders;
mod keys;
mod model;
mod no_project;
mod outcomes;
mod personas;
mod sends;
mod unresolved;

pub(super) use personas::serve_editor;

/// The names the test's computers go by.
const STUDIO: &str = "Studio";
const WORKSHOP: &str = "Workshop";
/// The recorded opens' projects, folders and personas, and a project no
/// folder of which is approved.
const TWO_ROOTS: &str = "CortexKit / Two folders";
const ONE_ROOT: &str = "Example";
const NO_ROOT: &str = "Reading list";
const FIRST_FOLDER: &str = "/Projects/Example";
const SECOND_FOLDER: &str = "/Projects/Second";
const CHAT: &str = "@cortexkit/persona-session-chat";
const CODE: &str = "@cortexkit/persona-session-code";

/// The projects every computer here lists.
fn projects() -> Value {
    projects_reply(&[
        (
            "proj_two_roots",
            "Two folders",
            Some("CortexKit"),
            &[
                (FIRST_FOLDER, true),
                (SECOND_FOLDER, true),
                ("/Other", false),
            ],
        ),
        ("proj_example", ONE_ROOT, None, &[(FIRST_FOLDER, true)]),
        (
            "proj_no_folder",
            NO_ROOT,
            None,
            &[("/Projects/Reading", false)],
        ),
    ])
}

/// Gives `script` the lists a form chooses from: three projects, and the
/// recorded opens' model after one charged by the token and before another.
fn serve(script: &Script) {
    script.always(PROJECTS, projects());
    script.always(
        MODELS,
        models_reply(&[
            ("acme", "acme-large", true),
            ("example", "example-model", false),
            ("example", "example-other", false),
        ]),
    );
}

/// Names the paired computers "fa" and "fb" as their owner does, and this
/// one "Desk".
pub(super) fn name_computers(s: &mut App) {
    let device = |fingerprint: &str, name: &str| Device {
        fingerprint: fingerprint.into(),
        name: Some(name.into()),
        platform: None,
        class: "computer".into(),
        trust: None,
        tunnel: "established".into(),
        carrier: None,
        last_seen: None,
        shares: None,
        remote_pairing: None,
        vault_held: None,
        pairing_release_build: None,
        proof: None,
        hub_conflict: None,
        ..Device::default()
    };
    s.data.computers.inventory = Some(Inventory {
        fingerprint: None,
        name: Some("Desk".into()),
        unpaired_hub: None,
        local_network_refused: false,
        devices: vec![device("fa", STUDIO), device("fb", WORKSHOP)],
        ..Inventory::default()
    });
}

/// What a table of cases tries: its name, and what it has the desk's service
/// answer.
type Case = (&'static str, fn(&Desk));

/// A window whose form is open, and the recording link of the paired
/// computer Studio (A), the only one ready for quick sessions.
struct Desk {
    rig: Rig,
    a: Arc<Recorder>,
    id: OpenDraftId,
}

/// The form window 1 shows, if it shows one.
fn shown(rig: &Rig) -> Option<OpenDraftId> {
    match showing(&rig.rt.state, FIRST) {
        Some(Showing::Form(id)) => Some(id),
        _ => None,
    }
}

/// The form's part that holds the keyboard. A text field's own element
/// lies inside the part.
fn keyboard(rt: &Runtime<App>) -> Option<String> {
    let focused = rt
        .elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)?;
    focused
        .path
        .split('/')
        .rev()
        .find(|part| part.starts_with("quick-form-"))
        .map(str::to_owned)
}

/// Opens a new form by a press on the New menu's quick session line.
pub(super) fn open(rig: &mut Rig) -> OpenDraftId {
    click_key(&mut rig.rt, NEW_BUTTON);
    click_key(&mut rig.rt, QUICK_LINE);
    shown(rig).expect("a form")
}

/// A window with Studio ready and a new form open, on no computer yet, since
/// this one isn't ready.
fn unplaced() -> Desk {
    unplaced_in((1280., 800.))
}

fn unplaced_in(size: (f32, f32)) -> Desk {
    let (mut rig, a) = studio_ready(size);
    let id = open(&mut rig);
    Desk { rig, a, id }
}

/// A window whose page shows, with Studio ready for quick sessions.
pub(super) fn studio_ready(size: (f32, f32)) -> (Rig, Arc<Recorder>) {
    let mut rig = connected(size);
    rig.rt.update(|s, _| name_computers(s));
    let a = rig.pair("fa", A);
    serve(&a.script);
    rig.ready_paired(A, &a);
    rig.until("the list notes a ready computer", |rig| {
        rig.rail(1).is_some_and(|rail| rail.ready)
    });
    (rig, a)
}

impl Desk {
    fn form(&self) -> &Form {
        forms::form(&self.rig.rt.state, self.id).expect("the form")
    }

    /// What the element keyed `key` says of itself.
    fn says(&self, key: &str) -> Option<String> {
        let element = element(&self.rig.rt, key)?;
        element.label.or(element.text)
    }

    /// What is said in the element keyed `key`, by the words drawn inside.
    fn words_in(&self, key: &str) -> Vec<String> {
        let Some([x, y, w, h]) = rect_of(&self.rig.rt, key) else {
            return Vec::new();
        };
        self.rig
            .rt
            .elements()
            .into_iter()
            .filter(|e| {
                !e.exiting
                    && e.rect[0] >= x - 0.5
                    && e.rect[1] >= y - 0.5
                    && e.rect[0] + e.rect[2] <= x + w + 0.5
                    && e.rect[1] + e.rect[3] <= y + h + 0.5
            })
            .filter_map(|e| e.text)
            .map(|words| words.replace(['\u{2066}', '\u{2069}'], ""))
            .collect()
    }

    /// A press on the part keyed `key`, long enough after any press before it
    /// that the two are no double click: a menu's row lies where the next
    /// field is drawn once the menu closed.
    #[track_caller]
    fn clicks(&mut self, key: &str) {
        self.rig.rt.frame(1.);
        click_key(&mut self.rig.rt, key);
    }

    /// Chooses the row saying `words` in the choices of the field keyed
    /// `field`, by pointer; the model in its dialog.
    #[track_caller]
    fn choose(&mut self, field: &str, words: &str) {
        self.until_on(field);
        self.clicks(field);
        settle(&mut self.rig.rt, 2);
        if field == MODEL {
            let row = model::row(&self.rig.rt, words);
            self.rig.rt.frame(1.);
            click(&mut self.rig.rt, row);
            settle(&mut self.rig.rt, 2);
            self.clicks(choose_model::USE);
            settle(&mut self.rig.rt, 2);
            assert!(self.rig.rt.state.windows.first().dialog.is_none());
            return;
        }
        let row = choice(&self.rig.rt, words);
        self.rig.rt.frame(1.);
        click(&mut self.rig.rt, row);
        settle(&mut self.rig.rt, 2);
    }

    /// Waits until the field keyed `field` has something to choose.
    #[track_caller]
    fn until_on(&mut self, field: &str) {
        self.rig.until(field, |rig| {
            element(&rig.rt, field).is_some_and(|field| field.focusable && !field.disabled)
        });
    }

    /// Puts the form on Studio, with its lists read.
    fn on_studio(mut self) -> Self {
        self.choose(COMPUTER, STUDIO);
        self.until_read();
        self
    }

    /// Waits until Studio's projects, its runner's models and its personas
    /// were read and nothing more is on its way.
    #[track_caller]
    fn until_read(&mut self) {
        let id = self.id;
        self.rig.until("the form's lists read", |rig| {
            let s = &rig.rt.state;
            let picks = forms::form(s, id).expect("the form").picks();
            let lists = forms::lists(s);
            let (Some(owner), Some(harness)) = (&picks.owner, picks.harness) else {
                return false;
            };
            lists.projects(owner).is_some()
                && lists.models(owner, harness).is_some()
                && forms::slots(s, id).is_some_and(|(_, now)| now)
        });
        self.rig.settle();
    }

    /// Makes the choices the recorded open with a folder names, by pointer:
    /// the project with two folders, its second, and the Code persona. The
    /// runner and the model stand as the form chose them.
    fn with_recorded_choices(mut self) -> Self {
        self.choose(PROJECT, TWO_ROOTS);
        self.choose(FOLDER, SECOND_FOLDER);
        self.clicks(&persona_key(1));
        self
    }

    /// Types `words` in the form's box, as a person does.
    fn types(&mut self, words: &str) {
        focus(&mut self.rig.rt, &words_key(self.id));
        press(&mut self.rig.rt, Key::Text(words.into()));
    }

    /// Whether Send takes a press.
    fn sends(&self) -> bool {
        element(&self.rig.rt, SEND).is_some_and(|send| send.focusable && !send.disabled)
    }

    #[track_caller]
    fn until_sends(&mut self) {
        let id = self.id;
        self.rig.until("Send", |rig| {
            element(&rig.rt, SEND).is_some_and(|send| send.focusable && !send.disabled)
                && forms::form(&rig.rt.state, id).is_some()
        });
    }

    /// A press on Send in a window long settled, long enough after any press
    /// before it that the two are no double click.
    fn send(&mut self) {
        self.until_sends();
        self.rig.rt.frame(1.);
        settle_gate(&mut self.rig.rt);
        click_key(&mut self.rig.rt, SEND);
    }

    /// The opens Studio carried since last asked, by their params, and that
    /// nothing else was written there.
    #[track_caller]
    fn sent(&self) -> Vec<Value> {
        opens(&self.a)
    }

    /// The next requests go out under `ids`: a message's key, then its id.
    fn next_ids(&mut self, ids: &[&str]) {
        let ids: Vec<String> = ids.iter().map(|id| (*id).to_owned()).collect();
        self.rig.rt.update(move |s, _| {
            s.data.quick_sessions.forms.next_ids.extend(ids);
        });
    }

    /// The words the form's box holds.
    fn box_words(&self) -> String {
        self.form().words().text.clone()
    }

    /// Waits until the line over the box says `words`.
    #[track_caller]
    fn until_says(&mut self, words: &str) {
        self.rig.until(words, |rig| drawn_text(&rig.rt, words));
    }
}

/// What `recorder`'s computer was asked since last time, without the watches
/// of its own asks and approvals: the app follows those whether a form is
/// open or not, and they can open while a form stands still.
fn asked_for_a_form(recorder: &Recorder) -> Vec<String> {
    recorder
        .take_captured()
        .iter()
        .map(|call| format!("{}: {}", call.module, String::from_utf8_lossy(&call.body)))
        .filter(|asked| {
            !["consent.watch_pending", "ask.watch_pending_for_user"]
                .iter()
                .any(|watch| asked.contains(watch))
        })
        .collect()
}

/// The opens `recorder` carried as writes since last asked, by their params,
/// and that it carried no other write.
#[track_caller]
fn opens(recorder: &Recorder) -> Vec<Value> {
    writes(recorder)
        .into_iter()
        .map(|(method, params, _)| {
            assert_eq!(method, "session.open");
            params
        })
        .collect()
}

/// Where the choice saying `words` is drawn, in the open menu or the list
/// with a search field.
#[track_caller]
fn choice(rt: &Runtime<App>, words: &str) -> [f32; 4] {
    let rows: Vec<ElementInfo> = rt
        .elements()
        .into_iter()
        .filter(|e| {
            !e.exiting
                && e.key.as_deref().is_some_and(|key| {
                    key.starts_with("menu-item-") || key.starts_with("picker-row-")
                })
        })
        .collect();
    rows.iter()
        .find(|e| e.label.as_deref() == Some(words))
        .unwrap_or_else(|| {
            panic!(
                "{words:?} is not a choice of {:?}",
                rows.iter().map(|e| e.label.clone()).collect::<Vec<_>>()
            )
        })
        .rect
}

#[test]
fn an_open_form_keeps_alfonso_open_after_a_restart_and_stays_in_sight() {
    use crate::module_health::recovery::restarted::{replaces_view, tests::holds_until};
    let mut desk = unplaced();
    holds_until(
        &mut desk.rig.rt,
        alfonso_core::app_update::Unfinished::Form,
        |rt| {
            assert!(!replaces_view(&rt.state, FIRST));
            assert!(rect_of(rt, COMPOSER).is_some());
            rt.update(|s, _| s.windows.first_mut().quick_sessions.area = None);
        },
    );
}
