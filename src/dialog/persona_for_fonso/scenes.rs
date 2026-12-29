//! Sample data for drawing the editor without connecting or saving.

use alfonso_core::wire::agent_details::{Persona, PersonaSource};
use serde_json::{Value, json};

use super::*;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("persona-for-fonso-about", |s| {
        about(s, false);
    }),
    ("persona-for-fonso-instructions", |s| editor(s, false)),
    ("persona-for-fonso-long", |s| editor(s, true)),
];

const INSTRUCTIONS: &str = "Start each morning with the three things that need my attention.\n\nWhen I ask for a decision, recommend an option and say why. Keep a note of what we decide.\n\nAsk before sending an email or changing a calendar event.";

pub(super) fn about(s: &mut App, long: bool) -> (String, String, Persona) {
    crate::dialog::details::scenes::start(s, false, long);
    let agent = s
        .model
        .agents
        .iter_mut()
        .find(|agent| {
            agent.name
                == if long {
                    "AnAlfonsoWithAVeryLongId"
                } else {
                    "Clio"
                }
        })
        .expect("details sample agent");
    if long {
        agent.name = "MiraWithAnExtraordinarilyLongUnbrokenNameThatNeedsRoom".into();
    } else {
        agent.name = "Mira".into();
    }
    let persona = Persona {
        id: "@example/persona-coach".into(),
        title: if long {
            "AssistantWithAnExtraordinarilyLongUnbrokenNameThatNeedsRoom"
        } else {
            "Assistant"
        }
        .into(),
        source: PersonaSource::Catalog {
            package: "@example/persona-coach".into(),
            version: "1.0.0".into(),
        },
    };
    let (id, name) = (agent.id.clone(), agent.name.clone());
    s.data
        .details
        .by_agent
        .get_mut(&id)
        .expect("details sample")
        .persona = Some(persona.clone());
    s.data.persona_list.for_fonso = Some(Method::Together);
    (id, name, persona)
}

pub(super) fn recorded(name: &str) -> Value {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../fixtures/persona-authoring-v1.6/save-for-agent.json"
    ))
    .expect("samples are JSON");
    fixture["samples"][name].clone()
}

pub(super) fn original(persona: &Persona) -> Value {
    let copy = recorded("copy-catalog-persona");
    let params = &copy["request"]["params"];
    json!({"result": {
        "name": params["from"]["name"], "version": params["from"]["version"],
        "title": persona.title, "prompt": params["prompt"], "summary": params["summary"],
        "body": params["body"], "requires": params["requires"],
    }})
}

fn editor(s: &mut App, long: bool) {
    let (agent, name, persona) = about(s, long);
    let source = Source::of(&persona).expect("sample persona has a source");
    let loaded = source
        .loaded(&agent, Ok(original(&persona).to_string().as_bytes()))
        .expect("sample reads");
    let list = alfonso_core::wire::persona_authoring::private::list_reply(Ok(recorded(
        "list-after-refusal",
    )["reply"]
        .to_string()
        .as_bytes()))
    .expect("recorded list reads");
    let origin = At::of(s, &agent).expect("sample agent lives here");
    let window = s.windows.first_id();
    s.cover_with_reader(
        window,
        Dialog::PersonaForFonso(Box::new(Opened {
            id: "instructions-scene".into(),
            agent,
            name,
            origin: origin.clone(),
            source,
            ready: Some(Ready {
                read_at: origin,
                loaded,
                list,
            }),
            edit: TextEdit::new(INSTRUCTIONS),
            stage: Stage::Ready,
            problem: None,
        })),
        None,
    );
}
