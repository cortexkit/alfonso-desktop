//! The person's own settings for one project, pressed from what was drawn
//! before something they rest on changed: a control, or Apply in an open
//! review. Each test names the binding that has gone stale, presses all that
//! was drawn under it, and checks that no draft changes and that the driver
//! asks for no plan and sends no approval. Requests the driver may still
//! make then (settings and projects read again, an unused plan given back)
//! are recorded apart from those, in [`Sent`], and checked where the change
//! calls for them.

use super::*;

/// What becomes of the draft itself once the proof of its project goes.
mod held_drafts;
/// The project file's settings and the person's own, which take turns.
mod page_sides;
/// What does not make a press stale.
mod still_allowed;

/// A project of the same name under an id the registry never listed before.
const NEWCOMER: &str = "pj-1111111111111111";

/// Where the module's declaration lists what each project's entry holds.
const MEMBERS: &str = "/properties/maintenance/patternProperties/^pj-[0-9a-f]{16}$/properties";

/// The declaration `raw` of `module`, under `digest`.
fn declared(module: &str, digest: &str, raw: &Value) -> Schema {
    decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": module, "schema_digest": digest, "schema": raw
        }))
        .unwrap(),
    )
    .unwrap()
}

/// What the driver asked for since it was last looked at. `acts` holds the
/// requests that act for the person, which a stale press must never cause.
#[derive(Debug, Default)]
struct Sent {
    /// Plans asked for and approvals sent.
    acts: Vec<Request>,
    /// Settings read again.
    reads: Vec<levels::Read>,
    /// Plans given back unused, by digest.
    given_back: Vec<String>,
    /// How many times the project registry was asked for.
    registry: usize,
}

impl Sent {
    fn of(requests: Vec<Request>) -> Self {
        let mut sent = Self::default();
        for request in requests {
            match request {
                Request::LevelPlan { .. } | Request::LevelApply { .. } => sent.acts.push(request),
                Request::Shows(read) => sent.reads.push(read),
                Request::Discard(digest) => sent.given_back.push(digest),
                Request::Registry => sent.registry += 1,
                _ => {}
            }
        }
        sent
    }

    /// Whose settings are read again.
    fn read_again(&self) -> BTreeSet<DraftKey> {
        self.reads.iter().map(|read| read.key().clone()).collect()
    }
}

/// The next poll of the window, on the Settings page of project `id`, with
/// whatever the driver was asked for before it.
fn polled(driver: &mut Driver, data: &mut Data, id: &str) -> Sent {
    Sent::of(poll(driver, data, Some(&project_key(id)), None, false))
}

/// The person's own file, with each project's maintenance saved as given.
fn saved(projects: &[(&str, bool)]) -> Value {
    let entries: serde_json::Map<String, Value> = projects
        .iter()
        .map(|(id, on)| ((*id).to_owned(), json!({ "enabled": on })))
        .collect();
    json!({ "maintenance": entries })
}

/// Both projects' maintenance saved as off.
fn both_off() -> Value {
    saved(&[(A, false), (B, false)])
}

/// What a daemon at `generation` answers `read` with when its copy of the
/// person's own file holds `file`: the settings shown and those above them.
fn shows_of(read: &levels::Read, generation: u64, file: &Value) -> (Show, Show) {
    let mut shown = answer_show(read, Half::Shown, generation);
    let mut above = answer_show(read, Half::Above, generation);
    if read.key().level == Level::User {
        shown.effective = file.clone();
        shown.sources.clear();
        for (name, value) in file.as_object().unwrap() {
            if name != "maintenance" {
                shown.sources.insert(format!("/{name}"), "user".into());
                continue;
            }
            for (id, entry) in value.as_object().unwrap() {
                for member in entry.as_object().unwrap().keys() {
                    let at = format!("/maintenance/{id}/{member}");
                    shown.sources.insert(at, "user".into());
                }
            }
        }
        shown.layers.push(alfonso_core::wire::settings::Layer {
            layer: "user".into(),
            workspace_id: None,
            project_id: None,
            document: file.clone(),
        });
        above.effective = json!({});
        above.sources.clear();
    }
    (shown, above)
}

/// Answers `read` as a daemon at `generation` whose copy of the person's own
/// file holds `file`.
fn answer(data: &mut Data, read: &levels::Read, generation: u64, file: &Value) {
    let (shown, above) = shows_of(read, generation, file);
    take_shows(data, read, Some(shown), Some(above));
}

/// Answers everything `sent` reads again, as [`answer`] does.
fn answer_all(data: &mut Data, sent: &Sent, generation: u64, file: &Value) {
    for read in &sent.reads {
        answer(data, read, generation, file);
    }
}

/// Polls and answers until nothing is read again, and says whose settings
/// were. Reading again never asks for a plan or sends an approval.
fn answer_reads(
    driver: &mut Driver,
    data: &mut Data,
    id: &str,
    generation: u64,
    file: &Value,
) -> BTreeSet<DraftKey> {
    let mut read_again = BTreeSet::new();
    for _ in 0..8 {
        let sent = polled(driver, data, id);
        assert!(sent.acts.is_empty(), "{:?}", sent.acts);
        if sent.reads.is_empty() {
            return read_again;
        }
        read_again.extend(sent.read_again());
        answer_all(data, &sent, generation, file);
    }
    panic!("the same settings are read over and over");
}

/// A window on project `id`'s page, all it needs read at generation 1, with
/// a live watch and a listing that names both projects "Atlas Web".
fn showing(id: &str) -> (Driver, Data) {
    let (mut driver, mut data) = mixed();
    answer_reads(&mut driver, &mut data, id, 1, &both_off());
    (driver, data)
}

/// What the window drew on project `id`'s page before the change a test
/// makes.
struct Drawn {
    id: &'static str,
    display: review::PageDisplay,
    /// The reset of the project's own maintenance.
    control: review::PagePress,
    /// Apply in the open review: the review and what its press authorizes.
    apply: Option<(review::PlanId, Operation)>,
}

/// The page of project `id` with no review open.
fn draw(data: &Data, id: &'static str) -> Drawn {
    let display = display(HERE, id, false);
    let control = page_press(data, &display, &key(id));
    Drawn {
        id,
        display,
        control,
        apply: None,
    }
}

/// Turns project `id`'s maintenance on through the page as drawn now.
#[track_caller]
fn turn_on(data: &mut Data, id: &'static str) {
    let now = draw(data, id);
    assert_eq!(
        page_edit(data, &now.display, &now.control, |forms| {
            forms.stage(&path(id), EditAction::Set(json!(true)))
        }),
        Some(true),
        "a control drawn now edits"
    );
}

/// The page of project `id` holding one edit, with its review open.
#[track_caller]
fn draw_review(driver: &mut Driver, data: &mut Data, id: &'static str) -> Drawn {
    turn_on(data, id);
    let plan = review(driver, data, id);
    let operation = open_card(data, &plan, id);
    Drawn {
        apply: Some((plan, operation)),
        ..draw(data, id)
    }
}

/// A press of Apply, sent as the window's own press sends it.
fn approve(
    driver: &mut Driver,
    data: &mut Data,
    plan: &review::PlanId,
    operation: &Operation,
) -> bool {
    let level = &mut data.settings_reads.levels;
    let Some(id) = level
        .review
        .apply_sent(&data.settings, &level.reads, plan, operation)
    else {
        return false;
    };
    level.applying = Some(id.clone());
    driver.send(
        None,
        Request::LevelApply {
            id,
            operation: operation.clone(),
        },
    );
    true
}

/// The edits every draft holds.
fn edits(data: &Data) -> BTreeMap<DraftKey, Vec<alfonso_core::wire::settings::Edit>> {
    data.settings
        .drafts
        .iter()
        .map(|(key, draft)| (key.clone(), draft.held().to_vec()))
        .collect()
}

/// Presses all that `drawn` offers, then polls as the app does after a
/// press: nothing is edited, planned or approved. `binding` says what the
/// presses are bound to that no longer holds. Returns what the driver asked
/// for besides.
#[track_caller]
fn press_stale(driver: &mut Driver, data: &mut Data, drawn: &Drawn, binding: &str) -> Sent {
    let before = data.settings.drafts.clone();
    assert_eq!(
        page_edit(data, &drawn.display, &drawn.control, |forms| {
            forms.stage(&path(drawn.id), EditAction::Remove)
        }),
        None,
        "the control bound to {binding}"
    );
    if let Some((plan, operation)) = &drawn.apply {
        assert!(
            !approve(driver, data, plan, operation),
            "Apply bound to {binding}"
        );
    }
    let sent = polled(driver, data, drawn.id);
    assert!(sent.acts.is_empty(), "{binding}: {:?}", sent.acts);
    assert_eq!(data.settings.drafts, before, "a draft bound to {binding}");
    sent
}

/// Whether the page's Review… drawn with `drawn` still counts: its press
/// checks the page it was drawn on before it asks for anything.
fn review_press_holds(data: &Data, drawn: &Drawn) -> bool {
    Driver::level_review(data).page_press_holds(
        &data.settings,
        Driver::level_reads(data),
        &drawn.display,
        &drawn.control,
    )
}

/// Review pressed now is refused, asks for nothing, and leaves every draft.
#[track_caller]
fn review_refused(driver: &mut Driver, data: &mut Data, id: &str) {
    let before = data.settings.drafts.clone();
    no_plan(driver, data, id);
    assert_eq!(data.settings.drafts, before);
}

/// Review and Apply pressed now, from what is drawn now, send one plan for
/// project `id`'s own edit alone, over the file as read at `generation`, and
/// one approval of it. `old` is the review a test has retired.
#[track_caller]
fn fresh_review_applies(
    driver: &mut Driver,
    data: &mut Data,
    id: &'static str,
    generation: u64,
    old: &review::PlanId,
) {
    driver.plan_level(None, data, &key(id), HERE);
    let sent = Sent::of(calls(driver));
    let [
        Request::LevelPlan {
            id: plan,
            bases,
            edits,
        },
    ] = sent.acts.as_slice()
    else {
        panic!("Review asks for one plan, not {:?}", sent.acts);
    };
    assert_eq!(*bases, BTreeMap::from([(MODULE.to_owned(), generation)]));
    assert_eq!(
        serde_json::to_value(edits).unwrap(),
        json!([{"module_id": MODULE, "layer": "user", "path": path(id), "set": true}])
    );
    assert_ne!(plan, old, "a new review, not the old one again");
    let plan = plan.clone();
    let operation = open_card(data, &plan, id);
    assert!(approve(driver, data, &plan, &operation));
    assert!(matches!(
        calls(driver).as_slice(),
        [Request::LevelApply { id: sent, .. }] if *sent.key() == key(id)
    ));
}

/// The presses the other tests make do act while nothing has changed, so
/// their refusals come from the change and not from how they press.
#[test]
fn a_press_under_an_unchanged_binding_acts_once() {
    let (_, mut data) = showing(A);
    let drawn = draw(&data, A);
    assert_eq!(
        page_edit(&mut data, &drawn.display, &drawn.control, |forms| {
            forms.stage(&path(A), EditAction::Remove)
        }),
        Some(true)
    );
    assert_eq!(
        edits(&data),
        BTreeMap::from([(key(A), vec![key(A).edit(path(A), EditAction::Remove)])])
    );

    let (mut driver, mut data) = showing(A);
    let drawn = draw_review(&mut driver, &mut data, A);
    assert!(polled(&mut driver, &mut data, A).acts.is_empty());
    let (plan, operation) = drawn.apply.unwrap();
    assert!(approve(&mut driver, &mut data, &plan, &operation));
    assert!(!approve(&mut driver, &mut data, &plan, &operation));
    let sent = polled(&mut driver, &mut data, A);
    assert!(
        matches!(sent.acts.as_slice(), [Request::LevelApply { .. }]),
        "{:?}",
        sent.acts
    );
}

/// Stale binding: a review of project A's own settings, made before another
/// view saved project B's in the same file. The save raises the module's
/// generation, and the file is read again.
#[test]
fn another_views_save_while_a_review_is_open_retires_it() {
    let (mut driver, mut data) = showing(A);
    let drawn = draw_review(&mut driver, &mut data, A);
    let held = edits(&data);
    take_watch(&mut data, announced_change(None, None, 2));
    let sent = press_stale(
        &mut driver,
        &mut data,
        &drawn,
        "the file before another view saved it",
    );
    assert_eq!(sent.given_back, ["sha256:personal"]);
    assert_eq!(
        sent.read_again(),
        BTreeSet::from([key(A), project_key(A)]),
        "the page and the draft's file are read again"
    );
    let waiting = draw(&data, A);
    let newer = saved(&[(A, false), (B, true)]);
    answer_all(&mut data, &sent, 2, &newer);
    let sent = press_stale(
        &mut driver,
        &mut data,
        &drawn,
        "the file before another view saved it, once read again",
    );
    assert!(sent.given_back.is_empty(), "the plan is given back once");
    press_stale(
        &mut driver,
        &mut data,
        &waiting,
        "the page drawn while the file was read again",
    );
    assert!(!review_press_holds(&data, &drawn) && !review_press_holds(&data, &waiting));
    assert_eq!(edits(&data), held);
    let old = &drawn.apply.unwrap().0;
    fresh_review_applies(&mut driver, &mut data, A, 2, old);
}

/// The watch's list of modules with the module at `generation`.
fn snapshot_at(generation: u64) -> WatchEvent {
    let mut list = snapshot(&[]);
    list.modules[0].approved_generation = Some(generation);
    list.modules[0].active_generation = Some(generation);
    WatchEvent::Resync(list)
}

/// Stale binding: the file a review was made over, which the daemon itself
/// finds changed, once when it is asked for the plan and once when it is
/// asked to apply it. The draft waits for the file to be read again, keeps
/// its edit, and is planned over that read only by a new press of Review.
#[test]
fn a_review_the_daemon_refuses_for_a_changed_file_waits_for_a_new_one() {
    for at_apply in [false, true] {
        let (mut driver, mut data) = showing(A);
        let drawn = draw_review(&mut driver, &mut data, A);
        let held = edits(&data);
        let (plan, operation) = drawn.apply.as_ref().unwrap();
        let old = if at_apply {
            assert!(approve(&mut driver, &mut data, plan, operation));
            let sent = data.settings_reads.levels.applying.clone().unwrap();
            take_level_apply(&mut data, &sent, review::ApplyAnswer::BaseChanged);
            plan.clone()
        } else {
            assert!(data.settings_reads.levels.review.cancel(plan));
            let asked = review(&mut driver, &mut data, A);
            take_level_plan(&mut data, &asked, review::PlanAnswer::BaseChanged);
            asked
        };
        calls(&mut driver);
        review_refused(&mut driver, &mut data, A);
        let sent = press_stale(&mut driver, &mut data, &drawn, "a file since changed");
        assert_eq!(sent.read_again(), BTreeSet::from([key(A)]));
        // The watch closes for that read and opens again after it, so the
        // project is proven anew as well.
        assert_eq!(sent.registry, 1);
        let waiting = draw(&data, A);
        let newer = saved(&[(A, false), (B, true)]);
        answer_all(&mut data, &sent, 2, &newer);
        press_stale(&mut driver, &mut data, &drawn, "a file read again since");
        take_watch(&mut data, snapshot_at(2));
        answer_registry(&driver, &mut data);
        answer_reads(&mut driver, &mut data, A, 2, &newer);
        press_stale(
            &mut driver,
            &mut data,
            &drawn,
            "a file read again since, once the project is proven again",
        );
        press_stale(
            &mut driver,
            &mut data,
            &waiting,
            "the page drawn while the file was read again",
        );
        assert!(!review_press_holds(&data, &drawn) && !review_press_holds(&data, &waiting));
        assert_eq!(edits(&data), held);
        assert_eq!(
            Driver::level_review(&data).set_aside(&key(A)),
            Some(words::PLAN_BASE_CHANGED)
        );
        fresh_review_applies(&mut driver, &mut data, A, 2, &old);
    }
}

/// Stale binding: the file before another view saved the very value project
/// A's draft holds. Once it is read again, Review finds nothing left to
/// change: it asks for no plan, and the draft and its claim of the page end.
#[test]
fn a_draft_the_newer_file_already_holds_ends_at_the_next_review() {
    let (mut driver, mut data) = showing(A);
    let drawn = draw_review(&mut driver, &mut data, A);
    let held = edits(&data);
    take_watch(&mut data, announced_change(None, None, 2));
    answer_reads(
        &mut driver,
        &mut data,
        A,
        2,
        &saved(&[(A, true), (B, false)]),
    );
    press_stale(&mut driver, &mut data, &drawn, "the file before the save");
    assert_eq!(edits(&data), held, "reading again drops nothing");
    driver.plan_level(None, &mut data, &key(A), HERE);
    let sent = polled(&mut driver, &mut data, A);
    assert!(sent.acts.is_empty(), "{:?}", sent.acts);
    assert!(data.settings.drafts.is_empty());
    assert_eq!(
        Driver::level_review(&data).page_claim(&data.settings, &project_key(A)),
        None
    );
}

/// Stale binding: a review made at the module's generation 1. The watch
/// names generation 2 and then 1 again before anything is read, which
/// brings nothing back.
#[test]
fn a_generation_change_while_a_review_is_open_retires_it_for_good() {
    let (mut driver, mut data) = showing(A);
    let drawn = draw_review(&mut driver, &mut data, A);
    let held = edits(&data);
    take_watch(&mut data, announced_change(None, None, 2));
    take_watch(&mut data, announced_change(None, None, 1));
    let sent = press_stale(
        &mut driver,
        &mut data,
        &drawn,
        "a generation that came and went",
    );
    assert_eq!(sent.given_back, ["sha256:personal"]);
    answer_all(&mut data, &sent, 1, &both_off());
    press_stale(
        &mut driver,
        &mut data,
        &drawn,
        "a generation that came and went, once read again",
    );
    assert_eq!(edits(&data), held);
    let old = &drawn.apply.unwrap().0;
    fresh_review_applies(&mut driver, &mut data, A, 1, old);
}

/// The daemon's plan for turning project A's own maintenance on, with
/// `change` made to its changeset.
fn plan_with(change: impl FnOnce(&mut Value)) -> PlanView {
    let mut reply: Value = serde_json::from_slice(include_bytes!(
        "../../../../../fixtures/config-settings-v1/plan-edit.json"
    ))
    .unwrap();
    let changeset = &mut reply["reply"]["view"]["plan"]["changeset"];
    changeset["apply_plan"]["edit_plan"]["write_back"][0]["module_id"] = json!(MODULE);
    changeset["fields"] = json!([{
        "module_id": MODULE, "project_id": null, "path": path(A),
        "old": {"kind": "value", "value": false}, "old_source": "user",
        "new": {"kind": "value", "value": true}, "new_source": "user",
        "apply": "live", "reasons": []
    }]);
    change(changeset);
    let mut plan = decode_plan(&serde_json::to_vec(&reply["reply"]).unwrap()).unwrap();
    plan.digest = "sha256:answered".into();
    plan
}

/// Review submits exactly one Set at project A's own member of the person's
/// file ([`review`] checks the request whole), and the plan that answers has
/// `change` made to it. It is set aside, never shown and never approved.
#[track_caller]
fn wrong_plan_is_set_aside(change: impl FnOnce(&mut Value)) {
    let (mut driver, mut data) = showing(A);
    turn_on(&mut data, A);
    let plan = review(&mut driver, &mut data, A);
    let before = data.settings.drafts.clone();
    take_level_plan(
        &mut data,
        &plan,
        review::PlanAnswer::Plan(plan_with(change)),
    );
    assert!(approval(&data, &key(A)).is_none());
    assert_eq!(
        Driver::level_review(&data).set_aside(&key(A)),
        Some(words::PLAN_MISMATCH)
    );
    let approved = Operation {
        kind: "config.apply",
        target: "sha256:answered".into(),
        choice: "Approve".into(),
    };
    assert!(!approve(&mut driver, &mut data, &plan, &approved));
    let sent = polled(&mut driver, &mut data, A);
    assert!(sent.acts.is_empty(), "{:?}", sent.acts);
    assert_eq!(sent.given_back, ["sha256:answered"]);
    assert_eq!(data.settings.drafts, before);
    fresh_review_applies(&mut driver, &mut data, A, 1, &plan);
}

/// The plan [`wrong_plan_is_set_aside`] changes is one the review takes.
#[test]
fn the_plan_for_exactly_the_submitted_edit_can_be_approved() {
    let (mut driver, mut data) = showing(A);
    turn_on(&mut data, A);
    let plan = review(&mut driver, &mut data, A);
    take_level_plan(
        &mut data,
        &plan,
        review::PlanAnswer::Plan(plan_with(|_| ())),
    );
    assert_eq!(
        approval(&data, &key(A)).map(|operation| operation.target),
        Some("sha256:answered".to_owned())
    );
}

/// Stale binding: a plan whose edit names project B in its path.
#[test]
fn a_plan_whose_path_names_another_project_is_not_this_edits() {
    wrong_plan_is_set_aside(|changeset| changeset["fields"][0]["path"] = json!(path(B)));
}

/// Stale binding: a plan made for the project's own scope, where the value
/// would come from the project file and not from the person's.
#[test]
fn a_plan_for_the_projects_scope_is_not_this_edits() {
    wrong_plan_is_set_aside(|changeset| {
        changeset["fields"][0]["project_id"] = json!(A);
        changeset["fields"][0]["new_source"] = json!("project");
    });
}

/// Stale binding: a plan that writes the project's file, beside the person's
/// own and then in place of it.
#[test]
fn a_plan_that_writes_another_file_is_not_this_edits() {
    let project_file = || {
        json!([{"operation": "write",
            "target": {"module": MODULE, "layer": "project", "project_id": A}}])
    };
    wrong_plan_is_set_aside(|changeset| {
        changeset["apply_plan"]["project_file_approvals"] = project_file();
    });
    wrong_plan_is_set_aside(|changeset| {
        changeset["apply_plan"]["project_file_approvals"] = project_file();
        changeset["apply_plan"]["edit_plan"]["write_back"] = json!([]);
    });
}

/// Stale binding: project A, which leaves the registry while its control,
/// or its control and Apply, are held.
#[test]
fn a_project_removed_during_a_press_takes_no_edit_and_no_approval() {
    let without_a = || listing(&[(B, "Atlas Web", "W")]);
    let (mut driver, mut data) = showing(A);
    let drawn = draw(&data, A);
    take_registry(&mut data, Some(without_a()));
    press_stale(&mut driver, &mut data, &drawn, "a removed project");
    assert!(data.settings.drafts.is_empty());
    review_refused(&mut driver, &mut data, A);

    let (mut driver, mut data) = showing(A);
    let drawn = draw_review(&mut driver, &mut data, A);
    let held = edits(&data);
    take_registry(&mut data, Some(without_a()));
    let sent = press_stale(
        &mut driver,
        &mut data,
        &drawn,
        "a removed project under review",
    );
    assert_eq!(sent.given_back, ["sha256:personal"]);
    assert!(data.settings.drafts[&key(A)].personal_stranded());
    assert_eq!(edits(&data), held);
    review_refused(&mut driver, &mut data, A);
}

/// Stale binding: an id no project of the module's map can have. The first
/// isn't listed at all; the registry lists the others, under a name, but the
/// map takes no such key.
#[test]
fn an_id_the_map_does_not_take_names_no_setting() {
    let (mut driver, mut data) = showing(A);
    let display_of = |id: &str| display(HERE, id, false);
    pair(&mut data, NEWCOMER);
    let unlisted = page_press(&data, &display_of(NEWCOMER), &key(NEWCOMER));
    assert!(proof(&data, NEWCOMER).is_none());
    assert_eq!(
        page_edit(&mut data, &display_of(NEWCOMER), &unlisted, |forms| {
            forms.stage(&path(NEWCOMER), EditAction::Set(json!(true)))
        }),
        None
    );
    assert!(data.settings.drafts.is_empty());
    review_refused(&mut driver, &mut data, NEWCOMER);
    for id in [
        "pj-0123456789ABCDEF",
        "pj-0123456789abcde",
        "pj-0123456789abcdef0",
        "Atlas Web",
        "atlas-web",
    ] {
        take_registry(&mut data, Some(listing(&[(id, "Atlas Web", "W")])));
        pair(&mut data, id);
        let press = page_press(&data, &display_of(id), &key(id));
        assert_ne!(
            page_edit(&mut data, &display_of(id), &press, |forms| {
                forms.stage(&path(id), EditAction::Set(json!(true)))
            }),
            Some(true),
            "{id}"
        );
        assert!(data.settings.drafts.is_empty(), "{id}");
        review_refused(&mut driver, &mut data, id);
        let sent = polled(&mut driver, &mut data, A);
        assert!(sent.acts.is_empty(), "{id}: {:?}", sent.acts);
    }
}

/// Stale binding: the read of the person's file that the control and the
/// review rest on, once a later read of it has failed.
#[test]
fn a_failed_read_of_the_persons_file_takes_no_press() {
    let (mut driver, mut data) = showing(A);
    let drawn = draw_review(&mut driver, &mut data, A);
    let held = edits(&data);
    data.settings_reads.levels.due.insert(key(A));
    let sent = polled(&mut driver, &mut data, A);
    assert_eq!(sent.read_again(), BTreeSet::from([key(A)]));
    take_shows(&mut data, &sent.reads[0], None, None);
    let sent = press_stale(
        &mut driver,
        &mut data,
        &drawn,
        "a file that can't be read now",
    );
    assert_eq!(sent.given_back, ["sha256:personal"]);
    review_refused(&mut driver, &mut data, A);
    assert_eq!(edits(&data), held);
    data.settings_reads.levels.due.insert(key(A));
    answer_reads(&mut driver, &mut data, A, 1, &both_off());
    let (plan, operation) = drawn.apply.unwrap();
    assert!(
        !approve(&mut driver, &mut data, &plan, &operation),
        "the review stays closed once the file can be read again"
    );
    fresh_review_applies(&mut driver, &mut data, A, 1, &plan);
}

/// Stale binding: a schema that marked the map, and gave it, its entries and
/// the member the notes that make the member editable. Each change takes one
/// of those away, and the schema as it was then comes back.
#[test]
fn a_schema_that_loses_the_mark_or_a_needed_note_retires_every_press() {
    const MAP: &str = "/properties/maintenance";
    const ENTRY: &str = "/properties/maintenance/patternProperties/^pj-[0-9a-f]{16}$";
    let member = format!("{ENTRY}/properties/enabled");
    let changes = [
        (MAP, "x-ck-key-kind", None),
        (MAP, "x-ck-apply", Some(json!("restart"))),
        (MAP, "x-ck-layers", Some(json!(["user", "project"]))),
        (ENTRY, "x-ck-apply", None),
        (ENTRY, "x-ck-layers", None),
        (&member, "x-ck-apply", Some(json!("restart"))),
    ];
    for (at, note, value) in changes {
        let (mut driver, mut data) = showing(A);
        let drawn = draw_review(&mut driver, &mut data, A);
        let was = data.settings.schemas[MODULE].as_ref().unwrap().clone();
        let mut raw = was.raw.clone();
        let place = raw
            .pointer_mut(at)
            .and_then(Value::as_object_mut)
            .unwrap_or_else(|| panic!("the declaration has {at}"));
        match value {
            Some(value) => place.insert(note.into(), value),
            None => place.shift_remove(note),
        };
        let changed = decode_schema(
            &serde_json::to_vec(&json!({
                "module_id": MODULE, "schema_digest": "changed", "schema": raw
            }))
            .unwrap(),
        )
        .unwrap();
        take_schema(&mut data, MODULE.into(), Ok(changed));
        let binding = format!("a schema with {note} at {at}");
        let sent = press_stale(&mut driver, &mut data, &drawn, &binding);
        assert_eq!(sent.given_back, ["sha256:personal"], "{binding}");
        // The schema change itself takes the edit out and says so; no other
        // draft gains it.
        let draft = &data.settings.drafts[&key(A)];
        assert_eq!((draft.held().len(), draft.schema_dropped()), (0, 1));
        assert_eq!(data.settings.drafts.len(), 1, "{binding}");
        review_refused(&mut driver, &mut data, A);

        take_schema(&mut data, MODULE.into(), Ok(was));
        press_stale(
            &mut driver,
            &mut data,
            &drawn,
            &format!("{binding}, once it is back"),
        );
        review_refused(&mut driver, &mut data, A);
        assert!(data.settings.drafts[&key(A)].held().is_empty());
    }
}

/// Which of the two proofs an outage needs comes back first.
#[derive(Clone, Copy, Debug)]
enum First {
    Listing,
    Snapshot,
}

/// The settings watch stops, as the driver hears of it.
fn stop_watch(data: &mut Data) {
    let generation = data.settings_reads.watch_generation;
    take_watch_end(data, generation);
}

/// Answers the driver's own request for the registry with both projects.
fn answer_registry(driver: &Driver, data: &mut Data) {
    take_current_registry(data, driver.registry_attempt, Some(both()));
}

/// Stale binding: the live watch under which project A's draft was proven.
/// Its stop is an outage, not a list with no projects: the held presses go,
/// and neither proof alone brings writes back.
#[test]
fn a_stopped_watch_retires_the_drafts_presses_until_both_proofs_return() {
    for first in [First::Listing, First::Snapshot] {
        let (mut driver, mut data) = showing(A);
        let drawn = draw_review(&mut driver, &mut data, A);
        let held = edits(&data);
        stop_watch(&mut data);
        assert!(proof(&data, A).is_none());
        let sent = press_stale(&mut driver, &mut data, &drawn, "a watch that stopped");
        assert_eq!(sent.given_back, ["sha256:personal"], "{first:?}");
        assert_eq!(sent.registry, 1, "{first:?}: the projects are read again");
        review_refused(&mut driver, &mut data, A);
        match first {
            First::Listing => answer_registry(&driver, &mut data),
            First::Snapshot => take_watch(&mut data, WatchEvent::Resync(snapshot(&[]))),
        }
        assert!(proof(&data, A).is_none(), "{first:?} alone is no proof");
        let sent = press_stale(&mut driver, &mut data, &drawn, "one proof of two");
        answer_all(&mut data, &sent, 1, &both_off());
        review_refused(&mut driver, &mut data, A);
        match first {
            First::Listing => take_watch(&mut data, WatchEvent::Resync(snapshot(&[]))),
            First::Snapshot => answer_registry(&driver, &mut data),
        }
        assert!(proof(&data, A).is_some(), "{first:?}, then the other");
        let sent = press_stale(&mut driver, &mut data, &drawn, "the watch before the stop");
        answer_all(&mut data, &sent, 1, &both_off());
        answer_reads(&mut driver, &mut data, A, 1, &both_off());
        press_stale(
            &mut driver,
            &mut data,
            &drawn,
            "the watch before the stop, once all is read again",
        );
        assert_eq!(edits(&data), held);
        assert!(!data.settings.drafts[&key(A)].personal_stranded());
        let old = &drawn.apply.unwrap().0;
        fresh_review_applies(&mut driver, &mut data, A, 1, old);
    }
}

/// Stale binding: the live watch under which project A's page was drawn,
/// with nothing drafted. Neither the person's own control nor the project
/// file's on that page acts, and the page has no rows of the person's own to
/// draw until both proofs return.
#[test]
fn a_stopped_watch_retires_the_selected_pages_controls_until_both_proofs_return() {
    for first in [First::Listing, First::Snapshot] {
        let (mut driver, mut data) = showing(A);
        let drawn = draw(&data, A);
        let file = page_press(&data, &drawn.display, &project_key(A));
        let press_file = |data: &mut Data| {
            page_edit(data, &drawn.display, &file, |forms| {
                forms.stage("/limit", EditAction::Set(json!(7)))
            })
        };
        stop_watch(&mut data);
        assert!(proof(&data, A).is_none());
        assert_eq!(press_file(&mut data), None, "{first:?}");
        let sent = press_stale(&mut driver, &mut data, &drawn, "a page with no watch");
        assert_eq!(sent.registry, 1, "{first:?}");
        match first {
            First::Listing => answer_registry(&driver, &mut data),
            First::Snapshot => take_watch(&mut data, WatchEvent::Resync(snapshot(&[]))),
        }
        assert!(proof(&data, A).is_none(), "{first:?} alone is no proof");
        let sent = press_stale(&mut driver, &mut data, &drawn, "one proof of two");
        answer_all(&mut data, &sent, 1, &both_off());
        match first {
            First::Listing => take_watch(&mut data, WatchEvent::Resync(snapshot(&[]))),
            First::Snapshot => answer_registry(&driver, &mut data),
        }
        assert!(proof(&data, A).is_some(), "{first:?}, then the other");
        assert_eq!(press_file(&mut data), None, "{first:?}");
        let sent = press_stale(&mut driver, &mut data, &drawn, "the page before the stop");
        answer_all(&mut data, &sent, 1, &both_off());
        answer_reads(&mut driver, &mut data, A, 1, &both_off());
        assert_eq!(press_file(&mut data), None, "{first:?}");
        press_stale(
            &mut driver,
            &mut data,
            &drawn,
            "the page before the stop, once all is read again",
        );
        assert!(data.settings.drafts.is_empty());
        turn_on(&mut data, A);
        assert_eq!(edits(&data).keys().collect::<Vec<_>>(), [&key(A)]);
    }
}

/// Stale binding: the projects the review froze when it began, while the
/// registry's current answer lists none at all.
#[test]
fn a_frozen_membership_is_no_proof_while_no_listing_is_present() {
    let (mut driver, mut data) = showing(A);
    let drawn = draw_review(&mut driver, &mut data, A);
    let held = edits(&data);
    let nothing_listed: Listing = serde_json::from_value(json!({
        "workspaces": [{"workspaceId": "W", "name": "Studio"}]
    }))
    .unwrap();
    take_registry(&mut data, Some(nothing_listed));
    let (current, failed) = Driver::level_registry(&data);
    assert!(!failed && current.is_some_and(|list| list.projects.is_none()));
    assert!(proof(&data, A).is_none());
    let sent = press_stale(
        &mut driver,
        &mut data,
        &drawn,
        "a membership since unlisted",
    );
    assert_eq!(sent.given_back, ["sha256:personal"]);
    review_refused(&mut driver, &mut data, A);
    take_registry(&mut data, Some(both()));
    press_stale(
        &mut driver,
        &mut data,
        &drawn,
        "a membership from before the listing went",
    );
    assert_eq!(edits(&data), held);
    assert!(!data.settings.drafts[&key(A)].personal_stranded());
    let old = &drawn.apply.unwrap().0;
    fresh_review_applies(&mut driver, &mut data, A, 1, old);
}

/// Stale binding: the projects the review froze when it began, while the
/// registry read has failed and only an earlier listing, which still names
/// project A, is held.
#[test]
fn a_frozen_membership_is_no_proof_while_the_listing_has_failed() {
    let (mut driver, mut data) = showing(A);
    let drawn = draw_review(&mut driver, &mut data, A);
    take_registry(&mut data, None);
    let (earlier, failed) = Driver::level_registry(&data);
    assert!(failed && earlier.is_some_and(|list| list.project(A).is_some()));
    assert!(proof(&data, A).is_none());
    let sent = press_stale(
        &mut driver,
        &mut data,
        &drawn,
        "an earlier listing, since failed",
    );
    assert_eq!(sent.given_back, ["sha256:personal"]);
    review_refused(&mut driver, &mut data, A);
    assert!(!data.settings.drafts[&key(A)].personal_stranded());
}

/// Stale binding: project A in workspace W. The registry then places it in
/// X, and afterwards in W again.
#[test]
fn a_changed_workspace_mapping_retires_the_draft_for_good() {
    let (mut driver, mut data) = showing(A);
    let drawn = draw_review(&mut driver, &mut data, A);
    let held = edits(&data);
    take_registry(
        &mut data,
        Some(listing(&[(A, "Atlas Web", "X"), (B, "Atlas Web", "W")])),
    );
    let sent = press_stale(
        &mut driver,
        &mut data,
        &drawn,
        "a workspace the project left",
    );
    assert_eq!(sent.given_back, ["sha256:personal"]);
    review_refused(&mut driver, &mut data, A);
    take_registry(&mut data, Some(both()));
    press_stale(
        &mut driver,
        &mut data,
        &drawn,
        "a workspace the project came back to",
    );
    review_refused(&mut driver, &mut data, A);
    assert_eq!(edits(&data), held);
    let draft = &data.settings.drafts[&key(A)];
    assert!(draft.personal_stranded());
    assert_eq!(draft.personal_label(), Some("Studio / Atlas Web"));
}

/// Stale binding: the daemon the person's file was read from. A replacement
/// answers the watch and the registry at once, but numbers its generations
/// by itself: until the file is read from it, nothing acts.
#[test]
fn a_replaced_daemon_takes_no_press_until_the_file_is_read_from_it() {
    let (mut driver, mut data) = showing(A);
    let drawn = draw_review(&mut driver, &mut data, A);
    let held = edits(&data);
    connection_changed(&mut data, &ConnectionState::Restored { epoch: 7 });
    let sent = press_stale(&mut driver, &mut data, &drawn, "a daemon since replaced");
    assert_eq!(sent.registry, 1);
    assert!(sent.read_again().contains(&key(A)));
    live(&mut data);
    assert!(proof(&data, A).is_some(), "the project is proven again");
    press_stale(
        &mut driver,
        &mut data,
        &drawn,
        "a daemon since replaced, once the project is proven again",
    );
    review_refused(&mut driver, &mut data, A);
    let now = draw(&data, A);
    assert_eq!(
        page_edit(&mut data, &now.display, &now.control, |_| ()),
        None,
        "a control drawn before the file is read edits nothing"
    );
    answer_all(&mut data, &sent, 1, &both_off());
    answer_reads(&mut driver, &mut data, A, 1, &both_off());
    press_stale(
        &mut driver,
        &mut data,
        &drawn,
        "a daemon since replaced, once all is read again",
    );
    assert_eq!(edits(&data), held);
    let old = &drawn.apply.unwrap().0;
    fresh_review_applies(&mut driver, &mut data, A, 1, old);
}

/// Stale binding: the registry that listed project A. A new one is asked
/// before the old one's answer arrives, and lists another project under the
/// same name.
#[test]
fn a_replaced_registry_takes_no_press_for_the_project_it_dropped() {
    let (mut driver, mut data) = showing(A);
    let drawn = draw_review(&mut driver, &mut data, A);
    let held = edits(&data);
    data.settings_reads.levels.registry.due = true;
    assert_eq!(polled(&mut driver, &mut data, A).registry, 1);
    let before = driver.registry_attempt;
    connection_changed(&mut data, &ConnectionState::Restored { epoch: 8 });
    take_watch(&mut data, WatchEvent::Resync(snapshot(&[])));
    take_current_registry(&mut data, before, Some(both()));
    assert!(proof(&data, A).is_none(), "the old registry's late answer");
    let sent = press_stale(&mut driver, &mut data, &drawn, "a registry since replaced");
    assert_eq!(sent.registry, 1, "the new registry is asked");
    take_current_registry(
        &mut data,
        driver.registry_attempt,
        Some(listing(&[(NEWCOMER, "Atlas Web", "W")])),
    );
    press_stale(&mut driver, &mut data, &drawn, "the name's earlier project");
    review_refused(&mut driver, &mut data, A);
    assert_eq!(edits(&data), held, "the newcomer gains no draft");
    assert!(data.settings.drafts[&key(A)].personal_stranded());
}

/// Project A's control and Apply, held while the registry fails and then
/// answers as `recovery` has it. They act neither during the failure nor
/// after it, and the draft keeps its edit.
#[track_caller]
fn held_across_a_failure(
    binding: &str,
    recovery: impl FnOnce(&mut Data),
) -> (Driver, Data, review::PlanId) {
    let (mut driver, mut data) = showing(A);
    let drawn = draw_review(&mut driver, &mut data, A);
    let held = edits(&data);
    take_registry(&mut data, None);
    let sent = press_stale(&mut driver, &mut data, &drawn, "a listing that failed");
    assert_eq!(sent.given_back, ["sha256:personal"]);
    review_refused(&mut driver, &mut data, A);
    recovery(&mut data);
    let sent = press_stale(&mut driver, &mut data, &drawn, binding);
    assert!(sent.given_back.is_empty());
    answer_all(&mut data, &sent, 1, &both_off());
    press_stale(&mut driver, &mut data, &drawn, binding);
    assert_eq!(edits(&data), held);
    (driver, data, drawn.apply.unwrap().0)
}

/// Stale binding: a listing from before a failure, though the next answer is
/// the same.
#[test]
fn a_press_held_across_a_failure_and_the_same_listing_again_is_spent() {
    let (mut driver, mut data, old) =
        held_across_a_failure("a listing from before a failure", |data| {
            take_registry(data, Some(both()))
        });
    assert!(!data.settings.drafts[&key(A)].personal_stranded());
    fresh_review_applies(&mut driver, &mut data, A, 1, &old);
}

/// Stale binding: a project the listing after a failure no longer has.
#[test]
fn a_press_held_across_a_failure_and_a_removal_is_spent() {
    let (mut driver, mut data, _) =
        held_across_a_failure("a project gone after a failure", |data| {
            take_registry(data, Some(listing(&[(B, "Atlas Web", "W")])))
        });
    assert!(data.settings.drafts[&key(A)].personal_stranded());
    review_refused(&mut driver, &mut data, A);
}

/// Stale binding: a workspace the listing after a failure no longer places
/// the project in.
#[test]
fn a_press_held_across_a_failure_and_a_reassignment_is_spent() {
    let (mut driver, mut data, _) =
        held_across_a_failure("a project moved after a failure", |data| {
            take_registry(
                data,
                Some(listing(&[(A, "Atlas Web", "X"), (B, "Atlas Web", "W")])),
            )
        });
    assert!(data.settings.drafts[&key(A)].personal_stranded());
    review_refused(&mut driver, &mut data, A);
}

/// Stale binding: a project the watch has come to place elsewhere by the
/// time the same listing answers again.
#[test]
fn a_press_held_across_a_failure_and_a_contradiction_is_spent() {
    let (mut driver, mut data, _) =
        held_across_a_failure("a project contradicted after a failure", |data| {
            take_watch(data, WatchEvent::Resync(snapshot(&[(A, "X")])));
            take_registry(data, Some(both()));
        });
    assert!(data.settings.drafts[&key(A)].personal_stranded());
    review_refused(&mut driver, &mut data, A);
}

/// Stale binding: a review begun before the listing failed, first with its
/// plan shown, then with its plan still being made. Recovery plans nothing
/// by itself, and the late plan is given back unseen.
#[test]
fn a_review_from_before_a_loss_is_planned_again_only_by_a_new_review() {
    for answered in [true, false] {
        let (mut driver, mut data) = showing(A);
        turn_on(&mut data, A);
        let held = edits(&data);
        let old = review(&mut driver, &mut data, A);
        if answered {
            open_card(&mut data, &old, A);
        }
        take_registry(&mut data, None);
        assert!(Driver::level_review(&data).unsent().is_none());
        take_registry(&mut data, Some(both()));
        if !answered {
            take_level_plan(&mut data, &old, review::PlanAnswer::Plan(plan_with(|_| ())));
        }
        let sent = polled(&mut driver, &mut data, A);
        assert!(sent.acts.is_empty(), "{:?}", sent.acts);
        let given_back = if answered {
            "sha256:personal"
        } else {
            "sha256:answered"
        };
        assert_eq!(sent.given_back, [given_back]);
        for _ in 0..3 {
            let sent = polled(&mut driver, &mut data, A);
            assert!(sent.acts.is_empty(), "{:?}", sent.acts);
        }
        assert!(Driver::level_review(&data).unsent().is_none());
        assert!(approval(&data, &key(A)).is_none());
        assert_eq!(edits(&data), held);
        fresh_review_applies(&mut driver, &mut data, A, 1, &old);
    }
}

/// Stale binding: the name project A was drawn and reviewed under.
#[test]
fn a_rename_retires_the_press_and_the_review_shown_under_the_old_name() {
    let (mut driver, mut data) = showing(A);
    let drawn = draw_review(&mut driver, &mut data, A);
    let held = edits(&data);
    take_registry(
        &mut data,
        Some(listing(&[(A, "Atlas Site", "W"), (B, "Atlas Web", "W")])),
    );
    let sent = press_stale(&mut driver, &mut data, &drawn, "the project's old name");
    assert_eq!(sent.given_back, ["sha256:personal"]);
    assert_eq!(edits(&data), held);
    let draft = &data.settings.drafts[&key(A)];
    assert!(!draft.personal_stranded());
    assert_eq!(draft.personal_label(), Some("Studio / Atlas Site"));
    let old = &drawn.apply.unwrap().0;
    fresh_review_applies(&mut driver, &mut data, A, 1, old);
}

/// Stale binding: project A as the Projects page still names it, after the
/// registry has dropped it. The kept name proves nothing.
#[test]
fn a_name_the_projects_page_keeps_is_no_proof_of_a_removed_project() {
    let (mut driver, mut data) = showing(A);
    let drawn = draw_review(&mut driver, &mut data, A);
    let held = edits(&data);
    data.projects.registry = Some(both());
    take_registry(&mut data, Some(listing(&[(B, "Atlas Web", "W")])));
    let kept = data.projects.registry.as_ref().unwrap().project(A).unwrap();
    assert_eq!(kept.name, "Atlas Web");
    assert!(proof(&data, A).is_none());
    press_stale(&mut driver, &mut data, &drawn, "a name kept from before");
    review_refused(&mut driver, &mut data, A);
    assert_eq!(edits(&data), held);
}

/// Stale binding: the person's file as it was before project A's own change
/// was saved. A read and a plan of project B's draft, both asked for before
/// the save, answer after it, and once more after the file is read again.
#[test]
fn an_answer_from_before_a_newer_save_brings_nothing_back() {
    let (mut driver, mut data) = showing(A);
    turn_on(&mut data, B);
    let held = edits(&data)[&key(B)].clone();
    let old_plan = review(&mut driver, &mut data, B);
    let drawn = Drawn {
        apply: Some((
            old_plan.clone(),
            Operation {
                kind: "config.apply",
                target: "sha256:answered".into(),
                choice: "Approve".into(),
            },
        )),
        ..draw(&data, B)
    };
    data.settings_reads.levels.due.insert(key(B));
    let sent = polled(&mut driver, &mut data, B);
    let old_read = sent
        .reads
        .iter()
        .find(|read| *read.key() == key(B))
        .expect("B's file is being read")
        .clone();
    assert!(data.settings_reads.levels.review.cancel(&old_plan));
    let id = dispatch_apply(&mut driver, &mut data, A);
    take_level_apply(&mut data, &id, review::ApplyAnswer::Applied);
    assert!(!data.settings.drafts.contains_key(&key(A)));

    let late = |data: &mut Data| {
        answer(data, &old_read, 1, &both_off());
        take_level_plan(
            data,
            &old_plan,
            review::PlanAnswer::Plan(plan_with(|changeset| {
                changeset["fields"][0]["path"] = json!(path(B));
            })),
        );
    };
    late(&mut data);
    assert_eq!(
        Driver::level_reads(&data).status(&key(B)),
        levels::Status::Reading,
        "the late answer is not the newer read"
    );
    let sent = press_stale(&mut driver, &mut data, &drawn, "the file before the save");
    assert_eq!(sent.given_back, ["sha256:answered"]);
    assert!(sent.read_again().contains(&key(B)));
    let newer = saved(&[(A, true), (B, false)]);
    answer_all(&mut data, &sent, 2, &newer);
    answer_reads(&mut driver, &mut data, B, 2, &newer);
    late(&mut data);
    let shown = Driver::level_reads(&data)
        .shown(&data.settings, &key(B))
        .unwrap();
    assert_eq!(shown.base_generation, 2, "the newer read stands");
    press_stale(
        &mut driver,
        &mut data,
        &drawn,
        "the file before the save, after the newer read",
    );
    assert_eq!(edits(&data), BTreeMap::from([(key(B), held)]));
    take_watch(&mut data, announced_change(None, None, 2));
    answer_reads(&mut driver, &mut data, B, 2, &newer);
    fresh_review_applies(&mut driver, &mut data, B, 2, &old_plan);
}
