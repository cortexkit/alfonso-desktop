//! Which of the person's computers can take a new hire into a project: the
//! hire form's Computer row, what it says of each computer, and why the
//! project's folder can't be used where no computer can.
//!
//! The Fonso starts on the computer that takes the hire, so a computer is a
//! choice only while it holds a folder of the project. This computer counts
//! by its own registry. A paired one counts while it is connected, its own
//! list of projects has an approved folder of this project, and it offers
//! the hire with the reads its form needs. This computer's directory of
//! computers (`project.computers`) only hints at a paired computer's
//! folders, for the words about one that can't be read now. A list not read
//! yet is never taken for an empty one: nothing is chosen before it answers.
//!
//! Nothing here reads or sends. The app says what it holds of each computer
//! ([`Paired`]).

use super::start::{Folders, NONE_HERE, READING, ThereFolders, UNREAD, listed_folders};
use crate::panes::details_dialog::remote_actions::Offer;
use crate::wire::Op;
use crate::wire::projects::Listing;

pub const COMPUTER: &str = "Computer";
pub const THIS: &str = "This computer";
/// Follows the reason of a folder that isn't approved, where the person can
/// approve it from here.
const APPROVE: &str = " Approve it in Projects & Workspaces.";
const HERE_NOTE: &str = "The Fonso works on this computer, in the project's folder here.";

/// What a paired computer must offer before a hire can go there.
pub const NEEDED: [Op; 4] = [
    Op::ProjectsEnumerate,
    Op::CoreAgentHire,
    Op::CoreAgentPersonaChoices,
    Op::CoreAgentConfiguration,
];

/// Whether a paired computer can be asked now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// No link, or its session is lost.
    Away,
    /// It hasn't said yet what it offers.
    Checking,
    /// Its CortexKit doesn't offer all that is needed.
    TooOld,
    Ready,
}

impl Reach {
    /// `linked` says the app has a link to it, `connected` what the list of
    /// computers says of its connection (none when it doesn't list it), and
    /// `offer` whether it offers an operation now. A computer whose session
    /// is lost offers nothing known, while its link stays.
    /// `needed` is what the work there needs: for a hire, [`NEEDED`].
    pub fn needing<const N: usize>(
        needed: [Op; N],
        linked: bool,
        connected: Option<bool>,
        offer: impl Fn(Op) -> Offer,
    ) -> Self {
        if !linked {
            return Self::Away;
        }
        let offers = needed.map(offer);
        if offers.contains(&Offer::Unknown) {
            if connected == Some(false) {
                Self::Away
            } else {
                Self::Checking
            }
        } else if offers.contains(&Offer::Absent) {
            Self::TooOld
        } else {
            Self::Ready
        }
    }
}

/// A paired computer's own list of projects, as far as the app holds it.
#[derive(Clone, Copy, Debug)]
pub enum Listed<'a> {
    /// Not read yet, or being read for the first time.
    Reading,
    /// Its read failed, and nothing was read before.
    Failed,
    Read(&'a Listing),
}

/// What the app holds of one paired computer.
#[derive(Clone, Debug)]
pub struct Paired<'a> {
    pub fingerprint: &'a str,
    /// The one name the app gives it.
    pub name: String,
    pub reach: Reach,
    pub listed: Listed<'a>,
    /// The directory says it holds a folder of the project.
    pub hinted: bool,
    /// A folder there can be approved from this app.
    pub approvable: bool,
}

/// Which computer takes the hire.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum At {
    Here,
    /// The paired computer with this fingerprint.
    There(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub at: At,
    pub name: String,
}

/// Why a computer that has a folder of the project can't take the hire, the
/// most useful reason first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Why {
    Away,
    Missing(&'static str),
    NotApproved { approvable: bool },
    TooOld,
}

/// The computers of one project's hire.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Computers {
    /// Whether a folder of the project is here; none until this computer's
    /// registry says.
    here: Option<bool>,
    /// This computer first, then by name.
    choices: Vec<Choice>,
    left_out: Vec<(Why, String)>,
    /// Some computer's folders aren't known yet.
    reading: bool,
    /// Some connected computer's folders couldn't be read.
    unread: bool,
}

/// What the Computer row shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    /// This computer's own name, which stands quietly behind
    /// [`THIS`].
    pub own_name: Option<String>,
    /// There is another computer to choose.
    pub picks: bool,
    pub note: String,
    /// The note says why Hire can't go.
    pub warning: bool,
    /// The computers with a folder that can't take the hire.
    pub left_out: Option<String>,
}

fn away(name: &str) -> String {
    format!("{name} isn't connected right now.")
}

fn too_old(name: &str) -> String {
    format!("{name} needs a CortexKit update before Fonsos can be hired there.")
}

fn by_name(a: &str, b: &str) -> std::cmp::Ordering {
    (a.to_lowercase(), a).cmp(&(b.to_lowercase(), b))
}

impl Computers {
    /// The computers for a hire into `project`, whose folders here are
    /// `here`. None for a project made with no folder: it starts in a
    /// private folder on this computer, as it always did. `finding` says
    /// this computer's directory, which tells the paired computers apart,
    /// hasn't answered yet.
    pub fn of(project: &str, here: &Folders, paired: &[Paired<'_>], finding: bool) -> Option<Self> {
        let here = match here {
            Folders::Private => return None,
            Folders::Reading | Folders::Unread => None,
            Folders::Listed(_) | Folders::WithMissing { .. } => Some(!here.listed().is_empty()),
        };
        let mut computers = Self {
            here,
            choices: Vec::new(),
            left_out: Vec::new(),
            reading: finding,
            unread: false,
        };
        for one in paired {
            // Its own list wins over the directory's hint.
            let folders = match one.listed {
                Listed::Read(listing) => Some(listed_folders(listing, project)),
                Listed::Reading | Listed::Failed => None,
            };
            let holds = folders
                .as_ref()
                .map_or(one.hinted, |folders| folders.count > 0);
            match one.reach {
                Reach::Away if holds => computers.left_out.push((Why::Away, one.name.clone())),
                Reach::TooOld if holds => computers.left_out.push((Why::TooOld, one.name.clone())),
                Reach::Away | Reach::TooOld => {}
                Reach::Checking => computers.reading = true,
                Reach::Ready => match (folders, one.listed) {
                    (Some(folders), _) if folders.approved => computers.choices.push(Choice {
                        at: At::There(one.fingerprint.to_owned()),
                        name: one.name.clone(),
                    }),
                    (
                        Some(ThereFolders {
                            missing: Some(words),
                            ..
                        }),
                        _,
                    ) => {
                        computers
                            .left_out
                            .push((Why::Missing(words), one.name.clone()));
                    }
                    (Some(_), _) if holds => computers.left_out.push((
                        Why::NotApproved {
                            approvable: one.approvable,
                        },
                        one.name.clone(),
                    )),
                    (Some(_), _) => {}
                    (None, Listed::Failed) => computers.unread = true,
                    (None, _) => computers.reading = true,
                },
            }
        }
        computers.choices.sort_by(|a, b| by_name(&a.name, &b.name));
        computers
            .left_out
            .sort_by(|(why, a), (other, b)| rank(*why).cmp(&rank(*other)).then(by_name(a, b)));
        if here == Some(true) {
            computers.choices.insert(
                0,
                Choice {
                    at: At::Here,
                    name: THIS.into(),
                },
            );
        }
        Some(computers)
    }

    pub fn choices(&self) -> &[Choice] {
        &self.choices
    }

    pub fn offers(&self, at: &At) -> bool {
        self.choices.iter().any(|choice| choice.at == *at)
    }

    /// The computer a form starts on, once it can be said: this one when it
    /// has a folder, else the first by name when every list has answered.
    pub fn first(&self) -> Option<&At> {
        match self.here? {
            true => Some(&At::Here),
            false if self.reading => None,
            false => self.choices.first().map(|choice| &choice.at),
        }
    }

    /// Whether the form can't say yet which computer it starts on: none of
    /// the project's folders is here, and another computer has still to
    /// answer. Nothing is read for the form meanwhile.
    pub fn undecided(&self) -> bool {
        self.here == Some(false) && self.reading
    }

    /// The Computer row while `chosen` is chosen, `name` being the name it
    /// was chosen under and `reach` how it can be reached now. `own_name`
    /// is this computer's. None while this computer is the only one to
    /// choose, or nothing is known yet to say.
    pub fn row(
        &self,
        chosen: &At,
        name: Option<&str>,
        reach: Reach,
        own_name: Option<&str>,
    ) -> Option<Row> {
        let others = self
            .choices
            .iter()
            .filter(|choice| choice.at != *chosen)
            .count();
        if *chosen == At::Here && (self.here != Some(true) || others == 0) {
            return None;
        }
        let (name, note, warning) = match chosen {
            At::Here => (THIS.to_owned(), HERE_NOTE.to_owned(), false),
            At::There(_) => {
                let name = name.unwrap_or("The paired computer");
                let (note, warning) = match reach {
                    Reach::Ready => (
                        format!("The Fonso works on {name}, in the project's folder there."),
                        false,
                    ),
                    Reach::TooOld => (too_old(name), true),
                    Reach::Away | Reach::Checking => (away(name), true),
                };
                (name.to_owned(), note, warning)
            }
        };
        let left_out: Vec<String> = self
            .left_out
            .iter()
            // What the note already says of the chosen computer isn't
            // repeated.
            .filter(|(_, left)| *chosen == At::Here || *left != name)
            .map(|(why, name)| {
                let rest = match why {
                    Why::Away => return format!("{name} has a folder of this project too, but isn't connected right now."),
                    Why::Missing(words) => return format!("{name}: {words}"),
                    Why::NotApproved { .. } => "has a folder of this project too, but it isn't approved there yet.",
                    Why::TooOld => return too_old(name),
                };
                format!("{name} {rest}")
            })
            .collect();
        Some(Row {
            own_name: own_name
                .filter(|own| *chosen == At::Here && !own.trim().is_empty())
                .map(str::to_owned),
            name,
            picks: others > 0,
            note,
            warning,
            left_out: (!left_out.is_empty()).then(|| left_out.join(" ")),
        })
    }

    /// What Starts in says when no folder of the project is on this
    /// computer and none was chosen elsewhere, and whether that is a
    /// reason Hire can't go rather than a read on its way.
    pub fn nowhere(&self) -> (String, bool) {
        if self.reading {
            return (READING.into(), false);
        }
        let Some((why, name)) = self.left_out.first() else {
            return (if self.unread { UNREAD } else { NONE_HERE }.into(), true);
        };
        let rest = match why {
            Why::Away => ", which isn't connected right now.",
            Why::Missing(words) => return (format!("{name}: {words}"), true),
            Why::NotApproved { .. } => ", but it isn't approved there yet.",
            Why::TooOld => ", which needs a CortexKit update before Fonsos can be hired there.",
        };
        let approve = if *why == (Why::NotApproved { approvable: true }) {
            APPROVE
        } else {
            ""
        };
        (
            format!("This project's folder is on {name}{rest}{approve}"),
            true,
        )
    }
}

/// The order of the reasons, whatever a reason carries.
fn rank(why: Why) -> u8 {
    match why {
        Why::Away => 0,
        Why::Missing(_) | Why::NotApproved { .. } => 1,
        Why::TooOld => 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::projects::listing;
    use serde_json::json;

    const PROJECT: &str = "project-reef";

    fn folders(paths: &[&str]) -> Folders {
        Folders::Listed(paths.iter().map(|path| (*path).to_owned()).collect())
    }

    fn list(states: &[&str]) -> Listing {
        let roots: Vec<_> = (0..states.len()).map(|at| format!("/srv/{at}")).collect();
        let records: Vec<_> = roots
            .iter()
            .zip(states)
            .map(|(root, state)| json!({"root": root, "approval": {"state": state}}))
            .collect();
        read(
            json!([{"projectId": PROJECT, "name": "Reef", "roots": roots, "rootRecords": records}]),
        )
    }

    fn read(projects: serde_json::Value) -> Listing {
        listing(
            json!({"result": {"projects": projects, "workspaces": []}})
                .to_string()
                .as_bytes(),
        )
        .unwrap()
    }

    fn there<'a>(name: &'a str, reach: Reach, listed: Listed<'a>) -> Paired<'a> {
        Paired {
            fingerprint: name,
            name: name.into(),
            reach,
            listed,
            hinted: true,
            approvable: true,
        }
    }

    fn of(here: &Folders, paired: &[Paired<'_>]) -> Computers {
        Computers::of(PROJECT, here, paired, false).unwrap()
    }

    fn names(computers: &Computers) -> Vec<&str> {
        computers
            .choices()
            .iter()
            .map(|choice| choice.name.as_str())
            .collect()
    }

    fn row(computers: &Computers) -> Option<Row> {
        let first = computers.first()?.clone();
        let name = match &first {
            At::Here => None,
            At::There(name) => Some(name.as_str()),
        };
        computers.row(&first, name, Reach::Ready, Some("laptop"))
    }

    #[test]
    fn a_folder_only_here_shows_no_row() {
        let empty = read(json!([]));
        for paired in [
            vec![],
            vec![there("ubuntu", Reach::Ready, Listed::Read(&empty))],
        ] {
            let computers = of(&folders(&["/here"]), &paired);
            assert_eq!(computers.first(), Some(&At::Here));
            assert_eq!(names(&computers), [THIS]);
            assert_eq!(row(&computers), None);
        }
    }

    #[test]
    fn a_folder_only_there_is_said_and_offers_nothing_to_pick() {
        let list = list(&["approved"]);
        let computers = of(
            &folders(&[]),
            &[there("ubuntu", Reach::Ready, Listed::Read(&list))],
        );
        assert_eq!(computers.first(), Some(&At::There("ubuntu".into())));
        let row = row(&computers).unwrap();
        assert_eq!(row.name, "ubuntu");
        assert!(!row.picks && !row.warning);
        assert_eq!(
            row.note,
            "The Fonso works on ubuntu, in the project's folder there."
        );
        assert_eq!((row.own_name, row.left_out), (None, None));
    }

    #[test]
    fn folders_on_both_start_here_and_can_be_picked() {
        let list = list(&["approved"]);
        let computers = of(
            &folders(&["/here"]),
            &[there("ubuntu", Reach::Ready, Listed::Read(&list))],
        );
        assert_eq!(names(&computers), [THIS, "ubuntu"]);
        let row = row(&computers).unwrap();
        assert_eq!(
            (row.name.as_str(), row.own_name.as_deref()),
            (THIS, Some("laptop"))
        );
        assert!(row.picks);
        assert_eq!(row.note, HERE_NOTE);
    }

    #[test]
    fn two_there_start_on_the_first_by_name_whatever_their_order() {
        let list = list(&["approved", "unapproved"]);
        let one = |name| there(name, Reach::Ready, Listed::Read(&list));
        for paired in [[one("shed"), one("Attic")], [one("Attic"), one("shed")]] {
            let computers = of(&folders(&[]), &paired);
            assert_eq!(names(&computers), ["Attic", "shed"]);
            assert_eq!(computers.first(), Some(&At::There("Attic".into())));
            assert!(row(&computers).unwrap().picks);
        }
    }

    #[test]
    fn a_computer_that_cannot_take_it_is_named_and_never_a_choice() {
        let ok = list(&["approved"]);
        let unapproved = list(&["unapproved"]);
        let paired = [
            there("shed", Reach::TooOld, Listed::Read(&ok)),
            there("garage", Reach::Ready, Listed::Read(&unapproved)),
            there("attic", Reach::Away, Listed::Reading),
            there("ubuntu", Reach::Ready, Listed::Read(&ok)),
        ];
        let computers = of(&folders(&["/here"]), &paired);
        assert_eq!(names(&computers), [THIS, "ubuntu"]);
        assert_eq!(
            row(&computers).unwrap().left_out.unwrap(),
            "attic has a folder of this project too, but isn't connected right now. \
             garage has a folder of this project too, but it isn't approved there yet. \
             shed needs a CortexKit update before Fonsos can be hired there."
        );
    }

    #[test]
    fn with_no_choice_starts_in_says_the_most_useful_reason() {
        let ok = list(&["approved"]);
        let unapproved = list(&["unapproved"]);
        let old = there("shed", Reach::TooOld, Listed::Read(&ok));
        let waiting = there("garage", Reach::Ready, Listed::Read(&unapproved));
        let away = there("ubuntu", Reach::Away, Listed::Failed);
        let says = |paired: &[Paired<'_>]| {
            let computers = of(&folders(&[]), paired);
            assert_eq!(computers.first(), None);
            assert_eq!(row(&computers), None);
            computers.nowhere()
        };
        assert_eq!(
            says(&[old.clone(), waiting.clone(), away]),
            (
                "This project's folder is on ubuntu, which isn't connected right now.".into(),
                true
            )
        );
        assert_eq!(
            says(&[old.clone(), waiting.clone()]).0,
            "This project's folder is on garage, but it isn't approved there yet. Approve it in Projects & Workspaces."
        );
        let not_from_here = Paired {
            approvable: false,
            ..waiting
        };
        assert_eq!(
            says(&[not_from_here]).0,
            "This project's folder is on garage, but it isn't approved there yet."
        );
        assert_eq!(
            says(&[old]).0,
            "This project's folder is on shed, which needs a CortexKit update before Fonsos can be hired there."
        );
        assert_eq!(says(&[]), (NONE_HERE.into(), true));
        // Nothing says a computer the directory leaves out has a folder.
        let elsewhere = Paired {
            hinted: false,
            ..there("attic", Reach::Away, Listed::Reading)
        };
        assert_eq!(says(&[elsewhere]).0, NONE_HERE);
    }

    #[test]
    fn a_list_not_read_yet_is_never_taken_for_an_empty_one() {
        let ok = list(&["approved"]);
        let answered = there("zeta", Reach::Ready, Listed::Read(&ok));
        for waiting in [
            there("alpha", Reach::Ready, Listed::Reading),
            there("alpha", Reach::Checking, Listed::Reading),
        ] {
            let computers = of(&folders(&[]), &[answered.clone(), waiting]);
            assert_eq!(
                computers.first(),
                None,
                "zeta must not be chosen before alpha answers"
            );
            assert!(computers.undecided());
            assert_eq!(computers.nowhere(), (READING.into(), false));
        }
        let failed = of(
            &folders(&[]),
            &[there("alpha", Reach::Ready, Listed::Failed)],
        );
        assert!(!failed.undecided());
        assert_eq!(failed.nowhere(), (UNREAD.into(), true));
        let finding = Computers::of(PROJECT, &folders(&[]), &[], true).unwrap();
        assert!(finding.undecided());
        for here in [Folders::Reading, Folders::Unread] {
            let computers = of(&here, std::slice::from_ref(&answered));
            assert_eq!(computers.first(), None);
            assert!(!computers.undecided());
            assert_eq!(computers.row(&At::Here, None, Reach::Ready, None), None);
        }
    }

    #[test]
    fn a_project_without_folders_stays_on_this_computer() {
        let list = read(json!([{"projectId": PROJECT, "name": "Reef", "rootless": true}]));
        let paired = [there("ubuntu", Reach::Ready, Listed::Read(&list))];
        assert_eq!(
            Computers::of(PROJECT, &Folders::Private, &paired, false),
            None
        );
        assert_eq!(names(&of(&folders(&["/here"]), &paired)), [THIS]);
    }

    #[test]
    fn a_project_listed_twice_or_against_itself_is_no_choice() {
        let row = json!({"projectId": PROJECT, "name": "Reef", "roots": ["/a"],
            "rootRecords": [{"root": "/a", "approval": {"state": "approved"}}]});
        let mut torn = row.clone();
        torn["rootRecords"] = json!([{"root": "/b", "approval": {"state": "approved"}}]);
        for projects in [json!([row, row]), json!([torn])] {
            let list = read(projects);
            let computers = of(
                &folders(&["/here"]),
                &[there("ubuntu", Reach::Ready, Listed::Read(&list))],
            );
            assert_eq!(names(&computers), [THIS]);
        }
    }

    #[test]
    fn a_chosen_computer_stays_in_the_row_when_it_goes() {
        let ok = list(&["approved"]);
        let at = At::There("ubuntu".into());
        for (here, picks) in [(folders(&["/here"]), true), (folders(&[]), false)] {
            let computers = of(&here, &[there("ubuntu", Reach::Away, Listed::Read(&ok))]);
            let row = computers
                .row(&at, Some("ubuntu"), Reach::Away, Some("laptop"))
                .unwrap();
            assert_eq!(row.name, "ubuntu");
            assert_eq!(row.note, "ubuntu isn't connected right now.");
            assert_eq!((row.warning, row.picks), (true, picks));
            assert_eq!(row.left_out, None, "said once");
        }
    }

    #[test]
    fn a_computer_is_reached_only_with_a_link_and_every_offer() {
        let all = |offer| move |_| offer;
        let but = |missing, offer| move |op| if op == missing { offer } else { Offer::Shared };
        assert_eq!(
            Reach::needing(NEEDED, false, None, all(Offer::Shared)),
            Reach::Away
        );
        assert_eq!(
            Reach::needing(NEEDED, true, None, all(Offer::Shared)),
            Reach::Ready
        );
        assert_eq!(
            Reach::needing(NEEDED, true, None, all(Offer::Unknown)),
            Reach::Checking
        );
        assert_eq!(
            Reach::needing(NEEDED, true, Some(false), all(Offer::Unknown)),
            Reach::Away,
            "a computer switched off keeps its link"
        );
        for op in NEEDED {
            assert_eq!(
                Reach::needing(NEEDED, true, Some(true), but(op, Offer::Absent)),
                Reach::TooOld
            );
            assert_eq!(
                Reach::needing(NEEDED, true, Some(true), but(op, Offer::Unknown)),
                Reach::Checking
            );
        }
    }
}
