//! What a newer read does to the choices waiting for Save, and what the
//! page says of those it takes away.

use super::*;
use crate::panes::persona_config::plugins::PluginSave;
use crate::panes::persona_config::{Mode, Save, clash_foot, foot_note, refusal_words};
use crate::wire::agent_configuration::Refused;

/// `row` with the members of `over` in place of its own.
fn with(row: &Value, over: Value) -> Value {
    let mut row = row.clone();
    for (name, value) in over.as_object().unwrap() {
        row[name] = value.clone();
    }
    row
}

/// A choice for the skill [`ONE`]. Says whether the row took it.
type Choose = fn(&mut Draft) -> bool;

fn off(draft: &mut Draft) -> bool {
    draft.pick_skill(ONE, OFF)
}

fn pinned(draft: &mut Draft) -> bool {
    draft.pick_skill(ONE, PINNED)
}

fn reset(draft: &mut Draft) -> bool {
    draft.reset_skill(ONE)
}

fn use_search(draft: &mut Draft) -> bool {
    draft.confirm_skill(ONE, SkillAction::UseSearch)
}

fn keep_off(draft: &mut Draft) -> bool {
    draft.confirm_skill(ONE, SkillAction::Keep(OFF))
}

/// The choice made over the skill `was`, after a newer read of the same
/// inventory that lists `now`. A choice for another skill, whose row stays
/// as it was, and an unchecked tool wait beside it: both must outlive
/// whatever becomes of the first.
fn after(was: &Value, choose: Choose, now: &[Value]) -> Draft {
    let bystander = skill(json!({"id": TWO}));
    let mut draft = draft(&[was.clone(), bystander.clone()]);
    assert!(choose(&mut draft), "{was}");
    assert!(draft.pick_skill(TWO, PINNED));
    assert!(draft.toggle_tool("toolbox", "one_tool"));
    let tool = draft.changes();
    let rows: Vec<Value> = now.iter().cloned().chain([bystander]).collect();
    assert!(draft.reread(read(2, inventory(&rows))));
    assert_eq!(draft.changes(), tool, "the tool's change stays");
    let other = json!({"kind": "skill", "id": TWO, "delivery": "pinned"});
    assert!(
        sent(&draft).as_array().unwrap().contains(&other),
        "the other skill's choice stays: {now:?}"
    );
    draft
}

/// The choice waiting for the skill [`ONE`], as Save would send it.
fn waiting(draft: &Draft) -> Option<Value> {
    sent(draft)
        .as_array()
        .unwrap()
        .iter()
        .find(|change| change["id"] == ONE)
        .map(|change| change["delivery"].clone())
}

/// The person chose by what is saved, what the row allows and why, and, for
/// a Reset, the default. Anything else about the row may change, and rows
/// may come and go beside it, without making it another choice.
#[test]
fn a_choice_outlives_changes_it_doesnt_go_by() {
    let was = skill(json!({"override": "pinned", "effective": "pinned"}));
    for (choose, word) in [(off as Choose, "off"), (reset, "default")] {
        for over in [
            json!({"pinState": "present"}),
            json!({"pinState": "pending_remove"}),
            json!({"pinState": 7}),
            json!({"title": "Another synthetic title"}),
            json!({"source": {"kind": "package", "label": "Another synthetic source"}}),
            json!({"reason": "Synthetic reason"}),
            json!({"personaNeed": "recommended"}),
            json!({"effective": "search"}),
        ] {
            let draft = after(&was, choose, &[with(&was, over.clone())]);
            assert_eq!(waiting(&draft), Some(json!(word)), "{over}");
            assert!(!draft.skills_changed(), "{over}");
        }
        let newcomer = skill(json!({"id": "synthetic:three"}));
        let draft = after(&was, choose, &[newcomer, was.clone()]);
        assert_eq!(waiting(&draft), Some(json!(word)));
        assert!(!draft.skills_changed());
    }
}

/// A Reset is a choice of the default, so another default is another
/// choice. A pick names its own choice, whatever the default.
#[test]
fn only_a_reset_goes_by_the_default() {
    let was = skill(json!({"override": "pinned", "effective": "pinned"}));
    let now = [with(&was, json!({"default": "off"}))];
    let resetting = after(&was, reset, &now);
    assert_eq!(waiting(&resetting), None);
    assert!(resetting.skills_changed());
    let picking = after(&was, off, &now);
    assert_eq!(waiting(&picking), Some(json!("off")));
    assert!(!picking.skills_changed());
}

/// The newer read shows the skill saved just as the person wanted, after
/// their own Save or another window's: there is nothing left to save and
/// nothing to say.
#[test]
fn a_choice_saved_meanwhile_goes_without_a_word() {
    let conflict = |over| {
        with(
            &skill(json!({"effective": "off", "reasonCode": "conflicting_choices"})),
            over,
        )
    };
    let saved_off = skill(json!({"override": "off", "effective": "off"}));
    for (was, choose, now) in [
        (skill(json!({})), off as Choose, saved_off.clone()),
        (
            skill(json!({"override": "pinned", "effective": "pinned"})),
            off,
            saved_off.clone(),
        ),
        (saved_off.clone(), reset, skill(json!({}))),
        (
            over_limit(json!({})),
            use_search,
            skill(json!({"override": "search"})),
        ),
        (over_limit(json!({})), reset, skill(json!({}))),
        (
            conflict(json!({"override": "search"})),
            keep_off,
            saved_off.clone(),
        ),
        // The row already called the confirmed choice saved. What shows it
        // settled is that nothing disagrees any more.
        (
            conflict(json!({"override": "off"})),
            keep_off,
            saved_off.clone(),
        ),
    ] {
        let draft = after(&was, choose, std::slice::from_ref(&now));
        assert_eq!(waiting(&draft), None, "{was} to {now}");
        assert!(!draft.skills_changed(), "{was} to {now}");
    }
}

/// Any other change to what a choice goes by drops it, and the page says so.
/// It is gone for good: the skill coming back just as it was brings no
/// choice back with it.
#[test]
fn any_other_change_to_the_skill_drops_its_choice_for_good() {
    let following = skill(json!({}));
    let saved_off = skill(json!({"override": "off", "effective": "off"}));
    let conflict = skill(json!({
        "override": "off", "effective": "off", "reasonCode": "conflicting_choices",
    }));
    let cases: Vec<(&str, &Value, Choose, Vec<Value>)> = vec![
        (
            "another window saved another choice",
            &following,
            off,
            vec![with(
                &following,
                json!({"override": "pinned", "effective": "pinned"}),
            )],
        ),
        (
            "the choice in effect stays, but is now a saved one",
            &following,
            off,
            vec![with(&following, json!({"override": "search"}))],
        ),
        (
            "a saved choice equal to the default is not the default",
            &saved_off,
            reset,
            vec![skill(json!({"override": "search"}))],
        ),
        (
            "the saved choice was taken away",
            &saved_off,
            pinned,
            vec![skill(json!({}))],
        ),
        (
            "it allows other choices",
            &following,
            off,
            vec![with(&following, json!({"allowed": ["off", "search"]}))],
        ),
        (
            "its older saved choices disagree",
            &following,
            off,
            vec![with(
                &following,
                json!({"reasonCode": "conflicting_choices"}),
            )],
        ),
        (
            "the persona requires it",
            &following,
            off,
            vec![with(&following, json!({"reasonCode": "persona_required"}))],
        ),
        (
            "it is held for a reason this app doesn't know",
            &following,
            off,
            vec![with(
                &following,
                json!({"reasonCode": "synthetic_new_code"}),
            )],
        ),
        (
            "it can't be used right now",
            &following,
            off,
            vec![with(
                &following,
                json!({"effective": null, "allowed": [], "reasonCode": "source_unavailable"}),
            )],
        ),
        (
            "one of its choices is a word this app doesn't know",
            &following,
            off,
            vec![with(&following, json!({"default": "synthetic_new_word"}))],
        ),
        ("it is gone", &following, off, vec![]),
        (
            "its id names two rows",
            &following,
            off,
            vec![following.clone(), following.clone()],
        ),
        (
            "the confirmed choice was saved before, and still settles nothing",
            &conflict,
            keep_off,
            vec![with(&conflict, json!({"allowed": ["off", "search"]}))],
        ),
    ];
    for (what, was, choose, now) in cases {
        let mut draft = after(was, choose, &now);
        assert_eq!(waiting(&draft), None, "{what}");
        assert!(draft.skills_changed(), "{what}");
        let back = [was.clone(), skill(json!({"id": TWO}))];
        assert!(draft.reread(read(3, inventory(&back))));
        assert_eq!(waiting(&draft), None, "{what}, then as before");
        assert_eq!(draft.skill_rows().count(), 2);
    }
}

/// The page tells the person once, however many choices went, and only
/// where one did.
#[test]
fn the_notice_is_for_choices_that_were_waiting() {
    let rows = [skill(json!({})), skill(json!({"id": TWO}))];
    let mut newer = inventory(&rows);
    newer["revision"] = json!("synthetic-2");

    let mut untouched = draft(&rows);
    assert!(untouched.toggle_tool("toolbox", "one_tool"));
    assert!(untouched.reread(read(2, newer.clone())));
    assert!(!untouched.skills_changed());

    let mut draft = draft(&rows);
    assert!(off(&mut draft));
    assert!(draft.pick_skill(TWO, PINNED));
    assert!(draft.reread(read(2, newer.clone())));
    assert_eq!(sent(&draft), json!([]));
    assert!(draft.skills_changed());

    // It waits for the person: not for another read, nor for a press that
    // changes no skill.
    assert!(draft.reread(read(3, newer.clone())));
    assert!(draft.toggle_tool("toolbox", "one_tool"));
    assert!(!draft.pick_skill(ONE, SEARCH), "the choice in effect");
    assert!(!draft.reset_skill(ONE), "no saved choice to take away");
    assert!(draft.skills_changed());

    // Choosing again ends it, and a later read doesn't bring it back.
    assert!(off(&mut draft));
    assert!(!draft.skills_changed());
    assert!(draft.reread(read(4, newer)));
    assert_eq!(sent(&draft), only("off"));
    assert!(!draft.skills_changed());
}

/// The note in the page's foot, and whether it is a warning.
pub(super) fn foot(draft: &Draft, save: &Save) -> Option<(String, bool)> {
    foot_note(Mode::Alfonso, draft, save, PluginSave::default())
        .map(|(words, warning)| (words.into_owned(), warning))
}

/// The foot counts a skill's choice as it counts any other change.
#[test]
fn a_choice_for_a_skill_is_a_change_waiting() {
    let mut draft = draft(&[skill(json!({}))]);
    let save = Save::default();
    assert_eq!((draft.dirty(), draft.change_count()), (false, 0));
    assert_eq!(foot(&draft, &save), None);
    assert!(off(&mut draft));
    assert_eq!((draft.dirty(), draft.change_count()), (true, 1));
    assert_eq!(foot(&draft, &save), Some(("1 change".into(), false)));
    assert!(draft.toggle_tool("toolbox", "one_tool"));
    assert_eq!((draft.dirty(), draft.change_count()), (true, 2));
    assert_eq!(foot(&draft, &save), Some(("2 changes".into(), false)));
    // Search again leaves the skill following its default.
    assert!(draft.pick_skill(ONE, SEARCH));
    assert!(draft.toggle_tool("toolbox", "one_tool"));
    assert_eq!((draft.dirty(), draft.change_count()), (false, 0));
    assert_eq!(foot(&draft, &save), None);
}

/// The foot has room for one note. A refusal of the batch Save would send
/// comes first; the lost choices come before a clash of tool names, which
/// goes on holding Save back, and before the count.
#[test]
fn the_foot_says_the_skills_changed() {
    let changed = Some((
        "Skills changed. Review your choices again.".to_owned(),
        true,
    ));
    let mut clashing = read(1, inventory(&[skill(json!({}))]));
    let mut twin = clashing.listed.capabilities[0].clone();
    twin.tag = "toolbox-twin".into();
    clashing.listed.capabilities.push(twin);
    let mut without = clashing.clone();
    without.skill_inventory = None;

    let mut draft = Draft::new(clashing);
    let mut save = Save::default();
    let clash = Some((clash_foot("one_tool"), true));
    assert!(off(&mut draft));
    assert_eq!(foot(&draft, &save), clash);
    assert!(draft.reread(without));
    assert_eq!(foot(&draft, &save), changed);
    assert!(draft.toggle_tool("toolbox", "one_tool"), "no clash now");
    assert_eq!(foot(&draft, &save), changed);

    let batch = draft.batch().unwrap();
    let (_, request) = save
        .request_batch("agent", &batch, || "first".into())
        .unwrap();
    save.start_batch(batch, request.clone());
    save.finish_batch(&mut draft, &request, Err(Refused::Locked));
    let refused = (refusal_words(&Refused::Locked).into_owned(), true);
    assert_eq!(foot(&draft, &save), Some(refused));
}

/// The tool's change goes on waiting after the newer read took the skill's,
/// but nothing is sent again by itself, and the person's next Save is a new
/// request at the newer revision, not the lost one once more.
#[test]
fn the_next_save_after_a_newer_read_is_a_new_request() {
    let rows = [skill(json!({}))];
    let mut draft = draft(&rows);
    assert!(draft.toggle_tool("toolbox", "one_tool"));
    let mut save = Save::default();
    let batch = draft.batch().unwrap();
    let (_, lost) = save
        .request_batch("agent", &batch, || "first".into())
        .unwrap();
    save.start_batch(batch, lost.clone());
    let unknown = Refused::Unknown("No answer came.".into());
    save.finish_batch(&mut draft, &lost, Err(unknown));
    assert!(off(&mut draft));

    let mut newer = inventory(&rows);
    newer["revision"] = json!("synthetic-2");
    assert!(draft.reread(read(2, newer)));
    assert!(!save.sending());
    let (_, next) = save
        .request_batch("agent", &draft.batch().unwrap(), || "second".into())
        .unwrap();
    assert_eq!(
        next.params(),
        &json!({
            "agentId": "agent", "expectedRevision": 2, "requestKey": "second",
            "changes": [{
                "kind": "capability", "id": "toolbox", "unticked_tools": ["one_tool"],
            }],
        })
    );
}
