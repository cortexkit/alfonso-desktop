use super::{App, Data, Error, PathBuf, Shown, WireImport, archive, outbox, refresh, run, wire};
use alfonso_core::gate::Operation;
use rune::Tx;
use std::sync::Arc;

pub(crate) struct Import {
    pub(crate) key: String,
    pub(crate) name: String,
    pub(crate) state: ImportState,
}

pub(crate) enum ImportState {
    Reading,
    Unreadable,
    Ready {
        candidate: Candidate,
        error: Option<Error>,
    },
    Uploading,
    Imported(WireImport),
}

#[derive(Clone)]
pub(crate) struct Candidate {
    bytes: Arc<[u8]>,
    pub(crate) operation: Operation,
}

impl Candidate {
    fn new(key: &str, bytes: Vec<u8>) -> Self {
        let operation = wire::import_operation(key, &bytes);
        Self {
            bytes: bytes.into(),
            operation,
        }
    }

    pub(crate) fn size(&self) -> u64 {
        self.bytes.len() as u64
    }
}

impl ImportState {
    pub(crate) fn picked(key: &str, bytes: Vec<u8>) -> Self {
        Self::Ready {
            candidate: Candidate::new(key, bytes),
            error: None,
        }
    }
}

pub(crate) fn pick(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let departures = s.windows.get(window).departures;
    crate::chat::files::pick_files(
        s,
        tx,
        alfonso_core::panes::archive::BRING_BACK_FROM_FILE,
        move |s, result, tx| match result {
            Ok(Some(mut paths))
                if paths.len() == 1
                    && s.windows.has(window)
                    && s.windows.get(window).dialog.is_none() =>
            {
                crate::dialog::restore::open_import(s, tx.window_key(), paths.pop().unwrap());
            }
            Err(error)
                if s.windows.has(window) && s.windows.get(window).departures == departures =>
            {
                use alfonso_core::panes::picker::{Kind, unavailable};
                crate::panes::commands::reopen_with_picker_problem(
                    s,
                    window,
                    unavailable(Kind::File, &error),
                );
            }
            _ => {}
        },
    );
}

pub(crate) fn begin_import(s: &mut App, path: PathBuf) -> String {
    let key = outbox::new_id();
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    s.data.archive_fleet.import = Some(Import {
        key: key.clone(),
        name,
        state: ImportState::Reading,
    });
    if let Some(live) = s.live.as_ref() {
        let out = live.out.clone();
        let opening = key.clone();
        live.runtime.spawn_blocking(move || {
            let result = std::fs::read(path).map_or(ImportState::Unreadable, |bytes| {
                ImportState::picked(&opening, bytes)
            });
            out.change(move |data| read(data, &opening, result));
        });
    } else {
        read(&mut s.data, &key, ImportState::Unreadable);
    }
    key
}

fn read(data: &mut Data, key: &str, result: ImportState) {
    Shown::apply(&mut data.archive_fleet, |state| {
        let Some(import) = state.import.as_mut().filter(|import| import.key == key) else {
            return false;
        };
        import.state = result;
        true
    });
}

pub(crate) fn upload(s: &mut App, key: &str) {
    let Some(import) = s
        .data
        .archive_fleet
        .import
        .as_ref()
        .filter(|import| import.key == key)
    else {
        return;
    };
    let ImportState::Ready { candidate, error } = &import.state else {
        return;
    };
    let (key, candidate) = (key.to_owned(), candidate.clone());
    let press = if error.is_some() {
        wire::ImportPress::Resume
    } else {
        wire::ImportPress::First
    };
    s.data.archive_fleet.import.as_mut().unwrap().state = ImportState::Uploading;
    let (call_key, call_bytes) = (key.clone(), Arc::clone(&candidate.bytes));
    let (result_key, result_candidate) = (key.clone(), candidate.clone());
    if run(
        s,
        |conn| async move { wire::import(&conn, &call_key, &call_bytes, press).await },
        move |data, answer| {
            uploaded(data, &result_key, result_candidate, answer);
        },
    )
    .is_none()
    {
        uploaded(&mut s.data, &key, candidate, Err(archive::disconnected()));
    }
}

fn uploaded(data: &mut Data, key: &str, candidate: Candidate, answer: Result<WireImport, Error>) {
    if answer.is_ok() {
        refresh(data);
    }
    Shown::apply(&mut data.archive_fleet, |state| {
        let Some(import) = state.import.as_mut().filter(|import| import.key == key) else {
            return false;
        };
        import.state = match answer {
            Ok(imported) => ImportState::Imported(imported),
            Err(error) => ImportState::Ready {
                candidate,
                error: Some(error),
            },
        };
        true
    });
}
