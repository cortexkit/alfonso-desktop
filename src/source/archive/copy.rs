use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use alfonso_core::wire::archive::{self as wire, Error};
use rune::Tx;
use tokio::sync::Notify;

use super::{App, Data, Reading, Shown, accepted, disconnected, local, outbox};

#[derive(Default)]
pub(crate) enum Copy {
    #[default]
    Idle,
    Saving {
        percent: u8,
        id: String,
        publication: Arc<Publication>,
    },
    Failed(Error),
    PickerFailed(&'static str),
    Saved(PathBuf),
}

const DOWNLOADING: u8 = 0;
const CANCELLED: u8 = 1;
const PUBLISHING: u8 = 2;

#[derive(Default)]
pub(crate) struct Publication {
    state: AtomicU8,
    changed: Notify,
}

impl Publication {
    fn cancel(&self) -> bool {
        if self
            .state
            .compare_exchange(DOWNLOADING, CANCELLED, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return false;
        }
        self.changed.notify_one();
        true
    }

    fn check(&self) -> io::Result<()> {
        if self.state.load(Ordering::Acquire) == CANCELLED {
            Err(io::Error::from(io::ErrorKind::Interrupted))
        } else {
            Ok(())
        }
    }

    fn begin_rename(&self) -> io::Result<()> {
        self.state
            .compare_exchange(DOWNLOADING, PUBLISHING, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| ())
            .map_err(|_| io::Error::from(io::ErrorKind::Interrupted))
    }
}

impl Copy {
    pub(crate) fn recording(percent: u8) -> Self {
        Self::Saving {
            percent,
            id: String::new(),
            publication: Arc::default(),
        }
    }
}

pub(crate) fn copy_to(
    s: &mut App,
    agent: String,
    cut: String,
    file: String,
    path: PathBuf,
    tx: &mut Tx,
) {
    let Some(_) = accepted(Shown::quiet(&mut s.data.archives), &agent, &cut).filter(|held| {
        !matches!(held.copy, Copy::Saving { .. }) && held.file == Reading::Read(file.clone())
    }) else {
        return;
    };
    download(s, CopyFor::Done { agent, cut }, file, path, tx);
}

pub(crate) fn copy_from_card(s: &mut App, file: String, path: PathBuf, tx: &mut Tx) {
    use crate::source::archive_fleet::local_file;
    if local_file(s, &file).is_none()
        || matches!(
            s.data.archive_fleet.copies.get(&file),
            Some(Copy::Saving { .. })
        )
    {
        return;
    }
    Shown::quiet(&mut s.data.archive_fleet)
        .copies
        .entry(file.clone())
        .or_default();
    download(s, CopyFor::Card(file.clone()), file, path, tx);
}

#[derive(Clone)]
enum CopyFor {
    Done { agent: String, cut: String },
    Card(String),
}

impl CopyFor {
    fn apply(&self, data: &mut Data, edit: impl FnOnce(&mut Copy) -> bool) {
        match self {
            Self::Done { agent, cut } => Shown::apply(&mut data.archives, |entries| {
                accepted(entries, agent, cut).is_some_and(|held| edit(&mut held.copy))
            }),
            Self::Card(file) => Shown::apply(&mut data.archive_fleet, |state| {
                state.copies.get_mut(file).is_some_and(edit)
            }),
        };
    }
}

fn download(s: &mut App, target: CopyFor, file: String, path: PathBuf, tx: &mut Tx) {
    if s.windows.get(tx.window_key()).gate.looks_only() {
        return;
    }
    let id = outbox::new_id();
    let publication = Arc::new(Publication::default());
    target.apply(&mut s.data, |copy| {
        *copy = Copy::Saving {
            percent: 0,
            id: id.clone(),
            publication: publication.clone(),
        };
        true
    });
    #[cfg(test)]
    if let Some(calls) = &mut s.data.agent_dialogs.calls {
        let result = super::recorded::save(calls, &file).and_then(|bytes| {
            publish(&path, &bytes, &publication).map_err(|_| Error::InvalidBytes)
        });
        copied(&mut s.data, &target, &id, path, result);
        tx.instant();
        return;
    }
    if let Some((live, conn)) = s.live.as_ref().and_then(|live| Some((live, local(live)?))) {
        let out = live.out.clone();
        live.runtime.spawn(async move {
            let mut last = 0;
            let fetch = wire::save_copy_reporting(&conn, &file, |offset, size| {
                let percent = if size == 0 {
                    100
                } else {
                    (u128::from(offset) * 100 / u128::from(size)) as u8
                };
                if last != percent {
                    last = percent;
                    let (target, id) = (target.clone(), id.clone());
                    out.change(move |data| reported(data, &target, &id, percent));
                }
            });
            let bytes = tokio::select! {
                bytes = fetch => bytes,
                () = publication.changed.notified() => return,
            };
            let result = match bytes {
                Ok(bytes) => {
                    let path = path.clone();
                    tokio::task::spawn_blocking(move || publish(&path, &bytes, &publication))
                        .await
                        .map_err(|_| Error::InvalidBytes)
                        .and_then(|result| result.map_err(|_| Error::InvalidBytes))
                }
                Err(error) => Err(error),
            };
            out.change(move |data| copied(data, &target, &id, path, result));
        });
    } else {
        copied(&mut s.data, &target, &id, path, Err(disconnected()));
    }
    tx.instant();
}

pub(crate) fn cancel_copy(s: &mut App, agent: &str, cut: &str) {
    Shown::apply(&mut s.data.archives, |entries| {
        let Some(held) = accepted(entries, agent, cut) else {
            return false;
        };
        let Copy::Saving { publication, .. } = &held.copy else {
            return false;
        };
        if !publication.cancel() {
            return false;
        }
        held.copy = Copy::Idle;
        true
    });
}

pub(crate) fn cancel_card_copy(s: &mut App, file: &str) {
    CopyFor::Card(file.into()).apply(&mut s.data, |copy| {
        let Copy::Saving { publication, .. } = copy else {
            return false;
        };
        if !publication.cancel() {
            return false;
        }
        *copy = Copy::Idle;
        true
    });
}

fn reported(data: &mut Data, target: &CopyFor, id: &str, percent: u8) {
    target.apply(data, |copy| {
        let Copy::Saving {
            percent: old,
            id: ongoing,
            ..
        } = copy
        else {
            return false;
        };
        if ongoing != id || *old == percent {
            return false;
        }
        *old = percent;
        true
    });
}

fn copied(data: &mut Data, target: &CopyFor, id: &str, path: PathBuf, result: Result<(), Error>) {
    target.apply(data, |copy| {
        if !matches!(copy, Copy::Saving { id: ongoing, .. } if ongoing == id) {
            return false;
        }
        *copy = match result {
            Ok(()) => Copy::Saved(path),
            Err(error) => Copy::Failed(error),
        };
        true
    });
}

fn publish(path: &Path, bytes: &[u8], publication: &Publication) -> io::Result<()> {
    publication.check()?;
    let directory = path
        .parent()
        .ok_or_else(|| io::Error::other("no destination directory"))?;
    let temporary = directory.join(format!(".alfonso-archive-{}.partial", outbox::new_id()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&temporary)?;
    let result = bytes
        .chunks(wire::CHUNK_BYTES)
        .try_for_each(|chunk| {
            publication.check()?;
            file.write_all(chunk)
        })
        .and_then(|()| file.sync_all());
    drop(file);
    // Nothing replaces the selected path until every byte has been written.
    let result = result
        .and_then(|()| publication.begin_rename())
        .and_then(|()| std::fs::rename(&temporary, path));
    if result.is_err() {
        let _ = std::fs::remove_file(temporary);
    }
    result
}
