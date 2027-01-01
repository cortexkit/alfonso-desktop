#![cfg(target_os = "macos")]

use std::io::BufReader;
use std::process::{Child, Command as Process, ExitStatus, Stdio};
use std::sync::mpsc::sync_channel;
use std::time::{Duration, Instant};

use alfonso_drag_carrier::{
    Command, Frame, Frames, Picture, REPLY_LINE, Reply, read_line, write_line,
};

struct Helper(Child);

impl Helper {
    fn start() -> Self {
        Self(
            Process::new(env!("CARGO_BIN_EXE_alfonso-desktop-drag"))
                .env_clear()
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap(),
        )
    }

    fn wait(&mut self) -> ExitStatus {
        let limit = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(status) = self.0.try_wait().unwrap() {
                return status;
            }
            assert!(Instant::now() < limit, "drag helper did not exit");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn helper_reports_ready_and_closes_at_eof() {
    let mut helper = Helper::start();
    let mut input = helper.0.stdin.take().unwrap();
    let output = helper.0.stdout.take().unwrap();
    let (send, ready) = sync_channel(1);
    let read = std::thread::spawn(move || {
        let mut output = BufReader::new(output);
        send.send((read_line::<Reply>(&mut output, REPLY_LINE), output))
    });
    let tile = Frame {
        x: 120.,
        y: 120.,
        width: 220.,
        height: 50.,
    };
    let card = Frame {
        x: 100.,
        y: 90.,
        width: 260.,
        height: 190.,
    };
    write_line(
        &mut input,
        Command::Show {
            frames: Frames { card, tile },
            path: "/bin/ls".into(),
            picture: Picture::new(2, 2, &[255; 16]),
            scale: 2.,
        },
    )
    .unwrap();
    let (reply, _output) = ready.recv_timeout(Duration::from_secs(5)).unwrap();
    read.join().unwrap().unwrap();
    assert_eq!(reply.unwrap(), Some(Reply::Ready {}));
    drop(input);
    assert!(helper.wait().success());
}

#[test]
fn helper_rejects_a_command_before_show() {
    let mut helper = Helper::start();
    write_line(helper.0.stdin.as_mut().unwrap(), Command::Go {}).unwrap();
    assert!(!helper.wait().success());
}
