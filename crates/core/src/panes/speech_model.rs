//! "Speech model on this computer": what the dialog says in which the person
//! picks, downloads, stops and removes a model that turns voice messages into
//! text. Everything about the models comes from the Local AI Engine's rows
//! ([`Models`]); this file words their states and says what each press does.
//!
//! Nothing here starts anything. An [`Act`] names what a press may do, with
//! the size the person saw, and goes to the input gate as one operation.

use crate::gate::Operation;
use crate::panes::backup::of;
use crate::sizes::size;
use crate::wire::Op;
use crate::wire::speech_models::{
    Failure, Install, Job, JobState, Model, Models, Reason, Refusal, Trouble, Write,
};

mod languages;
#[cfg(test)]
mod tests;

pub use languages::{and_more, language, names_in_sight, pieces};

pub const TITLE: &str = "Speech model on this computer";
pub const ABOUT: &str = "These models turn voice messages into text on this computer.";
pub const STOP: &str = "Stop";
pub const TRY_AGAIN: &str = "Try again";
pub const LOOK_AGAIN: &str = "Look again";
pub const REMOVE_MORE: &str = "Remove…";
pub const REMOVE: &str = "Remove";
pub const CANCEL: &str = "Cancel";
pub const NOT_NOW: &str = "Not now";
pub const CLOSE: &str = "Close";
/// The button that shows fewer languages again.
pub const FEWER: &str = "Show fewer";
pub const READING: &str = "Reading the speech models…";
pub const UNREAD: &str = "The speech models couldn’t be read.";
pub const GOES_ON: &str = "It goes on when you close this.";
const STOP_NOTE: &str = "Stop starts over the next time.";
const GETTING_READY: &str = "Getting ready…";
const NOT_OFFERED: &str = "CortexKit doesn’t offer this model any more.";

/// Which model the person chose for their voice messages.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Choice {
    /// Voice and Media has no setting for it, so nothing can keep a choice.
    #[default]
    NotDeclared,
    Nothing,
    /// The model with this id.
    Model(String),
}

/// What turns voice messages into text where no model here does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Next {
    /// This engine, by the name a person knows it by.
    Engine(String),
    Nothing,
}

/// What is known on this computer besides the models.
#[derive(Clone, Copy, Debug, Default)]
pub struct Here<'a> {
    pub choice: Option<&'a Choice>,
    /// None while nobody was asked, and then nothing is said about it.
    pub next: Option<&'a Next>,
    /// The free space on the disk, in bytes.
    pub free: Option<u64>,
}

impl Here<'_> {
    fn keeps_choice(&self) -> bool {
        self.choice
            .is_some_and(|choice| *choice != Choice::NotDeclared)
    }

    fn chose(&self, id: &str) -> bool {
        matches!(self.choice, Some(Choice::Model(chosen)) if chosen == id)
    }
}

/// What one press does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// Downloads the model and makes it the chosen one, where a choice can be
    /// kept (`chooses`).
    Download {
        id: String,
        /// Names exactly the files, and how large they are together: a press
        /// for other files than the ones shown sends nothing.
        digest: String,
        bytes: u64,
        chooses: bool,
    },
    /// Makes an installed model the chosen one.
    Choose {
        id: String,
    },
    Stop {
        id: String,
        job: String,
    },
    Remove {
        id: String,
        digest: String,
    },
    /// Reads the list again. It changes nothing.
    Look,
}

impl Act {
    /// The one operation a press on it authorises. None where nothing is
    /// written.
    pub fn operation(&self) -> Option<Operation> {
        let (kind, target, choice) = match self {
            Self::Download {
                id,
                digest,
                bytes,
                chooses,
            } => {
                let chosen = if *chooses { ", chosen" } else { "" };
                let choice = format!("{digest}, {bytes} bytes{chosen}");
                (Op::SpeechModelDownload.name(), id, choice)
            }
            Self::Choose { id } => ("local_speech_model.set", id, String::new()),
            Self::Stop { id, job } => (Op::SpeechModelStop.name(), id, job.clone()),
            Self::Remove { id, digest } => (Op::SpeechModelRemove.name(), id, digest.clone()),
            Self::Look => return None,
        };
        Some(Operation {
            kind,
            target: target.clone(),
            choice,
        })
    }
}

/// A download that runs, under its model's words.
#[derive(Clone, Debug, PartialEq)]
pub struct Runs {
    /// How much of it is done, from 0 to 1.
    pub share: f32,
    /// What Stop means, or why the last press on it came to nothing.
    pub says: String,
    pub warns: bool,
    /// None until the download's id is known, and while it is being stopped.
    pub stop: Option<Act>,
}

/// A sentence at the end of a row, such as why its download failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Says {
    pub words: String,
    /// Something went wrong.
    pub warns: bool,
    pub button: Option<(&'static str, Act)>,
}

/// One model.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: String,
    pub name: String,
    /// Whether it can run here. One that can't is shown, and can't be picked.
    pub runs: bool,
    pub marked: bool,
    /// Its size, how far its download is, or how it stands, at the row's end.
    pub state: String,
    pub note: Option<String>,
    /// What it understands, in the engine's order.
    pub languages: Vec<String>,
    pub download: Option<Runs>,
    pub says: Option<Says>,
    /// Only files on this computer can be removed.
    pub remove: bool,
}

impl Row {
    /// The press that starts its failed download again, where the row offers
    /// it.
    fn again(&self) -> Option<&Act> {
        match &self.says {
            Some(Says {
                button: Some((_, act @ Act::Download { .. })),
                ..
            }) => Some(act),
            _ => None,
        }
    }
}

/// The question before a model is removed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub title: String,
    pub words: String,
    pub act: Act,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Body {
    /// The first list is awaited, and whether for long enough to say so.
    Reading {
        slow: bool,
    },
    Unread,
    /// No model can run here: these sentences stand in the list's place.
    Nothing(Vec<String>),
    Models(Vec<Row>),
}

/// The whole dialog.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub body: Body,
    /// Beside the buttons.
    pub note: Option<&'static str>,
    pub question: Option<Question>,
    /// The words of the button that closes the dialog.
    pub leave: &'static str,
    /// The one button that acts on the marked model, or reads again.
    pub main: Option<(String, Act)>,
}

impl View {
    /// Until `local_speech_model` is known, neither a second choice nor a
    /// removal based on the previous choice can be offered. Stop is about
    /// the download itself and remains available.
    pub fn await_choice(&mut self) {
        if let Body::Models(rows) = &mut self.body {
            self.main = None;
            self.question = None;
            self.leave = CLOSE;
            for row in rows {
                row.remove = false;
                if row.again().is_some()
                    && let Some(says) = &mut row.says
                {
                    says.button = None;
                }
            }
        }
    }

    pub fn rows(&self) -> &[Row] {
        match &self.body {
            Body::Models(rows) => rows,
            _ => &[],
        }
    }

    pub fn row(&self, id: &str) -> Option<&Row> {
        self.rows().iter().find(|row| row.id == id)
    }

    pub fn marked(&self) -> Option<&Row> {
        self.rows().iter().find(|row| row.marked)
    }

    /// The model after the marked one, or before it, among those that can be
    /// picked. None past the first and the last.
    pub fn beside(&self, down: bool) -> Option<&str> {
        let ids: Vec<&Row> = self.rows().iter().filter(|row| row.runs).collect();
        let at = ids.iter().position(|row| row.marked)?;
        let next = if down { at + 1 } else { at.checked_sub(1)? };
        ids.get(next).map(|row| row.id.as_str())
    }

    /// Whether a press on `act` is offered now, wherever it stands.
    pub fn offers(&self, act: &Act) -> bool {
        if let Some(question) = &self.question {
            return question.act == *act;
        }
        let main = self.main.iter().map(|(_, act)| act);
        let rows = self.rows().iter().flat_map(|row| {
            let stop = row.download.as_ref().and_then(|runs| runs.stop.as_ref());
            let says = row.says.as_ref().and_then(|says| says.button.as_ref());
            stop.into_iter().chain(says.map(|(_, act)| act))
        });
        main.chain(rows).any(|offered| offered == act)
    }

    /// What Return does from anywhere in the list: the main button's press, or
    /// the marked model's Try again where the foot has no button of its own.
    pub fn on_return(&self) -> Option<&Act> {
        if self.question.is_some() {
            return None;
        }
        self.main
            .as_ref()
            .map(|(_, act)| act)
            .or_else(|| self.marked()?.again())
    }
}

/// Why a model can't run here, in words.
fn why_not(reason: Reason) -> &'static str {
    match reason {
        Reason::DeviceBelowFloor => "Needs more memory than this computer has.",
        Reason::DeviceMissing => "Needs a graphics chip that this computer doesn’t have.",
        Reason::DriverMissing => "Needs the graphics driver. Install it, then look again.",
        Reason::NotSupportedOnPlatform => "Doesn’t run on this kind of computer.",
        Reason::WorkerMissing => "A part of CortexKit that runs it is missing. Run ck setup again.",
        Reason::Unknown => "Can’t run on this computer.",
    }
}

/// Whether the person can change what the reason says, and then look again.
fn can_be_changed(reason: Reason) -> bool {
    matches!(reason, Reason::DriverMissing | Reason::WorkerMissing)
}

/// The models as they stand in the list: those that can run first, and among
/// them Qwen3-ASR. The order never depends on how a download stands.
fn ordered(rows: &[Model]) -> Vec<&Model> {
    let mut rows: Vec<&Model> = rows.iter().collect();
    rows.sort_by_key(|row| (!row.runs(), !row.id.starts_with("qwen3-asr"), &row.name));
    rows
}

/// What the dialog shows. `picked` is the model the person marked in it, if
/// they did, and `asks` the one they want to remove.
pub fn view(models: &Models, picked: Option<&str>, asks: Option<&str>, here: Here<'_>) -> View {
    let Some(rows) = models.rows() else {
        return without_rows(models);
    };
    let ordered = ordered(rows);
    if !ordered.iter().any(|row| row.runs()) {
        return nothing_runs(&ordered, here.next);
    }
    let can_mark = |id: &str| ordered.iter().any(|row| row.id == id && row.runs());
    let chosen = match here.choice {
        Some(Choice::Model(id)) => Some(id.as_str()),
        _ => None,
    };
    let marked = picked
        .filter(|id| can_mark(id))
        .or_else(|| chosen.filter(|id| can_mark(id)))
        .or_else(|| ordered.first().map(|row| row.id.as_str()));
    let drawn: Vec<Row> = ordered
        .iter()
        .map(|model| row(models, model, marked == Some(&model.id), &here))
        .collect();
    let main = ordered
        .iter()
        .zip(&drawn)
        .find(|(_, row)| row.marked)
        .and_then(|(model, row)| main(models, model, row, &here));
    let undecided = main.is_some() || drawn.iter().any(|row| row.marked && row.again().is_some());
    View {
        note: drawn
            .iter()
            .any(|row| row.download.is_some())
            .then_some(GOES_ON),
        question: asks
            .and_then(|id| ordered.iter().find(|model| model.id == id))
            .zip(asks.and_then(|id| drawn.iter().find(|row| row.id == id)))
            .and_then(|(model, row)| question(model, row, &here)),
        leave: if undecided { NOT_NOW } else { CLOSE },
        main,
        body: Body::Models(drawn),
    }
}

/// The dialog with no list in it: `main` is its only button that acts.
fn bare(body: Body, main: Option<(String, Act)>) -> View {
    View {
        body,
        note: None,
        question: None,
        leave: CLOSE,
        main,
    }
}

fn without_rows(models: &Models) -> View {
    if models.unread() {
        return bare(Body::Unread, Some((TRY_AGAIN.into(), Act::Look)));
    }
    let slow = models.slow();
    bare(Body::Reading { slow }, None)
}

fn nothing_runs(rows: &[&Model], next: Option<&Next>) -> View {
    let changes = rows
        .iter()
        .map(|row| row.reason())
        .find(|reason| can_be_changed(*reason));
    let mut lines = match changes {
        Some(reason) => vec![
            "No speech model can run on this computer yet.".to_owned(),
            why_not(reason).into(),
        ],
        None => vec!["No speech model can run on this computer.".to_owned()],
    };
    lines.extend(next.map(|next| match next {
        Next::Engine(name) => format!("Your voice messages go to {name}."),
        Next::Nothing => "Voice messages can’t be turned into text here.".into(),
    }));
    let look = changes.map(|_| (LOOK_AGAIN.to_owned(), Act::Look));
    bare(Body::Nothing(lines), look)
}

/// The press that downloads `model`. None where the engine doesn't say how
/// large it is: nobody starts a download without having seen its size.
fn download(model: &Model, here: &Here<'_>) -> Option<Act> {
    Some(Act::Download {
        id: model.id.clone(),
        digest: model.manifest_digest.clone(),
        bytes: model.size()?,
        chooses: here.keeps_choice(),
    })
}

/// The foot's button for the marked model.
fn main(models: &Models, model: &Model, row: &Row, here: &Here<'_>) -> Option<(String, Act)> {
    if models.sending(&model.id).is_some() || row.download.is_some() || row.again().is_some() {
        return None;
    }
    if model.installed() {
        let use_it = here.keeps_choice() && !here.chose(&model.id);
        let act = Act::Choose {
            id: model.id.clone(),
        };
        return use_it.then(|| ("Use this model".into(), act));
    }
    let act = download(model, here)?;
    Some((format!("Download {}", size(model.size()?)), act))
}

fn row(models: &Models, model: &Model, marked: bool, here: &Here<'_>) -> Row {
    let id = model.id.as_str();
    let job = models.job(id);
    let sending = models.sending(id);
    let runs = job.filter(|job| job.state.runs());
    let begins = matches!(sending, Some(Write::Download { .. }));
    let download = (begins || runs.is_some()).then(|| running(models, id, runs));
    let on_disk = model.on_disk();
    let state = match (sending, job.map(|job| job.state)) {
        (Some(Write::Remove), _) => "Removing…".into(),
        (Some(Write::Download { .. }), _) | (_, Some(JobState::Queued)) => GETTING_READY.into(),
        (_, Some(JobState::Downloading(far))) => of(far.done, far.total),
        (_, Some(JobState::Verifying)) => "Checking the download…".into(),
        (_, Some(JobState::Failed(_))) => "Couldn’t download".into(),
        _ if model.installed() && here.chose(id) => "Selected".into(),
        _ if model.installed() => "Installed".into(),
        _ if model.runs() => model.size().map(size).unwrap_or_default(),
        _ => String::new(),
    };
    Row {
        id: id.to_owned(),
        name: model.name.clone(),
        runs: model.runs(),
        marked,
        state,
        note: model
            .note
            .as_deref()
            .map(str::trim)
            .filter(|note| !note.is_empty())
            .map(str::to_owned),
        languages: languages::names(model.languages.as_deref().unwrap_or_default()),
        says: if download.is_some() || sending.is_some() {
            None
        } else {
            says(models, model, job, here)
        },
        remove: on_disk && download.is_none() && sending.is_none(),
        download,
    }
}

/// How the download of the model `id` runs. `job` is none until the engine has
/// answered with one.
fn running(models: &Models, id: &str, job: Option<&Job>) -> Runs {
    let share = match job.map(|job| (job.state, job.got)) {
        Some((JobState::Verifying, _)) => 1.,
        Some((_, Some(far))) => (far.done as f64 / far.total as f64) as f32,
        _ => 0.,
    };
    let trouble = match models.trouble(id) {
        Some((write @ Write::Stop { .. }, trouble)) => Some(came_to(models, write, trouble)),
        _ => None,
    };
    Runs {
        share,
        warns: trouble.is_some(),
        says: trouble.unwrap_or_else(|| STOP_NOTE.into()),
        stop: job
            .filter(|_| models.sending(id).is_none())
            .map(|job| Act::Stop {
                id: id.to_owned(),
                job: job.id().to_owned(),
            }),
    }
}

/// The sentence at the end of the row of `model`, which has no download under
/// way.
fn says(models: &Models, model: &Model, job: Option<&Job>, here: &Here<'_>) -> Option<Says> {
    let quiet = |words: &str| Says {
        words: words.to_owned(),
        warns: false,
        button: None,
    };
    if !model.runs() {
        let reason = model.reason();
        return Some(Says {
            button: can_be_changed(reason).then_some((LOOK_AGAIN, Act::Look)),
            ..quiet(why_not(reason))
        });
    }
    if let Some((write, trouble)) = models.trouble(&model.id) {
        return Some(Says {
            warns: true,
            ..quiet(&came_to(models, write, trouble))
        });
    }
    match job.map(|job| (job.state, job)) {
        Some((JobState::Failed(failure), job)) => {
            let again = (failure != Failure::NoSpace)
                .then(|| download(model, here))
                .flatten();
            Some(Says {
                warns: true,
                button: again.map(|act| (TRY_AGAIN, act)),
                ..quiet(&failed(failure, model.size(), job, here.free))
            })
        }
        Some((JobState::Cancelled, _)) => Some(quiet(
            "The download was stopped. It starts over the next time.",
        )),
        _ if model.install_state == Install::Stale => {
            Some(quiet("There’s a newer version. The old one can’t be used."))
        }
        _ => None,
    }
}

/// Why a download failed. The size stands in the sentence, because Try again
/// beside it starts a download of that size.
fn failed(failure: Failure, bytes: Option<u64>, job: &Job, free: Option<u64>) -> String {
    let whole = bytes.map(size);
    let of_size = whole
        .as_deref()
        .map(|whole| format!(" of {whole}"))
        .unwrap_or_default();
    match failure {
        // The engine doesn't say how much is free. The service that watches
        // the disk does, unless it knows nothing or looked too early.
        Failure::NoSpace => match (&whole, free.filter(|free| bytes.is_some_and(|b| *free < b))) {
            (Some(whole), Some(free)) => format!("Needs {whole}, {} are free.", size(free)),
            (Some(whole), None) => format!("Needs {whole} of free space."),
            (None, _) => "Needs more free space.".into(),
        },
        Failure::Interrupted => match job.got {
            Some(far) => {
                let far = of(far.done, far.total);
                format!("The download stopped at {far}. It goes on where it was.")
            }
            None => format!("The download{of_size} stopped. It goes on where it was."),
        },
        Failure::Damaged => {
            let whole = whole
                .map(|whole| format!(" The download is {whole}."))
                .unwrap_or_default();
            format!("The file was damaged and has been thrown away.{whole}")
        }
        Failure::Other => format!("The download{of_size} didn’t work."),
    }
}

/// Why a press came to nothing.
fn came_to(models: &Models, write: &Write, trouble: &Trouble) -> String {
    let words = match (write, trouble) {
        (_, Trouble::NotSent(words)) => return words.clone(),
        (_, Trouble::Refused(Refusal::InUse(Some(by)))) => {
            // Without its row there is no name to give, and an id is none.
            if let Some(other) = models.model(by) {
                return format!("{} still needs this one.", other.name);
            }
            "Another model still needs this one."
        }
        (_, Trouble::Refused(Refusal::InUse(None))) => {
            "It’s being used right now. Try again in a moment."
        }
        (_, Trouble::Refused(Refusal::Unknown)) => NOT_OFFERED,
        (_, Trouble::Refused(Refusal::CantRun)) => why_not(Reason::Unknown),
        (Write::Download { .. }, Trouble::Refused(Refusal::Other)) => {
            "CortexKit didn’t start the download."
        }
        (Write::Stop { .. }, Trouble::Refused(Refusal::Other)) => {
            "CortexKit didn’t stop the download."
        }
        (Write::Remove, Trouble::Refused(Refusal::Other)) => "CortexKit didn’t remove it.",
        (Write::Download { .. }, Trouble::NothingCame) => {
            "CortexKit didn’t answer, and nothing is being downloaded."
        }
        (Write::Stop { .. }, Trouble::NothingCame) => {
            "CortexKit didn’t answer, and the download goes on."
        }
        (Write::Remove, Trouble::NothingCame) => {
            "CortexKit didn’t answer, and nothing was removed."
        }
        (Write::Download { .. }, Trouble::NobodyKnows) => {
            "CortexKit didn’t answer, so the download may be running already. Trying again \
             doesn’t start it twice."
        }
        (Write::Stop { .. }, Trouble::NobodyKnows) => {
            "CortexKit didn’t answer, so the download may go on."
        }
        (Write::Remove, Trouble::NobodyKnows) => {
            "CortexKit didn’t answer, so it may be removed already."
        }
    };
    words.to_owned()
}

/// The question before `model` is removed. None once its row doesn't offer
/// that any more.
fn question(model: &Model, row: &Row, here: &Here<'_>) -> Option<Question> {
    if !row.remove {
        return None;
    }
    // The files prepared for the installed backend can take more space than
    // the download. Only the engine knows how much a removal actually frees.
    let mut words = vec!["You can download it again later.".to_owned()];
    if here.chose(&model.id) {
        words.extend(here.next.map(|next| match next {
            Next::Engine(name) => format!("Voice messages then go to {name}."),
            Next::Nothing => "Voice messages then need another model.".into(),
        }));
    }
    Some(Question {
        title: format!("Remove {}?", model.name),
        words: words.join(" "),
        act: Act::Remove {
            id: model.id.clone(),
            digest: model.manifest_digest.clone(),
        },
    })
}
