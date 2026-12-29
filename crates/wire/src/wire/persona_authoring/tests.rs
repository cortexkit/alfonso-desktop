use serde_json::{Value, json};
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use super::*;

const SAVE_OPS: &str = include_str!("../../../../../fixtures/persona-authoring-v1/save-ops.json");
const PREVIEW: &str = include_str!("../../../../../fixtures/persona-authoring-v1/preview.json");

const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";
const CONTENT: &str = "89abcdef0123456789abcdef0123456789abcdef0123456789abcdef01234567";

fn sample(file: &str, name: &str) -> Value {
    let samples: Value = serde_json::from_str(file).unwrap();
    samples["samples"][name].clone()
}

fn decoded<T: de::DeserializeOwned>(value: Value) -> Result<T, String> {
    serde_json::from_value(value).map_err(|error| error.to_string())
}

fn from_bytes<T: de::DeserializeOwned>(bytes: &str) -> Result<T, String> {
    serde_json::from_str(bytes).map_err(|error| error.to_string())
}

// --- Names --------------------------------------------------------------

#[test]
fn a_slug_is_one_to_114_bytes_of_hyphen_joined_lowercase_words() {
    for slug in ["a", "triage", "release-notes-2", "0", &"a".repeat(114)] {
        assert!(Slug::parse(slug).is_some(), "{slug}");
    }
    for slug in [
        "",
        &"a".repeat(115),
        "-triage",
        "triage-",
        "tri--age",
        "Triage",
        "tri_age",
        "tri age",
        "trïage",
        "local:persona-triage",
    ] {
        assert!(Slug::parse(slug).is_none(), "{slug}");
    }
    let slug = Slug::parse("triage").unwrap();
    assert_eq!(slug.local_name(), "local:persona-triage");
    assert_eq!(Slug::of_local_name("local:persona-triage"), Some(slug));
    assert_eq!(Slug::of_local_name("@fixture/persona-first"), None);
    assert_eq!(Slug::of_local_name("local:persona-"), None);
}

#[test]
fn a_digest_is_64_lowercase_hexadecimal_characters() {
    let digest = "a".repeat(64);
    assert!(Digest::parse(&digest).is_some());
    for wrong in [
        "a".repeat(63),
        "a".repeat(65),
        "A".repeat(64),
        "g".repeat(64),
    ] {
        assert!(Digest::parse(&wrong).is_none(), "{wrong}");
    }
    assert!(Digest::parse("absent").is_none());
    assert!(decoded::<Digest>(json!("absent")).is_err());
}

#[test]
fn a_slot_reference_is_the_local_name_and_the_digest() {
    let digest = "d7346c5f239ccb41a668d808e777285b96d76d97b10d6c63b09537c2e71c7b0b";
    let slot = format!("local:persona-triage@{digest}");
    let parsed = SlotReference::parse(&slot).unwrap();
    assert_eq!(parsed.slug.as_str(), "triage");
    assert_eq!(parsed.digest.as_str(), digest);
    assert_eq!(parsed.to_string(), slot);
    for wrong in [
        format!("local:persona-triage@{}", &digest[1..]),
        format!("persona-triage@{digest}"),
        "local:persona-triage@3".to_owned(),
        "local:persona-triage".to_owned(),
        format!("Triage@{digest}"),
    ] {
        assert!(SlotReference::parse(&wrong).is_none(), "{wrong}");
    }
}

#[test]
fn a_package_version_is_exact_and_bare() {
    for version in [
        "1.2.0",
        "0.0.0",
        "10.20.30",
        "1.0.0-beta.1",
        "1.0.0+build.7",
    ] {
        assert!(ExactVersion::parse(version).is_some(), "{version}");
    }
    for version in [
        "^1.2.0",
        "~1.2.0",
        ">=1.0.0",
        "1.2",
        "1.2.x",
        "*",
        "01.2.0",
        "1.2.0 || 2.0.0",
        "v1.2.0",
        "1.2.0-",
        "1.2.0-01",
        "",
    ] {
        assert!(ExactVersion::parse(version).is_none(), "{version}");
    }
}

#[test]
fn a_package_name_is_scoped_and_never_a_private_persona() {
    for name in [
        "@fixture/persona-first",
        "@cortexkit/persona-base",
        "@a1/b.c_d-e",
    ] {
        assert!(PackageName::parse(name).is_some(), "{name}");
    }
    for name in [
        "local:persona-triage",
        "persona-first",
        "@/persona",
        "@fixture/",
        "@Fixture/persona",
        "@fixture/Persona",
        "@fixture/persona/first",
        "github:owner/repo#skill",
    ] {
        assert!(PackageName::parse(name).is_none(), "{name}");
    }
}

#[test]
fn a_selector_is_read_from_an_object_only() {
    let selector: Selector =
        decoded(json!({"package": "local:persona-triage", "version": "x"})).unwrap();
    assert_eq!(selector.package, "local:persona-triage");
    assert!(decoded::<Selector>(json!(["local:persona-triage", "x"])).is_err());
    assert!(
        decoded::<Selector>(
            json!({"package": "local:persona-triage", "version": "x", "kind": "local"})
        )
        .is_err()
    );
    assert!(from_bytes::<Selector>(r#"{"package":"a","package":"b","version":"x"}"#).is_err());
}

// --- Declarations ---------------------------------------------------------

#[test]
fn capabilities_name_a_delivery_unless_mandatory() {
    let entries = json!([
        {"capability": "example.mandatory/v1", "need": "mandatory"},
        {"capability": "example.direct/v1", "delivery": "direct", "need": "recommended"},
        {"capability": "example.pinned/v1", "delivery": "pinned", "need": "recommended"},
        {"capability": "example.search/v1", "delivery": "search", "need": "optional"},
    ]);
    let read: Vec<Capability> = decoded(entries.clone()).unwrap();
    assert_eq!(read[0].want(), Want::Mandatory);
    assert_eq!(read[0].shown_delivery(), Delivery::Direct);
    assert_eq!(read[1].want(), Want::Recommended(Delivery::Direct));
    assert_eq!(read[2].want(), Want::Recommended(Delivery::Pinned));
    assert_eq!(read[3].want(), Want::Optional(Delivery::Search));
    assert_eq!(read[3].shown_delivery(), Delivery::Search);
    assert_eq!(serde_json::to_value(&read).unwrap(), entries);

    for wrong in [
        json!({"capability": "example/v1", "delivery": "direct", "need": "mandatory"}),
        json!({"capability": "example/v1", "need": "recommended"}),
        json!({"capability": "example/v1", "need": "optional"}),
        json!({"capability": "example/v1", "delivery": null, "need": "optional"}),
        json!({"capability": "example/v1", "delivery": "everywhere", "need": "optional"}),
        json!({"capability": "example/v1", "need": "required"}),
        json!({"capability": "", "need": "mandatory"}),
        json!({"capability": "example/v1", "need": "mandatory", "grant": true}),
        json!(["example/v1", null, "mandatory"]),
    ] {
        assert!(decoded::<Capability>(wrong.clone()).is_err(), "{wrong}");
    }
}

#[test]
fn skills_are_pinned_or_searched_and_mandatory_ones_name_no_delivery() {
    let entries = json!([
        {"need": "mandatory", "skill": "@example/skill-mandatory"},
        {"delivery": "pinned", "need": "recommended", "skill": "@example/skill-pinned"},
        {"delivery": "search", "need": "optional", "skill": "@example/skill-search"},
    ]);
    let read: Vec<Skill> = decoded(entries.clone()).unwrap();
    assert_eq!(read[0].want(), Want::Mandatory);
    assert_eq!(read[0].shown_delivery(), SkillDelivery::Pinned);
    assert_eq!(read[1].want(), Want::Recommended(SkillDelivery::Pinned));
    assert_eq!(read[2].want(), Want::Optional(SkillDelivery::Search));
    assert_eq!(read[2].name(), "@example/skill-search");
    assert_eq!(serde_json::to_value(&read).unwrap(), entries);

    for wrong in [
        json!({"delivery": "direct", "need": "recommended", "skill": "@example/skill"}),
        json!({"delivery": "pinned", "need": "mandatory", "skill": "@example/skill"}),
        json!({"need": "recommended", "skill": "@example/skill"}),
        json!({"need": "optional", "skill": "@example/skill"}),
        json!({"need": "mandatory", "skill": "skills/notes"}),
        json!({"need": "mandatory", "skill": "@example/skill", "install": true}),
        json!([null, "mandatory", "@example/skill"]),
    ] {
        assert!(decoded::<Skill>(wrong.clone()).is_err(), "{wrong}");
    }
}

#[test]
fn flows_name_no_delivery_whatever_their_need() {
    let entries = json!([
        {"flow": "@example/flow-mandatory", "need": "mandatory"},
        {"flow": "@example/flow-recommended", "need": "recommended"},
        {"flow": "@example/flow-optional", "need": "optional"},
    ]);
    let read: Vec<Flow> = decoded(entries.clone()).unwrap();
    let needs: Vec<Need> = read.iter().map(|flow| flow.need).collect();
    assert_eq!(needs, [Need::Mandatory, Need::Recommended, Need::Optional]);
    assert_eq!(serde_json::to_value(&read).unwrap(), entries);

    for wrong in [
        json!({"delivery": "pinned", "flow": "@example/flow", "need": "recommended"}),
        json!({"flow": "@example/flow", "need": "required"}),
        json!({"flow": "local:persona-flow", "need": "optional"}),
        json!({"flow": "@example/flow"}),
        json!(["@example/flow", "optional"]),
    ] {
        assert!(decoded::<Flow>(wrong.clone()).is_err(), "{wrong}");
    }
}

fn github(reference: &str) -> Value {
    json!({
        "commit": COMMIT,
        "content_sha256": CONTENT,
        "delivery": "pinned",
        "need": "recommended",
        "skill": reference,
    })
}

#[test]
fn a_github_skill_keeps_both_of_its_pins() {
    let entry = github("github:example-owner/skills.repo_1#board-usage");
    let skill: Skill = decoded(entry.clone()).unwrap();
    let SkillSource::Github(source) = skill.source() else {
        panic!("not read as a GitHub skill: {skill:?}");
    };
    assert_eq!(
        source.reference(),
        "github:example-owner/skills.repo_1#board-usage"
    );
    assert_eq!(source.commit(), COMMIT);
    assert_eq!(source.content_sha256(), CONTENT);
    assert_eq!(serde_json::to_value(&skill).unwrap(), entry);

    let mandatory = json!({
        "commit": COMMIT,
        "content_sha256": CONTENT,
        "need": "mandatory",
        "skill": "github:o/r#s",
    });
    let skill: Skill = decoded(mandatory.clone()).unwrap();
    assert_eq!(skill.shown_delivery(), SkillDelivery::Pinned);
    assert_eq!(serde_json::to_value(&skill).unwrap(), mandatory);
}

#[test]
fn a_github_skill_name_follows_the_full_lowercase_form() {
    let owner39 = format!("a{}a", "-b".repeat(18) + "c");
    assert_eq!(owner39.len(), 39);
    let repository100 = "r".repeat(100);
    let skill64 = "s".repeat(64);
    for reference in [
        "github:o/r#s".to_owned(),
        format!("github:{owner39}/r#s"),
        format!("github:o/{repository100}#s"),
        format!("github:o/r#{skill64}"),
        "github:o-1/.r#s".to_owned(),
        "github:o/...#s".to_owned(),
        "github:o/r_.-#s-1".to_owned(),
    ] {
        assert!(decoded::<Skill>(github(&reference)).is_ok(), "{reference}");
    }
    for reference in [
        "github:/r#s".to_owned(),
        format!("github:{}/r#s", "o".repeat(40)),
        "github:-o/r#s".to_owned(),
        "github:o-/r#s".to_owned(),
        "github:o--p/r#s".to_owned(),
        "github:o_p/r#s".to_owned(),
        "github:o/#s".to_owned(),
        format!("github:o/{}#s", "r".repeat(101)),
        "github:o/.#s".to_owned(),
        "github:o/..#s".to_owned(),
        "github:o/r/x#s".to_owned(),
        "github:o/r#".to_owned(),
        format!("github:o/r#{}", "s".repeat(65)),
        "github:o/r#-s".to_owned(),
        "github:o/r#s-".to_owned(),
        "github:o/r#s.t".to_owned(),
        "github:Owner/r#s".to_owned(),
        "github:o/Repo#s".to_owned(),
        "github:o/r#Skill".to_owned(),
        "GitHub:o/r#s".to_owned(),
        "GITHUB:o/r#s".to_owned(),
        "github:o/r".to_owned(),
        "github:o".to_owned(),
        "github:".to_owned(),
    ] {
        assert!(decoded::<Skill>(github(&reference)).is_err(), "{reference}");
    }
}

#[test]
fn a_malformed_github_name_is_never_read_as_a_package() {
    // Without pins, a misspelt GitHub name would be a package if it were
    // read as one; it is refused instead.
    for reference in ["github:Owner/r#s", "GitHub:o/r#s", "github:o/r"] {
        let entry = json!({"need": "mandatory", "skill": reference});
        assert!(decoded::<Skill>(entry).is_err(), "{reference}");
    }
}

#[test]
fn only_a_github_skill_names_pins_and_it_names_both() {
    let one_pin = [
        json!({"commit": COMMIT, "need": "mandatory", "skill": "github:o/r#s"}),
        json!({"content_sha256": CONTENT, "need": "mandatory", "skill": "github:o/r#s"}),
        json!({"need": "mandatory", "skill": "github:o/r#s"}),
    ];
    let package_pins = [
        json!({"commit": COMMIT, "need": "mandatory", "skill": "@example/skill"}),
        json!({"content_sha256": CONTENT, "need": "mandatory", "skill": "@example/skill"}),
        json!({
            "commit": COMMIT,
            "content_sha256": CONTENT,
            "need": "mandatory",
            "skill": "@example/skill",
        }),
    ];
    let bad_pins = [
        json!({"commit": &COMMIT[1..], "content_sha256": CONTENT, "need": "mandatory", "skill": "github:o/r#s"}),
        json!({"commit": COMMIT.to_uppercase(), "content_sha256": CONTENT, "need": "mandatory", "skill": "github:o/r#s"}),
        json!({"commit": COMMIT, "content_sha256": &CONTENT[1..], "need": "mandatory", "skill": "github:o/r#s"}),
        json!({"commit": null, "content_sha256": CONTENT, "need": "mandatory", "skill": "github:o/r#s"}),
        json!({"commit": COMMIT, "content_sha256": CONTENT, "delivery": "direct", "need": "optional", "skill": "github:o/r#s"}),
    ];
    for wrong in one_pin.iter().chain(&package_pins).chain(&bad_pins) {
        assert!(decoded::<Skill>(wrong.clone()).is_err(), "{wrong}");
    }
    assert!(GithubSkill::new("github:o/r#s", COMMIT, CONTENT).is_ok());
    assert!(GithubSkill::new("github:o/r#s", "", CONTENT).is_err());
    assert!(GithubSkill::new("@example/skill", COMMIT, CONTENT).is_err());
}

// --- Bodies and pins --------------------------------------------------------

#[test]
fn a_read_body_goes_back_exactly_as_it_came() {
    let read = sample(SAVE_OPS, "read-catalog-fork");
    let body = read["reply"]["result"]["body"].clone();
    let typed: Body = decoded(body.clone()).unwrap();
    assert_eq!(typed.prompt, "PROMPT.md");
    assert_eq!(
        typed.extends,
        Some(Base::Catalog(
            PackageName::parse("@cortexkit/persona-base").unwrap()
        ))
    );
    assert_eq!(
        typed.options[0].values[0].message_tool.as_deref(),
        Some("say")
    );
    assert_eq!(serde_json::to_value(&typed).unwrap(), body);
    // Byte for byte as well: members go out in the order the service sorts them.
    assert_eq!(
        serde_json::to_string(&typed).unwrap(),
        serde_json::to_string(&body).unwrap()
    );

    let requires = read["reply"]["result"]["requires"].clone();
    let typed: Requires = decoded(requires.clone()).unwrap();
    assert_eq!(serde_json::to_value(&typed).unwrap(), requires);

    for name in ["read", "read-edited"] {
        let body = sample(SAVE_OPS, name)["reply"]["result"]["body"].clone();
        let typed: Body = decoded(body.clone()).unwrap();
        assert_eq!(typed.extends, None);
        assert_eq!(serde_json::to_value(&typed).unwrap(), body);
    }
}

#[test]
fn a_body_this_editor_cannot_represent_is_not_read() {
    let body = json!({
        "capabilities": [],
        "flows": [],
        "options": [],
        "prompt": "prompt.md",
        "skills": [],
    });
    assert!(decoded::<Body>(body.clone()).is_ok());
    // A member the editor doesn't show, and a body without `options`, go back
    // as they came.
    let mut unknown = body.clone();
    unknown["delegates_to"] = json!({});
    let mut missing = body.clone();
    missing.as_object_mut().unwrap().remove("options");
    for kept in [unknown, missing] {
        let read = decoded::<Body>(kept.clone()).unwrap();
        assert_eq!(serde_json::to_value(read).unwrap(), kept);
    }
    let mut null_base = body.clone();
    null_base["extends"] = Value::Null;
    let mut private_base = body.clone();
    private_base["extends"] = json!("local:persona-triage");
    let mut builtin = body.clone();
    builtin["extends"] = json!("base");
    assert_eq!(
        decoded::<Body>(builtin).unwrap().extends,
        Some(Base::Builtin)
    );
    let mut no_flows = body.clone();
    no_flows.as_object_mut().unwrap().remove("flows");
    let mut option_extra = body.clone();
    option_extra["options"] = json!([{
        "default": "a", "id": "o", "title": "O", "values": [{"id": "a", "title": "A"}], "shown": true,
    }]);
    let mut choice_extra = body.clone();
    choice_extra["options"] = json!([{
        "default": "a", "id": "o", "title": "O", "values": [{"id": "a", "title": "A", "hint": ""}],
    }]);
    let mut choice_array = body.clone();
    choice_array["options"] = json!([{
        "default": "a", "id": "o", "title": "O", "values": [["a", null, "A"]],
    }]);
    for wrong in [
        null_base,
        private_base,
        no_flows,
        option_extra,
        choice_extra,
        choice_array,
        json!(["capabilities"]),
    ] {
        assert!(decoded::<Body>(wrong.clone()).is_err(), "{wrong}");
    }
    let repeated = r#"{"capabilities":[],"flows":[],"options":[],"prompt":"a.md","prompt":"b.md","skills":[]}"#;
    assert!(from_bytes::<Body>(repeated).is_err());
}

#[test]
fn package_pins_are_exact_and_each_package_is_pinned_once() {
    let pins: Requires =
        from_bytes(r#"{"packages":{"@example/skill":"1.2.0","@example/flow":"2.0.0"}}"#).unwrap();
    assert_eq!(
        serde_json::to_string(&pins).unwrap(),
        r#"{"packages":{"@example/flow":"2.0.0","@example/skill":"1.2.0"}}"#
    );
    let none: Requires = from_bytes(r#"{"packages":{}}"#).unwrap();
    assert_eq!(serde_json::to_string(&none).unwrap(), r#"{"packages":{}}"#);

    for wrong in [
        r#"{"packages":{"@example/skill":"1.2.0","@example/skill":"1.3.0"}}"#,
        r#"{"packages":{"@example/skill":"1.2.0","@example/skill":"1.2.0"}}"#,
        r#"{"packages":{"@example/skill":"^1.2.0"}}"#,
        r#"{"packages":{"@example/skill":null}}"#,
        r#"{"packages":{"local:persona-triage":"1.0.0"}}"#,
        r#"{"packages":[["@example/skill","1.2.0"]]}"#,
        r#"{"packages":{},"packages":{}}"#,
        r#"{"packages":{},"ranges":{}}"#,
        r#"{}"#,
        r#"[{}]"#,
    ] {
        assert!(from_bytes::<Requires>(wrong).is_err(), "{wrong}");
    }
}

// --- Diagnostics ------------------------------------------------------------

#[test]
fn a_diagnostic_keeps_null_positions_apart_from_missing_ones() {
    let refusal = sample(SAVE_OPS, "template-invalid");
    let read: Diagnostic = decoded(refusal["reply"]["detail"]["errors"][0].clone()).unwrap();
    assert_eq!((read.line, read.column), (Some(1), Some(4)));
    assert_eq!(read.kind, "undeclared_option");

    let render = sample(PREVIEW, "render-error");
    let read: Diagnostic = decoded(render["reply"]["result"]["errors"][0].clone()).unwrap();
    assert_eq!((read.line, read.column), (None, None));
    assert_eq!(read.kind, "render");

    let whole = json!({"code": "c", "column": null, "kind": "k", "line": null, "message": "m"});
    assert!(decoded::<Diagnostic>(whole.clone()).is_ok());
    for member in ["column", "line", "code", "kind", "message"] {
        let mut missing = whole.clone();
        missing.as_object_mut().unwrap().remove(member);
        assert!(decoded::<Diagnostic>(missing).is_err(), "{member}");
    }
    let mut extra = whole.clone();
    extra["hint"] = json!("");
    assert!(decoded::<Diagnostic>(extra).is_err());
    assert!(decoded::<Diagnostic>(json!(["c", null, "k", null, "m"])).is_err());
}

// --- Replies --------------------------------------------------------------

#[derive(Debug, Deserialize, PartialEq)]
struct Receipt {
    digest: String,
}

#[test]
fn only_an_object_with_an_object_result_is_a_success() {
    let op = Op::CorePersonaSave;
    assert_eq!(
        success::<Receipt>(op, br#"{"result":{"digest":"d"}}"#),
        Ok(Receipt { digest: "d".into() })
    );
    for wrong in [
        r#"[{"digest":"d"}]"#,
        r#"[[{"digest":"d"}]]"#,
        r#"{"digest":"d"}"#,
        r#"{"result":["d"]}"#,
        r#"{"result":{"digest":"d"},"code":"store_error"}"#,
        r#"{"code":"store_error","result":{"digest":"d"}}"#,
        r#"{"result":{"digest":"d"},"error":{}}"#,
        r#"{"result":{"digest":"d"},"result":{"digest":"e"}}"#,
        r#"{"result":null}"#,
        r#"{"result":{"digest":"d"}} trailing"#,
        "not json",
        "",
    ] {
        assert_eq!(
            success::<Receipt>(op, wrong.as_bytes()),
            Err(Failure::Malformed),
            "{wrong}"
        );
    }
}

fn refusal(reply: &Value) -> Refusal {
    let body: ErrorBody = serde_json::from_value(reply.clone()).unwrap();
    Refusal::from_module(&body)
}

#[test]
fn every_recorded_refusal_reads_as_its_own_kind() {
    for (file, name) in [SAVE_OPS, PREVIEW].iter().flat_map(|file| {
        let samples: Value = serde_json::from_str(file).unwrap();
        samples["samples"]
            .as_object()
            .unwrap()
            .keys()
            .map(|name| (*file, name.clone()))
            .collect::<Vec<_>>()
    }) {
        let reply = &sample(file, &name)["reply"];
        if reply.get("code").is_none() {
            continue;
        }
        let read = refusal(reply);
        assert!(
            !matches!(read, Refusal::Malformed { .. } | Refusal::Other { .. }),
            "{name}: {read:?}"
        );
    }
}

#[test]
fn refusal_details_are_typed_and_keep_echoed_values_as_data() {
    let read = |file, name| refusal(&sample(file, name)["reply"]);
    assert_eq!(
        read(SAVE_OPS, "stale"),
        Refusal::EditStale {
            digest: "d7346c5f239ccb41a668d808e777285b96d76d97b10d6c63b09537c2e71c7b0b".into(),
            latest_digest: "623dbcf3733a221952c4f6d35218d1267c553809faf8bd6f7b45fd6dc38e9830"
                .into(),
            latest_version: 2,
        }
    );
    assert_eq!(
        read(SAVE_OPS, "key-conflict-default"),
        Refusal::RequestKeyConflict
    );
    assert_eq!(
        read(SAVE_OPS, "in-use"),
        Refusal::InUse {
            agents: vec!["authoring-alpha".into()],
            slots: vec![0, 2],
        }
    );
    assert_eq!(
        read(SAVE_OPS, "slot-ineligible"),
        Refusal::SlotIneligible { slots: vec![0, 2] }
    );
    assert_eq!(
        read(SAVE_OPS, "version-exists"),
        Refusal::VersionExists {
            digest: "d7346c5f239ccb41a668d808e777285b96d76d97b10d6c63b09537c2e71c7b0b".into(),
            version: 1,
        }
    );
    assert_eq!(
        read(PREVIEW, "missing-digest"),
        Refusal::PrivateMissing {
            digest: "absent".into()
        }
    );
    assert_eq!(
        read(SAVE_OPS, "fork-invalid-title"),
        Refusal::InvalidField {
            field: "title".into()
        }
    );
    assert!(matches!(
        read(PREVIEW, "quick-with-agent"),
        Refusal::InvalidUnclassified { .. }
    ));
    assert_eq!(
        read(PREVIEW, "dependency-before-option"),
        Refusal::DependencyMissing {
            package: "@cortexkit/persona-base".into(),
            version: None,
        }
    );
    assert_eq!(
        read(SAVE_OPS, "fork-missing-dependency"),
        Refusal::DependencyMissing {
            package: "@fixture/persona-missing".into(),
            version: Some("1.0.0".into()),
        }
    );
    let Refusal::TemplateInvalid { errors } = read(SAVE_OPS, "template-invalid") else {
        panic!("template-invalid not read as such");
    };
    assert_eq!(errors.len(), 1);
}

#[test]
fn causes_do_not_supply_or_hide_a_persona_refusals_fields() {
    let mut body = ErrorBody::new("persona_dependency_missing", "prose");
    let mut detail = json!({"package":"@fixture/missing","version":null});
    body.detail = Some(detail.clone());
    let expected = Refusal::from_module(&body);
    assert!(matches!(expected, Refusal::DependencyMissing { .. }));
    detail["causes"] = json!([{"code":"persona_part_missing","group":"not_found","started":"no","values":{"part":"@fixture/missing"}}]);
    body.detail = Some(detail.clone());
    assert_eq!(Refusal::from_module(&body), expected);
    let mut unrelated = detail.clone();
    unrelated["part"] = json!("@fixture/other");
    body.detail = Some(unrelated);
    assert!(matches!(
        Refusal::from_module(&body),
        Refusal::Malformed { .. }
    ));
    detail.as_object_mut().unwrap().remove("package");
    body.detail = Some(detail);
    assert!(matches!(
        Refusal::from_module(&body),
        Refusal::Malformed { .. }
    ));
    body.code = "something_new".into();
    assert!(
        matches!(Refusal::from_module(&body), Refusal::Other { detail, .. } if detail == body.detail)
    );
}

#[test]
fn a_refusal_whose_detail_has_another_shape_is_not_taken_for_its_code() {
    let refused = |code: &str, detail: Option<Value>| {
        let mut body = ErrorBody::new(code, "prose");
        body.detail = detail;
        Refusal::from_module(&body)
    };
    let malformed = |code: &str| Refusal::Malformed { code: code.into() };

    // An absent detail is not an empty one.
    assert_eq!(
        refused("request_key_conflict", None),
        Refusal::RequestKeyConflict
    );
    assert_eq!(
        refused("request_key_conflict", Some(json!({}))),
        malformed("request_key_conflict")
    );
    assert_eq!(
        refused("caller_not_admitted", Some(json!({}))),
        malformed("caller_not_admitted")
    );

    // A field is typed only when the detail names one and nothing else;
    // prose in `message` names no field.
    assert_eq!(
        refused(
            "invalid_params",
            Some(json!({"message": "field `title` is bad"}))
        ),
        Refusal::InvalidUnclassified {
            message: "field `title` is bad".into()
        }
    );
    for detail in [
        None,
        Some(json!({})),
        Some(json!({"field": "title", "message": "bad"})),
        Some(json!({"field": 3})),
        Some(json!(["title"])),
    ] {
        assert_eq!(
            refused("invalid_params", detail),
            malformed("invalid_params")
        );
    }

    // A positional array, a wrong type or a missing nullable member.
    for (code, detail) in [
        ("persona_edit_stale", json!(["d", "e", 2])),
        (
            "persona_edit_stale",
            json!({"digest": "d", "latest_digest": "e", "latest_version": "2"}),
        ),
        ("persona_in_use", json!({"agents": [], "slots": ["0"]})),
        ("persona_in_use", json!({"agents": [], "slots": [-1]})),
        ("persona_dependency_missing", json!({"package": "@a/b"})),
        ("persona_template_invalid", json!({"errors": []})),
        (
            "persona_template_invalid",
            json!({"errors": [{"code": "c", "kind": "k", "message": "m"}]}),
        ),
        (
            "private_persona_missing",
            json!({"digest": "d", "latest": true}),
        ),
    ] {
        assert_eq!(refused(code, Some(detail)), malformed(code), "{code}");
    }

    // A code not read here, or read only by part of its name, is kept as sent.
    assert_eq!(
        refused("store_busy", Some(json!({"retry_after_ms": 50}))),
        Refusal::Other {
            code: "store_busy".into(),
            detail: Some(json!({"retry_after_ms": 50})),
        }
    );
    assert_eq!(
        refused("persona_edit_stale_v2", None),
        Refusal::Other {
            code: "persona_edit_stale_v2".into(),
            detail: None,
        }
    );
}

#[test]
fn a_call_failure_is_a_refusal_only_when_the_service_answered() {
    let refused = CallError::Module(ErrorBody::new("request_key_conflict", "prose"));
    assert_eq!(
        Failure::from_call(Op::CorePersonaSave, &refused),
        Failure::Refused(Refusal::RequestKeyConflict)
    );
    // No answer: whether the write may have arrived is the transport's word.
    let lost = CallError::OutcomeUnknown("lost reply".into());
    assert_eq!(
        Failure::from_call(Op::CorePersonaSave, &lost),
        Failure::Unanswered { maybe_sent: true }
    );
    let never_left = CallError::from(subc_protocol::FrameBuildError::BodyExceedsMax {
        body_len: 2,
        max: 1,
    });
    assert_eq!(
        Failure::from_call(Op::CorePersonaSave, &never_left),
        Failure::Unanswered { maybe_sent: false }
    );
}

// --- Declarations: every form, both ways ------------------------------------

#[test]
fn each_capability_need_and_delivery_goes_back_as_it_came() {
    for (name, delivery) in [
        ("direct", Delivery::Direct),
        ("pinned", Delivery::Pinned),
        ("search", Delivery::Search),
    ] {
        for (need, want) in [
            ("recommended", Want::Recommended(delivery)),
            ("optional", Want::Optional(delivery)),
        ] {
            let entry = json!({"capability": "example.notes/v1", "delivery": name, "need": need});
            let read: Capability = decoded(entry.clone()).unwrap();
            assert_eq!(read.want(), want, "{entry}");
            assert_eq!(read.shown_delivery(), delivery, "{entry}");
            assert_eq!(serde_json::to_value(&read).unwrap(), entry);
            assert_eq!(Capability::new("example.notes/v1", want).unwrap(), read);
        }
    }
    let mandatory = Capability::new("example.notes/v1", Want::Mandatory).unwrap();
    assert_eq!(
        serde_json::to_value(&mandatory).unwrap(),
        json!({"capability": "example.notes/v1", "need": "mandatory"})
    );
    assert_eq!(mandatory.shown_delivery(), Delivery::Direct);
    assert!(Capability::new("", Want::Mandatory).is_err());
}

#[test]
fn a_skill_of_any_source_follows_the_same_need_and_delivery_rules() {
    let package = SkillSource::Package(PackageName::parse("@example/skill-notes").unwrap());
    let github = SkillSource::Github(
        GithubSkill::new("github:example-owner/skills#notes", COMMIT, CONTENT).unwrap(),
    );
    let folder = SkillSource::Folder(FolderSkill::parse("release-notes").unwrap());
    for source in [package, github, folder] {
        for (want, need, delivery) in [
            (Want::Mandatory, "mandatory", None),
            (
                Want::Recommended(SkillDelivery::Pinned),
                "recommended",
                Some("pinned"),
            ),
            (
                Want::Recommended(SkillDelivery::Search),
                "recommended",
                Some("search"),
            ),
            (
                Want::Optional(SkillDelivery::Pinned),
                "optional",
                Some("pinned"),
            ),
            (
                Want::Optional(SkillDelivery::Search),
                "optional",
                Some("search"),
            ),
        ] {
            let made = Skill::new(source.clone(), want);
            let sent = serde_json::to_value(&made).unwrap();
            assert_eq!(sent["need"], need, "{sent}");
            assert_eq!(sent.get("delivery").and_then(Value::as_str), delivery);
            match &source {
                SkillSource::Github(_) => {
                    assert_eq!(sent["commit"], COMMIT);
                    assert_eq!(sent["content_sha256"], CONTENT);
                }
                SkillSource::Package(_) | SkillSource::Folder(_) => {
                    assert!(sent.get("commit").is_none(), "{sent}");
                    assert!(sent.get("content_sha256").is_none(), "{sent}");
                }
            }
            assert_eq!(decoded::<Skill>(sent.clone()).unwrap(), made, "{sent}");

            // A mandatory skill named with a delivery, or another without one.
            let mut flipped = sent.clone();
            match delivery {
                None => flipped["delivery"] = json!("pinned"),
                Some(_) => {
                    flipped.as_object_mut().unwrap().remove("delivery");
                }
            }
            let mut direct = sent.clone();
            direct["delivery"] = json!("direct");
            let mut null = sent.clone();
            null["delivery"] = Value::Null;
            for wrong in [flipped, direct, null] {
                assert!(decoded::<Skill>(wrong.clone()).is_err(), "{wrong}");
            }
        }
    }
}

#[test]
fn a_flow_named_with_a_delivery_is_refused_whatever_its_need() {
    for (name, need) in [
        ("mandatory", Need::Mandatory),
        ("recommended", Need::Recommended),
        ("optional", Need::Optional),
    ] {
        let entry = json!({"flow": "@example/flow-review", "need": name});
        let flow: Flow = decoded(entry.clone()).unwrap();
        assert_eq!(flow.need, need);
        assert_eq!(serde_json::to_value(&flow).unwrap(), entry);
        let made = Flow {
            flow: PackageName::parse("@example/flow-review").unwrap(),
            need,
        };
        assert_eq!(made, flow);
        for delivery in [
            json!("direct"),
            json!("pinned"),
            json!("search"),
            Value::Null,
        ] {
            let mut wrong = entry.clone();
            wrong["delivery"] = delivery;
            assert!(decoded::<Flow>(wrong.clone()).is_err(), "{wrong}");
        }
    }
}

/// A body goes back exactly as it came: with the members the editor doesn't
/// show, and without `options` when it came without them.
#[test]
fn a_body_keeps_what_the_editor_doesnt_show() {
    let bare = json!({"capabilities": [], "flows": [], "prompt": "PROMPT.md", "skills": []});
    let with = |more: Value| {
        let mut body = bare.clone();
        body.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        body
    };
    for body in [
        bare.clone(),
        with(json!({"options": []})),
        with(json!({
            "activation": [{"contexts": [{"harness": "any", "model_family": "any"}],
                "target": "agent"}],
            "implements": ["prefrontal/persona@1"],
            "routing": {"eq": 90, "iq": 100},
        })),
        with(json!({"newer": null})),
    ] {
        let read: Body = decoded(body.clone()).unwrap();
        assert_eq!(serde_json::to_value(&read).unwrap(), body);
    }

    // An option added to a body that came without any is sent.
    let mut read: Body = decoded(bare.clone()).unwrap();
    let option = json!({"default": "short", "id": "length", "title": "Length",
        "values": [{"id": "short", "title": "Short"}]});
    read.options.push(decoded(option.clone()).unwrap());
    assert_eq!(
        serde_json::to_value(&read).unwrap(),
        with(json!({"options": [option]}))
    );

    assert!(decoded::<Body>(json!([[], [], "PROMPT.md", []])).is_err());
    let full = with(json!({"options": [], "routing": {}}));
    let text = serde_json::to_string(&full).unwrap();
    for (member, value) in full.as_object().unwrap() {
        let repeated = format!("{{{}:{},{}", json!(member), value, &text[1..]);
        assert!(from_bytes::<Body>(&repeated).is_err(), "{repeated}");
        if !matches!(member.as_str(), "options" | "routing") {
            let mut missing = full.clone();
            missing.as_object_mut().unwrap().remove(member);
            assert!(decoded::<Body>(missing.clone()).is_err(), "{missing}");
        }
        if member != "routing" {
            for wrong in [json!(true), json!({}), Value::Null] {
                let mut mistyped = full.clone();
                mistyped[member] = wrong;
                assert!(decoded::<Body>(mistyped.clone()).is_err(), "{mistyped}");
            }
        }
    }
}

/// Checks that `entry` is read, and that no broken form of it is: as a
/// positional array, with an unknown member, with any member left out, with
/// any member of the wrong type, or with any member given twice (the same
/// value both times as well). Every member of `entry` must be one that `T`
/// can't be read without.
fn refuses_every_broken_form<T: de::DeserializeOwned>(entry: &Value) {
    assert!(decoded::<T>(entry.clone()).is_ok(), "{entry}");
    let members = entry.as_object().unwrap();

    let positional = Value::Array(members.values().cloned().collect());
    assert!(decoded::<T>(positional.clone()).is_err(), "{positional}");
    for value in [json!(true), Value::Null, json!({})] {
        let mut unknown = entry.clone();
        unknown["grants"] = value;
        assert!(decoded::<T>(unknown.clone()).is_err(), "{unknown}");
    }

    let text = serde_json::to_string(entry).unwrap();
    for (member, value) in members {
        let mut missing = entry.clone();
        missing.as_object_mut().unwrap().remove(member);
        assert!(decoded::<T>(missing.clone()).is_err(), "{missing}");
        for wrong in [json!(true), json!({})] {
            let mut mistyped = entry.clone();
            mistyped[member] = wrong;
            assert!(decoded::<T>(mistyped.clone()).is_err(), "{mistyped}");
        }
        let repeated = format!("{{{}:{},{}", json!(member), value, &text[1..]);
        assert!(from_bytes::<T>(&repeated).is_err(), "{repeated}");
    }
}

#[test]
fn every_entry_kind_refuses_unknown_missing_mistyped_and_repeated_members() {
    refuses_every_broken_form::<Capability>(
        &json!({"capability": "example.notes/v1", "delivery": "search", "need": "optional"}),
    );
    refuses_every_broken_form::<Skill>(
        &json!({"delivery": "search", "need": "optional", "skill": "@example/skill-notes"}),
    );
    refuses_every_broken_form::<Skill>(&github("github:example-owner/skills#notes"));
    refuses_every_broken_form::<Flow>(&json!({"flow": "@example/flow-review", "need": "optional"}));
    refuses_every_broken_form::<Choice>(&json!({"id": "short", "title": "Short"}));
    refuses_every_broken_form::<OptionDef>(&json!({
        "default": "short",
        "id": "length",
        "title": "Length",
        "values": [{"id": "short", "title": "Short"}],
    }));
    refuses_every_broken_form::<Diagnostic>(
        &json!({"code": "c", "column": 2, "kind": "k", "line": 1, "message": "m"}),
    );
    refuses_every_broken_form::<Selector>(
        &json!({"package": "local:persona-notes", "version": "v"}),
    );

    // A need is one of three lowercase words.
    for need in ["Mandatory", "OPTIONAL", "required", ""] {
        let entry = json!({"flow": "@example/flow-review", "need": need});
        assert!(decoded::<Flow>(entry.clone()).is_err(), "{entry}");
    }

    // A choice's message tool is the service's: kept when there, never null,
    // never given twice.
    let with_tool = json!({"id": "short", "message_tool": "say", "title": "Short"});
    let choice: Choice = decoded(with_tool.clone()).unwrap();
    assert_eq!(choice.message_tool.as_deref(), Some("say"));
    assert_eq!(serde_json::to_value(&choice).unwrap(), with_tool);
    let mut null_tool = with_tool.clone();
    null_tool["message_tool"] = Value::Null;
    assert!(decoded::<Choice>(null_tool).is_err());
    let repeated = r#"{"id":"short","message_tool":"say","message_tool":"say","title":"Short"}"#;
    assert!(from_bytes::<Choice>(repeated).is_err());
}

#[test]
fn the_github_skill_form_holds_at_each_boundary() {
    for reference in [
        "github:1/r#s",
        "github:a-b-c/r#s",
        "github:o/-r_#s",
        "github:o/r--x#s",
        "github:o/r#1",
        "github:o/r#s--t",
        "github:o/..r#s",
    ] {
        assert!(decoded::<Skill>(github(reference)).is_ok(), "{reference}");
        assert!(
            GithubSkill::new(reference, COMMIT, CONTENT).is_ok(),
            "{reference}"
        );
    }
    for reference in [
        "github:-/r#s",
        "github:o/r#-",
        "github:o/r#s_t",
        "github:o/r+x#s",
        "github:o/r x#s",
        "github:ö/r#s",
        "github:o/r#s#t",
        "github:o/r#sKill",
        "Github:o/r#s",
    ] {
        assert!(decoded::<Skill>(github(reference)).is_err(), "{reference}");
        assert!(
            GithubSkill::new(reference, COMMIT, CONTENT).is_err(),
            "{reference}"
        );
    }
}

#[test]
fn a_github_skill_pin_is_exactly_its_length_in_lowercase_hexadecimal() {
    let pinned = |commit: &str, content: &str| {
        json!({
            "commit": commit,
            "content_sha256": content,
            "need": "mandatory",
            "skill": "github:o/r#s",
        })
    };
    assert!(decoded::<Skill>(pinned(COMMIT, CONTENT)).is_ok());
    let commit41 = format!("{COMMIT}0");
    let commit_not_hex = COMMIT.replace('0', "g");
    let content65 = format!("{CONTENT}0");
    let content_upper = CONTENT.to_uppercase();
    for (commit, content) in [
        (commit41.as_str(), CONTENT),
        (commit_not_hex.as_str(), CONTENT),
        (CONTENT, COMMIT),
        (CONTENT, CONTENT),
        (COMMIT, COMMIT),
        (COMMIT, content65.as_str()),
        (COMMIT, content_upper.as_str()),
    ] {
        let entry = pinned(commit, content);
        assert!(decoded::<Skill>(entry.clone()).is_err(), "{entry}");
    }
}

#[test]
fn a_misspelt_github_prefix_is_refused_with_or_without_pins() {
    for reference in [
        "gitHub:o/r#s",
        "github/o/r#s",
        "github::o/r#s",
        "github :o/r#s",
        " github:o/r#s",
        "gh:o/r#s",
        "github:",
    ] {
        let bare = json!({"need": "mandatory", "skill": reference});
        assert!(decoded::<Skill>(bare.clone()).is_err(), "{bare}");
        assert!(decoded::<Skill>(github(reference)).is_err(), "{reference}");
        assert!(PackageName::parse(reference).is_none(), "{reference}");
    }
}

// --- Replies and refusals with fictional data ---------------------------------

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Kept {
    body: Body,
    requires: Requires,
}

#[test]
fn a_reply_with_one_package_pinned_twice_is_not_read() {
    let op = Op::CorePersonaRead;
    let body = r#"{"capabilities":[],"flows":[],"options":[],"prompt":"prompt.md","skills":[]}"#;
    let once = format!(
        r#"{{"result":{{"body":{body},"requires":{{"packages":{{"@example/skill-notes":"1.0.0"}}}}}}}}"#
    );
    let kept = success::<Kept>(op, once.as_bytes()).unwrap();
    assert_eq!(kept.requires.packages.0.len(), 1);
    assert_eq!(kept.body.prompt, "prompt.md");
    for packages in [
        r#"{"@example/skill-notes":"1.0.0","@example/skill-notes":"1.1.0"}"#,
        r#"{"@example/skill-notes":"1.0.0","@example/skill-notes":"1.0.0"}"#,
    ] {
        let twice =
            format!(r#"{{"result":{{"body":{body},"requires":{{"packages":{packages}}}}}}}"#);
        assert!(
            matches!(
                success::<Kept>(op, twice.as_bytes()),
                Err(Failure::Malformed)
            ),
            "{twice}"
        );
    }
    // One broken declaration makes the whole reply unreadable, so nothing
    // from it can be edited or sent back.
    let one_pin = format!(
        r#"{{"result":{{"body":{{"capabilities":[],"flows":[],"options":[],"prompt":"prompt.md","skills":[{{"commit":"{COMMIT}","need":"mandatory","skill":"github:o/r#s"}}]}},"requires":{{"packages":{{}}}}}}}}"#
    );
    assert!(matches!(
        success::<Kept>(op, one_pin.as_bytes()),
        Err(Failure::Malformed)
    ));
}

#[test]
fn refusal_details_are_checked_for_shape_and_type_only_as_given() {
    let refused = |code: &str, detail: Option<Value>| {
        let mut body = ErrorBody::new(code, "prose");
        body.detail = detail;
        Refusal::from_module(&body)
    };
    let malformed = |code: &str| Refusal::Malformed { code: code.into() };

    // A refused field is a field error, options included.
    assert_eq!(
        refused("invalid_params", Some(json!({"field": "body.options"}))),
        Refusal::InvalidField {
            field: "body.options".into()
        }
    );

    // Template problems: each one an object with every member.
    let problem = json!({"code": "c", "column": null, "kind": "k", "line": null, "message": "m"});
    assert!(matches!(
        refused(
            "persona_template_invalid",
            Some(json!({"errors": [problem.clone()]}))
        ),
        Refusal::TemplateInvalid { .. }
    ));
    let mut no_message = problem.clone();
    no_message["message"] = Value::Null;
    let mut extra = problem.clone();
    extra["hint"] = json!("");
    for detail in [
        json!({"errors": [["c", null, "k", null, "m"]]}),
        json!({"errors": [no_message]}),
        json!({"errors": [extra]}),
        json!({"errors": problem}),
        json!([{"errors": [problem]}]),
    ] {
        assert_eq!(
            refused("persona_template_invalid", Some(detail.clone())),
            malformed("persona_template_invalid"),
            "{detail}"
        );
    }

    // Typed values: counts and versions are whole numbers, names are text.
    for (code, detail) in [
        ("persona_chain_too_deep", json!({"depth": "3"})),
        ("persona_chain_too_deep", json!({"depth": -1})),
        (
            "persona_version_exists",
            json!({"digest": "d", "version": -1}),
        ),
        (
            "persona_version_exists",
            json!({"digest": "d", "version": 1.5}),
        ),
        ("persona_name_taken", json!({"name": null})),
        ("persona_in_move", json!({"agents": "alpha"})),
        ("persona_option_changed", json!({"option": 3})),
        ("persona_base_unsupported", json!({})),
    ] {
        assert_eq!(
            refused(code, Some(detail.clone())),
            malformed(code),
            "{code} {detail}"
        );
    }

    // A code read as sent keeps an absent detail apart from an empty one.
    assert_eq!(
        refused("store_busy", None),
        Refusal::Other {
            code: "store_busy".into(),
            detail: None,
        }
    );
    assert_eq!(
        refused("store_busy", Some(json!({}))),
        Refusal::Other {
            code: "store_busy".into(),
            detail: Some(json!({})),
        }
    );
}
