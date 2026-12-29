use serde_json::Value;

use super::*;
use crate::panes::persona_editor::draft::{SourceFacts, alfonso_base};
use crate::panes::persona_editor::lists::{Kind, Served, ServedLists};
use crate::panes::persona_template::options::Form;
use crate::wire::persona_authoring::private::{BaseUpdate, WaitsBecause, read_reply};
use crate::wire::persona_authoring::{Digest, ExactVersion, PackageName};

struct Editor {
    opening: Baseline,
    overview: Draft,
    lists: Lists,
    options: Options,
    instructions: Instructions,
}

impl Editor {
    fn new(start: &Start) -> Self {
        let overview = Draft::new(start, SourceFacts::default());
        Self {
            opening: Baseline::new(start, &overview),
            overview,
            lists: Lists::new(start),
            options: Options::new(start),
            instructions: Instructions::new(start),
        }
    }

    fn differs(&self) -> bool {
        self.opening.differs(
            &self.overview,
            &self.lists,
            &self.options,
            &self.instructions,
        )
    }
}

#[test]
fn text_and_picks_stop_counting_when_restored() {
    let mut editor = Editor::new(&Start::New);
    assert!(!editor.differs());
    for field in [Field::Title, Field::Summary] {
        assert!(editor.overview.set_text(field, " "));
        assert!(editor.differs(), "{field:?}");
        assert!(editor.overview.set_text(field, ""));
        assert!(!editor.differs());
    }
    assert!(editor.instructions.set_text("Review the proposal."));
    assert!(editor.differs());
    assert!(editor.instructions.set_text(""));
    assert!(!editor.differs());
    assert!(editor.overview.set_builds_on(Some(alfonso_base())));
    assert!(editor.differs());
    assert!(editor.overview.set_builds_on(None));
    assert!(!editor.differs());
}

#[test]
fn rows_added_then_removed_stop_counting() {
    let mut editor = Editor::new(&Start::New);
    let served = |id: &str| Served {
        id: id.into(),
        title: id.into(),
        summary: None,
        github: None,
        local: false,
    };
    let offered = ServedLists {
        capabilities: vec![served("editor.direct/v1")],
        skills: vec![served("@example/skill-review")],
        flows: vec![served("@example/flow-tidy")],
    };
    for kind in Kind::ALL {
        let id = offered.of(kind)[0].id.clone();
        assert!(editor.lists.add(kind, std::slice::from_ref(&id), &offered));
        assert!(editor.differs(), "{kind:?}");
        assert!(editor.lists.remove(kind, &id));
        assert!(!editor.differs());
    }
    let mut form = Form::new();
    form.set_title("Review length");
    form.set_id("length");
    form.set_choice_title(0, "Short");
    form.set_choice_id(0, "short");
    form.set_choice_title(1, "Detailed");
    form.set_choice_id(1, "detailed");
    editor.options.apply(&form).unwrap();
    assert!(editor.differs());
}

#[test]
fn a_late_source_read_is_clean_but_does_not_absorb_a_typed_fork_title() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/persona-authoring-v1.1/editor-contract.json"
    ))
    .unwrap();
    let reply = &fixture["samples"]["create-read"]["reply"];
    let digest = Digest::parse(reply["result"]["digest"].as_str().unwrap()).unwrap();
    let read = read_reply(&digest, Ok(reply.to_string().as_bytes()))
        .unwrap()
        .into_base();
    let start = Start::ForkPrivate {
        slot: read.slot(),
        title: "Earlier title".into(),
    };
    for typed in [false, true] {
        let mut editor = Editor::new(&start);
        if typed {
            assert!(editor.overview.set_text(Field::Title, "My copy"));
        }
        assert_eq!(editor.differs(), typed);
        editor.overview.load_source(&read);
        editor.opening.overview.load_source(&read);
        editor.lists.load(read.body());
        editor.options.load(read.body());
        editor.instructions.load(read.prompt());
        editor.opening.load_body(read.body());
        editor.opening.load_prompt(read.prompt());
        assert_eq!(editor.differs(), typed);
        editor.overview.set_text(Field::Title, "Earlier title copy");
        assert!(!editor.differs());
        assert!(editor.lists.remove(Kind::Tools, "editor.direct/v1"));
        assert!(editor.differs());
    }
}

/// Taking the newer version of the base is a change closing would lose.
#[test]
fn taking_a_newer_base_counts_as_a_change() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/persona-authoring-v1.6/save-ops.json"
    ))
    .unwrap();
    let reply = &fixture["samples"]["read-renewed"]["reply"];
    let digest = Digest::parse(reply["result"]["digest"].as_str().unwrap()).unwrap();
    let read = read_reply(&digest, Ok(reply.to_string().as_bytes()))
        .unwrap()
        .into_base();
    let mut editor = Editor::new(&Start::Edit {
        slot: read.slot(),
        title: read.title().into(),
    });
    editor.overview.load(&read);
    editor.opening.overview.load(&read);
    editor.lists.load(read.body());
    editor.options.load(read.body());
    editor.instructions.load(read.prompt());
    editor.opening.load_body(read.body());
    editor.opening.load_prompt(read.prompt());
    assert!(!editor.differs());
    let update = BaseUpdate {
        package: PackageName::parse("@fixture/persona-coach").unwrap(),
        from: ExactVersion::parse("1.1.0").unwrap(),
        to: ExactVersion::parse("2.0.0").unwrap(),
        reason: WaitsBecause::MajorVersion,
    };
    assert!(editor.overview.take_base(&update));
    assert!(editor.differs());
    assert!(editor.overview.keep_base());
    assert!(!editor.differs(), "back on the version it had");
}
