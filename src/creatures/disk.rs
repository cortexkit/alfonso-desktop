//! Presentation-only rest pictures. The daemon still supplies the live genome.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    time::{Duration, Instant, SystemTime},
};

use rune::{Image, ImageCache, Waker};

use super::{Prepared, Target};

mod file;

// Title tab, expanded rail and collapsed rail. The normal renderer still
// makes the full set, in the current mood, when the service has answered.
const POINTS: [u8; 3] = [18, 40, 46];
const FIRST_WAIT: Duration = Duration::from_millis(30);
const TIDY_AFTER: Duration = Duration::from_secs(8);
const LIFETIME: Duration = Duration::from_secs(30 * 24 * 60 * 60);
const CAPACITY: u64 = 64_000_000;

fn cache_time() -> SystemTime {
    SystemTime::now()
}

pub(super) struct Rest([Image; POINTS.len()]);

impl Rest {
    pub(super) fn at(&self, points: f32) -> &Image {
        let index = POINTS.partition_point(|&size| f32::from(size) < points);
        &self.0[index.min(POINTS.len() - 1)]
    }
}

enum Request {
    Read(Vec<String>),
    Write(String, f32, Prepared),
}

enum Answer {
    Picture(String, Arc<Rest>),
    ReadEnded,
}

pub(super) struct Worker {
    requests: Sender<Request>,
    answers: Receiver<Answer>,
    arrived: Arc<AtomicBool>,
    asked: HashSet<String>,
    written: HashMap<String, f32>,
    first_read: bool,
    first_wait: Duration,
    first_deadline: Option<Instant>,
}

impl Worker {
    pub(super) fn start(
        folder: impl FnOnce() -> Option<PathBuf> + Send + 'static,
        cache: Arc<ImageCache>,
        wake: Waker,
    ) -> Option<Self> {
        let (requests, work) = mpsc::channel();
        let (send, answers) = mpsc::channel();
        let arrived = Arc::new(AtomicBool::new(false));
        let ready = Arc::clone(&arrived);
        std::thread::Builder::new()
            .name("creature-cache".into())
            .spawn(move || {
                if let Some(folder) = folder() {
                    work_at(&folder, &cache, work, send, &ready, &wake);
                }
            })
            .ok()?;
        Some(Self {
            requests,
            answers,
            arrived,
            asked: HashSet::new(),
            written: HashMap::new(),
            first_read: true,
            first_wait: FIRST_WAIT,
            first_deadline: None,
        })
    }

    pub(super) fn want<'a>(
        &mut self,
        fleet_has_rows: bool,
        named: impl Iterator<Item = (&'a String, bool)>,
    ) {
        let began = Instant::now();
        let mut current = HashSet::new();
        let mut missing = Vec::new();
        for (fingerprint, needed) in named {
            current.insert(fingerprint);
            if needed && self.asked.insert(fingerprint.clone()) {
                missing.push(fingerprint.clone());
            }
        }
        self.asked.retain(|fp| current.contains(fp));
        self.written.retain(|fp, _| current.contains(fp));
        let first = self.first_read && fleet_has_rows;
        if first {
            self.first_read = false;
        }
        if missing.is_empty() {
            return;
        }
        if self.requests.send(Request::Read(missing)).is_ok() && first {
            self.first_deadline = Some(began + self.first_wait);
        }
    }

    pub(super) fn arrived(&self) -> bool {
        self.arrived.load(Ordering::Acquire)
    }

    pub(super) fn take(&mut self, mut install: impl FnMut(String, Arc<Rest>)) {
        self.arrived.store(false, Ordering::Release);
        if let Some(deadline) = self.first_deadline.take() {
            while let Some(left) = deadline.checked_duration_since(Instant::now()) {
                match self.answers.recv_timeout(left) {
                    Ok(Answer::Picture(fp, pictures)) => install(fp, pictures),
                    Ok(Answer::ReadEnded) | Err(_) => return,
                }
            }
            // After the budget, even ready but untaken pictures come through
            // the next poll, not extra work in the first fleet frame.
            self.arrived.store(true, Ordering::Release);
            return;
        }
        for answer in self.answers.try_iter() {
            if let Answer::Picture(fp, pictures) = answer {
                install(fp, pictures);
            }
        }
    }

    pub(super) fn remember(&mut self, target: &Target, genome: &Prepared) {
        if self.written.get(&target.fingerprint) != Some(&target.scale) {
            self.written
                .insert(target.fingerprint.clone(), target.scale);
            let _ = self.requests.send(Request::Write(
                target.fingerprint.clone(),
                target.scale,
                genome.clone(),
            ));
        }
    }
}

#[cfg(test)]
mod tests;

fn work_at(
    folder: &Path,
    cache: &ImageCache,
    requests: Receiver<Request>,
    answers: Sender<Answer>,
    arrived: &AtomicBool,
    wake: &Waker,
) {
    let tidy_at = Instant::now() + TIDY_AFTER;
    let mut store = Store::open(folder);
    let mut tidy = true;
    // Warm recently used files into the system's cache before the fleet has
    // named its creatures. Keep no pictures for agents that never turn up.
    let mut warm = store.newest(45).into_iter();
    loop {
        let next = if tidy {
            let Some(left) = tidy_at.checked_duration_since(Instant::now()) else {
                store.trim(cache_time(), CAPACITY, None, true);
                tidy = false;
                continue;
            };
            match requests.try_recv() {
                Ok(request) => {
                    warm = Vec::new().into_iter();
                    Some(request)
                }
                Err(mpsc::TryRecvError::Disconnected) => return,
                Err(mpsc::TryRecvError::Empty) => {
                    if let Some(name) = warm.next() {
                        let _ = file::raw(&folder.join(name));
                        continue;
                    }
                    match requests.recv_timeout(left) {
                        Ok(request) => Some(request),
                        Err(mpsc::RecvTimeoutError::Disconnected) => return,
                        Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    }
                }
            }
        } else {
            requests.recv().ok()
        };
        match next {
            Some(Request::Read(fingerprints)) => {
                let mut used = Vec::new();
                for fp in fingerprints {
                    let Some(name) = file::name(&fp) else {
                        continue;
                    };
                    let Some(rest) = file::load(&folder.join(&name), cache) else {
                        continue;
                    };
                    if answers.send(Answer::Picture(fp, Arc::new(rest))).is_err() {
                        return;
                    }
                    arrived.store(true, Ordering::Release);
                    wake();
                    used.push(name);
                }
                if answers.send(Answer::ReadEnded).is_err() {
                    return;
                }
                for name in used {
                    store.touch(&name, cache_time());
                }
            }
            Some(Request::Write(fp, scale, genome)) => {
                if let Some(name) = file::name(&fp) {
                    store.remember(&name, scale, &genome);
                }
            }
            None => return,
        }
    }
}

#[derive(Clone, Copy)]
struct Used {
    at: SystemTime,
    bytes: u64,
    touched: bool,
}

struct Store<'a> {
    folder: &'a Path,
    entries: HashMap<String, Used>,
    bytes: u64,
}

impl<'a> Store<'a> {
    fn open(folder: &'a Path) -> Self {
        let entries: HashMap<_, _> = std::fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().into_string().ok()?;
                let meta = entry.metadata().ok()?;
                (meta.is_file() && file::managed(&name)).then_some((
                    name,
                    Used {
                        at: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                        bytes: meta.len(),
                        touched: false,
                    },
                ))
            })
            .collect();
        let bytes = entries.values().map(|row| row.bytes).sum();
        Self {
            folder,
            entries,
            bytes,
        }
    }

    fn newest(&self, count: usize) -> Vec<String> {
        let mut recent: Vec<_> = self
            .entries
            .iter()
            .filter(|(name, _)| !name.starts_with('.'))
            .collect();
        recent.sort_unstable_by_key(|(_, row)| std::cmp::Reverse(row.at));
        recent
            .into_iter()
            .take(count)
            .map(|(name, _)| name.clone())
            .collect()
    }

    fn touch(&mut self, name: &str, now: SystemTime) {
        let Some(row) = self.entries.get_mut(name) else {
            return;
        };
        // Record the first use in this run without rewriting the genome or
        // pixels just because the person opened the app again.
        if !row.touched
            && let Ok(file) = std::fs::OpenOptions::new()
                .write(true)
                .open(self.folder.join(name))
            && file.set_modified(now).is_ok()
        {
            row.at = now;
            row.touched = true;
        }
    }

    fn remember(&mut self, name: &str, scale: f32, genome: &Prepared) {
        let path = self.folder.join(name);
        let now = cache_time();
        if file::raw(&path).and_then(|bytes| file::entry(&bytes).map(|entry| entry.scale))
            == Some(scale)
        {
            return;
        }
        let Some(bytes) = file::encode(scale, genome) else {
            return;
        };
        let size = bytes.len() as u64;
        self.trim(now, CAPACITY.saturating_sub(size), Some(name), false);
        let replaced = self.entries.get(name).map_or(0, |row| row.bytes);
        if self.bytes.saturating_sub(replaced) + size <= CAPACITY
            && file::write(self.folder, name, &bytes).is_ok()
        {
            self.entries.insert(
                name.to_owned(),
                Used {
                    at: now,
                    bytes: size,
                    touched: true,
                },
            );
            self.bytes = self.bytes.saturating_sub(replaced) + size;
        }
    }

    fn trim(&mut self, now: SystemTime, cap: u64, replacing: Option<&str>, expire: bool) {
        let replacing_bytes = replacing
            .and_then(|name| self.entries.get(name))
            .map_or(0, |row| row.bytes);
        if !expire && self.bytes.saturating_sub(replacing_bytes) <= cap {
            return;
        }
        let mut oldest: Vec<_> = self
            .entries
            .iter()
            .map(|(name, row)| (row.at, name.clone()))
            .collect();
        oldest.sort_unstable();
        for (used, name) in oldest {
            if Some(name.as_str()) == replacing {
                continue;
            }
            let expired = expire
                && (name.starts_with('.')
                    || now.duration_since(used).unwrap_or_default() >= LIFETIME);
            if !expired && self.bytes.saturating_sub(replacing_bytes) <= cap {
                if !expire {
                    break;
                }
                continue;
            }
            match std::fs::remove_file(self.folder.join(&name)) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => continue,
            }
            if let Some(row) = self.entries.remove(&name) {
                self.bytes = self.bytes.saturating_sub(row.bytes);
            }
        }
    }
}
