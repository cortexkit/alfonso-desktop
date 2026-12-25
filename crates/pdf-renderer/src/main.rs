//! The program that reads PDF documents for the app.
//!
//! The app starts it once for each request: to count a document's pages and
//! give their sizes, or to draw one page. It takes no arguments and reads
//! nothing from its environment. It reads one request in the layout
//! `alfonso-pdf-wire` defines from standard input, writes one reply in that
//! layout to standard output, and exits with status 0.
//!
//! When it can't answer, it writes no reply and exits with one of the
//! [`Failure`] statuses. The app needs only to know that the status isn't 0;
//! the different numbers let tests tell the causes apart. The program never
//! writes to standard error, so neither a document's contents nor any name
//! or path is ever logged.
//!
//! It runs as a separate program so that a document that crashes the parser
//! or makes it use too much memory takes down only this program, never the
//! app: [`memory`] stops it once its live allocations pass 256 MiB.

mod document;
mod memory;
mod raster;

// Named so that the linker takes its functions into the program.
#[cfg(target_os = "linux")]
use alfonso_older_glibc as _;

use alfonso_pdf_wire::{Job, Request};
use std::io::{self, Write};
use std::process::ExitCode;

#[global_allocator]
static ALLOCATOR: memory::Capped = memory::Capped;

/// Why the program stopped without a reply. The value is its exit status.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Failure {
    /// Arguments were given, or the request was malformed, too long, in
    /// another codec version, or asked for a page number or width outside
    /// the limits.
    Request = 2,
    /// The document couldn't be read: it is damaged or locked with a
    /// password, has no pages or more than the limit, or a page whose size
    /// isn't a positive, finite number of points.
    Document = 3,
    /// The page asked for isn't in the document, or its shape is too long or
    /// too wide to draw within the image limits.
    Page = 4,
    /// Live allocations passed the cap.
    Memory = 5,
    /// The reply couldn't be written, as when the app stopped reading.
    Output = 6,
    /// The parser stopped on a fault of its own (a panic).
    Parser = 7,
}

impl From<Failure> for ExitCode {
    fn from(failure: Failure) -> Self {
        ExitCode::from(failure as u8)
    }
}

fn main() -> ExitCode {
    // A panic's message could quote what the parser found in the document,
    // so none is printed; the exit status says what happened.
    std::panic::set_hook(Box::new(|_| {}));
    match std::panic::catch_unwind(answer) {
        Ok(Ok(())) => ExitCode::SUCCESS,
        Ok(Err(failure)) => failure.into(),
        Err(_) => Failure::Parser.into(),
    }
}

/// Reads the request, works out the reply and writes it.
fn answer() -> Result<(), Failure> {
    // No option may change what the program does, so any argument at all is
    // refused rather than ignored.
    if std::env::args_os().nth(1).is_some() {
        return Err(Failure::Request);
    }
    let request = Request::read_from(&mut io::stdin().lock()).map_err(|_| Failure::Request)?;
    let job = request.job();
    let pdf = document::open(request)?;
    // Each reply is complete before any of it is written, so a failure while
    // reading the document never leaves part of a reply on the pipe.
    match job {
        Job::Measure => {
            let reply = document::measure(&pdf)?;
            send(|out| reply.write_to(out))
        }
        Job::Render { page, width } => {
            let reply = document::render(&pdf, page, width)?;
            send(|out| reply.write_to(out))
        }
    }
}

/// Writes a finished reply to standard output.
fn send(write: impl FnOnce(&mut dyn Write) -> io::Result<()>) -> Result<(), Failure> {
    let mut out = io::stdout().lock();
    write(&mut out)
        .and_then(|()| out.flush())
        .map_err(|_| Failure::Output)
}
