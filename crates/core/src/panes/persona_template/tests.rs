//! The options rules, read without a window: what each way into the editor
//! starts with, the Add option form and its checks, changing an option in
//! place, the options a base gives, and which options the instructions
//! read. The base's options and the usage come from the pinned
//! persona-authoring-v1.1 recordings.

use serde_json::Value;

use super::options::{
    BaseOption, Form, Inherited, Options, Problem, Usage, Use, choices_words, default_words,
    valid_id,
};
use crate::panes::persona_editor::Start;
use crate::panes::persona_editor::draft::alfonso_base;
use crate::wire::persona_authoring::preview::{CompiledOptions, Origin, Outcome};
use crate::wire::persona_authoring::private::ForkedFrom;
use crate::wire::persona_authoring::{
    Base, Body, Choice, Digest, ExactVersion, OptionDef, PackageName, SlotReference, Slug,
};

const TAGGED: &str = include_str!("../../../../../fixtures/persona-authoring-v1.1/preview.json");

fn recorded(case: &str) -> Value {
    let recordings: Value = serde_json::from_str(TAGGED).unwrap();
    recordings["samples"][case]["reply"]["result"].clone()
}

fn edit() -> Start {
    Start::Edit {
        slot: SlotReference {
            slug: Slug::parse("reviewer").unwrap(),
            digest: Digest::parse(&"a".repeat(64)).unwrap(),
        },
        title: "Reviewer".into(),
    }
}

fn fork() -> Start {
    Start::ForkCatalog {
        release: ForkedFrom {
            name: PackageName::parse("@cortexkit/persona-code").unwrap(),
            version: ExactVersion::parse("2.0.0").unwrap(),
        },
        title: "Code".into(),
    }
}

fn body(options: Vec<OptionDef>, extends: Option<Base>) -> Body {
    Body {
        capabilities: vec![],
        extends,
        flows: vec![],
        options,
        prompt: "prompt.md".into(),
        skills: vec![],
        unshown: Default::default(),
    }
}

fn choice(id: &str, title: &str) -> Choice {
    Choice {
        id: id.into(),
        message_tool: None,
        title: title.into(),
    }
}

/// Answer length.
fn answer_length() -> OptionDef {
    OptionDef {
        default: "brief".into(),
        id: "length".into(),
        title: "Answer length".into(),
        values: vec![choice("brief", "Brief"), choice("detailed", "Detailed")],
    }
}

/// The form filled in.
fn filled() -> Form {
    let mut form = Form::new();
    form.set_title("Answer length");
    form.set_id("length");
    for (at, (title, id)) in [("Brief", "brief"), ("Detailed", "detailed")]
        .into_iter()
        .enumerate()
    {
        form.set_choice_title(at, title);
        form.set_choice_id(at, id);
    }
    form
}

fn new_options() -> Options {
    Options::new(&Start::New)
}

/// The base's options as the recording of an edit on Fonso base lists
/// them, beside the edited persona's own `stored_local`.
fn recompiled() -> CompiledOptions {
    serde_json::from_value(recorded("recompiled-edit")["options"].clone()).unwrap()
}

#[test]
fn a_new_persona_starts_with_no_options_and_none_is_added_for_it() {
    let options = new_options();
    assert!(options.known() && options.editable());
    assert_eq!(options.own(), Some(&[][..]));
    assert_eq!(options.rows(), Some(vec![]));
    assert_eq!(options.revision(), 0);
    // Building on Fonso base adds no option of the persona's own either:
    // the base's own options are only shown, once a preview lists them.
    assert_eq!(options.inherited(Some(Some(&alfonso_base()))), None);
}

#[test]
fn a_copys_options_come_from_its_sources_read_once() {
    let mut options = Options::new(&fork());
    assert!(!options.known() && !options.editable());
    assert_eq!(options.rows(), None);
    assert_eq!(options.apply(&filled()), Err(Problem::Gone));
    assert!(options.load(&body(vec![answer_length()], None)));
    assert!(options.editable());
    assert!(!options.load(&body(vec![], None)));
    assert_eq!(options.revision(), 0);
}

#[test]
fn an_edits_options_come_from_its_read_once() {
    let mut options = Options::new(&edit());
    assert!(!options.known() && !options.editable());
    assert_eq!(options.apply(&filled()), Err(Problem::Gone));
    assert!(options.load(&body(vec![answer_length()], None)));
    assert!(options.editable());
    assert_eq!(options.own(), Some(&[answer_length()][..]));
    // A second read changes nothing the person may have changed since.
    assert!(!options.load(&body(vec![], None)));
    assert_eq!(options.own(), Some(&[answer_length()][..]));
    assert_eq!(options.revision(), 0);
}

#[test]
fn add_option_defines_the_title_id_choices_and_default() {
    let mut options = new_options();
    let mut form = filled();
    assert_eq!(form.default_choice(), Some(0));
    assert!(form.set_default(1));
    assert!(!form.set_default(1), "the same default again is no change");
    assert!(!form.set_default(2), "there is no third choice");
    assert_eq!(options.apply(&form), Ok("length".into()));
    let mut detailed = answer_length();
    detailed.default = "detailed".into();
    assert_eq!(options.own(), Some(&[detailed][..]));
    assert_eq!(options.revision(), 1);

    let rows = options.rows().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Answer length");
    assert_eq!(rows[0].choices, "Brief  \u{b7}  Detailed");
    assert_eq!(rows[0].default, "Default: Detailed");
    assert_eq!(rows[0].used, Use::Unknown, "no preview has said");
    assert_eq!(default_words("Brief"), "Default: Brief");
    assert_eq!(choices_words(["A", "B", "C"]), "A  \u{b7}  B  \u{b7}  C");
}

#[test]
fn titles_are_trimmed_and_a_choice_added_takes_its_place_at_the_end() {
    let mut options = new_options();
    let mut form = filled();
    form.set_title("  Answer length ");
    let third = form.add_choice();
    assert_eq!(third, 2);
    form.set_choice_title(third, " Exhaustive");
    form.set_choice_id(third, "exhaustive");
    options.apply(&form).unwrap();
    let held = options.get("length").unwrap();
    assert_eq!(held.title, "Answer length");
    assert_eq!(
        held.values,
        [
            choice("brief", "Brief"),
            choice("detailed", "Detailed"),
            choice("exhaustive", "Exhaustive"),
        ]
    );
}

#[test]
fn the_form_waits_until_it_defines_a_usable_option() {
    let options = new_options();
    let check = |form: &Form| form.check(&options).map(|_| ());
    assert_eq!(check(&Form::new()), Err(Problem::NoTitle));

    let mut form = filled();
    form.set_title("   ");
    assert_eq!(check(&form), Err(Problem::NoTitle));

    let mut form = filled();
    form.set_id("");
    assert_eq!(check(&form), Err(Problem::NoId));
    for bad in [
        "Length",
        "1length",
        "_length",
        "answer-length",
        "answer length",
        "l\u{e9}n",
    ] {
        form.set_id(bad);
        assert_eq!(check(&form), Err(Problem::BadId), "{bad:?}");
    }
    form.set_id("answer_length2");
    assert_eq!(check(&form), Ok(()));

    let mut form = filled();
    assert!(form.remove_choice(1));
    assert_eq!(check(&form), Err(Problem::TooFewChoices));

    let mut form = filled();
    form.set_choice_title(1, " ");
    assert_eq!(check(&form), Err(Problem::ChoiceUntitled));

    let mut form = filled();
    form.set_choice_id(1, "");
    assert_eq!(check(&form), Err(Problem::ChoiceNoId));
    form.set_choice_id(1, "Detailed");
    assert_eq!(check(&form), Err(Problem::BadChoiceId));
    form.set_choice_id(1, "brief");
    assert_eq!(check(&form), Err(Problem::ChoiceIdTwice));

    // Only problems the person can't see by looking have a sentence.
    for (problem, shown) in [
        (Problem::NoTitle, false),
        (Problem::NoId, false),
        (Problem::BadId, true),
        (Problem::IdTaken, true),
        (Problem::TooFewChoices, false),
        (Problem::ChoiceUntitled, false),
        (Problem::ChoiceNoId, false),
        (Problem::BadChoiceId, true),
        (Problem::ChoiceIdTwice, true),
        (Problem::Gone, false),
    ] {
        assert_eq!(problem.words().is_some(), shown, "{problem:?}");
    }
    assert!(valid_id("while_working") && valid_id("a") && !valid_id(""));
}

#[test]
fn a_wrong_or_taken_id_is_said_as_soon_as_it_is_typed() {
    let mut options = new_options();
    options.apply(&filled()).unwrap();
    let mut form = Form::new();
    assert_eq!(form.said(&options), None, "empty fields say nothing");
    form.set_id("length");
    assert_eq!(form.check(&options), Err(Problem::NoTitle));
    assert_eq!(form.said(&options), Problem::IdTaken.words());
    form.set_id("Length");
    assert_eq!(form.said(&options), Problem::BadId.words());
    form.set_id("size");
    assert_eq!(form.said(&options), None);
    form.set_choice_id(0, "big");
    form.set_choice_id(1, "big");
    assert_eq!(form.said(&options), Problem::ChoiceIdTwice.words());
    form.set_choice_id(1, "Big");
    assert_eq!(form.said(&options), Problem::BadChoiceId.words());
    // A kept option's own id is not taken by itself.
    let kept = Form::of(options.get("length").unwrap());
    assert_eq!(kept.said(&options), None);
}

#[test]
fn an_id_another_option_has_is_taken() {
    let mut options = new_options();
    options.apply(&filled()).unwrap();
    assert_eq!(options.apply(&filled()), Err(Problem::IdTaken));
    assert_eq!(options.own().unwrap().len(), 1);

    // An id the base gives is taken too: a base's option is never
    // shadowed by the persona's own.
    let mut options = Options::new(&edit());
    options.load(&body(vec![], Some(alfonso_base())));
    options.set_inherited(Some(Inherited::from_preview(
        alfonso_base(),
        &recompiled(),
        &[],
    )));
    let mut form = filled();
    form.set_id("reply_style");
    assert_eq!(options.apply(&form), Err(Problem::IdTaken));
    assert_eq!(options.revision(), 0);
}

#[test]
fn changing_an_option_keeps_its_id_and_its_place() {
    let mut options = Options::new(&edit());
    let tone = OptionDef {
        default: "warm".into(),
        id: "tone".into(),
        title: "Tone".into(),
        values: vec![choice("warm", "Warm"), choice("plain", "Plain")],
    };
    options.load(&body(vec![answer_length(), tone.clone()], None));
    let mut form = Form::of(options.get("length").unwrap());
    assert_eq!(form.editing(), Some("length"));
    assert!(!form.id_editable());
    assert!(!form.set_id("size"), "a kept option's id never changes");
    assert_eq!(form.id(), "length");
    // The same option again is no change.
    assert_eq!(options.apply(&form), Ok("length".into()));
    assert_eq!(options.revision(), 0);

    form.set_title("Length of answers");
    form.set_choice_title(0, "Short");
    assert!(form.remove_choice(1));
    let added = form.add_choice();
    form.set_choice_title(added, "Thorough");
    form.set_choice_id(added, "thorough");
    form.set_default(added);
    assert_eq!(options.apply(&form), Ok("length".into()));
    assert_eq!(options.revision(), 1);
    let ids: Vec<&str> = options
        .own()
        .unwrap()
        .iter()
        .map(|option| option.id.as_str())
        .collect();
    assert_eq!(ids, ["length", "tone"], "nothing removed or moved");
    assert_eq!(
        options.get("length").unwrap(),
        &OptionDef {
            default: "thorough".into(),
            id: "length".into(),
            title: "Length of answers".into(),
            values: vec![choice("brief", "Short"), choice("thorough", "Thorough")],
        }
    );
    assert_eq!(options.get("tone"), Some(&tone));
}

#[test]
fn a_form_for_an_option_that_is_gone_changes_nothing() {
    let mut options = Options::new(&edit());
    options.load(&body(vec![answer_length()], None));
    let mut form = Form::of(&answer_length());
    form.set_title("Size");
    let mut other = Options::new(&edit());
    other.load(&body(vec![], None));
    assert_eq!(other.apply(&form), Err(Problem::Gone));
    assert_eq!(other.own(), Some(&[][..]));
    assert_eq!(other.revision(), 0);
}

#[test]
fn a_choice_naming_a_tool_keeps_its_id_and_stays() {
    let mut options = Options::new(&edit());
    let replies = OptionDef {
        default: "say".into(),
        id: "replies".into(),
        title: "Replies".into(),
        values: vec![
            Choice {
                id: "say".into(),
                message_tool: Some("say".into()),
                title: "While working".into(),
            },
            choice("quiet", "Quietly"),
        ],
    };
    options.load(&body(vec![replies.clone()], None));
    let mut form = Form::of(&replies);
    assert!(form.choices()[0].fixed() && !form.choices()[1].fixed());
    assert!(!form.can_remove(0) && !form.remove_choice(0));
    assert!(!form.set_choice_id(0, "speak"));
    assert!(form.set_choice_title(0, "Answers while working"));
    assert_eq!(options.apply(&form), Ok("replies".into()));
    let held = options.get("replies").unwrap();
    assert_eq!(held.values[0].message_tool.as_deref(), Some("say"));
    assert_eq!(held.values[0].id, "say");
    assert_eq!(held.values[0].title, "Answers while working");
}

#[test]
fn removing_a_choice_keeps_the_default_on_the_same_choice() {
    let mut form = filled();
    let third = form.add_choice();
    form.set_default(2);
    assert!(form.remove_choice(0));
    assert_eq!(form.default_choice(), Some(1), "still the third choice");
    assert!(form.remove_choice(1));
    assert_eq!(form.default_choice(), Some(0), "the first choice left");
    assert!(form.remove_choice(0));
    assert_eq!(form.default_choice(), None);
    assert!(!form.remove_choice(0));
    assert_eq!(third, 2);
}

#[test]
fn alfonso_bases_replies_option_is_shown_as_its_own() {
    let own = vec![OptionDef {
        default: "yes".into(),
        id: "stored_local".into(),
        title: "Stored local".into(),
        values: vec![choice("yes", "Yes"), choice("no", "No")],
    }];
    let inherited = Inherited::from_preview(alfonso_base(), &recompiled(), &own);
    let groups = inherited.groups();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].caption(), "From Fonso base");
    assert_eq!(
        groups[0].note(),
        "Fonso base defines these choices. You can add options of your own."
    );
    assert_eq!(
        groups[0].options,
        [&BaseOption {
            id: "reply_style".into(),
            title: "Replies".into(),
            choices: vec![
                "Answers while working".into(),
                "Answers at the end of the turn".into()
            ],
            default: "Answers while working".into(),
            from: Origin::parse("@cortexkit/persona-base"),
        }]
    );

    // The persona's own options are never among its base's, even when the
    // caller didn't say they were its own.
    let unlisted = Inherited::from_preview(alfonso_base(), &recompiled(), &[]);
    assert_eq!(unlisted.groups()[0].options.len(), 1);
}

#[test]
fn a_base_the_service_cant_name_is_said_so() {
    let compiled: CompiledOptions =
        serde_json::from_value(recorded("stored-closure")["options"].clone()).unwrap();
    let own = vec![OptionDef {
        default: "yes".into(),
        id: "stored_local".into(),
        title: "Stored local".into(),
        values: vec![choice("yes", "Yes"), choice("no", "No")],
    }];
    let inherited = Inherited::from_preview(alfonso_base(), &compiled, &own);
    let groups = inherited.groups();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].caption(), "From its base");
    let ids: Vec<&str> = groups[0]
        .options
        .iter()
        .map(|option| option.id.as_str())
        .collect();
    assert_eq!(ids, ["reply_style", "retired_base_option"]);

    let other = Base::Catalog(PackageName::parse("@acme/persona-desk").unwrap());
    let named = Inherited::new(
        other.clone(),
        vec![BaseOption {
            id: "tone".into(),
            title: "Tone".into(),
            choices: vec!["Warm".into()],
            default: "Warm".into(),
            from: Origin::parse("@acme/persona-desk"),
        }],
    );
    assert_eq!(named.groups()[0].caption(), "From @acme/persona-desk");
    assert_eq!(named.of(), &other);
}

#[test]
fn a_bases_options_show_only_for_the_base_they_were_read_for() {
    let mut options = new_options();
    let inherited = Inherited::from_preview(alfonso_base(), &recompiled(), &[]);
    options.set_inherited(Some(inherited.clone()));
    let alfonso = alfonso_base();
    assert_eq!(options.inherited(Some(Some(&alfonso))), Some(&inherited));
    assert_eq!(options.inherited(Some(None)), None, "no base now");
    let other = Base::Catalog(PackageName::parse("@acme/persona-desk").unwrap());
    assert_eq!(options.inherited(Some(Some(&other))), None);
    assert_eq!(options.inherited(None), None, "nothing says the base");

    // An edit's draft doesn't know its base; the read of the edited
    // version does.
    let mut options = Options::new(&edit());
    options.set_inherited(Some(inherited.clone()));
    assert_eq!(options.inherited(None), None);
    options.load(&body(vec![], Some(alfonso_base())));
    assert_eq!(options.inherited(None), Some(&inherited));
    assert_eq!(options.inherited(Some(None)), None);
}

#[test]
fn a_preview_says_which_options_the_instructions_read() {
    let reply = recorded("selected-option");
    let ids =
        |member: &str| -> Vec<String> { serde_json::from_value(reply[member].clone()).unwrap() };
    let rendered = Outcome::Rendered {
        instructions: reply["instructions"].as_str().unwrap().into(),
        referenced: ids("referenced"),
        unreferenced: ids("unreferenced"),
    };
    let usage = Usage::of(&rendered).unwrap();
    assert_eq!(usage.of_option("length"), Use::Used);
    assert_eq!(usage.of_option("unused"), Use::NotUsed);
    assert_eq!(usage.of_option("added_since"), Use::Unknown);

    let unparsed = Outcome::Diagnosed {
        errors: vec![],
        referenced: None,
        unreferenced: None,
    };
    assert_eq!(Usage::of(&unparsed), None);
    let diagnosed = Outcome::Diagnosed {
        errors: vec![],
        referenced: Some(vec!["length".into()]),
        unreferenced: Some(vec![]),
    };
    assert_eq!(
        Usage::of(&diagnosed).unwrap().of_option("length"),
        Use::Used
    );

    let mut options = new_options();
    let mut form = filled();
    form.set_id("unused");
    options.apply(&form).unwrap();
    assert_eq!(options.used("unused"), Use::Unknown);
    options.set_usage(Some(usage));
    assert_eq!(options.rows().unwrap()[0].used, Use::NotUsed);
    options.set_usage(None);
    assert_eq!(options.used("unused"), Use::Unknown);
}

// --- The instructions and Insert condition --------------------------------------------

/// The rules of the Instructions tab and its Insert condition dialog: what
/// each way into the editor starts with, wrapping a selection, the tags
/// the editor colours, and the dialog's form.
mod instructions {
    use super::super::condition::{
        Condition, Inserted, Instructions, Refused, if_tag, persona_title, preview_title,
        skipped_words, tags, wrap,
    };
    use super::{answer_length, body, choice, edit, fork, new_options};
    use crate::panes::persona_editor::Start;
    use crate::panes::persona_template::options::Options;
    use crate::wire::persona_authoring::OptionDef;

    /// The instructions.
    const DRAWN: &str = "Review the proposed changes against the project guidelines.\n\
        Read the files you need. Do not edit them.\n\
        \n\
        Start with the most important finding. For each finding, name the file,\n\
        describe the effect and suggest a test. If you find no issues, say so.\n\
        \n\
        Include an example for each finding.";
    const EXAMPLE: &str = "Include an example for each finding.";

    fn drawn() -> Instructions {
        let mut instructions = Instructions::new(&edit());
        assert!(instructions.load(DRAWN));
        instructions
    }

    /// An edit's options with Answer length.
    fn with_length() -> Options {
        let mut options = Options::new(&edit());
        assert!(options.load(&body(vec![answer_length()], None)));
        options
    }

    fn example() -> std::ops::Range<usize> {
        let start = DRAWN.find(EXAMPLE).unwrap();
        start..start + EXAMPLE.len()
    }

    #[test]
    fn each_way_into_the_editor_starts_its_instructions_as_its_save_takes_them() {
        let new = Instructions::new(&Start::New);
        assert_eq!(new.text(), Some(""));
        assert!(new.known() && new.editable());

        // A copy's come from the read of its source, once.
        let mut copy = Instructions::new(&fork());
        assert!(!copy.known() && !copy.editable());
        assert!(!copy.set_text("Too early."));
        assert!(copy.load("The source's own."));
        assert!(!copy.load("A second read."));
        assert!(copy.set_text("Changed."));
        assert_eq!(copy.text(), Some("Changed."));

        // An edit's come from the read of the version it edits, once.
        let mut edited = Instructions::new(&edit());
        assert!(!edited.known() && !edited.editable());
        assert!(!edited.set_text("Too early."));
        assert!(edited.load(DRAWN));
        assert!(!edited.load("A second read."));
        assert_eq!(edited.text(), Some(DRAWN));
        assert!(edited.editable());
        assert_eq!(edited.revision(), 0, "loading isn't a change");
    }

    #[test]
    fn typing_changes_the_text_and_counts_each_change_once() {
        let mut instructions = drawn();
        assert!(!instructions.set_text(DRAWN), "the same text is no change");
        assert_eq!(instructions.revision(), 0);
        assert!(instructions.set_text("Shorter."));
        assert_eq!(instructions.text(), Some("Shorter."));
        assert_eq!(instructions.revision(), 1);
    }

    #[test]
    fn a_whole_line_is_wrapped_in_tags_on_lines_of_their_own_as_drawn() {
        let (text, inserted) = wrap(DRAWN, example(), "length", "detailed");
        let expected = DRAWN.replace(
            EXAMPLE,
            "{% if options.length == \"detailed\" %}\n\
             Include an example for each finding.\n\
             {% endif %}",
        );
        assert_eq!(text, expected);
        let start = example().start;
        assert_eq!(&text[inserted.body.clone()], EXAMPLE);
        assert_eq!(
            &text[inserted.whole.clone()],
            &expected[start..],
            "the whole insert runs to the end tag"
        );
        assert_eq!(inserted.whole.start, start);
    }

    #[test]
    fn a_line_selected_with_its_line_break_keeps_the_break_after_the_end_tag() {
        let text = "First.\nSecond.\nThird.";
        let (wrapped, inserted) = wrap(text, 7..15, "length", "brief");
        assert_eq!(
            wrapped,
            "First.\n{% if options.length == \"brief\" %}\nSecond.\n{% endif %}\nThird."
        );
        assert_eq!(&wrapped[inserted.body], "Second.");
    }

    #[test]
    fn several_whole_lines_are_wrapped_as_one_block() {
        let text = "One.\nTwo.\nThree.\n";
        let (wrapped, _) = wrap(text, 0..9, "length", "detailed");
        assert_eq!(
            wrapped,
            "{% if options.length == \"detailed\" %}\nOne.\nTwo.\n{% endif %}\nThree.\n"
        );
    }

    #[test]
    fn text_inside_a_line_is_wrapped_on_its_line_so_the_lines_around_it_stay() {
        let text = "Be brief. Add examples.\nNext.";
        let (wrapped, inserted) = wrap(text, 10..23, "length", "detailed");
        assert_eq!(
            wrapped,
            "Be brief. {% if options.length == \"detailed\" %}Add examples.{% endif %}\nNext."
        );
        assert_eq!(&wrapped[inserted.body], "Add examples.");
    }

    #[test]
    fn nothing_selected_inserts_an_empty_block_at_the_cursor() {
        // On an empty line: a block with a line inside to write on.
        let text = "Above.\n\nBelow.";
        let (wrapped, inserted) = wrap(text, 7..7, "length", "detailed");
        assert_eq!(
            wrapped,
            "Above.\n{% if options.length == \"detailed\" %}\n\n{% endif %}\nBelow."
        );
        assert_eq!(inserted.body.clone().count(), 0);
        assert_eq!(
            &wrapped[..inserted.body.start],
            "Above.\n{% if options.length == \"detailed\" %}\n"
        );
        // In empty instructions too.
        let (wrapped, _) = wrap("", 0..0, "length", "brief");
        assert_eq!(
            wrapped,
            "{% if options.length == \"brief\" %}\n\n{% endif %}"
        );
        // Inside a line, the tags meet on that line.
        let (wrapped, inserted) = wrap("Say so.", 3..3, "length", "brief");
        assert_eq!(
            wrapped,
            "Say{% if options.length == \"brief\" %}{% endif %} so."
        );
        let open = if_tag("length", "brief").len();
        assert_eq!(inserted.body, 3 + open..3 + open);
    }

    #[test]
    fn an_id_is_written_so_it_reads_back_as_itself() {
        assert_eq!(
            if_tag("length", "detailed"),
            "{% if options.length == \"detailed\" %}"
        );
        // Ids kept before the editor's own id rule, or from another tool,
        // can hold anything the service allows.
        assert_eq!(
            if_tag("answer length", "say \"hi\" \\ wave"),
            "{% if options[\"answer length\"] == \"say \\\"hi\\\" \\\\ wave\" %}"
        );
    }

    #[test]
    fn the_editor_colours_whole_tags_only() {
        let text = "A {{ model.provider }} and {% if x %}b{% endif %} {# note #} {not} {% open";
        let found: Vec<&str> = tags(text).into_iter().map(|range| &text[range]).collect();
        assert_eq!(
            found,
            [
                "{{ model.provider }}",
                "{% if x %}",
                "{% endif %}",
                "{# note #}"
            ]
        );
        assert!(tags("No tags { here }.").is_empty());
        assert!(tags("").is_empty());
        // Words in other scripts around a tag keep their boundaries.
        let text = "Ünïcode {% if x %}ok";
        let start = text.find('{').unwrap();
        let found = tags(text);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0], start..start + 10);
        assert_eq!(&text[start..start + 10], "{% if x %}");
    }

    #[test]
    fn the_dialog_starts_on_the_first_option_and_its_first_choice_besides_the_default() {
        let instructions = drawn();
        let options = with_length();
        let form = Condition::new(&instructions, &options, example()).unwrap();
        assert_eq!(form.selected(), EXAMPLE);
        assert_eq!((form.option(), form.choice()), ("length", "detailed"));
        assert_eq!(form.titles(&options), Some(("Answer length", "Detailed")));
        assert_eq!(
            form.skipped(&options).as_deref(),
            Some("For Brief, the instructions will skip this sentence.")
        );
        // A selection made from its end back is the same selection.
        let backwards = example().end..example().start;
        assert_eq!(
            Condition::new(&instructions, &options, backwards),
            Some(form)
        );
    }

    #[test]
    fn the_dialog_opens_only_on_instructions_that_may_change_and_an_option_to_test() {
        let options = with_length();
        assert!(Condition::new(&Instructions::new(&fork()), &options, 0..0).is_none());
        assert!(Condition::new(&Instructions::new(&edit()), &options, 0..0).is_none());
        assert!(Condition::new(&drawn(), &new_options(), 0..0).is_none());
        assert!(Condition::new(&drawn(), &options, 0..DRAWN.len() + 1).is_none());
        // A selection that splits a character isn't a selection of the text.
        let mut accented = Instructions::new(&Start::New);
        accented.set_text("é");
        assert!(Condition::new(&accented, &options, 0..1).is_none());
        assert!(Condition::new(&accented, &options, 0..2).is_some());
        // An option with no choice can't be tested.
        let mut empty = Options::new(&edit());
        empty.load(&body(
            vec![OptionDef {
                default: String::new(),
                id: "empty".into(),
                title: "Empty".into(),
                values: vec![],
            }],
            None,
        ));
        assert!(Condition::new(&drawn(), &empty, 0..0).is_none());
    }

    /// Answer length and Tone, the second with three choices.
    fn two_options() -> Options {
        let tone = OptionDef {
            default: "plain".into(),
            id: "tone".into(),
            title: "Tone".into(),
            values: vec![
                choice("plain", "Plain"),
                choice("warm", "Warm"),
                choice("formal", "Formal"),
            ],
        };
        let mut options = Options::new(&edit());
        options.load(&body(vec![answer_length(), tone], None));
        options
    }

    #[test]
    fn the_person_picks_an_option_and_a_choice_by_title() {
        let options = two_options();
        let mut form = Condition::new(&drawn(), &options, example()).unwrap();
        let titles: Vec<&str> = form
            .options(&options)
            .iter()
            .map(|option| option.title.as_str())
            .collect();
        assert_eq!(titles, ["Answer length", "Tone"]);

        assert!(form.pick_option(&options, "tone"));
        assert_eq!((form.option(), form.choice()), ("tone", "warm"));
        assert_eq!(
            form.skipped(&options).as_deref(),
            Some("For Plain and Formal, the instructions will skip this sentence.")
        );
        assert!(!form.pick_option(&options, "tone"), "already picked");
        assert!(!form.pick_option(&options, "missing"));
        assert!(form.pick_choice(&options, "plain"));
        assert_eq!(form.titles(&options), Some(("Tone", "Plain")));
        assert!(!form.pick_choice(&options, "plain"));
        assert!(
            !form.pick_choice(&options, "detailed"),
            "not a choice of Tone"
        );
        assert_eq!(form.choice(), "plain");
    }

    #[test]
    fn the_skipped_sentence_names_every_other_choice() {
        assert_eq!(skipped_words(&[]), None);
        assert_eq!(
            skipped_words(&["A", "B", "C"]).as_deref(),
            Some("For A, B and C, the instructions will skip this sentence.")
        );
        // With nothing selected, there is no sentence to skip.
        let options = with_length();
        let form = Condition::new(&drawn(), &options, 3..3).unwrap();
        assert_eq!(form.skipped(&options), None);
    }

    #[test]
    fn insert_wraps_the_selection_in_the_instructions_once() {
        let mut instructions = drawn();
        let options = with_length();
        let form = Condition::new(&instructions, &options, example()).unwrap();
        let inserted = form.insert(&mut instructions, &options).unwrap();
        let (expected, expected_at) = wrap(DRAWN, example(), "length", "detailed");
        assert_eq!(instructions.text(), Some(expected.as_str()));
        assert_eq!(inserted, expected_at);
        assert_eq!(instructions.revision(), 1);
        // The same form again finds the instructions moved on: nothing is
        // wrapped twice.
        assert_eq!(
            form.insert(&mut instructions, &options),
            Err(Refused::Moved)
        );
        assert_eq!(instructions.text(), Some(expected.as_str()));
    }

    #[test]
    fn insert_changes_nothing_when_the_instructions_changed_since_the_dialog_opened() {
        let mut instructions = drawn();
        let options = with_length();
        let form = Condition::new(&instructions, &options, example()).unwrap();
        instructions.set_text(&DRAWN.replace("Review", "Check"));
        let before = instructions.clone();
        assert_eq!(
            form.insert(&mut instructions, &options),
            Err(Refused::Moved)
        );
        assert_eq!(instructions, before);
    }

    #[test]
    fn insert_changes_nothing_when_the_picked_choice_is_no_longer_defined() {
        let mut instructions = drawn();
        let options = with_length();
        let form = Condition::new(&instructions, &options, example()).unwrap();
        let mut renamed = Options::new(&edit());
        let mut length = answer_length();
        length.values[1].id = "long".into();
        renamed.load(&body(vec![length], None));
        assert_eq!(form.insert(&mut instructions, &renamed), Err(Refused::Gone));
        assert_eq!(
            form.insert(&mut instructions, &new_options()),
            Err(Refused::Gone)
        );
        assert_eq!(instructions.text(), Some(DRAWN));
        assert_eq!(instructions.revision(), 0);
    }

    #[test]
    fn insert_changes_nothing_in_instructions_that_cannot_change() {
        let options = with_length();
        let form = Condition::new(&drawn(), &options, example()).unwrap();
        let mut copy = Instructions::new(&fork());
        assert_eq!(form.insert(&mut copy, &options), Err(Refused::NotEditable));
        assert_eq!(copy.text(), None);
    }

    #[test]
    fn the_preview_is_titled_by_the_persona() {
        assert_eq!(persona_title(&edit()), Some("Reviewer"));
        assert_eq!(persona_title(&fork()), Some("Code"));
        assert_eq!(persona_title(&Start::New), None);
        assert_eq!(
            preview_title("Reviewer"),
            "Preview Reviewer\u{2019}s instructions"
        );
        assert_eq!(preview_title("  "), "Preview the instructions");
    }

    #[test]
    fn inserted_ranges_point_into_the_new_text() {
        let (text, Inserted { whole, body }) = wrap("x", 0..1, "length", "brief");
        assert_eq!(&text[whole], text.as_str());
        assert_eq!(&text[body], "x");
    }
}

/// Insert value, Insert condition on served inputs and the list of
/// template inputs, from the pinned persona-authoring-v1.1 vocabulary and
/// the context keys of its sample-context recording.
mod vocabulary {
    use serde_json::{Value as Json, json};

    use super::super::condition::{Instructions, Refused};
    use super::super::vocabulary::{
        Guard, Input, Row, Rows, Served, Value, child_path, filled_in_words, group_words,
        missing_words, sentence_around, type_words,
    };
    use super::{TAGGED, answer_length, body, edit, recorded};
    use crate::panes::persona_template::options::Options;
    use crate::wire::persona_authoring::preview::{ContextKeys, Target, Vocabulary};

    /// The v1.2 recordings whose vocabularies name their words: each
    /// entry's title and group, and the groups in order.
    const NAMED: &str = include_str!("../../../../../fixtures/persona-authoring-v1.2/preview.json");

    /// The vocabulary for template kind `kind` in the recordings `file`.
    fn vocabulary_in(file: &str, kind: &str) -> Vocabulary {
        let recordings: Json = serde_json::from_str(file).unwrap();
        serde_json::from_value(recordings["vocabularies"][kind].clone()).unwrap()
    }

    fn vocabulary(kind: &str) -> Vocabulary {
        vocabulary_in(NAMED, kind)
    }

    fn keys() -> ContextKeys {
        serde_json::from_value(recorded("sample-context")["context_keys"].clone()).unwrap()
    }

    fn head() -> Served {
        Served::new(Target::Head, vocabulary("head"), keys())
    }

    fn with_length() -> Options {
        let mut options = Options::new(&edit());
        assert!(options.load(&body(vec![answer_length()], None)));
        options
    }

    fn instructions(text: &str) -> Instructions {
        let mut instructions = Instructions::new(&edit());
        assert!(instructions.load(text));
        instructions
    }

    fn range_of(text: &str, part: &str) -> std::ops::Range<usize> {
        let start = text.find(part).unwrap();
        start..start + part.len()
    }

    /// A vocabulary of the entries `entries`, as a service writes one.
    fn served_of(entries: Json) -> Served {
        let vocabulary = serde_json::from_value(json!({
            "entries": entries,
            "key_rules": {},
            "undefined_rule": "",
        }))
        .unwrap();
        Served::new(Target::Head, vocabulary, keys())
    }

    fn entry(pattern: &str, kind: &str) -> Json {
        json!({
            "pattern": pattern, "type": kind, "nullable": false,
            "can_be_undefined": false, "kinds": ["head"],
        })
    }

    #[test]
    fn the_served_groups_titles_and_order_are_taken_as_served() {
        let served = head();
        let named = vocabulary("head");
        assert!(
            named
                .entries
                .iter()
                .all(|entry| entry.title.is_some() && entry.category.is_some())
        );
        let titles: Vec<String> = served.groups().into_iter().map(|g| g.title).collect();
        assert_eq!(
            titles,
            [
                "This Fonso",
                "User profile",
                "Model",
                "Harness",
                "Tools and capabilities",
                "Persona options",
                "Project and computer",
                "Threads and limits",
                "Settings",
                "Worker templates",
                "Template helpers",
            ]
        );
        let model = served
            .groups()
            .into_iter()
            .find(|g| g.id == "model")
            .unwrap();
        assert_eq!(group_words(&served, &model), "The model this chat runs on.");
        // Each value written out in full takes its entry's served words; a
        // placeholder filled with a served key is named after the key.
        for offer in served.offers(&Options::new(&edit())) {
            if offer.key.is_some() {
                continue;
            }
            let entry = named
                .entries
                .iter()
                .find(|entry| entry.pattern == offer.path)
                .unwrap();
            assert_eq!(Some(&offer.title), entry.title.as_ref(), "{}", offer.path);
            assert_eq!(
                Some(&offer.group),
                entry.category.as_ref(),
                "{}",
                offer.path
            );
        }
    }

    /// A reply from a service that doesn't name its words yet (the
    /// persona-authoring-v1.1 bytes) labels through the fallback words, and
    /// reads exactly as the named reply does.
    #[test]
    fn an_older_reply_labels_its_paths_through_the_fallback_words() {
        for (kind, target) in [
            ("head", Target::Head),
            ("quick_session", Target::QuickSession),
        ] {
            let older = vocabulary_in(TAGGED, kind);
            assert!(older.categories.is_none());
            assert!(
                older
                    .entries
                    .iter()
                    .all(|e| e.title.is_none() && e.category.is_none())
            );
            let older = Served::new(target, older, keys());
            let named = Served::new(target, vocabulary(kind), keys());
            assert_eq!(older.groups(), named.groups(), "{kind}");
            let options = with_length();
            let words = |served: &Served| -> Vec<(String, String, String)> {
                served
                    .offers(&options)
                    .into_iter()
                    .map(|o| (o.path, o.title, o.group))
                    .collect()
            };
            assert_eq!(words(&older), words(&named), "{kind}");
        }
    }

    #[test]
    fn only_what_is_served_is_offered_and_unnamed_paths_show_themselves() {
        let served = served_of(json!([
            entry("model", "map"),
            entry("model.provider", "string"),
            entry("weather.sky", "string"),
            entry("range", "function"),
        ]));
        let offers = served.offers(&Options::new(&edit()));
        let paths: Vec<(&str, &str, &str)> = offers
            .iter()
            .map(|o| (o.path.as_str(), o.title.as_str(), o.group.as_str()))
            .collect();
        assert_eq!(
            paths,
            [
                ("model.provider", "Provider", "model"),
                ("weather.sky", "weather.sky", "weather")
            ]
        );
        let groups = served.groups();
        let weather = groups.iter().find(|g| g.id == "weather").unwrap();
        assert_eq!(weather.title, "weather");
        assert_eq!(group_words(&served, weather), "weather.sky");
    }

    #[test]
    fn served_titles_groups_and_order_win_over_the_fallback_words() {
        let vocabulary: Vocabulary = serde_json::from_value(json!({
            "categories": [
                {"id": "model", "title": "The model", "summary": "Which model runs."},
                {"id": "agent", "title": "This Fonso", "summary": "Who runs it."},
            ],
            "entries": [
                {"pattern": "agent.name", "type": "string", "nullable": true,
                 "can_be_undefined": false, "kinds": ["head"], "title": "Fonso name",
                 "category": "agent"},
                {"pattern": "model.provider", "type": "string", "nullable": false,
                 "can_be_undefined": false, "kinds": ["head"], "title": "Who serves it",
                 "category": "model"},
            ],
            "key_rules": {},
            "undefined_rule": "",
        }))
        .unwrap();
        let served = Served::new(Target::Head, vocabulary, keys());
        let groups: Vec<(String, Option<String>)> = served
            .groups()
            .into_iter()
            .map(|g| (g.title, g.summary))
            .collect();
        assert_eq!(
            groups,
            [
                ("The model".into(), Some("Which model runs.".into())),
                ("This Fonso".into(), Some("Who runs it.".into())),
            ]
        );
        let offers = served.offers(&Options::new(&edit()));
        assert_eq!(offers[0].title, "Who serves it");
        assert_eq!(offers[1].title, "Fonso name");
    }

    #[test]
    fn a_served_title_or_group_is_never_null() {
        for member in ["title", "category"] {
            let mut written = entry("model.id", "string");
            written[member] = Json::Null;
            let read: Result<Vocabulary, _> = serde_json::from_value(json!({
                "entries": [written], "key_rules": {}, "undefined_rule": "",
            }));
            assert!(read.is_err(), "{member}");
        }
    }

    #[test]
    fn entries_follow_the_template_kind_previewed() {
        let mut worker_only = entry("demand.iq", "number");
        worker_only["kinds"] = json!(["catalog_worker"]);
        let served = served_of(json!([entry("model.id", "string"), worker_only]));
        let offers = served.offers(&Options::new(&edit()));
        assert_eq!(offers.len(), 1);
        assert_eq!(offers[0].path, "model.id");
        assert!(served.groups().iter().all(|g| g.id != "worker"));
    }

    #[test]
    fn placeholders_take_the_served_keys_and_the_authors_options() {
        let offers = head().offers(&with_length());
        let paths: Vec<&str> = offers.iter().map(|o| o.path.as_str()).collect();
        assert!(paths.contains(&"options.length"));
        assert!(paths.contains(&"tools.web_search"));
        assert!(paths.contains(&"mcp[\"linear-team\"]"));
        assert!(paths.contains(&"harness.capabilities.enqueue_native"));
        assert!(!paths.iter().any(|p| p.contains('<') || p.contains("**")));
        assert!(!paths.contains(&"model") && !paths.contains(&"range"));
        let tool = offers
            .iter()
            .find(|o| o.path == "tools.web_search")
            .unwrap();
        assert_eq!(tool.title, "Web search");
        let option = offers.iter().find(|o| o.path == "options.length").unwrap();
        assert_eq!(
            (option.title.as_str(), option.group.as_str()),
            ("Answer length", "options")
        );
        assert_eq!(child_path("options", "my id"), "options[\"my id\"]");
    }

    #[test]
    fn the_served_input_names_are_used_for_the_computer_and_worker_inputs() {
        let offers = head().offers(&Options::new(&edit()));
        for path in [
            "env.os",
            "env.locale",
            "env.timezone",
            "user.time_zone",
            "demand.iq",
            "demand.eq",
        ] {
            assert!(offers.iter().any(|o| o.path == path), "{path}");
        }
    }

    #[test]
    fn a_value_always_there_is_written_as_it_is() {
        let served = head();
        let offers = served.offers(&Options::new(&edit()));
        let provider = offers.iter().find(|o| o.path == "model.provider").unwrap();
        assert_eq!(provider.guard(), None);
        assert_eq!(type_words(provider), "Text");
        assert_eq!(
            filled_in_words(&provider.title),
            "The actual provider is filled in when the persona runs."
        );
        let text = "Answer as provider X.";
        let at = text.find('X').unwrap();
        let mut held = instructions(text);
        let mut form = Value::new(&held, at..at + 1).unwrap();
        assert!(form.pick_group("model"));
        assert_eq!(form.picked(&offers).unwrap().path, "model.provider");
        let snippet = form.snippet(text, form.picked(&offers).unwrap()).unwrap();
        assert_eq!(snippet.text, "{{ model.provider }}");
        form.insert(&mut held, &offers).unwrap();
        assert_eq!(
            held.text(),
            Some("Answer as provider {{ model.provider }}.")
        );
    }

    #[test]
    fn a_missing_value_leaves_out_the_whole_sentence_as_the_optional_state_draws() {
        let served = head();
        let offers = served.offers(&Options::new(&edit()));
        let text = "Read the files.\nWork in the project folder.\nSay so.";
        let mut held = instructions(text);
        let mut form = Value::new(&held, range_of(text, "the project folder")).unwrap();
        assert!(form.set_query("folder"));
        let shown: Vec<&str> = form
            .shown(&offers)
            .iter()
            .map(|o| o.path.as_str())
            .collect();
        assert_eq!(shown, ["project.root"]);
        assert_eq!(form.marked(&offers), Some("project"));
        let root = form.picked(&offers).unwrap();
        assert_eq!(type_words(root), "May be missing");
        assert_eq!(missing_words(&root.title), "If there is no project folder");
        assert_eq!(root.guard().as_deref(), Some("project.root is defined"));
        assert_eq!(form.guard(), Guard::Sentence);
        let snippet = form.snippet(text, root).unwrap();
        assert_eq!(
            snippet.text,
            "{% if project.root is defined %}\nWork in {{ project.root }}.\n{% endif %}"
        );
        assert_eq!(&snippet.text[snippet.value.clone()], "{{ project.root }}");
        form.insert(&mut held, &offers).unwrap();
        assert_eq!(
            held.text(),
            Some(
                "Read the files.\n{% if project.root is defined %}\nWork in {{ project.root }}.\n{% endif %}\nSay so."
            )
        );
    }

    #[test]
    fn only_the_value_or_a_sentence_inside_a_line_can_be_left_out() {
        let offers = head().offers(&Options::new(&edit()));
        let text = "Be brief. Work in the folder now. Then stop.";
        let held = instructions(text);
        let mut form = Value::new(&held, range_of(text, "the folder")).unwrap();
        form.set_query("project folder");
        let root = form.picked(&offers).unwrap();
        assert_eq!(
            form.snippet(text, root).unwrap().text,
            "{% if project.root is defined %}Work in {{ project.root }} now.{% endif %}"
        );
        assert!(form.set_guard(Guard::Value));
        assert_eq!(
            form.snippet(text, root).unwrap().text,
            "{% if project.root is defined %}{{ project.root }}{% endif %}"
        );
        assert_eq!(sentence_around(text, range_of(text, "Be brief.")), 0..9);
    }

    #[test]
    fn a_guard_tests_each_path_above_that_may_be_missing_and_an_empty_value() {
        let offers = head().offers(&Options::new(&edit()));
        let zone = offers.iter().find(|o| o.path == "user.time_zone").unwrap();
        assert_eq!(
            zone.guard().as_deref(),
            Some("user is defined and user.time_zone is defined and user.time_zone is not none")
        );
        let name = offers.iter().find(|o| o.path == "agent.name").unwrap();
        assert_eq!(name.guard().as_deref(), Some("agent.name is not none"));
        assert_eq!(type_words(name), "May be empty");
    }

    #[test]
    fn an_availability_sentence_is_kept_as_served() {
        let served = Served::new(Target::QuickSession, vocabulary("quick_session"), keys());
        let offers = served.offers(&Options::new(&edit()));
        let provider = offers.iter().find(|o| o.path == "model.provider").unwrap();
        assert_eq!(
            provider.availability.as_deref(),
            Some("Quick sessions don't supply this value; check it with `is defined`.")
        );
    }

    #[test]
    fn a_search_shows_matches_from_every_group_and_a_group_press_clears_it() {
        let offers = head().offers(&with_length());
        let held = instructions("x");
        let mut form = Value::new(&held, 0..0).unwrap();
        form.set_query("time zone");
        let shown: Vec<&str> = form
            .shown(&offers)
            .iter()
            .map(|o| o.path.as_str())
            .collect();
        assert_eq!(shown, ["user.time_zone", "env.timezone"]);
        assert!(form.pick("env.timezone"));
        assert_eq!(form.marked(&offers), Some("project"));
        assert!(form.pick_group("model"));
        assert_eq!(form.query(), "");
        assert_eq!(form.shown(&offers).len(), 4);
        // With no group picked, the first with a value shows: This Fonso.
        let fresh = Value::new(&held, 0..0).unwrap();
        assert_eq!(fresh.picked(&offers).unwrap().path, "agent.name");
    }

    #[test]
    fn insert_value_drawn_before_the_instructions_changed_writes_nothing() {
        let offers = head().offers(&Options::new(&edit()));
        let mut held = instructions("Work here.");
        let form = Value::new(&held, 5..9).unwrap();
        assert!(held.set_text("Work there."));
        assert_eq!(form.insert(&mut held, &offers), Err(Refused::Moved));
        assert_eq!(held.text(), Some("Work there."));
    }

    fn model_rows(text: &str, served: &Served) -> Rows {
        let options = Options::new(&edit());
        let held = instructions(text);
        let mut rows = Rows::new(&held, served, &options, range_of(text, "Include")).unwrap();
        assert!(rows.add(served, &options));
        assert!(rows.add(served, &options));
        for (at, (path, value)) in [
            ("model.provider", "openai"),
            ("model.id", "gpt-6.2-sol"),
            ("model.variant", "xhigh"),
        ]
        .into_iter()
        .enumerate()
        {
            rows.set_input(at, Input::Value(path.into()));
            rows.set_value(at, value);
        }
        rows
    }

    #[test]
    fn model_provider_and_effort_conditions_write_the_served_paths_as_drawn() {
        let served = head();
        let options = Options::new(&edit());
        let text = "Include";
        let rows = model_rows(text, &served);
        assert_eq!(
            rows.open_tag(&served, &options).as_deref(),
            Some(
                "{% if model.provider == \"openai\" and model.id == \"gpt-6.2-sol\"\n    and model.variant == \"xhigh\" %}"
            )
        );
        let mut any = rows.clone();
        any.set_any(true);
        any.set_negated(0, true);
        assert!(
            any.open_tag(&served, &options)
                .unwrap()
                .starts_with("{% if model.provider != \"openai\" or model.id")
        );
        let mut held = instructions(text);
        rows.insert(&mut held, &served, &options).unwrap();
        assert!(held.text().unwrap().ends_with("%}\nInclude\n{% endif %}"));
    }

    #[test]
    fn a_tool_condition_tests_the_served_tool_and_adds_nothing_else() {
        let served = head();
        let options = Options::new(&edit());
        let kinds = served.kinds();
        let tools = kinds.iter().find(|k| k.parent == "tools").unwrap();
        assert_eq!(
            (tools.title.as_str(), tools.keys.as_slice()),
            ("Tool", &["web_search".to_owned()][..])
        );
        let text = "Check version numbers with web search.";
        let mut held = instructions(text);
        let mut rows = Rows::new(&held, &served, &options, 0..text.len()).unwrap();
        rows.set_input(
            0,
            Input::Presence {
                parent: "tools".into(),
                key: "web_search".into(),
            },
        );
        rows.insert(&mut held, &served, &options).unwrap();
        assert_eq!(
            held.text(),
            Some("{% if tools.web_search %}\nCheck version numbers with web search.\n{% endif %}")
        );
        rows.set_negated(0, true);
        assert_eq!(
            rows.open_tag(&served, &options).as_deref(),
            Some("{% if not tools.web_search %}")
        );
        // A tool the context didn't serve can't be tested.
        rows.set_input(
            0,
            Input::Presence {
                parent: "tools".into(),
                key: "absent".into(),
            },
        );
        assert_eq!(rows.open_tag(&served, &options), None);
    }

    #[test]
    fn a_condition_waits_for_a_value_of_its_type() {
        let served = head();
        let options = Options::new(&edit());
        let held = instructions("x");
        let mut rows = Rows::new(&held, &served, &options, 0..1).unwrap();
        assert_eq!(rows.open_tag(&served, &options), None, "nothing typed");
        rows.set_input(0, Input::Value("demand.iq".into()));
        rows.set_value(0, "high");
        assert_eq!(rows.open_tag(&served, &options), None, "not a number");
        rows.set_value(0, "3");
        assert_eq!(
            rows.open_tag(&served, &options).as_deref(),
            Some("{% if demand.iq == 3 %}")
        );
        rows.set_value(0, "say \"hi\"");
        rows.set_input(0, Input::Value("env.os".into()));
        assert_eq!(
            rows.rows()[0],
            Row {
                input: Input::Value("env.os".into()),
                negated: false,
                value: String::new()
            }
        );
        assert!(!rows.remove(0), "the last condition stays");
    }

    #[test]
    fn insert_condition_drawn_before_the_instructions_changed_wraps_nothing() {
        let served = head();
        let options = Options::new(&edit());
        let rows = model_rows("Include", &served);
        let mut held = instructions("Include");
        assert!(held.set_text("Include more"));
        assert_eq!(
            rows.insert(&mut held, &served, &options),
            Err(Refused::Moved)
        );
        assert_eq!(held.text(), Some("Include more"));
    }
}

/// The preview's rules: the request built from the editor's parts, what
/// a comparison offers and sets, the lines a pair marks, the sample
/// setup's settings, and where a template problem points. The problems
/// come from the pinned persona-authoring-v1.1 recordings.
mod preview {
    use serde_json::{Value, json};

    use super::{TAGGED, choice, edit, recorded};
    use crate::panes::persona_authoring::{Dimension, Side};
    use crate::panes::persona_editor::Start;
    use crate::panes::persona_editor::draft::{Draft, Field, SourceFacts, alfonso_base};
    use crate::panes::persona_editor::lists::Lists;
    use crate::panes::persona_template::condition::Instructions;
    use crate::panes::persona_template::options::Options;
    use crate::panes::persona_template::preview::*;
    use crate::wire::persona_authoring::preview::{
        AgentId, ContextKeys, PreviewDraft, PreviewRequest, SampleContext, Source, Target,
    };
    use crate::wire::persona_authoring::{Diagnostic, OptionDef};

    fn length() -> OptionDef {
        OptionDef {
            default: "brief".into(),
            id: "length".into(),
            title: "Answer length".into(),
            values: vec![choice("brief", "Brief"), choice("detailed", "Detailed")],
        }
    }

    fn one_choice() -> OptionDef {
        OptionDef {
            default: "on".into(),
            id: "only".into(),
            title: "Only".into(),
            values: vec![choice("on", "On")],
        }
    }

    fn parts(start: &Start) -> (Draft, Lists, Options, Instructions) {
        (
            Draft::new(start, SourceFacts::default()),
            Lists::new(start),
            Options::new(start),
            Instructions::new(start),
        )
    }

    fn diagnostics(case: &str) -> (Vec<Diagnostic>, String) {
        let recordings: Value = serde_json::from_str(TAGGED).unwrap();
        let prompt = recordings["samples"][case]["request"]["params"]["prompt"]
            .as_str()
            .unwrap()
            .to_owned();
        let errors = serde_json::from_value(recorded(case)["errors"].clone()).unwrap();
        (errors, prompt)
    }

    #[test]
    fn a_new_persona_previews_once_it_has_a_name() {
        let (mut draft, lists, options, mut instructions) = parts(&Start::New);
        assert_eq!(
            flat_draft(&draft, &lists, &options, &instructions),
            Err(vec![Unknown::Name])
        );
        assert_eq!(unknown_words(&[Unknown::Name]), NO_NAME);
        assert!(draft.set_text(Field::Name, "persona-reviewer"));
        assert!(draft.set_text(Field::Title, "Reviewer"));
        assert!(draft.set_builds_on(Some(alfonso_base())));
        assert!(instructions.set_text("Review the changes."));
        let flat = flat_draft(&draft, &lists, &options, &instructions).unwrap();
        assert_eq!(flat.slug.as_str(), "persona-reviewer");
        assert_eq!(flat.title, "Reviewer");
        assert_eq!(flat.prompt, "Review the changes.");
        assert_eq!(flat.extends, Some(alfonso_base()));
        assert!(flat.options.is_empty() && flat.capabilities.is_empty());
    }

    /// An edit of a kept version knows none of its parts until it is read,
    /// so nothing is previewed and every part is named.
    #[test]
    fn an_edit_not_read_names_each_part_it_lacks() {
        let (draft, lists, options, instructions) = parts(&edit());
        let unknown = flat_draft(&draft, &lists, &options, &instructions).unwrap_err();
        assert_eq!(
            unknown,
            vec![
                Unknown::Name,
                Unknown::Title,
                Unknown::Summary,
                Unknown::BuildsOn,
                Unknown::Lists,
                Unknown::Options,
                Unknown::Instructions,
            ]
        );
        assert_eq!(unknown_words(&unknown), NOT_KNOWN);
    }

    #[test]
    fn inputs_render_against_the_sample_or_a_named_fonso_with_defaults() {
        let (mut draft, lists, options, instructions) = parts(&Start::New);
        draft.set_text(Field::Name, "persona-reviewer");
        let flat = flat_draft(&draft, &lists, &options, &instructions).unwrap();
        let first = inputs(flat.clone(), None, None).unwrap();
        assert_eq!(first.source, Source::Default(Target::Head));
        let request = PreviewRequest::new(first.draft, first.source, first.option_values);
        assert!(request.params().get("context").is_none());
        assert!(request.params().get("agent_id").is_none());
        let setup = Setup::from_sample(scene_sample());
        let sample = inputs(flat.clone(), None, Some(&setup)).unwrap();
        assert!(matches!(sample.draft, PreviewDraft::Flat(_)));
        assert_eq!(sample.option_values, None);
        assert_eq!(
            sample.source,
            Source::Sample {
                context: scene_sample(),
                target: Target::Head
            }
        );
        assert!(setup.compares());
        assert_eq!(setup.against_words(), SAMPLE_SETUP);
        let mira = Setup {
            against: Against::Fonso {
                id: AgentId::new("mira").unwrap(),
                name: "Mira".into(),
            },
            ..setup
        };
        let named = inputs(flat, None, Some(&mira)).unwrap();
        assert_eq!(named.source, Source::Agent(AgentId::new("mira").unwrap()));
        assert!(!mira.compares());
        assert_eq!(mira.against_words(), "Mira");
    }

    /// The scene sample has the members of the sample context Agent
    /// Coordination's recordings preview against, and goes out whole.
    #[test]
    fn the_scene_sample_is_shaped_like_the_recorded_sample() {
        let recordings: Value = serde_json::from_str(TAGGED).unwrap();
        let recorded = recordings["samples"]["sample-context"]["request"]["params"]["context"]
            .as_object()
            .unwrap()
            .clone();
        let sample = scene_sample();
        let keys =
            |members: &serde_json::Map<String, Value>| members.keys().cloned().collect::<Vec<_>>();
        assert_eq!(keys(sample.members()), keys(&recorded));
        assert_eq!(setting(&sample, Setting::Provider), Some("openai"));
        assert_eq!(setting(&sample, Setting::Model), Some("gpt-6.2-sol"));
        assert_eq!(setting(&sample, Setting::Effort), Some("xhigh"));
        assert_eq!(setting(&sample, Setting::Harness), Some("opencode2"));
        assert_eq!(sample.members()["tools"], json!({"web_search": true}));
        let (mut draft, lists, options, instructions) = parts(&Start::New);
        draft.set_text(Field::Name, "persona-reviewer");
        let flat = flat_draft(&draft, &lists, &options, &instructions).unwrap();
        let inputs = inputs(flat, None, Some(&Setup::from_sample(sample.clone()))).unwrap();
        let request = PreviewRequest::new(inputs.draft, inputs.source, None);
        assert_eq!(
            request.params()["context"],
            Value::Object(sample.members().clone())
        );
    }

    #[test]
    fn a_setting_changes_only_its_own_member() {
        let sample = scene_sample();
        let changed = with_setting(&sample, Setting::Effort, "low");
        assert_eq!(setting(&changed, Setting::Effort), Some("low"));
        assert_eq!(setting(&changed, Setting::Model), Some("gpt-6.2-sol"));
        assert_eq!(changed.members()["tools"], sample.members()["tools"]);
        let bare = SampleContext::new(json!({"harness": 3})).unwrap();
        let set = with_setting(&bare, Setting::Harness, "opencode");
        assert_eq!(set.members()["harness"], json!({"id": "opencode"}));
        assert_eq!(
            setting_choices(
                &sample,
                Setting::Harness,
                [
                    "claude-code".to_owned(),
                    "opencode2".to_owned(),
                    String::new()
                ]
            ),
            vec!["opencode2".to_owned(), "claude-code".to_owned()]
        );
        assert_eq!(
            setting_choices(&bare, Setting::Model, ["gpt-5".to_owned()]),
            vec!["gpt-5".to_owned()]
        );
    }

    #[test]
    fn compare_offers_options_with_choices_then_each_tool_once() {
        let keys: ContextKeys =
            serde_json::from_value(recorded("sample-context")["context_keys"].clone()).unwrap();
        let sample =
            SampleContext::new(json!({"tools": {"code_search": false, "web_search": true}}))
                .unwrap();
        let subjects = subjects(&[length(), one_choice()], Some(&keys), &sample);
        assert_eq!(
            subjects,
            vec![
                Subject::Option {
                    id: "length".into(),
                    title: "Answer length".into()
                },
                Subject::Tool {
                    key: "code_search".into()
                },
                Subject::Tool {
                    key: "web_search".into()
                },
            ]
        );
        assert_eq!(subjects[0].words(), "Answer length");
        assert_eq!(subjects[2].words(), "Tool \u{b7} Web search");
        // No `tools` object in the sample: no tool can be set, so none is
        // offered.
        let toolless = SampleContext::new(json!({"model": {}})).unwrap();
        assert_eq!(subjects_of(&toolless, &keys).len(), 1);
    }

    fn subjects_of(sample: &SampleContext, keys: &ContextKeys) -> Vec<Subject> {
        subjects(&[length()], Some(keys), sample)
    }

    #[test]
    fn an_option_pair_starts_on_its_default_and_the_next_choice() {
        let own = [length()];
        let subject = Subject::Option {
            id: "length".into(),
            title: "Answer length".into(),
        };
        let mut pair = Pair::first(subject, &own).unwrap();
        assert_eq!(pair.words(Side::Left, &own), "Brief");
        assert_eq!(pair.words(Side::Right, &own), "Detailed");
        assert_eq!(
            pair.dimension(),
            Dimension::Option {
                id: "length".into(),
                left: Some("brief".into()),
                right: Some("detailed".into()),
            }
        );
        assert!(!pair.pick(Side::Left, Some("ghost".into()), &own));
        assert!(!pair.pick(Side::Left, Some("brief".into()), &own));
        // Picking what the other side holds swaps the two.
        assert!(pair.pick(Side::Left, Some("detailed".into()), &own));
        assert_eq!(pair.value(Side::Left), Some("detailed"));
        assert_eq!(pair.value(Side::Right), Some("brief"));
        assert!(
            Pair::first(
                Subject::Option {
                    id: "only".into(),
                    title: "Only".into()
                },
                &[one_choice()]
            )
            .is_none()
        );
    }

    #[test]
    fn a_tool_pair_is_unavailable_then_available() {
        let pair = Pair::first(
            Subject::Tool {
                key: "web_search".into(),
            },
            &[],
        )
        .unwrap();
        assert_eq!(pair.words(Side::Left, &[]), UNAVAILABLE);
        assert_eq!(pair.words(Side::Right, &[]), AVAILABLE);
        assert_eq!(pair.choices(Side::Left, &[]).len(), 1);
        assert_eq!(
            pair.dimension(),
            Dimension::Tool {
                key: "web_search".into()
            }
        );
    }

    #[test]
    fn a_pair_marks_only_the_lines_one_side_has() {
        let brief = "Review the changes.\n\nSay so if nothing is wrong.\n";
        let detailed = "Review the changes.\n\nSay so if nothing is wrong.\n\nInclude an example.";
        let marked = lines_only_in(detailed, brief);
        assert_eq!(marked.len(), 1);
        assert_eq!(&detailed[marked[0].clone()], "Include an example.");
        assert!(lines_only_in(brief, detailed).is_empty());
        // A line both have, moved, is marked once on the side it moved on.
        let moved = lines_only_in("b\na\nc", "a\nb\nc");
        assert_eq!(moved.len(), 1);
        assert_eq!(lines_only_in("a\r\nb", "a"), vec![3..4]);
    }

    #[test]
    fn an_undeclared_option_is_named_from_the_template_at_its_line() {
        let (errors, prompt) = diagnostics("reference-errors");
        let shown = problem(&errors, &prompt).unwrap();
        assert_eq!(
            shown.said,
            "The option \u{201c}ghost\u{201d} isn\u{2019}t defined."
        );
        assert_eq!(shown.help, CHECK_OPTION);
        let (line, text) = shown.line.unwrap();
        assert_eq!(line, 1);
        assert!(text.contains("options.ghost"));
        assert_eq!(back_to_line(line), "Back to line 1");
        assert_eq!(line_words(line), "Line 1");
        // The bracket form on the second line.
        let second: Vec<Diagnostic> = errors.into_iter().skip(2).collect();
        let shown = problem(&second, &prompt).unwrap();
        assert_eq!(
            shown.said,
            "The option \u{201c}missing\u{201d} isn\u{2019}t defined."
        );
        assert_eq!(shown.line.unwrap().0, 2);
    }

    #[test]
    fn another_problem_says_what_the_service_said() {
        let (errors, prompt) = diagnostics("reference-errors");
        let typo = &errors[3..];
        let shown = problem(typo, &prompt).unwrap();
        assert_eq!(shown.said, typo[0].message);
        assert_eq!(shown.help, UNCHANGED);
        let (render, prompt) = diagnostics("render-error");
        let shown = problem(&render, &prompt).unwrap();
        assert_eq!(shown.line, None);
        assert_eq!(shown.said, render[0].message);
        assert_eq!(problem(&[], &prompt), None);
    }

    #[test]
    fn back_to_line_finds_where_the_line_starts() {
        let text = "one\ntwo\n\nfour";
        assert_eq!(line_start(text, 1), Some(0));
        assert_eq!(line_start(text, 2), Some(4));
        assert_eq!(line_start(text, 4), Some(9));
        assert_eq!(line_start(text, 5), None);
        assert_eq!(line_start(text, 0), None);
    }
}
