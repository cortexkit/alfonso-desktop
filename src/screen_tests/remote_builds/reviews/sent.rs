//! Reviews of AFT whose Apply went out while a fresh positive Remote
//! Builds answer was held, for a draft that turns on the remote runs
//! group's switch beside a setting the rule never hides. The answer is then
//! lost before Subconscious answers the approval: it refuses it, the person
//! doesn't confirm it, the saved settings changed under it, or its answer
//! is lost. The review dialog stays open through all of it, on top or under
//! another dialog. Nothing is planned or applied again, no press in that
//! dialog moves the draft, and the draft stays whole. Beside them stand the
//! comparisons that follow a changed base: they show every change while the
//! answer is held, and a draft of settings the rule never hides still
//! compares and revises once it is lost. Once the answer is lost the
//! retained dialog names nothing of the group, before or after the read
//! that follows the approval's answer, and another account's answer that
//! replaces it brings back no review approved under the old account.

use alfonso_core::panes::settings::levels::Read;
use alfonso_core::panes::settings::review::{ApplyAnswer, ApplyId, CompareState};
use alfonso_core::wire::settings::Show;

use super::*;
use crate::dialog::Dialog;
use crate::dialog::settings_review::{CARD, REVISE};
use crate::source::settings_reads::{take_level_apply, take_schema, take_shows};

/// The group's own words in a review: its title, which a change's trail
/// names, the switch's name and its exact path.
const HIDDEN: [&str; 3] = ["Remote runs", "Allow remote runs", ENABLED];
/// What the comparison says of each change once the read after the
/// refusal is in.
const SWITCH_COMPARED: &str =
    "Allow remote runs. Now saved: Off, Default. Your draft: On, Set here";
const LOCAL_COMPARED: &str = "Local remote limit. Now saved: 1, Default. Your draft: 5, Set here";

/// What the review itself draws or speaks about the group. The Settings
/// page can still show it behind the review while the check is renewed.
pub(super) fn hidden_said(rt: &Runtime<App>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|element| !element.exiting && element.path.split('/').any(|part| part == CARD))
        .flat_map(|element| [element.text, element.label])
        .flatten()
        .filter(|said| HIDDEN.iter().any(|hidden| said.contains(hidden)))
        .collect()
}

/// Whether a screen reader hears `words` as one element's whole label.
fn spoken(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements().iter().any(|element| {
        !element.exiting
            && element.path.split('/').any(|part| part == CARD)
            && element.label.as_deref() == Some(words)
    })
}

/// AFT's switch turned on beside its local limit, each with its value
/// before and after.
fn mixed() -> Vec<(&'static str, Value, Value)> {
    vec![
        (ENABLED, json!(false), json!(true)),
        (LOCAL, json!(1), json!(5)),
    ]
}

/// AFT's local limit alone, which the rule never hides.
fn local() -> Vec<(&'static str, Value, Value)> {
    vec![(LOCAL, json!(1), json!(5))]
}

/// Each answer Subconscious can give the approval, named for messages.
fn answers() -> [(&'static str, ApplyAnswer); 5] {
    [
        ("base changed", ApplyAnswer::BaseChanged),
        ("shared record changed", ApplyAnswer::SharedRecordChanged),
        ("refused", ApplyAnswer::Refused("Refused for a test".into())),
        ("declined", ApplyAnswer::Declined("Not confirmed".into())),
        ("lost", ApplyAnswer::Lost),
    ]
}

/// AFT's draft of `rows`, reviewed and its Apply pressed while the answer
/// is held: the window, the simulated catalog watch, the draft as it was
/// sent and the approval that went out.
fn sent(rows: &[(&str, Value, Value)]) -> (Runtime<App>, offline::Watch, Draft, ApplyId) {
    let mut rt = fleet(Page::Module(AFT.into()));
    let watch = grant(&mut rt);
    wait_for(&mut rt, |rt| control(rt, ENABLED));
    for (path, _, _) in rows {
        if *path == ENABLED {
            switch_on(&mut rt);
        } else {
            type_into(&mut rt, path, "5");
        }
    }
    let held = draft(&rt, AFT).expect("the draft");
    click_on(&mut rt, REVIEW);
    let [id] = plans(&rt).try_into().expect("one plan is asked for");
    let made = plan(AFT, rows);
    rt.update(|s, _| take_level_plan(&mut s.data, &id, PlanAnswer::Plan(made)));
    wait_for(&mut rt, |rt| rect_of(rt, APPLY).is_some());
    click_on(&mut rt, APPLY);
    let apply = calls(&rt)
        .iter()
        .find_map(|call| match call {
            Request::LevelApply { id, .. } => Some(id.clone()),
            _ => None,
        })
        .expect("Apply sends the approval");
    assert_eq!((plans(&rt).len(), applies(&rt)), (1, 1));
    (rt, watch, held, apply)
}

/// The watch ends, so the answer is lost.
fn lose(rt: &mut Runtime<App>, watch: &offline::Watch) {
    rt.update(|s, _| watch.end(&mut s.data));
    settle(rt, 3);
    assert_eq!(proof(rt), None);
}

/// Subconscious answers the approval `apply` with `answer`.
fn reply(rt: &mut Runtime<App>, apply: &ApplyId, answer: ApplyAnswer) {
    rt.update(|s, _| take_level_apply(&mut s.data, apply, answer));
    settle(rt, 3);
}

/// Covers the window's dialog with another one, or takes that one away.
fn cover(rt: &mut Runtime<App>, covered: bool) {
    rt.update(|s, _| {
        if covered {
            let over = Dialog::SettingsProtection("settings-protection".into());
            s.cover_with_reader(FIRST, over, None);
        } else if matches!(
            &*s.windows.first().dialog,
            Some(Dialog::SettingsProtection(_))
        ) {
            s.close_dialog(FIRST);
        }
    });
    settle(rt, 3);
}

/// The settings `module` saves at `generation`, every one at its default,
/// as its own settings and as read through the fleet.
fn saved_now(module: &str, generation: u64) -> (Show, Show) {
    let properties = properties(module);
    let mut sources = Map::new();
    let effective = defaults(&properties, "", &mut sources);
    let show = |through: Option<&str>| -> Show {
        serde_json::from_value(json!({
            "module_id": module, "through": through, "base_generation": generation,
            "stamped": true, "effective": effective, "sources": sources,
            "layers": [{"layer": "default", "document": effective}]
        }))
        .unwrap()
    };
    (show(None), show(Some("fleet")))
}

fn reads_of(rt: &Runtime<App>, module: &str) -> Vec<Read> {
    calls(rt)
        .iter()
        .filter_map(|call| match call {
            Request::Shows(read) if *read.key() == key(module) => Some(read.clone()),
            _ => None,
        })
        .collect()
}

/// The read of AFT begun after the approval's answer answers with the
/// settings saved at generation 2. The rig installs each module's schema
/// itself, so the driver's own requests for them are answered first: until
/// they are, they take the places a read of settings needs.
fn reread(rt: &mut Runtime<App>) {
    let asked: Vec<String> = calls(rt)
        .iter()
        .filter_map(|call| match call {
            Request::Schema(module) => Some(module.clone()),
            _ => None,
        })
        .collect();
    rt.update(|s, _| {
        for module in asked {
            let held = s.data.settings.schemas[module.as_str()].clone();
            take_schema(&mut s.data, module, held);
        }
    });
    wait_for(rt, |rt| !reads_of(rt, AFT).is_empty());
    let [read] = reads_of(rt, AFT).try_into().expect("one read of AFT");
    let (shown, above) = saved_now(AFT, 2);
    rt.update(|s, _| take_shows(&mut s.data, &read, Some(shown), Some(above)));
    settle(rt, 3);
}

/// How far the first window's comparison of AFT's draft has come, if one
/// is open.
fn compared(rt: &Runtime<App>) -> Option<CompareState> {
    let s = &rt.state;
    Driver::level_review(&s.data)
        .comparison(
            &s.data.settings,
            Driver::level_reads(&s.data),
            &key(AFT),
            Driver::owner(s, FIRST),
        )
        .map(|comparison| comparison.state)
}

/// The comparison of a draft whose approval met changed saved settings,
/// once the read after the refusal is in: a screen reader hears each
/// change in `said`, and the group is named only if `hidden` says so. Its
/// Revise draft… then moves the draft, which keeps its edits, and closes
/// the comparison.
fn compare_and_revise(
    rt: &mut Runtime<App>,
    held: &Draft,
    case: &str,
    said: &[&str],
    hidden: bool,
) {
    assert_eq!(compared(rt), Some(CompareState::Reading), "{case}");
    assert!(spoken(rt, words::SAVED_CHANGED_READING), "{case}");
    assert!(disabled(rt, "settings-review-revise-waiting"), "{case}");
    reread(rt);
    assert!(
        matches!(compared(rt), Some(CompareState::Fresh(_))),
        "{case}"
    );
    for change in said {
        assert!(spoken(rt, change), "{case}: {change}");
    }
    assert_eq!(!hidden_said(rt).is_empty(), hidden, "{case}");
    assert!(!disabled(rt, REVISE), "{case}");
    click_on(rt, REVISE);
    assert!(compared(rt).is_none(), "{case}");
    assert!(rt.state.windows.first().dialog.is_none(), "{case}");
    let revised = draft(rt, AFT).expect("the draft stays");
    assert_eq!(revised.held(), held.held(), "{case}: every edit stays");
    assert_eq!((plans(rt).len(), applies(rt)), (1, 1), "{case}");
}

/// While the answer is held, an approval that meets changed saved settings
/// goes on as the comparison, which names both changes once the read
/// after it is in, and Revise draft… moves the draft onto that read.
#[test]
fn while_the_answer_is_held_the_comparison_shows_every_change() {
    let changed = [
        ("base changed", ApplyAnswer::BaseChanged),
        ("shared record changed", ApplyAnswer::SharedRecordChanged),
    ];
    for (case, answer) in changed {
        let (mut rt, _watch, held, apply) = sent(&mixed());
        reply(&mut rt, &apply, answer);
        let said = [SWITCH_COMPARED, LOCAL_COMPARED];
        compare_and_revise(&mut rt, &held, case, &said, true);
    }
}

/// Once the answer is lost, a draft of AFT's local limit alone, which the
/// rule never hides, still compares and revises: the comparison names its
/// one change and nothing of the group.
#[test]
fn once_the_answer_is_lost_a_draft_the_rule_never_hides_still_compares() {
    let changed = [
        ("base changed", ApplyAnswer::BaseChanged),
        ("shared record changed", ApplyAnswer::SharedRecordChanged),
    ];
    for (case, answer) in changed {
        let (mut rt, watch, held, apply) = sent(&local());
        lose(&mut rt, &watch);
        reply(&mut rt, &apply, answer);
        compare_and_revise(&mut rt, &held, case, &[LOCAL_COMPARED], false);
    }
}

/// Presses everything the retained review dialog offers: Apply by pointer
/// and by Return, and Revise draft…. None plans, applies or moves the
/// draft.
fn press_all(rt: &mut Runtime<App>, held: &Draft, case: &str, stage: &str) {
    if rect_of(rt, APPLY).is_some() {
        click_on(rt, APPLY);
        rt.update(|_, tx| tx.focus(APPLY.to_owned(), true));
        push(rt, Key::Enter);
    }
    if rect_of(rt, REVISE).is_some() {
        click_on(rt, REVISE);
    }
    assert_eq!(
        (plans(rt).len(), applies(rt)),
        (1, 1),
        "{case} / {stage}: nothing more is planned or applied"
    );
    assert_eq!(draft(rt, AFT).as_ref(), Some(held), "{case} / {stage}");
}

/// Once the answer is lost, whatever Subconscious answers the approval
/// sent before, nothing the retained review dialog offers plans, applies
/// or moves the mixed draft: not after the answer, and not once the read
/// after it is in. The same holds for a dialog covered by another while
/// the answer is lost and comes, and uncovered after.
#[test]
fn once_the_answer_is_lost_the_retained_review_sends_nothing() {
    for covered in [false, true] {
        for (name, answer) in answers() {
            let case = format!("{name}, covered: {covered}");
            let (mut rt, watch, held, apply) = sent(&mixed());
            if covered {
                cover(&mut rt, true);
            }
            lose(&mut rt, &watch);
            reply(&mut rt, &apply, answer);
            if covered {
                cover(&mut rt, false);
            }
            press_all(&mut rt, &held, &case, "answered");
            reread(&mut rt);
            press_all(&mut rt, &held, &case, "read again");
        }
    }
}

/// What the card says of the switch while the approval is out.
const SWITCH_SENT: &str = "Allow remote runs. Saved: Off, Default. Your draft: On, Set here. Applies at once · Everywhere";
/// Another account's id, for the answer that replaces [`ACCOUNT`]'s.
const OTHER: &str = "00000000000000bb";
/// A second window a person uses, registered on the first's page.
const BESIDE: &str = "remote-builds-beside";

/// Once the answer is lost, the retained review dialog of the mixed draft
/// names nothing of the group, whatever Subconscious answers the approval
/// sent before: not while the approval is out, not after its answer and
/// not once the read after it is in. A dialog covered by another while the
/// answer is lost and comes names nothing once it is uncovered.
#[test]
fn once_the_answer_is_lost_the_retained_review_names_no_hidden_change() {
    let mut found = Vec::new();
    for covered in [false, true] {
        for (name, answer) in answers() {
            let case = format!("{name}, covered: {covered}");
            let (mut rt, watch, _, apply) = sent(&mixed());
            assert!(spoken(&rt, SWITCH_SENT), "{case}: named while held");
            let mut look = |rt: &Runtime<App>, stage: &str| {
                let said = hidden_said(rt);
                if !said.is_empty() {
                    found.push(format!("{case} / {stage}: {said:?}"));
                }
            };
            if covered {
                cover(&mut rt, true);
            }
            lose(&mut rt, &watch);
            if !covered {
                look(&rt, "approval out");
            }
            reply(&mut rt, &apply, answer);
            if !covered {
                look(&rt, "answered");
            }
            reread(&mut rt);
            if covered {
                cover(&mut rt, false);
            }
            look(&rt, "read again");
        }
    }
    assert!(
        found.is_empty(),
        "the group is named once the answer is lost:\n{}",
        found.join("\n")
    );
}

/// Another account's answer replaces the one the review was approved
/// under, in a second window that comes to Settings, before Subconscious
/// refuses the approval or the person doesn't confirm it. No review of the
/// old account comes back for the new one to apply: Apply, by pointer or
/// by Return, sends nothing more.
#[test]
fn a_replaced_answer_brings_back_no_review_of_the_old_account() {
    let mut found = Vec::new();
    let refusals = [
        ("refused", ApplyAnswer::Refused("Refused for a test".into())),
        ("declined", ApplyAnswer::Declined("Not confirmed".into())),
    ];
    for (case, refusal) in refusals {
        let (mut rt, _watch, held, apply) = sent(&mixed());
        let before = proof(&rt);
        rt.update(|s, _| s.open_test_window(BESIDE));
        let now = clock(&rt).get();
        answer(&mut rt, positive(OTHER, now));
        assert!(proof(&rt).is_some() && proof(&rt) != before, "{case}");
        reply(&mut rt, &apply, refusal);
        let unsent = Driver::level_review(&rt.state.data).unsent().is_some();
        let apply_drawn = rect_of(&rt, APPLY).is_some();
        if apply_drawn {
            click_on(&mut rt, APPLY);
            rt.update(|_, tx| tx.focus(APPLY.to_owned(), true));
            push(&mut rt, Key::Enter);
        }
        if unsent || applies(&rt) != 1 {
            found.push(format!(
                "{case}: unsent review back: {unsent}, Apply drawn: {apply_drawn}, \
                 applies: {}, plans: {}, draft kept: {}",
                applies(&rt),
                plans(&rt).len(),
                draft(&rt, AFT).as_ref() == Some(&held)
            ));
        }
    }
    assert!(
        found.is_empty(),
        "a review of the old account comes back:\n{}",
        found.join("\n")
    );
}
