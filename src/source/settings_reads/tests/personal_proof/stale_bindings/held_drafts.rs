//! What becomes of a draft of the person's own settings for one project when
//! the proof of that project goes. It can go for a while: the project
//! registry can't be read, the settings watch stops, or the connection
//! drops. The draft then waits, and only Discard acts on it. It can go for
//! good: the registry drops the project or places it in another workspace,
//! or the watch does. The draft is then stranded, and Discard is all that is
//! left to it, even if the project comes back. An approval already sent is
//! settled first in every case. The settings' declaration can also stop or
//! start keeping the setting by project, which ends the edit and never moves
//! it to another draft.

use super::*;
use editing::complete_add::{Add, Place, Refused};
use editing::latch::Opening;

/// The workspace and name project A's draft is made under.
const LABEL: &str = "Studio / Atlas Web";

/// How the proof of a project goes for a while.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Loss {
    Listing,
    Watch,
    Connection,
}

impl Loss {
    pub(super) const ALL: [Self; 3] = [Self::Listing, Self::Watch, Self::Connection];

    pub(super) fn begin(self, data: &mut Data) {
        match self {
            Self::Listing => take_registry(data, None),
            Self::Watch => stop_watch(data),
            Self::Connection => connection_changed(data, &ConnectionState::Dropped),
        }
        assert!(proof(data, A).is_none(), "{self:?} loses the proof");
    }

    /// The proof returns just as it was: the same projects, and the
    /// person's file at the same generation holding `file`.
    pub(super) fn end(self, driver: &mut Driver, data: &mut Data, file: &Value) {
        match self {
            Self::Listing => take_registry(data, Some(both())),
            Self::Watch => live(data),
            Self::Connection => {
                connection_changed(data, &ConnectionState::Restored { epoch: 9 });
                live(data);
            }
        }
        answer_reads(driver, data, A, 1, file);
        assert!(proof(data, A).is_some(), "{self:?} is over");
    }
}

/// The draft that claims project `id`'s page, whose Review and Discard its
/// foot offers.
pub(super) fn claim(data: &Data, id: &str) -> Option<DraftKey> {
    Driver::level_review(data).page_claim(&data.settings, &project_key(id))
}

/// The edits every draft holds, by draft, as [`edits`] gives them.
type Held = BTreeMap<DraftKey, Vec<alfonso_core::wire::settings::Edit>>;

/// Project A's draft waits: it keeps `held`, the name it was made under and
/// its claim of the project's page.
#[track_caller]
fn assert_waits(data: &Data, held: &Held) {
    let draft = &data.settings.drafts[&key(A)];
    assert!(!draft.personal_stranded());
    assert_eq!(draft.personal_label(), Some(LABEL));
    assert_eq!(edits(data), *held);
    assert_eq!(claim(data, A), Some(key(A)));
}

/// Project A's draft can only be discarded: it keeps `held` and its last
/// verified name, and claims no page.
#[track_caller]
fn assert_stranded(data: &Data, held: &Held) {
    let draft = &data.settings.drafts[&key(A)];
    assert!(draft.personal_stranded());
    assert_eq!(draft.personal_label(), Some(LABEL));
    assert_eq!(edits(data), *held);
    assert_ne!(claim(data, A), Some(key(A)));
    assert!(proof(data, A).is_none());
}

/// Why Review of `key`'s draft can't begin now, if it can't.
pub(super) fn waiting(data: &Data, key: &DraftKey) -> Option<review::Waiting> {
    Driver::level_review(data)
        .available(&data.settings, Driver::level_reads(data), key, HERE)
        .err()
}

/// A press, on project `id`'s page as drawn now, of the project file's own
/// setting there.
pub(super) fn edit_project_file(data: &mut Data, id: &str) -> Option<bool> {
    let page = display(HERE, id, false);
    let press = page_press(data, &page, &project_key(id));
    page_edit(data, &page, &press, |forms| {
        forms.stage("/limit", EditAction::Set(json!(7)))
    })
}

#[test]
fn a_draft_held_through_a_loss_keeps_its_name_and_its_claim_of_the_page() {
    for loss in Loss::ALL {
        let (mut driver, mut data) = showing(A);
        turn_on(&mut data, A);
        let held = edits(&data);
        loss.begin(&mut data);
        for _ in 0..3 {
            assert_waits(&data, &held);
            assert_eq!(edit_project_file(&mut data, A), None, "{loss:?}");
            assert_eq!(
                waiting(&data, &project_key(A)),
                Some(review::Waiting::Busy),
                "{loss:?}: the project file's draft waits for this one"
            );
            polled(&mut driver, &mut data, A);
        }
    }
}

/// The registry can answer before the watch is back. A new name it gives
/// then is not proven yet, so the draft keeps the one it has until both are.
#[test]
fn a_name_read_during_a_loss_reaches_the_draft_only_with_the_proof() {
    let (_, mut data) = showing(A);
    turn_on(&mut data, A);
    let held = edits(&data);
    Loss::Watch.begin(&mut data);
    let renamed = || listing(&[(A, "Atlas Site", "W"), (B, "Atlas Web", "W")]);
    take_registry(&mut data, Some(renamed()));
    assert_waits(&data, &held);
    take_watch(&mut data, WatchEvent::Resync(snapshot(&[])));
    let draft = &data.settings.drafts[&key(A)];
    assert_eq!(draft.personal_label(), Some("Studio / Atlas Site"));
    assert_eq!(edits(&data), held);
    assert_eq!(claim(&data, A), Some(key(A)));
}

/// The list each project's entry holds in [`showing_lists`].
pub(super) fn branches(id: &str) -> String {
    format!("/maintenance/{id}/branches")
}

/// [`showing`], with a list beside the switch in each project's entry.
pub(super) fn showing_lists(id: &str) -> (Driver, Data) {
    let (mut driver, mut data) = showing(id);
    let mut raw = data.settings.schemas[MODULE].as_ref().unwrap().raw.clone();
    raw.pointer_mut(MEMBERS).unwrap()["branches"] = json!({
        "type": "array", "default": [], "x-ck-apply": "live", "x-ck-layers": ["user"],
        "items": {"type": "string", "x-ck-apply": "live", "x-ck-layers": ["user"]}
    });
    take_schema(
        &mut data,
        MODULE.into(),
        Ok(declared(MODULE, "lists", &raw)),
    );
    answer_reads(&mut driver, &mut data, id, 1, &both_off());
    (driver, data)
}

/// An Add sheet opened on project A's list, with the page it was drawn on.
pub(super) struct Sheet {
    opening: Opening,
    press: review::PagePress,
}

pub(super) fn open_sheet(data: &mut Data) -> Sheet {
    let round = Driver::level_review(data).round(&key(A));
    let list = branches(A);
    let opening = data
        .settings
        .open_add(round, &key(A), &list, Place::List(&list))
        .expect("the list takes an item");
    Sheet {
        opening,
        press: page_press(data, &display(HERE, A, false), &key(A)),
    }
}

/// Add pressed in `sheet`, as the window checks it: the sheet's own setting
/// first, then the page it was opened on.
pub(super) fn add(data: &mut Data, sheet: &Sheet) -> Option<Result<String, Refused>> {
    let round = Driver::level_review(data).round(&key(A));
    if !data.settings.add_holds(&sheet.opening, round) {
        return None;
    }
    let list = branches(A);
    page_edit(data, &display(HERE, A, false), &sheet.press, |forms| {
        forms.complete_add(Add::Item {
            list: &list,
            value: Some(json!("stable")),
        })
    })
}

/// While the proof is lost, a control, an Add sheet, Review and Apply all do
/// nothing, whether they were drawn before the loss or during it. Nor do
/// they once the proof is back; each acts again from a press made then.
#[test]
fn nothing_edits_adds_reviews_or_applies_until_the_proof_is_back_and_a_new_press() {
    for loss in Loss::ALL {
        let (mut driver, mut data) = showing_lists(A);
        let before = draw_review(&mut driver, &mut data, A);
        let sheet_before = open_sheet(&mut data);
        let held = edits(&data);
        loss.begin(&mut data);
        let during = draw(&data, A);
        let sheet_during = open_sheet(&mut data);
        for (drawn, sheet, when) in [
            (&before, &sheet_before, "before"),
            (&during, &sheet_during, "during"),
        ] {
            let binding = format!("a page drawn {when} {loss:?} was lost");
            press_stale(&mut driver, &mut data, drawn, &binding);
            assert_eq!(add(&mut data, sheet), None, "{binding}");
        }
        review_refused(&mut driver, &mut data, A);
        assert_waits(&data, &held);

        loss.end(&mut driver, &mut data, &both_off());
        for (drawn, sheet, when) in [
            (&before, &sheet_before, "before"),
            (&during, &sheet_during, "during"),
        ] {
            let binding = format!("a page drawn {when} {loss:?} was lost, now it is back");
            press_stale(&mut driver, &mut data, drawn, &binding);
            assert_eq!(add(&mut data, sheet), None, "{binding}");
            assert!(!review_press_holds(&data, drawn), "{binding}");
        }
        assert_waits(&data, &held);

        let sheet = open_sheet(&mut data);
        assert_eq!(
            add(&mut data, &sheet),
            Some(Ok(format!("{}/0", branches(A)))),
            "{loss:?}: a sheet opened now adds"
        );
        let now = draw(&data, A);
        assert_eq!(
            page_edit(&mut data, &now.display, &now.control, |forms| {
                forms.revert(&branches(A));
            }),
            Some(()),
            "{loss:?}: a control drawn now edits"
        );
        assert_eq!(edits(&data), held);
        let old = &before.apply.unwrap().0;
        fresh_review_applies(&mut driver, &mut data, A, 1, old);
    }
}

/// Discard pressed during a loss ends the draft in this app alone: it asks
/// the daemon for nothing, then or later, and gives the page back.
#[test]
fn discard_during_a_loss_ends_the_draft_and_sends_nothing() {
    for loss in Loss::ALL {
        let (mut driver, mut data) = showing(A);
        let drawn = draw_review(&mut driver, &mut data, A);
        loss.begin(&mut data);
        polled(&mut driver, &mut data, A);
        let press = discard_press(&data, &key(A));
        assert!(discard(&mut data, &press), "{loss:?}");
        assert!(calls(&mut driver).is_empty(), "{loss:?}");
        assert!(data.settings.drafts.is_empty());
        assert_eq!(claim(&data, A), None);
        assert!(!discard(&mut data, &press), "{loss:?}: it is gone");
        press_stale(&mut driver, &mut data, &drawn, "a draft since discarded");
        loss.end(&mut driver, &mut data, &both_off());
        press_stale(&mut driver, &mut data, &drawn, "a draft since discarded");
        assert!(data.settings.drafts.is_empty(), "{loss:?}");
        assert_eq!(edit_project_file(&mut data, A), Some(true), "{loss:?}");
    }
}

/// Undoes project A's edit and makes the very same one again, through the
/// page as drawn now.
fn edit_again(data: &mut Data) {
    let now = draw(data, A);
    assert_eq!(
        page_edit(data, &now.display, &now.control, |forms| forms
            .revert(&path(A))),
        Some(())
    );
    turn_on(data, A);
}

/// Discard drawn over one revision of the draft leaves a later one, though
/// both hold the same edit: one made before the loss, one made after it, and
/// a new draft begun once that revision was discarded.
#[test]
fn a_stale_discard_leaves_a_newer_revision() {
    for loss in Loss::ALL {
        let (mut driver, mut data) = showing(A);
        turn_on(&mut data, A);
        let held = edits(&data);
        let first = discard_press(&data, &key(A));
        edit_again(&mut data);
        loss.begin(&mut data);
        assert!(!discard(&mut data, &first), "{loss:?}");
        assert_waits(&data, &held);

        let second = discard_press(&data, &key(A));
        loss.end(&mut driver, &mut data, &both_off());
        edit_again(&mut data);
        loss.begin(&mut data);
        assert!(!discard(&mut data, &second), "{loss:?}");
        assert_waits(&data, &held);

        let third = discard_press(&data, &key(A));
        assert!(discard(&mut data, &third), "{loss:?}: the draft as it is");
        loss.end(&mut driver, &mut data, &both_off());
        turn_on(&mut data, A);
        loss.begin(&mut data);
        for old in [&first, &second, &third] {
            assert!(!discard(&mut data, old), "{loss:?}");
        }
        assert_waits(&data, &held);
    }
}

/// Discard drawn for project A's draft never takes that of another project
/// named just the same, whether A has gone or its own draft has ended.
#[test]
fn a_stale_discard_leaves_a_draft_of_the_same_name_elsewhere() {
    let (_, mut data) = showing(A);
    turn_on(&mut data, A);
    let old = discard_press(&data, &key(A));
    take_registry(&mut data, Some(listing(&[(B, "Atlas Web", "W")])));
    turn_on(&mut data, B);
    let other = data.settings.drafts[&key(B)].clone();
    assert_eq!(other.personal_label(), Some(LABEL), "both have one name");
    let held = edits(&data);
    assert!(!discard(&mut data, &old), "drawn before project A went");
    assert_eq!(edits(&data), held);

    take_registry(&mut data, None);
    let now = discard_press(&data, &key(A));
    assert!(discard(&mut data, &now));
    for press in [&old, &now] {
        assert!(!discard(&mut data, press));
    }
    assert_eq!(
        data.settings.drafts.iter().collect::<Vec<_>>(),
        [(&key(B), &other)]
    );
}

/// Recovery alone keeps the draft as it was, and neither plans nor applies
/// anything. A new press of Review then plans exactly that edit.
#[test]
fn recovery_without_a_discard_keeps_the_draft() {
    for loss in Loss::ALL {
        let (mut driver, mut data) = showing(A);
        let drawn = draw_review(&mut driver, &mut data, A);
        let held = edits(&data);
        loss.begin(&mut data);
        polled(&mut driver, &mut data, A);
        loss.end(&mut driver, &mut data, &both_off());
        for _ in 0..3 {
            let sent = polled(&mut driver, &mut data, A);
            assert!(sent.acts.is_empty(), "{loss:?}: {:?}", sent.acts);
        }
        assert_waits(&data, &held);
        assert!(Driver::level_review(&data).unsent().is_none(), "{loss:?}");
        let old = &drawn.apply.unwrap().0;
        fresh_review_applies(&mut driver, &mut data, A, 1, old);
    }
}

/// How the daemon answers an approval, beside applying it.
fn refused() -> review::ApplyAnswer {
    review::ApplyAnswer::Refused("not saved".into())
}

/// Discard of project A's draft is refused now, and changes nothing.
#[track_caller]
fn discard_refused(data: &mut Data) {
    let held = edits(data);
    let press = discard_press(data, &key(A));
    assert!(!Driver::level_review(data).can_discard(&key(A), HERE));
    assert!(!discard(data, &press));
    assert_eq!(edits(data), held);
}

/// Discard of project A's draft is taken now, while its proof is still
/// lost.
#[track_caller]
fn discard_taken(driver: &mut Driver, data: &mut Data) {
    assert!(proof(data, A).is_none());
    let press = discard_press(data, &key(A));
    calls(driver);
    assert!(discard(data, &press));
    assert!(calls(driver).is_empty());
    assert!(data.settings.drafts.is_empty());
    assert_eq!(claim(data, A), None);
}

/// Discard waits while an approval sent before the loss is out. Once it is
/// answered, a draft that was not saved is still there to discard.
#[test]
fn discard_waits_for_the_answer_to_an_apply_sent_before_a_loss() {
    for loss in [Loss::Listing, Loss::Watch] {
        for answer in [refused(), review::ApplyAnswer::Applied] {
            let saves = matches!(answer, review::ApplyAnswer::Applied);
            let (mut driver, mut data) = showing(A);
            let id = dispatch_apply(&mut driver, &mut data, A);
            let held = edits(&data);
            loss.begin(&mut data);
            discard_refused(&mut data);
            assert!(polled(&mut driver, &mut data, A).acts.is_empty());
            discard_refused(&mut data);
            assert_waits(&data, &held);
            take_level_apply(&mut data, &id, answer);
            if saves {
                assert!(data.settings.drafts.is_empty());
                assert_eq!(claim(&data, A), None);
            } else {
                assert_waits(&data, &held);
                discard_taken(&mut driver, &mut data);
            }
        }
    }
}

/// Discard waits while nobody knows what became of an approval: until the
/// person's file, asked for after the answer was lost, has been read.
#[test]
fn discard_waits_until_an_unknown_answer_is_settled_by_a_read() {
    for loss in Loss::ALL {
        let (mut driver, mut data) = showing(A);
        let id = dispatch_apply(&mut driver, &mut data, A);
        let held = edits(&data);
        data.settings_reads.levels.due.insert(key(A));
        let early = polled(&mut driver, &mut data, A);
        assert_eq!(early.read_again(), BTreeSet::from([key(A)]));
        loss.begin(&mut data);
        take_level_apply(&mut data, &id, review::ApplyAnswer::Lost);
        assert!(Driver::level_review(&data).locked(&key(A)));
        discard_refused(&mut data);
        if loss == Loss::Connection {
            assert!(polled(&mut driver, &mut data, A).reads.is_empty());
            discard_refused(&mut data);
            connection_changed(&mut data, &ConnectionState::Restored { epoch: 9 });
        }
        let sent = polled(&mut driver, &mut data, A);
        assert!(sent.acts.is_empty(), "{loss:?}: {:?}", sent.acts);
        assert!(sent.read_again().contains(&key(A)), "{loss:?}");
        answer_all(&mut data, &early, 1, &both_off());
        discard_refused(&mut data);
        assert_waits(&data, &held);
        answer_all(&mut data, &sent, 1, &both_off());
        assert!(!Driver::level_review(&data).locked(&key(A)), "{loss:?}");
        assert_waits(&data, &held);
        discard_taken(&mut driver, &mut data);
    }
}

/// Discard waits for the read the daemon asks for when it finds the file
/// changed, first as it makes the plan and then as it applies it. A read
/// that fails doesn't count.
#[test]
fn discard_waits_for_a_required_read_again() {
    for loss in Loss::ALL {
        for at_apply in [false, true] {
            let (mut driver, mut data) = showing(A);
            if at_apply {
                let id = dispatch_apply(&mut driver, &mut data, A);
                take_level_apply(&mut data, &id, review::ApplyAnswer::BaseChanged);
            } else {
                turn_on(&mut data, A);
                let plan = review(&mut driver, &mut data, A);
                take_level_plan(&mut data, &plan, review::PlanAnswer::BaseChanged);
            }
            let held = edits(&data);
            loss.begin(&mut data);
            discard_refused(&mut data);
            if loss == Loss::Connection {
                connection_changed(&mut data, &ConnectionState::Restored { epoch: 9 });
            }
            let sent = polled(&mut driver, &mut data, A);
            assert!(sent.acts.is_empty(), "{loss:?}: {:?}", sent.acts);
            for read in &sent.reads {
                take_shows(&mut data, read, None, None);
            }
            discard_refused(&mut data);
            data.settings_reads.levels.due.insert(key(A));
            let sent = polled(&mut driver, &mut data, A);
            assert!(sent.read_again().contains(&key(A)), "{loss:?}");
            assert_waits(&data, &held);
            answer_all(&mut data, &sent, 1, &both_off());
            assert_waits(&data, &held);
            discard_taken(&mut driver, &mut data);
        }
    }
}

/// How a project goes for good.
#[derive(Clone, Copy, Debug)]
enum Gone {
    Removed,
    Moved,
    Contradicted,
}

impl Gone {
    const ALL: [Self; 3] = [Self::Removed, Self::Moved, Self::Contradicted];

    /// Project A goes; project B stays as it was.
    fn begin(self, data: &mut Data) {
        match self {
            Self::Removed | Self::Moved => take_registry(data, Some(self.listing())),
            Self::Contradicted => take_watch(data, self.snapshot()),
        }
    }

    /// What the registry lists once project A has gone.
    fn listing(self) -> Listing {
        match self {
            Self::Removed => listing(&[(B, "Atlas Web", "W")]),
            Self::Moved => listing(&[(A, "Atlas Web", "X"), (B, "Atlas Web", "W")]),
            Self::Contradicted => both(),
        }
    }

    /// What the settings watch lists once project A has gone.
    fn snapshot(self) -> WatchEvent {
        WatchEvent::Resync(match self {
            Self::Removed | Self::Moved => snapshot(&[]),
            Self::Contradicted => snapshot(&[(A, "X")]),
        })
    }
}

/// The registry and the watch agree that project `id` is Atlas Web in
/// Studio, as project A was, and everything is read again.
fn come_back(driver: &mut Driver, data: &mut Data, id: &str, file: &Value) {
    take_watch(data, WatchEvent::Resync(snapshot(&[])));
    take_registry(
        data,
        Some(listing(&[(id, "Atlas Web", "W"), (B, "Atlas Web", "W")])),
    );
    answer_reads(driver, data, id, 1, file);
}

/// Presses what `drawn` offers, as [`press_stale`] does, and answers the
/// settings read again. Returns the plans given back.
#[track_caller]
fn press_and_read(
    driver: &mut Driver,
    data: &mut Data,
    drawn: &Drawn,
    binding: &str,
) -> Vec<String> {
    let sent = press_stale(driver, data, drawn, binding);
    answer_all(data, &sent, 1, &both_off());
    sent.given_back
}

/// The watch places project B in another workspace than the registry does,
/// while its draft is under review. That strands B's draft alone: project
/// A's own review goes on and is applied while the two still disagree. B's
/// draft stays stranded once they agree again, until it is discarded and a
/// new edit is made.
#[test]
fn a_clash_about_one_project_strands_its_draft_alone_and_for_good() {
    let (mut driver, mut data) = showing(B);
    answer_reads(&mut driver, &mut data, A, 1, &both_off());
    turn_on(&mut data, A);
    let drawn = draw_review(&mut driver, &mut data, B);
    take_watch(&mut data, WatchEvent::Resync(snapshot(&[(B, "X")])));
    assert!(Driver::level_review(&data).unsent().is_none());
    let clash = "a project the watch places elsewhere";
    let given_back = press_and_read(&mut driver, &mut data, &drawn, clash);
    assert_eq!(given_back, ["sha256:personal"]);
    review_refused(&mut driver, &mut data, B);
    assert!(data.settings.drafts[&key(B)].personal_stranded());

    let held = edits(&data)[&key(B)].clone();
    let plan = review(&mut driver, &mut data, A);
    let operation = open_card(&mut data, &plan, A);
    assert!(approve(&mut driver, &mut data, &plan, &operation));
    calls(&mut driver);
    let sent = data.settings_reads.levels.applying.clone().unwrap();
    take_level_apply(&mut data, &sent, review::ApplyAnswer::Applied);
    let file = saved(&[(A, true), (B, false)]);
    answer_reads(&mut driver, &mut data, B, 1, &file);
    assert_eq!(edits(&data), BTreeMap::from([(key(B), held)]));

    take_watch(&mut data, WatchEvent::Resync(snapshot(&[])));
    answer_reads(&mut driver, &mut data, B, 1, &file);
    press_and_read(&mut driver, &mut data, &drawn, "a clash since cleared");
    review_refused(&mut driver, &mut data, B);
    assert!(data.settings.drafts[&key(B)].personal_stranded());
    assert!(proof(&data, B).is_none());

    let press = discard_press(&data, &key(B));
    assert!(discard(&mut data, &press));
    review_refused(&mut driver, &mut data, B);
    turn_on(&mut data, B);
    let old = &drawn.apply.unwrap().0;
    fresh_review_applies(&mut driver, &mut data, B, 1, old);
}

/// How far project A's review had come when the project went.
#[derive(Clone, Copy, Debug)]
enum Reviewed {
    Not,
    Planning,
    Open,
}

/// Project A goes, and then it, or another project of its name, stands where
/// it was. Its draft stays as it was left: no plan made before is shown or
/// applied, none is made again, and no draft of the returned project holds
/// its edits. Meanwhile project B's draft can still be reviewed and the
/// project file's settings on A's page still changed. Discard is what frees
/// project A's own settings.
#[track_caller]
fn a_draft_stays_stranded(gone: Gone, reviewed: Reviewed, back: &'static str) {
    let what = format!("{gone:?}, review {reviewed:?}, then {back}");
    let (mut driver, mut data) = showing(A);
    turn_on(&mut data, B);
    turn_on(&mut data, A);
    let held = edits(&data);
    let mut drawn = draw(&data, A);
    let plan = match reviewed {
        Reviewed::Not => None,
        Reviewed::Planning | Reviewed::Open => Some(review(&mut driver, &mut data, A)),
    };
    let mut expected = Vec::new();
    if matches!(reviewed, Reviewed::Open) {
        let plan = plan.clone().unwrap();
        let operation = open_card(&mut data, &plan, A);
        drawn.apply = Some((plan, operation));
        expected = vec!["sha256:personal"];
    }

    gone.begin(&mut data);
    assert!(Driver::level_review(&data).unsent().is_none(), "{what}");
    assert_stranded(&data, &held);
    let late = |data: &mut Data| {
        if matches!(reviewed, Reviewed::Planning) {
            let answer = review::PlanAnswer::Plan(plan_with(|_| ()));
            take_level_plan(data, plan.as_ref().unwrap(), answer);
            assert!(approval(data, &key(A)).is_none());
        }
    };
    late(&mut data);
    if matches!(reviewed, Reviewed::Planning) {
        expected = vec!["sha256:answered"];
    }
    let given_back = press_and_read(&mut driver, &mut data, &drawn, &what);
    assert_eq!(given_back, expected, "{what}");
    review_refused(&mut driver, &mut data, A);
    assert_stranded(&data, &held);

    come_back(&mut driver, &mut data, back, &both_off());
    late(&mut data);
    press_and_read(&mut driver, &mut data, &drawn, &what);
    let now = draw(&data, A);
    press_and_read(&mut driver, &mut data, &now, &format!("{what}, drawn now"));
    review_refused(&mut driver, &mut data, A);
    assert_stranded(&data, &held);

    assert!(!data.settings.drafts[&key(B)].personal_stranded());
    let other = review(&mut driver, &mut data, B);
    assert!(data.settings_reads.levels.review.cancel(&other));
    assert_eq!(edit_project_file(&mut data, A), Some(true), "{what}");
    assert_eq!(claim(&data, A), Some(project_key(A)), "{what}");
    driver.plan_level(None, &mut data, &project_key(A), HERE);
    let sent = Sent::of(calls(&mut driver));
    let [
        Request::LevelPlan {
            id, edits: asked, ..
        },
    ] = sent.acts.as_slice()
    else {
        panic!("{what}: one plan of the project file, not {:?}", sent.acts);
    };
    assert_eq!(
        serde_json::to_value(asked).unwrap(),
        json!([{"module_id": MODULE, "layer": "project", "project_id": A,
            "path": "/limit", "set": 7}])
    );
    assert!(data.settings_reads.levels.review.cancel(id));
    let press = discard_press(&data, &project_key(A));
    assert!(discard(&mut data, &press));

    if back != A {
        turn_on(&mut data, back);
        assert_eq!(
            edits(&data)[&key(back)],
            [key(back).edit(path(back), EditAction::Set(json!(true)))],
            "{what}: the newcomer's draft holds its own edit alone"
        );
    }
    assert_eq!(
        edits(&data)[&key(A)],
        held[&key(A)],
        "{what}: still held apart"
    );
    let press = discard_press(&data, &key(A));
    assert!(discard(&mut data, &press), "{what}");
    assert!(!data.settings.drafts.contains_key(&key(A)));
    assert_eq!(edits(&data)[&key(B)], held[&key(B)]);
    if back == A {
        turn_on(&mut data, A);
        let old = plan.unwrap_or(other);
        fresh_review_applies(&mut driver, &mut data, A, 1, &old);
    }
}

#[test]
fn a_draft_stays_stranded_when_its_project_comes_back() {
    for gone in Gone::ALL {
        for reviewed in [Reviewed::Not, Reviewed::Planning, Reviewed::Open] {
            a_draft_stays_stranded(gone, reviewed, A);
        }
    }
}

#[test]
fn a_draft_stays_stranded_when_another_project_takes_its_name() {
    for gone in Gone::ALL {
        for reviewed in [Reviewed::Not, Reviewed::Planning, Reviewed::Open] {
            a_draft_stays_stranded(gone, reviewed, NEWCOMER);
        }
    }
}

/// The approval of project A's draft is out, or its answer is unknown:
/// nothing is sent again, the draft can't be discarded or changed, and no
/// other draft can be reviewed.
#[track_caller]
fn assert_apply_out(driver: &mut Driver, data: &mut Data) {
    let held = edits(data);
    let now = draw(data, A);
    let sent = press_stale(driver, data, &now, "a page whose Apply is out");
    assert!(Driver::level_review(data).locked(&key(A)));
    discard_refused(data);
    for other in [key(B), project_key(A)] {
        assert_eq!(
            waiting(data, &other),
            Some(review::Waiting::Applying(key(A)))
        );
        driver.plan_level(None, data, &other, HERE);
    }
    assert!(calls(driver).is_empty());
    assert_eq!(edits(data), held);
    // Settings read again meanwhile are left unanswered, for the caller to
    // answer when it wants to.
    for read in sent.reads {
        data.settings_reads.levels.reading.remove(read.key());
        data.settings_reads.levels.due.insert(read.key().clone());
    }
}

/// Project A's own edit, approved and sent beside a draft of project B's,
/// and then the project goes before the daemon answers.
fn gone_while_applying(gone: Gone) -> (Driver, Data, review::ApplyId) {
    let (mut driver, mut data) = showing(A);
    turn_on(&mut data, B);
    let id = dispatch_apply(&mut driver, &mut data, A);
    gone.begin(&mut data);
    assert_apply_out(&mut driver, &mut data);
    (driver, data, id)
}

/// Nothing is locked any more: project B's draft can be reviewed, and
/// neither draft of project A's page is held by an approval.
#[track_caller]
fn assert_unlocked(driver: &mut Driver, data: &mut Data) {
    assert!(!Driver::level_review(data).locked(&key(A)));
    assert!(data.settings_reads.levels.applying.is_none());
    let other = review(driver, data, B);
    assert!(data.settings_reads.levels.review.cancel(&other));
    assert_eq!(edit_project_file(data, A), Some(true));
    let press = discard_press(data, &project_key(A));
    assert!(discard(data, &press));
}

/// The save the daemon confirms takes the draft with it, though its project
/// went meanwhile. Nothing of it is left to discard, and the project's own
/// settings can be changed as soon as it is back.
#[test]
fn a_save_confirmed_after_its_project_went_clears_its_edits() {
    for gone in Gone::ALL {
        let (mut driver, mut data, id) = gone_while_applying(gone);
        let press = discard_press(&data, &key(A));
        let other = edits(&data)[&key(B)].clone();
        take_level_apply(&mut data, &id, review::ApplyAnswer::Applied);
        assert_eq!(edits(&data), BTreeMap::from([(key(B), other)]), "{gone:?}");
        assert!(!discard(&mut data, &press));
        let file = saved(&[(A, true), (B, false)]);
        answer_reads(&mut driver, &mut data, A, 1, &file);
        assert_unlocked(&mut driver, &mut data);
        come_back(&mut driver, &mut data, A, &file);
        let now = draw(&data, A);
        assert_eq!(
            page_edit(&mut data, &now.display, &now.control, |forms| {
                forms.stage(&path(A), EditAction::Remove)
            }),
            Some(true),
            "{gone:?}"
        );
    }
}

/// The daemon refuses the approval, or finds the file changed under it, and
/// the project has gone meanwhile. The draft keeps its edit, for Discard
/// alone.
#[test]
fn an_apply_refused_after_its_project_went_leaves_its_edits_to_discard() {
    for gone in Gone::ALL {
        for answer in [refused(), review::ApplyAnswer::BaseChanged] {
            let must_read = matches!(answer, review::ApplyAnswer::BaseChanged);
            let (mut driver, mut data, id) = gone_while_applying(gone);
            let held = edits(&data);
            take_level_apply(&mut data, &id, answer);
            if must_read {
                discard_refused(&mut data);
            }
            answer_reads(&mut driver, &mut data, A, 1, &both_off());
            if must_read {
                // The watch closed for that read. It opens again, and lists
                // what it did before.
                take_watch(&mut data, gone.snapshot());
                take_registry(&mut data, Some(gone.listing()));
                answer_reads(&mut driver, &mut data, A, 1, &both_off());
            }
            assert_stranded(&data, &held);
            review_refused(&mut driver, &mut data, A);
            assert_unlocked(&mut driver, &mut data);
            come_back(&mut driver, &mut data, A, &both_off());
            assert_stranded(&data, &held);
            review_refused(&mut driver, &mut data, A);
            let press = discard_press(&data, &key(A));
            assert!(discard(&mut data, &press), "{gone:?}");
            turn_on(&mut data, A);
            review(&mut driver, &mut data, A);
        }
    }
}

/// The daemon's answer is lost, and the project has gone meanwhile. Only a
/// read begun after that settles it. The file it brings doesn't hold the
/// edit, so the draft keeps it, for Discard alone.
#[test]
fn a_lost_answer_after_its_project_went_is_settled_by_a_read_and_never_sent_again() {
    for gone in Gone::ALL {
        let (mut driver, mut data, id) = gone_while_applying(gone);
        let held = edits(&data);
        data.settings_reads.levels.due.insert(key(A));
        let early = polled(&mut driver, &mut data, A);
        assert!(early.read_again().contains(&key(A)));
        take_level_apply(&mut data, &id, review::ApplyAnswer::Lost);
        assert_apply_out(&mut driver, &mut data);
        answer_all(&mut data, &early, 1, &both_off());
        assert_apply_out(&mut driver, &mut data);
        let read_again = answer_reads(&mut driver, &mut data, A, 1, &both_off());
        assert!(read_again.contains(&key(A)), "{gone:?}");
        assert_stranded(&data, &held);
        review_refused(&mut driver, &mut data, A);
        assert_unlocked(&mut driver, &mut data);
        come_back(&mut driver, &mut data, A, &both_off());
        assert_stranded(&data, &held);
        review_refused(&mut driver, &mut data, A);
        let press = discard_press(&data, &key(A));
        assert!(discard(&mut data, &press), "{gone:?}");
        turn_on(&mut data, A);
        review(&mut driver, &mut data, A);
    }
}

/// The answer is lost and the project gone, as above, but the file read
/// after that holds the edit: it was saved. The draft ends, with nothing
/// left to discard. A read begun before the answer was lost, and one that
/// fails, end nothing.
#[test]
fn a_lost_answer_after_its_project_went_clears_the_edit_the_file_then_holds() {
    let file = saved(&[(A, true), (B, false)]);
    for gone in Gone::ALL {
        let (mut driver, mut data, id) = gone_while_applying(gone);
        let held = edits(&data);
        data.settings_reads.levels.due.insert(key(A));
        let early = polled(&mut driver, &mut data, A);
        take_level_apply(&mut data, &id, review::ApplyAnswer::Lost);
        answer_all(&mut data, &early, 1, &file);
        assert_apply_out(&mut driver, &mut data);
        let failed = polled(&mut driver, &mut data, A);
        assert!(failed.read_again().contains(&key(A)));
        for read in &failed.reads {
            if *read.key() == key(A) {
                take_shows(&mut data, read, None, None);
            } else {
                answer(&mut data, read, 1, &file);
            }
        }
        assert_apply_out(&mut driver, &mut data);
        assert_eq!(edits(&data), held, "{gone:?}");

        let press = discard_press(&data, &key(A));
        data.settings_reads.levels.due.insert(key(A));
        answer_reads(&mut driver, &mut data, A, 1, &file);
        assert_eq!(
            edits(&data),
            BTreeMap::from([(key(B), held[&key(B)].clone())]),
            "{gone:?}"
        );
        assert!(!discard(&mut data, &press));
        assert_eq!(Driver::level_review(&data).notice(&key(A)), None);
        assert_unlocked(&mut driver, &mut data);
        come_back(&mut driver, &mut data, A, &file);
        let now = draw(&data, A);
        assert_eq!(
            page_edit(&mut data, &now.display, &now.control, |forms| {
                forms.stage(&path(A), EditAction::Remove)
            }),
            Some(true),
            "{gone:?}: the project's settings are free again"
        );
    }
}

/// Two edits sent together, of which the file read after the answer was lost
/// holds one: that one is cleared, and only the other is left to discard.
#[test]
fn a_lost_answer_after_its_project_went_leaves_only_what_the_file_lacks() {
    let file = |on: bool| {
        json!({"maintenance": {
            (A): {"enabled": on, "branches": ["old"]}, (B): {"enabled": false}
        }})
    };
    let (mut driver, mut data) = showing_lists(A);
    data.settings_reads.levels.due.insert(key(A));
    answer_reads(&mut driver, &mut data, A, 1, &file(false));
    let list = EditAction::Set(json!(["stable"]));
    let now = draw(&data, A);
    assert_eq!(
        page_edit(&mut data, &now.display, &now.control, |forms| {
            forms.stage(&path(A), EditAction::Set(json!(true)))
                && forms.stage(&branches(A), list.clone())
        }),
        Some(true)
    );
    driver.plan_level(None, &mut data, &key(A), HERE);
    let sent = Sent::of(calls(&mut driver));
    let [Request::LevelPlan { id: plan, .. }] = sent.acts.as_slice() else {
        panic!("one plan, not {:?}", sent.acts);
    };
    let answer = plan_with(|changeset| {
        changeset["fields"].as_array_mut().unwrap().push(json!({
            "module_id": MODULE, "project_id": null, "path": branches(A),
            "old": {"kind": "value", "value": ["old"]}, "old_source": "user",
            "new": {"kind": "value", "value": ["stable"]}, "new_source": "user",
            "apply": "live", "reasons": []
        }));
    });
    take_level_plan(&mut data, plan, review::PlanAnswer::Plan(answer));
    let operation = approval(&data, &key(A)).expect("the plan of both edits");
    assert!(approve(&mut driver, &mut data, plan, &operation));
    calls(&mut driver);
    Gone::Removed.begin(&mut data);
    let id = data.settings_reads.levels.applying.clone().unwrap();
    take_level_apply(&mut data, &id, review::ApplyAnswer::Lost);
    answer_reads(&mut driver, &mut data, A, 1, &file(true));
    assert_stranded(
        &data,
        &BTreeMap::from([(key(A), vec![key(A).edit(branches(A), list)])]),
    );
    review_refused(&mut driver, &mut data, A);
    let press = discard_press(&data, &key(A));
    assert!(discard(&mut data, &press));
    assert!(data.settings.drafts.is_empty());
}

/// Everywhere's draft, which holds the module's ordinary settings in the
/// person's own file.
pub(super) fn everywhere() -> DraftKey {
    DraftKey::new(MODULE, Level::User)
}

/// Everywhere's settings read at generation 1: both projects' maintenance
/// off, beside a setting that has nothing to do with projects.
pub(super) fn read_everywhere(data: &mut Data) {
    let read = levels::Reads::default()
        .begin(everywhere(), None, &[], 0)
        .unwrap();
    let mut file = both_off();
    file["idle_timeout"] = json!(5);
    let (shown, above) = shows_of(&read, 1, &file);
    Driver::sample_shows(data, &everywhere(), shown, above);
}

/// An edit of Everywhere's that has nothing to do with projects.
pub(super) fn unrelated() -> alfonso_core::wire::settings::Edit {
    everywhere().edit("/idle_timeout".into(), EditAction::Set(json!(42)))
}

/// `schema` with its map no longer said to be keyed by project ids, which
/// makes the map one of Everywhere's ordinary settings.
fn unmarked(schema: &Schema) -> Schema {
    let mut raw = schema.raw.clone();
    let map = raw.pointer_mut("/properties/maintenance").unwrap();
    map.as_object_mut().unwrap().shift_remove("x-ck-key-kind");
    decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": MODULE, "schema_digest": "unmarked", "schema": raw
        }))
        .unwrap(),
    )
    .unwrap()
}

/// Review of Everywhere's draft now plans its unrelated edit and nothing
/// else.
#[track_caller]
pub(super) fn assert_plans_only_the_unrelated_edit(
    driver: &mut Driver,
    data: &mut Data,
) -> review::PlanId {
    driver.plan_level(None, data, &everywhere(), HERE);
    let sent = Sent::of(calls(driver));
    let [Request::LevelPlan { id, edits, .. }] = sent.acts.as_slice() else {
        panic!("one plan of Everywhere's draft, not {:?}", sent.acts);
    };
    assert_eq!(
        serde_json::to_value(edits).unwrap(),
        json!([{"module_id": MODULE, "layer": "user", "path": "/idle_timeout", "set": 42}])
    );
    assert!(data.settings_reads.levels.review.cancel(id));
    id.clone()
}

/// The map starts to be keyed by project ids while Everywhere's draft holds
/// an edit in it: one member set, or a project's whole entry taken out. That
/// edit doesn't match its draft any more. It leaves the draft, its plan is
/// never approved, no project's draft gains it, and it doesn't return with
/// the old declaration. The edit beside it stays and can be reviewed.
#[test]
fn a_mark_gained_under_an_everywhere_draft_ends_its_edit_and_moves_it_nowhere() {
    let member = |new: Value, source: &str| {
        json!({"module_id": MODULE, "project_id": null, "path": path(A),
            "old": {"kind": "value", "value": false}, "old_source": "user",
            "new": {"kind": "value", "value": new}, "new_source": source,
            "apply": "live", "reasons": []})
    };
    let edits_and_rows = [
        (
            path(A),
            EditAction::Set(json!(true)),
            member(json!(true), "user"),
        ),
        (
            format!("/maintenance/{A}"),
            EditAction::Remove,
            member(Value::Null, "default"),
        ),
    ];
    for (at, action, row) in edits_and_rows {
        for reviewed in [Reviewed::Not, Reviewed::Planning, Reviewed::Open] {
            let what = format!("{at}, review {reviewed:?}");
            let (mut driver, mut data) = showing(A);
            let marked = data.settings.schemas[MODULE].as_ref().unwrap().clone();
            let plain = unmarked(&marked);
            take_schema(&mut data, MODULE.into(), Ok(plain.clone()));
            read_everywhere(&mut data);
            let key_of_all = everywhere();
            let mut forms = data.settings.draft_forms(&key_of_all).unwrap();
            assert!(forms.stage(&at, action.clone()));
            assert!(forms.stage("/idle_timeout", unrelated().action));
            let plan = (!matches!(reviewed, Reviewed::Not))
                .then(|| everywhere_review(&mut driver, &mut data, &everywhere()));
            let answer = review::PlanAnswer::Plan(plan_with(|changeset| {
                changeset["fields"] = json!([row, {
                    "module_id": MODULE, "project_id": null, "path": "/idle_timeout",
                    "old": {"kind": "value", "value": 5}, "old_source": "user",
                    "new": {"kind": "value", "value": 42}, "new_source": "user",
                    "apply": "live", "reasons": []
                }]);
            }));
            let mut late = Some(answer);
            let mut operation = None;
            if matches!(reviewed, Reviewed::Open) {
                take_level_plan(&mut data, plan.as_ref().unwrap(), late.take().unwrap());
                operation = approval(&data, &everywhere());
                assert!(operation.is_some(), "{what}: it could be approved");
            }

            take_schema(&mut data, MODULE.into(), Ok(marked.clone()));
            let review = Driver::level_review(&data);
            assert!(review.unsent().is_none(), "{what}");
            assert_eq!(
                review.set_aside(&everywhere()),
                Some(words::PLAN_MISMATCH),
                "{what}"
            );
            if let (Some(plan), Some(late)) = (&plan, late) {
                take_level_plan(&mut data, plan, late);
            }
            assert!(approval(&data, &everywhere()).is_none(), "{what}");
            if let (Some(plan), Some(operation)) = (&plan, &operation) {
                assert!(!approve(&mut driver, &mut data, plan, operation), "{what}");
            }
            let sent = polled(&mut driver, &mut data, A);
            assert!(sent.acts.is_empty(), "{what}: {:?}", sent.acts);
            let left = BTreeMap::from([(everywhere(), vec![unrelated()])]);
            assert_eq!(edits(&data), left, "{what}");
            assert_eq!(data.settings.drafts[&everywhere()].schema_dropped(), 1);
            assert_eq!(claim(&data, A), None, "{what}");
            assert_plans_only_the_unrelated_edit(&mut driver, &mut data);
            take_schema(&mut data, MODULE.into(), Ok(plain));
            assert_eq!(edits(&data), left, "{what}: once it is unmarked again");
        }
    }
}

/// The map stops being keyed by project ids while a project's draft holds an
/// edit in it. The edit ends before anything is checked again: it is never
/// planned or approved, and Everywhere's draft, which may now change that
/// very setting, doesn't gain it. Edits that have nothing to do with the map
/// stay, in Everywhere's draft and in a project file's.
#[test]
fn a_mark_lost_under_a_personal_draft_ends_its_edit_and_moves_it_nowhere() {
    for reviewed in [Reviewed::Not, Reviewed::Planning, Reviewed::Open] {
        let (mut driver, mut data) = showing(A);
        let marked = data.settings.schemas[MODULE].as_ref().unwrap().clone();
        read_everywhere(&mut data);
        let key_of_all = everywhere();
        let mut forms = data.settings.draft_forms(&key_of_all).unwrap();
        assert!(forms.stage("/idle_timeout", unrelated().action));
        assert_eq!(edit_project_file(&mut data, B), Some(true));
        let file_edit = edits(&data)[&project_key(B)].clone();
        turn_on(&mut data, A);
        let mut drawn = draw(&data, A);
        let plan = (!matches!(reviewed, Reviewed::Not)).then(|| review(&mut driver, &mut data, A));
        if matches!(reviewed, Reviewed::Open) {
            let plan = plan.clone().unwrap();
            let operation = open_card(&mut data, &plan, A);
            drawn.apply = Some((plan, operation));
        }

        take_schema(&mut data, MODULE.into(), Ok(unmarked(&marked)));
        assert!(Driver::level_review(&data).unsent().is_none());
        assert_eq!(
            Driver::level_review(&data).set_aside(&key(A)),
            Some(words::PLAN_MISMATCH),
            "{reviewed:?}"
        );
        if matches!(reviewed, Reviewed::Planning) {
            let late = review::PlanAnswer::Plan(plan_with(|_| ()));
            take_level_plan(&mut data, plan.as_ref().unwrap(), late);
        }
        assert!(approval(&data, &key(A)).is_none(), "{reviewed:?}");
        let left = BTreeMap::from([
            (key(A), Vec::new()),
            (everywhere(), vec![unrelated()]),
            (project_key(B), file_edit),
        ]);
        press_and_read(&mut driver, &mut data, &drawn, "a mark since lost");
        review_refused(&mut driver, &mut data, A);
        assert_eq!(edits(&data), left, "{reviewed:?}");
        assert_eq!(data.settings.drafts[&key(A)].schema_dropped(), 1);
        let other = assert_plans_only_the_unrelated_edit(&mut driver, &mut data);

        take_schema(&mut data, MODULE.into(), Ok(marked));
        press_and_read(&mut driver, &mut data, &drawn, "a mark lost and back");
        review_refused(&mut driver, &mut data, A);
        assert_eq!(edits(&data), left, "{reviewed:?}: once it is marked again");
        turn_on(&mut data, A);
        let old = plan.unwrap_or(other);
        fresh_review_applies(&mut driver, &mut data, A, 1, &old);
    }
}
