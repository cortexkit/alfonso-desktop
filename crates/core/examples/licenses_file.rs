//! Reads a `THIRD-PARTY-NOTICES.md` as the app's Licenses page does, and
//! says how many projects it lists or why it can't be read. The release
//! runs it on the file it packs, so a change to the file's format stops the
//! release instead of leaving the page unreadable.
//!
//!   cargo run -p alfonso-core --example licenses_file -- path/to/THIRD-PARTY-NOTICES.md

use std::path::Path;
use std::process::ExitCode;

use alfonso_core::panes::settings::licenses::Licenses;

fn main() -> ExitCode {
    let mut arguments = std::env::args_os().skip(1);
    let (Some(path), None) = (arguments.next(), arguments.next()) else {
        eprintln!("usage: licenses_file path/to/THIRD-PARTY-NOTICES.md");
        return ExitCode::from(2);
    };
    let path = Path::new(&path);
    match Licenses::read(path) {
        // No project at all would mean the file was made from nothing.
        Ok(licenses) if licenses.projects().is_empty() => {
            eprintln!("{} lists no projects", path.display());
            ExitCode::FAILURE
        }
        Ok(licenses) => {
            println!("{} projects", licenses.projects().len());
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("can't read {}: {why}", path.display());
            ExitCode::FAILURE
        }
    }
}
