//! From the list Replace… opens to the persona editor and back, on this
//! computer, whose stand-ins answer for its quick sessions and for its
//! persona editor. Nothing here reaches a real computer or the Catalog's
//! host.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use alfonso_core::panes::persona_editor::{Entry, Origin, Start};
use alfonso_core::wire::Op;
use alfonso_core::wire::cloud_catalog::{Failure, Get, Reply as Fetched};
use subc_client_rs::CallError;

use super::super::unresolved::second_window;
use super::replace::{held, listed};
use super::*;
use crate::dialog::Dialog;
use crate::dialog::persona_editor;
use crate::panes::catalog::personas::HERE as THIS_COMPUTER;
use crate::rail::quick_form::{AGAIN, READING_PERSONAS};
use crate::rail::quick_personas::{AGAIN as READ_AGAIN, changed_words};
use crate::rail::quick_replace::{BACK, CREATE, FORK as FORK_LINE, choose_key, title};
use crate::screen_tests::sessions_rail::hands::{at, back_to, holds, tab_to, tap};
use crate::source::persona_list;
use crate::source::quick_sessions::area::open_new;
use crate::source::quick_sessions::recorders::routing_catalog;

/// The persona a copy of the recorded private one is kept as.
const COPY: &str =
    "local:persona-my-copy@b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2";

pub(in crate::screen_tests::sessions_rail) type Asked = Arc<Mutex<Vec<(Op, Value)>>>;

/// A window whose form is on this computer, with its message typed.
struct Own {
    rig: Rig,
    id: OpenDraftId,
    /// What this computer's persona editor service was asked.
    asked: Asked,
    /// How often the Catalog's host was asked for its list.
    fetched: Arc<AtomicUsize>,
}

/// This computer's list of private personas, holding the recorded one.
fn private_list() -> Value {
    let (name, digest) = PRIVATE.split_once('@').unwrap();
    json!({"result": {"personas": [{
        "created_at_ms": 0, "updated_at_ms": 0, "description": "Private.",
        "digest": digest, "id": name, "name": name, "latest": true, "lineage": "<lineage>",
        "extends": null, "forked_from": null, "selectable": true,
        "selector": {"package": name, "version": digest}, "slot": PRIVATE,
        "source": {"digest": digest, "kind": "local"}, "title": "Z private helper",
        "version": 1, "used_by": {"agents": [], "slots": []},
    }]}})
}

/// The recorded read with the copy among those to choose from and `three` as
/// the three.
fn with_copy(three: [&str; 3]) -> Value {
    let mut read = read_of(three);
    read["result"]["candidates"].as_array_mut().unwrap().push(
        json!({"persona": COPY, "title": "My copy", "description": "Mine.",
            "version": COPY.split_once('@').unwrap().1, "eligible": true}),
    );
    read
}

/// Stands in for this computer's persona editor service, which keeps the
/// recorded private persona and any copy saved, and for the Catalog's host,
/// which gives no list. Gives what each was asked.
pub(in crate::screen_tests::sessions_rail) fn serve_editor(
    rig: &mut Rig,
) -> (Asked, Arc<AtomicUsize>) {
    let asked: Asked = Arc::default();
    let fetched = Arc::new(AtomicUsize::new(0));
    let (record, fetches) = (asked.clone(), fetched.clone());
    rig.rt.update(move |s, _| {
        persona_list::offer_all(s);
        Shown::quiet(&mut s.data.cloud_catalog).fetch = Some(Arc::new(move |_: Get| {
            fetches.fetch_add(1, Ordering::SeqCst);
            Ok::<Fetched, Failure>(Fetched {
                status: 503,
                etag: None,
                body: Vec::new(),
            })
        }));
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            record.lock().unwrap().push((op, params));
            let reply = match op {
                Op::CorePersonaList => private_list(),
                Op::CorePersonaSave => {
                    let (name, digest) = COPY.split_once('@').unwrap();
                    json!({"result": {"digest": digest, "name": name, "version": 1}})
                }
                _ => return Err(CallError::OutcomeUnknown("no answer came".into())),
            };
            Ok(serde_json::to_vec(&reply).unwrap())
        }));
    });
    (asked, fetched)
}

impl Own {
    fn new() -> Self {
        let mut rig = connected((1280., 800.));
        let (asked, fetched) = serve_editor(&mut rig);
        rig.rt.update(|s, _| name_computers(s));
        let script = rig.service().script.clone();
        serve(&script);
        script.always("catalog.list", routing_catalog());
        rig.ready_here();
        rig.until("the list notes a ready computer", |rig| {
            rig.rail(1).is_some_and(|rail| rail.ready)
        });
        let id = open(&mut rig);
        let mut own = Self {
            rig,
            id,
            asked,
            fetched,
        };
        own.until_read();
        own.clicks(&persona_key(1));
        focus(&mut own.rig.rt, &words_key(id));
        press(&mut own.rig.rt, Key::Text("Hello".into()));
        own
    }

    #[track_caller]
    fn until_read(&mut self) {
        let id = self.id;
        self.rig.until("the form's lists", |rig| {
            forms::form(&rig.rt.state, id).is_some_and(|form| form.picks().model.is_some())
                && forms::slots(&rig.rt.state, id).is_some_and(|(_, now)| now)
        });
        self.rig.settle();
    }

    #[track_caller]
    fn clicks(&mut self, key: &str) {
        self.rig.rt.frame(1.);
        click_key(&mut self.rig.rt, key);
    }

    /// Opens the sheet with `drafted` put in the draft, and its list for
    /// position `at`.
    #[track_caller]
    fn lists(&mut self, drafted: &[(usize, &'static str)], at: usize) {
        self.clicks(CHANGE);
        for &(at, selector) in drafted {
            self.rig
                .rt
                .update(move |s, _| assert!(saves::choose(s, FIRST, at, selector)));
        }
        settle(&mut self.rig.rt, 2);
        self.clicks(&replace_key(at));
        assert_eq!(sheet(&self.rig).unwrap().replacing(), Some(at));
    }

    /// Reads give `read` from now on.
    fn reads(&self, read: Value) {
        self.rig.service().script.always("session.personas", read);
    }

    fn persona_reads(&self) -> usize {
        self.rig.service().script.persona_reads()
    }

    /// Closes the editor as its person does without saving, and waits for the
    /// list with the personas read again.
    #[track_caller]
    fn comes_back(&mut self) {
        assert!(editor(&self.rig).is_some(), "no editor is open");
        press(&mut self.rig.rt, Key::Escape);
        assert!(editor(&self.rig).is_none(), "the editor stayed");
        self.until_listed();
    }

    #[track_caller]
    fn until_listed(&mut self) {
        self.rig.until("the list again", |rig| {
            sheet(rig).is_some_and(|sheet| sheet.replacing().is_some() && sheet.offers().is_some())
        });
        settle(&mut self.rig.rt, 2);
    }

    /// The quick-session writes this computer received, as [`wrote`] gives a
    /// paired computer's.
    fn stored(&self) -> Vec<(String, Value)> {
        self.rig
            .service()
            .received()
            .into_iter()
            .filter(|got| ["session.open", "session.set_personas"].contains(&got.op.as_str()))
            .map(|got| (got.op, got.body["params"].clone()))
            .collect()
    }

    /// The persona saves this computer's editor service was asked for.
    fn persona_saves(&self) -> Vec<Value> {
        let asked = self.asked.lock().unwrap();
        asked
            .iter()
            .filter(|(op, _)| *op == Op::CorePersonaSave)
            .map(|(_, params)| params.clone())
            .collect()
    }

    /// Whether the form is as it was left: its words, its picks and nothing
    /// sent.
    #[track_caller]
    fn untouched(&self) {
        let form = forms::form(&self.rig.rt.state, self.id).expect("the form");
        assert_eq!(form.words().text, "Hello");
        assert_eq!(form.picks().persona.as_deref(), Some(CODE));
        assert_eq!(self.stored(), [], "something was sent");
    }

    #[track_caller]
    fn says(&self, key: &str, words: &str) {
        let [x, y, w, h] = rect_of(&self.rig.rt, key).unwrap_or_else(|| panic!("{key} drawn"));
        let inside = |[a, b, c, d]: [f32; 4]| {
            a >= x - 0.5 && b >= y - 0.5 && a + c <= x + w + 0.5 && b + d <= y + h + 0.5
        };
        let said: Vec<String> = self
            .rig
            .rt
            .elements()
            .into_iter()
            .filter(|e| !e.exiting && inside(e.rect))
            .filter_map(|e| e.text)
            .collect();
        assert!(said.iter().any(|one| one == words), "{key} says {said:?}");
    }

    /// Saves the three in the draft, which a press on Save sends once.
    #[track_caller]
    fn saves(&mut self, three: [&str; 3]) {
        self.rig
            .service()
            .script
            .queue_altered(Archive::Personas, "set-accepted", |reply| {
                reply["result"]["slots"] = slots_of(three)
            });
        self.reads(read_of(three));
        assert!(takes(&self.rig.rt, SAVE), "Save takes no press");
        settle_gate(&mut self.rig.rt);
        self.clicks(SAVE);
        self.rig
            .until("the sheet closed", |rig| sheet(rig).is_none());
        assert_eq!(self.stored(), [stores(three)]);
    }
}

/// What the editor open over window 1 was opened on.
fn editor(rig: &Rig) -> Option<&Entry> {
    match Shown::peek(&rig.rt.state.windows.first().dialog) {
        Some(Dialog::PersonaEditor(opened)) => Some(opened.entry()),
        _ => None,
    }
}

/// Every opening is of this computer over the connection it has now, and
/// comes back to its caller.
#[track_caller]
fn started(rig: &Rig) -> &Start {
    let entry = editor(rig).expect("the editor");
    assert_eq!(entry.computer.as_str(), THIS_COMPUTER);
    assert_eq!(
        entry.generation,
        Shown::peek(&rig.rt.state.data.persona_list).generation
    );
    assert_eq!(entry.origin, Origin::Caller);
    &entry.start
}

/// The rows of the open menu, top to bottom, as they are spoken.
fn menu(rig: &Rig) -> Vec<(String, Option<String>)> {
    rig.rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter(|e| {
            e.key
                .as_deref()
                .is_some_and(|key| key.starts_with("menu-item-"))
        })
        .map(|e| (e.key.unwrap(), e.label))
        .collect()
}

/// Create from scratch… opens the editor on a new persona. Closed with
/// nothing saved, it gives the list back where it was, with the draft and the
/// message as they were, once the personas were read again. The keyboard is
/// on the line that opened it. Nothing is sent until a new press on Save.
#[test]
fn create_opens_the_editor_and_cancel_comes_back_to_the_list() {
    let mut own = Own::new();
    own.lists(&[(0, FORK)], 2);
    let old = sheet(&own.rig).unwrap().review().expect("a review");
    crate::gate::take_attempted();
    let reads = own.persona_reads();
    focus(&mut own.rig.rt, CREATE);
    press(&mut own.rig.rt, Key::Enter);
    assert_eq!(started(&own.rig), &Start::New);
    assert!(sheet(&own.rig).is_none());
    own.untouched();
    own.rig.settle();
    assert_eq!(own.persona_reads(), reads);

    // Until the read after it answers, nothing can be chosen or saved.
    own.rig.stash();
    press(&mut own.rig.rt, Key::Escape);
    own.rig.until("the read", |rig| rig.stashed() > 0);
    settle(&mut own.rig.rt, 2);
    assert_eq!(sheet(&own.rig).unwrap().replacing(), Some(2));
    assert!(drawn_text(&own.rig.rt, &title("Code and web")));
    assert!(drawn_text(&own.rig.rt, READING_PERSONAS));
    assert_eq!(listed(&own.rig), None);
    assert_eq!(held(&own.rig), [FORK, CODE, WEB]);
    own.clicks(BACK);
    assert_eq!(
        names(&own.rig),
        ["Forked code helper", "Code", "Code and web"]
    );
    assert!(drawn_text(&own.rig.rt, READING_PERSONAS));
    assert!(!takes(&own.rig.rt, SAVE) && !takes(&own.rig.rt, RESTORE));
    assert!(!takes(&own.rig.rt, &replace_key(2)));
    own.rig.rt.update(move |s, tx| {
        assert!(!saves::choose(s, FIRST, 2, CUSTOM), "chosen unread");
        assert!(!saves::press(s, old, tx), "the press reviewed before");
    });
    let late = own.rig.take_stash();
    own.rig.restage(late);
    own.rig.until("Save again", |rig| takes(&rig.rt, SAVE));
    assert_eq!(own.persona_reads(), reads + 1);
    assert_ne!(sheet(&own.rig).unwrap().review(), Some(old));

    // Once more, with the read answered at once.
    own.clicks(&replace_key(2));
    focus(&mut own.rig.rt, CREATE);
    press(&mut own.rig.rt, Key::Enter);
    own.comes_back();
    assert_eq!(focused(&own.rig.rt).as_deref(), Some(CREATE));
    assert_eq!(held(&own.rig), [FORK, CODE, WEB]);
    assert_eq!(
        listed(&own.rig).unwrap(),
        ["Chat", "My code helper", "Z private helper"]
    );
    own.untouched();
    assert!(own.persona_saves().is_empty());
    assert!(crate::gate::take_attempted().is_empty(), "a press was made");
    own.clicks(BACK);
    own.saves([FORK, CODE, WEB]);
}

/// Fork an existing persona… lists what can be copied, by keyboard too, and
/// opens the editor on exactly the one picked. Two of one title say which
/// they are.
#[test]
fn fork_lists_what_can_be_copied_and_opens_the_one_picked() {
    let mut own = Own::new();
    let mut read = personas_of("read-default");
    let twin = read["result"]["candidates"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|one| one["persona"] == "@example/session-search")
        .unwrap();
    twin["eligible"] = json!(true);
    twin.as_object_mut().unwrap().remove("reason");
    own.reads(read);
    own.rig.rt.update({
        let id = own.id;
        move |s, _| forms::read_again(s, id)
    });
    own.rig.settle();
    own.lists(&[], 2);
    focus(&mut own.rig.rt, FORK_LINE);
    press(&mut own.rig.rt, Key::Enter);
    let rows = menu(&own.rig);
    let said: Vec<&str> = rows
        .iter()
        .filter_map(|(_, says)| says.as_deref())
        .collect();
    assert_eq!(
        said,
        [
            "Chat",
            "Code",
            "Code and web",
            "Forked code helper",
            "My code helper, @example/session-custom",
            "My code helper, @example/session-search",
            "Z private helper",
        ]
    );
    assert_eq!(focused(&own.rig.rt).as_deref(), Some(rows[0].0.as_str()));
    // Escape leaves the menu alone; the list and the sheet stay.
    press(&mut own.rig.rt, Key::Escape);
    assert!(menu(&own.rig).is_empty());
    assert_eq!(focused(&own.rig.rt).as_deref(), Some(FORK_LINE));
    assert_eq!(sheet(&own.rig).unwrap().replacing(), Some(2));

    press(&mut own.rig.rt, Key::Enter);
    press(&mut own.rig.rt, Key::Down);
    press(&mut own.rig.rt, Key::Enter);
    let Start::ForkCatalog { release, title } = started(&own.rig) else {
        panic!("not a copy of a Catalog persona");
    };
    assert_eq!(
        (release.name.as_str(), release.version.as_str(), &**title),
        (CODE, "1.0.0", "Code")
    );
    own.comes_back();
    assert_eq!(focused(&own.rig.rt).as_deref(), Some(FORK_LINE));

    own.clicks(FORK_LINE);
    let last = menu(&own.rig).pop().unwrap().0;
    own.clicks(&last);
    let Start::ForkPrivate { slot, title } = started(&own.rig) else {
        panic!("not a copy of a private persona");
    };
    assert_eq!(
        (slot.to_string().as_str(), &**title),
        (PRIVATE, "Z private helper")
    );
    own.untouched();
    assert!(own.persona_saves().is_empty());
}

/// By keys alone to the editor and back, each way. What opened the editor has
/// the keyboard again, then what opened the list, then what opened the sheet,
/// and the message is as it was.
#[test]
fn the_editor_is_reached_and_left_by_keys_alone() {
    let mut own = Own::new();
    crate::gate::take_attempted();
    back_to(&mut own.rig.rt, CHANGE);
    tap(&mut own.rig.rt, Key::Enter);
    tab_to(&mut own.rig.rt, &replace_key(1));
    tap(&mut own.rig.rt, Key::Enter);
    own.until_listed();
    tab_to(&mut own.rig.rt, CREATE);
    tap(&mut own.rig.rt, Key::Enter);
    assert_eq!(started(&own.rig), &Start::New);
    own.comes_back();
    assert!(holds(&own.rig.rt, CREATE), "at {}", at(&own.rig.rt));

    back_to(&mut own.rig.rt, FORK_LINE);
    tap(&mut own.rig.rt, Key::Enter);
    assert!(!menu(&own.rig).is_empty());
    tap(&mut own.rig.rt, Key::Escape);
    assert!(menu(&own.rig).is_empty());
    assert!(holds(&own.rig.rt, FORK_LINE), "at {}", at(&own.rig.rt));
    tap(&mut own.rig.rt, Key::Enter);
    tap(&mut own.rig.rt, Key::Down);
    tap(&mut own.rig.rt, Key::Enter);
    assert!(matches!(started(&own.rig), Start::ForkCatalog { .. }));
    own.comes_back();
    assert!(holds(&own.rig.rt, FORK_LINE), "at {}", at(&own.rig.rt));

    tap(&mut own.rig.rt, Key::Escape);
    assert_eq!(sheet(&own.rig).unwrap().replacing(), None);
    assert!(
        holds(&own.rig.rt, &replace_key(1)),
        "at {}",
        at(&own.rig.rt)
    );
    tap(&mut own.rig.rt, Key::Escape);
    assert!(sheet(&own.rig).is_none());
    assert!(holds(&own.rig.rt, CHANGE), "at {}", at(&own.rig.rt));
    own.untouched();
    assert!(own.persona_saves().is_empty());
    assert!(crate::gate::take_attempted().is_empty());
}

/// A persona saved in the editor is in the list the person comes back to.
/// It is neither chosen nor saved among the three by that: the one press in
/// the editor stored the persona and nothing else.
#[test]
fn a_saved_copy_is_listed_and_chosen_only_by_the_person() {
    let mut own = Own::new();
    own.lists(&[(0, CUSTOM)], 2);
    own.clicks(FORK_LINE);
    let last = menu(&own.rig).pop().unwrap().0;
    own.clicks(&last);
    // Its title is the original's until the person gives it another.
    let name = own
        .rig
        .rt
        .elements()
        .into_iter()
        .filter_map(|e| e.key)
        .find(|key| key.starts_with("persona-editor-") && key.ends_with("-Name"))
        .expect("the copy's name is drawn");
    focus(&mut own.rig.rt, &name);
    press(&mut own.rig.rt, Key::Text("my-copy".into()));
    own.reads(with_copy([CHAT, CODE, WEB]));
    settle_gate(&mut own.rig.rt);
    crate::gate::take_authorized();
    own.clicks("persona-editor-action");
    own.until_listed();
    let saves = own.persona_saves();
    assert_eq!(saves.len(), 1);
    let digest = PRIVATE.split_once('@').unwrap().1;
    assert_eq!(saves[0]["from"], json!({ "digest": digest }));
    assert_eq!(saves[0]["slug"], "my-copy");
    let passed = crate::gate::take_authorized();
    assert_eq!(passed.len(), 1);
    assert_eq!(passed[0].kind, "persona.save");

    assert_eq!(held(&own.rig), [CUSTOM, CODE, WEB]);
    assert!(listed(&own.rig).unwrap().contains(&"My copy".to_owned()));
    own.rig.settle();
    own.untouched();
    assert_eq!(held(&own.rig), [CUSTOM, CODE, WEB]);

    own.clicks(&choose_key(COPY));
    assert_eq!(held(&own.rig), [CUSTOM, CODE, COPY]);
    assert_eq!(own.stored(), []);
    // No recorded receipt names the copy, so only what is sent is checked.
    settle_gate(&mut own.rig.rt);
    own.clicks(SAVE);
    own.rig.until("the save", |rig| {
        rig.service().script.count("session.set_personas") > 0
            || rig
                .service()
                .received()
                .iter()
                .any(|got| got.op == "session.set_personas")
    });
    assert_eq!(own.stored(), [stores([CUSTOM, CODE, COPY])]);
}

/// Another window changed a position the person had left alone while the
/// editor was open. It is not taken as theirs: the row says what it was
/// changed to, Save waits, and its list settles it either way, by the
/// persona saved there or by the one the row still shows. A later read alone
/// settles nothing.
#[test]
fn a_position_changed_while_the_editor_was_open_waits_for_the_person() {
    for (settles, three) in [(WEB, [FORK, CODE, WEB]), (CUSTOM, [FORK, CODE, CUSTOM])] {
        let mut own = Own::new();
        own.lists(&[(0, FORK)], 1);
        own.clicks(CREATE);
        own.reads(read_of([CHAT, CODE, CUSTOM]));
        own.comes_back();
        own.clicks(BACK);
        assert_eq!(held(&own.rig), [FORK, CODE, WEB]);
        own.says(&about_key(2), &changed_words("My code helper"));
        assert_eq!(
            changed_words("My code helper"),
            "Changed elsewhere to My code helper. Replace it."
        );
        assert!(!takes(&own.rig.rt, SAVE), "{settles}: saved unseen");
        let reads = own.persona_reads();
        let id = own.id;
        own.rig.rt.update(move |s, _| forms::read_again(s, id));
        own.rig.settle();
        assert!(own.persona_reads() > reads);
        own.says(&about_key(2), &changed_words("My code helper"));
        assert!(!takes(&own.rig.rt, SAVE), "{settles}: a read settled it");

        // Only the list for the changed position also holds the persona its
        // row still shows.
        own.clicks(&replace_key(0));
        assert_eq!(
            listed(&own.rig).unwrap(),
            ["Chat", "My code helper", "Z private helper"]
        );
        own.clicks(BACK);
        own.clicks(&replace_key(2));
        assert_eq!(
            listed(&own.rig).unwrap(),
            ["Chat", "Code and web", "My code helper", "Z private helper"]
        );
        own.clicks(&choose_key(settles));
        assert_eq!(held(&own.rig), three);
        assert!(!drawn_text(&own.rig.rt, &changed_words("My code helper")));
        own.saves(three);
        own.rig.settle();
        assert_eq!(own.stored().len(), 1);
    }
}

/// A position left alone and not changed stays as the computer has it, also
/// where another was changed; and one changed back is as the person left it.
#[test]
fn a_position_the_computer_still_holds_stays_unchanged() {
    let mut own = Own::new();
    own.lists(&[], 0);
    own.clicks(CREATE);
    own.reads(read_of([CHAT, FORK, WEB]));
    own.comes_back();
    own.clicks(BACK);
    assert_eq!(held(&own.rig), [CHAT, CODE, WEB]);
    own.says(&about_key(1), &changed_words("Forked code helper"));
    own.reads(read_of([CHAT, CODE, WEB]));
    let id = own.id;
    own.rig.rt.update(move |s, _| forms::read_again(s, id));
    own.rig.until("the mark gone", |rig| {
        !drawn_text(&rig.rt, &changed_words("Forked code helper"))
    });
    assert_eq!(names(&own.rig), STARTER_NAMES);
    assert!(!takes(&own.rig.rt, SAVE), "there is nothing to save");
}

/// A persona the person had chosen goes back in the draft only while the
/// computer offers it for quick sessions; otherwise its position needs
/// another.
#[test]
fn a_chosen_persona_no_longer_offered_is_not_put_back() {
    for (problem, change) in [
        (
            Problem::Missing,
            (|list: &mut Vec<Value>| list.retain(|one| one["persona"] != FORK))
                as fn(&mut Vec<Value>),
        ),
        (Problem::Unfit, |list| {
            let gone = list.iter_mut().find(|one| one["persona"] == FORK).unwrap();
            gone["eligible"] = json!(false);
        }),
    ] {
        let mut own = Own::new();
        own.lists(&[(0, FORK), (1, CUSTOM)], 2);
        own.clicks(CREATE);
        let mut read = personas_of("read-default");
        change(read["result"]["candidates"].as_array_mut().unwrap());
        own.reads(read);
        own.comes_back();
        assert_eq!(
            listed(&own.rig).unwrap(),
            ["Chat", "Code", "Z private helper"]
        );
        own.clicks(BACK);
        assert_eq!(held(&own.rig), [FORK, CUSTOM, WEB]);
        own.says(&about_key(0), &problem_words(problem, "this computer"));
        assert!(!takes(&own.rig.rt, SAVE), "{problem:?}");
        own.clicks(&replace_key(0));
        own.clicks(&choose_key(PRIVATE));
        own.saves([PRIVATE, CUSTOM, WEB]);
    }
}

/// The list opens again only over the form it was reached from, on the same
/// computer. Otherwise the editor closes as any other, what the sheet held
/// goes, and the form that shows has the keyboard.
#[test]
fn nothing_opens_again_over_another_form_or_computer() {
    // Another form of the same window.
    let mut own = Own::new();
    own.lists(&[(0, FORK)], 2);
    own.clicks(CREATE);
    let mut other = None;
    own.rig.rt.update(|s, _| other = open_new(s, FIRST));
    let other = other.expect("another form");
    press(&mut own.rig.rt, Key::Escape);
    own.rig.settle();
    assert!(own.rig.rt.state.windows.first().dialog.is_none());
    assert_eq!(shown(&own.rig), Some(other));
    assert_eq!(keyboard(&own.rig.rt), Some(words_key(other)));
    own.untouched();

    // The same form, on another computer.
    let mut own = Own::new();
    let a = own.rig.pair("fa", A);
    serve(&a.script);
    own.rig.ready_paired(A, &a);
    own.lists(&[(0, FORK)], 2);
    own.clicks(CREATE);
    let id = own.id;
    own.rig
        .rt
        .update(move |s, _| forms::pick_computer(s, id, &key(A)));
    press(&mut own.rig.rt, Key::Escape);
    own.rig.settle();
    assert!(own.rig.rt.state.windows.first().dialog.is_none());
    assert_eq!(keyboard(&own.rig.rt), Some(words_key(id)));
    assert_eq!(own.stored(), []);
    assert!(wrote(&a).is_empty());

    // Nor does it by the next editor this window opens and closes.
    let calls = own.asked.lock().unwrap().len();
    own.rig.rt.update(|s, _| {
        let entry = Entry {
            start: Start::New,
            computer: alfonso_core::panes::persona_authoring::ComputerId::new(THIS_COMPUTER),
            generation: Shown::peek(&s.data.persona_list).generation,
            origin: Origin::Catalog,
        };
        persona_editor::open(s, FIRST, entry, None, String::new());
    });
    settle(&mut own.rig.rt, 2);
    assert!(own.asked.lock().unwrap().len() > calls, "its own reads go");
    press(&mut own.rig.rt, Key::Escape);
    own.rig.settle();
    assert!(own.rig.rt.state.windows.first().dialog.is_none());
}

/// The one hook is the caller's alone: an editor opened from the Catalog
/// closes to nothing, even in a window whose sheet waits for one a caller
/// opened, which something else took the place of.
#[test]
fn an_editor_opened_from_the_catalog_closes_as_before() {
    let mut own = Own::new();
    own.lists(&[(0, FORK)], 2);
    own.clicks(CREATE);
    own.rig.rt.update(|s, _| {
        let entry = Entry {
            origin: Origin::Catalog,
            ..match &*s.windows.first().dialog {
                Some(Dialog::PersonaEditor(opened)) => opened.entry().clone(),
                _ => panic!("no editor"),
            }
        };
        persona_editor::open(s, FIRST, entry, None, String::new());
    });
    settle(&mut own.rig.rt, 2);
    let reads = own.persona_reads();
    press(&mut own.rig.rt, Key::Escape);
    own.rig.settle();
    assert!(own.rig.rt.state.windows.first().dialog.is_none());
    assert_eq!(own.persona_reads(), reads);
    own.untouched();
}

/// Where the personas can't be read after the editor, the list says so and
/// Check again reads them once more. The draft waits meanwhile.
#[test]
fn a_failed_read_after_the_editor_can_be_asked_again() {
    let mut own = Own::new();
    own.lists(&[(0, FORK)], 2);
    own.clicks(CREATE);
    own.reads(json!({"result": {}}));
    press(&mut own.rig.rt, Key::Escape);
    let failed = "Couldn\u{2019}t read the personas on this computer.";
    own.rig.until(failed, |rig| drawn_text(&rig.rt, failed));
    assert_eq!(listed(&own.rig), None);
    assert!(element(&own.rig.rt, &choose_key(PRIVATE)).is_none());
    // Forking still can be asked for: what it copies was read before.
    assert!(takes(&own.rig.rt, CREATE));
    own.reads(personas_of("read-default"));
    let reads = own.persona_reads();
    own.clicks(READ_AGAIN);
    own.until_listed();
    assert_eq!(own.persona_reads(), reads + 1);
    assert_eq!(held(&own.rig), [FORK, CODE, WEB]);
    assert!(element(&own.rig.rt, AGAIN).is_none(), "the form's own line");
    own.untouched();
}

/// A save from another window overtakes the read asked for after the editor.
/// Its receipt is no read: the list waits for one asked after it.
#[test]
fn a_save_elsewhere_meanwhile_is_no_read_of_the_personas() {
    let mut own = Own::new();
    let other = second_window(&mut own.rig);
    let second = own
        .rig
        .rt
        .with_window(&other, |rt| {
            let mut id = None;
            rt.update(|s, tx| id = open_new(s, tx.window_key()));
            id.expect("the second window's form")
        })
        .expect("the second window");
    own.rig.settle();
    own.lists(&[(0, FORK)], 1);
    own.clicks(CREATE);
    own.rig.stash();
    press(&mut own.rig.rt, Key::Escape);
    own.rig.until("the read", |rig| rig.stashed() > 0);
    let late = own.rig.take_stash();
    let reads = own.persona_reads();

    let three = [CHAT, CODE, CUSTOM];
    own.rig
        .service()
        .script
        .queue_altered(Archive::Personas, "set-accepted", |reply| {
            reply["result"]["slots"] = slots_of(three);
        });
    own.reads(with_copy(three));
    apart::saved_elsewhere(&mut own.rig, &other, second, three);
    own.rig.until("the save confirmed", |rig| {
        forms::slots(&rig.rt.state, second)
            .is_some_and(|(slots, _)| slots[2].slot.persona == CUSTOM)
    });
    own.rig.frames(3);
    assert_eq!(listed(&own.rig), None, "taken from the receipt");
    // The read the save overtook answers late, and the one after it goes.
    own.rig.restage(late);
    own.rig.until("the list again", |rig| listed(rig).is_some());
    assert!(
        listed(&own.rig).unwrap().contains(&"My copy".to_owned()),
        "taken from a read asked before the save"
    );
    assert_eq!(own.persona_reads(), reads + 1);
    own.clicks(BACK);
    own.says(&about_key(2), &changed_words("My code helper"));
}

/// A copy of a Catalog persona rests on the Catalog's packages and on what
/// is installed here. Both are read while an editor opened from the list is
/// open, and no longer: neither for the form and its sheet, nor after.
#[test]
fn the_catalogs_lists_are_read_only_while_the_editor_is_open() {
    let mut own = Own::new();
    let installed = |own: &Own| {
        let received = own.rig.service().received();
        received
            .iter()
            .filter(|got| got.op == Op::CatalogInstalled.name())
            .count()
    };
    let again = |own: &mut Own| {
        // As Try again in the Catalog asks, for whatever reads its list.
        own.rig
            .rt
            .update(|s, _| Shown::quiet(&mut s.data.cloud_catalog).again = true);
        own.rig.settle();
    };
    own.lists(&[], 2);
    again(&mut own);
    assert_eq!(
        (own.fetched.load(Ordering::SeqCst), installed(&own)),
        (0, 0)
    );
    own.clicks(CREATE);
    own.rig.until("both lists asked for", |rig| {
        rig.service()
            .received()
            .iter()
            .any(|got| got.op == Op::CatalogInstalled.name())
    });
    own.rig.settle();
    let fetched = own.fetched.load(Ordering::SeqCst);
    assert!(fetched > 0, "the Catalog's packages");
    own.comes_back();
    let before = (fetched, installed(&own));
    again(&mut own);
    assert_eq!(
        (own.fetched.load(Ordering::SeqCst), installed(&own)),
        before,
        "read on after the editor closed"
    );
}
