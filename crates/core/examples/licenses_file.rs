//! Reads a `THIRD-PARTY-NOTICES.md` as the app's Licenses page does, and
//! says how many projects it lists or why it can't be read. The release
//! runs it on the files in the finished ZIPs, so a change to the format stops the
//! release instead of leaving the page unreadable.
//!
//!   cargo run -p alfonso-core --example licenses_file -- path/to/THIRD-PARTY-NOTICES.md

use std::path::Path;
use std::process::ExitCode;

use alfonso_core::panes::settings::licenses::{BUNDLE_FOLDER, FILE, Licenses};

fn main() -> ExitCode {
    let mut arguments = std::env::args_os().skip(1);
    let path = match (arguments.next(), arguments.next(), arguments.next()) {
        (Some(path), None, None) => path,
        (Some(flag), Some(system), Some(exe))
            if flag == "--notice-path" && arguments.next().is_none() =>
        {
            let macos = match system.to_str() {
                Some("darwin") => true,
                Some("linux" | "windows") => false,
                _ => return usage(),
            };
            let Some(path) =
                alfonso_own_files::beside_program(Path::new(&exe), macos, BUNDLE_FOLDER, FILE)
            else {
                return usage();
            };
            println!("{}", path.display());
            return ExitCode::SUCCESS;
        }
        _ => return usage(),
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

fn usage() -> ExitCode {
    eprintln!("usage: licenses_file path/to/THIRD-PARTY-NOTICES.md");
    eprintln!("       licenses_file --notice-path darwin|linux|windows PROGRAM_IN_ZIP");
    ExitCode::from(2)
}
