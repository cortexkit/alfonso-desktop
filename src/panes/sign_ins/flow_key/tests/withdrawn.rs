//! What a form rests on going away under it: before a save the form goes and
//! nothing is sent, after one it waits for the answer, and words it ended
//! with stay until Close.

use super::*;

/// The catalog the vault gives now, whichever place asked for it.
fn catalog_becomes(rig: &mut Rig, catalog: &Value) {
    let read = rig.rt.state.panes.sign_ins.vault.providers().is_some();
    assert!(read, "a catalog was read before");
    // Sign-ins & keys opened in another window reads it again.
    let mut effects = Vec::new();
    rig.rt
        .update(|s, _| effects = s.panes.sign_ins.vault.open());
    let read = effects
        .into_iter()
        .find_map(|effect| match effect {
            Effect::Read(read) if read.kind == ReadKind::Providers => Some(read),
            _ => None,
        })
        .unwrap();
    rig.land(Arrival::Read(
        read,
        Ok(serde_json::to_vec(catalog).unwrap()),
    ));
}

/// The recorded catalog with the entries of both providers changed.
pub(super) fn entry(change: impl Fn(&mut Value)) -> Value {
    let mut catalog = providers("automatic");
    for row in catalog["result"]["providers"].as_array_mut().unwrap() {
        if row["id"] == "apikey:openai" || row["id"] == "tokenkey:appstoreconnect" {
            change(row);
        }
    }
    catalog
}

type Trigger = (&'static str, Box<dyn Fn(&mut Rig)>);

/// Every way what a form rests on goes, for the recorded request `reply`.
fn triggers(reply: &Value) -> Vec<Trigger> {
    let mut all: Vec<Trigger> = Vec::new();
    let mut absent = reply.clone();
    absent["flows"][0]["connect_needed"] = json!([]);
    let mut ways = vec![("the key is no longer asked for", absent)];
    let fields: [(&str, &str, Value); 7] = [
        (
            "another vault",
            "/vault",
            "fed-computer:00000000000000000000000000000012".into(),
        ),
        (
            "another reference",
            "/connect_ref",
            "00000000000000000000000000000009".into(),
        ),
        ("another provider", "/provider", "anthropic".into()),
        ("another name", "/name", "renamed".into()),
        ("another time", "/expires_at_ms", (DEADLINE + 1).into()),
        (
            "another install",
            "/install/flow_install_id",
            "00000000000000000000000000000109".into(),
        ),
        ("another code", "/install/flow_code_hash", "5590".into()),
    ];
    for (what, field, value) in fields {
        let mut changed = reply.clone();
        *changed
            .pointer_mut(&format!("/flows/0/connect_needed/0{field}"))
            .unwrap() = value;
        ways.push((what, changed));
    }
    let mut version = reply.clone();
    version["flows"][0]["version"] = 2.into();
    version["flows"][0]["connect_needed"][0]["install"]["flow_version"] = 2.into();
    ways.push(("another version", version));
    // The very same key, asked for by an update of the flow instead.
    let mut moved = asks("overview-update-waiting");
    let mut item = reply["flows"][0]["connect_needed"][0].clone();
    item["install"]["flow_version"] = moved["flows"][0]["update_pending"]["version"].clone();
    moved["flows"][0]["flow_id"] = FLOW.into();
    moved["flows"][0]["update_pending"]["connect_needed"] = json!([item]);
    ways.push(("asked for by an update", moved));
    for (what, reply) in ways {
        all.push((
            what,
            Box::new(move |rig| rig.rt.update(|s, _| take(s, &reply))),
        ));
    }
    all.push(("its time ran out", Box::new(|rig| rig.clock.set(DEADLINE))));
    all.push((
        "another Fonso's flows meanwhile",
        Box::new(|rig| {
            rig.rt.update(|s, _| {
                rules::change_scope(&mut s.data.flows, None);
                rules::change_scope(&mut s.data.flows, Some(AGENT.into()));
                rules::pick(&mut s.data.flows, FLOW.into());
            });
        }),
    ));
    all.push((
        "the vault no longer binds keys",
        Box::new(|rig| {
            rig.rt.update(|s, _| {
                s.data.local_vault.observe(1, Some(&modules(&[])));
            });
        }),
    ));
    let entries: [(&str, Value); 4] = [
        (
            "another entry",
            entry(|row| row["id"] = "apikey:other".into()),
        ),
        (
            "a media question",
            entry(|row| row["media_choice"] = true.into()),
        ),
        (
            "other fields",
            entry(|row| {
                row["fields"] = json!([
                    {"kind": "text", "label": "Token", "max_bytes": 9, "name": "token"}
                ]);
            }),
        ),
        ("no key entry", entry(|row| row["mode"] = "browser".into())),
    ];
    for (what, catalog) in entries {
        all.push((what, Box::new(move |rig| catalog_becomes(rig, &catalog))));
    }
    all.push((
        "another connection",
        Box::new(|rig| {
            rig.rt.update(|s, _| {
                s.panes.sign_ins.route.stand_in = Some(stand_in(Some(2)));
            });
        }),
    ));
    all.push((
        "no connection",
        Box::new(|rig| {
            rig.rt.update(|s, _| {
                s.panes.sign_ins.route.stand_in = Some(stand_in(None));
            });
        }),
    ));
    all
}

/// Before a save: the form closes with what was typed, and nothing is sent,
/// not even a cancel. The answer to a start still out changes nothing.
#[test]
fn a_withdrawn_form_closes_and_sends_nothing() {
    let single = asks("overview-first-waiting");
    let store = asking(for_app_store);
    for (step, reply, catalog) in [
        ("open", &single, "automatic"),
        ("starting", &single, "automatic"),
        ("media", &single, "ask"),
        ("values", &store, "automatic"),
        ("values and name", &store, "automatic"),
        ("name", &single, "automatic"),
        ("named", &single, "automatic"),
    ] {
        let mut window = InTurn::new(reply, catalog);
        for (what, trigger) in triggers(reply) {
            if step == "media" && what == "a media question" {
                // That is what this catalog says already.
                continue;
            }
            let what = format!("{step}: {what}");
            let rig = window.ready(&what);
            match step {
                "open" => rig.typed(),
                "starting" => {
                    rig.open();
                    assert_eq!(rig.sent_one(), start(REF, None));
                }
                "media" => {
                    rig.open();
                    assert_eq!(rig.sent(), [Value::Null; 0]);
                }
                "values" => {
                    rig.open();
                    rig.type_text("issuer");
                }
                // The values were sent and came back, for another name.
                "values and name" => {
                    rig.open();
                    super::presses::fill(rig);
                    rig.press(&Of::Flow(1).add_key());
                    assert_eq!(rig.sent().len(), 1);
                    rig.reply_with(&created("exists"));
                    assert!(rig.shows("key.p8"));
                }
                // The key was sent and kept, for another name.
                _ => {
                    rig.taken();
                    if step == "named" {
                        rig.press(draw::CONTINUE);
                        assert_eq!(rig.sent().len(), 1);
                        rig.vault_opens();
                    }
                }
            }
            trigger(rig);
            settle(&mut rig.rt, 3);
            assert!(!rig.is_open(), "{what}");
            assert_eq!(rig.sent(), [Value::Null; 0], "{what}");
            if step == "starting" {
                rig.vault_opens();
                assert!(!rig.is_open(), "{what}: a late answer");
                assert_eq!(rig.sent(), [Value::Null; 0], "{what}: a late answer");
            }
        }
    }
}

/// The same between the pointer going down on a button and coming up again,
/// with no frame drawn in between where the change needs none: the press
/// does nothing.
#[test]
fn a_press_held_through_the_change_sends_nothing() {
    let single = asks("overview-first-waiting");
    let store = asking(for_app_store);
    let hold = |rig: &mut Rig, rect: [f32; 4]| {
        rig.later();
        let at = (rect[0] + rect[2] / 2., rect[1] + rect[3] / 2.);
        rig.rt.pointer_move(at.0, at.1);
        rig.rt.pointer_down(at.0, at.1);
        at
    };
    let of = Of::Flow(1);
    for (step, reply, catalog) in [
        ("add", &single, "automatic"),
        ("continue", &single, "ask"),
        ("save", &single, "automatic"),
        ("cancel", &single, "automatic"),
        ("name", &single, "automatic"),
    ] {
        let mut window = InTurn::new(reply, catalog);
        for (what, trigger) in triggers(reply) {
            if step == "continue" && what == "a media question" {
                continue;
            }
            let what = format!("{step}: {what}");
            let rig = window.ready(&what);
            let button = match step {
                "add" => rig.button(0),
                "continue" => {
                    rig.open();
                    rect_of(&rig.rt, &of.continue_key()).unwrap()
                }
                "name" => {
                    rig.taken();
                    rect_of(&rig.rt, draw::CONTINUE).unwrap()
                }
                _ => {
                    rig.typed();
                    let key = if step == "save" {
                        draw::SAVE
                    } else {
                        draw::LEAVE
                    };
                    rect_of(&rig.rt, key).unwrap()
                }
            };
            let at = hold(rig, button);
            trigger(rig);
            rig.rt.pointer_up(at.0, at.1);
            settle(&mut rig.rt, 3);
            assert_eq!(rig.sent(), [Value::Null; 0], "{what}");
            assert!(!rig.is_open(), "{what}");
        }
    }
    // The form of several values, whose every value is there.
    let mut window = InTurn::new(&store, "automatic");
    for (what, trigger) in triggers(&store) {
        let rig = window.ready(what);
        rig.open();
        super::presses::fill(rig);
        let button = rect_of(&rig.rt, &of.add_key()).unwrap();
        let at = hold(rig, button);
        trigger(rig);
        rig.rt.pointer_up(at.0, at.1);
        settle(&mut rig.rt, 3);
        assert_eq!(rig.sent(), [Value::Null; 0], "{what}");
        assert!(!rig.is_open(), "{what}");
    }
}

/// A press that began on one offer of a key never lands on another of the
/// same key, made after an overview that didn't list it.
#[test]
fn a_held_press_does_not_reach_the_same_key_offered_again() {
    let reply = asks("overview-first-waiting");
    let mut without = reply.clone();
    without["flows"][0]["connect_needed"] = json!([]);
    for between in [false, true] {
        let mut rig = Rig::ready(&reply, "automatic");
        rig.later();
        let [x, y, w, h] = rig.button(0);
        rig.rt.pointer_move(x + w / 2., y + h / 2.);
        rig.rt.pointer_down(x + w / 2., y + h / 2.);
        if between {
            rig.now_reads(&without);
            rig.now_reads(&reply);
        } else {
            rig.now_reads(&reply);
        }
        // The vault is asked again about a provider whose key came back.
        rig.rt.pointer_up(x + w / 2., y + h / 2.);
        settle(&mut rig.rt, 3);
        let sent = rig.sent().len();
        assert_eq!(
            sent,
            usize::from(!between),
            "listed all along: {}",
            !between
        );
    }
}

/// After a save the form waits for its answer: a success closes it, and
/// anything else shows its words with Close and nothing to try again.
#[test]
fn a_sent_save_keeps_the_form_until_its_answer() {
    let reply = asks("overview-first-waiting");
    let refused =
        "OpenAI (API Key) refused this key, so nothing was saved. Check the key and try again.";
    let lost_link = "The vault can’t be reached right now.";
    let mut window = InTurn::new(&reply, "automatic");
    for (what, trigger) in triggers(&reply) {
        for ending in ["done_without_notes", "key_rejected"] {
            let what = format!("{what}: {ending}");
            let rig = window.ready(&what);
            rig.saved();
            trigger(rig);
            settle(&mut rig.rt, 3);
            assert!(rig.is_open(), "{what}");
            assert_eq!(rig.sent(), [Value::Null; 0], "{what}");
            let words = if what.contains("connection") {
                // The answer can't come any more.
                assert!(rig.shows(lost_link), "{what}: {:?}", rig.form());
                rig.ends(ending);
                lost_link
            } else {
                assert!(!rig.shows(refused), "{what}");
                rig.ends(ending);
                if ending == "done_without_notes" {
                    assert!(!rig.is_open(), "{what}");
                    continue;
                }
                refused
            };
            assert!(rig.is_open(), "{what}");
            let form = rig.form().unwrap();
            assert!(form.contains(&words.to_owned()), "{what}: {form:?}");
            assert!(form.contains(&"Close".to_owned()), "{what}: {form:?}");
            for gone in ["Try again", "Save the key", "Cancel", "API key"] {
                assert!(!form.contains(&gone.to_owned()), "{what}: {form:?}");
            }
            rig.press(draw::LEAVE);
            assert!(!rig.is_open(), "{what}");
            assert_eq!(rig.sent(), [Value::Null; 0], "{what}");
        }
    }

    // One create of several values, whose answer never comes.
    let store = asking(for_app_store);
    let mut rig = Rig::ready(&store, "automatic");
    rig.open();
    super::presses::fill(&mut rig);
    rig.press(&Of::Flow(1).add_key());
    assert_eq!(rig.sent().len(), 1);
    rig.rt.update(|s, _| {
        s.panes.sign_ins.route.stand_in = Some(stand_in(None));
    });
    settle(&mut rig.rt, 3);
    let form = rig.form().unwrap();
    assert!(form.contains(&"Close".to_owned()), "{form:?}");
    assert!(!form.contains(&"Try again".to_owned()), "{form:?}");
}

/// The words a form ended with stay after the key's line went, for as long
/// as that flow's details are shown.
#[test]
fn the_final_page_outlives_its_line() {
    let reply = asks("overview-first-waiting");
    let mut without = reply.clone();
    without["flows"][0]["connect_needed"] = json!([]);
    let without = beside_another(&without);
    for pick_another in [false, true] {
        let mut rig = Rig::ready(&reply, "automatic");
        rig.open();
        assert_eq!(rig.sent_one(), start(REF, None));
        rig.reply_with(&bound::reply("login.start"));
        assert!(rig.shows(HAS_KEY));
        assert_eq!(rig.focused().as_deref(), Some(draw::LEAVE));
        assert_eq!(rig.lines(), [OPENAI]);
        rig.now_reads(&without);
        assert_eq!(rig.lines(), [""; 0]);
        assert!(rig.shows(HAS_KEY), "until Close");
        if pick_another {
            let list = rig.rt.state.view_of(FIRST).root.panes()[0].0;
            rig.press(&format!("flow-{list}-another-flow"));
        } else {
            rig.press(draw::LEAVE);
        }
        assert!(!rig.is_open());
        assert!(!rig.shows(HAS_KEY));
        assert_eq!(rig.sent(), [Value::Null; 0]);
    }
}

/// An equal overview, and a notice whose read is out or failed, leave the
/// form, what is typed or kept in it, the keyboard and its submit as they
/// are.
#[test]
fn an_equal_renewal_and_an_unread_notice_leave_the_form_alone() {
    use alfonso_core::wire::Op;

    let reply = asks("overview-first-waiting");
    for named in [false, true] {
        let mut rig = Rig::ready(&reply, "automatic");
        if named {
            rig.taken();
        } else {
            rig.typed();
        }
        let (before, focused) = (rig.form(), rig.focused());
        let same = |rig: &Rig, what: &str| {
            assert_eq!(rig.form(), before, "{what}");
            assert_eq!(rig.focused(), focused, "{what}");
        };
        let mut renewed = reply.clone();
        renewed["as_of_ms"] = 22_000.into();
        rig.now_reads(&renewed);
        same(&rig, "renewed");
        let op = Op::BasalFlowOverviewWatch;
        let scope = || Some(AGENT.to_owned());
        rig.rt.update(|s, _| {
            let hint = SnapshotEvent::Hint(op, "next".into());
            assert!(s.data.flows.apply_event(scope(), hint).is_some());
        });
        settle(&mut rig.rt, 3);
        same(&rig, "a read is out");
        rig.rt.update(|s, _| {
            let failed = SnapshotEvent::HintRead(op, "next".into(), Err("No answer.".into()));
            s.data.flows.apply_event(scope(), failed);
        });
        settle(&mut rig.rt, 3);
        same(&rig, "the read failed");
        rig.key(Key::Enter);
        if named {
            assert_eq!(rig.sent().len(), 1, "one start under the name");
            rig.vault_opens();
            rig.key(Key::Enter);
        }
        assert_eq!(rig.sent_one(), complete(), "what was typed was kept");
    }
}
