use std::time::{Duration, Instant};

use alfonso_core::{gate::Gate, wire::Op};
use rune::{Key, Runtime};
use serde_json::{Value, json};

use super::*;
use crate::dialog::details::{
    scenes,
    tests::{Calls, default_reply, element, key, press, sent, show, text, window},
};

mod saves;

const PRESENT_BYTE: u8 = 51;

fn avatar_window() -> (Runtime<App>, String, Calls) {
    let (mut rt, id, calls) = window();
    rt.update(|s, _| {
        let fingerprint = "present-avatar".to_owned();
        s.model
            .agents
            .iter_mut()
            .find(|one| one.id == id)
            .unwrap()
            .creature = Some(fingerprint.clone());
        let kind = AVATAR_KINDS[0];
        s.data.genomes.by_agent.insert(
            id.clone(),
            (
                fingerprint,
                StoredGenome {
                    agent_id: id.clone(),
                    genome: format!("{PRESENT_BYTE:02x}").repeat(rules::GENOME_BYTES),
                    avatar_type: kind.wire.into(),
                    version: Some(kind.current_version),
                },
            ),
        );
    });
    (rt, id, calls)
}

fn focused(rt: &Runtime<App>, key: &str) -> bool {
    element(rt, |e| e.focused && e.key.as_deref() == Some(key)).is_some()
}

fn until(rt: &mut Runtime<App>, mut done: impl FnMut(&App) -> bool) -> Duration {
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut longest = Duration::ZERO;
    while !done(&rt.state) && Instant::now() < deadline {
        let started = Instant::now();
        rt.frame(0.);
        longest = longest.max(started.elapsed());
        std::thread::yield_now();
    }
    assert!(
        done(&rt.state),
        "the expected avatar pictures did not become ready"
    );
    longest
}

fn ready(s: &App) -> bool {
    opened(s, crate::state::FIRST)
        .and_then(|held| held.avatar.picker.as_ref())
        .is_some_and(|picker| picker.art.all_ready())
}

#[test]
fn details_avatar_sends_one_exact_candidate_from_return() {
    let (mut rt, id, calls) = avatar_window();
    show(&mut rt, &id);
    press(&mut rt, RENAME);
    key(&mut rt, Key::Tab);
    key(&mut rt, Key::Right);
    assert!(focused(&rt, &tile_key(1)));
    key(&mut rt, Key::Text("r".into()));
    assert!(focused(&rt, &tile_key(1)));
    key(&mut rt, Key::Enter);
    let requests = sent(&calls, Op::AgentSetAvatar);
    assert_eq!(requests.len(), 1, "one Return must send one avatar change");
    assert_eq!(requests[0]["agentId"], id);
    assert_eq!(requests[0]["type"], AVATAR_KINDS[1].wire);
    assert_eq!(requests[0]["version"], AVATAR_KINDS[1].current_version);
    assert!(
        requests[0]["genome"] == format!("{:02x}", PRESENT_BYTE + 1).repeat(rules::GENOME_BYTES)
    );
    assert!(requests[0]["request_key"].is_string());
    let approved = crate::gate::take_authorized();
    assert_eq!(approved.len(), 1);
    assert_eq!(approved[0].kind, "agent.set_avatar");
    assert_eq!(approved[0].target, id);
    let exact: Value = serde_json::from_str(&approved[0].choice).unwrap();
    assert!(
        exact["params"] == requests[0],
        "the sent candidate differed from the gate's operation"
    );
}

#[test]
fn details_avatar_keeps_the_stored_version_until_a_new_avatar_is_chosen() {
    for kind in avatar::types() {
        let version = match kind.wire {
            avatar::WILD => 6,
            "creature.folded-paper" => 1,
            _ => 4,
        };
        for stored in [version - 1, version]
            .into_iter()
            .filter(|stored| *stored > 0)
        {
            let present = Avatar {
                wire: kind.wire.into(),
                version: stored,
                genome: vec![PRESENT_BYTE; rules::GENOME_BYTES].into(),
            };
            let mut picker =
                rules::AvatarPicker::new(present, &AVATAR_KINDS, |_| unreachable!()).unwrap();
            assert_eq!(picker.candidate().version, stored);
            assert!(picker.request("agent", || unreachable!()).is_none());
            assert!(
                picker
                    .randomize(|bytes| {
                        bytes.fill(PRESENT_BYTE + 1);
                        Ok(())
                    })
                    .unwrap()
            );
            let (_, request) = picker.request("agent", || "test-request".into()).unwrap();
            let body: Value = serde_json::from_slice(&request.body()).unwrap();
            assert_eq!(body["params"]["type"], kind.wire);
            assert_eq!(body["params"]["version"], version, "{}", kind.wire);
            assert!(picker.recall(0));
            assert_eq!(picker.candidate().version, stored);
            assert!(!picker.enabled());
        }
    }
}

#[test]
fn details_avatar_writes_the_catalogues_current_versions() {
    let present = Avatar {
        wire: avatar::CLASSIC.into(),
        version: 2,
        genome: vec![PRESENT_BYTE; 1_024].into(),
    };
    for kind in avatar::types() {
        let at = AVATAR_KINDS
            .iter()
            .position(|one| one.wire == kind.wire)
            .unwrap();
        let mut picker = rules::AvatarPicker::new(present.clone(), &AVATAR_KINDS, |bytes| {
            bytes.fill(PRESENT_BYTE);
            Ok(())
        })
        .unwrap();
        assert!(picker.pick(at));
        let check_write = |picker: &rules::AvatarPicker| {
            let (_, request) = picker.request("agent", || "test-request".into()).unwrap();
            assert_eq!(request.op(), Op::AgentSetAvatar);
            let body: Value = serde_json::from_slice(&request.body()).unwrap();
            assert_eq!(body["params"]["type"], kind.wire);
            assert_eq!(
                body["params"]["version"], kind.current_version,
                "{}",
                kind.wire
            );
        };
        check_write(&picker);
        assert!(
            picker
                .randomize(|bytes| {
                    bytes.fill(PRESENT_BYTE + 1);
                    Ok(())
                })
                .unwrap()
        );
        check_write(&picker);
    }
}

#[test]
fn details_avatar_cannot_leave_without_the_gate() {
    let (mut rt, id, calls) = avatar_window();
    show(&mut rt, &id);
    press(&mut rt, RENAME);
    press(&mut rt, &tile_key(1));
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::just_activated(crate::gate::now(s)));
    press(&mut rt, SAVE);
    assert!(
        sent(&calls, Op::AgentSetAvatar).is_empty(),
        "an avatar left while the input gate refused its press"
    );
}

#[test]
fn details_avatar_look_only_reads_but_does_not_send() {
    let (mut rt, id, calls) = avatar_window();
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    show(&mut rt, &id);
    assert_eq!(
        sent(&calls, Op::ProjectGetPack).len(),
        1,
        "look-only still reads its memory pack"
    );
    press(&mut rt, RENAME);
    press(&mut rt, &tile_key(1));
    press(&mut rt, SAVE);
    assert!(
        sent(&calls, Op::AgentSetAvatar).is_empty(),
        "a look-only window sent an avatar write"
    );
}

#[test]
fn details_avatar_refusal_keeps_the_row_open_and_the_candidate() {
    let (mut rt, id, calls) = avatar_window();
    show(&mut rt, &id);
    press(&mut rt, RENAME);
    press(&mut rt, &tile_key(1));
    let candidate = picker(&rt.state, crate::state::FIRST)
        .unwrap()
        .candidate()
        .clone();
    press(&mut rt, SAVE);
    assert_eq!(sent(&calls, Op::AgentSetAvatar).len(), 1);
    assert!(
        text(
            &rt,
            "Verifying it\u{2019}s you didn\u{2019}t complete, so nothing was changed."
        ),
        "a declined avatar must stay open with its refusal beside the candidate"
    );
    assert!(
        picker(&rt.state, crate::state::FIRST).is_some_and(|held| held.candidate() == &candidate)
    );
    assert!(
        opened(&rt.state, crate::state::FIRST)
            .unwrap()
            .avatar
            .saved
            .is_none()
    );
}

#[test]
fn details_avatar_present_is_not_offered_and_escape_discards_the_candidate() {
    let (mut rt, id, calls) = avatar_window();
    show(&mut rt, &id);
    assert!(
        opened(&rt.state, crate::state::FIRST)
            .unwrap()
            .avatar
            .picker
            .is_none()
    );
    assert!(element(&rt, |e| e.key.as_deref() == Some("details-avatar-preview")).is_none());
    press(&mut rt, RENAME);
    assert!(focused(&rt, NAME));
    assert!(element(&rt, |e| e.key.as_deref() == Some(SAVE) && !e.focusable).is_some());
    press(&mut rt, SAVE);
    assert!(sent(&calls, Op::AgentSetAvatar).is_empty());
    press(&mut rt, &tile_key(1));
    assert!(picker(&rt.state, crate::state::FIRST).unwrap().enabled());
    key(&mut rt, Key::Escape);
    assert!(matches!(
        opened(&rt.state, crate::state::FIRST).unwrap().page,
        Page::Rows
    ));
    assert!(
        opened(&rt.state, crate::state::FIRST)
            .unwrap()
            .avatar
            .picker
            .is_none()
    );
    assert!(element(&rt, |e| e.key.as_deref() == Some("details-avatar-preview")).is_none());
    assert!(focused(&rt, RENAME));
    assert!(
        sent(&calls, Op::AgentSetAvatar).is_empty(),
        "Escape must not send the candidate"
    );
}

#[test]
fn details_avatar_success_shows_the_returned_avatar_and_restores_focus() {
    let (mut rt, id, calls) = avatar_window();
    let returned = AVATAR_KINDS[2];
    let seen = calls.clone();
    rt.update(|s, _| {
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            if op != Op::AgentSetAvatar {
                return default_reply(&seen, op, params);
            }
            seen.borrow_mut().push((op, params));
            let mut reply = scenes::write_case("avatar-agent")["reply"].clone();
            reply["result"]["avatar"]["type"] = json!(returned.wire);
            reply["result"]["avatar"]["version"] = json!(returned.current_version);
            Ok(reply.to_string().into_bytes())
        }));
    });
    show(&mut rt, &id);
    press(&mut rt, RENAME);
    press(&mut rt, &tile_key(1));
    press(&mut rt, SAVE);
    assert_eq!(sent(&calls, Op::AgentSetAvatar).len(), 1);
    assert!(matches!(
        opened(&rt.state, crate::state::FIRST).unwrap().page,
        Page::Rows
    ));
    assert!(focused(&rt, RENAME));
    let name = rt.state.agent(&id).unwrap().name.clone();
    let words = rules::window::name_line(&name, Some(returned.label));
    assert!(text(&rt, &words), "{words}");
    until(&mut rt, |s| {
        opened(s, crate::state::FIRST)
            .and_then(|held| held.avatar.saved.as_ref())
            .is_some_and(|saved| saved.art.all_ready())
    });
    let saved = opened(&rt.state, crate::state::FIRST)
        .unwrap()
        .avatar
        .saved
        .as_ref()
        .unwrap();
    assert_eq!(saved.avatar.wire, returned.wire);
    assert_eq!(saved.avatar.version, returned.current_version);
    assert!(
        saved.avatar.genome.iter().all(|&one| one == 170),
        "the row must hold the reply's genome, not the candidate's"
    );
}

#[test]
fn details_identity_tab_order_and_types_have_one_stop() {
    let (mut rt, id, _) = avatar_window();
    show(&mut rt, &id);
    press(&mut rt, RENAME);
    assert!(focused(&rt, NAME));
    key(&mut rt, Key::Tab);
    until(&mut rt, ready);
    for (at, kind) in AVATAR_KINDS.iter().enumerate() {
        let tile = element(&rt, |e| e.key.as_deref() == Some(tile_key(at).as_str())).unwrap();
        assert_eq!(tile.role, "radio");
        assert_eq!(tile.label.as_deref(), Some(kind.label));
        assert!(tile.focused, "tab did not reach {}", kind.label);
        if at + 1 < AVATAR_KINDS.len() {
            key(&mut rt, Key::Right);
        }
    }
    key(&mut rt, Key::Tab);
    assert!(focused(&rt, RANDOMIZE));
    key(&mut rt, Key::Enter);
    until(&mut rt, ready);
    key(&mut rt, Key::Tab);
    assert!(focused(&rt, CANCEL));
    key(&mut rt, Key::Tab);
    assert!(focused(&rt, SAVE));
}

#[test]
fn details_avatar_preview_and_tiles_do_not_scale_a_smaller_picture() {
    let (mut rt, id, _) = avatar_window();
    show(&mut rt, &id);
    press(&mut rt, RENAME);
    key(&mut rt, Key::Tab);
    key(&mut rt, Key::Text("r".into()));
    until(&mut rt, ready);

    let held = opened(&rt.state, crate::state::FIRST).unwrap();
    let picker = picker(&rt.state, crate::state::FIRST).unwrap();
    let art = &held.avatar.picker.as_ref().unwrap().art;
    let expect = |name: &str, one: &Avatar, slot, points: f32| {
        let el = element(&rt, |e| e.key.as_deref() == Some(name)).unwrap();
        assert_eq!(el.rect[2..], [points, points], "{name} display size");
        let side = (points * art.scale()).ceil() as u32;
        assert_eq!(
            art.raster_size(one, slot),
            Some([side, side]),
            "{name} scales a different raster into its slot"
        );
    };
    expect(
        "details-avatar-preview-picture",
        picker.candidate(),
        PickerSize::Preview,
        104.,
    );
    for at in 0..AVATAR_KINDS.len() {
        expect(
            &format!("details-avatar-type-picture-{at}"),
            &picker.tile(at).unwrap(),
            PickerSize::Tile,
            40.,
        );
    }
}

#[cfg(not(debug_assertions))]
#[test]
fn details_avatar_randomize_release_frame_measurement() {
    use rune::KeyEvent;
    use std::sync::Arc;

    let (mut rt, id, _) = avatar_window();
    show(&mut rt, &id);
    press(&mut rt, RENAME);
    key(&mut rt, Key::Tab);
    until(&mut rt, ready);
    let saved = picker(&rt.state, crate::state::FIRST)
        .unwrap()
        .candidate()
        .clone();
    let scale = rt.state.creatures.drawn_scale();
    let draw = std::thread::spawn(move || {
        let cache = rune::ImageCache::new(Arc::new(|| {}));
        let start = Instant::now();
        crate::creatures::picker_picture(&saved, PickerSize::Preview, scale, &cache).unwrap();
        start.elapsed()
    })
    .join()
    .unwrap();
    let mut longest = Duration::ZERO;
    for _ in 0..5 {
        let started = Instant::now();
        rt.key(KeyEvent::from(Key::Text("r".into())));
        rt.frame(0.);
        longest = longest.max(started.elapsed());
    }
    longest = longest.max(until(&mut rt, ready));
    assert_eq!(
        picker(&rt.state, crate::state::FIRST)
            .unwrap()
            .earlier()
            .len(),
        5
    );
    assert_eq!(
        picker(&rt.state, crate::state::FIRST)
            .unwrap()
            .candidate()
            .genome[0],
        PRESENT_BYTE + 5
    );
    eprintln!(
        "One 104-point preview at {scale}× (release): {:.3} ms",
        draw.as_secs_f64() * 1000.
    );
    eprintln!(
        "Longest Randomize frame (five quick presses, release): {:.3} ms",
        longest.as_secs_f64() * 1000.
    );
}
