//! The programs the chats run in, such as OpenCode 2, on this computer: which
//! chats can't come because theirs is missing, what Review says when Import
//! will install one first, and the steps of that installation, which stand
//! above the import's own.
//!
//! How a program stands comes from Third-Party Harnesses' rows, through
//! [`crate::panes::harness_install`]. A program CortexKit can't install
//! keeps its chats out: installing it by hand wouldn't help, because the
//! service wouldn't find or start that copy. While nothing is known about a
//! program, its chats come as they always did.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use crate::panes::harness_install::{self as install, Failure};
use crate::wire::harness_programs::{Label, OPENCODE, Program, Programs, State, Write};
use crate::wire::import_run::{Row, RowKind, RowState, Run};
use crate::wire::mc_import::{OPENCODE2, PI, Scan};

use super::TRY_AGAIN;
use super::found::off;
use super::run::{Button, Line, Mark, READY, RetryEdits, WAITS, without_chats};
use super::runner_of;
use super::setup::Setup;

/// Under the lines about chats that can't come, when no other chat is left.
pub const REMEMBERED: &str =
    "What your agents remembered stays in Legacy Magic Context until then.";
pub const NOTHING_IMPORTED: &str = "Nothing was imported.";
/// In the foot while the programs are looked at for the first time.
pub const CHECKING: &str = "Checking…";

/// The code Prefrontal stops a chat with whose program isn't there. It comes
/// before anything of that chat is made.
const NOT_INSTALLED: &str = "harness_not_installed";

/// The program an imported chat of `harness` runs in, as the status names
/// it. None for Oh My Pi, whose chats go on in Model Runner.
pub fn program_of(harness: &str) -> Option<&'static str> {
    install::chat_program(runner_of(harness)?.1)
}

/// The programs an import found missing after the status said nothing of
/// it, each with how many status reads had been answered by then.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Missing(BTreeMap<&'static str, u64>);

impl Missing {
    pub fn note(&mut self, program: &'static str, programs: &Programs) {
        self.0.insert(program, programs.answers());
    }

    /// Whether `program` still counts as missing: until a status read made
    /// since says that it is ready.
    fn holds(&self, program: &str, programs: &Programs) -> bool {
        self.0.contains_key(program)
            && (self.unread(program, programs) || !ready(program, programs))
    }

    /// Whether the programs weren't looked at since `program` was missing.
    fn unread(&self, program: &str, programs: &Programs) -> bool {
        self.0
            .get(program)
            .is_some_and(|answers| programs.answers() <= *answers)
    }
}

/// How the programs stand on this computer, as far as the app knows.
#[derive(Clone, Copy)]
pub struct Stands<'a> {
    pub programs: &'a Programs,
    pub missing: &'a Missing,
    /// The harnesses, as routing lists models for them, whose program became
    /// ready only just now.
    pub fresh: &'a BTreeSet<&'static str>,
    pub routing: Option<&'a str>,
}

/// What a project's page can do about a program while routing offers no model
/// for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Offer {
    /// Nobody knows yet how it stands: the first look is still out.
    Unread,
    Installing,
    /// It isn't ready, which `words` say, and the button `label` opens its
    /// installation.
    Install {
        words: String,
        label: String,
    },
    KeptOut,
    SwitchedOff,
}

/// What stands between the chats of `program` and a model, by the program
/// alone. None when it is ready or nothing is known about it.
pub(super) fn offer(program: &str, stands: Stands) -> Option<Offer> {
    let Stands {
        programs, missing, ..
    } = stands;
    let name = install::name(program)?;
    let row = programs.row(program);
    let state = row.map(|row| row.state);
    if row.is_some_and(|row| row.switched_off) {
        return Some(Offer::SwitchedOff);
    }
    if programs.rows().is_none() && programs.answers() == 0 {
        return Some(Offer::Unread);
    }
    let install = |words: String| Offer::Install {
        words,
        label: format!("Install {name}"),
    };
    match stand(program, programs, missing) {
        Stand::Installing => Some(Offer::Installing),
        Stand::KeptOut => Some(Offer::KeptOut),
        Stand::Installs { .. } if state == Some(State::Failed) => Some(Offer::Install {
            words: format!(
                "{}.",
                row.map_or_else(
                    || install::couldnt(name),
                    |row| install::couldnt_row(name, row)
                )
            ),
            label: install::TRY_AGAIN_MORE.into(),
        }),
        Stand::Installs { there: true } => Some(install(format!(
            "{name} on this computer doesn’t work with CortexKit."
        ))),
        Stand::Installs { there: false } if row.is_some_and(Program::own_unused) => {
            Some(Offer::Install {
                words: format!("Your {name} isn’t set up for CortexKit yet."),
                label: format!("{} {name}", install::SET_UP),
            })
        }
        Stand::Installs { there: false } => Some(install(format!("{name} isn’t installed yet."))),
        // A state this app doesn't know, which isn't ready in any case.
        Stand::Fine if state == Some(State::Unknown) && programs.installable(program) => {
            Some(install(format!("{name} isn’t ready on this computer yet.")))
        }
        Stand::Fine => None,
    }
}

/// Notes in `unready` which programs aren't ready, and names the harnesses,
/// as routing lists models for them, whose program became ready since it was
/// noted. A program changes what routing offers, so what was read before is
/// old then, whatever it said.
pub fn became_ready(
    unready: &mut BTreeSet<&'static str>,
    programs: &Programs,
) -> Vec<&'static str> {
    [OPENCODE2, PI]
        .into_iter()
        .filter_map(|harness| {
            let (_, runs) = runner_of(harness)?;
            let program = program_of(harness)?;
            let row = programs.row(program)?;
            match row.state {
                State::Ready if row.ready() => unready.remove(program).then_some(runs),
                State::Unknown => None,
                _ => {
                    unready.insert(program);
                    None
                }
            }
        })
        .collect()
}

fn ready(program: &str, programs: &Programs) -> bool {
    programs.row(program).is_some_and(Program::ready)
}

/// How a program stands for the chats that need it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stand {
    /// Ready, or nothing says otherwise.
    Fine,
    Installing,
    /// Import installs it first. `there` says that a copy is on this
    /// computer that doesn't work.
    Installs {
        there: bool,
    },
    /// Its chats can't come.
    KeptOut,
}

fn stand(program: &str, programs: &Programs, missing: &Missing) -> Stand {
    let row = programs.row(program);
    if row.is_some_and(|row| row.switched_off) {
        return Stand::KeptOut;
    }
    if programs.sending(program) == Some(Write::Install)
        || row.is_some_and(|row| row.state == State::Installing)
    {
        return Stand::Installing;
    }
    match row {
        Some(row) if !matches!(row.state, State::Ready | State::Unknown) => {
            if row.can_install() {
                Stand::Installs {
                    there: row.state == State::NeedsUpdate || row.label == Some(Label::KnownBroken),
                }
            } else {
                Stand::KeptOut
            }
        }
        _ if !missing.holds(program, programs) => Stand::Fine,
        _ if programs.installable(program) => Stand::Installs { there: false },
        _ => Stand::KeptOut,
    }
}

/// Whether `program` keeps its chats out.
pub fn keeps_out(program: &str, programs: &Programs, missing: &Missing) -> bool {
    stand(program, programs, missing) == Stand::KeptOut
}

/// The programs that keep chats of `scan` out, in the order their chats
/// first stand in it. Only chats that could come otherwise count.
pub fn kept_out(scan: &Scan, programs: &Programs, missing: &Missing) -> Vec<&'static str> {
    let mut out = Vec::new();
    for chat in scan.chats.iter().filter(|chat| off(chat).is_none()) {
        if let Some(program) = program_of(&chat.harness)
            && !out.contains(&program)
            && keeps_out(program, programs, missing)
        {
            out.push(program);
        }
    }
    out
}

/// Whether any chat of `scan` that can come needs a program.
pub fn any_needed(scan: &Scan) -> bool {
    scan.chats
        .iter()
        .any(|chat| off(chat).is_none() && program_of(&chat.harness).is_some())
}

/// `scan` with the chats of the programs `out` marked as ones that can't
/// come, as the sheet's pages show it. The picks are kept, so the chats are
/// picked as before once their program is ready.
pub fn without<'a>(scan: &'a Scan, out: &[&str]) -> Cow<'a, Scan> {
    if out.is_empty() {
        return Cow::Borrowed(scan);
    }
    let mut scan = scan.clone();
    for chat in &mut scan.chats {
        if off(chat).is_none()
            && program_of(&chat.harness).is_some_and(|program| out.contains(&program))
        {
            chat.importable = false;
            chat.code = None;
        }
    }
    Cow::Owned(scan)
}

/// Whether a chat of `scan` can still be picked.
pub fn any_left(scan: &Scan) -> bool {
    scan.chats.iter().any(|chat| off(chat).is_none())
}

pub fn switched_off_words(program: &str) -> String {
    let name = install::name(program).unwrap_or(program);
    format!("Turn on {name} in Settings → Third-Party Harnesses to import its chats.")
}

/// Why the chats of `program` can't come.
pub fn kept_out_words(program: &str) -> String {
    let name = match program {
        // Its chats are called by the program's plain name; "OpenCode 2" is
        // the release CortexKit works with.
        OPENCODE => "OpenCode",
        other => install::name(other).unwrap_or(other),
    };
    format!(
        "Your {name} chats can’t be brought over in this version yet. They stay as they are in \
         {name}, and Alfonso will offer the import once it can."
    )
}

/// Review's line about a program Import installs first, or one that is being
/// installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Need {
    pub program: &'static str,
    pub words: String,
    /// A quieter second line.
    pub why: Option<&'static str>,
}

/// The programs `setup` needs, in the order Review lists their chats.
pub fn needed(setup: &Setup) -> Vec<&'static str> {
    let mut needed = Vec::new();
    for one in setup.projects.iter().flat_map(|project| project.ordered()) {
        if let Some(program) = program_of(&one.chat.harness)
            && !needed.contains(&program)
        {
            needed.push(program);
        }
    }
    needed
}

/// What Review says above everything else: a line for each program Import
/// installs before it brings the chats.
pub fn needs(setup: &Setup, programs: &Programs, missing: &Missing) -> Vec<Need> {
    needed(setup)
        .into_iter()
        .filter_map(|program| {
            let name = install::name(program)?;
            let row = programs.row(program);
            let (words, why) = match stand(program, programs, missing) {
                Stand::Fine | Stand::KeptOut => return None,
                Stand::Installing => (
                    install::installing(name, row.filter(|row| row.state == State::Installing)),
                    None,
                ),
                Stand::Installs { there } => (
                    {
                        let own = row.is_some_and(Program::own_unused);
                        let does = if own { "Set up your" } else { "Install" };
                        match row
                            .and_then(|row| row.download_bytes)
                            .filter(|bytes| *bytes > 0)
                        {
                            Some(bytes) => {
                                format!("{does} {name} ({} MB)", install::total_mb(bytes))
                            }
                            None => format!("{does} {name}"),
                        }
                    },
                    Some(if row.is_some_and(Program::own_unused) {
                        "The chats you picked run in it, and CortexKit doesn’t use yours yet."
                    } else if there {
                        "The chats you picked run in it, and the one on this computer doesn’t \
                         work with CortexKit."
                    } else {
                        "The chats you picked run in it, and it isn’t on this computer."
                    }),
                ),
            };
            Some(Need {
                program,
                words,
                why,
            })
        })
        .collect()
}

/// Why Import is off on Review, for its foot: nothing is left to import, or
/// it isn't known yet whether a program has to be installed first.
pub fn off_words(setup: &Setup, programs: &Programs, missing: &Missing) -> Option<&'static str> {
    if setup.projects.is_empty() {
        return Some(super::chats::NONE_PICKED);
    }
    let needed = needed(setup);
    let never_read = programs.rows().is_none() && programs.answers() == 0;
    let checking = needed
        .iter()
        .any(|program| never_read || missing.unread(program, programs))
        // A chat whose program just turned out to keep it out leaves Review
        // before anything can be sent for it.
        || needed
            .iter()
            .any(|program| keeps_out(program, programs, missing));
    checking.then_some(CHECKING)
}

/// What an installation of the programs one press on Import named does next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    /// Installs this program: the first time for this press.
    Send(&'static str),
    Wait,
    /// One failed, so nothing is imported.
    Stopped,
    /// Each one is ready: the import goes.
    Import,
}

/// The programs one press on Import installs, one after the other, before
/// the import it also named.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installs {
    programs: Vec<&'static str>,
    /// The program this press asked for last. None is asked for twice.
    asked: Option<&'static str>,
    failed: Option<(&'static str, Failure)>,
}

impl Installs {
    /// What Import has to install for `setup`. None when each program is
    /// ready, or nothing says that it isn't.
    pub fn for_import(setup: &Setup, programs: &Programs, missing: &Missing) -> Option<Self> {
        let programs: Vec<_> = needs(setup, programs, missing)
            .into_iter()
            .map(|need| need.program)
            .collect();
        (!programs.is_empty()).then_some(Self {
            programs,
            asked: None,
            failed: None,
        })
    }

    /// The same programs for a press on Try again, after one failed.
    pub fn again(&self) -> Option<Self> {
        self.failed.as_ref()?;
        Some(Self {
            programs: self.programs.clone(),
            asked: None,
            failed: None,
        })
    }

    pub fn programs(&self) -> &[&'static str] {
        &self.programs
    }

    pub fn failed(&self) -> bool {
        self.failed.is_some()
    }

    pub fn cannot_ask_step(&self) -> Option<String> {
        let (program, failure) = self.failed.as_ref()?;
        failure.cannot_ask.then(|| step_id(program))
    }

    /// The programs a press has to install now, which its operation names.
    pub fn left(&self, programs: &Programs) -> Vec<&'static str> {
        self.programs
            .iter()
            .copied()
            .filter(|program| !ready(program, programs))
            .collect()
    }

    /// What to do now, by how the programs stand. It is asked again after
    /// each answer.
    pub fn next(&mut self, programs: &Programs) -> Next {
        if self.failed() {
            return Next::Stopped;
        }
        for program in self.programs.iter().copied() {
            if programs.sending(program).is_some() {
                return Next::Wait;
            }
            if programs.row(program).is_some_and(|row| row.switched_off) {
                self.failed = Some((program, install::failure(program, programs)));
                return Next::Stopped;
            }
            match programs.row(program).map(|row| row.state) {
                Some(State::Ready) => {}
                Some(State::Installing) => {
                    self.asked = Some(program);
                    return Next::Wait;
                }
                _ if self.asked != Some(program) => {
                    self.asked = Some(program);
                    return Next::Send(program);
                }
                _ => {
                    self.failed = Some((program, install::failure(program, programs)));
                    return Next::Stopped;
                }
            }
        }
        Next::Import
    }

    /// The run page's steps while the programs are installed.
    pub fn steps(&self, programs: &Programs) -> Vec<Line> {
        self.programs
            .iter()
            .map(|program| {
                let row = programs.row(program);
                let failed = self.failed.as_ref().filter(|(one, _)| one == program);
                let (mark, says, button) = if let Some((_, failure)) = failed {
                    let moved = row.is_some_and(|row| {
                        !row.switched_off && matches!(row.state, State::Ready | State::Installing)
                    });
                    (
                        Mark::Failed,
                        failure.says.clone(),
                        (failure.again || moved).then_some(Button::TryAgain),
                    )
                } else if ready(program, programs) {
                    (Mark::Done, READY.to_owned(), None)
                } else if self.asked == Some(program) {
                    let far = row
                        .filter(|row| row.state == State::Installing)
                        .map_or_else(
                            || install::STARTING.to_owned(),
                            |row| install::progress(row).0,
                        );
                    (Mark::Running, far, None)
                } else {
                    (Mark::Pending, WAITS.to_owned(), None)
                };
                step(program, mark, says, button)
            })
            .collect()
    }

    /// The quiet line under the steps: when the import starts, or that
    /// nothing came of it.
    pub fn after(&self, programs: &Programs) -> String {
        if self.failed() {
            return NOTHING_IMPORTED.into();
        }
        // The last one still to come decides when the import starts.
        let last = self.left(programs).last().copied();
        let name = last
            .or_else(|| self.programs.last().copied())
            .and_then(install::name)
            .unwrap_or_default();
        format!(
            "The import starts when {name} is ready. If you close this, the installation goes \
             on, but the import doesn’t start."
        )
    }
}

/// The steps of installations that are done, above the import's own.
pub fn finished(programs: &[&'static str]) -> Vec<Line> {
    programs
        .iter()
        .map(|program| step(program, Mark::Done, READY.to_owned(), None))
        .collect()
}

/// The id of the step that installs `program`, among the run's rows.
pub fn step_id(program: &str) -> String {
    format!("program-{program}")
}

fn step(program: &str, mark: Mark, says: String, button: Option<Button>) -> Line {
    Line {
        row: step_id(program),
        knowledge: false,
        program: true,
        chat: None,
        agent: None,
        name: format!("Installing {}", install::name(program).unwrap_or(program)),
        role: None,
        tag: None,
        mark,
        says,
        why: None,
        dots: None,
        button,
        catalog_package: None,
        retry_edits: RetryEdits::default(),
    }
}

/// The program a stopped chat's row says isn't on this computer.
pub fn missing_of(row: &Row) -> Option<&'static str> {
    if row.kind != RowKind::Chat || row.state != RowState::Failed {
        return None;
    }
    let stop = row.stopped.as_ref()?;
    let detail = stop.detail.as_ref();
    let named = detail.and_then(|detail| detail.code.as_deref());
    if stop.code != NOT_INSTALLED && named != Some(NOT_INSTALLED) {
        return None;
    }
    let harness = detail.and_then(|detail| detail.harness.as_deref());
    harness
        .and_then(program_of)
        .or_else(|| program_of(&row.chat.as_ref()?.harness))
}

/// What such a row says in place of the step it stopped at.
pub(super) fn missing_words(program: &str, installable: bool) -> String {
    if installable {
        let name = install::name(program).unwrap_or(program);
        format!("{name} isn’t on this computer, so this chat can’t go on.")
    } else {
        kept_out_words(program)
    }
}

/// The programs `run` found missing, when it has ended and made no Fonso
/// because of them: it is as if it had never started. None when a chat came
/// over, or stopped for another reason, and when the import also named a
/// project without a chat, whose end the run shows.
pub fn nothing_came(run: &Run) -> Option<Vec<&'static str>> {
    if !run.state.ended() {
        return None;
    }
    if run.rows.iter().any(|row| without_chats(row, &run.rows)) {
        return None;
    }
    let mut missing = Vec::new();
    for row in run.rows.iter().filter(|row| row.kind != RowKind::Project) {
        let program = missing_of(row)?;
        if !missing.contains(&program) {
            missing.push(program);
        }
    }
    (!missing.is_empty()).then_some(missing)
}

/// What Try again on a failed step says in the foot.
pub fn foot_return(steps: &[Line]) -> Option<&'static str> {
    steps
        .iter()
        .any(|line| line.button == Some(Button::TryAgain))
        .then_some(TRY_AGAIN)
}
