//! Options: what an edit or a new persona may do to them before anything is
//! sent, played with made-up personas.
//!
//! The made-up kept persona `sorter` builds on the Catalog persona
//! `@acme/writer`. Its body copies two of the base's options: `reply`,
//! whose choices name tools, and `length`, whose default it overrides. It
//! declares `tone` itself.

use serde_json::{Value, json};
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use super::*;
use crate::wire::Op;
use crate::wire::persona_authoring::{
    Digest, Failure, OptionDef, Refusal, Slug,
    private::{FlatDraft, Installed, KeptVersion, list_reply, read_reply},
};

/// Fictional digests for the made-up replies.
const ALPHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const BRAVO: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

const WRITER: &str = "@acme/writer";
const SORTER: &str = "local:persona-sorter";

// --- Who and where ------------------------------------------------------------

fn digest(digest: &str) -> Digest {
    Digest::parse(digest).unwrap()
}

fn slug(name: &str) -> Slug {
    Slug::parse(name).unwrap()
}

fn sorter_v2() -> SlotReference {
    SlotReference {
        slug: slug("sorter"),
        digest: digest(BRAVO),
    }
}

fn mac() -> ComputerId {
    ComputerId::new("computer-mac")
}

fn key(key: &str) -> RequestKey {
    RequestKey::new(key).unwrap()
}

fn writer() -> Option<Base> {
    Some(Base::Catalog(PackageName::parse(WRITER).unwrap()))
}

fn other_base() -> Option<Base> {
    Some(Base::Catalog(PackageName::parse("@acme/editor").unwrap()))
}

/// An installed selection listing both made-up Catalog personas.
fn installed(revision: u64) -> InstalledSelection {
    let persona = |name: &str, version: &str| Installed {
        name: PackageName::parse(name).unwrap(),
        kind: PackageKind::Persona,
        version: version.to_owned(),
    };
    InstalledSelection {
        revision,
        installed: vec![persona(WRITER, "1.2.0"), persona("@acme/editor", "2.0.0")],
    }
}

// --- Option declarations ---------------------------------------------------------

fn choice(id: &str, title: &str) -> Value {
    json!({"id": id, "title": title})
}

fn tool_choice(id: &str, tool: &str, title: &str) -> Value {
    json!({"id": id, "message_tool": tool, "title": title})
}

fn option(id: &str, title: &str, default: &str, values: Vec<Value>) -> Value {
    json!({"default": default, "id": id, "title": title, "values": values})
}

/// The base's `reply`, copied into the kept body with its tools.
fn reply() -> Value {
    option(
        "reply",
        "Reply",
        "notify",
        vec![
            tool_choice("say", "say", "Say"),
            tool_choice("notify", "notify", "Notify"),
        ],
    )
}

/// The base's `length`, with the kept body's own default.
fn length() -> Value {
    option(
        "length",
        "Length",
        "long",
        vec![choice("short", "Short"), choice("long", "Long")],
    )
}

/// The sorter's own `tone`.
fn tone() -> Value {
    option(
        "tone",
        "Tone",
        "plain",
        vec![choice("plain", "Plain"), choice("warm", "Warm")],
    )
}

/// A new option nobody else declares.
fn pace() -> Value {
    option(
        "pace",
        "Pace",
        "calm",
        vec![choice("calm", "Calm"), choice("brisk", "Brisk")],
    )
}

fn kept_options() -> Value {
    json!([reply(), length(), tone()])
}

fn defs(options: Value) -> Vec<OptionDef> {
    serde_json::from_value(options).unwrap()
}

// --- Made-up replies ---------------------------------------------------------------

fn sorter_list() -> Result<PersonaList, Failure> {
    let row = |version_digest: &str, version: u64, latest: bool| {
        json!({
            "created_at_ms": 0,
            "description": "Sorts the inbox.",
            "digest": version_digest,
            "extends": null,
            "forked_from": null,
            "id": SORTER,
            "latest": latest,
            "lineage": "<lineage>",
            "name": SORTER,
            "selectable": true,
            "selector": {"package": SORTER, "version": version_digest},
            "slot": format!("{SORTER}@{version_digest}"),
            "source": {"digest": version_digest, "kind": "local"},
            "title": "Sorter",
            "updated_at_ms": 0,
            "version": version,
        })
    };
    let rows = json!([row(ALPHA, 1, false), row(BRAVO, 2, true)]);
    let body = serde_json::to_vec(&json!({"result": {"personas": rows}})).unwrap();
    list_reply(Ok(&body))
}

/// The sorter's v2 as `persona.read` gives it, built on `extends` if given.
fn sorter_read(extends: Option<&str>, options: Value) -> Result<KeptVersion, Failure> {
    let mut body = json!({
        "capabilities": [],
        "flows": [],
        "options": options,
        "prompt": "prompt.md",
        "skills": [],
    });
    let mut packages = json!({});
    if let Some(base) = extends {
        body["extends"] = json!(base);
        packages[base] = json!("1.2.0");
    }
    let reply = json!({"result": {
        "body": body,
        "created_at_ms": 0,
        "digest": BRAVO,
        "edited_from": null,
        "extends": extends,
        "forked_from": null,
        "latest": true,
        "lineage": "<lineage>",
        "message_tool_snapshot": {},
        "name": SORTER,
        "prompt": "Sort the inbox.\n",
        "requires": {"packages": packages},
        "summary": "Sorts the inbox.",
        "title": "Sorter",
        "updated_at_ms": 0,
        "version": 2,
    }});
    read_reply(&digest(BRAVO), Ok(&serde_json::to_vec(&reply).unwrap()))
}

// --- Openings ------------------------------------------------------------------------

fn open(token: u64, computer: ComputerId) -> Opening {
    Opening::new(OpeningToken(token), computer, 1)
}

/// An opening on the Mac with the sorter's v2 (built on `extends`, with
/// `options`) chosen, listed and read, so it may be edited.
fn editing(owner: &WriteOwner, extends: Option<&str>, options: Value) -> Opening {
    let mut opening = open(1, mac());
    opening.select(Some(sorter_v2()));
    let list = opening.issue_list(owner);
    assert_eq!(opening.list_landed(&list, sorter_list()), Landed::Installed);
    let read = opening.issue_read(owner).unwrap();
    assert_eq!(
        opening.read_landed(&read, sorter_read(extends, options)),
        Landed::Installed
    );
    assert!(opening.may_edit(owner).is_ok());
    opening
}

/// The based sorter, open for editing.
fn based(owner: &WriteOwner) -> Opening {
    editing(owner, Some(WRITER), kept_options())
}

fn set_options(opening: &mut Opening, options: Value) {
    assert!(opening.edit(|text| text.options = defs(options)));
}

fn blocked(reason: OptionsBlocked) -> Result<Reservation, NotReserved> {
    Err(NotReserved::NotEligible(NotEligible::Options(reason)))
}

fn save_bytes(params: Value) -> Vec<u8> {
    crate::wire::request(Op::CorePersonaSave, &params).2
}

/// The based sorter's edit to `options`, as the service is sent it.
fn sorter_save(options: Value, request_key: &str) -> Vec<u8> {
    sorter_save_with("Sort the inbox.\n", options, request_key)
}

fn sorter_save_with(prompt: &str, options: Value, request_key: &str) -> Vec<u8> {
    save_bytes(json!({
        "body": {
            "capabilities": [],
            "extends": WRITER,
            "flows": [],
            "options": options,
            "prompt": "prompt.md",
            "skills": [],
        },
        "digest": BRAVO,
        "prompt": prompt,
        "request_key": request_key,
        "requires": {"packages": {WRITER: "1.2.0"}},
        "summary": "Sorts the inbox.",
        "title": "Sorter",
    }))
}

/// Reserves the typed edit and releases it, returning what went out.
fn save_edit(opening: &mut Opening, owner: &mut WriteOwner, request_key: &str) -> Vec<u8> {
    let reservation = opening.reserve_edit(owner, key(request_key)).unwrap();
    opening.release(owner, &reservation).unwrap().write().body()
}

/// Every way to send `opening`'s typed edit sends nothing, for `reason`.
fn edit_refused(opening: &mut Opening, owner: &WriteOwner, reason: OptionsBlocked) {
    let text = opening.text().cloned();
    assert_eq!(opening.reserve_edit(owner, key("refused")), blocked(reason));
    assert!(owner.is_free(&mac()));
    assert!(!owner.is_spent(&key("refused")));
    assert_eq!(opening.text().cloned(), text);
}

// --- Edits ---------------------------------------------------------------------------

/// `tone` with a new title, a choice renamed, one added, another order and
/// another default.
fn voice() -> Value {
    option(
        "tone",
        "Voice",
        "bright",
        vec![
            choice("warm", "Warmer"),
            choice("bright", "Bright"),
            choice("plain", "Plain"),
        ],
    )
}

#[test]
fn an_edit_that_adds_or_changes_an_option_saves_exactly_that_with_no_preview() {
    for (options, request_key) in [
        (json!([reply(), length(), tone(), pace()]), "added"),
        (json!([reply(), length(), voice()]), "changed"),
    ] {
        let mut owner = WriteOwner::new();
        let mut opening = based(&owner);
        set_options(&mut opening, options.clone());
        assert_eq!(
            save_edit(&mut opening, &mut owner, request_key),
            sorter_save(options, request_key)
        );
    }
}

#[test]
fn an_edit_without_a_base_saves_its_changed_option() {
    let mut owner = WriteOwner::new();
    let mut opening = editing(&owner, None, json!([tone()]));
    set_options(&mut opening, json!([voice()]));
    let sent = save_edit(&mut opening, &mut owner, "unbased");
    let expected = save_bytes(json!({
        "body": {
            "capabilities": [],
            "flows": [],
            "options": [voice()],
            "prompt": "prompt.md",
            "skills": [],
        },
        "digest": BRAVO,
        "prompt": "Sort the inbox.\n",
        "request_key": "unbased",
        "requires": {"packages": {}},
        "summary": "Sorts the inbox.",
        "title": "Sorter",
    }));
    assert_eq!(sent, expected);
}

/// Only the service knows which options the base declares: a change to one of
/// them goes out, and its refusal is what the person reads.
#[test]
fn a_change_to_an_option_of_the_base_is_left_to_the_service() {
    let mut owner = WriteOwner::new();
    let mut opening = based(&owner);
    let mut size = length();
    size["title"] = json!("Size");
    let options = json!([reply(), size, tone()]);
    set_options(&mut opening, options.clone());
    let reservation = opening.reserve_edit(&owner, key("size")).unwrap();
    let dispatch = opening.release(&mut owner, &reservation).unwrap();
    assert_eq!(dispatch.write().body(), sorter_save(options, "size"));
    let mut refused = ErrorBody::new("persona_option_changed", "changed");
    refused.detail = Some(json!({"option": "length"}));
    assert_eq!(
        owner.write_answered(dispatch.ticket(), Err(&CallError::Module(refused))),
        Answered::Refused(Refusal::OptionChanged {
            option: "length".into()
        })
    );
    assert!(owner.is_free(&mac()));
}

#[test]
fn an_edit_that_leaves_options_alone_sends_them_back_exactly_once() {
    // The kept body copies a base's option with its tools and overrides
    // another's default.
    let mut owner = WriteOwner::new();
    let mut opening = based(&owner);
    assert!(opening.edit(|text| text.prompt = "Sort it all.\n".into()));
    let reservation = opening.reserve_edit(&owner, key("prompt")).unwrap();
    let dispatch = opening.release(&mut owner, &reservation).unwrap();
    assert_eq!(
        dispatch.write().body(),
        sorter_save_with("Sort it all.\n", kept_options(), "prompt")
    );
    assert_eq!(
        opening.release(&mut owner, &reservation),
        Err(NotReserved::Retired)
    );
}

#[test]
fn an_edit_that_breaks_an_options_rule_writes_nothing() {
    let mut mood = tone();
    mood["id"] = json!("mood");
    let tooled_tone = option(
        "tone",
        "Tone",
        "plain",
        vec![choice("plain", "Plain"), tool_choice("warm", "say", "Warm")],
    );
    let swapped = option(
        "reply",
        "Reply",
        "notify",
        vec![
            tool_choice("say", "notify", "Say"),
            tool_choice("notify", "notify", "Notify"),
        ],
    );
    let dropped = option(
        "reply",
        "Reply",
        "notify",
        vec![tool_choice("notify", "notify", "Notify")],
    );
    let tooled_pace = option(
        "pace",
        "Pace",
        "calm",
        vec![tool_choice("calm", "say", "Calm")],
    );
    let mut second_tone = pace();
    second_tone["id"] = json!("tone");
    let mut stray = pace();
    stray["default"] = json!("slow");
    let removed = |id: &str| OptionsBlocked::Removed { id: id.into() };
    let tools = |id: &str| OptionsBlocked::MessageTool { id: id.into() };
    for (options, reason) in [
        (json!([reply(), tone()]), removed("length")),
        // Another id is another option, so the first one is gone.
        (json!([reply(), length(), mood]), removed("tone")),
        (
            json!([reply(), tone(), length()]),
            OptionsBlocked::Reordered,
        ),
        (json!([reply(), length(), tooled_tone]), tools("tone")),
        (json!([swapped, length(), tone()]), tools("reply")),
        (json!([dropped, length(), tone()]), tools("reply")),
        (
            json!([reply(), length(), tone(), tooled_pace]),
            tools("pace"),
        ),
        (
            json!([reply(), length(), tone(), second_tone]),
            OptionsBlocked::Repeated { id: "tone".into() },
        ),
        (
            json!([reply(), length(), tone(), stray]),
            OptionsBlocked::Malformed { id: "pace".into() },
        ),
    ] {
        let owner = WriteOwner::new();
        let mut opening = based(&owner);
        set_options(&mut opening, options);
        edit_refused(&mut opening, &owner, reason);
    }
}

#[test]
fn changing_the_base_of_an_edit_writes_nothing() {
    let owner = WriteOwner::new();
    let mut opening = based(&owner);
    assert!(opening.edit(|text| text.extends = other_base()));
    assert_eq!(
        opening.reserve_edit(&owner, key("rebase")),
        Err(NotReserved::NotEligible(NotEligible::Blocked(
            Blocked::BaseChanged
        )))
    );
    assert!(!owner.is_spent(&key("rebase")));
}

#[test]
fn options_typed_after_the_review_send_nothing() {
    let mut owner = WriteOwner::new();
    let mut opening = based(&owner);
    set_options(&mut opening, json!([reply(), length(), tone(), pace()]));
    let reservation = opening.reserve_edit(&owner, key("reviewed")).unwrap();
    let mut brisk = pace();
    brisk["default"] = json!("brisk");
    set_options(&mut opening, json!([reply(), length(), tone(), brisk]));
    assert_eq!(
        opening.release(&mut owner, &reservation),
        Err(NotReserved::Retired)
    );
    assert!(owner.is_free(&mac()));
    assert!(!owner.is_spent(&key("reviewed")));
}

// --- New personas ------------------------------------------------------------------------

fn capability() -> Value {
    json!({"capability": "prefrontal:work/v1", "need": "mandatory"})
}

/// A made-up new persona with `options`, built on `extends` if given.
fn new_draft(extends: Option<Base>, options: Value) -> FlatDraft {
    FlatDraft {
        capabilities: vec![serde_json::from_value(capability()).unwrap()],
        extends,
        flows: vec![],
        options: defs(options),
        prompt: "Write at a {{ options.pace }} pace.\n".into(),
        skills: vec![],
        slug: slug("plain-writer"),
        summary: "Writes plainly.".into(),
        title: "Plain writer".into(),
    }
}

/// The create of [`new_draft`], as the service is sent it.
fn create_bytes(extends: Option<&str>, options: Value, request_key: &str) -> Vec<u8> {
    let mut params = json!({
        "capabilities": [capability()],
        "flows": [],
        "options": options,
        "prompt": "Write at a {{ options.pace }} pace.\n",
        "request_key": request_key,
        "skills": [],
        "slug": "plain-writer",
        "summary": "Writes plainly.",
        "title": "Plain writer",
    });
    if let Some(base) = extends {
        params["extends"] = json!(base);
    }
    params.sort_all_objects();
    save_bytes(params)
}

#[test]
fn a_new_persona_declares_its_options_with_or_without_a_base() {
    for (extends, base, options) in [
        (None, None, json!([pace()])),
        (writer(), Some(WRITER), json!([pace()])),
        (writer(), Some(WRITER), json!([])),
    ] {
        let mut owner = WriteOwner::new();
        let mut opening = open(1, mac());
        opening.set_installed(installed(1)).unwrap();
        let draft = new_draft(extends, options.clone());
        let reservation = opening.reserve_create(&owner, draft, key("new")).unwrap();
        let dispatch = opening.release(&mut owner, &reservation).unwrap();
        assert_eq!(dispatch.write().body(), create_bytes(base, options, "new"));
    }
}

#[test]
fn a_new_persona_names_no_tool_and_no_id_twice() {
    // As the recorded `message-tool-option` save, which the service
    // refuses: a choice naming a tool is never sent.
    let tooled = option(
        "reply",
        "Reply",
        "say",
        vec![tool_choice("say", "say", "Say")],
    );
    for (options, reason) in [
        (
            json!([tooled]),
            OptionsBlocked::MessageTool { id: "reply".into() },
        ),
        (
            json!([pace(), pace()]),
            OptionsBlocked::Repeated { id: "pace".into() },
        ),
    ] {
        let owner = WriteOwner::new();
        let mut opening = open(1, mac());
        opening.set_installed(installed(1)).unwrap();
        let draft = new_draft(writer(), options);
        assert_eq!(
            opening.reserve_create(&owner, draft, key("refused")),
            blocked(reason)
        );
        assert!(owner.is_free(&mac()));
        assert!(!owner.is_spent(&key("refused")));
    }
}
