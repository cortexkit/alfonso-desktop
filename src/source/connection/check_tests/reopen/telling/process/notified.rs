//! Linux: the desktop's notification service, played by the test on a session
//! bus of the test's own.

use super::*;
use std::collections::HashMap;
use std::io::{BufRead as _, BufReader, Write as _};
use std::os::unix::net::{UnixListener, UnixStream};
use zbus::Message;
use zbus::zvariant::serialized::{Context, Data};
use zbus::zvariant::{Endian, OwnedValue};

/// What the service does with a notification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Service {
    Shows,
    Fails,
    NeverAnswers,
    /// There is no bus to reach it on.
    Missing,
}

/// The program, title and body of each notification that came.
type Came = Arc<Mutex<Vec<[String; 3]>>>;

fn quit(case: Case, service: Service) -> (Quit, Came) {
    let came = Came::default();
    let seen = came.clone();
    let quit = Quit::start(case, |daemon, command| {
        let path = daemon.folder.join("bus");
        if service != Service::Missing {
            let bus = UnixListener::bind(&path).unwrap();
            std::thread::spawn(move || {
                for stream in bus.incoming() {
                    serve(stream.unwrap(), service, &seen);
                }
            });
        }
        let address = format!("unix:path={}", path.display());
        command.env("DBUS_SESSION_BUS_ADDRESS", address);
    });
    (quit, came)
}

/// Lets a client in and answers it until it goes.
fn serve(mut stream: UnixStream, service: Service, came: &Came) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap() == 0 {
            return;
        }
        let word = line.trim_start_matches('\0').split_whitespace().next();
        let reply = match word {
            Some("AUTH") => "OK 0123456789abcdef0123456789abcdef",
            Some("NEGOTIATE_UNIX_FD") => "AGREE_UNIX_FD",
            Some("BEGIN") => break,
            _ => "ERROR",
        };
        stream.write_all(format!("{reply}\r\n").as_bytes()).unwrap();
    }
    while let Some(message) = read(&mut reader) {
        let header = message.header();
        let reply = || Message::method_return(&header).unwrap();
        let reply = match header.member().map(|member| member.as_str()) {
            Some("Hello") => reply().build(&":1.1"),
            Some("Notify") => {
                type Sent = (
                    String,
                    u32,
                    String,
                    String,
                    String,
                    Vec<String>,
                    HashMap<String, OwnedValue>,
                    i32,
                );
                let (program, _, _, title, body, ..): Sent = message.body().deserialize().unwrap();
                came.lock().unwrap().push([program, title, body]);
                match service {
                    Service::Shows => reply().build(&7u32),
                    Service::Fails => {
                        Message::error(&header, "org.freedesktop.DBus.Error.ServiceUnknown")
                            .unwrap()
                            .build(&"no such service")
                    }
                    Service::NeverAnswers | Service::Missing => continue,
                }
            }
            _ => continue,
        };
        // The client leaves as soon as it has its answer.
        let _ = stream.write_all(reply.unwrap().data());
    }
}

fn read(reader: &mut impl std::io::Read) -> Option<Message> {
    let mut bytes = vec![0; 16];
    reader.read_exact(&mut bytes).ok()?;
    assert_eq!(bytes[0], b'l', "the client writes little-endian");
    let length = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
    let (body, fields) = (length(4), length(12));
    bytes.resize(16 + fields.next_multiple_of(8) + body, 0);
    reader.read_exact(&mut bytes[16..]).ok()?;
    let data = Data::new(bytes, Context::new_dbus(Endian::Little, 0));
    // SAFETY: the bytes are one whole message that the real client wrote.
    Some(unsafe { Message::from_bytes(data) }.unwrap())
}

/// Runs the copy to its end, within its limits, and gives what came of it.
#[track_caller]
fn run(case: Case, service: Service) -> (Quit, Vec<[String; 3]>) {
    let (mut quit, came) = quit(case, service);
    let asked = quit.asked();
    quit.ends_by(asked + case.answer() + TELLING + SLACK);
    let came = came.lock().unwrap().clone();
    (quit, came)
}

fn once(case: Case) -> Vec<[String; 3]> {
    vec![["Alfonso", "Alfonso", case.sentence()].map(String::from)]
}

#[test]
fn one_notification_says_it_and_so_does_the_log() {
    let (quit, came) = run(CASE, Service::Shows);
    assert_eq!(came, once(CASE));
    assert_eq!(quit.logged(), (1, 1));
}

#[test]
fn a_notification_that_fails_or_hangs_leaves_the_sentence_in_this_runs_own_log() {
    for service in [Service::Fails, Service::NeverAnswers, Service::Missing] {
        let (quit, came) = run(CASE, service);
        let expected = if service == Service::Missing {
            vec![]
        } else {
            once(CASE)
        };
        assert_eq!(came, expected, "{service:?}");
        assert_eq!(quit.logged(), (1, 1), "{service:?}");
    }
}

#[test]
fn with_no_room_in_the_log_or_no_log_standard_error_has_the_sentence() {
    for (locked, full) in [(true, true), (false, false)] {
        let case = Case {
            locked,
            full,
            ..CASE
        };
        let (quit, _) = run(case, Service::Missing);
        assert_eq!(quit.logged(), (0, 1), "{case:?}");
    }
}

#[test]
fn nobody_reading_standard_error_holds_up_neither_the_notification_nor_the_end() {
    for locked in [true, false] {
        for (answered, service) in [(true, Service::Shows), (false, Service::NeverAnswers)] {
            let case = Case {
                locked,
                answered,
                errors: Errors::Stuck,
                ..CASE
            };
            let (_quit, came) = run(case, service);
            assert_eq!(came, once(case), "{case:?}");
        }
    }
}

#[test]
fn the_log_has_the_sentence_after_the_reader_of_standard_error_has_gone() {
    let case = Case {
        errors: Errors::Gone,
        ..CASE
    };
    let (quit, _) = run(case, Service::Missing);
    assert_eq!(quit.logged(), (1, 0));
}
