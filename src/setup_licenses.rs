//! The license texts of everything in Alfonso Setup, which its first page
//! opens in the computer's own text program. Setup has no Settings page to
//! read them in. On Windows they are inside the program, since it is all there
//! is to download; elsewhere they come beside it. Either way they are written
//! to a file whose ending every computer can open.

use std::io;
use std::path::{Path, PathBuf};

use alfonso_core::panes::settings::licenses as rules;
use rune::Tx;

use crate::state::App;

const FILE: &str = "Licenses.txt";

/// Opens them on a thread of its own, since asking the system can take a
/// moment. Where no program opens text, the folder shows the file.
pub(crate) fn open(s: &mut App, tx: &mut Tx) {
    if s.windows.get(tx.window_key()).gate.looks_only() {
        return;
    }
    let opening = std::thread::Builder::new()
        .name("licenses".into())
        .spawn(|| {
            let opened = dirs::cache_dir()
                .ok_or_else(|| io::ErrorKind::NotFound.into())
                .and_then(|caches| write(&caches.join(alfonso_core::instance::SETUP_NAME)))
                .map_err(|error| error.to_string())
                .and_then(|file| {
                    alfonso_open_with::Opener::default()
                        .open(&file, None)
                        .or_else(|_| alfonso_open_with::reveal(&file))
                        .map_err(|error| error.to_string())
                });
            if let Err(error) = opened {
                alfonso_core::log_line!("setup: couldn't open the licenses: {error}");
            }
        });
    if let Err(error) = opening {
        alfonso_core::log_line!("setup: couldn't open the licenses: {error}");
    }
}

fn write(folder: &Path) -> io::Result<PathBuf> {
    let beside = alfonso_own_files::installed(rules::BUNDLE_FOLDER, rules::FILE)
        .map(std::fs::read_to_string);
    let text = match (beside, crate::notices_inside::text()) {
        (Some(Ok(text)), _) => text,
        (_, Some(text)) => text.to_owned(),
        (Some(Err(error)), None) => return Err(error),
        (None, None) => return Err(io::ErrorKind::NotFound.into()),
    };
    std::fs::create_dir_all(folder)?;
    let file = folder.join(FILE);
    std::fs::write(&file, text)?;
    Ok(file)
}
