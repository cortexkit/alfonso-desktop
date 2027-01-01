use super::*;
use crate::setup::join::decode_line;
use crate::setup::join::samples::recording;
use crate::wire::computers::{Candidate, Candidates, Device, DeviceEvent, HubConflict, Inventory};
use crate::wire::pairing::Pairing;

const LAPTOP: &str = "a94e3b17c0d258f671ab9e04d3c5620f";
const SERVER: &str = "51c309aa7e42d1b86f03c4d72a90e6f5";
const STUDIO: &str = "4113d54b0b611294b7f595b691c9db54";
/// The connection to the service that a press is made over.
const LINK: Option<u64> = Some(3);

/// The app's side as a test plays it: laptop, paired with server and studio
/// as far as the test says, and a program whose lines the test hands over.
struct World {
    held: Held,
    computers: Computers,
    now: f64,
    in_sight: bool,
    ways: Vec<String>,
    arriving: Vec<String>,
    /// Everything the rules asked for.
    asked: Vec<Next>,
    /// How many lines of the run's recording were played.
    played: usize,
}

fn candidate(fingerprint: &str, name: &str, state: &str) -> Candidate {
    Candidate {
        fingerprint: fingerprint.into(),
        name: name.into(),
        platform: "linux".into(),
        state: state.into(),
        online: None,
        last_seen_ms: None,
    }
}

fn device(fingerprint: &str, name: &str, hub: Option<(&str, &str)>) -> Device {
    Device {
        fingerprint: fingerprint.into(),
        name: Some(name.into()),
        platform: Some("linux".into()),
        class: "computer".into(),
        trust: None,
        tunnel: "established".into(),
        carrier: None,
        last_seen: None,
        shares: None,
        remote_pairing: None,
        vault_held: None,
        pairing_release_build: None,
        introduced_by: None,
        proof: None,
        hub_conflict: hub.map(|(fingerprint, name)| HubConflict {
            their_hub_fingerprint: fingerprint.into(),
            their_hub_name: Some(name.into()),
        }),
        ..Device::default()
    }
}

impl World {
    /// laptop and server, each its own main computer, with the page in sight.
    fn new() -> Self {
        let mut world = Self {
            held: Held::default(),
            computers: Computers::default(),
            now: 100.,
            in_sight: true,
            ways: Vec::new(),
            arriving: Vec::new(),
            asked: Vec::new(),
            played: 0,
        };
        world.computers.apply_read(Ok((
            Candidates {
                registry: "synced".into(),
                automatic_shares: None,
                devices: vec![
                    candidate(SERVER, "server", "paired"),
                    candidate(STUDIO, "studio", "available"),
                ],
            },
            Vec::new(),
        )));
        world.devices(vec![device(SERVER, "server", Some((SERVER, "server")))]);
        world
    }

    /// The same, with server just paired from this app and its row open.
    fn paired() -> Self {
        Self {
            ways: vec![SERVER.into()],
            ..Self::new()
        }
    }

    fn devices(&mut self, devices: Vec<Device>) {
        self.computers
            .apply_devices(DeviceEvent::Snapshot(Inventory {
                fingerprint: Some(LAPTOP.into()),
                name: Some("laptop".into()),
                devices,
                unpaired_hub: None,
                hub: None,
                identity_in_use_elsewhere: false,
                local_network_refused: false,
                local_network_name: None,
                missing_links: None,
                introduction_rows_incomplete: false,
                companion: Default::default(),
            }));
    }

    fn conflict_gone(&mut self) {
        self.devices(vec![device(SERVER, "server", None)]);
    }

    fn follow(&mut self) -> Followed {
        let followed = self.held.follow(&Facts {
            now: self.now,
            computers: &self.computers,
            commands: Some(true),
            ways: &self.ways,
            arriving: &self.arriving,
            in_sight: self.in_sight,
        });
        self.take(followed.next.clone());
        followed
    }

    fn take(&mut self, next: Vec<Next>) {
        if next.iter().any(|next| matches!(next, Next::Start { .. })) {
            self.played = 0;
        }
        self.asked.extend(next);
    }

    fn after(&mut self, seconds: f64) -> Followed {
        self.now += seconds;
        self.follow()
    }

    /// Plays the lines of `name` up to and with the first one after those
    /// already played that has `kind`.
    fn play_to(&mut self, name: &str, kind: &str) {
        let kind = format!("\"type\":\"{kind}\"");
        let lines: Vec<_> = recording(name).lines().collect();
        let at = lines[self.played..]
            .iter()
            .position(|line| line.contains(&kind))
            .unwrap_or_else(|| panic!("{name} has no {kind} after line {}", self.played));
        self.play(name, self.played + at + 1);
    }

    /// Plays the lines of `name` through line `through`, and its exit after
    /// the last.
    fn play(&mut self, name: &str, through: usize) {
        let number = self.held.runs;
        let count = recording(name).lines().count();
        for line in recording(name).lines().take(through).skip(self.played) {
            self.held.heard(number, decode_line(line.as_bytes()));
        }
        self.played = through.min(count);
        if self.played == count {
            self.held.process_ended(number, Some(0));
        }
        self.follow();
    }

    fn play_out(&mut self, name: &str) {
        self.play(name, usize::MAX);
    }

    fn press(&mut self, action: Action) {
        let next = self.held.press(SERVER, action, Some("server"), self.now);
        self.take(next);
        self.follow();
    }

    fn cards(&self) -> Vec<Card> {
        self.held.cards(&self.computers, &Pairing::default())
    }

    fn card(&self) -> Card {
        let mut cards = self.cards();
        assert_eq!(cards.len(), 1, "{cards:?}");
        cards.remove(0)
    }

    fn stage(&self) -> Option<Stage> {
        self.held
            .stage(SERVER, &self.computers, &Pairing::default())
    }

    fn line(&self) -> String {
        match self.stage() {
            Some(Stage::Line(line)) => line,
            other => panic!("no line: {other:?}"),
        }
    }

    fn settled(&self) -> String {
        match self.stage() {
            Some(Stage::Settled { words, .. }) => words,
            other => panic!("not settled: {other:?}"),
        }
    }

    fn started(&self) -> Vec<String> {
        self.asked
            .iter()
            .filter_map(|next| match next {
                Next::Start { args, .. } => Some(args.join(" ")),
                _ => None,
            })
            .collect()
    }

    fn answers(&self) -> Vec<Option<usize>> {
        self.asked
            .iter()
            .filter_map(|next| match next {
                Next::Answer { choice, .. } => Some(*choice),
                _ => None,
            })
            .collect()
    }

    fn operation(&self, action: Action) -> Option<Operation> {
        self.held.operation(SERVER, action, LINK)
    }
}

/// The two boxes of a card.
fn boxes(card: &Card) -> (&There, &Here) {
    match &card.body {
        Body::Boxes(there, here) => (there, here),
        other => panic!("no boxes: {other:?}"),
    }
}

/// The other computer's box, while this one can join it.
fn offer(card: &Card) -> (&str, &[String], Option<&Failure>, Option<&Button>) {
    match &boxes(card).0.offer {
        Offer::Join {
            words,
            asides,
            failure,
            button,
        } => (words, asides, failure.as_ref(), button.as_ref()),
        other => panic!("nothing to join: {other:?}"),
    }
}

fn labels(card: &Card) -> Vec<&str> {
    card.buttons()
        .iter()
        .map(|button| button.label.as_str())
        .collect()
}

fn join_of(fingerprint: &str, by_itself: bool) -> String {
    join::start_args(fingerprint, by_itself).join(" ")
}

/// This computer has nothing, the other one has something: this one joins by
/// itself right after the pairing, and the row says so without a button.
#[test]
fn main_computer_an_empty_computer_joins_one_that_has_something() {
    let mut world = World::paired();
    world.follow();
    assert_eq!(world.started(), [join_of(SERVER, true)]);
    assert_eq!(world.line(), "Checking which computer leads\u{2026}");
    world.play("empty-yes", 4);
    assert_eq!(
        world.line(),
        "Joining server, so both share rooms, moves and memories\u{2026}"
    );
    world.play_out("empty-yes");
    assert_eq!(world.settled(), "server is your main computer.");
    assert!(world.answers().is_empty(), "nobody was asked");
}

/// This one has something, the other has nothing: that one joins by itself,
/// which the conflict's going says. The program here is let go unanswered.
#[test]
fn main_computer_an_empty_one_joins_this_computer_that_has_something() {
    let mut world = World::paired();
    world.follow();
    world.play_to("not-now", "question");
    assert_eq!(world.line(), FINDING);
    world.now += 5.;
    world.conflict_gone();
    world.follow();
    assert_eq!(world.settled(), "This computer is your main computer.");
    assert_eq!(world.asked.last(), Some(&Next::Close));
    assert!(world.answers().is_empty());
    assert!(world.cards().is_empty());
}

/// Neither has anything, and this one joined the account later: it joins at
/// once.
#[test]
fn main_computer_of_two_empty_ones_the_later_joins() {
    let mut world = World::paired();
    world.follow();
    world.play("both-empty-joins", 3);
    assert!(world.line().starts_with("Joining server"));
    world.play_out("both-empty-joins");
    assert_eq!(world.settled(), "server is your main computer.");
}

/// Neither has anything, and this one joined the account first: it waits for
/// the other, and the program's `stays` settles it. No choice follows.
#[test]
fn main_computer_of_two_empty_ones_the_first_stays() {
    for name in [
        "both-empty-stays",
        "both-empty-crossed",
        "both-empty-crossed-asked",
    ] {
        let mut world = World::paired();
        world.follow();
        world.play(name, 3);
        assert_eq!(world.line(), "server is joining this computer\u{2026}");
        world.after(FINDING_OUT + 1.);
        assert_eq!(world.line(), "server is joining this computer\u{2026}");
        world.play_out(name);
        assert_eq!(
            world.settled(),
            "This computer is your main computer.",
            "{name}"
        );
        assert!(world.held.note().is_none(), "{name}");
    }
}

/// Both have something: after the time to find out, the person chooses, and
/// nothing has been answered for them.
#[test]
fn main_computer_when_both_have_something_the_person_chooses() {
    let mut world = World::paired();
    let first = world.follow();
    assert_eq!(first.wake, Some(120.));
    world.play_to("not-now", "question");
    world.after(19.);
    assert_eq!(world.line(), FINDING);
    let followed = world.after(1.);
    assert!(followed.changed);
    let Some(Stage::Card(card)) = world.stage() else {
        panic!("no choice in the row");
    };
    assert_eq!(card, world.card(), "the row and the page say the same");
    assert_eq!(card.title, "Which one should be your main computer?");
    assert_eq!(
        card.words.as_deref(),
        Some(
            "Your computers share rooms, moves of Fonsos and memories through one main \
             computer. laptop and server each have their own so far. Fonsos, projects and \
             chats of both stay. Plugins, personas and other packages that only the computer \
             that joins has are removed, so install those you want to keep on the main \
             computer first."
        )
    );
    let (there, here) = boxes(&card);
    assert_eq!(there.head, "server");
    let (words, asides, failure, button) = offer(&card);
    assert_eq!(
        words,
        "This computer joins server, with its 3 Fonsos, 2 projects and 1 workspace."
    );
    assert_eq!(
        asides,
        [
            "The memories of your workspace Work stay with it. Projects that move into a \
             workspace of server use the memories there.",
            "1 permission you gave on this computer will be asked again."
        ]
    );
    assert_eq!(failure, None);
    let button = button.unwrap();
    assert_eq!(
        (button.label.as_str(), button.enabled),
        ("Join server", true)
    );
    assert_eq!(here.head, "laptop");
    assert_eq!(
        here.words,
        "server joins laptop. Open Alfonso on server and choose the same there."
    );
    assert_eq!(here.no_screen, "No screen there? Run this on server:");
    assert_eq!(here.command, "ck hub join laptop");
    assert!(world.answers().is_empty());
}

/// Until the program has read what this computer has, the box names no
/// number, and Join rests.
#[test]
fn main_computer_join_rests_until_the_numbers_are_there() {
    let mut world = World::new();
    world.follow();
    let card = world.card();
    let (words, asides, _, button) = offer(&card);
    assert_eq!(words, "This computer joins server.");
    assert!(asides.is_empty());
    assert!(!button.unwrap().enabled);
}

/// What the owners say goes out of sight, with every way to count it.
#[test]
fn main_computer_says_what_goes_out_of_sight() {
    let lines = |items: &str| {
        let line = format!(
            r#"{{"empty":false,"items":[{items}],"schema":"ck.hub.join.event/v1","seq":1,"type":"before"}}"#
        );
        let mut world = World::new();
        world.follow();
        world.held.heard(1, decode_line(line.as_bytes()));
        offer(&world.card()).1.to_vec()
    };
    assert_eq!(
        lines(r#"{"kind":"permissions","count":12}"#),
        ["12 permissions you gave on this computer will be asked again."]
    );
    assert_eq!(
        lines(r#"{"kind":"permissions","count":null}"#),
        ["The permissions you gave on this computer will be asked again."]
    );
    assert!(lines(r#"{"kind":"permissions","count":0}"#).is_empty());
    assert_eq!(
        lines(r#"{"kind":"workspace_memories","count":9,"names":["Home","Work"]}"#),
        [
            "The memories of your workspaces Home and Work stay with them. Projects that move \
             into a workspace of server use the memories there."
        ]
    );
    let many = r#"{"kind":"workspace_memories","count":9,"names":["A","B","C","D","E"]}"#;
    assert!(lines(many)[0].starts_with("The memories of your workspaces A, B, C and 2 more stay"));
}

/// One press on Join answers the program's question once. A second press, a
/// press while the join runs and a later look answer nothing more.
#[test]
fn main_computer_one_press_runs_one_join() {
    let mut world = World::new();
    world.follow();
    world.play_to("one-stays-one-merges", "question");
    world.press(Action::Join);
    world.press(Action::Join);
    assert_eq!(world.answers(), [Some(0)]);
    world.play_to("one-stays-one-merges", "prompt");
    world.press(Action::Join);
    world.press(Action::TryAgain);
    world.press(Action::GoOn);
    world.after(1.);
    assert_eq!(world.answers(), [Some(0)]);
    assert_eq!(world.started().len(), 1, "{:?}", world.started());
}

/// The steps stand in both boxes' place in the program's words, the prompt
/// under the running one, with no Cancel from the choice on.
#[test]
fn main_computer_shows_the_steps_and_the_systems_question() {
    let mut world = World::new();
    world.follow();
    let name = "one-stays-one-merges";
    world.play_to(name, "question");
    world.press(Action::Join);
    world.play_to(name, "prompt");
    let Body::Steps(steps) = world.card().body else {
        panic!("no steps");
    };
    assert_eq!(
        steps.steps,
        [
            "Choosing server as the main computer. Connected Devices asks on this computer: \
             \"Verify it's you\"."
        ]
        .map(|text| text.replace("server", "Studio"))
    );
    assert_eq!(
        steps.prompt.as_deref(),
        Some("Verify it's you on this computer.")
    );
    assert_eq!(steps.cancel, None);
    assert_eq!(world.operation(Action::Cancel).unwrap().target, SERVER);
    world.press(Action::Cancel);
    assert!(
        !world.asked.contains(&Next::Stop),
        "stopped after the choice"
    );
}

/// The report has a Fonso that stays, which nobody could know before: a
/// second question comes, with the program's sentences. Each answer goes
/// once.
#[test]
fn main_computer_asks_again_when_a_fonso_stays_behind() {
    let name = "one-stays-one-merges";
    let mut world = World::new();
    world.follow();
    world.play_to(name, "question");
    world.press(Action::Join);
    world.play_to(name, "question");
    let Body::Asks(asks) = world.card().body else {
        panic!("no second question");
    };
    assert_eq!(asks.title, "1 Fonso stays on this computer.");
    assert_eq!(
        asks.words,
        [
            "Wren stays behind, because it runs on another computer.",
            "Local head becomes one with a Fonso that your other computers have already."
        ]
    );
    assert_eq!(labels(&world.card()), ["Go on", "Not now"]);
    world.press(Action::Confirm);
    world.press(Action::NotNow);
    assert_eq!(world.answers(), [Some(0), Some(0)]);
    world.play_out(name);
    let card = world.card();
    assert_eq!(card.title, "server is your main computer.");
    assert_eq!(labels(&card), ["Done"]);
    world.press(Action::Done);
    assert!(world.cards().is_empty(), "the conflict's last word is late");
}

/// "Not now" there leaves this computer with the other main computer already,
/// and Go on takes the join up again.
#[test]
fn main_computer_not_now_after_the_report_waits_and_goes_on() {
    let mut world = World::new();
    world.follow();
    world.play_to("not-now-after-report", "question");
    world.press(Action::Join);
    world.play_to("not-now-after-report", "question");
    world.press(Action::NotNow);
    assert_eq!(world.answers(), [Some(0), None]);
    world.play_out("not-now-after-report");
    world.conflict_gone();
    world.follow();
    let Body::Waits(waits) = world.card().body else {
        panic!("nothing waits");
    };
    assert_eq!(
        waits.words.as_deref(),
        Some(
            "This computer uses server already. Its own Fonsos and projects wait here until \
             you go on."
        )
    );
    assert_eq!(world.held.note().unwrap().computer, SERVER);
    world.press(Action::GoOn);
    assert_eq!(
        world.started().last().unwrap(),
        "hub join --stream --resume"
    );
    world.play_to("resume-waiting", "question");
    world.press(Action::Confirm);
    world.play_out("resume-waiting");
    assert_eq!(world.card().title, "server is your main computer.");
    assert!(world.held.note().is_none());
}

/// A Fonso with a new name is said at the end, at most three by name.
#[test]
fn main_computer_names_the_fonsos_with_a_new_name() {
    let mut world = World::new();
    world.follow();
    world.play_to("renamed", "question");
    world.press(Action::Join);
    world.play_out("renamed");
    let Body::Settled(settled) = world.card().body else {
        panic!("not settled");
    };
    assert_eq!(settled.renamed, ["Robin is called Robin-Workshop-2 now."]);
    let change = |n: usize| {
        format!(r#"{{"kind":"agent_name","agent_id":"a{n}","old_name":"F{n}","new_name":"G{n}"}}"#)
    };
    let changes: Vec<_> = (1..=5).map(change).collect();
    let mut many = World::new();
    many.follow();
    many.play_to("renamed", "question");
    many.press(Action::Join);
    let changes = changes.join(",");
    let line = format!(
        r#"{{"schema":"ck.hub.join.event/v1","seq":4,"type":"done","text":"","result":"joined","id_changes":[{changes}]}}"#
    );
    many.held.heard(1, decode_line(line.as_bytes()));
    many.held.process_ended(1, Some(0));
    many.follow();
    let Body::Settled(settled) = many.card().body else {
        panic!("not settled");
    };
    assert_eq!(
        settled.renamed,
        [
            "F1 is called G1 now.",
            "F2 is called G2 now.",
            "F3 is called G3 now.",
            "and 2 more"
        ]
    );
}

/// A failure that changed nothing brings both boxes back, with the program's
/// sentence in the other computer's. Try again is a press of its own: it
/// starts the program once more and answers its question when this computer
/// still has the same.
#[test]
fn main_computer_try_again_joins_once_more() {
    let mut world = World::new();
    world.follow();
    world.play_to("computer-not-there", "question");
    world.press(Action::Join);
    world.play_out("computer-not-there");
    let card = world.card();
    let (_, _, failure, button) = offer(&card);
    assert_eq!(
        failure,
        Some(&Failure {
            words: "Studio can't be reached right now. Check that it's on and connected, then \
                    try again."
                .into(),
            unchanged: true,
        })
    );
    assert_eq!(button.unwrap().label, "Try again");
    assert!(world.held.note().is_none());
    world.after(120.);
    assert_eq!(world.started().len(), 1, "it tried again by itself");
    world.press(Action::TryAgain);
    assert_eq!(world.started().len(), 2);
    assert_eq!(world.answers().len(), 1);
    assert_eq!(labels(&world.card()), Vec::<&str>::new());
    world.play_to("declined", "question");
    assert_eq!(world.answers(), [Some(0), Some(0)]);
}

/// A failure after the choice says that something may have changed, and goes
/// on in place of joining anew.
#[test]
fn main_computer_a_failure_that_changed_something_goes_on() {
    for name in ["declined-join", "no-report-in-time", "pending-changes"] {
        let mut world = World::new();
        world.follow();
        world.play_to(name, "question");
        world.press(Action::Join);
        world.play_out(name);
        let card = world.card();
        let Body::Waits(waits) = &card.body else {
            panic!("{name}: {card:?}");
        };
        assert!(waits.failure.is_some(), "{name}");
        assert_eq!(labels(&card), ["Go on"], "{name}");
        assert!(world.held.note().is_some(), "{name}");
    }
}

/// The program can't read what this computer has, or the other one doesn't
/// say its main computer: the reason stands in the box before any press.
#[test]
fn main_computer_a_failure_before_the_question_shows_in_the_row_at_once() {
    for name in ["contents-unread", "other-computer-silent"] {
        let mut world = World::paired();
        world.follow();
        world.play_out(name);
        let Some(Stage::Card(card)) = world.stage() else {
            panic!("{name}: {:?}", world.stage());
        };
        assert!(offer(&card).2.is_some(), "{name}");
    }
}

/// The other computer names its main computer late: Join pressed before the
/// question is its answer once it comes.
#[test]
fn main_computer_a_press_before_the_question_answers_it() {
    let name = "other-computer-names-its-hub";
    let mut world = World::new();
    world.follow();
    world.play_to(name, "phase");
    world.press(Action::Join);
    assert!(world.answers().is_empty());
    assert_eq!(labels(&world.card()), ["Cancel"]);
    world.play_to(name, "question");
    assert_eq!(world.answers(), [Some(0)]);
}

/// Cancel stops the program while nothing can have changed, and the boxes
/// come back.
#[test]
fn main_computer_cancel_stops_before_anything_changed() {
    let mut world = World::paired();
    world.follow();
    world.play("both-empty-stays", 3);
    assert_eq!(labels(&world.card()), ["Cancel"]);
    world.press(Action::Cancel);
    assert_eq!(world.asked.last(), Some(&Next::Stop));
    for line in [
        r#"{"schema":"ck.hub.join.event/v1","seq":4,"type":"stopping","changed":false}"#,
        r#"{"schema":"ck.hub.join.event/v1","seq":5,"type":"end","exit_code":130}"#,
    ] {
        world.held.heard(1, decode_line(line.as_bytes()));
    }
    world.follow();
    boxes(&world.card());
    // From then on it asks, though this computer still has nothing.
    world.after(AGAIN);
    assert_eq!(world.started().last(), Some(&join_of(SERVER, false)));
}

/// What this computer has changes between the card and the press: the
/// operation the press was drawn for isn't the one it would be now. And a
/// press that was waiting for the question isn't its answer any more.
#[test]
fn main_computer_a_report_that_changes_under_the_press_joins_nothing() {
    let mut world = World::new();
    world.follow();
    world.play_to("computer-not-there", "question");
    let drawn = world.operation(Action::Join).unwrap();
    assert_eq!(drawn.kind, "hub.join");
    assert_eq!(drawn.target, SERVER);
    let link = world.held.operation(SERVER, Action::Join, Some(4)).unwrap();
    assert_ne!(drawn, link, "another connection to the service");
    world.press(Action::Join);
    world.play_out("computer-not-there");
    world.press(Action::TryAgain);
    let started = world.started().len();
    world.play_to("empty", "question");
    assert_eq!(world.answers(), [Some(0)], "the new report was answered");
    assert_ne!(world.operation(Action::Join).unwrap(), drawn);
    let card = world.card();
    assert_eq!(offer(&card).0, "This computer joins server.");
    assert_eq!(labels(&card), ["Join server"]);
    assert_eq!(world.started().len(), started);
}

/// The report's question changes too when the report does.
#[test]
fn main_computer_the_second_press_names_the_report_it_was_shown() {
    let mut world = World::new();
    world.follow();
    assert_eq!(world.operation(Action::Confirm), None);
    world.play_to("report-changed", "question");
    world.press(Action::Join);
    world.play_to("report-changed", "question");
    let changed = world.operation(Action::Confirm).unwrap();
    let mut other = World::new();
    other.follow();
    other.play_to("one-stays-one-merges", "question");
    other.press(Action::Join);
    other.play_to("one-stays-one-merges", "question");
    assert_ne!(other.operation(Action::Confirm).unwrap(), changed);
    assert_ne!(world.operation(Action::NotNow).unwrap(), changed);
}

/// The other computer joins this one while the card is open: the card goes,
/// and the program's question is left.
#[test]
fn main_computer_a_conflict_that_goes_takes_the_card_with_it() {
    let mut world = World::new();
    world.follow();
    world.play_to("not-now", "question");
    boxes(&world.card());
    world.conflict_gone();
    let followed = world.follow();
    assert!(followed.changed);
    assert_eq!(followed.next, [Next::Close]);
    assert!(world.cards().is_empty());
    // What the program still says belongs to no card.
    world.play_out("not-now");
    assert!(world.cards().is_empty());
}

/// Losing the list of computers says nothing about the conflict.
#[test]
fn main_computer_without_an_inventory_nothing_is_settled() {
    let mut world = World::paired();
    world.follow();
    world.play_to("not-now", "question");
    world.computers.inventory = None;
    world.follow();
    assert!(!world.asked.contains(&Next::Close));
    assert_eq!(world.line(), FINDING);
}

/// A question that no window shows for a minute is left, and the card starts
/// afresh when the person comes back. Seen again in time, it stays.
#[test]
fn main_computer_an_unseen_question_is_left_after_a_minute() {
    let mut world = World::new();
    world.follow();
    world.play_to("stdin-closed", "question");
    world.in_sight = false;
    let followed = world.after(1.);
    assert_eq!(followed.wake, Some(world.now + UNSEEN));
    world.after(UNSEEN - 1.);
    world.in_sight = true;
    world.after(5.);
    world.in_sight = false;
    world.after(1.);
    assert!(!world.asked.contains(&Next::Close));
    world.after(UNSEEN);
    assert_eq!(world.asked.last(), Some(&Next::Close));
    world.play_out("stdin-closed");
    assert_eq!(world.started().len(), 1, "it runs with nobody there");
    world.in_sight = true;
    world.after(1.);
    assert_eq!(world.started().len(), 2);
}

/// Back after a minute, the card shows what the run before read, and Join is
/// lit, while a new run has read nothing yet. A press then counts for what the
/// person saw: the new run joins when it reads the same, and stops at its
/// question when it reads something else.
#[test]
fn main_computer_join_pressed_before_a_new_run_has_read_counts_for_what_was_shown() {
    const RUN: &str = "stdin-closed";
    for same in [true, false] {
        let mut world = World::new();
        world.follow();
        world.play_to(RUN, "question");
        world.in_sight = false;
        world.after(1.);
        world.after(UNSEEN);
        world.play_out(RUN);
        world.in_sight = true;
        world.after(1.);
        assert_eq!(world.started().len(), 2);
        let card = world.card();
        assert!(offer(&card).3.unwrap().enabled, "Join isn't lit");
        world.press(Action::Join);
        assert!(world.answers().is_empty(), "nothing was asked yet");
        assert_eq!(world.started().len(), 2, "a run beside the one under way");

        for line in recording(RUN).lines() {
            let mut line: serde_json::Value = serde_json::from_str(line).unwrap();
            if line["type"] == "before" && !same {
                line["items"][0]["count"] = 99.into();
            }
            let number = world.held.runs;
            let read = line.to_string();
            world.held.heard(number, decode_line(read.as_bytes()));
            if line["type"] == "question" {
                break;
            }
        }
        world.follow();
        if same {
            assert_eq!(world.answers().len(), 1, "the press was lost");
            continue;
        }
        assert!(world.answers().is_empty(), "joined with what nobody saw");
        assert!(offer(&world.card()).3.unwrap().enabled);
        world.press(Action::Join);
        assert_eq!(world.answers().len(), 1);
    }
}

/// Nothing runs while no window shows the page, except for a computer that
/// was just paired.
#[test]
fn main_computer_starts_for_a_new_pairing_or_a_page_in_sight() {
    let mut world = World::new();
    world.in_sight = false;
    world.follow();
    assert!(world.started().is_empty());
    let mut paired = World::paired();
    paired.in_sight = false;
    paired.follow();
    assert_eq!(paired.started().len(), 1);
}

/// "Not now" in the row goes on to the row's next step. The choice stays at
/// the top of the page, and the program's question with it.
#[test]
fn main_computer_leaving_the_row_keeps_the_choice_on_the_page() {
    let mut world = World::paired();
    world.follow();
    world.play_to("not-now", "question");
    world.after(FINDING_OUT);
    world.held.leave_row(SERVER);
    world.follow();
    assert_eq!(world.stage(), None);
    assert_eq!(labels(&world.card()), ["Join server"]);
    assert_eq!(world.asked.len(), 1);
}

/// Done in the row puts the end away on the page as well.
#[test]
fn main_computer_done_in_the_row_ends_it_everywhere() {
    let mut world = World::paired();
    world.follow();
    world.play_out("empty-yes");
    assert_eq!(world.settled(), "server is your main computer.");
    world.held.leave_row(SERVER);
    world.follow();
    assert_eq!(world.stage(), None);
    assert!(world.cards().is_empty());
}

/// The app closes while the join runs and starts again: the note it kept
/// takes the join up, once. Nothing to go on with clears it without a word.
#[test]
fn main_computer_goes_on_after_a_restart() {
    let mut world = World::new();
    world.follow();
    world.play_to("declined-join", "question");
    assert!(world.held.note().is_none(), "nothing can have changed yet");
    world.press(Action::Join);
    world.play_to("declined-join", "phase");
    let note = world.held.note().cloned().expect("a join to go on with");
    assert_eq!(note.name.as_deref(), Some("server"));

    let restart = |note: &Note| {
        let mut world = World::new();
        world.held = Held::starting(Some(note.clone()));
        world.conflict_gone();
        world.in_sight = false;
        world.follow();
        assert_eq!(world.started(), ["hub join --stream --resume"]);
        world
    };
    let mut again = restart(&note);
    again.play_to("resume-applying", "report");
    assert!(matches!(again.card().body, Body::Steps(_)));
    again.play_out("resume-applying");
    assert_eq!(again.card().title, "server is your main computer.");
    assert!(again.held.note().is_none());

    let mut nothing = restart(&note);
    nothing.play_out("nothing-to-join");
    assert!(nothing.cards().is_empty());
    assert!(nothing.held.note().is_none());
    nothing.after(600.);
    assert_eq!(nothing.started().len(), 1);
}

/// A join that reached the program's time limit is followed again without a
/// press, and the person sees the step it was at.
#[test]
fn main_computer_follows_a_join_that_goes_on_by_itself() {
    let mut world = World::new();
    world.held = Held::starting(Some(Note {
        computer: SERVER.into(),
        name: Some("server".into()),
    }));
    world.conflict_gone();
    world.follow();
    world.play_out("continues");
    let shown = |world: &World| match world.card().body {
        Body::Steps(steps) => steps.steps.last().cloned().unwrap(),
        other => panic!("{other:?}"),
    };
    let step = "Bringing this computer together with your other computers.";
    assert_eq!(shown(&world), step);
    assert_eq!(world.started().len(), 1, "started again at once");
    world.after(900.);
    assert_eq!(world.started().len(), 2);
    assert_eq!(world.started()[1], "hub join --stream --resume");
    assert_eq!(shown(&world), step);
    world.play_to("resume-applying", "phase");
    assert_eq!(shown(&world), step, "it went back to an earlier step");
    world.play_out("resume-applying");
    assert_eq!(world.card().title, "server is your main computer.");
}

/// An ordinary start while the join runs already goes on with it.
#[test]
fn main_computer_a_second_start_shows_the_join_that_runs() {
    let mut world = World::new();
    world.follow();
    world.play_to("second-start", "phase");
    assert!(matches!(world.card().body, Body::Steps(_)));
    world.play_out("second-start");
    assert_eq!(world.card().title, "server is your main computer.");
}

/// Both agree already: the row says it in the program's words, and the page
/// has nothing to say.
#[test]
fn main_computer_says_when_both_agree_already() {
    let mut world = World::paired();
    world.follow();
    world.play_out("already-joined");
    assert_eq!(
        world.settled(),
        "Both computers share one main computer already."
    );
    assert!(world.cards().is_empty());
}

/// Every recording leads to a state with words, whatever is pressed: Join at
/// the first question, Go on at the second.
#[test]
fn main_computer_every_recording_drives_the_card() {
    for (name, _) in join::samples::ALL {
        let mut world = World::new();
        world.follow();
        let lines = recording(name).lines().count();
        for through in 1..=lines {
            world.play(name, through);
            if through == lines {
                break;
            }
            let labels: Vec<_> = world
                .cards()
                .iter()
                .flat_map(|card| {
                    let buttons = card.buttons().into_iter().cloned();
                    buttons.collect::<Vec<_>>()
                })
                .collect();
            for button in labels {
                if matches!(button.action, Action::Join | Action::Confirm) && button.enabled {
                    world.press(button.action);
                }
            }
        }
        assert!(!world.held.busy() || world.held.note().is_some(), "{name}");
        for card in world.cards() {
            assert!(!card.title.is_empty(), "{name}");
            // The person reads "hub" only inside the command.
            let words = format!("{card:?}")
                .replace("ck hub join", "")
                .replace("hub: ", "");
            assert!(!words.contains(" hub"), "{name}: {card:?}");
        }
    }
}

/// An older `ck`, and a service that hasn't said what it has: the card with
/// the two commands stands, in the same words as ever.
#[test]
fn main_computer_leaves_an_older_program_the_card_with_commands() {
    let mut world = World::paired();
    assert!(!world.held.serves(None) && !world.held.serves(Some(false)));
    world.follow();
    assert!(world.held.serves(Some(true)));
    world.held.process_ended(1, Some(2));
    world.follow();
    assert!(!world.held.serves(Some(true)));
    assert_eq!(world.stage(), None);
    world.after(600.);
    assert_eq!(world.started().len(), 1, "it asked an older program again");
}

/// Two main computers that others name have a card each. One this computer
/// isn't paired with is paired with first, and no command stands in its box.
#[test]
fn main_computer_each_main_computer_has_its_card() {
    let mut world = World::new();
    world.devices(vec![
        device("a77", "attic", Some((STUDIO, "studio"))),
        device("10f", "loft", Some((STUDIO, "studio"))),
        device(SERVER, "server", Some((SERVER, "server"))),
    ]);
    world.follow();
    assert_eq!(world.started(), [join_of(SERVER, false)]);
    let cards = world.cards();
    assert_eq!(cards.len(), 2);
    assert_eq!(cards[0].pair().unwrap().label, "Pair with studio");
    assert!(cards[0].buttons().is_empty());
    let (_, here) = boxes(&cards[0]);
    assert_eq!(
        here.words,
        "attic and loft join laptop. Open Alfonso on each and choose the same there."
    );
    assert_eq!(boxes(&cards[1]).0.head, "server");
}

/// Join on another card lets go of the question that stood for the first,
/// and is that join's one answer.
#[test]
fn main_computer_another_card_takes_the_run() {
    let mut world = World::new();
    world.devices(vec![
        device(STUDIO, "studio", Some((STUDIO, "studio"))),
        device(SERVER, "server", Some((SERVER, "server"))),
    ]);
    world.follow();
    assert_eq!(world.started(), [join_of(STUDIO, false)]);
    world.play_to("not-now", "question");
    world.press(Action::Join);
    assert_eq!(world.started()[1..], [join_of(SERVER, false)]);
    assert!(world.answers().is_empty());
    world.play_to("one-stays-one-merges", "question");
    assert_eq!(world.answers(), [Some(0)]);
}

/// A conflict that the page only comes across, with nobody having paired the two
/// here, never begins a join by itself: the computer may have got to know this one
/// through another, and the system's password would come up out of nowhere.
#[test]
fn main_computer_found_on_the_page_only_asks() {
    let mut world = World::new();
    world.follow();
    assert_eq!(world.started(), [join_of(SERVER, false)]);
    assert_eq!(labels(&world.card()), ["Join server"]);
}

/// A computer that was added with a code says there what becomes of the main
/// computer it had. Here nothing starts and no card stands meanwhile, and the
/// card comes when the two still disagree some time after Continue.
#[test]
fn main_computer_of_a_computer_being_added_is_settled_there() {
    let mut world = World::new();
    world.arriving = vec![SERVER.into()];
    world.follow();
    world.after(10. * ARRIVES);
    assert!(world.started().is_empty());
    assert!(world.cards().is_empty());
    world.arriving.clear();
    let followed = world.follow();
    assert_eq!(followed.wake, Some(world.now + ARRIVES));
    world.after(ARRIVES - 1.);
    assert!(world.started().is_empty());
    assert!(world.cards().is_empty());
    assert!(world.after(1.).changed);
    assert_eq!(world.started(), [join_of(SERVER, false)]);
    assert_eq!(world.cards().len(), 1);

    let mut settled = World::new();
    settled.arriving = vec![SERVER.into()];
    settled.follow();
    settled.arriving.clear();
    settled.follow();
    settled.conflict_gone();
    settled.after(ARRIVES);
    assert!(settled.started().is_empty());
    assert!(settled.cards().is_empty());
}

/// A program that stands at its question lets go when the computer it is about is
/// being added.
#[test]
fn main_computer_lets_go_of_a_question_about_a_computer_being_added() {
    let mut world = World::new();
    world.follow();
    world.play_to("not-now", "question");
    world.arriving = vec![SERVER.into()];
    world.follow();
    assert_eq!(world.asked.last(), Some(&Next::Close));
    assert!(world.cards().is_empty());
    assert!(world.answers().is_empty());
}
