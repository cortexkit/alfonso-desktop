//! What keeps Alfonso open once CortexKit's service has restarted, one test
//! for each kind of thing, and what the notice, the bars and the button do.
//! The restart is set by hand here; with a stand-in for the service it is
//! played in `source::connection::check_tests::reopen::restarted`. Nothing
//! here runs `ck`.

use std::cell::RefCell;
use std::rc::Rc;

use alfonso_core::gate::Gate;
use rune::{Runtime, Shell};
use serde_json::{Value, json};

use super::*;
use crate::module_health::recovery::{DOCTOR, PRIMARY};
use crate::placement::foreground::HANDED_ON;
use crate::screen_tests::{click, let_pass, rect_of, settle, top_of, window_of};
use crate::source::app_update::{Answer, Runner};
use crate::voice::VoiceBox;

/// Writes down what the app asks of `ck`, in its place.
#[derive(Default)]
pub(crate) struct Asked {
    again: RefCell<Vec<Answer>>,
    at_quit: RefCell<usize>,
}

impl Runner for Asked {
    fn restart(&self, answer: Answer) {
        self.again.borrow_mut().push(answer);
    }

    fn at_quit(&self) {
        *self.at_quit.borrow_mut() += 1;
    }
}

impl Asked {
    pub(crate) fn stand_in(s: &mut App) -> Rc<Self> {
        let asked = Rc::new(Self::default());
        Shown::quiet(&mut s.app_update).stand_in(asked.clone());
        asked
    }

    /// How often the app asked to be opened again.
    pub(crate) fn count(&self) -> usize {
        self.again.borrow().len()
    }

    /// How often it asked for a waiting version as it closed.
    pub(crate) fn at_quit(&self) -> usize {
        *self.at_quit.borrow()
    }

    /// `ck` answers the newest question with `line`, or with nothing.
    pub(crate) fn answer(&self, line: Option<&Value>) {
        let line = line.map(|line| serde_json::to_vec(line).unwrap());
        self.again.borrow().last().expect("ck was asked").give(line);
    }
}

pub(crate) fn state(state: &str) -> Value {
    json!({"schema": "ck.app.place/v1", "state": state, "version": null,
           "reopened": false, "reason": null, "sentence": "ck's own words."})
}

/// The service has known this copy for long enough, whatever the window's
/// clock says.
pub(crate) fn recognised_a_minute_ago(s: &mut App) {
    let since = crate::gate::now(s).checked_sub(rules::RECOGNISED_FOR);
    clock(s).recognised = Some(since.expect("the computer has run for a minute"));
}

/// The service restarts under `rt`, whose copy it had recognised for long
/// enough, and doesn't recognise it any more.
pub(crate) fn restart(rt: &mut Runtime<App>) -> Rc<Asked> {
    let asked = recognised(rt);
    forgets(rt);
    asked
}

/// The service has recognised this copy for long enough.
fn recognised(rt: &mut Runtime<App>) -> Rc<Asked> {
    let mut asked = None;
    rt.update(|s, _| {
        asked = Some(Asked::stand_in(s));
        s.data.recognised = true;
    });
    settle(rt, 1);
    let_pass(rt, 60.);
    asked.unwrap()
}

/// The service comes back and doesn't recognise it any more.
fn forgets(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        *s.data.link = Link::Recovery(Recovery::Installed);
        let now = crate::gate::now(s);
        for window in s.windows.iter_mut() {
            *window.gate = Gate::settled(now);
        }
    });
    settle(rt, 3);
    let _ = crate::gate::take_authorized();
}

/// The person presses nothing for as long as Alfonso waits for that.
pub(crate) fn rests(rt: &mut Runtime<App>) {
    let_pass(rt, rules::IDLE_FOR.as_secs_f64());
    settle(rt, 3);
}

fn says(rt: &Runtime<App>, words: &str) -> bool {
    top_of(rt, words).is_some()
}

pub(crate) fn quits(rt: &Runtime<App>) -> bool {
    rt.shell_request == Some(Shell::Quit)
}

/// `one` keeps the windows open after a restart and is named, and once
/// `finish` ends it Alfonso opens again without a press.
#[track_caller]
pub(crate) fn holds_until(
    rt: &mut Runtime<App>,
    one: Unfinished,
    finish: impl FnOnce(&mut Runtime<App>),
) {
    let asked = restart(rt);
    settle(rt, 3);
    assert_eq!(rt.state.restarted.unfinished, std::slice::from_ref(&one));
    assert!(stands(&rt.state) && super::super::shows(&rt.state).is_none());
    assert_eq!((asked.count(), quits(rt)), (0, false), "{one:?}");
    finish(rt);
    rests(rt);
    assert_eq!(asked.count(), 1, "{one:?} is finished");
    asked.answer(Some(&state("nothing")));
    settle(rt, 3);
    assert!(quits(rt), "{one:?}");
    assert!(crate::gate::take_authorized().is_empty(), "nobody pressed");
}

/// [`holds_until`], where the notice names the thing in this window.
#[track_caller]
fn is_named_until(rt: &mut Runtime<App>, one: Unfinished, finish: impl FnOnce(&mut Runtime<App>)) {
    let words = one.words();
    holds_until(rt, one.clone(), |rt| {
        assert!(says(rt, rules::TITLE), "{one:?}");
        assert!(says(rt, &words), "{words}");
        assert_eq!(rect_of(rt, OPEN_AGAIN).is_some(), !one.at_work(), "{one:?}");
        finish(rt);
    });
}

/// What the app does as Rune says that it quits, and what is then to follow.
fn by_hand(rt: &mut Runtime<App>) -> Option<crate::placement::last_step::Next> {
    rt.update(crate::placement::quit);
    rt.state.window_place.last_step.next_for_test()
}

fn window() -> Runtime<App> {
    let mut rt = window_of((1280., 800.));
    settle(&mut rt, 2);
    rt
}

/// The first Fonso's id.
fn agent(s: &App) -> String {
    crate::rail::order(&s.model, None)[0].id.clone()
}

fn one_loading(s: &App, agent: &str) -> Unfinished {
    Unfinished::Loading {
        place: format!("Chat with {}", s.model.agent(agent).unwrap().name),
        count: 1,
    }
}

/// Adds a file to the message box of `agent`'s chat, which is still being
/// read.
fn stage(s: &mut App, agent: &str, name: &str) {
    let files = s.composer_mut(agent).unwrap().files_mut();
    files.begin_reading(&[name.into()]);
}

/// A folder of a test's own, gone after it.
struct Folder(std::path::PathBuf);

impl Folder {
    fn new(test: &str) -> Self {
        let name = format!("alfonso-reopens-{test}-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A copy opened while no service ran, which keeps its record in `folder`.
/// The service that came then doesn't know it.
fn found_later(folder: &Folder) -> (Runtime<App>, Rc<Asked>) {
    let mut rt = window();
    let mut asked = None;
    rt.update(|s, _| {
        asked = Some(Asked::stand_in(s));
        let now = s.app_clock_ms();
        Shown::quiet(&mut s.app_update).keep_record(&folder.0, now);
        *clock(s) = Clock::default();
        *s.data.link = Link::Unavailable("nothing answers".into());
    });
    settle(&mut rt, 1);
    rt.update(|s, _| *s.data.link = Link::Recovery(Recovery::Installed));
    settle(&mut rt, 3);
    (rt, asked.unwrap())
}

/// The next copy finds no service either, because it crashes each time it has
/// opened Alfonso. That copy stays open and leaves it to the person.
#[test]
fn a_copy_opened_while_no_service_ran_opens_itself_again_once_only() {
    let folder = Folder::new("once");
    let (mut rt, asked) = found_later(&folder);
    assert_eq!(asked.count(), 1);
    asked.answer(Some(&state("nothing")));
    settle(&mut rt, 3);
    assert!(quits(&rt));

    let (rt, asked) = found_later(&folder);
    assert_eq!((asked.count(), quits(&rt)), (0, false));
    assert!(super::super::shows(&rt.state).is_some());
}

/// The person opens Alfonso and at once starts an update of CortexKit, or its
/// service crashes each time it has opened Alfonso: the first copy opens
/// itself again, the next one leaves it to the person.
#[test]
fn a_copy_recognised_for_only_a_moment_opens_itself_again_once_only() {
    let folder = Folder::new("moment");
    let restarted = || {
        let mut rt = window();
        keeps_record(&mut rt, &folder);
        let mut asked = None;
        rt.update(|s, _| {
            asked = Some(Asked::stand_in(s));
            s.data.recognised = true;
        });
        settle(&mut rt, 1);
        let_pass(&mut rt, 10.);
        forgets(&mut rt);
        rests(&mut rt);
        (rt, asked.unwrap())
    };
    let (mut rt, asked) = restarted();
    assert_eq!(asked.count(), 1);
    asked.answer(Some(&state("nothing")));
    settle(&mut rt, 3);
    assert!(quits(&rt));

    let (rt, asked) = restarted();
    assert_eq!((asked.count(), quits(&rt)), (0, false));
    assert!(says(&rt, "CortexKit was restarted"));
}

/// Has `rt` keep its record in `folder`, as the person's own copy does.
fn keeps_record(rt: &mut Runtime<App>, folder: &Folder) {
    rt.update(|s, _| {
        let now = s.app_clock_ms();
        Shown::quiet(&mut s.app_update).keep_record(&folder.0, now);
    });
}

/// `ck` has nothing to put in place, and this copy quits. No time passes, so
/// no frame comes after the one that quits. Returns what the next copy, a few
/// seconds later, reads of this one's windows.
fn closes(rt: &mut Runtime<App>, asked: &Asked, folder: &Folder) -> Option<bool> {
    use crate::state::saved_files::Kept;
    asked.answer(Some(&state("nothing")));
    for _ in 0..4 {
        rt.frame(0.);
    }
    assert!(quits(rt));
    by_hand(rt);
    let now = rt.state.app_clock_ms() + 3_000;
    let next = || Kept::start(&folder.0, "0.1.0", now).windows_left();
    let left = next();
    assert_eq!(next(), None, "it counts for one start");
    left.map(|left| left.active)
}

/// The next copy mustn't come in front of the program the person went to. After
/// their own press they expect it in front.
#[test]
fn a_copy_that_closes_by_itself_notes_whether_the_person_was_in_it() {
    for active in [true, false] {
        let folder = Folder::new(&format!("left-{active}"));
        let mut rt = window();
        rt.window_focus(active);
        keeps_record(&mut rt, &folder);
        let asked = restart(&mut rt);
        rests(&mut rt);
        let before = HANDED_ON.get();
        assert_eq!(closes(&mut rt, &asked, &folder), Some(active));
        assert_eq!(HANDED_ON.get() - before, u32::from(active));
    }

    let folder = Folder::new("left-pressed");
    let mut rt = window();
    rt.window_focus(true);
    keeps_record(&mut rt, &folder);
    let mut asked = None;
    rt.update(|s, _| {
        *s.data.link = Link::Recovery(Recovery::Installed);
        s.restarted.stage = Stage::Page;
        asked = Some(Asked::stand_in(s));
        for_a_press(s);
    });
    settle(&mut rt, 3);
    let before = HANDED_ON.get();
    assert_eq!(closes(&mut rt, &asked.unwrap(), &folder), None);
    assert_eq!(HANDED_ON.get() - before, 1);

    // Nothing opens after an ordinary quit.
    let mut rt = window();
    by_hand(&mut rt);
    assert_eq!(HANDED_ON.get() - before, 1);
}

/// Only the system decides there which window gets the keyboard, and gives it
/// to a new one. So this copy closes when the person is back, or after a time
/// in which it could tell of nothing.
#[test]
fn on_wayland_a_copy_waits_for_the_person_and_a_minute_at_most() {
    let away = || {
        let mut rt = window();
        rt.window_focus(false);
        rt.update(|s, _| Shown::quiet(&mut s.window_place).stand_in_for_wayland());
        rt
    };
    for back in [true, false] {
        let mut rt = away();
        let asked = restart(&mut rt);
        rests(&mut rt);
        let_pass(&mut rt, 45.);
        settle(&mut rt, 3);
        assert_eq!((asked.count(), quits(&rt)), (0, false), "{back}");
        if back {
            rt.window_focus(true);
        } else {
            let_pass(&mut rt, 15.);
        }
        settle(&mut rt, 3);
        assert_eq!(asked.count(), 1, "{back}");
    }

    // What the person's own update brings doesn't wait for them.
    use crate::dialog::update::scenes::{RESTARTING, RUN, run};
    let mut rt = away();
    rt.update(|s, _| {
        run(s, RUN, RESTARTING, None, &[]);
        s.show_view_keyed("Fleet");
    });
    holds_until(&mut rt, Unfinished::Update, |rt| {
        let lines = RUN.lines().count();
        rt.update(|s, _| s.update_run.play(RUN, RESTARTING, lines, Some(0)));
    });
}

/// Where the time can't be written down nothing would end the loop.
#[test]
fn a_copy_that_cant_write_its_reopening_down_stays_open() {
    let folder = Folder::new("unsaved");
    let mut rt = window();
    let mut asked = None;
    rt.update(|s, _| {
        asked = Some(Asked::stand_in(s));
        let now = s.app_clock_ms();
        Shown::quiet(&mut s.app_update).keep_record(&folder.0, now);
        *clock(s) = Clock::default();
        *s.data.link = Link::Unavailable("nothing answers".into());
    });
    settle(&mut rt, 1);
    // A file stands where the folder was.
    std::fs::remove_dir_all(&folder.0).unwrap();
    std::fs::write(&folder.0, "").unwrap();
    rt.update(|s, _| *s.data.link = Link::Recovery(Recovery::Installed));
    settle(&mut rt, 3);
    let _ = std::fs::remove_file(&folder.0);
    assert_eq!((asked.unwrap().count(), quits(&rt)), (0, false));
    assert!(super::super::shows(&rt.state).is_some());
}

/// Once a service has answered, a later gap doesn't count.
#[test]
fn a_gap_after_a_service_had_answered_doesnt_count_as_none_at_all() {
    let folder = Folder::new("gap");
    let mut rt = window();
    let mut asked = None;
    rt.update(|s, _| {
        asked = Some(Asked::stand_in(s));
        let now = s.app_clock_ms();
        Shown::quiet(&mut s.app_update).keep_record(&folder.0, now);
        *clock(s) = Clock {
            met: true,
            ..Clock::default()
        };
        *s.data.link = Link::Unavailable("it is gone".into());
    });
    settle(&mut rt, 1);
    rt.update(|s, _| *s.data.link = Link::Recovery(Recovery::Installed));
    settle(&mut rt, 3);
    assert_eq!(asked.unwrap().count(), 0);
    assert!(super::super::shows(&rt.state).is_some());
}

#[test]
fn a_voice_recording_holds_until_it_is_thrown_away() {
    let mut rt = window();
    rt.update(|s, _| crate::dialog::restart::scenes::record(s));
    is_named_until(&mut rt, Unfinished::Recording, |rt| {
        rt.update(|s, _| {
            let agent = agent(s);
            s.voice.forget_for_test(&VoiceBox::Chat { agent });
        });
    });
}

#[test]
fn changes_in_settings_hold_until_they_are_discarded_from_their_own_bar() {
    let mut rt = window();
    rt.update(|s, _| {
        crate::panes::settings::scene(s, crate::panes::settings::Scene::Changed);
    });
    settle(&mut rt, 3);
    holds_until(&mut rt, Unfinished::Settings, |rt| {
        // Settings works without a connection, so its page stays, and its bar
        // says what Alfonso waits for.
        assert!(says(rt, rules::DISCARD_FIRST));
        assert!(rect_of(rt, OPEN_AGAIN).is_none());
        let review = rect_of(rt, "settings-review-edits").expect("Review keeps its place");
        click(rt, review);
        settle(rt, 3);
        assert!(rt.state.windows.first().dialog.is_none(), "Review is off");
        let discard = rect_of(rt, "settings-discard").expect("Discard");
        click(rt, discard);
    });
}

#[test]
fn changes_to_budgets_hold_until_they_are_discarded_from_their_own_bar() {
    use crate::panes::analytics::{budget_draw, budgets_scenes};
    let mut rt = window();
    rt.update(|s, _| budgets_scenes::approved(s, budgets_scenes::State::Draft));
    settle(&mut rt, 3);
    let pane = rt.state.shown_panes(crate::state::FIRST)[0].0;
    holds_until(&mut rt, Unfinished::Settings, |rt| {
        assert!(says(rt, rules::DISCARD_FIRST));
        let review = rect_of(rt, &budget_draw::review_key(pane)).expect("Review keeps its place");
        click(rt, review);
        settle(rt, 3);
        assert!(rt.state.windows.first().dialog.is_none(), "Review is off");
        let discard = rect_of(rt, &budget_draw::discard_key(pane)).expect("Discard");
        click(rt, discard);
    });
}

#[test]
fn setup_holds_until_its_answer_and_its_work_are_over() {
    let end = |rt: &mut Runtime<App>| rt.update(|s, _| *s.data.setup = None);
    let mut rt = window();
    rt.update(|s, _| crate::dialog::setup::scenes::show(s, "setup-plan"));
    settle(&mut rt, 2);
    is_named_until(&mut rt, Unfinished::Setup, end);

    let mut rt = window();
    rt.update(|s, _| crate::dialog::setup::scenes::show(s, "setup-progress"));
    settle(&mut rt, 2);
    is_named_until(&mut rt, Unfinished::SetupRuns, |rt| {
        assert!(says(rt, "Alfonso opens again when setup is done."));
        end(rt);
    });
}

#[test]
fn files_added_to_a_message_hold_until_they_are_ready_to_be_kept() {
    let mut rt = window();
    rt.update(|s, _| {
        let agent = agent(s);
        stage(s, &agent, "plan.txt");
    });
    let loading = one_loading(&rt.state, &agent(&rt.state));
    is_named_until(&mut rt, loading, |rt| {
        rt.update(|s, _| {
            let agent = agent(s);
            let file = alfonso_core::attachments::stage("plan.txt", b"the file".to_vec());
            let files = s.composer_mut(&agent).unwrap().files_mut();
            files.give_up_all();
            files.staged.push(file.unwrap());
        });
    });
}

#[test]
fn an_open_form_holds_until_it_closes_and_stays_in_front() {
    let mut rt = window();
    rt.update(|s, _| crate::dialog::new_room::open(s, crate::state::FIRST));
    settle(&mut rt, 2);
    is_named_until(&mut rt, Unfinished::Form, |rt| {
        rt.update(crate::dialog::close);
    });

    // One under a dialog that is only read counts as well.
    let mut rt = window();
    rt.update(|s, _| {
        crate::dialog::new_room::open(s, crate::state::FIRST);
        let window = s.windows.first_mut();
        let form = window.dialog.take().unwrap();
        window.covered_dialogs.push((form, None));
    });
    is_named_until(&mut rt, Unfinished::Form, |rt| {
        rt.update(|s, _| s.windows.first_mut().covered_dialogs.clear());
    });
}

/// The Projects form is drawn in its pane, which therefore stays, with the
/// words in it. The status bar says what Alfonso waits for.
#[test]
fn a_form_in_a_pane_stays_in_sight_with_its_words() {
    let mut rt = window();
    rt.update(|s, _| crate::panes::projects::scene(s, "adding"));
    settle(&mut rt, 3);
    holds_until(&mut rt, Unfinished::Form, |rt| {
        assert!(rt.state.panes.projects.fills_in());
        assert!(!replaces_view(&rt.state, crate::state::FIRST));
        assert!(says(
            rt,
            "CortexKit restarted. Alfonso opens again when you\u{2019}re done here."
        ));
        // Another page gives way to the notice, which has the whole list.
        rt.update(|s, _| s.show_view_keyed("Fleet"));
        settle(rt, 3);
        assert!(says(rt, &Unfinished::Form.words()));
        rt.update(|s, _| s.panes.projects.close_form());
    });
}

#[test]
fn an_update_from_here_holds_until_its_last_line_and_offers_no_button() {
    use crate::dialog::update::scenes::{RESTARTING, RUN, run};
    let mut rt = window();
    rt.update(|s, _| {
        run(s, RUN, RESTARTING, None, &[]);
        s.show_view_keyed("Fleet");
    });
    is_named_until(&mut rt, Unfinished::Update, |rt| {
        assert!(says(rt, "Alfonso opens again when the update is done."));
        // Everything but the last line changes nothing.
        let lines = RUN.lines().count();
        rt.update(|s, _| s.update_run.play(RUN, RESTARTING, lines - 1, None));
        settle(rt, 3);
        assert!(!quits(rt));
        assert_eq!(rt.state.restarted.stage, Stage::Waits);
        rt.update(|s, _| s.update_run.play(RUN, lines - 1, lines, Some(0)));
    });
}

/// `ck` can be at work for up to ten seconds, and something can begin in that
/// time. Then its answer waits, and no second question goes out.
#[test]
fn a_form_opened_while_ck_is_asked_holds_what_ck_answered() {
    let mut rt = window();
    let asked = restart(&mut rt);
    assert_eq!(asked.count(), 1);
    assert!(says(&rt, "Alfonso opens again in a moment."));
    assert!(rect_of(&rt, OPEN_AGAIN).is_none());
    rt.update(|s, _| crate::dialog::new_room::open(s, crate::state::FIRST));
    settle(&mut rt, 2);
    assert!(says(&rt, &Unfinished::Form.words()));
    asked.answer(Some(&state("started")));
    settle(&mut rt, 3);
    assert!(!quits(&rt));
    rt.update(crate::dialog::close);
    settle(&mut rt, 3);
    assert!(quits(&rt));
    assert_eq!(asked.count(), 1);
    rt.update(crate::placement::quit);
    assert_eq!(asked.at_quit(), 0, "its helper is at work already");
}

/// The page would hide the form with its words, so it comes only once the
/// form is closed. The button does what the page's does.
#[test]
fn without_an_answer_the_page_waits_for_an_open_form() {
    for pressed in [false, true] {
        let mut rt = window();
        let asked = restart(&mut rt);
        rt.update(|s, _| crate::panes::projects::scene(s, "adding"));
        rt.update(|s, _| s.show_view_keyed("Fleet"));
        asked.answer(None);
        settle(&mut rt, 3);
        assert_eq!(rt.state.restarted.unfinished, [Unfinished::Form]);
        assert!(rect_of(&rt, PRIMARY).is_none());
        if pressed {
            let button = rect_of(&rt, OPEN_AGAIN).unwrap();
            click(&mut rt, button);
            // No time passes, so no frame comes after the one that quits.
            for _ in 0..4 {
                rt.frame(0.);
            }
            assert!(quits(&rt));
            assert!(by_hand(&mut rt).is_some());
        } else {
            rt.update(|s, _| s.panes.projects.close_form());
            settle(&mut rt, 3);
            assert!(rect_of(&rt, PRIMARY).is_some());
            assert!(!quits(&rt));
        }
        assert_eq!(asked.count(), 1);
    }
}

/// What the person picked in the command list opens a frame after the list has
/// closed, and the news can come in between. The page that takes the window
/// while nothing is unfinished doesn't keep it from opening.
#[test]
fn a_form_picked_just_before_the_news_still_opens_and_holds() {
    use crate::panes::commands::Pending;
    let mut rt = window();
    let mut asked = None;
    rt.update(|s, _| {
        asked = Some(Asked::stand_in(s));
        s.data.recognised = true;
    });
    settle(&mut rt, 1);
    let_pass(&mut rt, 60.);
    rt.update(|s, tx| {
        let picked = Pending::Page(alfonso_core::views::PageAction::Rename);
        // It waits past the next frame, whose poll takes in the news.
        *s.windows.first_mut().pending_command = Some((picked, tx.clock() + 0.02));
        *s.data.link = Link::Recovery(Recovery::Installed);
    });
    settle(&mut rt, 5);
    assert!(matches!(
        &*rt.state.windows.first().dialog,
        Some(crate::dialog::Dialog::RenamePage(_))
    ));
    assert_eq!(rt.state.restarted.unfinished, [Unfinished::Form]);
    assert!(rect_of(&rt, "rail").is_some(), "the page hides the form");
    assert_eq!((asked.unwrap().count(), quits(&rt)), (0, false));
}

/// While something is unfinished the window keeps its frame, with the notice
/// for its panes. Once nothing is unfinished, no part of that frame is left.
#[test]
fn the_window_keeps_its_frame_only_while_something_is_unfinished() {
    let mut rt = window();
    rt.update(|s, _| crate::dialog::restart::scenes::record(s));
    let frame = ["title-bar", "rail", "status", "no-link"];
    is_named_until(&mut rt, Unfinished::Recording, |rt| {
        for part in frame {
            assert!(rect_of(rt, part).is_some(), "{part}");
        }
        assert!(rect_of(rt, REOPENING).is_none());
        rt.update(|s, _| {
            let agent = agent(s);
            s.voice.forget_for_test(&VoiceBox::Chat { agent });
        });
        settle(rt, 2);
        for part in frame {
            assert!(rect_of(rt, part).is_none(), "{part}");
        }
        assert!(rect_of(rt, REOPENING).is_some());
        assert!(says(rt, "Alfonso opens again in a moment."));
    });
}

#[test]
fn the_button_opens_at_once_as_the_page_does_and_never_cuts_work_off() {
    let mut rt = window();
    rt.update(|s, _| {
        crate::dialog::restart::scenes::record(s);
        let agent = agent(s);
        stage(s, &agent, "plan.txt");
    });
    let asked = restart(&mut rt);
    let recording = top_of(&rt, &Unfinished::Recording.words()).unwrap();
    let loading = one_loading(&rt.state, &agent(&rt.state));
    assert!(recording < top_of(&rt, &loading.words()).unwrap());
    let button = rect_of(&rt, OPEN_AGAIN).expect("the button");
    click(&mut rt, button);
    settle(&mut rt, 3);
    assert_eq!(
        crate::gate::take_authorized(),
        [Operation::open_installed()]
    );
    assert_eq!(asked.count(), 1);
    assert!(says(&rt, "Alfonso opens again in a moment."));
    // An update that begins now is still not cut off.
    rt.update(|s, _| {
        use crate::dialog::update::scenes::{RESTARTING, RUN, run};
        run(s, RUN, RESTARTING, None, &[]);
        *s.data.link = Link::Recovery(Recovery::Installed);
        s.show_view_keyed("Fleet");
    });
    asked.answer(Some(&state("started")));
    settle(&mut rt, 3);
    assert_eq!(rt.state.restarted.unfinished, [Unfinished::Update]);
    assert!(!quits(&rt));
}

#[test]
fn tab_reaches_the_restart_notice_instead_of_the_replaced_panes() {
    use rune::{Key, KeyEvent, Mods};
    for shift in [false, true] {
        let mut rt = window();
        rt.update(|s, _| crate::dialog::restart::scenes::record(s));
        let asked = restart(&mut rt);
        for _ in 0..4 {
            rt.key(KeyEvent {
                key: Key::Tab,
                mods: Mods {
                    shift,
                    ..Mods::default()
                },
            });
            settle(&mut rt, 2);
            assert!(
                rt.elements()
                    .iter()
                    .any(|e| e.focused && e.key.as_deref() == Some(OPEN_AGAIN)),
                "Tab must reach Open Alfonso again"
            );
            assert_eq!(asked.count(), 0);
        }
        crate::screen_tests::press_key(&mut rt, Key::Enter);
        settle(&mut rt, 3);
        assert_eq!(
            crate::gate::take_authorized(),
            [Operation::open_installed()]
        );
        assert_eq!(asked.count(), 1);
    }
}

#[test]
fn a_screen_reader_can_reopen_from_the_recording_notice_without_a_connection() {
    let mut rt = window();
    rt.update(|s, _| crate::dialog::restart::scenes::record(s));
    let asked = restart(&mut rt);
    assert!(says(&rt, &Unfinished::Recording.words()));
    assert!(rt.accessibility_action(OPEN_AGAIN, rune::accesskit::Action::Click, None));
    settle(&mut rt, 3);
    assert_eq!(
        crate::gate::take_authorized(),
        [Operation::open_installed()]
    );
    assert_eq!(asked.count(), 1);
}

/// The press is one on the list the person saw.
#[test]
fn a_press_on_a_list_that_has_changed_does_nothing() {
    let mut rt = window();
    rt.update(|s, _| crate::dialog::restart::scenes::record(s));
    let asked = restart(&mut rt);
    let [x, y, w, h] = rect_of(&rt, OPEN_AGAIN).unwrap();
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.update(|s, _| {
        let agent = agent(s);
        stage(s, &agent, "plan.txt");
    });
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert!(crate::gate::take_authorized().is_empty());
    assert_eq!((asked.count(), quits(&rt)), (0, false));
}

/// Never recognised, or not for a whole minute by a copy that keeps no record:
/// the page, with its button.
#[test]
fn a_copy_not_recognised_for_a_minute_gets_the_page() {
    for (name, recognised, seconds) in [
        ("never recognised", false, 600.),
        ("a little less than a minute", true, 59.),
    ] {
        let mut rt = window();
        let mut asked = None;
        rt.update(|s, _| {
            asked = Some(Asked::stand_in(s));
            s.data.recognised = recognised;
        });
        settle(&mut rt, 1);
        let_pass(&mut rt, seconds);
        rt.update(|s, _| *s.data.link = Link::Recovery(Recovery::Installed));
        settle(&mut rt, 3);
        assert!(rect_of(&rt, PRIMARY).is_some(), "{name}");
        assert!(rect_of(&rt, DOCTOR).is_some(), "{name}");
        let (heading, line) = if recognised {
            (
                "CortexKit was restarted",
                "Open Alfonso again to go on. Your windows and unsent text come back.",
            )
        } else {
            (
                "Open Alfonso from its launcher",
                "CortexKit can verify the installed copy of Alfonso. Open that copy to continue.",
            )
        };
        assert!(top_of(&rt, heading).is_some(), "{name}");
        assert!(top_of(&rt, line).is_some(), "{name}");
        // More time makes no difference.
        let_pass(&mut rt, 120.);
        settle(&mut rt, 3);
        assert!(rect_of(&rt, PRIMARY).is_some(), "{name}");
        assert_eq!((asked.unwrap().count(), quits(&rt)), (0, false), "{name}");
    }
}

/// The page's button asks for a version that waits before Alfonso quits, so
/// that the same program doesn't open again. Nobody can press it twice.
#[test]
fn the_button_of_the_page_lets_a_waiting_version_in() {
    for (answer, helper) in [("started", true), ("nothing", false)] {
        let mut rt = window();
        rt.update(|s, _| {
            *s.data.link = Link::Recovery(Recovery::Installed);
            s.restarted.stage = Stage::Page;
        });
        let mut asked = None;
        rt.update(|s, _| {
            asked = Some(Asked::stand_in(s));
            for_a_press(s);
        });
        let asked = asked.unwrap();
        settle(&mut rt, 3);
        assert_eq!((asked.count(), quits(&rt)), (1, false), "{answer}");
        assert!(rect_of(&rt, PRIMARY).is_none(), "{answer}");
        assert!(says(&rt, "Alfonso opens again in a moment."), "{answer}");
        asked.answer(Some(&state(answer)));
        // No time passes, so no frame comes after the one that quits.
        for _ in 0..4 {
            rt.frame(0.);
        }
        assert!(quits(&rt), "{answer}");
        let asks = by_hand(&mut rt).is_some();
        assert_eq!(asks, !helper, "{answer}");
    }
}

/// A quit by hand goes through at once, whatever Alfonso waits for, and opens
/// nothing.
#[test]
fn the_person_can_quit_by_hand_in_every_state() {
    type Before = fn(&mut App);
    let before: [(&str, Before); 4] = [
        ("nothing unfinished", |_| {}),
        ("a recording", crate::dialog::restart::scenes::record),
        ("a form", |s| {
            crate::dialog::new_room::open(s, crate::state::FIRST)
        }),
        ("setup at work", |s| {
            crate::dialog::setup::scenes::show(s, "setup-progress");
        }),
    ];
    for (name, before) in before {
        // `ck` is asked, and answers, only where nothing is unfinished.
        let answers: &[Option<&str>] = if name == "nothing unfinished" {
            &[None, Some("started"), Some("waiting")]
        } else {
            &[None]
        };
        for &answer in answers {
            let mut rt = window();
            rt.update(|s, _| before(s));
            let asked = restart(&mut rt);
            if asked.count() == 1 {
                rt.update(|s, _| crate::dialog::new_room::open(s, crate::state::FIRST));
                if let Some(answer) = answer {
                    asked.answer(Some(&state(answer)));
                }
                settle(&mut rt, 3);
            }
            assert!(!quits(&rt), "{name}, {answer:?}");
            assert_eq!(
                rt.request_quit(rune::QuitReason::User),
                rune::QuitResponse::Quit,
                "{name}, {answer:?}"
            );
            assert_eq!(by_hand(&mut rt), None, "{name}, {answer:?}");
        }
    }
}

/// A window that a script drives sends nothing and closes nothing.
#[test]
fn a_window_that_only_looks_gets_the_page() {
    let mut rt = window();
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    let mut asked = None;
    rt.update(|s, _| {
        asked = Some(Asked::stand_in(s));
        s.data.recognised = true;
    });
    settle(&mut rt, 1);
    let_pass(&mut rt, 60.);
    rt.update(|s, _| *s.data.link = Link::Recovery(Recovery::Installed));
    settle(&mut rt, 3);
    assert!(rect_of(&rt, PRIMARY).is_some());
    assert_eq!((asked.unwrap().count(), quits(&rt)), (0, false));
}

fn types(rt: &mut Runtime<App>, words: &str) {
    for letter in words.chars() {
        crate::screen_tests::press_text(rt, &letter.to_string());
    }
}

fn written(rt: &Runtime<App>, agent: &str) -> String {
    rt.state.composer(agent).unwrap().draft.text.clone()
}

/// Whether the message box to `agent` has the keyboard.
fn writes_to(rt: &Runtime<App>, agent: &str) -> bool {
    let key = format!("-{agent}");
    (rt.elements().iter()).any(|one| {
        let named = |part: &str| part.starts_with("chat-words-") && part.ends_with(&key);
        one.focused && one.path.split('/').any(named)
    })
}

/// Somebody who writes on doesn't look at the news. Every word goes into the
/// box, which stays with its page, and Alfonso closes only in a pause.
#[test]
fn alfonso_waits_for_a_pause_and_every_word_reaches_the_box() {
    let mut rt = window();
    let agent = crate::screen_tests::focus_message_box(&mut rt);
    let asked = recognised(&mut rt);
    types(&mut rt, "Dear Ada");
    forgets(&mut rt);
    let words = ", our garden club meets on Monday";
    for letter in words.chars() {
        rt.frame(1.);
        types(&mut rt, &letter.to_string());
        assert!(writes_to(&rt, &agent), "the box lost the keyboard");
    }
    assert_eq!(written(&rt, &agent), format!("Dear Ada{words}"));
    assert!(says(
        &rt,
        "CortexKit restarted. Alfonso opens again in a moment."
    ));
    assert_eq!((asked.count(), quits(&rt)), (0, false));
    rt.frame(4.8);
    settle(&mut rt, 3);
    assert_eq!(asked.count(), 0, "a short pause is not enough");
    rt.frame(0.2);
    settle(&mut rt, 3);
    assert_eq!(asked.count(), 1);

    // `ck` can take its time, and the person goes on writing meanwhile.
    types(&mut rt, "!");
    asked.answer(Some(&state("nothing")));
    settle(&mut rt, 3);
    assert!(!quits(&rt), "it closed under the person's hands");
    assert!(written(&rt, &agent).ends_with("Monday!"));
    rests(&mut rt);
    assert!(quits(&rt));
    assert_eq!(asked.count(), 1);
}

/// A press of the pointer is as good as a key. The pointer only passing over
/// the window isn't.
#[test]
fn a_press_starts_the_pause_again_and_a_moving_pointer_does_not() {
    let mut rt = window();
    let asked = recognised(&mut rt);
    let view = rect_of(&rt, "view").unwrap();
    click(&mut rt, view);
    forgets(&mut rt);
    rt.frame(4.);
    rt.pointer_move(view[0] + 20., view[1] + 20.);
    settle(&mut rt, 1);
    assert_eq!(asked.count(), 0);
    rt.frame(1.);
    settle(&mut rt, 3);
    assert_eq!(asked.count(), 1);
}

/// Rune tells the app of no key while an input method puts a word together,
/// and that word is in no file yet.
#[test]
fn a_word_an_input_method_is_still_making_holds_alfonso_open() {
    use rune::Ime;
    let mut rt = window();
    let agent = crate::screen_tests::focus_message_box(&mut rt);
    let asked = recognised(&mut rt);
    let drawn = |rt: &mut Runtime<App>| {
        settle(rt, 3);
        crate::windows::frame_drawn(rt);
    };
    rt.ime(Ime::Preedit("\u{304b}".into(), None, Vec::new()));
    drawn(&mut rt);
    forgets(&mut rt);
    crate::windows::frame_drawn(&rt);
    for _ in 0..5 {
        rt.frame(6.);
        drawn(&mut rt);
        assert_eq!(asked.count(), 0, "the word would be lost");
    }
    rt.ime(Ime::Commit("\u{304b}".into()));
    drawn(&mut rt);
    assert_eq!(written(&rt, &agent), "\u{304b}");
    assert_eq!(asked.count(), 0);
    rests(&mut rt);
    assert_eq!(asked.count(), 1);
}

/// With something unfinished the notice comes only once the person leaves the
/// box, since their next letters would go nowhere.
#[test]
fn the_notice_leaves_a_message_box_that_has_the_keyboard_in_place() {
    let mut rt = window();
    let agent = crate::screen_tests::focus_message_box(&mut rt);
    rt.update(|s, _| stage(s, &agent, "plan.txt"));
    let asked = restart(&mut rt);
    rests(&mut rt);
    let loading = one_loading(&rt.state, &agent);
    assert!(writes_to(&rt, &agent) && !says(&rt, &loading.words()));
    assert!(says(
        &rt,
        "CortexKit restarted. Alfonso opens again when you\u{2019}re done here."
    ));
    crate::screen_tests::press_key(&mut rt, rune::Key::Escape);
    settle(&mut rt, 2);
    assert!(says(&rt, &loading.words()));
    assert!(rect_of(&rt, OPEN_AGAIN).is_some());
    assert_eq!(asked.count(), 0);
}
