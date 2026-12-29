//! The Generated media section and its rule dialog, driven through the app
//! with the settings calls and media checks recorded, not sent: where the
//! section sits, what it lists and offers for each shape of the status and
//! each state of the accepted settings, and how the dialog's presses stage
//! the draft, from one window or two. The settings and status are the
//! published samples (`fixtures/budget-media-v1.5`,
//! `fixtures/settings-declaration-v2`); nothing is saved.

use std::time::Instant;

use alfonso_core::gate::Gate;
use alfonso_core::panes::spending::editors::OPEN_ELSEWHERE;
use alfonso_core::panes::spending::media::editor::ModeChoice;
use alfonso_core::panes::spending::media::list::{CHECK_NOT_OFFERED, REMOVING, Slot, UNSAVED};
use alfonso_core::panes::spending::media::view::Who;
use alfonso_core::panes::spending::media::{Covers, MediaKind, PATH, RuleTarget};
use alfonso_core::panes::spending::{LIST_UNREAD, settings as limits};
use alfonso_core::wire::Link;
use alfonso_core::wire::settings::{Schema, Show, decode_schema};
use alfonso_core::wire::spend_limits::{self, MediaRule, Sent};
use rune::{Runtime, Tx};
use serde_json::{Value, json};

use super::super::budget_media_edit as edit;
use super::*;
use crate::dialog::Dialog;
use crate::dialog::budget::{Opened, media as dialog};
use crate::panes::settings::{SpendingPicture, spending_scene};
use crate::screen_tests::{click, rect_of, settle, window_of};
use crate::shown::Shown;
use crate::source::settings_reads::Request;

/// The published rules (`fixtures/budget-media-v1.5`).
pub(crate) fn published() -> Value {
    let settings: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/budget-media-v1.5/settings.json"
    ))
    .unwrap();
    settings["spend_limits"]["media"].clone()
}

/// The Spending Tracker's published declaration, which takes the media
/// list (`fixtures/settings-declaration-v2`).
fn declared() -> Schema {
    schema_of(include_bytes!(
        "../../../fixtures/settings-declaration-v2/schema.json"
    ))
}

/// The later declaration, in which all computers may share the media list and
/// what happens at a limit.
fn shareable() -> Schema {
    schema_of(include_bytes!(
        "../../../fixtures/settings-declaration-v4/schema.json"
    ))
}

fn schema_of(published: &[u8]) -> Schema {
    let schema: Value = serde_json::from_slice(published).unwrap();
    decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": limits::MODULE,
            "schema_digest": "sha256:settings-declaration",
            "schema": schema
        }))
        .unwrap(),
    )
    .unwrap()
}

/// What the status says of media rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Status {
    /// An older Spending Tracker: no `media`.
    Absent,
    /// `media` sent as something other than a list.
    Unreadable,
    /// The published status's list.
    Rules,
}

/// A published Spending Tracker sample is the operation's body; the daemon
/// sends it wrapped in `{"result": …}`, which is the shape read here.
pub(crate) fn wrapped(body: &[u8]) -> Vec<u8> {
    let body: Value = serde_json::from_slice(body).expect("a published sample");
    serde_json::to_vec(&json!({ "result": body })).unwrap()
}

/// The published status's media rules.
pub(crate) fn status_rules() -> Sent<spend_limits::Listed<MediaRule>> {
    let (status, _) = spend_limits::status_reply(&wrapped(include_bytes!(
        "../../../fixtures/budget-media-v1.5/status.reply.json"
    )))
    .expect("the published status reads");
    status.media
}

/// Sets what the status's read says of media rules, `revision` on top.
pub(crate) fn set_status(s: &mut App, media: Status, revision: Option<u64>) {
    let sent = match media {
        Status::Absent => Sent::Absent,
        Status::Unreadable => Sent::Unreadable,
        Status::Rules => status_rules(),
    };
    Shown::apply(&mut s.data.spending, |held| {
        if let Some(Ok(read)) = &mut held.read {
            read.status.media = sent;
            if let Some(revision) = revision {
                read.status.revision = revision;
            }
        }
        true
    });
}

/// Budgets' settings as this computer's user settings hold them, the
/// media list `media` among them unless it is none, at `generation`.
pub(crate) fn install(s: &mut App, media: Option<&Value>, generation: u64) {
    let mut user = json!({"spend_limits": {"overall": {"month_usd": 100}}});
    let mut sources = json!({"/spend_limits/overall/month_usd": "user"});
    if let Some(media) = media {
        user["spend_limits"]["media"] = media.clone();
        sources[PATH] = json!("user");
    }
    let show = |effective: &Value, sources: Value, layers: Value| -> Show {
        serde_json::from_value(json!({
            "module_id": limits::MODULE, "base_generation": generation, "stamped": true,
            "effective": effective, "sources": sources, "layers": layers
        }))
        .unwrap()
    };
    let default = json!({"layer": "default", "document": {}});
    let shown = show(
        &user,
        sources,
        json!([default, {"layer": "user", "document": user}]),
    );
    let mut above = show(&json!({}), json!({}), json!([default]));
    above.through = Some("fleet".into());
    s.data
        .settings
        .schemas
        .insert(limits::MODULE.into(), Ok(declared()));
    crate::source::settings_reads::Driver::sample_shows(&mut s.data, &limits::key(), shown, above);
}

/// The window, or two, on Budgets over those settings and that status,
/// whose gates let a real press through and whose settings calls and
/// media checks are recorded.
pub(crate) struct Bench {
    pub(crate) rt: Runtime<App>,
    b: Option<String>,
}

pub(crate) fn bench(saved: Option<Value>, media: Status, second: bool) -> Bench {
    let mut rt = window_of((1440., 900.));
    rt.update(|s, _| {
        s.settings_reads.calls = Some(Vec::new());
        s.settings_reads.now = Some(Instant::now());
        Shown::quiet(&mut s.data.media_check).calls = Some(Vec::new());
        *s.data.link = Link::Connected {
            modules: 5,
            ready: 5,
        };
        spending_scene(s, SpendingPicture::Set);
    });
    settle(&mut rt, 2);
    let b = second.then(|| {
        crate::windows::let_tests_open_windows();
        rt.update(crate::windows::new_window);
        settle(&mut rt, 2);
        rt.shared_window_keys()[0].to_owned()
    });
    let mut bench = Bench { rt, b };
    if bench.b.is_some() {
        bench.in_b(|s, tx| s.open_view("Analytics", tx));
    }
    bench.rt.update(|s, _| {
        let now = crate::gate::now(s);
        for window in s.windows.iter_mut() {
            *window.gate = Gate::settled(now);
        }
    });
    bench.all();
    bench.rt.update(move |s, _| {
        spending_scene(s, SpendingPicture::Set);
        install(s, saved.as_ref(), 1);
        set_status(s, media, None);
    });
    bench.all();
    bench
        .rt
        .update(|s, _| s.settings_reads.calls.as_mut().unwrap().clear());
    bench
}

impl Bench {
    pub(crate) fn in_a<R>(&mut self, act: impl FnOnce(&mut App, &mut Tx) -> R) -> R {
        let mut out = None;
        self.rt.update(|s, tx| out = Some(act(s, tx)));
        out.expect("the handler ran")
    }

    pub(crate) fn in_b<R>(&mut self, act: impl FnOnce(&mut App, &mut Tx) -> R) -> R {
        let b = self.b.clone().expect("a second window");
        self.rt
            .with_window(&b, |window| {
                let mut out = None;
                window.update(|s, tx| out = Some(act(s, tx)));
                out.expect("the handler ran")
            })
            .expect("B is open")
    }

    /// Lets every window poll and draw.
    pub(crate) fn all(&mut self) {
        settle(&mut self.rt, 3);
        if let Some(b) = self.b.clone() {
            self.rt.with_window(&b, |window| settle(window, 3));
        }
    }

    pub(crate) fn state(&self) -> &App {
        &self.rt.state
    }

    pub(crate) fn a(&self) -> WindowId {
        self.rt.state.windows.first_id()
    }

    pub(crate) fn b(&self) -> WindowId {
        self.rt.state.windows.ids()[1]
    }

    pub(crate) fn pane(&self, window: WindowId) -> u64 {
        super::super::budget_edit::pane_of(&self.rt.state, window).expect("Analytics is shown")
    }

    /// Presses the control keyed `key` in the first window, as a pointer.
    pub(crate) fn click(&mut self, key: &str) {
        let rect = rect_of(&self.rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
        click(&mut self.rt, rect);
        self.all();
    }

    /// The plans asked for so far.
    fn plans(&self) -> usize {
        self.state()
            .settings_reads
            .calls
            .as_deref()
            .unwrap()
            .iter()
            .filter(|call| matches!(call, Request::LevelPlan { .. }))
            .count()
    }

    fn media_record(&self) -> Option<Record> {
        record(self.state())
    }

    /// The window's dialog on top, as Budgets opened it.
    fn top(&self, window: WindowId) -> Option<&Opened> {
        match &*self.state().windows.get(window).dialog {
            Some(Dialog::Budget(opened)) => Some(opened),
            _ => None,
        }
    }

    fn ticket(&self, window: WindowId) -> Option<alfonso_core::panes::spending::editors::Ticket> {
        match self.top(window)? {
            Opened::Media(form) => Some(form.ticket),
            _ => None,
        }
    }
}

/// An Alfonso of the sample fleet, which this computer lists.
fn listed_alfonso(s: &App) -> String {
    crate::panes::settings::with_spending_inputs(s, |inputs| inputs.agents[0].id.clone())
}

/// Picks a new rule's every choice in the dialog open in window A.
fn choose(bench: &mut Bench, covers: Covers, mode: ModeChoice, amount: Option<&str>) {
    let a = bench.a();
    let ticket = bench.ticket(a).expect("the media dialog is open in A");
    let agent = listed_alfonso(bench.state());
    let amount = amount.map(str::to_owned);
    bench.in_a(move |s, tx| {
        edit::pick_who(s, ticket, Who::Alfonso, tx);
        edit::pick(s, ticket, tx, |choices| {
            choices.target = Some(RuleTarget::Alfonso(agent));
            choices.covers = Some(covers);
            choices.mode = Some(mode);
        });
        if let Some(amount) = amount {
            edit::typed(s, a, ticket, amount);
        }
    });
    bench.all();
}

#[test]
fn generated_media_sits_after_overall_and_lists_rules_in_settings_order() {
    let bench = bench(Some(published()), Status::Rules, false);
    let keys = super::super::budgets::line_keys(bench.state());
    let at = |key: &str| {
        keys.iter()
            .position(|line| line == key)
            .unwrap_or_else(|| panic!("{key} in {keys:?}"))
    };
    assert!(at("head-overall") < at("head-media"), "{keys:?}");
    assert!(at("head-media") < at("head-alfonsos"), "{keys:?}");
    let rules: Vec<&str> = keys
        .iter()
        .filter_map(|key| key.strip_prefix("media-rule-"))
        .collect();
    assert_eq!(
        rules,
        [
            "agent-videos",
            "project-media",
            "workspace-images",
            "speech",
            "transcription",
            "music"
        ]
    );
    assert_eq!(keys[at("media-rule-music") + 1], "media-default");
    // The section keeps the rows the page had: the ordinary amounts stay.
    assert!(keys.iter().any(|key| key == "row-overall"), "{keys:?}");
}

#[test]
fn each_status_shape_and_settings_state_offers_only_what_it_can() {
    for media in [Status::Absent, Status::Unreadable, Status::Rules] {
        for pair in [true, false] {
            let mut bench = bench(Some(published()), media, false);
            if !pair {
                bench.rt.update(|s, _| {
                    Shown::apply(&mut s.data.settings, |state| {
                        state.show_pairs.remove(&limits::key()).is_some()
                    });
                });
                bench.all();
            }
            let case = format!("{media:?}, settings read: {pair}");
            let shown = shown(bench.state());
            let section = &shown.section;
            // The default row only under a list the status sent.
            assert_eq!(
                section.default_row.is_some(),
                media == Status::Rules,
                "{case}"
            );
            assert_eq!(
                section.notice,
                (media == Status::Unreadable).then_some(LIST_UNREAD),
                "{case}"
            );
            match media {
                Status::Rules => assert_eq!(section.check, Ok(()), "{case}"),
                Status::Absent => assert_eq!(section.check, Err(CHECK_NOT_OFFERED), "{case}"),
                Status::Unreadable => assert_eq!(section.check, Err(LIST_UNREAD), "{case}"),
            }
            assert_eq!(section.add.is_ok(), pair, "{case}");
            // Saved rules are listed without balances where the status
            // can't give them; read-only reported rules where the settings
            // can't take a change.
            for row in &section.rows {
                if media != Status::Rules {
                    assert!(row.balance.is_none(), "{case}: {row:?}");
                }
                assert_eq!(row.slot == Slot::Edit(Ok(())), pair, "{case}: {row:?}");
            }
            let pane = bench.pane(bench.a());
            // An off control, pressed anyway, sends and opens nothing.
            bench.in_a(move |s, tx| {
                edit::open(s, pane, None, tx);
                crate::dialog::budget::check::open(s, pane, tx);
            });
            bench.all();
            let top = bench.top(bench.a()).map(|opened| match opened {
                Opened::Media(_) => "media",
                Opened::Check(_) => "check",
                _ => "other",
            });
            let expected = match (pair, media == Status::Rules) {
                (true, _) => Some("media"),
                (false, true) => Some("check"),
                (false, false) => None,
            };
            assert_eq!(top, expected, "{case}");
            assert!(
                bench
                    .state()
                    .data
                    .media_check
                    .calls
                    .as_deref()
                    .unwrap()
                    .is_empty(),
                "{case}"
            );
            assert_eq!(bench.plans(), 0, "{case}");
            assert!(bench.media_record().is_none(), "{case}");
        }
    }
}

#[test]
fn a_one_off_balance_shows_only_under_its_saved_start() {
    // The published status reports agent-videos with the start the
    // published settings hold: its balance shows.
    let bench = bench(Some(published()), Status::Rules, false);
    let shown = shown(bench.state());
    let row = |id: &str| {
        shown
            .section
            .rows
            .iter()
            .find(|row| row.id == id)
            .cloned()
            .unwrap()
    };
    assert!(row("agent-videos").balance.is_some());
    assert!(row("project-media").balance.is_some());
    assert!(row("speech").balance.is_none() && !row("speech").unavailable);
    // Saved with another start: the same rule shows no amount, never zero.
    let mut moved = published();
    moved[0]["mode"]["since_ms"] = json!(1_767_340_860_000_i64);
    let bench = super::tests::bench(Some(moved), Status::Rules, false);
    let shown = super::shown(bench.state());
    let videos = shown
        .section
        .rows
        .iter()
        .find(|row| row.id == "agent-videos")
        .unwrap();
    assert!(videos.balance.is_none() && videos.unavailable, "{videos:?}");
}

#[test]
fn open_choices_typing_and_cancel_change_nothing_and_done_stages_then_reviews() {
    let mut bench = bench(Some(published()), Status::Rules, false);
    let a = bench.a();
    let pane = bench.pane(a);
    bench.click(&add_key(pane));
    let ticket = bench.ticket(a).expect("Add rule… opens the media dialog");
    choose(
        &mut bench,
        Covers::Only(MediaKind::Music),
        ModeChoice::Once,
        Some("20"),
    );
    assert!(bench.media_record().is_none(), "choices stage nothing");
    assert_eq!(bench.plans(), 0);
    // Cancel leaves the draft as it was, and the dialog goes everywhere.
    bench.click(dialog::CANCEL);
    crate::dialog::discard::let_go(&mut bench.rt);
    assert!(bench.top(a).is_none());
    assert!(
        super::super::budget_edit::editors(bench.state())
            .media()
            .is_none()
    );
    assert!(bench.media_record().is_none());
    // A press for the dialog that closed does nothing.
    bench.in_a(move |s, tx| edit::done(s, ticket, tx));
    assert!(bench.media_record().is_none());
    // Opened again, chosen again, Done stages one rule and opens Review.
    bench.click(&add_key(pane));
    choose(
        &mut bench,
        Covers::Only(MediaKind::Music),
        ModeChoice::Once,
        Some("20"),
    );
    bench.click(dialog::DONE);
    let record = bench.media_record().expect("Done stages the rule");
    assert_eq!(record.changes().len(), 1);
    let id = record.changes()[0].id.clone();
    match bench.top(a) {
        Some(Opened::Review { media, .. }) => assert_eq!(media.as_deref(), Some(id.as_str())),
        _ => panic!("Done opens Review"),
    }
    assert_eq!(bench.plans(), 1, "Review asks for one plan");
    let reviews = reviews(bench.state());
    assert_eq!(reviews.len(), 1);
    assert_eq!(
        reviews[0].current,
        alfonso_core::panes::spending::media::NO_RULE
    );
    // The list holds the staged rule after the saved ones, not saved yet,
    // with no balance.
    let shown = shown(bench.state());
    let last = shown.section.rows.last().unwrap();
    assert_eq!(
        (last.id.as_str(), last.mark()),
        (id.as_str(), Some(UNSAVED))
    );
    assert!(last.balance.is_none());
    // Back opens the dialog again on the staged rule, as staged.
    bench.click(crate::dialog::budget::BACK);
    let ticket = bench.ticket(a).expect("Back opens the media dialog again");
    let dialog = super::super::budget_edit::editors(bench.state())
        .media()
        .unwrap();
    assert_eq!(dialog.rule.as_deref(), Some(id.as_str()));
    assert_eq!(dialog.choices.mode, Some(ModeChoice::Once));
    match bench.top(a) {
        Some(Opened::Media(form)) => {
            assert_eq!(form.ticket, ticket);
            assert_eq!(form.amount.text, "20.00");
        }
        _ => panic!("the media dialog is on top"),
    }
    // Done with nothing changed stages nothing more and opens no review.
    let plans = bench.plans();
    bench.click(dialog::DONE);
    assert!(bench.top(a).is_none());
    assert_eq!(bench.media_record(), Some(record));
    assert_eq!(bench.plans(), plans);
}

#[test]
fn remove_stages_a_removal_and_undo_brings_back_only_that_rule() {
    let mut bench = bench(Some(published()), Status::Rules, false);
    let a = bench.a();
    let pane = bench.pane(a);
    // An ordinary change beside it, which no media press takes back.
    let overall = alfonso_core::panes::spending::Scope::Overall;
    let scope = overall.clone();
    bench.in_a(move |s, tx| super::super::budget_edit::open_row(s, pane, &scope, tx));
    let held = super::super::budget_edit::buffer(bench.state(), a, &overall)
        .expect("the overall row is open")
        .ticket;
    let scope = overall.clone();
    bench.in_a(move |s, tx| {
        let month = super::super::budget_edit::MONTH;
        super::super::budget_edit::typed(s, a, &scope, held, month, "90".into());
        super::super::budget_edit::done(s, pane, &scope, held, tx);
    });
    bench.all();
    bench.click(&slot_key(pane, "speech"));
    assert!(bench.ticket(a).is_some(), "Edit opens the media dialog");
    bench.click(dialog::REMOVE);
    let record = bench.media_record().expect("Remove… stages the removal");
    assert_eq!(record.changes().len(), 1);
    assert!(record.changes()[0].after.is_none());
    assert!(
        matches!(bench.top(a), Some(Opened::Review { media: None, .. })),
        "Remove… opens Review"
    );
    assert_eq!(reviews(bench.state()).len(), 1);
    // Back closes the review and keeps the draft.
    bench.click(crate::dialog::budget::BACK);
    assert!(bench.top(a).is_none());
    let shown = shown(bench.state());
    let speech = shown
        .section
        .rows
        .iter()
        .find(|row| row.id == "speech")
        .unwrap();
    assert_eq!(speech.mark(), Some(REMOVING));
    assert!(matches!(speech.slot, Slot::Undo(Ok(()))));
    // An Undo drawn over another draft does nothing.
    bench.in_a(move |s, tx| edit::undo(s, pane, "speech", None, tx));
    assert!(bench.media_record().is_some());
    bench.click(&slot_key(pane, "speech"));
    assert!(
        bench.media_record().is_none(),
        "Undo restores the saved rule"
    );
    let held = bench
        .state()
        .data
        .settings
        .drafts
        .get(&limits::key())
        .map(|draft| draft.held().len());
    assert_eq!(held, Some(1), "the ordinary change stays");
}

#[test]
fn one_window_owns_the_media_dialog_and_another_window_can_take_it_after() {
    let mut bench = bench(Some(published()), Status::Rules, true);
    let (a, b) = (bench.a(), bench.b());
    let pane_a = bench.pane(a);
    let pane_b = bench.pane(b);
    bench.click(&add_key(pane_a));
    assert!(bench.ticket(a).is_some());
    assert_eq!(
        edit::blocked(bench.state(), b).as_deref(),
        Some(OPEN_ELSEWHERE)
    );
    // B's press, drawn before or after, opens nothing and moves nothing.
    bench.in_b(move |s, tx| edit::open(s, pane_b, None, tx));
    bench.all();
    assert!(bench.top(b).is_none());
    assert!(bench.ticket(a).is_some());
    // Closing A's window gives the dialog up; so does closing the dialog.
    bench.click(dialog::CANCEL);
    assert_eq!(edit::blocked(bench.state(), b), None);
    bench.in_b(move |s, tx| edit::open(s, pane_b, Some("speech"), tx));
    bench.all();
    assert!(bench.ticket(b).is_some());
    assert!(bench.media_record().is_none());
}

#[test]
fn a_dialog_covered_by_another_acts_on_nothing() {
    let mut bench = bench(Some(published()), Status::Rules, false);
    let a = bench.a();
    let pane = bench.pane(a);
    bench.click(&slot_key(pane, "speech"));
    let ticket = bench.ticket(a).expect("the media dialog is open");
    bench.in_a(|s, _| {
        let window = s.windows.first_id();
        s.cover_with_reader(window, Dialog::SettingsChange, None);
    });
    bench.in_a(move |s, tx| {
        edit::pick(s, ticket, tx, |choices| {
            choices.mode = Some(ModeChoice::Day)
        });
        edit::remove(s, ticket, tx);
        edit::done(s, ticket, tx);
    });
    let dialog = super::super::budget_edit::editors(bench.state())
        .media()
        .expect("the covered dialog keeps what it holds");
    assert_eq!(dialog.choices.mode, Some(ModeChoice::Ask));
    assert!(bench.media_record().is_none());
    assert_eq!(bench.plans(), 0);
    // On top again, it is the same dialog.
    bench.in_a(|s, _| {
        let window = s.windows.first_id();
        s.close_dialog(window);
    });
    assert_eq!(bench.ticket(a), Some(ticket));
}

#[test]
fn a_refreshed_saved_list_closes_the_dialog_and_its_presses_do_nothing() {
    let mut bench = bench(Some(published()), Status::Rules, false);
    let a = bench.a();
    let pane = bench.pane(a);
    bench.click(&slot_key(pane, "speech"));
    let ticket = bench.ticket(a).expect("the media dialog is open");
    bench.in_a(move |s, tx| {
        edit::pick(s, ticket, tx, |choices| {
            choices.mode = Some(ModeChoice::Day)
        });
        edit::typed(s, s.windows.first_id(), ticket, "4".into());
    });
    // A newer read of the settings, with the list changed under the dialog.
    let mut changed = published();
    changed.as_array_mut().unwrap().pop();
    bench.rt.update(move |s, _| install(s, Some(&changed), 2));
    bench.in_a(move |s, tx| edit::done(s, ticket, tx));
    bench.all();
    assert!(bench.media_record().is_none(), "nothing is staged");
    assert!(bench.top(a).is_none(), "the dialog over an old list closes");
    assert_eq!(bench.plans(), 0);
}

#[test]
fn add_rule_answers_the_keyboard_and_says_why_it_is_off() {
    let mut bench = bench(Some(published()), Status::Rules, false);
    let a = bench.a();
    let pane = bench.pane(a);
    let key = add_key(pane);
    bench.in_a(move |_, tx| crate::ui::focus(tx, key));
    bench.all();
    crate::screen_tests::press_return(&mut bench.rt, false);
    bench.all();
    assert!(
        bench.ticket(a).is_some(),
        "Return on Add rule… opens the dialog"
    );
    bench.click(dialog::CANCEL);
    // Without the accepted settings, Add rule… is off and says why.
    bench.rt.update(|s, _| {
        Shown::apply(&mut s.data.settings, |state| {
            state.show_pairs.remove(&limits::key()).is_some()
        });
    });
    bench.all();
    let why = shown(bench.state())
        .section
        .add
        .expect_err("the list can't change unread");
    let spoken = format!(
        "{}, {why}",
        alfonso_core::panes::spending::media::view::ADD_RULE
    );
    // An off control isn't one the keyboard reaches, but a screen reader
    // still reads it with why.
    let said = |label: &str| {
        bench
            .rt
            .elements()
            .into_iter()
            .any(|element| element.label.as_deref() == Some(label) && !element.exiting)
    };
    assert!(said(&spoken), "{spoken}");
    assert!(
        crate::screen_tests::labelled(&bench.rt, alfonso_core::panes::spending::media::view::CHECK)
            .is_some()
    );
}

/// One plan row of the Spending Tracker's settings.
fn plan_row(old: Value, new: Value) -> Value {
    json!({
        "module_id": limits::MODULE, "project_id": null, "path": PATH,
        "old": {"kind": "value", "value": old}, "old_source": "user",
        "new": {"kind": "value", "value": new}, "new_source": "user",
        "apply": "live", "reasons": []
    })
}

/// The daemon's plan with `rows`, built on the pinned plan-edit sample
/// (`fixtures/config-settings-v1/plan-edit.json`) made over to the Spending
/// Tracker.
fn plan_of(rows: Value) -> alfonso_core::wire::settings::PlanView {
    let mut body: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/config-settings-v1/plan-edit.json"
    ))
    .unwrap();
    let changeset = &mut body["reply"]["view"]["plan"]["changeset"];
    changeset["apply_plan"]["edit_plan"]["write_back"][0]["module_id"] = json!(limits::MODULE);
    changeset["fields"] = rows;
    alfonso_core::wire::settings::decode_plan(&serde_json::to_vec(&body["reply"]).unwrap()).unwrap()
}

#[test]
fn done_reviews_and_one_apply_press_saves_once() {
    let _ = crate::gate::take_authorized();
    let mut bench = bench(Some(published()), Status::Rules, false);
    let a = bench.a();
    let pane = bench.pane(a);
    bench.click(&add_key(pane));
    choose(
        &mut bench,
        Covers::Only(MediaKind::Image),
        ModeChoice::Ask,
        None,
    );
    bench.click(dialog::DONE);
    let id = bench
        .state()
        .settings_reads
        .calls
        .as_deref()
        .unwrap()
        .iter()
        .find_map(|call| match call {
            Request::LevelPlan { id, .. } => Some(id.clone()),
            _ => None,
        })
        .expect("Review asks for its plan");
    let held = match &bench.state().data.settings.drafts[&limits::key()]
        .held()
        .iter()
        .find(|edit| edit.path == PATH)
        .unwrap()
        .action
    {
        alfonso_core::wire::settings::EditAction::Set(list) => list.clone(),
        alfonso_core::wire::settings::EditAction::Remove => panic!("the list is set whole"),
    };
    let plan = plan_of(json!([plan_row(published(), held)]));
    let answered = id.clone();
    bench.rt.update(move |s, _| {
        crate::source::settings_reads::take_level_plan(
            &mut s.data,
            &answered,
            alfonso_core::panes::settings::review::PlanAnswer::Plan(plan),
        )
    });
    bench.all();
    bench.click(crate::dialog::budget::APPLY);
    // A second press of the same Apply sends nothing more.
    if rect_of(&bench.rt, crate::dialog::budget::APPLY).is_some() {
        bench.click(crate::dialog::budget::APPLY);
    }
    let applies = bench
        .state()
        .settings_reads
        .calls
        .as_deref()
        .unwrap()
        .iter()
        .filter(|call| matches!(call, Request::LevelApply { .. }))
        .count();
    assert_eq!(applies, 1);
    assert_eq!(
        bench.plans(),
        1,
        "Apply of a rule that asks needs no second plan"
    );
}

/// All computers may share the list of media rules, and none does here: a rule
/// for this computer alone is reviewed as it was before lists could be shared
/// (issue #69).
#[test]
fn a_rule_for_one_computer_is_reviewed_where_all_could_share_the_list() {
    let mut bench = bench(Some(published()), Status::Rules, false);
    bench.rt.update(|s, _| {
        let schemas = &mut s.data.settings.schemas;
        schemas.insert(limits::MODULE.into(), Ok(shareable()));
    });
    bench.all();
    let a = bench.a();
    let pane = bench.pane(a);
    bench.click(&add_key(pane));
    choose(
        &mut bench,
        Covers::Only(MediaKind::Image),
        ModeChoice::Ask,
        None,
    );
    bench.click(dialog::DONE);
    assert!(matches!(bench.top(a), Some(Opened::Review { .. })));
    assert_eq!(bench.plans(), 1, "Review asks for its plan");
}

/// A change that can't be checked opens no review. The bar says so, and the
/// button stays, for after the next change.
#[test]
fn the_bar_says_why_review_opened_nothing() {
    let mut bench = bench(Some(published()), Status::Rules, false);
    let a = bench.a();
    let pane = bench.pane(a);
    bench.rt.update(|s, _| {
        let key = limits::key();
        let month = json!({"month_usd": 90});
        let set = alfonso_core::wire::settings::EditAction::Set(month);
        let mut forms = s.data.settings.draft_forms(&key).unwrap();
        assert!(forms.stage("/spend_limits/overall", set));
        // From now on its periods are shared one by one, and an edit around
        // them can't be checked.
        let schemas = &mut s.data.settings.schemas;
        schemas.insert(limits::MODULE.into(), Ok(shareable()));
    });
    bench.all();
    let why = alfonso_core::panes::settings::words::PLAN_UNVERIFIED;
    let says = |bench: &Bench| crate::screen_tests::top_of(&bench.rt, why).is_some();
    assert!(!says(&bench));
    bench.click(&super::super::budget_draw::review_key(pane));
    assert!(bench.top(a).is_none());
    assert_eq!(bench.plans(), 0);
    assert!(says(&bench));
}

/// A rule the draft removes shows Undo in its Edit's place, as an outlined
/// command at the row's height in the shared face, whole in sight. Return
/// on it brings the saved rule back from this window alone: the draft
/// loses the removal, the rule shows Edit again, and nothing is sent to
/// the Spending Tracker or the media check.
#[test]
fn undo_wears_the_shared_face_and_restores_the_rule_without_sending() {
    use crate::panes::analytics::commands_tests::row_plain_faults;

    let mut bench = bench(Some(published()), Status::Rules, false);
    let a = bench.a();
    let pane = bench.pane(a);
    let key = slot_key(pane, "speech");
    bench.click(&key);
    bench.click(dialog::REMOVE);
    bench.click(crate::dialog::budget::BACK);
    assert!(bench.top(a).is_none(), "Back closes the review");
    assert!(bench.media_record().is_some(), "the removal is staged");
    let shown_key = key.clone();
    bench.in_a(move |_, tx| tx.scroll_into_view(shown_key));
    bench.all();
    let faults = row_plain_faults(&bench.rt, &key, list::UNDO);
    assert!(faults.is_empty(), "{}", faults.join("\n"));

    let sent = |bench: &Bench| {
        bench
            .state()
            .settings_reads
            .calls
            .as_deref()
            .map(<[_]>::len)
    };
    let before = sent(&bench);
    let focus = key.clone();
    bench.in_a(move |_, tx| tx.focus(focus, true));
    bench.all();
    bench.rt.key(rune::KeyEvent {
        key: rune::Key::Enter,
        mods: rune::Mods::default(),
    });
    bench.all();

    assert!(
        bench.media_record().is_none(),
        "Undo restores the saved rule"
    );
    let shown = shown(bench.state());
    let speech = shown
        .section
        .rows
        .iter()
        .find(|row| row.id == "speech")
        .unwrap();
    assert_eq!(speech.mark(), None);
    assert!(matches!(speech.slot, Slot::Edit(Ok(()))));
    assert_eq!(
        sent(&bench),
        before,
        "Undo sends nothing to the Spending Tracker"
    );
    assert!(
        bench
            .state()
            .data
            .media_check
            .calls
            .as_deref()
            .unwrap()
            .is_empty(),
        "Undo asks for no media check"
    );
    let faults = row_plain_faults(&bench.rt, &key, list::EDIT);
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}
