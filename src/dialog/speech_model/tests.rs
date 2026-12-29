//! The dialog driven through a window over the engine's samples: what each
//! press sends, once, and what is never sent.

use alfonso_core::gate::Gate;
use alfonso_core::wire::speech_models::{Answer, Ask, Followed, Write};
use rune::Runtime;

use super::scenes::{self, CANCELLED, DOWNLOADING, NETWORK, PARAKEET, QUEUED, QWEN, status};
use super::*;
use crate::screen_tests::{click, rect_of, window_of};
use crate::shown::Shown;
use crate::source::speech_models::{Sent, answered, job_answered, list_answered};

/// The scene `name` in a window whose gate lets a press through, its calls
/// written down instead of sent, and long enough open for a press to count.
fn window(name: &str) -> Runtime<App> {
    let mut rt = opened_just_now(name, (1000., 700.));
    pass(&mut rt, 1.);
    rt
}

fn opened_just_now(name: &str, size: (f32, f32)) -> Runtime<App> {
    let mut rt = window_of(size);
    let show = scenes::SCENES
        .iter()
        .find(|(scene, _)| *scene == name)
        .unwrap()
        .1;
    rt.update(|s, _| {
        show(s);
        Shown::quiet(&mut s.data.speech_models).sent = Some(Vec::new());
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt);
    crate::gate::take_authorized();
    rt
}

fn settle(rt: &mut Runtime<App>) {
    for _ in 0..4 {
        rt.frame(1. / 60.);
    }
}

fn pass(rt: &mut Runtime<App>, seconds: f64) {
    rt.update(move |s, _| s.gate_clock += seconds);
    rt.frame(seconds);
    settle(rt);
}

fn press(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is in sight"));
    click(rt, rect);
    settle(rt);
}

fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt);
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .and_then(|e| e.key)
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn is_open(rt: &Runtime<App>) -> bool {
    opened(&rt.state, crate::state::FIRST).is_some()
}

fn sent(rt: &Runtime<App>) -> Vec<Sent> {
    let held = Shown::peek(&rt.state.data.speech_models);
    held.sent.clone().unwrap()
}

/// What left besides reads, with the model it was about.
fn writes(rt: &Runtime<App>) -> Vec<Sent> {
    let sent = sent(rt).into_iter();
    sent.filter(|sent| !matches!(sent, Sent::Read(_))).collect()
}

fn reads(rt: &Runtime<App>) -> usize {
    sent(rt).len() - writes(rt).len()
}

/// The models downloaded, stopped or removed, without the key each download
/// made for itself.
fn downloads(rt: &Runtime<App>) -> Vec<String> {
    writes(rt)
        .into_iter()
        .filter_map(|sent| match sent {
            Sent::Write(id, Write::Download { .. }) => Some(id),
            _ => None,
        })
        .collect()
}

fn answer(rt: &mut Runtime<App>, id: &'static str, answer: Answer) {
    rt.update(move |s, _| answered(&mut s.data, id, answer));
    settle(rt);
}

/// Answers the last read of Qwen3-ASR's download.
fn follow(rt: &mut Runtime<App>, body: &'static str) {
    rt.update(move |s, _| {
        let now = crate::gate::now(s);
        let status = status(body);
        let job = status.job.clone();
        job_answered(&mut s.data, QWEN, &job, Followed::Stands(status), now);
    });
    settle(rt);
}

/// Answers the read of the list that is out, with the rows `edit` changes.
fn list(rt: &mut Runtime<App>, edit: impl Fn(&str, &mut serde_json::Value)) {
    let ticket = sent(rt)
        .into_iter()
        .rev()
        .find_map(|sent| match sent {
            Sent::Read(Ask::List(ticket)) => Some(ticket),
            _ => None,
        })
        .expect("a read of the list went");
    let rows = scenes::rows(edit);
    rt.update(move |s, _| list_answered(&mut s.data, ticket, Ok(rows)));
    settle(rt);
}

#[test]
fn one_return_downloads_once_and_keeps_the_choice() {
    let mut rt = opened_just_now("speech-model-nothing-chosen", (1000., 700.));
    key(&mut rt, Key::Enter);
    assert_eq!(writes(&rt), [], "a Return that was on its way elsewhere");
    pass(&mut rt, 1.);
    assert!(shows(&rt, "Download 4.7 GB"));
    key(&mut rt, Key::Enter);
    assert_eq!(downloads(&rt), [QWEN]);
    assert_eq!(writes(&rt)[1..], [Sent::Choice(QWEN.into())]);
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1, "one press for both");
    assert_eq!(authorized[0].kind, "models.download");
    assert!(authorized[0].choice.ends_with("4703055333 bytes, chosen"));
    assert!(shows(&rt, "Getting ready…"));
    assert!(rect_of(&rt, MAIN).is_none(), "nothing left to press twice");
    key(&mut rt, Key::Enter);
    assert_eq!(downloads(&rt).len(), 1);

    answer(&mut rt, QWEN, Answer::Job(status(QUEUED)));
    follow(&mut rt, DOWNLOADING);
    assert!(shows(&rt, "2.1 of 4.7 GB"));
    assert!(shows(&rt, "It goes on when you close this."));
    assert_eq!(downloads(&rt).len(), 1);
}

#[test]
fn the_arrows_mark_a_model_and_return_is_about_that_one() {
    let mut rt = window("speech-model-nothing-chosen");
    key(&mut rt, Key::Up);
    assert_eq!(focused(&rt), Some(row_key(QWEN)), "the first stays");
    key(&mut rt, Key::Down);
    assert_eq!(focused(&rt), Some(row_key(PARAKEET)));
    assert!(shows(&rt, "Download 2.5 GB"));
    key(&mut rt, Key::Down);
    assert_eq!(focused(&rt), Some(row_key(PARAKEET)), "the last stays");
    assert_eq!(writes(&rt), [], "marking changes nothing");
    key(&mut rt, Key::Enter);
    assert_eq!(downloads(&rt), [PARAKEET]);

    // A model that can't run here is passed by, and a press doesn't mark it.
    let mut rt = window("speech-model-only-parakeet");
    key(&mut rt, Key::Down);
    assert_eq!(focused(&rt), Some(row_key(PARAKEET)));
    press(&mut rt, &row_key(QWEN));
    assert!(shows(&rt, "Download 2.5 GB"));
}

#[test]
fn the_speech_choices_have_the_same_pointer_and_accessible_bounds() {
    use crate::test_support::pointer::{SIZE, broken};
    for &(scene, _) in scenes::SCENES {
        let mut rt = opened_just_now(scene, SIZE);
        let faults = broken(&mut rt, SIZE);
        assert!(faults.is_empty(), "{scene}: {faults:?}");
    }
}

#[test]
fn a_press_anywhere_on_a_row_marks_it() {
    let mut rt = window("speech-model-nothing-chosen");
    let [x, y, w, h] = rect_of(&rt, &format!("{}-card", row_key(PARAKEET))).unwrap();
    assert_eq!(rect_of(&rt, &row_key(PARAKEET)), Some([x, y, w, h]));
    // Below the words, where no control stands.
    click(&mut rt, [x, y + h - 6., w, 4.]);
    settle(&mut rt);
    assert!(shows(&rt, "Download 2.5 GB"));
    assert_eq!(writes(&rt), []);
}

#[test]
fn tab_goes_round_every_control_and_stops_once_at_the_models() {
    let mut rt = window("speech-model-installed");
    let mut stops = Vec::new();
    for _ in 0..8 {
        key(&mut rt, Key::Tab);
        stops.extend(focused(&rt));
    }
    let round = [
        row_key(QWEN),
        more_key(QWEN),
        languages_key(QWEN),
        languages_key(PARAKEET),
        CLOSE.to_owned(),
    ];
    for control in &round {
        assert!(stops.contains(control), "{control} in {stops:?}");
    }
    assert!(!stops.contains(&row_key(PARAKEET)), "the arrows reach it");
}

/// Rune gives a pointer's release to whatever stands at the pressed place by
/// then. A size that changed under the finger must not be downloaded.
#[test]
fn a_press_drawn_for_another_size_downloads_nothing() {
    let mut rt = window("speech-model-nothing-chosen");
    let [x, y, w, h] = rect_of(&rt, MAIN).unwrap();
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    list(&mut rt, |_, row| {
        row["download_bytes"] = 9_400_000_000_u64.into();
    });
    assert!(shows(&rt, "Download 9.4 GB"));
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_eq!(writes(&rt), []);
    press(&mut rt, MAIN);
    assert_eq!(downloads(&rt), [QWEN], "a press on what it says now counts");
}

#[test]
fn a_window_that_only_looks_sends_nothing() {
    let mut rt = window("speech-model-nothing-chosen");
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    press(&mut rt, MAIN);
    key(&mut rt, Key::Enter);
    assert_eq!(writes(&rt), []);
}

#[test]
fn stop_is_one_press_and_leaves_the_size_to_download_again() {
    let mut rt = window("speech-model-downloading");
    assert!(shows(&rt, "Stop starts over the next time."));
    key(&mut rt, Key::Enter);
    assert_eq!(writes(&rt), [], "Return never stops a download");
    press(&mut rt, &stop_key(QWEN));
    let stop = Write::Stop {
        job: status(DOWNLOADING).job,
    };
    assert_eq!(writes(&rt), [Sent::Write(QWEN.into(), stop)]);
    assert_eq!(
        crate::gate::take_authorized()[0].kind,
        "models.download.cancel"
    );
    press(&mut rt, &stop_key(QWEN));
    assert_eq!(writes(&rt).len(), 1, "a second press before the answer");
    answer(&mut rt, QWEN, Answer::Job(status(CANCELLED)));
    assert!(shows(
        &rt,
        "The download was stopped. It starts over the next time."
    ));
    assert!(shows(&rt, "Download 4.7 GB"));
}

#[test]
fn a_failed_download_goes_on_by_a_press_of_its_own() {
    let mut rt = window("speech-model-downloading");
    follow(&mut rt, NETWORK);
    assert!(shows(
        &rt,
        "The download stopped at 2.1 of 4.7 GB. It goes on where it was."
    ));
    pass(&mut rt, 60.);
    assert_eq!(writes(&rt), [], "it goes on by itself never");
    assert!(rect_of(&rt, MAIN).is_none());
    press(&mut rt, &again_key(QWEN));
    assert_eq!(downloads(&rt), [QWEN]);
}

/// Opens the menu of Qwen3-ASR and picks Remove….
fn asks_to_remove(rt: &mut Runtime<App>) {
    press(rt, &more_key(QWEN));
    let [x, y, w, h] = rect_of(rt, "menu-item-0").expect("the menu is open");
    click(rt, [x, y, w, h]);
    settle(rt);
    assert!(shows(rt, "Remove Qwen3-ASR 1.7B?"));
}

#[test]
fn removing_asks_once_and_only_its_button_removes() {
    let mut rt = window("speech-model-installed");
    asks_to_remove(&mut rt);
    assert_eq!(writes(&rt), []);
    assert!(rect_of(&rt, CLOSE).is_none(), "the question has the foot");
    key(&mut rt, Key::Enter);
    assert!(
        !shows(&rt, "Remove Qwen3-ASR 1.7B?"),
        "Return keeps the model"
    );
    assert_eq!(focused(&rt), Some(more_key(QWEN)));
    asks_to_remove(&mut rt);
    key(&mut rt, Key::Escape);
    assert!(is_open(&rt), "Escape leaves the question, not the dialog");
    assert!(!shows(&rt, "Remove Qwen3-ASR 1.7B?"));
    assert_eq!(writes(&rt), []);

    asks_to_remove(&mut rt);
    press(&mut rt, REMOVE);
    assert_eq!(writes(&rt), [Sent::Write(QWEN.into(), Write::Remove)]);
    assert_eq!(crate::gate::take_authorized()[0].kind, "models.remove");
    assert!(shows(&rt, "Removing…"));
    answer(&mut rt, QWEN, Answer::Removed);
    assert!(shows(&rt, "Download 4.7 GB"));
}

#[test]
fn a_fresh_setting_retires_both_kinds_of_choice_press_even_at_the_same_value() {
    for (scene, label, kind) in [
        (
            "speech-model-both-installed",
            "Use this model",
            "local_speech_model.set",
        ),
        (
            "speech-model-other-marked",
            "Download 2.5 GB",
            "models.download",
        ),
    ] {
        let mut rt = window(scene);
        let [x, y, w, h] = rect_of(&rt, MAIN).unwrap();
        let (x, y) = (x + w / 2., y + h / 2.);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        // The other window saves the same model again. The marked row,
        // button and current model all have the same words as before.
        rt.update(|s, _| {
            let window = s.windows.first_id();
            source::choose(s, window, 0, QWEN);
        });
        settle(&mut rt);
        assert!(shows(&rt, label));
        rt.pointer_up(x, y);
        settle(&mut rt);
        assert_eq!(writes(&rt), [Sent::Choice(QWEN.into())]);
        assert!(crate::gate::take_authorized().is_empty());
        press(&mut rt, MAIN);
        assert_eq!(crate::gate::take_authorized()[0].kind, kind);
        assert_eq!(writes(&rt).last(), Some(&Sent::Choice(PARAKEET.into())));
    }
}

#[test]
fn an_installed_model_is_taken_into_use_without_a_download() {
    let mut rt = window("speech-model-both-installed");
    assert!(shows(&rt, "Use this model"));
    press(&mut rt, MAIN);
    assert_eq!(writes(&rt), [Sent::Choice(PARAKEET.into())]);
    assert_eq!(
        crate::gate::take_authorized()[0].kind,
        "local_speech_model.set"
    );
    assert!(rect_of(&rt, MAIN).is_none());
    assert!(shows(&rt, "Close"));
}

/// A closed dialog reads nothing and loses nothing: opened again, it shows how
/// far the download is.
#[test]
fn a_download_is_followed_in_sight_and_found_again_after_closing() {
    let mut rt = window("speech-model-downloading");
    follow(&mut rt, DOWNLOADING);
    let before = reads(&rt);
    settle(&mut rt);
    assert_eq!(reads(&rt), before, "a second hasn't passed");
    pass(&mut rt, 1.);
    assert_eq!(reads(&rt), before + 1);
    follow(&mut rt, DOWNLOADING);
    press(&mut rt, CLOSE);
    assert!(!is_open(&rt));
    let closed = reads(&rt);
    pass(&mut rt, 5.);
    assert_eq!(reads(&rt), closed, "nobody looks");
    rt.update(|s, tx| open(s, "nothing", tx));
    settle(&mut rt);
    assert!(shows(&rt, "2.1 of 4.7 GB"));
    assert!(reads(&rt) > closed, "read once as it opens");
    assert_eq!(writes(&rt), []);
}

#[test]
fn a_list_that_failed_is_read_again_on_a_press() {
    let mut rt = window("speech-model-unread");
    assert!(shows(&rt, "The speech models couldn’t be read."));
    // The read that opening the dialog asked for is still out.
    list(&mut rt, |_, _| {});
    assert!(shows(&rt, "Download 4.7 GB"));

    let mut rt = window("speech-model-needs-a-driver");
    list(&mut rt, |_, row| scenes::cannot_run(row, "driver_missing"));
    let before = reads(&rt);
    press(&mut rt, MAIN);
    assert_eq!(reads(&rt), before + 1);
    assert_eq!(crate::gate::take_authorized(), [], "a read asks no gate");
    list(&mut rt, |_, _| {});
    assert!(shows(&rt, "Download 4.7 GB"));
}

#[test]
fn all_languages_open_and_fold_again_with_the_keyboard_on_the_button() {
    let mut rt = window("speech-model-nothing-chosen");
    assert!(!shows(&rt, "and Malay"));
    press(&mut rt, &languages_key(QWEN));
    assert!(shows(&rt, "and Malay"));
    assert!(shows(&rt, "Show fewer"));
    press(&mut rt, &languages_key(QWEN));
    assert!(!shows(&rt, "and Malay"));
    assert_eq!(writes(&rt), []);
}

/// Whatever state it is in, the dialog stands whole in the smallest window it
/// is made for, and what is said in it stays inside it.
#[test]
fn every_state_fits_both_windows() {
    for size in [(1000., 700.), (1440., 900.)] {
        for (name, _) in scenes::SCENES {
            let rt = opened_just_now(name, size);
            let [x, y, w, h] = rect_of(&rt, SURFACE).unwrap();
            assert!(
                x >= 0. && y >= 0. && x + w <= size.0 && y + h <= size.1,
                "{name}"
            );
            for id in [QWEN, PARAKEET] {
                let Some([rx, _, rw, _]) = rect_of(&rt, &format!("{}-card", row_key(id))) else {
                    continue;
                };
                for part in [row_key(id), languages_key(id), stop_key(id), again_key(id)] {
                    if let Some([px, _, pw, _]) = rect_of(&rt, &part) {
                        assert!(px >= rx && px + pw <= rx + rw, "{name}: {part}");
                    }
                }
            }
        }
    }
}

/// The engine's sentences about a model can be three long. They stand whole,
/// and what follows them starts below their last line.
#[test]
fn the_engines_words_about_a_model_stand_whole() {
    let rt = window("speech-model-nothing-chosen");
    let rows = scenes::rows(|_, _| {});
    let note = rows
        .iter()
        .find(|row| row.id == PARAKEET)
        .and_then(|row| row.note.clone())
        .unwrap();
    let drawn = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.text.as_deref() == Some(note.as_str()))
        .expect("the note stands as the engine wrote it");
    let [_, y, w, h] = drawn.rect;
    let (_, whole) = rune::text::measure(&note, &[], SMALL, Some(w));
    assert!(h + 0.5 >= whole && whole > 1.5 * LINE, "{h} of {whole}");
    let languages = rect_of(&rt, &languages_key(PARAKEET)).unwrap();
    assert!(languages[1] >= y + h);
}

/// The states of the models end on one line down the list, and stay there when
/// a model is installed and gets its menu.
#[test]
fn the_states_end_on_one_line_whatever_they_are() {
    let end = |rt: &Runtime<App>, words: &str| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.text.as_deref() == Some(words))
            .map(|e| (e.rect[0] + e.rect[2]).round())
            .unwrap_or_else(|| panic!("{words}"))
    };
    let none = window("speech-model-nothing-chosen");
    let one = window("speech-model-installed");
    let at = end(&none, "4.7 GB");
    assert_eq!(end(&none, "2.5 GB"), at);
    assert_eq!(end(&one, "Selected"), at);
    let both = window("speech-model-both-installed");
    assert_eq!(end(&both, "Selected"), at);
    assert_eq!(end(&both, "Installed"), at);
    assert_eq!(end(&one, "2.5 GB"), at);
}
