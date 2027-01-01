//! This child belongs to the computer switch, not to the app window. After
//! Alfonso closes, EOF leaves an open question waiting; later steps go on.

use std::process::Stdio;

use alfonso_core::setup::inputs::Ck;
use alfonso_core::stack::machine::stream::{Event, REPLACE_ARGS, Reader, STATUS_ARGS, StdinLine};
use tokio::io::{AsyncWriteExt, BufReader};
use tokio::sync::mpsc;

use crate::source::ck;
use crate::source::doctor::line::{Line, Lines};

pub(super) async fn choices() -> Option<Vec<u8>> {
    if cfg!(test) {
        return None;
    }
    let path = ck::find_the(Ck::Installed).ok()?;
    let args = STATUS_ARGS.iter().map(|arg| (*arg).into()).collect();
    let (exit, bytes) = ck::answer_at(path, args, true).await.ok()?;
    (exit == Some(0)).then_some(bytes)
}

pub(super) fn installed() -> Option<String> {
    (!cfg!(test))
        .then(|| ck::find_the(Ck::Installed).ok())
        .flatten()
}

pub(super) async fn run(
    path: String,
    mut answers: mpsc::Receiver<StdinLine>,
    mut event: impl FnMut(Event),
) -> bool {
    let mut command = stream_command(&path);
    let Ok(mut child) = ck::spawn(&mut command) else {
        return true;
    };
    let (Some(mut input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
        return true;
    };
    let mut output = Lines::new(BufReader::new(output));
    let mut reader = Reader::default();
    let mut wrote = false;
    loop {
        tokio::select! {
            line = output.next() => match line {
                Ok(Line::Bytes(bytes)) => {
                    wrote = true;
                    if let Some(next) = reader.read(bytes) {
                        event(next);
                    }
                }
                Ok(Line::Oversize) => { wrote = true; },
                Ok(Line::Eof) | Err(_) => break,
            },
            answer = answers.recv() => match answer {
                Some(answer) if !reader.ended() => {
                    if input.write_all(answer.as_bytes()).await.is_err() {
                        break;
                    }
                }
                _ => break,
            },
        }
    }
    drop(input);
    // Keep draining even when the answer side closed, so ending a prompt
    // cannot stop a later step that the installed command still has to do.
    while let Ok(line) = output.next().await {
        match line {
            Line::Bytes(bytes) => {
                wrote = true;
                if let Some(next) = reader.read(bytes) {
                    event(next);
                }
            }
            Line::Oversize => wrote = true,
            Line::Eof => break,
        }
    }
    let exit = child.wait().await.ok().and_then(|status| status.code());
    !wrote && exit == Some(2)
}

fn stream_command(path: &str) -> tokio::process::Command {
    let args = REPLACE_ARGS.iter().map(|arg| (*arg).into()).collect();
    let mut command = ck::command(path, args);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(false);
    command
}

#[cfg(test)]
#[test]
fn machine_child_has_the_exact_program_and_argument_list() {
    let command = stream_command("the installed stand-in");
    let command = command.as_std();
    assert_eq!(command.get_program(), "the installed stand-in");
    assert_eq!(
        command.get_args().collect::<Vec<_>>(),
        [
            "machine",
            "replaces-old",
            "--json",
            "--stream",
            "--from",
            "copied"
        ]
    );
}
