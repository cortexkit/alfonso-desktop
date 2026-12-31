use super::*;
use rune::accesskit::Role;
use wire::fixtures::{error, v17_case};

const OLD: &str = "9f72ea0cf49536e3c66c787f705186df";
const OTHER: &str = "8f72ea0cf49536e3c66c787f705186df";
const TITLE: &str = "Earlier box is already paired here, with the same computer ID.";
const ADVICE: &str = "If you set that computer up again, press They match, and this pairing takes its place. If it’s a copy of a computer you still use, press They don’t match.";
const REFUSAL: &str = "Something changed in the meantime. Look at it again, then answer.";

fn watch() -> &'static [Value] {
    v17_case("watch_replacement")["events"].as_array().unwrap()
}

fn open_reply(op: Op) -> Answer {
    if op != Op::CallosumPairOpen {
        return recorded(op);
    }
    let mut reply = case("computer_open_success")["reply"].clone();
    reply["window_id"] = watch_window().into();
    Some(Ok(serde_json::to_vec(&reply).unwrap()))
}

fn watch_window() -> u64 {
    v17_case("watch_replacement")["request"]["params"]["window_id"]
        .as_u64()
        .unwrap()
}

fn spoken(rt: &Runtime<App>) -> Vec<String> {
    let tree = rt.accessibility_tree();
    let nodes: std::collections::HashMap<_, _> =
        tree.nodes.iter().map(|(id, node)| (*id, node)).collect();
    let mut next = vec![tree.tree.as_ref().unwrap().root];
    let mut words = Vec::new();
    while let Some(id) = next.pop() {
        let Some(node) = nodes.get(&id) else { continue };
        if node.role() != Role::TextRun
            && let Some(label) = node.label().or_else(|| node.value())
        {
            words.push(label.to_owned());
        }
        next.extend(node.children().iter().rev());
    }
    words
}

#[test]
fn pairing_replacement_note_is_spoken_once_before_the_buttons_and_follows_the_watch() {
    let seen = Seen::default();
    let mut rt = window(&seen, open_reply);
    key(&mut rt, "p");
    notice(&mut rt, &watch()[1]);
    shown(&mut rt, TITLE);
    shown(&mut rt, ADVICE);
    let top = |text| top_of(&rt, text).unwrap();
    assert!(top("082 917") < top(TITLE) && top(TITLE) < top(ADVICE));
    let said = spoken(&rt);
    let position = |words| {
        let matches: Vec<_> = said
            .iter()
            .enumerate()
            .filter(|(_, s)| s.as_str() == words)
            .collect();
        assert_eq!(matches.len(), 1, "{words}");
        matches[0].0
    };
    for button in ["They match", "They don’t match", "Cancel"] {
        assert!(top(ADVICE) < labelled(&rt, button).unwrap()[1]);
        assert!(position(TITLE) < position(ADVICE) && position(ADVICE) < position(button));
    }

    notice(&mut rt, &watch()[2]);
    shown(&mut rt, "082 917");
    let said = spoken(&rt);
    for words in [TITLE, ADVICE] {
        assert!(top_of(&rt, words).is_none());
        assert!(!said.iter().any(|label| label == words));
    }
    notice(&mut rt, &watch()[3]);
    notice(&mut rt, &watch()[4]);
    shown(&mut rt, "Build box says they match.");
    shown(&mut rt, TITLE);
    shown(&mut rt, ADVICE);
    assert_eq!(ops(&seen), [Op::CallosumPairOpen]);
}

#[test]
fn pairing_match_from_an_old_drawing_never_sends_either_fingerprint() {
    let mut changed = watch()[1].clone();
    changed["takes_place_of"]["fingerprint"] = OTHER.into();
    let mut added = watch()[2].clone();
    added["takes_place_of"] = changed["takes_place_of"].clone();
    for (before, after, fingerprint, by_key) in [
        (&watch()[1], &changed, Some(OTHER), true),
        (&watch()[1], &changed, Some(OTHER), false),
        (&watch()[1], &watch()[2], None, true),
        (&watch()[2], &added, Some(OTHER), true),
    ] {
        let seen = Seen::default();
        let mut rt = window(&seen, open_reply);
        key(&mut rt, "p");
        notice(&mut rt, before);
        crate::gate::take_authorized();
        if by_key {
            rt.update(|s, _| receive_notice(s, after));
            key(&mut rt, "m");
        } else {
            let [x, y, w, h] = labelled(&rt, "They match").unwrap();
            let (x, y) = (x + w / 2., y + h / 2.);
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            rt.frame(0.);
            notice(&mut rt, after);
            rt.pointer_up(x, y);
            settle(&mut rt, 2);
        }
        assert_eq!(
            ops(&seen),
            [Op::CallosumPairOpen],
            "stale press, by key: {by_key}"
        );
        assert!(crate::gate::take_authorized().is_empty());

        rt.frame(0.6);
        hit(&mut rt, "They match");
        assert_eq!(ops(&seen), [Op::CallosumPairOpen, Op::CallosumPairConfirm]);
        let mut expected = v17_case("computer_confirm_replacement")["request"].clone();
        let choice = if let Some(fingerprint) = fingerprint {
            expected["params"]["take_place_of"] = fingerprint.into();
            format!("match; takes the place of {fingerprint:?}")
        } else {
            expected["params"]
                .as_object_mut()
                .unwrap()
                .remove("take_place_of");
            "match".into()
        };
        assert_eq!(seen.borrow()[1].1, expected);
        assert_eq!(
            crate::gate::take_authorized(),
            [operation(
                "callosum.pairing_computer_confirm",
                &watch_window().to_string(),
                &choice,
            )]
        );
    }
}

#[test]
fn pairing_replacement_refusal_keeps_the_pairing_open_and_clears_on_the_next_answer() {
    let refusal = v17_case("computer_confirm_replacement_connected");
    let seen = Seen::default();
    let mut first = true;
    let mut rt = window(&seen, move |op| {
        if op == Op::CallosumPairConfirm && std::mem::take(&mut first) {
            return Some(Err(error(refusal)));
        }
        open_reply(op)
    });
    key(&mut rt, "p");
    notice(&mut rt, &watch()[1]);
    key(&mut rt, "m");
    assert_eq!(seen.borrow()[1].1, refusal["request"]);
    notice(&mut rt, &watch()[2]);
    shown(&mut rt, "082 917");
    shown(&mut rt, REFUSAL);
    assert!(top_of(&rt, TITLE).is_none());
    assert_eq!(ops(&seen), [Op::CallosumPairOpen, Op::CallosumPairConfirm]);
    rt.frame(0.6);
    hit(&mut rt, "They don’t match");
    assert_eq!(
        seen.borrow()[2].1,
        json!({
            "method": "callosum.pairing_computer_confirm",
            "params": {"window_id": watch_window(), "match": false},
        })
    );
    assert!(top_of(&rt, REFUSAL).is_none());
}

#[test]
fn pairing_result_names_the_old_pairing_without_changing_the_list_early() {
    let seen = Seen::default();
    let mut rt = window(&seen, |op| {
        if op == Op::CallosumPairConfirm {
            return Some(Ok(b"{}".to_vec()));
        }
        open_reply(op)
    });
    key(&mut rt, "p");
    notice(&mut rt, &watch()[4]);
    key(&mut rt, "m");
    assert_eq!(
        seen.borrow()[1].1,
        v17_case("computer_confirm_replacement")["request"]
    );
    notice(&mut rt, &watch()[5]);
    shown(&mut rt, "Build box and This Mac are paired.");
    shown(&mut rt, "It took the place of Earlier box.");
    assert!(
        top_of(&rt, "Build box and This Mac are paired.").unwrap()
            < top_of(&rt, "It took the place of Earlier box.").unwrap()
    );
    assert!(
        rt.state.data.computer_pairing.session.is_none(),
        "the result outlives the pairing window"
    );
    let old_row = |rt: &Runtime<App>| {
        rt.state
            .data
            .computers
            .read
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .devices
            .iter()
            .any(|computer| computer.fingerprint == OLD)
    };
    assert!(old_row(&rt));
    rt.update(|s, _| {
        let list = s.data.computers.read.as_mut().unwrap().as_mut().unwrap();
        list.devices.retain(|computer| computer.fingerprint != OLD);
        list.devices
            .iter_mut()
            .find(|computer| computer.fingerprint == BOX)
            .unwrap()
            .state = "paired".into();
    });
    settle(&mut rt, 2);
    assert!(!old_row(&rt));
    shown(&mut rt, "It took the place of Earlier box.");
}
