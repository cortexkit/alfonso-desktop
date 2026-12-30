//! The rules for deleting restore points, exporting one and changing the
//! storage limit, and their words, against engram's pinned
//! `engram-backup-app-v5` samples.

use serde_json::{Value, json};

use super::delete::{self, Deletable, Span};
use super::{export, limit};
use crate::clock::Zone;
use crate::wire::backup::{Failure, Plan, Refusal, RestorePoint, answer, body, page};

/// The samples' own instant: Fri 15 Jan 2027, 08:00 UTC.
const AT: i64 = 1_800_000_000_000;
const HOUR: i64 = 3_600_000;
const DAY: i64 = 24 * HOUR;
const UTC: Zone = Zone::Utc;

fn samples() -> Value {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/engram-backup-app-v5/replies.json");
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn reply(name: &str) -> Vec<u8> {
    let reply = &samples()["samples"][name]["reply"];
    assert!(!reply.is_null(), "no v5 sample {name}");
    serde_json::to_vec(reply).unwrap()
}

fn points(name: &str) -> Vec<RestorePoint> {
    page(Ok(reply(name)), name).unwrap().items
}

fn plan(name: &str) -> Plan {
    answer(Ok(reply(name)), name).unwrap()
}

fn refused(name: &str) -> Failure {
    Failure::Refused(serde_json::from_value(samples()["samples"][name]["reply"].clone()).unwrap())
}

#[test]
fn backup_an_opened_point_offers_delete_or_says_why_not() {
    let both = points("restore-points-with-deletion-status");
    assert_eq!(delete::deletable(&both[0]), Deletable::Offered);
    assert_eq!(
        delete::deletable(&both[1]),
        Deletable::Blocked("The newest restore point can\u{2019}t be deleted.")
    );
    let mut point = both[1].clone();
    for (reason, said) in [
        ("in_use", Some("A restore or export is using it.")),
        (
            "holds_last_copy",
            Some("It holds the only copy of some files."),
        ),
        // Its row already says it is being removed.
        ("removing", None),
        // engram couldn't tell: the place says nothing.
        ("not_available", None),
        ("a_reason_from_a_later_engram", None),
    ] {
        point.deletable_reason = Some(reason.into());
        assert_eq!(
            delete::deletable(&point),
            said.map_or(Deletable::Silent, Deletable::Blocked),
            "{reason}"
        );
    }
    // An engram from before deletions says nothing either way: no Delete….
    point.deletable = None;
    point.deletable_reason = None;
    assert_eq!(delete::deletable(&point), Deletable::Silent);
    // A computer's heading offers "Delete older…" only where engram says
    // some point of it can go.
    assert!(delete::offers_older(&both));
    assert!(!delete::offers_older(&points("restore-points")));
}

#[test]
fn backup_the_delete_box_names_the_point_and_what_it_frees() {
    let point = &points("restore-points-with-deletion-status")[0];
    assert_eq!(
        delete::one_title(point, AT + HOUR, UTC),
        "Delete the restore point from today at 08:00?"
    );
    assert_eq!(
        delete::one_title(point, AT + 3 * DAY, UTC),
        "Delete the restore point from Fri 15 Jan at 08:00?"
    );
    let preview = plan("delete-preview");
    assert_eq!(
        delete::one_says(&preview, Some("Studio")),
        "You can\u{2019}t restore anything from it afterwards. This frees up to 12 KB once the nightly cleanup runs. Your other restore points stay."
    );
    // Without a size engram knows, the box says nothing about one.
    let mut sizeless = preview.clone();
    sizeless.frees_about_bytes = None;
    assert_eq!(
        delete::one_says(&sizeless, None),
        "You can\u{2019}t restore anything from it afterwards. Your other restore points stay."
    );
    assert_eq!(delete::one_kept(&preview), None);
    // A preview that keeps the point says why instead.
    let kept: Plan = body(
        br#"{"delete":[],"keep":[{"generation":2,"reason":"in_use"}],"remaining":0}"#,
        "deletion",
    )
    .unwrap();
    assert_eq!(
        delete::one_kept(&kept),
        Some("A restore or export is using it.")
    );
}

/// A computer that was removed from the account has a last restore point that
/// can go, which any other computer's can't.
#[test]
fn backup_the_last_restore_point_of_a_removed_computer_says_that_nothing_is_left() {
    let point = &points("restore-points-removed-computer")[0];
    assert_eq!(delete::deletable(point), Deletable::Offered);
    let mut preview = plan("delete-preview-removed-computer");
    assert_eq!(delete::one_kept(&preview), None);
    assert_eq!(
        delete::one_says(&preview, None),
        "This is the last restore point of that computer. Once it\u{2019}s deleted, nothing of that computer is left in your backups, and you can\u{2019}t restore anything from it."
    );
    assert_eq!(
        delete::one_says(&preview, Some("Studio")),
        "This is the last restore point of Studio. Once it\u{2019}s deleted, nothing of Studio is left in your backups, and you can\u{2019}t restore anything from it."
    );
    let now = AT + 40 * DAY;
    let before = Span::FIRST.before(now);
    let said = |plan: &Plan| delete::older(plan, None, before, now, UTC).lines;
    assert_eq!(
        said(&preview)[1],
        "This is the last restore point of that computer. Nothing of that computer is left in your backups afterwards."
    );
    preview.delete.push(preview.delete[0].clone());
    let two = said(&preview);
    assert_eq!(two.len(), 2);
    assert_eq!(
        two[1],
        "These are the last restore points of that computer. Nothing of that computer is left in your backups afterwards."
    );
}

#[test]
fn backup_the_older_box_counts_what_goes_what_stays_and_what_remains() {
    let now = AT + HOUR;
    let before = Span::FIRST.before(now);
    assert_eq!(Span::FIRST, Span::Month);
    assert_eq!(before, now - 30 * DAY);
    assert_eq!(
        Span::ALL.map(Span::words),
        ["1 week", "1 month", "3 months"]
    );
    let said = delete::older(&plan("delete-preview"), None, before, now, UTC);
    assert_eq!(
        said.lines,
        [
            "Deletes 1 restore point from before 16 Dec 2026. Frees up to 12 KB once the nightly cleanup runs.",
            "1 of them stays: the newest restore point can\u{2019}t be deleted.",
        ]
    );
    assert_eq!(said.button.as_deref(), Some("Delete 1 restore point"));
    let many: Plan = body(
        br#"{"delete":[{"generation":1},{"generation":2},{"generation":3}],
             "keep":[{"generation":4,"reason":"in_use"},{"generation":5,"reason":"holds_last_copy"},
                     {"generation":6,"reason":"holds_last_copy"}],
             "remaining":12}"#,
        "deletion",
    )
    .unwrap();
    let said = delete::older(&many, None, before, now, UTC);
    assert_eq!(
        said.lines,
        [
            // A size engram didn't give isn't guessed.
            "Deletes 3 restore points from before 16 Dec 2026.",
            // The most common reason speaks for all of them.
            "3 of them stay: it holds the only copy of some files.",
            "12 more are older than these. Delete again to remove them.",
        ]
    );
    assert_eq!(said.button.as_deref(), Some("Delete 3 restore points"));
    let nothing = delete::older(&plan("delete-no-matches"), None, before, now, UTC);
    assert_eq!(
        nothing.lines,
        ["No restore point is older than 16 Dec 2026."]
    );
    assert_eq!(nothing.button, None);
}

#[test]
fn backup_the_box_for_all_says_what_is_left_and_when_deleting_again_helps() {
    let said = |plan: &Plan| delete::all(plan, Some("Attic laptop"));
    let all_plan = plan("delete-preview-removed-computer-everything");
    let held_plan = plan("delete-preview-removed-computer-keeps-last-copy");
    assert_eq!(
        delete::all_title(Some("Attic laptop")),
        "Delete all restore points of Attic laptop?"
    );
    // Everything it left goes.
    let all = said(&all_plan);
    assert_eq!(
        all.lines,
        [
            "Deletes 2 restore points, all that are left of Attic laptop.",
            "Nothing of Attic laptop is left in your backups afterwards.",
        ]
    );
    assert_eq!(all.button.as_deref(), Some("Delete 2 restore points"));
    let held = said(&held_plan);
    assert_eq!(
        held.lines,
        ["No restore point of Attic laptop can be deleted: it holds the only copy of some files."]
    );
    assert!(held.button.is_none());
    // The following previews vary the recorded delete, keep and remaining
    // members to cover multiple batches and a point in use.
    let gone = |n: usize| vec![all_plan.delete[0].clone(); n];
    let last = held_plan.keep[0].clone();
    let mut busy = last.clone();
    busy.reason = "in_use".into();
    let changed = |delete, keep, remaining| Plan {
        delete,
        keep,
        remaining: Some(remaining),
        removes_last: false,
        ..all_plan.clone()
    };
    // More than one deletion takes.
    let more = said(&changed(gone(256), vec![], 44));
    assert_eq!(
        more.lines,
        [
            "Deletes 256 restore points of Attic laptop.",
            "44 more are left. Delete again to remove them.",
        ]
    );
    // The last copies stand among those kept, and not in `remaining`.
    let copies = said(&changed(gone(256), vec![last.clone(), last.clone()], 0));
    assert_eq!(
        copies.lines,
        [
            "Deletes 256 restore points of Attic laptop.",
            "2 more are left. Delete again to remove them.",
        ]
    );
    let both = said(&changed(gone(256), vec![last.clone()], 44));
    assert_eq!(
        both.lines[1..],
        ["45 more are left. Delete again to remove them."]
    );
    // While one is being read, the last copies wait for that.
    let waits = said(&changed(
        gone(13),
        vec![last.clone(), last.clone(), busy.clone()],
        0,
    ));
    assert_eq!(
        waits.lines,
        [
            "Deletes 13 restore points of Attic laptop.",
            "3 of them stay: a restore or export is using it.",
        ]
    );
    // Those that `remaining` counts don't wait: the next deletion takes them.
    let more = said(&changed(gone(256), vec![last.clone(), busy.clone()], 1));
    assert_eq!(
        more.lines[1..],
        [
            "2 of them stay: a restore or export is using it.",
            "1 more is left. Delete again to remove it.",
        ]
    );
    // Nothing can go now, or nothing is left.
    let none = said(&changed(vec![], vec![last.clone(), last, busy], 0));
    assert_eq!(
        none.lines,
        ["No restore point of Attic laptop can be deleted: a restore or export is using it."]
    );
    assert_eq!(none.button, None);
    let empty = said(&changed(vec![], vec![], 0));
    assert_eq!(empty.lines, ["No restore point of Attic laptop is left."]);
}

/// Only what is left of a computer that was removed goes together: the last
/// copies of one in the account stay, and it says no more than that.
#[test]
fn backup_a_held_point_of_a_removed_computer_says_what_it_goes_with() {
    let mut point = points("restore-points-removed-computer-last-copies").remove(0);
    let Deletable::Blocked(why) = delete::deletable(&point) else {
        panic!("engram says why it stays")
    };
    let short = "It holds the only copy of some files.";
    assert_eq!(delete::blocked(&point, why, None), short);
    let mut computer: crate::wire::backup::Computer = serde_json::from_value(json!({
        "computer": point.computer, "thisComputer": false, "machine": null,
        "removed": true, "name": "Attic laptop",
    }))
    .unwrap();
    assert_eq!(
        delete::blocked(&point, why, Some(&computer)),
        format!("{short} It goes only together with all others of Attic laptop.")
    );
    computer.name = None;
    assert_eq!(
        delete::blocked(&point, why, Some(&computer)),
        format!("{short} It goes only together with all others of that computer.")
    );
    // Another reason is no matter of going together.
    point.deletable_reason = Some("in_use".into());
    let why = delete::blocker("in_use").unwrap();
    assert_eq!(delete::blocked(&point, why, Some(&computer)), why);
}

#[test]
fn backup_a_refused_deletion_says_why_and_a_changed_view_is_read_again() {
    assert_eq!(
        delete::failure(&Failure::Refused(Refusal {
            code: "operator_declined".into(),
            message: String::new(),
            detail: None,
        })),
        (
            "Nothing was deleted. Verifying it\u{2019}s you didn\u{2019}t complete.".into(),
            false
        )
    );
    for name in [
        "delete-changed",
        "delete-newest",
        "delete-in-use",
        "delete-last-copy",
        "delete-already-removing",
    ] {
        assert_eq!(
            delete::failure(&refused(name)),
            ("The restore points changed. Check again.".into(), true),
            "{name}"
        );
    }
    let (words, changed) = delete::failure(&refused("delete-unsupported-computers"));
    assert_eq!(words, delete::UNSUPPORTED);
    assert!(!changed);
    let (words, changed) = delete::failure(&Failure::Unanswered {
        maybe_sent: true,
        words: "Backup and Restore didn\u{2019}t answer.".into(),
    });
    assert!(words.contains("won\u{2019}t happen twice"), "{words}");
    assert!(!changed);
    assert!(delete::nothing_deleted(&plan("delete-no-matches")));
    assert!(!delete::nothing_deleted(&plan("delete-committed")));
}

#[test]
fn backup_only_this_computers_points_export_into_a_new_dated_folder() {
    let point = &points("restore-points")[0];
    assert!(export::offered(point));
    let mut other = point.clone();
    other.this_computer = false;
    assert!(!export::offered(&other));
    let removing = &points("restore-points-after-deletion")[0];
    assert!(!export::offered(removing));
    assert_eq!(
        export::title(point, AT + HOUR, UTC),
        "Export the restore point from today at 08:00?"
    );
    assert_eq!(
        export::default_folder("Example computer", AT, UTC),
        std::path::Path::new("Exports").join("Example computer 2027-01-15 08.00")
    );
    // A separator in a computer's name would make another folder.
    assert_eq!(
        export::folder_name("mac/garden: 2", AT, UTC),
        "mac-garden- 2 2027-01-15 08.00"
    );
}

#[test]
fn backup_the_limit_is_typed_in_gb_and_a_limit_below_what_is_stored_is_refused() {
    assert_eq!(limit::field_words(Some(1_000_000_000)), "1");
    assert_eq!(limit::field_words(Some(2_500_000_000)), "2.5");
    assert_eq!(limit::field_words(None), "");
    let (set, used) = (Some(1_000_000_000), Some(12_615));
    assert_eq!(
        limit::typed("5", set, used, None),
        limit::Typed::Set(5_000_000_000)
    );
    for words in [" 0.5 ", " 0,5 ", "0,500"] {
        assert_eq!(
            limit::typed(words, set, used, None),
            limit::Typed::Set(500_000_000)
        );
    }
    assert_eq!(limit::typed("1", set, used, None), limit::Typed::Unchanged);
    // The field shows three decimals. Saved as it opened, it moves no limit
    // that has more, and a nearby one is still a new limit.
    let odd = Some(2_500_400_123);
    assert_eq!(limit::field_words(odd), "2.5");
    for words in ["2.5", "2.50"] {
        assert_eq!(
            limit::typed(words, odd, used, None),
            limit::Typed::Unchanged
        );
    }
    assert_eq!(
        limit::typed("2.501", odd, used, None),
        limit::Typed::Set(2_501_000_000)
    );
    assert_eq!(
        limit::typed("0", set, used, None),
        limit::Typed::Refused(
            "You already store 13 KB, so the limit can\u{2019}t be lower than that.".into()
        )
    );
    for words in ["", "five", "-1", "1e3", "1.2.3", "1,5.2"] {
        assert_eq!(
            limit::typed(words, set, used, None),
            limit::Typed::Refused(limit::NOT_A_NUMBER.into()),
            "{words:?}"
        );
    }
    assert!(limit::lowers(500_000_000, set));
    assert!(!limit::lowers(5_000_000_000, set));
    assert!(!limit::lowers(5, None));
    // engram's refusal names what is stored, which comes before the
    // place's own figure.
    let below = refused("quota-below-used");
    assert_eq!(
        limit::failure(&below, used),
        "You already store 25 KB, so the limit can\u{2019}t be lower than that."
    );
    assert_eq!(
        limit::failure(
            &Failure::Refused(Refusal {
                code: "operator_declined".into(),
                message: String::new(),
                detail: None,
            }),
            used
        ),
        "Verifying it\u{2019}s you didn\u{2019}t complete, so the limit wasn\u{2019}t changed."
    );
}

#[test]
fn backup_account_maximum_preserves_an_old_limit_but_refuses_a_new_one_above_it() {
    let maximum = Some(100_000_000_000);
    let old = Some(140_000_000_000);
    assert_eq!(limit::field_words(old), "140");
    assert_eq!(
        limit::typed("140", old, None, maximum),
        limit::Typed::Unchanged
    );
    assert_eq!(
        limit::typed("100", old, None, maximum),
        limit::Typed::Set(100_000_000_000)
    );
    assert_eq!(
        limit::typed("145", old, None, maximum),
        limit::Typed::Refused("At most 100 GB for one account.".into())
    );
    assert_eq!(
        limit::typed("130", old, None, maximum),
        limit::Typed::Refused("At most 100 GB for one account.".into())
    );
    assert_eq!(
        limit::typed("145", old, None, None),
        limit::Typed::Set(145_000_000_000)
    );
}

#[test]
fn backup_account_maximum_shows_the_recorded_refusal_but_not_raw_gateway_text() {
    let all: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/engram-account-limit-1230-pretag/samples.json"
    ))
    .unwrap();
    let reply = &all["/samples/quota-above-account-limit"]["reply"];
    let mut refusal: Refusal = serde_json::from_value(reply.clone()).unwrap();
    assert_eq!(
        limit::failure(&Failure::Refused(refusal.clone()), None),
        reply["message"].as_str().unwrap(),
    );
    refusal.code = "gateway_refused".into();
    refusal.message = "raw gateway reply: quota_above_account_limit".into();
    assert_eq!(
        limit::failure(&Failure::Refused(refusal), None),
        "Something went wrong in Backup and Restore, so the limit wasn’t changed."
    );
}
