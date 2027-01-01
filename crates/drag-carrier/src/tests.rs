use super::*;

fn frames() -> Frames {
    let card = Frame {
        x: -40.,
        y: 30.,
        width: 60.,
        height: 60.,
    };
    let tile = Frame {
        width: 20.,
        height: 20.,
        ..card
    };
    Frames { card, tile }
}

fn round_trip<T: Serialize + DeserializeOwned + std::fmt::Debug + PartialEq>(
    message: T,
    limit: usize,
) {
    let mut line = Vec::new();
    write_line(&mut line, &message).unwrap();
    assert_eq!(read_line(&mut &line[..], limit).unwrap(), Some(message));
}

#[test]
fn each_line_round_trips_in_both_directions() {
    for command in [
        Command::Show {
            frames: frames(),
            path: "/Applications/Mail & Messages.app".into(),
            picture: Picture::new(1, 1, &[32, 64, 128, 255]),
            scale: 2.,
        },
        Command::Moved { frames: frames() },
        Command::Hide {},
        Command::Go {},
        Command::Changed {},
    ] {
        round_trip(command, COMMAND_LINE);
    }
    for reply in [
        Reply::Ready {},
        Reply::Over {},
        Reply::Out {},
        Reply::Pressed {},
        Reply::Clicked {},
        Reply::Check {},
        Reply::Began {},
        Reply::Ended { accepted: true },
        Reply::Ended { accepted: false },
    ] {
        round_trip(reply, REPLY_LINE);
    }
}

#[test]
fn line_reader_rejects_long_broken_unknown_and_extra_fields() {
    let oversized = format!("{}{{\"type\":\"ready\"}}\n", " ".repeat(REPLY_LINE));
    for bytes in [
        oversized.as_bytes(),
        b"{\"type\":\"ready\"}",
        b"{\"type\":\n",
        b"{\"type\":\"move\"}\n",
        b"{\"type\":\"ready\",\"path\":\"/other\"}\n",
        b"{\"type\":\"ended\",\"accepted\":1}\n",
    ] {
        let mut input = io::BufReader::with_capacity(2, bytes);
        assert!(read_line::<Reply>(&mut input, REPLY_LINE).is_err());
    }
    assert_eq!(
        read_line::<Command>(&mut &b""[..], COMMAND_LINE).unwrap(),
        None
    );
    assert!(read_line::<Command>(&mut &b"{\"type\":\"run\"}\n"[..], COMMAND_LINE).is_err());
    assert!(
        read_line::<Command>(
            &mut &b"{\"type\":\"go\",\"path\":\"/other\"}\n"[..],
            COMMAND_LINE
        )
        .is_err()
    );
}

#[test]
fn picture_and_frames_are_bounded_before_use() {
    assert_eq!(
        Picture::new(512, 512, &vec![7; MAX_RGBA])
            .pixels()
            .unwrap()
            .len(),
        MAX_RGBA
    );
    assert!(Picture::new(513, 1, &vec![0; 513 * 4]).pixels().is_none());
    assert!(Picture::new(1, 1, &[0; 5]).pixels().is_none());
    assert!(Picture::new(1, 1, &[0; 3]).pixels().is_none());
    let mut invalid_picture = Picture::new(1, 1, &[0; 4]);
    invalid_picture.rgba.replace_range(..1, "!");
    assert!(invalid_picture.pixels().is_none());
    let mut frames = frames();
    assert!(frames.valid());
    frames.tile.y -= 1.;
    assert!(!frames.valid());
    assert!(!valid_path("relative"));
    assert!(!valid_path("/file\0suffix"));
}

#[test]
fn replies_require_ready_and_the_right_order_for_each_press() {
    let mut sequence = Sequence::default();
    assert!(sequence.receive(Reply::Pressed {}).is_err());
    sequence.receive(Reply::Ready {}).unwrap();
    assert!(sequence.receive(Reply::Ready {}).is_err());
    assert!(sequence.receive(Reply::Clicked {}).is_err());
    sequence.receive(Reply::Pressed {}).unwrap();
    sequence.receive(Reply::Check {}).unwrap();
    assert!(sequence.receive(Reply::Clicked {}).is_err());
    assert!(sequence.receive(Reply::Began {}).is_err());
    sequence.allow();
    sequence.receive(Reply::Began {}).unwrap();
    assert!(sequence.receive(Reply::Pressed {}).is_err());
    sequence.receive(Reply::Ended { accepted: false }).unwrap();
    sequence.receive(Reply::Pressed {}).unwrap();
    sequence.receive(Reply::Clicked {}).unwrap();
}

#[test]
fn a_late_or_unsolicited_answer_to_check_cannot_start_a_drag() {
    let now = Instant::now();
    let mut check = Check::default();
    assert!(check.answer(now, Command::Go {}).is_err());
    check.begin(now);
    assert!(check.answer(now + CHECK_WAIT, Command::Go {}).is_err());
    check.begin(now);
    assert!(
        check
            .answer(now + Duration::from_millis(99), Command::Go {})
            .unwrap()
    );
    check.begin(now);
    assert!(!check.answer(now, Command::Changed {}).unwrap());
}
