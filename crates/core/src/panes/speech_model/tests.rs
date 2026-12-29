//! What the dialog says for each state, without a window. The rows are the
//! engine's recorded ones (`fixtures/models-catalog-speech-v1-pretag`), with
//! the changes a test names, and the downloads the made-up samples in
//! `fixtures/speech-models-made-up`.

use std::time::Instant;

use serde_json::Value;

use super::*;
use crate::wire::speech_models::{Answer, Followed, catalog, status_reply};

const LIST: &str = fixture!("models-catalog-speech-v1-pretag/nothing-installed.json");
const SMALL_MAC: &str = fixture!("models-catalog-speech-v1-pretag/small-mac.json");
const DOWNLOADING: &str = fixture!("speech-models-made-up/status-downloading.json");
const STORAGE_FULL: &str = fixture!("speech-models-made-up/status-failed-storage-full.json");
const NETWORK: &str = fixture!("speech-models-made-up/status-failed-network.json");
const DAMAGED: &str = fixture!("speech-models-made-up/status-failed-artifact-invalid.json");
const LOADING: &str = fixture!("speech-models-made-up/status-failed-model-loading.json");
const CANCELLED: &str = fixture!("speech-models-made-up/status-cancelled.json");
const VERIFYING: &str = fixture!("speech-models-made-up/status-verifying.json");
const QUEUED: &str = fixture!("speech-models-made-up/status-queued.json");

const QWEN: &str = "qwen3-asr-1.7b";
const PARAKEET: &str = "parakeet-tdt-0.6b-v3";
const JOB: &str = "job_00000000000000000000000000000001";

/// The two speech models, with `edit` made to each row.
fn models(edit: impl Fn(&str, &mut Value)) -> Models {
    changed(LIST, edit)
}

fn changed(exchange: &str, edit: impl Fn(&str, &mut Value)) -> Models {
    let mut exchange: Value = serde_json::from_str(exchange).unwrap();
    let mut reply = exchange["response"].take();
    for row in reply["result"]["models"].as_array_mut().unwrap() {
        let id = row["id"].as_str().unwrap().to_owned();
        edit(&id, row);
    }
    Models::shown(catalog(reply.to_string().as_bytes()).unwrap())
}

fn plain() -> Models {
    models(|_, _| {})
}

fn installed(ids: &[&str]) -> Models {
    models(|id, row| {
        if ids.contains(&id) {
            row["install_state"] = "installed".into();
        }
    })
}

/// Whether each of the two can't run here, with the engine's reason.
fn refusing(qwen: Option<&str>, parakeet: Option<&str>) -> Models {
    models(|id, row| {
        let reason = if id == QWEN { qwen } else { parakeet };
        if let Some(reason) = reason {
            for backend in row["backends"].as_array_mut().unwrap() {
                if backend["runnable"] == true {
                    backend["runnable"] = false.into();
                    backend["reason"] = reason.into();
                }
            }
            row["download_bytes"] = 0.into();
        }
    })
}

fn status(body: &str) -> crate::wire::speech_models::Status {
    match status_reply(Ok(body.as_bytes().to_vec())) {
        Followed::Stands(status) => status,
        other => panic!("{other:?}"),
    }
}

fn with(body: &str) -> Models {
    plain().with_job(QWEN, status(body))
}

fn chose(id: &str) -> Choice {
    Choice::Model(id.into())
}

fn here<'a>(choice: &'a Choice) -> Here<'a> {
    Here {
        choice: Some(choice),
        ..Here::default()
    }
}

fn shown(models: &Models, choice: &Choice) -> View {
    view(models, None, None, here(choice))
}

fn main_label(view: &View) -> Option<&str> {
    view.main.as_ref().map(|(label, _)| label.as_str())
}

fn says(view: &View, id: &str) -> String {
    view.row(id).unwrap().says.as_ref().unwrap().words.clone()
}

#[test]
fn with_nothing_chosen_qwen_stands_first_and_marked() {
    let view = shown(&plain(), &Choice::Nothing);
    let rows = view.rows();
    let names: Vec<_> = rows.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(names, ["Qwen3-ASR 1.7B", "Parakeet TDT 0.6B v3"]);
    assert!(rows[0].marked && !rows[1].marked);
    assert_eq!(rows[0].state, "4.7 GB");
    assert_eq!(rows[1].state, "2.5 GB");
    assert_eq!(main_label(&view), Some("Download 4.7 GB"));
    assert_eq!(view.leave, "Not now");
    assert_eq!(view.note, None);
    assert_eq!(rows[0].languages.len(), 22);
    assert_eq!(rows[0].says, None);
}

/// One press writes the choice and downloads, and names the size that stands
/// on the button.
#[test]
fn a_press_names_the_files_the_size_and_the_choice() {
    let press = |choice: &Choice| {
        let view = shown(&plain(), choice);
        view.main.unwrap().1.operation().unwrap()
    };
    let digest = "889a774e6ceae4306d8970febd55b74bdf1a808b6020e65e980439d73acca2a3";
    let operation = press(&Choice::Nothing);
    assert_eq!(operation.kind, "models.download");
    assert_eq!(operation.target, QWEN);
    assert_eq!(
        operation.choice,
        format!("{digest}, 4703055333 bytes, chosen")
    );
    let operation = press(&Choice::NotDeclared);
    assert_eq!(operation.choice, format!("{digest}, 4703055333 bytes"));
}

#[test]
fn the_mark_goes_where_the_person_put_it() {
    let models = installed(&[QWEN]);
    let chosen = chose(QWEN);
    let view = view(&models, Some(PARAKEET), None, here(&chosen));
    assert!(view.row(PARAKEET).unwrap().marked);
    assert_eq!(view.row(QWEN).unwrap().state, "Selected");
    assert_eq!(main_label(&view), Some("Download 2.5 GB"));
    assert_eq!(view.beside(false), Some(QWEN));
    assert_eq!(view.beside(true), None, "the last one");
}

#[test]
fn a_chosen_and_installed_model_leaves_nothing_to_decide() {
    let view = shown(&installed(&[QWEN]), &chose(QWEN));
    assert_eq!(view.main, None);
    assert_eq!(view.on_return(), None);
    assert_eq!(view.leave, "Close");
    assert!(view.row(QWEN).unwrap().remove);
    assert!(!view.row(PARAKEET).unwrap().remove);
}

#[test]
fn an_installed_model_is_used_only_where_a_choice_can_be_kept() {
    let models = installed(&[QWEN, PARAKEET]);
    let chosen = chose(QWEN);
    let one = view(&models, Some(PARAKEET), None, here(&chosen));
    assert_eq!(main_label(&one), Some("Use this model"));
    assert_eq!(
        one.on_return().unwrap().operation().unwrap().kind,
        "local_speech_model.set"
    );
    let undeclared = view(&models, Some(PARAKEET), None, here(&Choice::NotDeclared));
    assert_eq!(undeclared.main, None);
}

#[test]
fn a_model_that_cannot_run_is_shown_with_its_reason_and_never_picked() {
    let models = changed(SMALL_MAC, |_, _| {});
    // Even one that was chosen before the computer lost what it needs.
    let view = view(&models, Some(QWEN), None, here(&chose(QWEN)));
    let [parakeet, qwen] = view.rows() else {
        panic!("two rows");
    };
    assert!(parakeet.marked && parakeet.runs);
    assert!(!qwen.marked && !qwen.runs);
    assert_eq!(qwen.state, "", "no size: nothing of it can be downloaded");
    assert_eq!(
        says(&view, QWEN),
        "Needs more memory than this computer has."
    );
    assert_eq!(view.beside(true), None, "the arrows pass it by");
    assert_eq!(main_label(&view), Some("Download 2.5 GB"));
}

#[test]
fn every_reason_has_its_sentence() {
    for (reason, words, look) in [
        (
            "device_below_floor",
            "Needs more memory than this computer has.",
            false,
        ),
        (
            "device_missing",
            "Needs a graphics chip that this computer doesn’t have.",
            false,
        ),
        (
            "driver_missing",
            "Needs the graphics driver. Install it, then look again.",
            true,
        ),
        (
            "not_supported_on_platform",
            "Doesn’t run on this kind of computer.",
            false,
        ),
        (
            "worker_missing",
            "A part of CortexKit that runs it is missing. Run ck setup again.",
            true,
        ),
        ("moon_too_full", "Can’t run on this computer.", false),
    ] {
        let view = shown(&refusing(Some(reason), None), &Choice::Nothing);
        let says = view.row(QWEN).unwrap().says.clone().unwrap();
        assert_eq!(says.words, words);
        assert_eq!(says.button.is_some(), look, "{reason}");
        assert!(!says.warns);
    }
}

#[test]
fn where_none_runs_one_sentence_stands_for_the_list() {
    let choice = Choice::Nothing;
    let models = refusing(Some("device_missing"), Some("device_missing"));
    let lines = |models: &Models, next: Option<&Next>| {
        let view = view(
            models,
            None,
            None,
            Here {
                next,
                ..here(&choice)
            },
        );
        assert_eq!(view.leave, "Close");
        let main = view.main.map(|(label, _)| label);
        match view.body {
            Body::Nothing(lines) => (lines.join(" "), main),
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(
        lines(&models, None),
        ("No speech model can run on this computer.".into(), None)
    );
    let engine = Next::Engine("this Mac’s own speech recognition".into());
    assert_eq!(
        lines(&models, Some(&engine)).0,
        "No speech model can run on this computer. Your voice messages go to this Mac’s own \
         speech recognition."
    );
    assert_eq!(
        lines(&models, Some(&Next::Nothing)).0,
        "No speech model can run on this computer. Voice messages can’t be turned into text here."
    );
    // What the person can change is said, with the way to look again.
    let driver = refusing(Some("driver_missing"), Some("driver_missing"));
    assert_eq!(
        lines(&driver, None),
        (
            "No speech model can run on this computer yet. Needs the graphics driver. Install \
             it, then look again."
                .into(),
            Some("Look again".into())
        )
    );
}

#[test]
fn a_download_shows_how_far_it_is_and_can_be_stopped() {
    let choice = chose(QWEN);
    for (body, state, share) in [
        (QUEUED, "Getting ready…", 0.),
        (DOWNLOADING, "2.1 of 4.7 GB", 2.1 / 4.7),
        (VERIFYING, "Checking the download…", 1.),
    ] {
        let view = shown(&with(body), &choice);
        let row = view.row(QWEN).unwrap();
        let runs = row.download.as_ref().unwrap();
        assert_eq!(row.state, state);
        assert!((runs.share - share).abs() < 0.001, "{state}");
        assert_eq!(runs.says, "Stop starts over the next time.");
        let stop = runs.stop.as_ref().unwrap().operation().unwrap();
        assert_eq!(
            (stop.kind, stop.target.as_str(), stop.choice.as_str()),
            ("models.download.cancel", QWEN, JOB)
        );
        assert_eq!(view.note, Some("It goes on when you close this."));
        assert_eq!(view.main, None);
        assert_eq!(view.leave, "Close");
        assert_eq!(view.on_return(), None, "Return never stops it");
    }
    // The other one can be downloaded meanwhile.
    let other = view(&with(DOWNLOADING), Some(PARAKEET), None, here(&choice));
    assert_eq!(main_label(&other), Some("Download 2.5 GB"));
}

#[test]
fn from_the_press_to_the_answer_the_row_gets_ready() {
    let mut models = plain();
    models.download(QWEN, || "key".into());
    let view = shown(&models, &chose(QWEN));
    let row = view.row(QWEN).unwrap();
    assert_eq!(row.state, "Getting ready…");
    assert_eq!(row.download.as_ref().unwrap().stop, None, "no id to stop");
    assert_eq!(view.main, None);
}

/// Each failure says what it means for the next try, and the size where Try
/// again stands, because that press downloads so much.
#[test]
fn every_failure_says_what_comes_next() {
    let choice = chose(QWEN);
    let free = |models: &Models, free| {
        view(
            models,
            None,
            None,
            Here {
                free,
                ..here(&choice)
            },
        )
    };
    let full = with(STORAGE_FULL);
    let known = free(&full, Some(2_300_000_000));
    assert_eq!(known.row(QWEN).unwrap().state, "Couldn’t download");
    assert_eq!(says(&known, QWEN), "Needs 4.7 GB, 2.3 GB are free.");
    assert_eq!(known.row(QWEN).unwrap().again(), None);
    assert_eq!(main_label(&known), Some("Download 4.7 GB"));
    // A reading that says there is room is older than the failure.
    for old in [None, Some(5_000_000_000)] {
        assert_eq!(says(&free(&full, old), QWEN), "Needs 4.7 GB of free space.");
    }

    let stopped = with(DOWNLOADING).with_job(QWEN, status(NETWORK));
    for (models, words) in [
        (
            stopped,
            "The download stopped at 2.1 of 4.7 GB. It goes on where it was.",
        ),
        (
            with(NETWORK),
            "The download of 4.7 GB stopped. It goes on where it was.",
        ),
        (
            with(DAMAGED),
            "The file was damaged and has been thrown away. The download is 4.7 GB.",
        ),
        (with(LOADING), "The download of 4.7 GB didn’t work."),
    ] {
        let view = shown(&models, &choice);
        assert_eq!(says(&view, QWEN), words);
        let says = view.row(QWEN).unwrap().says.clone().unwrap();
        assert!(says.warns && words.contains("4.7 GB"));
        let (label, act) = says.button.unwrap();
        assert_eq!(label, "Try again");
        assert_eq!(act.operation().unwrap().kind, "models.download");
        assert_eq!(view.main, None, "one button for one thing");
        assert_eq!(view.on_return(), Some(&act));
        assert_eq!(view.leave, "Not now");
    }
}

#[test]
fn a_stopped_download_starts_over() {
    let view = shown(&with(CANCELLED), &chose(QWEN));
    let row = view.row(QWEN).unwrap();
    assert_eq!(row.state, "4.7 GB");
    let says = row.says.as_ref().unwrap();
    assert_eq!(
        says.words,
        "The download was stopped. It starts over the next time."
    );
    assert!(!says.warns, "it went as the person wanted");
    assert_eq!(main_label(&view), Some("Download 4.7 GB"));
}

/// A model whose size isn't given can't be downloaded: the person would start
/// something of which they don't know how large it is.
#[test]
fn nothing_downloads_without_its_size() {
    let unsized_ = |body: Option<&str>| {
        let mut models = models(|_, row| {
            row.as_object_mut().unwrap().remove("download_bytes");
        });
        if let Some(body) = body {
            models = models.with_job(QWEN, status(body));
        }
        shown(&models, &Choice::Nothing)
    };
    let view = unsized_(None);
    assert!(view.row(QWEN).unwrap().state.is_empty());
    assert_eq!(view.main, None);
    let failed = unsized_(Some(NETWORK));
    assert_eq!(failed.on_return(), None);
    assert_eq!(
        says(&failed, QWEN),
        "The download stopped. It goes on where it was."
    );
}

#[test]
fn removing_asks_and_the_chosen_one_says_what_comes_after() {
    let models = installed(&[QWEN, PARAKEET]);
    let chosen = chose(QWEN);
    let engine = Next::Engine("this Mac’s own speech recognition".into());
    let asked = |id, next| {
        let view = view(
            &models,
            None,
            Some(id),
            Here {
                next,
                ..here(&chosen)
            },
        );
        let question = view.question.clone().unwrap();
        assert!(view.offers(&question.act));
        assert_eq!(view.on_return(), None, "Return removes nothing");
        question
    };
    let question = asked(QWEN, Some(&Next::Nothing));
    assert_eq!(question.title, "Remove Qwen3-ASR 1.7B?");
    assert_eq!(
        question.words,
        "You can download it again later. Voice messages then need another model."
    );
    assert_eq!(question.act.operation().unwrap().kind, "models.remove");
    assert_eq!(
        asked(QWEN, Some(&engine)).words,
        "You can download it again later. Voice messages then go to this Mac’s own speech recognition."
    );
    assert_eq!(asked(QWEN, None).words, "You can download it again later.");
    assert_eq!(
        asked(PARAKEET, Some(&Next::Nothing)).words,
        "You can download it again later."
    );
    // Gone meanwhile, there is nothing to ask.
    let gone = view(&plain(), None, Some(QWEN), here(&chosen));
    assert_eq!(gone.question, None);
}

#[test]
fn a_removal_that_was_refused_says_what_holds_the_model() {
    let refused = |refusal| {
        let mut models = installed(&[QWEN, PARAKEET]);
        models.remove(PARAKEET);
        assert_eq!(
            shown(&models, &chose(QWEN)).row(PARAKEET).unwrap().state,
            "Removing…"
        );
        models.answered(PARAKEET, Answer::Refused(refusal));
        let view = shown(&models, &chose(QWEN));
        assert!(view.row(PARAKEET).unwrap().remove);
        says(&view, PARAKEET)
    };
    assert_eq!(
        refused(Refusal::InUse(Some(QWEN.into()))),
        "Qwen3-ASR 1.7B still needs this one."
    );
    assert_eq!(
        refused(Refusal::InUse(None)),
        "It’s being used right now. Try again in a moment."
    );
    let unnamed = refused(Refusal::InUse(Some("another-model".into())));
    assert!(!unnamed.contains("another-model"), "an id is no name");
}

#[test]
fn a_list_that_is_awaited_or_missing_has_no_rows() {
    let mut models = Models::default();
    assert_eq!(
        shown(&models, &Choice::Nothing).body,
        Body::Reading { slow: false }
    );
    models.look();
    let now = Instant::now();
    let asked = models.next_reads(true, now);
    let [crate::wire::speech_models::Ask::List(ticket)] = asked[..] else {
        panic!("the list is due");
    };
    models.list_answered(ticket, Err(crate::wire::speech_models::Unread));
    let view = shown(&models, &Choice::Nothing);
    assert_eq!(view.body, Body::Unread);
    assert_eq!(view.main, Some(("Try again".into(), Act::Look)));
    assert_eq!(view.on_return(), Some(&Act::Look));
    assert_eq!(Act::Look.operation(), None, "a read asks no gate");
}

/// Two models of the engine's own words, whatever it is asked first.
#[test]
fn a_row_without_the_newer_members_still_shows() {
    let models = models(|_, row| {
        for member in ["languages", "publisher", "note", "seconds_per_minute"] {
            row.as_object_mut().unwrap().remove(member);
        }
    });
    let view = shown(&models, &Choice::Nothing);
    let row = view.row(QWEN).unwrap();
    assert_eq!(row.note, None);
    assert!(row.languages.is_empty());
    assert_eq!(main_label(&view), Some("Download 4.7 GB"));
}

mod in_words {
    use super::super::languages::names;
    use super::super::{and_more, language, names_in_sight, pieces};

    fn codes(codes: &[&str]) -> Vec<String> {
        codes.iter().map(|code| (*code).to_owned()).collect()
    }

    #[test]
    fn a_language_is_named_and_a_code_never_shown() {
        assert_eq!(language("de"), Some("German"));
        assert_eq!(language("pt-BR"), Some("Portuguese"));
        assert_eq!(language("yue"), Some("Cantonese"));
        assert_eq!(language("qqx"), None);
        assert_eq!(
            names(&codes(&["en", "qqx", "pt", "pt-BR", "qqy"])),
            ["English", "Portuguese", "2 others"]
        );
        assert_eq!(names(&codes(&["en", "qqx"])), ["English", "1 other"]);
    }

    /// Every language of the two models has its name here.
    #[test]
    fn both_models_languages_are_all_named() {
        let view = super::shown(&super::plain(), &super::Choice::Nothing);
        for (row, count) in view.rows().iter().zip([22, 25]) {
            assert_eq!(row.languages.len(), count, "{}", row.name);
            assert!(row.languages.iter().all(|name| !name.contains("other")));
        }
    }

    #[test]
    fn the_words_read_as_a_sentence_does() {
        let names = codes(&["Czech", "Danish", "Dutch"]);
        assert_eq!(pieces(&names, 3), ["Czech,", "Danish", "and Dutch"]);
        assert_eq!(pieces(&names, 2), ["Czech,", "Danish"]);
        assert_eq!(pieces(&names[..1], 1), ["Czech"]);
        assert_eq!(pieces(&names[..2], 2), ["Czech", "and Danish"]);
        assert_eq!(pieces(&[], 0), Vec::<String>::new());
        assert_eq!(and_more(12), "and 12 more");
    }

    /// The names take two lines at most, with the button that opens the rest
    /// on the second.
    #[test]
    fn as_many_names_stand_as_two_lines_hold() {
        // Ten points a letter, and none between two words.
        let width = |words: &str| 10. * words.chars().count() as f32;
        let names = codes(&["Czech", "Danish", "Dutch", "English", "Finnish"]);
        // "Czech, Danish, Dutch," and "English and Finnish".
        assert_eq!(names_in_sight(&names, 0., 200., width), 5);
        // "Czech, Danish," and "Dutch and 2 more".
        assert_eq!(names_in_sight(&names, 0., 170., width), 3);
        assert_eq!(names_in_sight(&names, 0., 10., width), 1, "never none");
        assert_eq!(names_in_sight(&[], 0., 200., width), 0);
    }
}
