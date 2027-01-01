//! The hire form and a head's proposal driven through a window with recorded
//! replies from Prefrontal's samples: what each press sends, exactly,
//! and that nothing goes without one.

use std::{cell::RefCell, rc::Rc};

use alfonso_core::gate::Gate;
use alfonso_core::panes::hire::{Folders, Head, Place};
use alfonso_core::wire::Op;
use alfonso_core::wire::import_run::NewAvatar;
use rune::{KeyEvent, Runtime};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::scenes::sample;
use super::*;
use crate::panes::ask_dialog::proposal as card;
use crate::screen_tests::{click, rect_of, settle, window_of};

pub(super) type Calls = Rc<RefCell<Vec<(Op, Value)>>>;

#[test]
fn page_fault_a_workspace_heads_purpose_hint_is_independent_of_the_persona_description() {
    use crate::screen_tests::{gpu::Pictures, press_key};
    use alfonso_core::panes::details_dialog::Reading;

    let (width, height) = (1280, 800);
    let mut rt = window_of((width as f32, height as f32));
    let (_, show) = scenes::SCENES
        .iter()
        .find(|(name, _)| *name == "hire-heads-you")
        .unwrap();
    rt.update(|s, _| show(s));
    settle(&mut rt, 8);
    press_key(&mut rt, rune::Key::Tab);
    let [x, y, w, h] = rect_of(&rt, PURPOSE).expect("purpose field");
    let field_pixels = |rgba: Vec<u8>| {
        rgba.chunks_exact(width as usize * 4)
            .skip(y.ceil() as usize)
            .take(h.floor() as usize - 1)
            .flat_map(|row| {
                row[x.ceil() as usize * 4..(x + w).floor() as usize * 4]
                    .iter()
                    .copied()
            })
            .collect::<Vec<_>>()
    };
    let mut pictures = Pictures::sized(width, height);
    let before = field_pixels(pictures.capture(&mut rt));
    rt.update(|s, _| {
        let form = &mut opened_mut(s, crate::state::FIRST).expect("hire form").form;
        let Reading::Read(read) = &mut form.personas else {
            panic!("the personas have been read")
        };
        for choice in &mut read.choices {
            choice.description = "Another description from the catalog.".into();
        }
        assert_eq!(
            form.persona().unwrap().description,
            "Another description from the catalog."
        );
    });
    settle(&mut rt, 3);
    let after = field_pixels(pictures.capture(&mut rt));
    assert!(
        before == after,
        "the persona’s description changed the purpose field"
    );
}

/// The avatar a sample's request names, as the form holds one.
fn sampled_avatar(case: &Value) -> NewAvatar {
    let avatar = &case["request"]["params"]["avatar"];
    NewAvatar {
        kind: avatar["type"].as_str().expect("a type").into(),
        genome: hex::decode(avatar["genome"].as_str().expect("a genome"))
            .expect("hex")
            .into(),
        version: avatar["version"]
            .as_u64()
            .map(|value| value.try_into().unwrap()),
    }
}

/// The avatar the open form shows.
pub(super) fn shown_avatar(s: &App) -> NewAvatar {
    opened(s, crate::state::FIRST)
        .and_then(|opened| opened.form.avatar())
        .cloned()
        .expect("the form shows an avatar")
}

/// The sample `name`'s hire request as the form sends it: with the avatar
/// the form shows, which the form draws for every hire, and which the
/// samples recorded before avatars don't name.
pub(super) fn sent_with_shown_avatar(rt: &Runtime<App>, name: &str) -> Value {
    let mut params = sent_for(&sample(name));
    params["avatar"] = shown_avatar(&rt.state).wire();
    params
}

/// What the form sends for the hire of `case`. A sample gives a persona from
/// the Catalog by its id, and the form names its package, as the sample
/// `hire-paired-desktop` does.
pub(super) fn sent_for(case: &Value) -> Value {
    let mut params = case["request"]["params"].clone();
    if let Some(package) = params["persona"].as_str().filter(|id| id.starts_with('@')) {
        params["persona"] = json!({ "package": package });
    }
    params
}

/// One case of Prefrontal's pinned `agent-configuration` samples.
pub(super) fn configuration_sample(name: &str) -> Value {
    let samples: Value = serde_json::from_str(include_str!(
        "../../../fixtures/agent-configuration-v1.5/samples.json"
    ))
    .expect("the pinned samples");
    samples[name].clone()
}

/// Prefrontal's and routing's recorded answers. A hire answers with the
/// replies in `hires`, one per call, in order, and an answer to a proposal
/// with those `answers` name the same way: "ok", "refused" for the
/// samples' refusal of a reply, or "lost" for none.
fn replies(
    calls: &Calls,
    hires: &[&str],
    answers: &[&str],
    op: Op,
    params: Value,
) -> Result<Vec<u8>, CallError> {
    let mut seen = calls.borrow_mut();
    let count = seen.iter().filter(|(sent, _)| *sent == op).count();
    seen.push((op, params.clone()));
    let reply = match op {
        Op::CoreAgentPersonaChoices => sample("persona-choices-before-hire")["reply"].clone(),
        Op::RoutingHeadChoices => json!({"result": {
            "catalog_version": "1",
            "runner_module": params["runner_module"],
            "models": routing_models(&params),
        }}),
        Op::CoreAgentHire => sample(hires[count.min(hires.len() - 1)])["reply"].clone(),
        // The Made of row's read of the persona picked.
        Op::CoreAgentConfiguration => {
            let mut reply = configuration_sample("persona_defaults")["reply"].clone();
            reply["result"]["persona"]["id"] = params["personaId"].clone();
            reply
        }
        Op::CoreAskAnswer => match answers[count.min(answers.len() - 1)] {
            "refused" => {
                let refusal = sample("ask-approve-with-reply-refused")["reply"].clone();
                return Err(CallError::Module(serde_json::from_value(refusal).unwrap()));
            }
            "lost" => {
                return Err(CallError::OutcomeUnknown(
                    std::io::Error::other("no answer came").into(),
                ));
            }
            _ => json!({"result": {"ok": true}}),
        },
        Op::CoreAskGet => sample("ask-answered-hire-started")["reply"].clone(),
        other => panic!("unexpected call: {}", other.name()),
    };
    Ok(reply.to_string().into_bytes())
}

pub(super) fn window(hires: &'static [&'static str]) -> (Runtime<App>, Calls) {
    window_answering(hires, &["ok"])
}

/// The models routing lists for the harness asked about. Model Runner's
/// list also holds models paid for by the token, which routing marks.
fn routing_models(params: &Value) -> Value {
    let mut models = vec![
        json!({"provider": "anthropic", "model": "claude-opus-4-7",
            "variants": ["low", "high"], "service_tiers": ["standard", "fast"]}),
        json!({"provider": "openai", "model": "gpt-5", "service_tiers": ["standard"]}),
    ];
    if params["harness"] == alfonso_core::wire::harness_switch::MODEL_RUNNER {
        for (provider, model) in [
            ("fireworks", "accounts/fireworks/models/deepseek-v3"),
            ("openrouter", "qwen/qwen3-coder"),
            ("workers-ai", "@cf/meta/llama-3.1-8b-instruct"),
        ] {
            models.push(json!({"provider": provider, "model": model,
                "service_tiers": ["standard"], "billing": "per_token", "pin_only": true}));
        }
    }
    Value::Array(models)
}

fn window_answering(
    hires: &'static [&'static str],
    answers: &'static [&'static str],
) -> (Runtime<App>, Calls) {
    window_sized((1400., 1000.), hires, answers)
}

/// [`window_answering`] in a window of `size`.
pub(super) fn window_sized(
    size: (f32, f32),
    hires: &'static [&'static str],
    answers: &'static [&'static str],
) -> (Runtime<App>, Calls) {
    let mut rt = window_of(size);
    let calls = Calls::default();
    let sent = calls.clone();
    rt.update(|s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            replies(&sent, hires, answers, op, params)
        }));
    });
    settle(&mut rt, 3);
    crate::gate::take_authorized();
    (rt, calls)
}

pub(super) fn sent(calls: &Calls, op: Op) -> Vec<Value> {
    calls
        .borrow()
        .iter()
        .filter(|(sent, _)| *sent == op)
        .map(|(_, params)| params.clone())
        .collect()
}

/// Frames until `ready` holds, at most a few seconds of them.
pub(super) fn until(rt: &mut Runtime<App>, what: &str, ready: impl Fn(&App) -> bool) {
    for _ in 0..120 {
        if ready(&rt.state) {
            return;
        }
        rt.frame(0.05);
    }
    panic!("never reached: {what}");
}

pub(super) fn press(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("control {key} is missing"));
    click(rt, rect);
    settle(rt, 4);
}

pub(super) fn form_ready(s: &App) -> bool {
    opened(s, crate::state::FIRST)
        .is_some_and(|opened| opened.form.persona().is_some() && opened.form.model().is_some())
}

/// The supervised hire the samples make: into project-reef, under its head.
pub(super) fn reef() -> Place {
    Place::project(
        "project-reef",
        "reef",
        Some(Head {
            id: "agent_00000002".into(),
            name: "head".into(),
        }),
        Folders::one("/work/hire-app/project"),
    )
}

/// Opens the form for `place`, with its key and name the sample's, and
/// types what the Alfonso is in charge of.
pub(super) fn fill(rt: &mut Runtime<App>, place: Place, name: &str, key: fn() -> String) {
    let name = name.to_owned();
    rt.update(move |s, tx| {
        let mut opened = Opened::new(s, place, 0, None);
        opened.key = key;
        opened.name = TextEdit::new(name);
        show(s, opened, tx);
    });
    settle(rt, 4);
    until(rt, "the form's personas and models are read", form_ready);
    rt.key(KeyEvent::from(rune::Key::Text(
        "Triage new GitHub issues for this project.".into(),
    )));
    settle(rt, 3);
    assert_eq!(
        opened(&rt.state, crate::state::FIRST).unwrap().purpose.text,
        "Triage new GitHub issues for this project."
    );
}

#[test]
fn a_restart_restores_an_editable_hire_without_sending_the_form() {
    use crate::drafts::DraftsFile;
    let dir = crate::approvals_under_way::folder::Folder::new("hire-restart");
    let registry = |s: &mut App| {
        s.data.fleet.replace(Vec::new());
        let listing = json!({"result":{"workspaces":[],"projects":[{
            "projectId":"project-reef","name":"reef","workspaceId":"wk-coast",
            "roots":["/work/hire-app/project"],"rootRecords":[{"root":"/work/hire-app/project","approval":{"state":"approved"}}]
        }]}});
        s.data.projects.registry = Some(
            alfonso_core::wire::projects::listing(&serde_json::to_vec(&listing).unwrap()).unwrap(),
        );
        *s.drafts = DraftsFile::open(Some(dir.path()));
    };
    let (mut rt, calls) = window(&["hire-supervised-resumed"]);
    rt.update(|s, _| registry(s));
    let place = project_place(&rt.state, "project-reef").unwrap();
    fill(&mut rt, place, "Ada", || "unused".into());
    let choices = opened(&rt.state, crate::state::FIRST)
        .unwrap()
        .form
        .choices_for_restart();
    let asked = crate::module_health::recovery::restarted::tests::restart(&mut rt);
    assert!(rect_of(&rt, HIRE).is_none());
    assert!(rect_of(&rt, restart::SAVE).is_some());
    assert_eq!(asked.count(), 0);
    if let Some(path) = std::env::var_os("ALFONSO_RESTART_PICTURE") {
        let mut renderer = crate::screen_tests::gpu::Pictures::sized(1400, 1000);
        renderer.capture(&mut rt);
        rune::render::write_png(
            std::path::Path::new(&path),
            1400,
            1000,
            &renderer.capture(&mut rt),
        )
        .unwrap();
    }
    press(&mut rt, restart::SAVE);
    until(&mut rt, "draft saved before reopening", |_| {
        asked.count() == 1
    });
    assert!(sent(&calls, Op::CoreAgentHire).is_empty());
    drop(rt);
    let (mut next, calls) = window(&["hire-supervised-resumed"]);
    next.update(|s, _| registry(s));
    until(&mut next, "draft restored with current choices", form_ready);
    let restored = opened(&next.state, crate::state::FIRST).unwrap();
    assert_eq!(restored.name.text, "Ada");
    assert_eq!(
        restored.purpose.text,
        "Triage new GitHub issues for this project."
    );
    assert_eq!(restored.form.choices_for_restart(), choices);
    assert!(restored.stale(&next.state).is_none());
    assert!(sent(&calls, Op::CoreAgentHire).is_empty());
    assert!(next.state.drafts.get(crate::drafts::HIRE_DRAFT).is_none());
}

#[test]
fn a_restart_without_a_draft_store_never_closes_the_form() {
    let (mut rt, calls) = window(&["hire-supervised-resumed"]);
    fill(&mut rt, reef(), "hiree", || "unused".into());
    let asked = crate::module_health::recovery::restarted::tests::restart(&mut rt);
    press(&mut rt, restart::SAVE);
    let form = opened(&rt.state, crate::state::FIRST).unwrap();
    assert_eq!(form.name.text, "hiree");
    assert!(form.restart.failed);
    assert_eq!(asked.count(), 0);
    assert!(sent(&calls, Op::CoreAgentHire).is_empty());
}

#[test]
fn a_restart_by_keyboard_does_not_hire_into_a_changed_project() {
    use crate::drafts::DraftsFile;
    let dir = crate::approvals_under_way::folder::Folder::new("hire-restart-changed");
    let (mut rt, calls) = window(&[]);
    rt.update(|s, _| *s.drafts = DraftsFile::open(Some(dir.path())));
    fill(&mut rt, reef(), "Ada", || "unused".into());
    let asked = crate::module_health::recovery::restarted::tests::restart(&mut rt);
    rt.update(|_, tx| tx.focus(restart::SAVE, true));
    settle(&mut rt, 2);
    key(&mut rt, rune::Key::Enter);
    until(&mut rt, "one restart after saving", |_| asked.count() == 1);
    assert!(sent(&calls, Op::CoreAgentHire).is_empty());
    drop(rt);

    let (mut next, calls) = window(&[]);
    next.update(|s, _| {
        s.data.fleet.replace(Vec::new());
        s.data.projects.registry = None;
        s.data.projects.failed = false;
        *s.drafts = DraftsFile::open(Some(dir.path()));
    });
    settle(&mut next, 3);
    assert!(restart::waiting(&next.state));
    assert!(opened(&next.state, crate::state::FIRST).is_none());
    next.update(|s, _| {
        let listing = json!({"result":{"workspaces":[],"projects":[]}});
        s.data.projects.registry = Some(
            alfonso_core::wire::projects::listing(&serde_json::to_vec(&listing).unwrap()).unwrap(),
        );
    });
    until(&mut next, "the preserved form", |s| {
        opened(s, crate::state::FIRST).is_some()
    });
    settle(&mut next, 3);
    assert!(rect_of(&next, "hire-stale").is_some());
    let form = opened(&next.state, crate::state::FIRST).unwrap();
    assert_eq!(form.name.text, "Ada");
    assert_eq!(
        form.purpose.text,
        "Triage new GitHub issues for this project."
    );
    assert!(form.stale(&next.state).is_some());
    if rect_of(&next, HIRE).is_some() {
        press(&mut next, HIRE);
    }
    assert!(sent(&calls, Op::CoreAgentHire).is_empty());
}

#[test]
fn a_restart_never_takes_a_covered_form_as_permission_to_discard_it() {
    let (mut rt, calls) = window(&[]);
    fill(&mut rt, reef(), "Ada", || "unused".into());
    let asked = crate::module_health::recovery::restarted::tests::restart(&mut rt);
    let first = rt.state.windows.first_id();
    assert!(crate::unfinished::only_form(&rt.state, first));
    rt.update(|s, _| {
        let other = Opened::new(s, reef(), 0, None);
        s.windows
            .first_mut()
            .covered_dialogs
            .push((Dialog::Hire(Box::new(other)), None));
    });
    settle(&mut rt, 2);
    assert!(!crate::unfinished::only_form(&rt.state, first));
    press(&mut rt, restart::SAVE);
    assert_eq!(asked.count(), 0);
    assert_eq!(
        opened(&rt.state, crate::state::FIRST).unwrap().name.text,
        "Ada"
    );
    assert!(sent(&calls, Op::CoreAgentHire).is_empty());
}

#[test]
fn the_form_hires_with_one_press_and_sends_exactly_the_sampled_request() {
    let (mut rt, calls) = window(&["hire-supervised-resumed"]);
    fill(&mut rt, reef(), "hiree", || "hiree".into());
    assert!(
        sent(&calls, Op::CoreAgentHire).is_empty(),
        "nothing is made before the press"
    );
    press(&mut rt, HIRE);
    let hires = sent(&calls, Op::CoreAgentHire);
    assert_eq!(
        hires,
        [sent_with_shown_avatar(&rt, "hire-supervised-resumed")]
    );
    assert!(shown_avatar(&rt.state).importable());
    until(&mut rt, "the hire started", |s| {
        matches!(
            opened(s, crate::state::FIRST).map(|opened| &opened.page),
            Some(Page::Making(making)) if making.started() == Some("agent_00000004")
        )
    });
    // A second press has nothing left to send, and nothing goes by itself.
    for _ in 0..40 {
        rt.frame(0.05);
    }
    assert_eq!(sent(&calls, Op::CoreAgentHire).len(), 1);

    // A window drawn for a picture hires nothing.
    let (mut rt, calls) = window(&["hire-supervised-resumed"]);
    fill(&mut rt, reef(), "hiree", || "hiree".into());
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    press(&mut rt, HIRE);
    assert!(sent(&calls, Op::CoreAgentHire).is_empty());
}

/// The Name field stands taller than its line, and draws its words in the
/// middle of its box, not at its top.
#[test]
fn the_name_sits_in_the_middle_of_its_box() {
    let (mut rt, _) = window(&["hire-supervised-resumed"]);
    fill(&mut rt, reef(), "hiree", || "hiree".into());
    crate::screen_tests::assert_line_in_the_middle(&rt, NAME);
}

/// Draws avatars from a seed that grows with each draw, so each press on
/// Another avatar gives a creature other than the last.
fn counted_avatar() -> Option<NewAvatar> {
    thread_local!(static N: std::cell::Cell<u8> = const { std::cell::Cell::new(0) });
    N.with(|n| {
        n.set(n.get().wrapping_add(1));
        crate::dialog::import049::art::random(Some(n.get()))
    })
}

/// The Avatar row, under Name, holds the creature at the size the import
/// sheet's project page draws one, with Another avatar beside it. Another
/// avatar draws a new creature and sends nothing; Hire sends the one shown,
/// once.
#[test]
fn another_avatar_draws_a_new_creature_and_hire_sends_the_one_shown() {
    let (mut rt, calls) = window(&["hire-supervised-resumed"]);
    fill(&mut rt, reef(), "hiree", || "hiree".into());
    rt.update(|s, _| {
        if let Some(opened) = opened_mut(s, crate::state::FIRST) {
            opened.avatar = counted_avatar;
        }
    });
    let row = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("hire-avatar-row"))
        .expect("the Avatar row is drawn");
    let name = rect_of(&rt, "hire-name-row").expect("the Name row is drawn");
    assert!(
        row.rect[1] >= name[1] + name[3],
        "the Avatar row stands under Name"
    );
    let side = f32::from(crate::creatures::PickerSize::Tile.points());
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.path.starts_with(&row.path) && e.rect[2] == side && e.rect[3] == side),
        "the creature is {side} pt across, as on the import sheet"
    );
    assert!(shown_text(&rt, alfonso_core::panes::hire::AVATAR));
    let first = shown_avatar(&rt.state);
    press(&mut rt, AVATAR);
    let second = shown_avatar(&rt.state);
    assert_ne!(first, second, "Another avatar draws a new creature");
    assert!(second.importable());
    assert!(
        sent(&calls, Op::CoreAgentHire).is_empty(),
        "Another avatar sends nothing"
    );
    press(&mut rt, HIRE);
    let hires = sent(&calls, Op::CoreAgentHire);
    assert_eq!(hires.len(), 1);
    assert_eq!(hires[0]["avatar"], second.wire());
    let kind = crate::creatures::avatar_kind(&second.kind).expect("a picker type");
    assert_eq!(hires[0]["avatar"]["version"], kind.current_version);
    for _ in 0..40 {
        rt.frame(0.05);
    }
    assert_eq!(sent(&calls, Op::CoreAgentHire).len(), 1);
}

/// Opens a workspace head's form as Prefrontal's avatar sample fills
/// it: named as the sample, keyed by `key`, in charge of what it says, with
/// the sample's avatar in place of the one the form drew.
fn fill_avatar_sample(rt: &mut Runtime<App>, case: &Value, key: fn() -> String) {
    let params = &case["request"]["params"];
    assert_eq!(params["request_key"], json!(key()));
    open_workspace_head(rt, key);
    let hired = params["name"].as_str().expect("a name").to_owned();
    let purpose = params["purpose"].as_str().expect("a purpose").to_owned();
    let avatar = sampled_avatar(case);
    rt.update(move |s, _| {
        let opened = opened_mut(s, crate::state::FIRST).unwrap();
        opened.name = TextEdit::new(hired);
        opened.purpose = TextEdit::new(purpose);
        opened.form.pick_avatar(avatar);
    });
    settle(rt, 2);
}

/// A hire with a classic creature sends exactly the request of Prefrontal's
/// sample, and starts as its reply says.
#[test]
fn a_classic_avatar_is_sent_as_the_sample_has_it() {
    let (mut rt, calls) = window(&["hire-avatar-classic"]);
    let case = sample("hire-avatar-classic");
    fill_avatar_sample(&mut rt, &case, || "avatar-classic".into());
    press(&mut rt, HIRE);
    assert_eq!(sent(&calls, Op::CoreAgentHire), [sent_for(&case)]);
    until(&mut rt, "the hire started", |s| {
        matches!(
            opened(s, crate::state::FIRST).map(|opened| &opened.page),
            Some(Page::Making(making)) if making.started() == Some("agent_0000001b")
        )
    });
}

/// The form must come back with its refusal line when the avatar isn't
/// accepted. Use the recorded refusal with a short genome the app can send:
/// whole bytes cannot produce the sample's odd number of hex digits.
#[test]
fn a_refused_avatar_brings_the_form_back_with_its_refusal_line() {
    let (mut rt, calls) = window(&["hire-avatar-wrong-length"]);
    let mut case = sample("hire-avatar-wrong-length");
    assert_eq!(
        case["request"]["params"]["avatar"]["genome"]
            .as_str()
            .unwrap()
            .len(),
        3
    );
    case["request"]["params"]["avatar"]["genome"] = json!("00");
    fill_avatar_sample(&mut rt, &case, || "hire-avatar-wrong-length".into());
    press(&mut rt, HIRE);
    assert_eq!(sent(&calls, Op::CoreAgentHire), [sent_for(&case)]);
    until(&mut rt, "the form is back with the refusal", |s| {
        opened(s, crate::state::FIRST).is_some_and(|opened| {
            matches!(opened.page, Page::Form) && opened.form.refused().is_some()
        })
    });
    let words = rules::refusal("invalid_params", None, "", "", "", None);
    until_drawn(&mut rt, "the refusal line", |rt| {
        rt.elements().iter().any(|e| {
            !e.exiting && e.key.as_deref() == Some("hire-note") && e.text.as_deref() == Some(&words)
        })
    });
}
#[test]
fn a_failed_steps_try_again_sends_the_same_request_under_the_same_key() {
    let (mut rt, calls) = window(&["hire-first-note-failed", "hire-supervised-resumed"]);
    fill(&mut rt, reef(), "hiree", || "hiree".into());
    press(&mut rt, HIRE);
    until(&mut rt, "the note's step failed", |s| {
        matches!(
            opened(s, crate::state::FIRST).map(|opened| &opened.page),
            Some(Page::Making(making)) if making.can_retry()
        )
    });
    assert!(
        crate::screen_tests::labelled(&rt, "Its first note didn’t arrive.").is_some()
            || rt
                .elements()
                .iter()
                .any(|e| e.text.as_deref() == Some("Its first note didn’t arrive.")),
        "the failed step says why in the app's words"
    );
    assert_eq!(
        sent(&calls, Op::CoreAgentHire).len(),
        1,
        "no resend by itself"
    );
    press(&mut rt, RETRY);
    let hires = sent(&calls, Op::CoreAgentHire);
    assert_eq!(hires.len(), 2);
    assert_eq!(hires[0], hires[1]);
    assert_eq!(hires[1]["request_key"], "hiree");
    until(&mut rt, "the same hire carried on to its start", |s| {
        matches!(
            opened(s, crate::state::FIRST).map(|opened| &opened.page),
            Some(Page::Making(making)) if making.started().is_some()
        )
    });
}

#[test]
fn a_refusal_brings_the_form_back_and_the_next_press_is_a_new_hire() {
    let (mut rt, calls) = window(&["hire-identity-refused", "hire-supervised-resumed"]);
    fn counted() -> String {
        thread_local!(static N: std::cell::Cell<u32> = const { std::cell::Cell::new(0) });
        N.with(|n| {
            n.set(n.get() + 1);
            format!("key-{}", n.get())
        })
    }
    fill(&mut rt, reef(), "hiree", counted);
    press(&mut rt, HIRE);
    until(&mut rt, "the form is back with the refusal", |s| {
        opened(s, crate::state::FIRST).is_some_and(|opened| {
            matches!(opened.page, Page::Form) && opened.form.refused().is_some()
        })
    });
    press(&mut rt, HIRE);
    let hires = sent(&calls, Op::CoreAgentHire);
    assert_eq!(hires.len(), 2);
    assert_ne!(hires[0]["request_key"], hires[1]["request_key"]);
}

/// A sampled open proposal, filed by an Alfonso of the window's fleet, open
/// in the ask's dialog.
pub(super) fn proposal(rt: &mut Runtime<App>, at: usize) -> String {
    let list = serde_json::to_vec(&sample("ask-list-open-proposals")["reply"]).unwrap();
    open_listed(rt, &list, at)
}

/// Keep the list record as well as the displayed ask. It ties the answer
/// to the computer, proposal and revision that were reviewed.
pub(super) fn open_listed(rt: &mut Runtime<App>, list: &[u8], at: usize) -> String {
    let (mut rows, _) = alfonso_core::wire::asks::pending(list).unwrap();
    let id = rows[at].ask.id.clone();
    rt.update(move |s, _| {
        let row = &mut rows[at];
        row.ask.agent = s.model.agents[0].id.clone();
        row.head_agent = Some(row.ask.agent.clone());
        row.ask.at = s.model.now;
        s.model.asks.push(row.ask.clone());
        s.data
            .asks
            .apply(alfonso_core::wire::snapshot::Update::All { rows, at: None });
        card::full_listing(&mut s.data, None);
    });
    let opening = id.clone();
    rt.update(move |s, _| {
        crate::panes::ask_dialog::open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &opening,
        );
    });
    settle(rt, 4);
    assert!(rect_of(rt, crate::dialog::CLOSE_BUTTON).is_some());
    id
}

/// Opens the proposal `id` the window already holds again, as a press on
/// its row in Approvals would.
fn reopen(rt: &mut Runtime<App>, id: &str) {
    let opening = id.to_owned();
    rt.update(move |s, _| {
        crate::panes::ask_dialog::open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &opening,
        );
    });
    settle(rt, 4);
}

/// The words the reply field shows, while it is open.
fn reply_shown(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(card::REPLY) && !e.exiting)
        .map(|e| e.text.unwrap_or_default())
}

fn reply_draft(rt: &Runtime<App>) -> String {
    let Some(Dialog::Ask(opened)) = rt.state.windows.first().dialog.as_ref() else {
        panic!("the proposal is open")
    };
    alfonso_core::drafts::ask_key(opened.proposal_reply_key().unwrap(), card::REPLY_FIELD)
}

fn typed(rt: &mut Runtime<App>, words: &str) {
    rt.key(KeyEvent::from(rune::Key::Text(words.into())));
    settle(rt, 3);
}

/// The words the card says in place of its presses.
fn line_shown(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("proposal-line") && !e.exiting)
        .and_then(|e| e.text)
}

/// Frames until what is drawn shows `ready`, at most a few seconds of them.
pub(super) fn until_drawn(
    rt: &mut Runtime<App>,
    what: &str,
    ready: impl Fn(&Runtime<App>) -> bool,
) {
    for _ in 0..120 {
        if ready(rt) {
            return;
        }
        rt.frame(0.05);
    }
    panic!("never drawn: {what}");
}

const REFUSED: &str = "Your reply wasn\u{2019}t taken, so nothing was declined. A reply is plain text \
                       of up to 2,000 characters.";

#[test]
fn decline_opens_the_reply_and_an_empty_one_sends_exactly_the_decline_answer() {
    let (mut rt, calls) = window(&[]);
    let id = proposal(&mut rt, 0);
    press(&mut rt, card::DECLINE);
    assert!(
        sent(&calls, Op::CoreAskAnswer).is_empty(),
        "Decline opens the reply; nothing goes yet"
    );
    assert_eq!(reply_shown(&rt).as_deref(), Some(""));
    assert!(crate::gate::take_authorized().is_empty());
    press(&mut rt, card::SEND_DECLINE);
    let answers = sent(&calls, Op::CoreAskAnswer);
    assert_eq!(answers.len(), 1);
    let answer = &answers[0];
    assert_eq!(answer["answer"], "Decline");
    assert_eq!(answer["requestID"], json!(id));
    let mut keys: Vec<_> = answer.as_object().unwrap().keys().cloned().collect();
    keys.sort();
    assert_eq!(
        keys,
        ["answer", "answeredAt", "expectedRevision", "requestID"]
    );
    assert_eq!(answer["expectedRevision"], 1);
}

/// The samples' decline with a reply, written in the card's field: Esc and
/// closing the dialog keep the words, and Return sends them as typed, once,
/// with the one press the gate let through.
#[test]
fn a_written_reply_goes_with_the_decline_as_typed_and_outlasts_closing_the_dialog() {
    let (mut rt, calls) = window(&[]);
    let id = proposal(&mut rt, 0);
    press(&mut rt, card::DECLINE);
    let field = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(card::REPLY))
        .expect("the reply field");
    assert!(field.focused, "the keyboard goes to the field");
    let spoken = field.label.unwrap_or_default();
    assert!(
        spoken.starts_with("Tell ") && spoken.ends_with(" why (optional)"),
        "{spoken}"
    );
    let sampled = sample("ask-decline-with-reply")["request"]["params"].clone();
    let words = sampled["reply"].as_str().unwrap();
    typed(&mut rt, words);
    assert_eq!(reply_shown(&rt).as_deref(), Some(words));
    let draft = reply_draft(&rt);
    assert!(rt.state.drafts.get(&draft).is_some());

    key(&mut rt, rune::Key::Escape);
    assert_eq!(reply_shown(&rt), None, "Esc goes back to the card");
    assert!(rect_of(&rt, card::DECLINE).is_some());
    assert!(
        rect_of(&rt, crate::dialog::CLOSE_BUTTON).is_some(),
        "still open"
    );
    press(&mut rt, crate::dialog::CLOSE_BUTTON);
    assert!(rect_of(&rt, crate::dialog::CLOSE_BUTTON).is_none());
    reopen(&mut rt, &id);
    press(&mut rt, card::DECLINE);
    assert_eq!(
        reply_shown(&rt).as_deref(),
        Some(words),
        "the words were kept"
    );
    assert!(sent(&calls, Op::CoreAskAnswer).is_empty());
    crate::gate::take_authorized();
    let Some(Dialog::Ask(opened)) = rt.state.windows.first().dialog.as_ref() else {
        panic!("the proposal reopened")
    };
    let opening = card::proposal_opening(opened).unwrap().to_owned();

    key(&mut rt, rune::Key::Enter);
    let answers = sent(&calls, Op::CoreAskAnswer);
    assert_eq!(answers.len(), 1);
    let at = answers[0]["answeredAt"].as_i64().unwrap();
    let mut expected = sampled.clone();
    expected["requestID"] = json!(id);
    expected["answeredAt"] = json!(at);
    expected["expectedRevision"] = json!(1);
    assert_eq!(answers[0], expected);
    let row = rt.state.data.asks.listed_on(None, &id).unwrap();
    let (mut operation, _) = alfonso_core::panes::hire::proposal::Card::reviewing(row)
        .unwrap()
        .request(
            &id,
            alfonso_core::wire::hire::Answer::Decline,
            Some(words),
            at,
        )
        .unwrap();
    // This opening's first control change was entering the reply field.
    // The press must not authorize the same words on a different opening.
    operation.target = format!("{:?}", (opening, 1, &id));
    assert_eq!(crate::gate::take_authorized(), [operation]);
    until(&mut rt, "the decline is taken", |s| {
        s.drafts.get(&draft).is_none()
    });
    assert!(
        line_shown(&rt).is_some_and(|line| line.starts_with("You declined.")),
        "{:?}",
        line_shown(&rt)
    );
    for _ in 0..20 {
        rt.frame(0.05);
    }
    assert_eq!(sent(&calls, Op::CoreAskAnswer).len(), 1);
}

/// A reply kept in the drafts file from an earlier run is in the field when
/// the proposal opens again.
#[test]
fn a_reply_kept_from_an_earlier_run_is_in_the_field() {
    let (id, key) = {
        let (mut earlier, _) = window(&[]);
        let id = proposal(&mut earlier, 0);
        (id, reply_draft(&earlier))
    };
    let (mut rt, calls) = window(&[]);
    rt.update(move |s, _| {
        s.drafts.set_text(&key, "Not this quarter.".into());
    });
    assert_eq!(proposal(&mut rt, 0), id);
    press(&mut rt, card::DECLINE);
    assert_eq!(reply_shown(&rt).as_deref(), Some("Not this quarter."));
    press(&mut rt, card::SEND_DECLINE);
    assert_eq!(
        sent(&calls, Op::CoreAskAnswer)[0]["reply"],
        "Not this quarter."
    );
}

/// More than Prefrontal takes says so under the field and sends nothing; a
/// refusal reads in words with the words still in the field; an answer that
/// got none goes again only on Try again, exactly as it went.
#[test]
fn a_refused_reply_reads_in_words_and_a_lost_decline_goes_again_unchanged() {
    let (mut rt, calls) = window_answering(&[], &["refused", "lost", "ok"]);
    proposal(&mut rt, 0);
    press(&mut rt, card::DECLINE);
    let most = "a".repeat(alfonso_core::wire::hire::REPLY_MAX);
    typed(&mut rt, &format!("{most}!"));
    assert!(rect_of(&rt, "proposal-reply-too-long").is_some());
    key(&mut rt, rune::Key::Enter);
    assert!(sent(&calls, Op::CoreAskAnswer).is_empty());
    key(&mut rt, rune::Key::Backspace);
    assert!(rect_of(&rt, "proposal-reply-too-long").is_none());

    press(&mut rt, card::SEND_DECLINE);
    until_drawn(&mut rt, "the refusal", |rt| {
        line_shown(rt).as_deref() == Some(REFUSED)
    });
    assert_eq!(reply_shown(&rt).as_deref(), Some(most.as_str()));
    for _ in 0..20 {
        rt.frame(0.05);
    }
    assert_eq!(
        sent(&calls, Op::CoreAskAnswer).len(),
        1,
        "nothing by itself"
    );

    // Cmd+Return (Ctrl+Return off macOS) sends from anywhere in the card.
    rt.key(KeyEvent {
        key: rune::Key::Enter,
        mods: rune::Mods {
            cmd: true,
            ctrl: !cfg!(target_os = "macos"),
            logo: cfg!(target_os = "macos"),
            ..rune::Mods::default()
        },
    });
    settle(&mut rt, 3);
    until_drawn(&mut rt, "Try again", |rt| {
        rect_of(rt, card::RETRY).is_some()
    });
    for _ in 0..20 {
        rt.frame(0.05);
    }
    assert_eq!(
        sent(&calls, Op::CoreAskAnswer).len(),
        2,
        "no resend by itself"
    );
    press(&mut rt, card::RETRY);
    let answers = sent(&calls, Op::CoreAskAnswer);
    assert_eq!(answers.len(), 3);
    assert_eq!(answers[1], answers[2], "the same answer, reply and time");
    assert_eq!(answers[2]["expectedRevision"], 1);
    assert_eq!(answers[2]["reply"], json!(most));
}

#[test]
fn change_first_opens_the_form_from_the_proposal_and_its_hire_names_it() {
    let (mut rt, calls) = window(&["hire-proposal-not-open"]);
    // The registry lists the project's folder the proposal froze, as the
    // form needs to know before it hires.
    super::start_tests::list_reef(&mut rt, &["/work/hire-app/project"]);
    let id = proposal(&mut rt, 0);
    press(&mut rt, crate::panes::ask_dialog::proposal::CHANGE);
    until(
        &mut rt,
        "the hire form, filled from the proposal",
        form_ready,
    );
    {
        let opened = opened(&rt.state, crate::state::FIRST).expect("the hire form");
        assert_eq!(opened.name.text, "proposed-alfonso");
        assert_eq!(
            opened.purpose.text,
            "Triage new GitHub issues for this project."
        );
        assert_eq!(opened.form.proposal(), Some(id.as_str()));
    }
    assert!(sent(&calls, Op::CoreAskAnswer).is_empty());
    press(&mut rt, HIRE);
    let hires = sent(&calls, Op::CoreAgentHire);
    assert_eq!(hires.len(), 1);
    let hire = &hires[0];
    assert_eq!(hire["proposal"], json!(id));
    // The proposal names no avatar; the form drew one, as for any hire.
    assert_eq!(hire["avatar"], shown_avatar(&rt.state).wire());
    let decision = &sample("ask-list-open-proposals")["reply"]["result"][0]["hireDecision"];
    for field in [
        "name",
        "tag",
        "persona",
        "purpose",
        "harness",
        "model",
        "placement",
        "start_folder",
    ] {
        assert_eq!(hire[field], decision[field], "{field}");
    }
    // Prefrontal's refusal of a proposal no longer open reads in words.
    until(&mut rt, "the refusal is shown on the form", |s| {
        opened(s, crate::state::FIRST).is_some_and(|opened| {
            opened.form.refused()
                == Some("The proposal is no longer open, so this hire can’t answer it.")
        })
    });
}

#[test]
fn hire_on_the_card_approves_the_proposal_with_one_press() {
    let (mut rt, calls) = window(&[]);
    let id = proposal(&mut rt, 0);
    press(&mut rt, crate::panes::ask_dialog::proposal::HIRE);
    let answers = sent(&calls, Op::CoreAskAnswer);
    assert_eq!(answers.len(), 1);
    assert_eq!(answers[0]["answer"], "Approve");
    assert_eq!(answers[0]["requestID"], json!(id));
    assert_eq!(answers[0]["expectedRevision"], 1);
    assert!(sent(&calls, Op::CoreAgentHire).is_empty());
    // Then it reads how the approved hire went, once.
    until(&mut rt, "the outcome is read", |_| true);
    for _ in 0..20 {
        rt.frame(0.05);
    }
    assert_eq!(sent(&calls, Op::CoreAskGet).len(), 1);
}

fn start_hold(rt: &mut Runtime<App>) -> (f32, f32) {
    let [x, y, w, h] = rect_of(rt, crate::dialog::details::HOLD).expect("the retire hold");
    let at = (x + w / 2., y + h / 2.);
    rt.pointer_move(at.0, at.1);
    rt.pointer_down(at.0, at.1);
    rt.frame(0.);
    at
}

fn release(rt: &mut Runtime<App>, at: (f32, f32)) {
    rt.pointer_up(at.0, at.1);
    rt.frame(0.);
}

fn seconds(rt: &mut Runtime<App>, secs: f64) {
    for _ in 0..(secs * 20.).round() as usize {
        rt.frame(0.05);
    }
}

#[test]
fn a_retire_proposal_needs_the_whole_hold() {
    let (mut rt, calls) = window(&[]);
    let id = proposal(&mut rt, 1);
    assert!(
        rect_of(&rt, crate::panes::ask_dialog::proposal::CHANGE).is_none(),
        "a retirement can't be changed first"
    );
    let at = start_hold(&mut rt);
    seconds(&mut rt, 0.5);
    release(&mut rt, at);
    seconds(&mut rt, 3.25);
    assert!(
        sent(&calls, Op::CoreAskAnswer).is_empty(),
        "a short hold approved the retirement"
    );
    let at = start_hold(&mut rt);
    seconds(&mut rt, 1.4);
    assert!(sent(&calls, Op::CoreAskAnswer).is_empty());
    seconds(&mut rt, 0.35);
    release(&mut rt, at);
    let answers = sent(&calls, Op::CoreAskAnswer);
    assert_eq!(answers.len(), 1);
    assert_eq!(answers[0]["answer"], "Approve");
    assert_eq!(answers[0]["requestID"], json!(id));
    assert_eq!(answers[0]["expectedRevision"], 1);
}

/// Opens a workspace head's form for Prefrontal's sampled workspace, as
/// "Hire a workspace head…" does, with the hire's key the sample's.
fn open_workspace_head(rt: &mut Runtime<App>, key: fn() -> String) {
    let place = Place::cto("workspace-ocean", "Ocean Lab", Some("/work".into()));
    rt.update(move |s, tx| {
        let mut opened = Opened::new(s, place, 0, None);
        opened.key = key;
        show(s, opened, tx);
    });
    settle(rt, 4);
    until(rt, "the workspace head's form is read", form_ready);
}

fn hire_enabled(rt: &Runtime<App>) -> bool {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(HIRE))
        .is_some_and(|e| e.focusable)
}

pub(super) fn shown_text(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

/// A workspace head is named by the person and may have any head persona:
/// its name starts empty and Hire waits for one, and Change… picks another
/// persona. Left empty, its purpose isn't sent.
#[test]
fn a_workspace_heads_form_starts_unnamed_and_its_persona_can_change() {
    let (mut rt, calls) = window(&["hire-workspace-head"]);
    let captured = calls.clone();
    rt.update(move |s, _| {
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            if op == Op::CoreAgentPersonaChoices {
                captured.borrow_mut().push((op, params));
                // The recorded list has one persona, and the test needs two.
                let mut reply = sample("persona-choices-before-hire")["reply"].clone();
                let choices = reply["result"]["choices"].as_array_mut().unwrap();
                let mut other = choices[0].clone();
                other["id"] = json!("@example/persona");
                other["source"]["package"] = json!("@example/persona");
                other["title"] = json!("Example");
                other["default"] = json!(false);
                choices.push(other);
                return Ok(reply.to_string().into_bytes());
            }
            replies(&captured, &["hire-workspace-head"], &["ok"], op, params)
        }));
    });
    open_workspace_head(&mut rt, || "workspace-head".into());
    assert_eq!(
        opened(&rt.state, crate::state::FIRST).unwrap().name.text,
        ""
    );
    assert!(!hire_enabled(&rt), "Hire waits for a name");
    press(&mut rt, HIRE);
    assert!(sent(&calls, Op::CoreAgentHire).is_empty());
    assert!(shown_text(&rt, "On the Ocean Lab workspace"));
    assert!(shown_text(&rt, alfonso_core::panes::heads::YOU));
    assert!(shown_text(&rt, rules::TOP_LEVEL));

    // Change… on the persona, then ↓ to the next persona and Esc back.
    press(&mut rt, PERSONA);
    key(&mut rt, rune::Key::Down);
    key(&mut rt, rune::Key::Escape);
    let form = &opened(&rt.state, crate::state::FIRST).unwrap().form;
    assert_eq!(form.persona().unwrap().persona.id, "@example/persona");
    // Return to the recorded hire's persona before sending its request.
    press(&mut rt, PERSONA);
    key(&mut rt, rune::Key::Up);
    key(&mut rt, rune::Key::Escape);
    let form = &opened(&rt.state, crate::state::FIRST).unwrap().form;
    assert_eq!(
        form.persona().unwrap().persona.id,
        "@cortexkit/persona-swe-head"
    );

    rt.update(|_, tx| tx.focus(NAME, true));
    settle(&mut rt, 2);
    rt.key(KeyEvent::from(rune::Key::Text("workspace-head".into())));
    settle(&mut rt, 3);
    assert!(hire_enabled(&rt), "a typed name lets Hire hire");
    press(&mut rt, HIRE);
    assert_eq!(
        sent(&calls, Op::CoreAgentHire),
        [sent_with_shown_avatar(&rt, "hire-workspace-head")]
    );
}

/// Two workspace heads of Prefrontal's sampled workspace, Ocean Lab, by the
/// ids its fleet sample gives them.
fn ocean_heads(rt: &mut Runtime<App>) {
    use crate::panes::projects::{SampleHead, place_heads};
    rt.update(|s, _| {
        place_heads(
            s,
            ("workspace-ocean", "Ocean Lab"),
            &[
                SampleHead::workspace("agent_00000003", "workspace-head", None),
                SampleHead::workspace("agent_00000013", "Leo", None),
            ],
        );
    });
    settle(rt, 2);
}

/// Reports to's Change… opens a menu of "You" and the workspace's heads,
/// which the keyboard alone works; the head picked is named on the row and
/// in the hire Prefrontal is sent.
#[test]
fn reports_to_puts_a_new_workspace_head_under_a_head_picked_from_its_menu() {
    let (mut rt, calls) = window(&["hire-workspace-head-under-supervisor"]);
    ocean_heads(&mut rt);
    open_workspace_head(&mut rt, || "reports-to".into());
    rt.update(|s, _| {
        let opened = opened_mut(s, crate::state::FIRST).unwrap();
        opened.name = TextEdit::new("reports-to");
        opened.purpose = TextEdit::new("Triage new GitHub issues for this project.");
    });
    settle(&mut rt, 2);

    rt.update(|_, tx| tx.focus(REPORTS_TO, true));
    settle(&mut rt, 2);
    key(&mut rt, rune::Key::Enter);
    let rows: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.role.starts_with("menuitem"))
        .filter_map(|e| e.label)
        .collect();
    assert_eq!(rows, ["You", "Leo", "workspace-head"]);
    assert_eq!(
        highlighted(&rt).as_deref(),
        Some("You"),
        "on the current one"
    );
    arrow_to(&mut rt, "workspace-head");
    assert!(rt.state.windows.first().menu.is_none());
    assert!(shown_text(
        &rt,
        "workspace-head briefs it and may hire under it. You can still talk to it directly."
    ));
    assert!(
        sent(&calls, Op::CoreAgentHire).is_empty(),
        "picking sends nothing"
    );

    press(&mut rt, HIRE);
    assert_eq!(
        sent(&calls, Op::CoreAgentHire),
        [sent_with_shown_avatar(
            &rt,
            "hire-workspace-head-under-supervisor"
        )]
    );
}

fn key(rt: &mut Runtime<App>, key: rune::Key) {
    rt.key(KeyEvent::from(key));
    settle(rt, 3);
}

/// The menu row that holds the keyboard, by its spoken label.
fn highlighted(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting && e.role.starts_with("menuitem"))
        .and_then(|e| e.label)
}

/// Moves the menu's highlight down to `label` with the arrow, then picks it
/// with Return.
fn arrow_to(rt: &mut Runtime<App>, label: &str) {
    for _ in 0..4 {
        if highlighted(rt).as_deref() == Some(label) {
            break;
        }
        key(rt, rune::Key::Down);
    }
    assert_eq!(
        highlighted(rt).as_deref(),
        Some(label),
        "the arrows reach {label}"
    );
    key(rt, rune::Key::Enter);
}

/// The model the form holds, also under the dialog it is chosen in.
fn picked_model(rt: &Runtime<App>) -> Option<String> {
    held_forms(&rt.state, crate::state::FIRST)
        .next()
        .and_then(|opened| opened.form.model())
        .map(|model| model.model)
}

/// Whether "Choose a model" is open.
fn choosing_model(rt: &Runtime<App>) -> bool {
    matches!(
        *rt.state.windows.first().dialog,
        Some(Dialog::ChooseModel(_))
    )
}

/// The key of the element that holds the keyboard.
pub(super) fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)?
        .key
}

/// Opens "Choose a model" from its field by Return, on the form's model.
#[track_caller]
fn open_models_by_key(rt: &mut Runtime<App>) {
    let held = opened(&rt.state, crate::state::FIRST)
        .and_then(|opened| opened.form.model_words(&rt.state.data.model_names));
    rt.update(|_, tx| tx.focus(MODEL, true));
    settle(rt, 2);
    key(rt, rune::Key::Enter);
    assert!(choosing_model(rt), "Return opens the dialog");
    assert_eq!(
        focused(rt).as_deref(),
        Some(crate::dialog::model::SEARCH),
        "the keyboard starts in the search"
    );
    assert_eq!(
        choose_model::picked(&rt.state, crate::state::FIRST),
        held,
        "the form's model is picked"
    );
}

#[test]
fn commands_leave_the_model_picker_and_the_hire_draft_where_they_are() {
    let (mut rt, _) = window(&["hire-supervised-resumed"]);
    fill(&mut rt, reef(), "hiree", || "hiree".into());
    let typed = purpose(&rt);
    assert_eq!(typed, PURPOSE_TYPED);

    open_models_by_key(&mut rt);
    key(&mut rt, rune::Key::Command('k'));
    assert!(choosing_model(&rt));
    assert_eq!(focused(&rt).as_deref(), Some(crate::dialog::model::SEARCH));
    key(&mut rt, rune::Key::Escape);
    assert_eq!(purpose(&rt), typed);
    assert_eq!(focused(&rt).as_deref(), Some(MODEL));
}

const PURPOSE_TYPED: &str = "Triage new GitHub issues for this project.";

fn purpose(rt: &Runtime<App>) -> String {
    opened(&rt.state, crate::state::FIRST)
        .expect("the form")
        .purpose
        .text
        .clone()
}

#[test]
fn a_new_hire_asks_only_the_first_ready_program_for_models() {
    let (mut rt, calls) = window(&[]);
    rt.update(|s, tx| {
        crate::source::programs::recorded_here(
            s,
            serde_json::from_str(include_str!(
                "../../../fixtures/chat-hosts-v1/runner-not-answering.json"
            ))
            .unwrap(),
        );
        let mut place = reef();
        place.head = None;
        let opened = Opened::in_steps(s, place, None);
        show(s, *opened, tx);
    });
    settle(&mut rt, 5);
    let form = &opened(&rt.state, crate::state::FIRST).unwrap().form;
    assert_eq!(
        form.harness(),
        "claude-code",
        "the other programs are unavailable"
    );
    let choices = sent(&calls, Op::RoutingHeadChoices);
    assert_eq!(choices.len(), 1);
    assert_eq!(choices[0]["harness"], "claude-code");
    assert!(sent(&calls, Op::CoreAgentHire).is_empty());
}

#[test]
fn a_new_hire_waits_for_a_list_and_keeps_a_manual_choice_on_refresh() {
    let (mut rt, calls) = window(&[]);
    rt.update(|s, tx| {
        crate::source::programs::recorded_here(s, json!({"hosts":[]}));
        let mut place = reef();
        place.head = None;
        let fresh = Opened::in_steps(s, place, None);
        show(s, *fresh, tx);
    });
    settle(&mut rt, 4);
    assert!(sent(&calls, Op::RoutingHeadChoices).is_empty());
    assert!(!hire_enabled(&rt));
    let ready = |s: &mut App| {
        crate::source::programs::recorded_here(
            s,
            serde_json::from_str(include_str!(
                "../../../fixtures/chat-hosts-v1/all-ready.json"
            ))
            .unwrap(),
        )
    };
    rt.update(|s, _| ready(s));
    until(&mut rt, "ready program", form_ready);
    assert_eq!(
        opened(&rt.state, crate::state::FIRST)
            .unwrap()
            .form
            .harness(),
        "broca"
    );
    rt.update(|_, tx| tx.focus(HARNESS, true));
    settle(&mut rt, 2);
    key(&mut rt, rune::Key::Enter);
    arrow_to(&mut rt, "Claude Code");
    until(&mut rt, "chosen program", form_ready);
    rt.update(|s, _| ready(s));
    settle(&mut rt, 4);
    assert_eq!(
        opened(&rt.state, crate::state::FIRST)
            .unwrap()
            .form
            .harness(),
        "claude-code"
    );
    assert!(sent(&calls, Op::CoreAgentHire).is_empty());
}

#[test]
fn a_new_hire_with_no_models_never_starts_an_install() {
    let (mut rt, calls) = window(&[]);
    rt.update(|s, tx| {
        let mut list: Value = serde_json::from_str(include_str!(
            "../../../fixtures/chat-hosts-v1/runner-not-answering.json"
        ))
        .unwrap();
        list["hosts"][0]["state"] = json!("no_models");
        list["hosts"][2]["state"] = json!("not_installed");
        crate::source::programs::recorded_here(s, list);
        let mut place = reef();
        place.head = None;
        let fresh = Opened::in_steps(s, place, None);
        show(s, *fresh, tx);
    });
    settle(&mut rt, 5);
    assert_eq!(
        opened(&rt.state, crate::state::FIRST)
            .unwrap()
            .form
            .harness(),
        "broca"
    );
    assert_eq!(sent(&calls, Op::RoutingHeadChoices)[0]["harness"], "broca");
    assert!(!hire_enabled(&rt));
    assert!(rect_of(&rt, PROGRAM).is_none());
    assert!(sent(&calls, Op::CoreAgentHire).is_empty());
}

#[test]
fn the_computers_programs_limit_hire_even_with_models_already_loaded() {
    let (mut rt, calls) = window(&["hire-supervised-resumed"]);
    fill(&mut rt, reef(), "hiree", || "hiree".into());
    assert!(hire_enabled(&rt));
    rt.update(|s, tx| {
        crate::source::programs::recorded_here(
            s,
            serde_json::from_str(include_str!(
                "../../../fixtures/chat-hosts-v1/runner-not-answering.json"
            ))
            .unwrap(),
        );
        tx.focus(HARNESS, true);
    });
    settle(&mut rt, 3);
    assert!(!hire_enabled(&rt));
    key(&mut rt, rune::Key::Enter);
    let labels: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.role.starts_with("menuitem"))
        .filter_map(|e| e.label)
        .collect();
    assert!(
        labels.contains(&"Model Runner, Not responding".to_owned()),
        "{labels:?}"
    );
    assert!(labels.contains(&"OpenCode 2, Switched off".to_owned()));
    assert!(labels.iter().all(|l| !l.starts_with("Pi")));
    arrow_to(&mut rt, "Model Runner, Not responding");
    assert!(rt.state.windows.first().menu.is_some());
    assert!(!hire_enabled(&rt));
    arrow_to(&mut rt, "Claude Code");
    until(&mut rt, "ready program", form_ready);
    assert_eq!(
        opened(&rt.state, crate::state::FIRST)
            .unwrap()
            .form
            .harness(),
        "claude-code"
    );
    assert!(hire_enabled(&rt));
    assert!(sent(&calls, Op::CoreAgentHire).is_empty());
}

/// The Runs on row's two fields are worked from the keyboard: the model is
/// searched for and taken with Return in a dialog over the form, which then
/// has the keyboard back on its field and everything typed. Return or Space
/// opens the harness's menu on its current choice, the arrows move, Return
/// picks and Esc closes it without closing the form. Picking another harness
/// picks the first model it offers, not the one picked on the harness
/// before.
#[test]
fn the_runs_on_fields_work_from_the_keyboard_and_a_new_harness_starts_on_its_first_model() {
    let (mut rt, calls) = window(&["hire-supervised-resumed"]);
    fill(&mut rt, reef(), "hiree", || "hiree".into());
    assert_eq!(picked_model(&rt).as_deref(), Some("claude-opus-4-7"));

    open_models_by_key(&mut rt);
    assert!(rect_of(&rt, "model-effort").is_some());
    key(&mut rt, rune::Key::Text("gpt".into()));
    key(&mut rt, rune::Key::Enter);
    assert!(!choosing_model(&rt));
    assert_eq!(picked_model(&rt).as_deref(), Some("gpt-5"));
    assert_eq!(focused(&rt).as_deref(), Some(MODEL));
    assert_eq!(purpose(&rt), PURPOSE_TYPED);

    // Esc empties the search, then closes the dialog alone.
    open_models_by_key(&mut rt);
    key(&mut rt, rune::Key::Text("opus".into()));
    key(&mut rt, rune::Key::Escape);
    assert!(choosing_model(&rt));
    key(&mut rt, rune::Key::Escape);
    assert!(!choosing_model(&rt));
    assert_eq!(picked_model(&rt).as_deref(), Some("gpt-5"));
    assert_eq!(focused(&rt).as_deref(), Some(MODEL));
    assert_eq!(purpose(&rt), PURPOSE_TYPED);

    // Esc closes the harness menu and leaves the form as it was.
    rt.update(|_, tx| tx.focus(HARNESS, true));
    settle(&mut rt, 2);
    key(&mut rt, rune::Key::Text(" ".into()));
    assert_eq!(highlighted(&rt).as_deref(), Some("OpenCode 2"));
    key(&mut rt, rune::Key::Escape);
    assert!(rt.state.windows.first().menu.is_none());
    assert!(
        opened(&rt.state, crate::state::FIRST).is_some(),
        "Esc closed the form"
    );

    // Another harness: its own list is read, and its first model picked.
    key(&mut rt, rune::Key::Enter);
    assert_eq!(highlighted(&rt).as_deref(), Some("OpenCode 2"));
    arrow_to(&mut rt, "Claude Code");
    until(&mut rt, "the new harness's models are read", form_ready);
    let form = &opened(&rt.state, crate::state::FIRST).unwrap().form;
    assert_eq!(form.harness_at(), 1);
    assert_eq!(picked_model(&rt).as_deref(), Some("claude-opus-4-7"));
    assert_eq!(form.model().unwrap().variant, None);
    assert!(
        sent(&calls, Op::CoreAgentHire).is_empty(),
        "picking sends nothing"
    );
}

fn tab_to(rt: &mut Runtime<App>, control: &str) {
    for _ in 0..20 {
        if focused(rt).as_deref() == Some(control) {
            return;
        }
        key(rt, rune::Key::Tab);
    }
    panic!("Tab did not reach {control}; last focus: {:?}", focused(rt));
}

fn assert_hire_with_options(rt: &Runtime<App>, calls: &Calls) -> alfonso_core::gate::Operation {
    let mut expected = sent_with_shown_avatar(rt, "hire-supervised-resumed");
    expected["model"] = json!({"provider": "anthropic", "model": "claude-opus-4-7",
        "variant": "high", "service_tier": "fast"});
    assert_eq!(sent(calls, Op::CoreAgentHire), [expected.clone()]);
    let [authorized]: [_; 1] = crate::gate::take_authorized().try_into().unwrap();
    assert_eq!(authorized.kind, "agent.hire");
    assert_eq!(authorized.target, "hiree");
    assert_eq!(
        serde_json::from_str::<Value>(&authorized.choice).unwrap(),
        json!({
            "method": "agent.hire", "params": expected,
        })
    );
    authorized
}

#[test]
fn recommended_effort_reaches_the_new_fonso_field_and_hire_request() {
    let hires = &["hire-supervised-resumed"];
    let (mut rt, calls) = window(hires);
    let recorded = calls.clone();
    rt.update(move |s, _| {
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            let reply = replies(&recorded, hires, &["ok"], op, params)?;
            if op != Op::RoutingHeadChoices {
                return Ok(reply);
            }
            let mut list: Value = serde_json::from_slice(&reply).unwrap();
            list["result"]["models"][0]["default_variant"] = json!("high");
            Ok(serde_json::to_vec(&list).unwrap())
        }));
    });
    fill(&mut rt, reef(), "hiree", || "hiree".into());
    assert!(shown_text(&rt, "Claude Opus 4.7 · High"));
    assert!(sent(&calls, Op::CoreAgentHire).is_empty());
    press(&mut rt, HIRE);
    let [hire]: [Value; 1] = sent(&calls, Op::CoreAgentHire).try_into().unwrap();
    assert_eq!(
        hire["model"],
        json!({
            "provider": "anthropic", "model": "claude-opus-4-7", "variant": "high"
        })
    );
    let [authorized]: [_; 1] = crate::gate::take_authorized().try_into().unwrap();
    assert_eq!(authorized.kind, "agent.hire");
    assert_eq!(
        serde_json::from_str::<Value>(&authorized.choice).unwrap()["params"],
        hire
    );
}

#[test]
fn hire_shows_an_unchosen_effort_in_the_field_but_opens_the_usual_picker() {
    let hires = &["hire-supervised-resumed"];
    let (mut rt, calls) = window(hires);
    let recorded = calls.clone();
    rt.update(move |s, _| {
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            let reply = replies(&recorded, hires, &["ok"], op, params)?;
            if op != Op::RoutingHeadChoices {
                return Ok(reply);
            }
            let mut list: Value = serde_json::from_slice(&reply).unwrap();
            list["result"]["models"][0]["default_variant"] = json!("unsupported");
            Ok(serde_json::to_vec(&list).unwrap())
        }));
    });
    fill(&mut rt, reef(), "hiree", || "hiree".into());
    assert!(shown_text(&rt, "No effort chosen"));
    press(&mut rt, MODEL);
    assert!(choosing_model(&rt));
    press(&mut rt, "model-effort-1");
    press(&mut rt, choose_model::USE);
    assert!(shown_text(&rt, "Claude Opus 4.7 · High"));
    assert!(!shown_text(&rt, "No effort chosen"));
    assert!(sent(&calls, Op::CoreAgentHire).is_empty());
}

#[test]
fn hire_sends_the_model_effort_and_speed_shown_in_the_field_and_retries_the_same_request() {
    let (mut rt, calls) = window(&["hire-first-note-failed", "hire-supervised-resumed"]);
    fill(&mut rt, reef(), "hiree", || "hiree".into());
    press(&mut rt, MODEL);
    press(&mut rt, "model-effort-1");
    press(&mut rt, "model-speed-1");
    press(&mut rt, choose_model::USE);
    assert!(shown_text(&rt, "Claude Opus 4.7 · High · Fast"));
    assert!(sent(&calls, Op::CoreAgentHire).is_empty());
    press(&mut rt, HIRE);
    let authorized = assert_hire_with_options(&rt, &calls);
    until(&mut rt, "Hire can retry after the failed step", |s| {
        opened(s, crate::state::FIRST).is_some_and(
            |opened| matches!(&opened.page, Page::Making(making) if making.can_retry()),
        )
    });
    press(&mut rt, RETRY);
    let hires = sent(&calls, Op::CoreAgentHire);
    assert_eq!(hires.len(), 2);
    assert_eq!(hires[0], hires[1]);
    assert_eq!(crate::gate::take_authorized(), [authorized]);
}

#[test]
fn hire_accepts_effort_and_speed_by_keyboard_alone() {
    let (mut rt, calls) = window(&["hire-supervised-resumed"]);
    fill(&mut rt, reef(), "hiree", || "hiree".into());
    tab_to(&mut rt, MODEL);
    key(&mut rt, rune::Key::Enter);
    assert!(choosing_model(&rt));
    tab_to(&mut rt, "model-effort");
    key(&mut rt, rune::Key::Right);
    key(&mut rt, rune::Key::Right);
    tab_to(&mut rt, "model-speed");
    key(&mut rt, rune::Key::Right);
    tab_to(&mut rt, choose_model::USE);
    key(&mut rt, rune::Key::Enter);
    assert_eq!(focused(&rt).as_deref(), Some(MODEL));
    assert!(shown_text(&rt, "Claude Opus 4.7 · High · Fast"));
    assert!(sent(&calls, Op::CoreAgentHire).is_empty());
    tab_to(&mut rt, HIRE);
    key(&mut rt, rune::Key::Enter);
    assert_hire_with_options(&rt, &calls);
}

/// Routing says that no sign-in fits also where the program isn't there. Only
/// installing it helps then, so the form says that and not the other.
#[test]
fn a_missing_program_comes_before_routings_reason_for_no_models() {
    use alfonso_core::wire::harness_programs::{Programs, status};
    use alfonso_core::wire::head_model::EmptyReason;
    const MISSING: &[u8] = include_bytes!(
        "../../../fixtures/harness-install-made-up/status-opencode-missing.reply.json"
    );
    const READY: &[u8] = include_bytes!(
        "../../../fixtures/harness-install-made-up/status-opencode-ready.reply.json"
    );
    let (mut rt, calls) = window(&["hire-supervised-resumed"]);
    let harness = alfonso_core::panes::hire::HARNESSES
        .iter()
        .position(|one| *one == "opencode2")
        .expect("OpenCode 2 is offered");
    rt.update(move |s, tx| {
        let opened = Opened::new(s, reef(), harness, None);
        show(s, opened, tx);
    });
    until(&mut rt, "the form's lists", form_ready);
    let says = |rt: &Runtime<App>, words: &str| {
        let mut elements = rt.elements().into_iter();
        elements.any(|e| !e.exiting && e.text.is_some_and(|text| text.contains(words)))
    };
    for (rows, missing) in [(READY, false), (MISSING, true)] {
        rt.update(|s, _| {
            s.data.harness_programs.programs = Programs::shown(status(rows).unwrap());
            super::scenes::empty_models(s, EmptyReason::NoLoginFits);
        });
        settle(&mut rt, 4);
        assert_eq!(says(&rt, "No sign-in or key here works"), !missing);
        assert_eq!(says(&rt, "which isn’t on this computer"), missing);
    }

    // It is installed now. Routing's answer from before counts no longer: the
    // form asks again by itself and has the models once routing lists them.
    let reads = sent(&calls, Op::RoutingHeadChoices).len();
    rt.update(|s, _| {
        let now = crate::gate::now(s);
        let programs = &mut s.data.harness_programs.programs;
        programs.look_now();
        let ticket = programs.next_read(true, now).expect("a read is due");
        programs.read_answered(ticket, Ok(status(READY).unwrap()), now);
        assert!(programs.just_ready("opencode", now));
        crate::dialog::empty_models::sample_routing_version(s, "0.1.2");
        let notice = opened(s, crate::state::FIRST)
            .unwrap()
            .empty_models(s)
            .unwrap();
        assert_eq!(
            notice.words,
            "No sign-in or key here works with OpenCode 2."
        );
        assert_eq!(
            notice.open,
            Some(alfonso_core::panes::empty_models::Open::SignIns)
        );
    });
    until(&mut rt, "the models of the new program", |s| {
        let opened = super::opened(s, crate::state::FIRST).expect("the form");
        let listed = opened.form.offers_listed();
        listed.is_some_and(|list| !list.models.is_empty())
    });
    assert!(sent(&calls, Op::RoutingHeadChoices).len() > reads);
    assert!(!says(&rt, "No sign-in or key here works"));
}

#[test]
fn hire_keeps_the_empty_list_during_one_read_and_hands_over_its_keyboard() {
    use alfonso_core::wire::harness_programs::{Programs, status};
    use alfonso_core::wire::head_model::EmptyReason;

    const MISSING: &[u8] = include_bytes!(
        "../../../fixtures/harness-install-made-up/status-opencode-missing.reply.json"
    );
    const READY: &[u8] = include_bytes!(
        "../../../fixtures/harness-install-made-up/status-opencode-ready.reply.json"
    );
    const SENTENCE: &str = "No sign-in or key here works with OpenCode 2.";

    for (field, active) in [(MODELS_OPEN, true), (PURPOSE, true), (MODELS_OPEN, false)] {
        let (mut rt, calls) = window(&["hire-supervised-resumed"]);
        let harness = alfonso_core::panes::hire::HARNESSES
            .iter()
            .position(|one| *one == "opencode2")
            .unwrap();
        rt.update(move |s, tx| {
            let mut flow = steps_rules::Flow::new("");
            flow.enter_project(
                steps_rules::Space::Listed {
                    id: "ws".into(),
                    name: "Workspace".into(),
                },
                "",
            );
            flow.enter_hire(
                steps_rules::Spot::Project {
                    id: "project-reef".into(),
                    name: "reef".into(),
                },
                "reef",
            );
            show_in_steps(
                s,
                s.windows.id_of(tx.window_key()),
                Box::new(Opened::new(s, reef(), harness, None)),
                steps::Flow::standing(flow),
                tx,
            );
        });
        until(&mut rt, "the form's lists", form_ready);
        rt.update(|s, _| {
            s.data.harness_programs.programs = Programs::shown(status(READY).unwrap());
            crate::dialog::empty_models::sample_routing_version(s, "0.1.2");
            super::scenes::empty_models(s, EmptyReason::NoLoginFits);
        });
        until_drawn(&mut rt, SENTENCE, |rt| shown_text(rt, SENTENCE));
        rt.update(|_, tx| tx.focus(field, true));
        settle(&mut rt, 2);
        assert_eq!(focused(&rt).as_deref(), Some(field));

        let reads = sent(&calls, Op::RoutingHeadChoices).len();
        let mut replies = Vec::new();
        rt.update(|s, tx| {
            *s.windows.first_mut().window_active = active;
            let now = crate::gate::now(s);
            let programs = &mut s.data.harness_programs.programs;
            *programs = Programs::shown(status(MISSING).unwrap());
            programs.look_now();
            let ticket = programs.next_read(true, now).expect("a read is due");
            programs.read_answered(ticket, Ok(status(READY).unwrap()), now);
            // Hold the answer so several frames draw while the read is out.
            assert!(super::poll(s, tx));
            replies = std::mem::take(&mut s.data.agent_dialogs.replies);
        });
        assert_eq!(replies.len(), 1);
        for _ in 0..5 {
            assert!(shown_text(&rt, SENTENCE));
            assert!(rect_of(&rt, MODELS_OPEN).is_some());
            assert_eq!(focused(&rt).as_deref(), Some(field));
            assert_eq!(sent(&calls, Op::RoutingHeadChoices).len(), reads + 1);
            rt.frame(0.05);
        }

        rt.update(move |s, _| {
            s.data.agent_dialogs.replies.extend(replies);
            s.wake_for_poll();
        });
        until_drawn(&mut rt, "the Model menu", |rt| rect_of(rt, MODEL).is_some());
        assert_eq!(sent(&calls, Op::RoutingHeadChoices).len(), reads + 1);
        if field == PURPOSE {
            assert_eq!(focused(&rt).as_deref(), Some(PURPOSE));
        } else if active {
            assert_eq!(focused(&rt).as_deref(), Some(MODEL));
            key(&mut rt, rune::Key::Enter);
            assert!(choosing_model(&rt));
            assert_eq!(focused(&rt).as_deref(), Some(crate::dialog::model::SEARCH));
        } else {
            assert_ne!(focused(&rt).as_deref(), Some(MODEL));
        }
    }
}

/// "Use this model" with nothing changed keeps the form's model and closes,
/// as the button says, on Model Runner's list too.
#[test]
fn the_model_the_form_has_already_is_taken_without_another_choice() {
    let (mut rt, calls) = window(&["hire-supervised-resumed"]);
    for harness in 0..3 {
        rt.update(move |s, tx| {
            let opened = Opened::new(s, reef(), harness, None);
            show(s, opened, tx);
        });
        settle(&mut rt, 4);
        until(
            &mut rt,
            "the form's personas and models are read",
            form_ready,
        );
        let before = picked_model(&rt);
        assert!(before.is_some(), "harness {harness} starts on a model");
        open_models_by_key(&mut rt);
        rt.frame(1.);
        // The search has the keyboard and gives it up as the button goes down.
        assert_eq!(focused(&rt).as_deref(), Some(crate::dialog::model::SEARCH));
        let used = rect_of(&rt, choose_model::USE).expect("Use this model is drawn");
        crate::screen_tests::held_click(&mut rt, used);
        assert!(!choosing_model(&rt), "harness {harness}: the picker closed");
        assert_eq!(picked_model(&rt), before);
        assert_eq!(focused(&rt).as_deref(), Some(MODEL));
    }
    assert!(sent(&calls, Op::CoreAgentHire).is_empty());
}

/// On Model Runner the dialog hides the models paid per use until its switch
/// shows them. The form then holds a paid one, and the next time the switch
/// starts on.
#[test]
fn a_paid_model_is_shown_by_the_switch_and_starts_it_on_the_next_time() {
    let (mut rt, calls) = window(&["hire-supervised-resumed"]);
    rt.update(|s, tx| {
        let opened = Opened::new(s, reef(), 2, None);
        show(s, opened, tx);
    });
    settle(&mut rt, 4);
    until(
        &mut rt,
        "the form's personas and models are read",
        form_ready,
    );
    let qwen = crate::dialog::model::choice_key("openrouter", "qwen/qwen3-coder");
    open_models_by_key(&mut rt);
    assert!(rect_of(&rt, &qwen).is_none(), "hidden by the switch");
    press(&mut rt, crate::dialog::model::PAID);
    press(&mut rt, &qwen);
    assert_eq!(
        picked_model(&rt).as_deref(),
        Some("claude-opus-4-7"),
        "a pick isn't the form's yet"
    );
    rt.frame(1.);
    press(&mut rt, choose_model::USE);
    assert!(!choosing_model(&rt));
    assert_eq!(picked_model(&rt).as_deref(), Some("qwen/qwen3-coder"));
    assert_eq!(focused(&rt).as_deref(), Some(MODEL));

    open_models_by_key(&mut rt);
    assert!(rect_of(&rt, &qwen).is_some(), "the switch starts on");
    rt.frame(1.);
    press(&mut rt, crate::dialog::model::CANCEL);
    assert!(!choosing_model(&rt));
    assert_eq!(picked_model(&rt).as_deref(), Some("qwen/qwen3-coder"));
    assert!(sent(&calls, Op::CoreAgentHire).is_empty());
}

/// Once the form under the dialog runs on another harness, the dialog closes
/// and its pick goes nowhere.
#[test]
fn another_harness_under_the_model_dialog_closes_it_and_takes_nothing() {
    let (mut rt, _) = window(&["hire-supervised-resumed"]);
    fill(&mut rt, reef(), "hiree", || "hiree".into());
    open_models_by_key(&mut rt);
    key(&mut rt, rune::Key::Text("gpt".into()));
    rt.update(|s, _| {
        let opening = held_forms(s, crate::state::FIRST)
            .next()
            .expect("the covered form")
            .opening()
            .to_owned();
        let held = held_opening_mut(s, crate::state::FIRST, &opening).unwrap();
        assert!(held.form.pick_harness(1));
    });
    until(&mut rt, "the dialog closed", |s| {
        opened(s, crate::state::FIRST).is_some()
    });
    until(&mut rt, "the new harness's models are read", form_ready);
    assert_eq!(picked_model(&rt).as_deref(), Some("claude-opus-4-7"));
    assert_eq!(purpose(&rt), PURPOSE_TYPED);
}

/// What the form asked for before the dialog covered it still reaches it.
#[test]
fn a_form_under_the_model_dialog_takes_the_personas_it_asked_for() {
    let (mut rt, _) = window(&["hire-supervised-resumed"]);
    fill(&mut rt, reef(), "hiree", || "hiree".into());
    open_models_by_key(&mut rt);
    rt.update(|s, tx| {
        let opening = held_forms(s, crate::state::FIRST)
            .next()
            .expect("the covered form")
            .opening()
            .to_owned();
        let held = held_opening_mut(s, crate::state::FIRST, &opening).unwrap();
        held.form.personas = Reading::InFlight;
        assert!(held.form.persona().is_none());
        let body = sample("persona-choices-before-hire")["reply"].to_string();
        let reply = Reply {
            opening,
            answer: Answer::Personas(alfonso_core::wire::agent_details::persona_choices_reply(
                Ok(body.into_bytes()),
            )),
        };
        let window = s.windows.first_id();
        assert!(answered(s, window, reply, tx));
    });
    key(&mut rt, rune::Key::Escape);
    assert!(form_ready(&rt.state));
}

/// Whether the creature picker is open on the form.
fn choosing(s: &App) -> bool {
    opened(s, crate::state::FIRST).is_some_and(|opened| opened.choosing.is_some())
}

fn hit(rt: &mut Runtime<App>, key: rune::Key) {
    rt.key(KeyEvent {
        key,
        mods: rune::Mods::default(),
    });
    settle(rt, 2);
}

/// Change… opens the picker an Alfonso's details change its avatar with,
/// in the Avatar row. Picking a type and Use this avatar put that type's
/// creature on the form and send nothing; Hire is off until then, and then
/// sends that type with its version.
#[test]
fn picking_a_type_in_the_picker_hires_with_that_type() {
    let (mut rt, calls) = window(&["hire-supervised-resumed"]);
    fill(&mut rt, reef(), "hiree", || "hiree".into());
    // Start on Wild and switch to Sprouts, preserving the creature's genome.
    let kinds = &crate::creatures::AVATAR_KINDS;
    let wild = crate::creatures::avatar_kind("creature.wild").unwrap();
    let at = kinds
        .iter()
        .position(|kind| kind.wire == "creature.sprouts")
        .unwrap();
    let sprouts = kinds[at];
    let genome: std::sync::Arc<[u8]> =
        vec![7; alfonso_core::panes::details_dialog::GENOME_BYTES].into();
    let start = NewAvatar {
        kind: wild.wire.into(),
        genome: std::sync::Arc::clone(&genome),
        version: Some(wild.current_version),
    };
    rt.update(move |s, _| {
        opened_mut(s, crate::state::FIRST)
            .unwrap()
            .form
            .pick_avatar(start);
    });
    settle(&mut rt, 2);
    press(&mut rt, avatar::CHANGE);
    let tile = avatar::KEYS.tile(at);
    until_drawn(&mut rt, "the first type's tile", |rt| {
        rect_of(rt, &avatar::KEYS.tile(0)).is_some()
    });
    assert!(choosing(&rt.state));
    for (i, kind) in kinds.iter().enumerate() {
        assert!(
            rect_of(&rt, &avatar::KEYS.tile(i)).is_some(),
            "no tile for {}",
            kind.wire
        );
    }
    assert!(
        rect_of(&rt, &avatar::KEYS.tile(kinds.len())).is_none(),
        "no extra type beyond the ones in Details"
    );
    // Hire waits for the picker to close.
    press(&mut rt, HIRE);
    assert!(sent(&calls, Op::CoreAgentHire).is_empty());
    press(&mut rt, &tile);
    press(&mut rt, avatar::KEYS.use_it);
    assert!(!choosing(&rt.state), "Use this avatar folds the picker");
    let picked = shown_avatar(&rt.state);
    assert_eq!(picked.kind, sprouts.wire);
    assert_eq!(
        picked.genome, genome,
        "the picked type keeps the creature's genome"
    );
    assert_eq!(picked.version, Some(sprouts.current_version));
    assert!(
        sent(&calls, Op::CoreAgentHire).is_empty(),
        "picking sends nothing"
    );
    press(&mut rt, HIRE);
    let hires = sent(&calls, Op::CoreAgentHire);
    assert_eq!(hires.len(), 1);
    assert_eq!(hires[0]["avatar"], picked.wire());
    assert_eq!(hires[0]["avatar"]["type"], "creature.sprouts");
    assert_eq!(hires[0]["avatar"]["version"], sprouts.current_version);
}

/// The picker works from the keyboard alone: Return on Change… opens it
/// with the keyboard on the type, R makes another creature of the type,
/// Return on Use this avatar takes it, and Esc leaves the form's creature
/// as it was.
#[test]
fn the_avatar_picker_works_from_the_keyboard_alone() {
    let (mut rt, calls) = window(&["hire-supervised-resumed"]);
    fill(&mut rt, reef(), "hiree", || "hiree".into());
    let first = shown_avatar(&rt.state);
    rt.update(|_, tx| tx.focus(avatar::CHANGE, true));
    settle(&mut rt, 2);
    hit(&mut rt, rune::Key::Enter);
    until(&mut rt, "the picker open", choosing);
    let at = crate::creatures::AVATAR_KINDS
        .iter()
        .position(|kind| kind.wire == first.kind)
        .unwrap();
    let tile = avatar::KEYS.tile(at);
    until_drawn(&mut rt, "the type's tile", |rt| {
        rect_of(rt, &tile).is_some()
    });
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.focused && e.key.as_deref() == Some(tile.as_str())),
        "the keyboard is on the type"
    );
    hit(&mut rt, rune::Key::Command('k'));
    assert!(choosing(&rt.state));
    assert_eq!(focused(&rt).as_deref(), Some(tile.as_str()));
    hit(&mut rt, rune::Key::Text("r".into()));
    rt.update(|_, tx| tx.focus(avatar::KEYS.use_it, true));
    settle(&mut rt, 2);
    hit(&mut rt, rune::Key::Enter);
    assert!(!choosing(&rt.state));
    let second = shown_avatar(&rt.state);
    assert_ne!(first, second, "R made another creature, which Use took");
    assert_eq!(second.kind, first.kind);
    // Esc puts the picker away and keeps the form's creature.
    rt.update(|_, tx| tx.focus(avatar::CHANGE, true));
    settle(&mut rt, 2);
    hit(&mut rt, rune::Key::Enter);
    until(&mut rt, "the picker open", choosing);
    hit(&mut rt, rune::Key::Text("r".into()));
    hit(&mut rt, rune::Key::Escape);
    assert!(!choosing(&rt.state), "Esc is Cancel");
    assert!(
        opened(&rt.state, crate::state::FIRST).is_some(),
        "Esc closed only the picker"
    );
    assert_eq!(shown_avatar(&rt.state), second);
    assert!(sent(&calls, Op::CoreAgentHire).is_empty());
}

/// Takes the window's recorded services away, as when its link is gone, and
/// gives them back when called again with what it took.
fn unlink(rt: &mut Runtime<App>) -> impl FnOnce(&mut Runtime<App>) + use<> {
    let mut link = None;
    rt.update(|s, _| link = s.data.agent_dialogs.calls.take());
    assert!(link.is_some(), "the window had its services");
    move |rt| {
        rt.update(|s, _| s.data.agent_dialogs.calls = link);
        // Long enough that the next press is no double press.
        for _ in 0..20 {
            rt.frame(0.05);
        }
    }
}

/// Hire while the app has no link. Nothing goes out, the filled form comes
/// back and says so, and the next press hires once.
#[test]
fn a_hire_the_app_could_not_send_brings_the_filled_form_back() {
    let (mut rt, calls) = window(&["hire-supervised-resumed"]);
    fill(&mut rt, reef(), "hiree", || "hiree".into());
    let relink = unlink(&mut rt);
    press(&mut rt, HIRE);
    until_drawn(&mut rt, "why nothing was hired", |rt| {
        shown_text(rt, "The change wasn\u{2019}t sent.")
    });
    let form = opened(&rt.state, crate::state::FIRST).unwrap();
    assert!(matches!(form.page, Page::Form));
    assert_eq!(form.name.text, "hiree");
    assert_eq!(
        form.purpose.text,
        "Triage new GitHub issues for this project."
    );
    relink(&mut rt);
    assert!(sent(&calls, Op::CoreAgentHire).is_empty());
    crate::gate::take_authorized();
    press(&mut rt, HIRE);
    assert_eq!(sent(&calls, Op::CoreAgentHire).len(), 1);
    assert_eq!(crate::gate::take_authorized().len(), 1);
}

/// An answer to a head's proposal while the app has no link. Nothing goes
/// out, the card says why and keeps its buttons, and a new press goes out
/// once through the input gate.
#[test]
fn an_answer_the_app_could_not_send_keeps_the_card_open_for_a_new_press() {
    let (mut rt, calls) = window(&[]);
    proposal(&mut rt, 0);
    press(&mut rt, card::DECLINE);
    typed(&mut rt, "Not now.");
    let relink = unlink(&mut rt);
    press(&mut rt, card::SEND_DECLINE);
    until_drawn(&mut rt, "why nothing was answered", |rt| {
        line_shown(rt).is_some()
    });
    assert_eq!(
        line_shown(&rt).as_deref(),
        Some("Agent Coordination can\u{2019}t be reached right now.")
    );
    assert!(rect_of(&rt, card::RETRY).is_none());
    relink(&mut rt);
    assert!(sent(&calls, Op::CoreAskAnswer).is_empty());
    crate::gate::take_authorized();
    press(&mut rt, card::SEND_DECLINE);
    let answers = sent(&calls, Op::CoreAskAnswer);
    assert_eq!(answers.len(), 1);
    assert_eq!(answers[0]["reply"], "Not now.");
    assert_eq!(crate::gate::take_authorized().len(), 1);
}

/// Try again, while the app has no link, after an answer that may have
/// arrived. It proves nothing about that one, so only the same answer can
/// go again.
#[test]
fn an_unsent_try_after_a_lost_answer_offers_only_the_same_answer() {
    let (mut rt, calls) = window_answering(&[], &["lost", "ok"]);
    proposal(&mut rt, 0);
    press(&mut rt, card::DECLINE);
    press(&mut rt, card::SEND_DECLINE);
    until_drawn(&mut rt, "Try again", |rt| {
        rect_of(rt, card::RETRY).is_some()
    });
    let doubt = line_shown(&rt).expect("what is known of the answer");
    let relink = unlink(&mut rt);
    press(&mut rt, card::RETRY);
    until_drawn(&mut rt, "Try again once more", |rt| {
        rect_of(rt, card::RETRY).is_some()
    });
    assert_eq!(line_shown(&rt), Some(doubt));
    for key in [card::DECLINE, card::SEND_DECLINE, card::HIRE] {
        assert!(rect_of(&rt, key).is_none(), "{key} came back");
    }
    relink(&mut rt);
    assert_eq!(sent(&calls, Op::CoreAskAnswer).len(), 1);
    press(&mut rt, card::RETRY);
    let answers = sent(&calls, Op::CoreAskAnswer);
    assert_eq!(answers.len(), 2);
    assert_eq!(answers[0], answers[1]);
}
