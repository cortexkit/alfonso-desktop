use std::io::BufReader;
use std::sync::mpsc::sync_channel;

use alfonso_drag_carrier::{COMMAND_LINE, Command, Frame, Frames, Picture, Reply, read_line};

use super::*;
use crate::permission_card::carrier::{Action, Event, Pipe, drive, launch};

fn frames() -> Frames {
    let card = Frame {
        x: 100.,
        y: 200.,
        width: 318.,
        height: 190.,
    };
    Frames {
        card,
        tile: Frame {
            x: 115.5,
            y: 289.5,
            width: 287.,
            height: 51.,
        },
    }
}

struct StandIn {
    input: Vec<u8>,
    events: std::sync::mpsc::Receiver<Event>,
    pipe: Pipe,
    show: Command,
}

impl StandIn {
    fn new(installed: &Installed) -> Self {
        let (send, events) = sync_channel(32);
        let pipe = Pipe {
            send,
            stopped: Default::default(),
        };
        let show = Command::Show {
            frames: frames(),
            path: installed.0.to_str().unwrap().into(),
            picture: Picture::new(1, 1, &[255; 4]),
            scale: 2.,
        };
        Self {
            input: Vec::new(),
            events,
            pipe,
            show,
        }
    }

    fn reply(&self, reply: Reply) {
        assert!(self.pipe.send(Event::Reply(reply, Instant::now())));
    }

    fn run(self, file: &VerifiedFile, deadline: Instant) -> (bool, Vec<Command>, Vec<Action>) {
        let Self {
            mut input,
            events,
            pipe,
            show,
        } = self;
        let mut actions = Vec::new();
        let ok = drive(&mut input, &events, &pipe, show, file, deadline, |action| {
            actions.push(action)
        })
        .is_ok();
        let mut reader = BufReader::new(&input[..]);
        let lines = std::iter::from_fn(|| read_line(&mut reader, COMMAND_LINE).unwrap()).collect();
        (ok, lines, actions)
    }
}

#[test]
fn ready_in_time_and_click_reports_only_the_click() {
    let installed = Installed::new("carrier-click", Program::Cerebellum);
    let stand_in = StandIn::new(&installed);
    stand_in.reply(Reply::Ready {});
    stand_in.reply(Reply::Over {});
    stand_in.reply(Reply::Pressed {});
    stand_in.reply(Reply::Clicked {});
    stand_in.pipe.send(Event::Stop);
    let (ok, lines, actions) = stand_in.run(
        &installed.computer_use().file,
        Instant::now() + Duration::from_secs(1),
    );
    assert!(ok);
    assert_eq!(lines.len(), 1);
    assert_eq!(actions, [Action::Clicked]);
}

#[test]
fn a_stand_in_process_reads_show_and_reports_a_click_over_its_pipe() {
    let installed = Installed::new("carrier-process", Program::Cerebellum);
    let mut helper = std::process::Command::new("/bin/sh");
    helper.args([
        "-c",
        r#"
        IFS= read -r show || exit 1
        case "$show" in *'"type":"show"'*) ;; *) exit 1 ;; esac
        printf '%s\n' '{"type":"ready"}' '{"type":"pressed"}' '{"type":"clicked"}'
        IFS= read -r hide
    "#,
    ]);
    let (pipe, actions) = launch(
        helper,
        StandIn::new(&installed).show,
        installed.computer_use().file,
        None,
    )
    .unwrap();
    assert_eq!(
        actions.recv_timeout(Duration::from_secs(3)).unwrap(),
        Action::Clicked
    );
    pipe.stop();
    assert_eq!(
        actions.recv_timeout(Duration::from_secs(3)),
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected)
    );
}

#[test]
fn late_ready_cannot_take_a_press_from_rune() {
    let installed = Installed::new("carrier-late", Program::Cerebellum);
    let handoff = installed.computer_use();
    let stand_in = StandIn::new(&installed);
    let deadline = Instant::now();
    stand_in.reply(Reply::Ready {});
    stand_in.reply(Reply::Pressed {});
    stand_in.reply(Reply::Check {});
    let (ok, lines, actions) = stand_in.run(&handoff.file, deadline);
    assert!(!ok);
    assert_eq!(lines.len(), 1);
    assert!(actions.is_empty());
    let (mut rt, _) = app(None);
    let key = open_card(&mut rt, handoff);
    in_card(&mut rt, &key, |window| drag(window, 8.));
    assert_eq!(offered(&rt).len(), 1);
}

#[test]
fn helper_ending_mid_drag_leaves_the_next_press_to_rune() {
    let installed = Installed::new("carrier-ended", Program::Cerebellum);
    let handoff = installed.computer_use();
    let stand_in = StandIn::new(&installed);
    for reply in [
        Reply::Ready {},
        Reply::Pressed {},
        Reply::Check {},
        Reply::Began {},
    ] {
        stand_in.reply(reply);
    }
    stand_in.pipe.send(Event::Stop);
    let (ok, lines, actions) = stand_in.run(&handoff.file, Instant::now() + Duration::from_secs(1));
    assert!(ok);
    assert_eq!(lines[1..], [Command::Go {}]);
    assert!(actions.is_empty());
    let (mut rt, _) = app(None);
    let key = open_card(&mut rt, handoff);
    in_card(&mut rt, &key, |window| drag(window, 8.));
    assert_eq!(offered(&rt).len(), 1);
}

#[test]
fn card_move_sends_both_frames_without_notifying_the_window() {
    let installed = Installed::new("carrier-moved", Program::Cerebellum);
    let stand_in = StandIn::new(&installed);
    stand_in.reply(Reply::Ready {});
    let mut moved = frames();
    moved.card.x -= 50.;
    moved.tile.x -= 50.;
    stand_in.pipe.send(Event::Moved(moved));
    stand_in.pipe.send(Event::Moved(moved));
    stand_in.pipe.send(Event::Stop);
    let (ok, lines, actions) = stand_in.run(
        &installed.computer_use().file,
        Instant::now() + Duration::from_secs(1),
    );
    assert!(ok);
    assert_eq!(lines[1..], [Command::Moved { frames: moved }]);
    assert!(actions.is_empty());
}

#[test]
fn file_changed_between_two_checks_refuses_the_second_drag() {
    struct ReplaceOnGo<'a> {
        installed: &'a Installed,
        lines: Vec<Command>,
    }

    impl std::io::Write for ReplaceOnGo<'_> {
        fn write(&mut self, mut bytes: &[u8]) -> std::io::Result<usize> {
            let length = bytes.len();
            let command = read_line(&mut bytes, COMMAND_LINE)?.unwrap();
            if matches!(command, Command::Go {}) {
                self.installed.replace();
            }
            self.lines.push(command);
            Ok(length)
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let installed = Installed::new("carrier-recheck", Program::Cerebellum);
    let file = installed.computer_use().file;
    let capture = StandIn::new(&installed);
    for reply in [
        Reply::Ready {},
        Reply::Pressed {},
        Reply::Check {},
        Reply::Began {},
        Reply::Ended { accepted: true },
        Reply::Pressed {},
        Reply::Check {},
    ] {
        capture.reply(reply);
    }
    capture.pipe.send(Event::Stop);
    let mut helper = ReplaceOnGo {
        installed: &installed,
        lines: Vec::new(),
    };
    let mut actions = Vec::new();
    drive(
        &mut helper,
        &capture.events,
        &capture.pipe,
        capture.show,
        &file,
        Instant::now() + Duration::from_secs(1),
        |action| actions.push(action),
    )
    .unwrap();
    assert_eq!(helper.lines[1..], [Command::Go {}, Command::Changed {}]);
    assert_eq!(actions, [Action::Changed]);
}
