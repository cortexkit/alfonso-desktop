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
use crate::screen_tests::{click, rect_of, settle, top_of, window_of};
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
    let mut asked = None;
    rt.update(|s, _| {
        asked = Some(Asked::stand_in(s));
        s.data.recognised = true;
    });
    settle(rt, 1);
    rt.frame(60.);
    rt.update(|s, _| {
        *s.data.link = Link::Recovery(Recovery::Installed);
        let now = crate::gate::now(s);
        for window in s.windows.iter_mut() {
            *window.gate = Gate::settled(now);
        }
    });
    settle(rt, 3);
    let _ = crate::gate::take_authorized();
    asked.unwrap()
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
    assert_eq!(rt.state.restarted.unfinished, [one]);
    assert!(stands(&rt.state) && super::super::shows(&rt.state).is_none());
    assert_eq!((asked.count(), quits(rt)), (0, false), "{one:?}");
    finish(rt);
    settle(rt, 3);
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
    holds_until(rt, one, |rt| {
        assert!(says(rt, rules::TITLE), "{one:?}");
        assert!(says(rt, words), "{words}");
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

/// Adds a file to the message box of `agent`'s chat.
fn stage(s: &mut App, agent: &str, name: &str) {
    let file = alfonso_core::attachments::stage(name, b"the file".to_vec()).unwrap();
    s.composer_mut(agent).unwrap().files_mut().staged.push(file);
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
fn files_added_to_a_message_hold_until_they_are_gone() {
    let mut rt = window();
    rt.update(|s, _| {
        let agent = agent(s);
        stage(s, &agent, "plan.txt");
    });
    is_named_until(&mut rt, Unfinished::Files, |rt| {
        rt.update(|s, _| {
            let agent = agent(s);
            s.composer_mut(&agent).unwrap().files_mut().staged.clear();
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
        assert!(says(rt, Unfinished::Form.words()));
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
    assert!(says(&rt, Unfinished::Form.words()));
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

/// The answer comes in with the frame in which the person's press opens a
/// form: Rune polls the app before it runs the press.
#[test]
fn a_form_that_opens_with_the_very_answer_isnt_closed_by_it() {
    use crate::rail::panel::{FIRST_LINE, NEW_BUTTON};
    let mut rt = window();
    let asked = restart(&mut rt);
    let button = rect_of(&rt, NEW_BUTTON).expect("the rail stays");
    click(&mut rt, button);
    settle(&mut rt, 2);
    let [x, y, w, h] = rect_of(&rt, FIRST_LINE).expect("the menu's first line");
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    settle(&mut rt, 1);
    asked.answer(Some(&state("started")));
    rt.pointer_up(x, y);
    rt.frame(0.);
    assert_eq!(rt.state.restarted.stage, Stage::Answered(Next::Helper));
    settle(&mut rt, 5);
    assert_eq!(rt.state.restarted.unfinished, [Unfinished::Form]);
    assert!(!quits(&rt), "New Fonso was open");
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
    let recording = top_of(&rt, Unfinished::Recording.words()).unwrap();
    assert!(recording < top_of(&rt, Unfinished::Files.words()).unwrap());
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

/// Never recognised, or not for a whole minute: the page, with its button.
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
        rt.frame(seconds);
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
        rt.frame(120.);
        settle(&mut rt, 3);
        assert!(rect_of(&rt, PRIMARY).is_some(), "{name}");
        assert_eq!((asked.unwrap().count(), quits(&rt)), (0, false), "{name}");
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
    rt.frame(60.);
    rt.update(|s, _| *s.data.link = Link::Recovery(Recovery::Installed));
    settle(&mut rt, 3);
    assert!(rect_of(&rt, PRIMARY).is_some());
    assert_eq!((asked.unwrap().count(), quits(&rt)), (0, false));
}
