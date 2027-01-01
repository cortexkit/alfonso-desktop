//! What the page shows of settling the main computer: the card at the top of
//! the place, and the step in the row of a computer that was just paired.

use crate::computer_labels::Called;
use crate::phrases::{and_list, capitalized};
use crate::setup::QuestionKind;
use crate::setup::join::{Before, Item, ItemKind};
use crate::wire::computers::Computers;
use crate::wire::pairing::Pairing;

use super::super::hub::{self, Group, argument, groups};
use super::{End, Held, Leads, Session, Settling};

pub const TITLE: &str = "Which one should be your main computer?";
pub const FINDING: &str = "Checking which computer leads\u{2026}";
pub const THIS_COMPUTER: &str = "This computer";
pub const GO_ON_WORKING: &str = "You can go on working.";
pub const PAIR_FIRST: &str = "Pair with it first.";
pub const NOTHING_CHANGED: &str = "Nothing has changed.";
/// Said when the program stopped without a word about how the join stands.
pub(super) const LOST: &str = "Alfonso couldn\u{2019}t see how this ended. Try again to find out.";
/// How many Fonsos with a new name, and how many workspaces, are named.
const NAMED: usize = 3;

/// A press on the card, or in the row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Action {
    /// This computer joins the card's.
    Join,
    /// The same once more, after it didn't work and changed nothing.
    TryAgain,
    /// Go on with the join that waits.
    GoOn,
    /// Yes to what the report says.
    Confirm,
    /// Leave the report's question. This computer's own things wait.
    NotNow,
    /// Leave before anything changed.
    Cancel,
    /// Put the end away.
    Done,
}

impl Action {
    /// The name of its control.
    pub fn name(self) -> &'static str {
        match self {
            Self::Join => "join",
            Self::TryAgain => "try-again",
            Self::GoOn => "go-on",
            Self::Confirm => "confirm",
            Self::NotNow => "not-now",
            Self::Cancel => "cancel",
            Self::Done => "done",
        }
    }

    /// The key that presses it while it stands in an open row.
    pub fn key(self) -> &'static str {
        match self {
            Self::Join | Self::TryAgain | Self::GoOn | Self::Confirm => "o",
            Self::NotNow => "Esc",
            Self::Cancel => "c",
            Self::Done => "Enter",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Button {
    pub label: String,
    pub action: Action,
    /// The main answer, drawn filled.
    pub strong: bool,
    /// Off until what the press would name is known.
    pub enabled: bool,
}

impl Button {
    fn new(label: impl Into<String>, action: Action, strong: bool) -> Self {
        Self {
            label: label.into(),
            action,
            strong,
            enabled: true,
        }
    }
}

/// The card about one main computer that others use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    /// That computer's fingerprint, which tells the cards apart.
    pub hub: String,
    /// What the card calls it.
    pub name: Option<String>,
    pub title: String,
    /// What a main computer is for, while there is something to choose.
    pub words: Option<String>,
    pub body: Body,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Body {
    /// The two to choose from.
    Boxes(Box<There>, Here),
    /// The join at work.
    Steps(Steps),
    /// The report has something the person didn't know before.
    Asks(Asks),
    /// This computer uses the other one, and its own things wait.
    Waits(Waits),
    /// It is settled.
    Settled(Settled),
}

/// The other computer's box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct There {
    pub head: String,
    pub offer: Offer,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Offer {
    /// This computer can join it.
    Join {
        /// What comes along.
        words: String,
        /// What is out of sight afterwards, a line each.
        asides: Vec<String>,
        /// Why the last try didn't work.
        failure: Option<Failure>,
        /// None after a failure that a new try can't get past.
        button: Option<Button>,
    },
    /// This computer has to be paired with it first.
    Pair {
        pair: Option<hub::Pair>,
        /// What pairing needs, while there is no button for it.
        note: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    /// What happened, and what the person can do.
    pub words: String,
    /// [`NOTHING_CHANGED`], only when the program said so.
    pub unchanged: bool,
}

/// This computer's box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Here {
    pub head: String,
    /// What the person does on the other computer.
    pub words: String,
    /// Above the command for a computer without a screen.
    pub no_screen: String,
    pub command: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Steps {
    /// The program's sentences. The last is the one it is at.
    pub steps: Vec<String>,
    /// The system asks the person something now, under the last step.
    pub prompt: Option<String>,
    pub cancel: Option<Button>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asks {
    pub title: String,
    pub words: Vec<String>,
    pub buttons: [Button; 2],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waits {
    /// Why it stopped, when it wasn't the person who left it.
    pub failure: Option<String>,
    /// How this computer stands until the person goes on.
    pub words: Option<String>,
    pub button: Button,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settled {
    /// The Fonsos that are called something else now, a line each.
    pub renamed: Vec<String>,
    pub button: Button,
}

/// The step in the row of a computer that was just paired.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Something under way, with nothing to press.
    Line(String),
    Settled {
        words: String,
        renamed: Vec<String>,
    },
    /// The person decides, in the same words as on the card.
    Card(Card),
}

impl Card {
    /// The buttons of the state the card is in.
    pub fn buttons(&self) -> Vec<&Button> {
        match &self.body {
            Body::Boxes(there, _) => match &there.offer {
                Offer::Join { button, .. } => button.iter().collect(),
                Offer::Pair { .. } => Vec::new(),
            },
            Body::Steps(steps) => steps.cancel.iter().collect(),
            Body::Asks(asks) => asks.buttons.iter().collect(),
            Body::Waits(waits) => vec![&waits.button],
            Body::Settled(settled) => vec![&settled.button],
        }
    }

    /// The pairing's button, in the box of a computer this one isn't paired
    /// with.
    pub fn pair(&self) -> Option<&hub::Pair> {
        match &self.body {
            Body::Boxes(there, _) => match &there.offer {
                Offer::Pair { pair, .. } => pair.as_ref(),
                Offer::Join { .. } => None,
            },
            _ => None,
        }
    }

    /// The command for a computer without a screen, while it shows.
    pub fn command(&self) -> Option<&str> {
        match &self.body {
            Body::Boxes(_, here) => Some(&here.command),
            _ => None,
        }
    }
}

impl Held {
    /// The named review the caller opened directly, including its ending
    /// even when the ordinary Computers page has no inventory for it yet.
    pub fn current_card(
        &self,
        hub: &str,
        computers: &Computers,
        pairing: &Pairing,
    ) -> Option<Card> {
        self.at(hub)?;
        let group = Group {
            hub,
            name: None,
            members: Vec::new(),
        };
        Some(self.card(&group, computers, pairing))
    }

    /// The cards at the top of the place, one for each main computer that
    /// paired computers use in place of this computer's, in the order the
    /// reply names them, and the one a join is under way with when no
    /// computer names it any more.
    pub fn cards(&self, computers: &Computers, pairing: &Pairing) -> Vec<Card> {
        let found = computers
            .inventory
            .as_ref()
            .map_or_else(Vec::new, |inventory| self.arriving.groups(inventory));
        let own = self
            .session
            .as_ref()
            .filter(|session| session.at_work())
            .filter(|session| !found.iter().any(|group| group.hub == session.hub));
        let own = own.map(|session| {
            let found = Group {
                hub: &session.hub,
                name: None,
                members: Vec::new(),
            };
            self.card(&found, computers, pairing)
        });
        let settled = |group: &&Group<'_>| {
            // The two haven't told each other yet.
            self.settled
                .as_ref()
                .is_some_and(|(hub, _)| hub == group.hub)
                && self.at(group.hub).is_none()
        };
        own.into_iter()
            .chain(
                found
                    .iter()
                    .filter(|group| !settled(group))
                    .map(|group| self.card(group, computers, pairing)),
            )
            .collect()
    }

    /// The step in the row of the computer `computer`; none when its main
    /// computer is this one's, or once the person went on.
    pub fn stage(&self, computer: &str, computers: &Computers, pairing: &Pairing) -> Option<Stage> {
        let step = self.settling.get(computer).filter(|step| !step.over)?;
        let found = computers.inventory.as_ref().map_or_else(Vec::new, groups);
        let group = found.into_iter().find(|group| group.hub == step.hub);
        let group = group.unwrap_or(Group {
            hub: &step.hub,
            name: None,
            members: Vec::new(),
        });
        let session = self.at(&step.hub);
        let name = self.name_of(&group, computers);
        if let Some(leads) = &step.leads {
            return Some(Stage::Settled {
                words: leads_words(leads, name.as_deref()),
                renamed: renamed_lines(&step.renamed),
            });
        }
        Some(match under_way(step, session, name.as_deref()) {
            Some(words) => Stage::Line(words),
            None => Stage::Card(self.card(&group, computers, pairing)),
        })
    }

    fn name_of(&self, group: &Group<'_>, computers: &Computers) -> Option<String> {
        let named = group.name(computers).map(Called::into_label);
        named.or_else(|| {
            let session = self.at(group.hub)?;
            let started = session.state.start.as_ref();
            session.name.clone().or_else(|| started?.computer.clone())
        })
    }

    fn card(&self, group: &Group<'_>, computers: &Computers, pairing: &Pairing) -> Card {
        let name = self.name_of(group, computers);
        let session = self.at(group.hub);
        let mut title = TITLE.to_owned();
        let body = match session {
            Some(session) => self.running(session, name.as_deref(), &mut title),
            None => None,
        };
        let there = name.clone().unwrap_or_else(|| "another computer".into());
        let mut words = None;
        let body = body.unwrap_or_else(|| {
            words = Some(format!(
                "Your computers share rooms, moves of Fonsos and memories through one main \
                 computer. {} and {there} each have their own so far. Fonsos, projects and \
                 chats of both stay. Plugins, personas and other packages that only the computer \
                 that joins has are removed, so install those you want to keep on the main \
                 computer first.",
                here_name(computers).unwrap_or(THIS_COMPUTER)
            ));
            Body::Boxes(
                Box::new(self.there(group, &there, computers, pairing)),
                here(group, &there, computers),
            )
        });
        Card {
            hub: group.hub.to_owned(),
            name,
            title,
            words,
            body,
        }
    }

    /// What stands in both boxes' place while the run does something or has
    /// something to say; none while there is a choice.
    fn running(&self, session: &Session, name: Option<&str>, title: &mut String) -> Option<Body> {
        let there = name.unwrap_or("the other computer");
        let Some(end) = session.end() else {
            if let Some(question) = session.asks(QuestionKind::ConfirmReport) {
                let staying = session
                    .state
                    .report
                    .as_ref()
                    .map_or(0, |report| report.staying.len());
                return Some(Body::Asks(Asks {
                    title: match staying {
                        0 => question.title.clone(),
                        1 => "1 Fonso stays on this computer.".into(),
                        many => format!("{many} Fonsos stay on this computer."),
                    },
                    words: question.body.clone(),
                    buttons: [
                        Button::new("Go on", Action::Confirm, true),
                        Button::new("Not now", Action::NotNow, false),
                    ],
                }));
            }
            if !session.at_work() || session.asks(QuestionKind::ConfirmJoin).is_some() {
                return None;
            }
            return Some(Body::Steps(steps(session)));
        };
        let go_on = |failure: Option<String>, words: Option<String>| {
            Some(Body::Waits(Waits {
                failure,
                words,
                button: Button::new("Go on", Action::GoOn, true),
            }))
        };
        match end {
            End::Settled(leads, done) => {
                *title = leads_words(&leads, name);
                let renamed: Vec<_> = done
                    .into_iter()
                    .flat_map(|done| done.renamed())
                    .map(|(old, new)| (old.to_owned(), new.to_owned()))
                    .collect();
                Some(Body::Settled(Settled {
                    renamed: renamed_lines(&renamed),
                    button: Button::new("Done", Action::Done, true),
                }))
            }
            End::Continues => Some(Body::Steps(steps(session))),
            End::Waits => go_on(
                None,
                Some(format!(
                    "This computer uses {there} already. Its own Fonsos and projects wait here \
                     until you go on."
                )),
            ),
            End::Failed(failed) if failed.changed => {
                go_on(Some(format!("{} {}", failed.sentence, failed.next)), None)
            }
            End::Broken {
                words,
                goes_on: true,
            } => go_on(Some(words.into()), None),
            // Both boxes, with the reason in the other computer's.
            End::Failed(_) | End::Broken { .. } => None,
            End::Nothing | End::TooOld | End::Unchanged => None,
        }
    }

    /// The box of the other computer, which `there` names in a sentence.
    fn there(
        &self,
        group: &Group<'_>,
        there: &str,
        computers: &Computers,
        pairing: &Pairing,
    ) -> There {
        // A computer's own name keeps the letters it was given.
        let head = match there {
            "another computer" => capitalized(there),
            name => name.to_owned(),
        };
        let paired = super::super::details(computers.inventory.as_ref(), group.hub).is_some();
        if !paired {
            let pair = hub::pair_with(computers, pairing, group.hub, there);
            let note = pair.is_none().then(|| hub::pair_needs(there));
            return There {
                head,
                offer: Offer::Pair { pair, note },
            };
        }
        let before = self.before.as_ref();
        let end = self.at(group.hub).and_then(Session::end);
        let (failure, retry) = match end {
            Some(End::Failed(failed)) => (
                Some(Failure {
                    words: format!("{} {}", failed.sentence, failed.next),
                    unchanged: !failed.changed,
                }),
                failed.retry,
            ),
            Some(End::Broken { words, .. }) => (
                Some(Failure {
                    words: words.into(),
                    unchanged: false,
                }),
                true,
            ),
            _ => (None, true),
        };
        let button = retry.then(|| {
            if failure.is_some() {
                Button::new("Try again", Action::TryAgain, true)
            } else {
                Button {
                    enabled: before.is_some() && !self.busy(),
                    ..Button::new(format!("Join {there}"), Action::Join, true)
                }
            }
        });
        There {
            head,
            offer: Offer::Join {
                words: match before.and_then(brings) {
                    Some(things) => format!("This computer joins {there}, with its {things}."),
                    None => format!("This computer joins {there}."),
                },
                asides: before.map_or_else(Vec::new, |before| asides(before, there)),
                failure,
                button,
            },
        }
    }
}

fn here_name(computers: &Computers) -> Option<&str> {
    computers.names().here().map(Called::label)
}

/// This computer's box: the computers that use the other main computer join
/// this one, each from its own screen.
fn here(group: &Group<'_>, there: &str, computers: &Computers) -> Here {
    let here = computers.names().here();
    let names = group.member_names(computers);
    let others = if names.is_empty() {
        there.to_owned()
    } else {
        and_list(&names)
    };
    let (join, on) = if names.len() > 1 {
        ("join", "each".to_owned())
    } else {
        ("joins", others.clone())
    };
    let target = here
        .map(Called::given)
        .or_else(|| computers.inventory.as_ref()?.fingerprint.as_deref());
    let joined = here.map_or("this computer", Called::label);
    Here {
        head: joined.to_owned(),
        words: format!("{others} {join} {joined}. Open Alfonso on {on} and choose the same there."),
        no_screen: format!("No screen there? Run this on {others}:"),
        command: format!("ck hub join {}", target.map(argument).unwrap_or_default()),
    }
}

/// What the strip says while the two settle it, and none once the person
/// decides.
fn under_way(step: &Settling, session: Option<&Session>, name: Option<&str>) -> Option<String> {
    use crate::setup::join::Phase;
    let there = name.unwrap_or("The other computer");
    let finding = (!step.waited).then(|| FINDING.to_owned());
    let Some(session) = session else {
        return finding;
    };
    if session.over() || session.asks(QuestionKind::ConfirmReport).is_some() {
        return None;
    }
    if session.confirmed || session.pressed.is_some() || session.resumed {
        return None;
    }
    let empty = session
        .state
        .before
        .as_ref()
        .is_some_and(|before| before.empty);
    if !empty || !session.by_itself {
        return finding;
    }
    Some(match session.state.phase() {
        None | Some(Phase::WaitingForComputer) => FINDING.to_owned(),
        Some(Phase::WaitingToBeJoined | Phase::SteppingBack) => {
            format!("{there} is joining this computer\u{2026}")
        }
        Some(_) => format!(
            "Joining {}, so both share rooms, moves and memories\u{2026}",
            name.unwrap_or("the other computer")
        ),
    })
}

fn steps(session: &Session) -> Steps {
    let mut steps: Vec<String> = session
        .steps()
        .iter()
        .map(|step| step.text.clone())
        .collect();
    if steps.is_empty() {
        steps.push(FINDING.into());
    }
    Steps {
        steps,
        prompt: session.state.prompt.clone(),
        cancel: session
            .can_cancel()
            .then(|| Button::new("Cancel", Action::Cancel, false)),
    }
}

fn leads_words(leads: &Leads, name: Option<&str>) -> String {
    match leads {
        Leads::Other => format!(
            "{} is your main computer.",
            name.unwrap_or("The other computer")
        ),
        Leads::Here => "This computer is your main computer.".into(),
        Leads::Agreed(words) => words.clone(),
    }
}

fn renamed_lines(renamed: &[(String, String)]) -> Vec<String> {
    let mut lines: Vec<String> = renamed
        .iter()
        .take(NAMED)
        .map(|(old, new)| format!("{old} is called {new} now."))
        .collect();
    if renamed.len() > NAMED {
        lines.push(format!("and {} more", renamed.len() - NAMED));
    }
    lines
}

/// What comes along: "4 Fonsos and 3 projects". None when there is nothing
/// to name.
fn brings(before: &Before) -> Option<String> {
    let kinds = [
        (ItemKind::Fonsos, "Fonso"),
        (ItemKind::Projects, "project"),
        (ItemKind::Workspaces, "workspace"),
    ];
    let things: Vec<String> = kinds
        .iter()
        .filter_map(|(kind, word)| {
            let count = before.item(kind)?.count.filter(|count| *count > 0)?;
            let plural = if count == 1 { "" } else { "s" };
            Some(format!("{count} {word}{plural}"))
        })
        .collect();
    (!things.is_empty()).then(|| and_list(&things))
}

/// What the person can't see any more afterwards, or is asked again.
fn asides(before: &Before, there: &str) -> Vec<String> {
    let memories = before
        .item(&ItemKind::WorkspaceMemories)
        .filter(|item| item.count != Some(0))
        .map(|item| {
            let (whose, them) = workspaces(item);
            format!(
                "The memories of {whose} stay with {them}. Projects that move into a workspace \
                 of {there} use the memories there."
            )
        });
    let permissions = before.item(&ItemKind::Permissions).and_then(|item| {
        Some(match item.count {
            Some(0) => return None,
            Some(1) => "1 permission you gave on this computer will be asked again.".to_owned(),
            Some(count) => {
                format!("{count} permissions you gave on this computer will be asked again.")
            }
            None => "The permissions you gave on this computer will be asked again.".to_owned(),
        })
    });
    memories.into_iter().chain(permissions).collect()
}

fn workspaces(item: &Item) -> (String, &'static str) {
    match item.names.as_slice() {
        [] => ("your workspaces".into(), "them"),
        [one] => (format!("your workspace {one}"), "it"),
        many if many.len() <= NAMED => (format!("your workspaces {}", and_list(many)), "them"),
        many => {
            let (named, rest) = many.split_at(NAMED);
            let more = format!("{} more", rest.len());
            let named: Vec<_> = named.iter().cloned().chain([more]).collect();
            (format!("your workspaces {}", and_list(&named)), "them")
        }
    }
}
