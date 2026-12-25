//! What one press on Save sends for skills, when a second press is the same
//! request once more, and what an answer leaves waiting on the page.

use super::rebase::foot;
use super::*;
use crate::panes::persona_config::plugins::PluginSave;
use crate::panes::persona_config::{Mode, Route, Save, can_save, refusal_words};
use crate::wire::agent_configuration::{Configured, Refused};
use crate::wire::agent_details::Request;

const AGENT: &str = "agent";
/// The configuration's revision in every read here, so only the inventory
/// tells two reads apart.
const REVISION: u64 = 7;
const NO_SWITCH: PluginSave = PluginSave {
    changes: 0,
    sending: false,
};

/// Two inventories of the same skills, at revisions "synthetic-1" and
/// "synthetic-2".
fn first(rows: &[Value]) -> Configuration {
    read(REVISION, inventory(rows))
}

fn second(rows: &[Value]) -> Configuration {
    let mut newer = inventory(rows);
    newer["revision"] = json!("synthetic-2");
    read(REVISION, newer)
}

fn two() -> [Value; 2] {
    [skill(json!({})), skill(json!({"id": TWO}))]
}

fn untick(draft: &mut Draft) {
    assert!(draft.toggle_tool("toolbox", "one_tool"));
}

/// The tool's change as it goes out.
fn tool() -> Value {
    json!({"kind": "capability", "id": "toolbox", "unticked_tools": ["one_tool"]})
}

fn choice(id: &str, delivery: &str) -> Value {
    json!({"kind": "skill", "id": id, "delivery": delivery})
}

/// What Save would send for the draft now, under `key` if it is a new
/// request.
fn next(save: &Save, draft: &Draft, key: &str) -> Option<Request> {
    save.request_batch(AGENT, &draft.batch()?, || key.to_owned())
        .map(|(operation, request)| {
            assert_eq!(operation, request.operation());
            request
        })
}

/// One press on Save, with its request on its way.
fn press(save: &mut Save, draft: &Draft, key: &str) -> Request {
    let request = next(save, draft, key).expect("a batch to send");
    save.start_batch(draft.batch().unwrap(), request.clone());
    assert!(save.sending());
    request
}

/// The answer to `request`, which the page is waiting for.
fn answer(save: &mut Save, draft: &mut Draft, request: &Request, refused: Refused) {
    let result = Err(refused);
    assert_eq!(
        save.finish_batch(draft, request, result.clone()),
        Some(result)
    );
    assert!(!save.sending());
}

fn lost() -> Refused {
    Refused::Unknown("No answer came.".into())
}

fn warned(words: &str) -> Option<(String, bool)> {
    Some((words.to_owned(), true))
}

fn counted(words: &str) -> Option<(String, bool)> {
    Some((words.to_owned(), false))
}

/// A choice for a skill goes out after the page's other changes, with the
/// revisions of the configuration and of the skill inventory. A batch that
/// changes no skill leaves the inventory's revision out.
#[test]
fn a_batch_names_the_inventory_only_where_a_skill_changes() {
    let save = Save::default();
    let mut draft = Draft::new(first(&two()));
    assert_eq!(draft.batch(), None);
    assert!(!can_save(Mode::Alfonso, &draft, &save, NO_SWITCH));

    untick(&mut draft);
    let params = |draft: &Draft| next(&save, draft, "key").unwrap().params().clone();
    assert_eq!(
        params(&draft),
        json!({
            "agentId": AGENT, "expectedRevision": 7, "requestKey": "key",
            "changes": [tool()],
        })
    );
    assert!(draft.pick_skill(TWO, PINNED));
    let mixed = json!({
        "agentId": AGENT, "expectedRevision": 7, "requestKey": "key",
        "skillInventoryRevision": "synthetic-1",
        "changes": [tool(), choice(TWO, "pinned")],
    });
    assert_eq!(params(&draft), mixed);

    // A choice for a skill is enough for Save on its own, once a read has
    // given the revision to save against.
    untick(&mut draft);
    assert_eq!(params(&draft)["changes"], json!([choice(TWO, "pinned")]));
    assert!(can_save(Mode::Alfonso, &draft, &save, NO_SWITCH));
    let mut unrevised = first(&two());
    unrevised.revision = None;
    let mut unrevised = Draft::new(unrevised);
    assert!(unrevised.pick_skill(TWO, PINNED));
    assert_eq!(unrevised.batch(), None);
    assert!(!can_save(Mode::Alfonso, &unrevised, &save, NO_SWITCH));
}

/// Whatever went wrong, saving the batch as it was sent is a retry: the
/// same request under the same key. So Agent Coordination can tell it from
/// a second change where the first was saved and only its answer was lost,
/// or where a flow still waits for its setup.
#[test]
fn a_retry_with_nothing_changed_is_the_same_request() {
    for (what, with_tool, with_skill) in [
        ("a tool", true, false),
        ("a skill", false, true),
        ("both", true, true),
    ] {
        for refused in [
            lost(),
            Refused::FlowUnconfirmed,
            Refused::Changed(Some(8)),
            Refused::Locked,
            Refused::Busy,
            Refused::Other,
            Refused::Unreached("This computer can\u{2019}t reach it.".into()),
        ] {
            let what = format!("{what}, {refused:?}");
            let mut draft = Draft::new(first(&two()));
            if with_tool {
                untick(&mut draft);
            }
            if with_skill {
                assert!(draft.pick_skill(ONE, OFF));
            }
            let mut save = Save::default();
            let sent = press(&mut save, &draft, "first");
            assert_eq!(next(&save, &draft, "second"), None, "{what}: on its way");
            answer(&mut save, &mut draft, &sent, refused.clone());
            let shown = foot(&draft, &save).map(|(words, _)| words);
            assert_eq!(shown.unwrap(), refusal_words(&refused), "{what}");

            // A read that finds the skills as they were, but for a shortcut
            // that reached the prompt, leaves the batch the same.
            let shortcut = skill(json!({"id": TWO, "pinState": "present"}));
            assert!(draft.reread(first(&[skill(json!({})), shortcut])), "{what}");
            assert_eq!(next(&save, &draft, "second"), Some(sent), "{what}");
        }
    }
}

/// No answer came to a Save of a skill, and a newer read gives another
/// inventory at the same configuration revision. Choosing the same again
/// is a choice made against that inventory: a new request, which shows
/// nothing of the lost one.
#[test]
fn the_same_choice_over_another_inventory_is_a_new_request() {
    let mut draft = Draft::new(first(&two()));
    untick(&mut draft);
    assert!(draft.pick_skill(ONE, OFF));
    let mut save = Save::default();
    let sent = press(&mut save, &draft, "first");
    answer(&mut save, &mut draft, &sent, lost());

    assert!(draft.reread(second(&two())));
    assert_eq!(foot(&draft, &save), warned(SKILLS_CHANGED));
    assert!(draft.pick_skill(ONE, OFF));
    assert_eq!(foot(&draft, &save), counted("2 changes"));
    let again = next(&save, &draft, "second").unwrap();
    assert_eq!(
        again.params(),
        &json!({
            "agentId": AGENT, "expectedRevision": 7, "requestKey": "second",
            "skillInventoryRevision": "synthetic-2",
            "changes": [tool(), choice(ONE, "off")],
        })
    );
}

/// A batch that changes no skill doesn't go by the inventory, so another
/// one leaves it the same batch: its failure stands and its retry is the
/// same request.
#[test]
fn another_inventory_leaves_a_batch_without_skills_the_same() {
    let mut draft = Draft::new(first(&two()));
    untick(&mut draft);
    let mut save = Save::default();
    let sent = press(&mut save, &draft, "first");
    answer(&mut save, &mut draft, &sent, lost());
    let failed = foot(&draft, &save);
    assert_eq!(failed, warned(&refusal_words(&lost())));
    assert!(draft.reread(second(&two())));
    assert_eq!(foot(&draft, &save), failed);
    assert_eq!(next(&save, &draft, "second"), Some(sent));
}

/// What refused one batch says nothing of another: with a skill's choice
/// added the failure is gone, and it is back once that choice is undone.
#[test]
fn a_failure_shows_only_for_the_batch_it_answered() {
    let mut draft = Draft::new(first(&two()));
    untick(&mut draft);
    let mut save = Save::default();
    let sent = press(&mut save, &draft, "first");
    answer(&mut save, &mut draft, &sent, Refused::Locked);
    let failed = foot(&draft, &save);
    assert_eq!(failed, warned(&refusal_words(&Refused::Locked)));

    assert!(draft.pick_skill(ONE, OFF));
    assert_eq!(foot(&draft, &save), counted("2 changes"));
    let other = next(&save, &draft, "second").unwrap();
    assert_eq!(other.params()["requestKey"], "second");
    assert!(draft.pick_skill(ONE, SEARCH), "as it is saved");
    assert_eq!(foot(&draft, &save), failed);
    assert_eq!(next(&save, &draft, "second"), Some(sent));
}

/// Agent Coordination refused the whole batch because its skills aren't as
/// they were read. The choices for them are gone and the page says why,
/// the tool's change waits, and nothing of the request is left: the same
/// choice made again, even over a read at the same revisions, is a new
/// request that shows no old failure.
#[test]
fn a_refusal_over_the_skills_ends_the_request_and_its_choices() {
    for refused in [
        Refused::SkillInventoryStale,
        Refused::SkillSourceUnavailable,
    ] {
        let mut draft = Draft::new(first(&two()));
        untick(&mut draft);
        assert!(draft.pick_skill(ONE, OFF));
        assert!(draft.pick_skill(TWO, PINNED));
        let mut save = Save::default();
        let sent = press(&mut save, &draft, "first");
        answer(&mut save, &mut draft, &sent, refused.clone());

        assert!(draft.skill_changes().is_empty(), "{refused:?}");
        assert!(draft.changed(&Item::capability("toolbox")), "{refused:?}");
        assert_eq!(foot(&draft, &save), warned(SKILLS_CHANGED), "{refused:?}");
        let shortcut = skill(json!({"id": TWO, "pinState": "present"}));
        assert!(draft.reread(first(&[skill(json!({})), shortcut])));
        assert_eq!(foot(&draft, &save), warned(SKILLS_CHANGED), "{refused:?}");
        let left = next(&save, &draft, "second").unwrap();
        assert_eq!(left.params()["changes"], json!([tool()]), "{refused:?}");
        assert_eq!(left.params()["requestKey"], "second", "{refused:?}");

        assert!(draft.pick_skill(ONE, OFF));
        assert!(draft.pick_skill(TWO, PINNED));
        assert_eq!(foot(&draft, &save), counted("3 changes"), "{refused:?}");
        let again = next(&save, &draft, "second").unwrap();
        assert_eq!(again.params()["requestKey"], "second", "{refused:?}");
        assert_eq!(again.params()["changes"], sent.params()["changes"]);
        assert_eq!(
            again.params()["skillInventoryRevision"],
            sent.params()["skillInventoryRevision"]
        );
    }
}

/// A choice the person made after the press was not in the refused batch,
/// so it stays: another choice for the same skill, or the same one made
/// over a newer inventory. The page says the skills changed all the same,
/// even where the person had taken back the only choice sent.
#[test]
fn a_refusal_over_the_skills_takes_only_what_was_sent() {
    let refused = || Refused::SkillInventoryStale;
    let start = || {
        let mut draft = Draft::new(first(&two()));
        assert!(draft.pick_skill(ONE, OFF));
        assert!(draft.pick_skill(TWO, OFF));
        let mut save = Save::default();
        let sent = press(&mut save, &draft, "first");
        (draft, save, sent)
    };

    let (mut draft, mut save, request) = start();
    assert!(draft.pick_skill(ONE, PINNED));
    answer(&mut save, &mut draft, &request, refused());
    assert_eq!(sent(&draft), only("pinned"));
    assert_eq!(foot(&draft, &save), warned(SKILLS_CHANGED));

    let (mut draft, mut save, request) = start();
    assert!(draft.reread(second(&two())));
    assert!(draft.pick_skill(ONE, OFF));
    assert!(!draft.skills_changed());
    answer(&mut save, &mut draft, &request, refused());
    assert_eq!(sent(&draft), only("off"));
    assert_eq!(foot(&draft, &save), warned(SKILLS_CHANGED));

    let (mut draft, mut save, request) = start();
    assert!(draft.pick_skill(ONE, SEARCH));
    assert!(draft.pick_skill(TWO, SEARCH));
    assert_eq!(foot(&draft, &save), counted("Saving\u{2026}"));
    answer(&mut save, &mut draft, &request, refused());
    assert_eq!(draft.batch(), None);
    assert_eq!(foot(&draft, &save), warned(SKILLS_CHANGED));
}

/// The connections a page may find itself on in turn: another one to the
/// Alfonso's computer, another one to this computer's own services, and
/// a paired computer's new session over the link it had.
const ROUTE: Route = Route {
    binding: Some(1),
    transport: Some(1),
    offers: None,
};
const OTHERS: [Route; 4] = [
    Route {
        binding: Some(2),
        ..ROUTE
    },
    Route {
        binding: None,
        ..ROUTE
    },
    Route {
        transport: Some(2),
        ..ROUTE
    },
    Route {
        offers: Some(1),
        ..ROUTE
    },
];

/// A lost Save is retried only over the connection it went out on. Over
/// another one the same batch is a new request that shows no failure, and
/// coming back doesn't make the first one a retry again.
#[test]
fn another_connection_ends_the_retry_of_a_lost_save() {
    for other in OTHERS {
        for skill in [false, true] {
            let mut draft = Draft::new(first(&two()));
            untick(&mut draft);
            if skill {
                assert!(draft.pick_skill(ONE, OFF));
            }
            let count = counted(if skill { "2 changes" } else { "1 change" });
            let mut save = Save::default();
            assert!(save.set_route(ROUTE));
            let sent = press(&mut save, &draft, "first");
            answer(&mut save, &mut draft, &sent, lost());
            assert!(!save.set_route(ROUTE), "the connection it went out on");
            assert_eq!(foot(&draft, &save), warned(&refusal_words(&lost())));
            assert_eq!(next(&save, &draft, "second"), Some(sent.clone()));

            for route in [other, ROUTE] {
                assert!(save.set_route(route));
                assert_eq!(foot(&draft, &save), count, "{route:?}");
                let again = next(&save, &draft, "second").unwrap();
                assert_eq!(again.params()["requestKey"], "second", "{route:?}");
                assert_eq!(again.params()["changes"], sent.params()["changes"]);
            }
        }
    }
}

/// An answer that comes back for another connection than the page's
/// changes nothing: not the changes waiting, not what the page says of the
/// skills, and not a Save of the same batch on its way since. That Save's
/// own answer is still taken.
#[test]
fn an_answer_over_another_connection_changes_nothing() {
    for other in OTHERS {
        for result in [
            Ok(Configured { revision: 8 }),
            Err(Refused::SkillInventoryStale),
            Err(Refused::SkillSourceUnavailable),
            Err(Refused::Changed(Some(8))),
            Err(lost()),
        ] {
            let what = format!("{other:?}, {result:?}");
            let mut draft = Draft::new(first(&two()));
            untick(&mut draft);
            assert!(draft.pick_skill(ONE, OFF));
            let mut save = Save::default();
            save.set_route(ROUTE);
            let old = press(&mut save, &draft, "first");
            assert!(save.set_route(other));
            assert!(!save.sending(), "{what}");

            let unmoved = |save: &mut Save, draft: &mut Draft| {
                let before = (draft.clone(), save.clone(), foot(draft, save));
                assert_eq!(save.finish_batch(draft, &old, result.clone()), None);
                assert_eq!(
                    (draft.clone(), save.clone(), foot(draft, save)),
                    before,
                    "{what}"
                );
            };
            unmoved(&mut save, &mut draft);
            // Nor over the first connection, once the page is back on it.
            assert!(save.set_route(ROUTE));
            unmoved(&mut save, &mut draft);
            let new = press(&mut save, &draft, "second");
            unmoved(&mut save, &mut draft);
            answer(&mut save, &mut draft, &new, Refused::SkillInventoryStale);
            assert_eq!(foot(&draft, &save), warned(SKILLS_CHANGED), "{what}");
            // Nor does it take back what the page says of the skills.
            unmoved(&mut save, &mut draft);
        }
    }
}

/// Search stands in for a pin over the limit without being what is saved.
/// Save sends neither Search nor the default for it by itself, only what
/// the person asked for in so many words.
#[test]
fn a_pin_over_the_limit_is_sent_only_as_asked() {
    let rows = [over_limit(json!({})), skill(json!({"id": TWO}))];
    let save = Save::default();
    let changes = |draft: &Draft| {
        let request = next(&save, draft, "key")?;
        Some(request.params()["changes"].clone())
    };
    let untouched = Draft::new(first(&rows));
    assert_eq!(changes(&untouched), None);
    let mut beside = untouched.clone();
    untick(&mut beside);
    let request = next(&save, &beside, "key").unwrap();
    assert_eq!(request.params()["changes"], json!([tool()]));
    assert_eq!(request.params().get("skillInventoryRevision"), None);
    assert!(beside.pick_skill(TWO, OFF));
    assert_eq!(changes(&beside), Some(json!([tool(), choice(TWO, "off")])));

    let mut asked = untouched.clone();
    assert!(asked.confirm_skill(ONE, SkillAction::UseSearch));
    assert_eq!(changes(&asked), Some(json!([choice(ONE, "search")])));
    let mut reset = untouched;
    assert!(reset.reset_skill(ONE));
    assert_eq!(changes(&reset), Some(json!([choice(ONE, "default")])));
}

/// The control that saves Search in place of a pin over the limit sends
/// nothing once the read no longer allows it: neither pressed after the
/// newer read, as a control still drawn from the older one may be, nor
/// from a press before it.
#[test]
fn a_stale_use_search_sends_nothing() {
    let was = [over_limit(json!({}))];
    let no_search = [over_limit(json!({"allowed": ["off"]}))];
    let fits = [skill(json!({"override": "pinned", "effective": "pinned"}))];
    for (what, now) in [
        ("Search isn't offered", first(&no_search)),
        ("the pin fits again", first(&fits)),
        ("the skill is gone", first(&[])),
        ("no inventory", read(REVISION, json!(null))),
        ("another inventory without Search", second(&no_search)),
    ] {
        let save = Save::default();
        let mut late = Draft::new(first(&was));
        let drawn = row(&late, ONE).action.unwrap();
        let mut waiting = late.clone();
        assert!(waiting.confirm_skill(ONE, drawn));
        assert!(next(&save, &waiting, "key").is_some(), "{what}");

        assert!(late.reread(now.clone()));
        assert!(!late.confirm_skill(ONE, drawn), "{what}");
        assert_eq!(next(&save, &late, "key"), None, "{what}");
        assert!(waiting.reread(now));
        assert_eq!(next(&save, &waiting, "key"), None, "{what}");
        assert!(!can_save(Mode::Alfonso, &waiting, &save, NO_SWITCH));
    }
}
