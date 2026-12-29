//! New persona and Fork the whole way in a window, over a service that
//! answers as Agent Coordination does (`persona-authoring/v2`): what each
//! tab shows once its reads are answered, what the person changes, and the
//! one save that carries it.

use alfonso_core::panes::persona_editor::draft::Field;
use alfonso_core::panes::persona_editor::lists::Kind;
use alfonso_core::panes::persona_editor::{Entry, Origin, Start, Tab};
use alfonso_core::wire::persona_authoring::private::ForkedFrom;
use alfonso_core::wire::persona_authoring::{ExactVersion, PackageName};
use subc_protocol::ErrorBody;

use super::*;
use crate::dialog::persona_editor::{ACTION_KEY, Opened as Editor, held_mut, pick_tab};

const CONFIGURATION: &str =
    include_str!("../../../../fixtures/agent-configuration-v1.12/samples.json");

/// What the service has of Code 2.0.0, as `persona.read` gives a Catalog
/// persona.
fn code() -> Value {
    json!({
        "body": {
            "activation": [{"contexts": [{"harness": "any", "model_family": "any"}],
                "target": "agent"}],
            "capabilities": [
                {"capability": "code.read/v1", "need": "mandatory"},
                {"capability": "web.search/v1", "delivery": "direct", "need": "optional"},
            ],
            "flows": [], "implements": ["prefrontal/persona@1"], "prompt": "PROMPT.md",
            "routing": {"eq": 90, "iq": 100}, "skills": [],
        },
        "extends": null, "message_tool_snapshot": {}, "name": CODE,
        "prompt": "Work with the files.", "requires": {"packages": {}},
        "summary": "Works with files.", "title": "Code", "version": "2.0.0",
    })
}

/// Stands the service in: it keeps no state, and answers every read as
/// often as it is asked. `source` answers the read of what a copy starts
/// from.
fn service(rt: &mut Runtime<App>, source: Result<Value, CallError>) -> Sent {
    let sent: Sent = Rc::default();
    let record = sent.clone();
    let source = RefCell::new(Some(source));
    rt.update(move |s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            let saved_as = params["slug"]
                .as_str()
                .map(|slug| format!("local:persona-{slug}"));
            record.borrow_mut().push((op, params));
            let reply = match op {
                Op::CoreAgentConfiguration => {
                    let samples: Value = serde_json::from_str(CONFIGURATION).unwrap();
                    samples["catalog_persona_checked_served"]["reply"].clone()
                }
                Op::CorePersonaList => json!({"result": {"personas": []}}),
                Op::CorePersonaRead => match source.borrow_mut().take() {
                    Some(Err(error)) => return Err(error),
                    Some(Ok(_)) | None => json!({"result": code()}),
                },
                _ => json!({"result": {"digest": NEWER, "name": saved_as, "version": 1}}),
            };
            Ok(serde_json::to_vec(&reply).unwrap())
        }));
    });
    let _ = crate::gate::take_authorized();
    sent
}

fn open(rt: &mut Runtime<App>, start: Start) {
    rt.update(move |s, _| {
        let entry = Entry {
            start,
            computer: ComputerId::new(HERE),
            generation: s.data.persona_list.generation,
            origin: Origin::Catalog,
        };
        let window = s.windows.first_id();
        crate::dialog::persona_editor::open(s, window, entry, Some("Studio".into()), String::new());
    });
    settle(rt, 6);
}

fn fork() -> Start {
    Start::ForkCatalog {
        release: ForkedFrom {
            name: PackageName::parse(CODE).unwrap(),
            version: ExactVersion::parse("2.0.0").unwrap(),
        },
        title: "Code".into(),
    }
}

fn edit(rt: &mut Runtime<App>, change: impl FnOnce(&mut Editor)) {
    let (window, token) = (window(rt), editor_token(rt));
    rt.update(move |s, _| change(held_mut(s, window, token).expect("the editor is open")));
    settle(rt, 4);
}

fn show(rt: &mut Runtime<App>, tab: Tab) {
    let (window, token) = (window(rt), editor_token(rt));
    rt.update(move |s, _| pick_tab(s, window, token, tab));
    settle(rt, 4);
}

/// The one save among what was sent.
fn save_of(sent: &Sent) -> Value {
    let saves: Vec<Value> = sent
        .borrow()
        .iter()
        .filter(|(op, _)| *op == Op::CorePersonaSave)
        .map(|(_, params)| params.clone())
        .collect();
    assert_eq!(saves.len(), 1, "one save");
    saves[0].clone()
}

fn named(editor: &mut Editor) {
    assert!(editor.draft.set_text(Field::Title, "My code"));
}

/// A fork shows everything its source has, takes a change in each part, and
/// is saved by one request that names the source and carries the whole
/// content.
#[test]
fn a_fork_shows_its_sources_content_and_saves_what_was_changed() {
    let mut rt = scene("persona-editor-update", SIZE);
    let sent = service(&mut rt, Ok(code()));
    open(&mut rt, fork());
    let read = sent
        .borrow()
        .iter()
        .find(|(op, _)| *op == Op::CorePersonaRead)
        .map(|(_, params)| params.clone());
    assert_eq!(read, Some(json!({"name": CODE, "version": "2.0.0"})));
    let lists: Vec<Value> = sent
        .borrow()
        .iter()
        .filter(|(op, _)| *op == Op::CoreAgentConfiguration)
        .map(|(_, params)| params.clone())
        .collect();
    assert_eq!(
        lists,
        [json!({"newPersona": true})],
        "what may be added follows from the base, and Code has none"
    );
    assert!(shows(&rt, "Works with files."));
    show(&mut rt, Tab::Tools);
    assert!(
        shows(&rt, "Code reading"),
        "the service's name, not the tag"
    );
    show(&mut rt, Tab::Advanced);
    assert!(!shows(&rt, "Reading what Code is made of\u{2026}"));

    edit(&mut rt, |editor| {
        named(editor);
        assert!(editor.draft.set_text(Field::Summary, "Mine."));
        assert!(editor.lists.remove(Kind::Tools, "web.search/v1"));
        assert!(editor.instructions.rules.set_text("Work carefully."));
    });
    press(&mut rt, ACTION_KEY);
    settle(&mut rt, 6);
    let mut save = save_of(&sent);
    let request_key = save.as_object_mut().unwrap().remove("request_key");
    assert!(request_key.is_some_and(|key| !key.as_str().unwrap().is_empty()));
    assert_eq!(
        save,
        json!({
            "body": {
                "activation": [{"contexts": [{"harness": "any", "model_family": "any"}],
                    "target": "agent"}],
                "capabilities": [{"capability": "code.read/v1", "need": "mandatory"}],
                "flows": [], "implements": ["prefrontal/persona@1"], "prompt": "PROMPT.md",
                "routing": {"eq": 90, "iq": 100}, "skills": [],
            },
            "from": {"name": CODE, "version": "2.0.0"},
            "prompt": "Work carefully.", "requires": {"packages": {}}, "slug": "my-code",
            "summary": "Mine.", "title": "My code",
        })
    );
    assert!(!editor_open(&rt), "the copy was made");
    assert!(shows(&rt, "My code saved"));
    assert!(shows(
        &rt,
        "Your copy is saved on this computer. No Fonso uses it yet."
    ));
    let serial = serial(&rt);
    press(&mut rt, &key(serial, "give"));
    settle(&mut rt, 3);
    assert!(
        rt.state.windows.first().menu.is_some(),
        "Give opens a Fonso picker"
    );
}

#[test]
fn a_saved_persona_can_open_new_fonso_without_sending_anything() {
    let mut rt = scene("persona-copy-saved", SIZE);
    let _ = crate::gate::take_authorized();
    let serial = serial(&rt);
    press(&mut rt, &key(serial, "hire"));
    settle(&mut rt, 3);
    assert!(matches!(
        rt.state.windows.first().dialog.as_ref(),
        Some(Dialog::Commands(_))
    ));
    assert!(crate::gate::take_authorized().is_empty());
}

/// A source that can't be read says so on every tab, is read again on the
/// person's press only, and doesn't stand in the way of an exact copy.
#[test]
fn a_fork_whose_source_couldnt_be_read_says_so_and_reads_it_again_on_a_press() {
    let refused = || CallError::Module(ErrorBody::new("persona_body_invalid", "unreadable"));
    let failed = "What Code is made of couldn\u{2019}t be read. Save copy copies it as it is.";
    let mut rt = scene("persona-editor-update", SIZE);
    let sent = service(&mut rt, Err(refused()));
    open(&mut rt, fork());
    for tab in Tab::ALL {
        show(&mut rt, tab);
        assert!(shows(&rt, failed), "{tab:?}");
    }
    let reads = |sent: &Sent| {
        sent.borrow()
            .iter()
            .filter(|(op, _)| *op == Op::CorePersonaRead)
            .count()
    };
    assert_eq!(reads(&sent), 1, "nothing is read again by itself");
    let again = format!("persona-editor-{}-read-again", editor_token(&rt).0);
    press(&mut rt, &again);
    settle(&mut rt, 6);
    assert_eq!(reads(&sent), 2);
    show(&mut rt, Tab::Tools);
    assert!(!shows(&rt, failed));
    assert!(shows(&rt, "Code reading"));

    let mut rt = scene("persona-editor-update", SIZE);
    let sent = service(&mut rt, Err(refused()));
    open(&mut rt, fork());
    edit(&mut rt, named);
    press(&mut rt, ACTION_KEY);
    settle(&mut rt, 6);
    let mut save = save_of(&sent);
    save.as_object_mut().unwrap().remove("request_key");
    assert_eq!(
        save,
        json!({
            "from": {"name": CODE, "version": "2.0.0"}, "slug": "my-code", "title": "My code",
        })
    );
}

/// A source that needs a package this computer lacks names it: an exact
/// copy would be refused for the same reason, so none is promised.
#[test]
fn a_fork_whose_source_needs_a_missing_package_names_it() {
    let mut refusal = ErrorBody::new("persona_dependency_missing", "missing");
    refusal.detail = Some(json!({"package": "@cortexkit/flow-board-tidy", "version": "^9.0.0"}));
    let mut rt = scene("persona-editor-update", SIZE);
    let _sent = service(&mut rt, Err(CallError::Module(refusal)));
    open(&mut rt, fork());
    assert!(shows(
        &rt,
        "Code needs @cortexkit/flow-board-tidy, which isn\u{2019}t installed on this computer. \
         Install it in Catalog, then try again."
    ));
    assert!(!shows(
        &rt,
        "What Code is made of couldn\u{2019}t be read. Save copy copies it as it is."
    ));
}

/// A new persona that builds on nothing is offered this computer's tools,
/// and is created with what was added.
#[test]
fn a_new_persona_without_a_base_adds_a_tool_and_is_created() {
    let mut rt = scene("persona-editor-update", SIZE);
    let sent = service(&mut rt, Ok(code()));
    open(&mut rt, Start::New);
    edit(&mut rt, |editor| {
        named(editor);
        assert!(editor.draft.set_text(Field::Summary, "Mine."));
        assert!(editor.instructions.rules.set_text("Work carefully."));
        let offered = editor.inputs.offered.clone();
        let tool = offered.of(Kind::Tools)[0].id.clone();
        assert!(editor.lists.add(Kind::Tools, &[tool], &offered));
    });
    press(&mut rt, ACTION_KEY);
    settle(&mut rt, 6);
    let save = save_of(&sent);
    assert_eq!(save.get("from"), None);
    assert_eq!(save["title"], json!("My code"));
    assert_eq!(save["capabilities"].as_array().map(Vec::len), Some(1));
    assert!(!editor_open(&rt), "the persona was made");
}
