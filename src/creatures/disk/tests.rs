use std::{fs, path::PathBuf, sync::atomic::AtomicUsize};

use alfonso_core::{
    model::{Model, Mood, Source},
    wire::{Link, avatars::StoredGenome, fleet::IdentityUpdate},
};

use crate::{
    creatures::{Drawn, fixture_rows},
    source::Live,
    state::{App, Options},
};

use super::*;

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let next = NEXT.fetch_add(1, Ordering::Relaxed);
            let folder = std::env::temp_dir()
                .join(format!("alfonso-creatures-{}-{next}", std::process::id()));
            match fs::create_dir(&folder) {
                Ok(()) => return Self(folder),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("couldn't make a temporary creature cache: {error}"),
            }
        }
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn genome(index: usize) -> StoredGenome {
    let rows = fixture_rows::entries();
    let mut row = rows[index % rows.len()].stored();
    row.agent_id = format!("agent-{index:02}");
    if index >= rows.len() {
        let mut bytes = hex::decode(row.genome.trim()).unwrap();
        for byte in &mut bytes {
            *byte = byte.wrapping_add(index as u8);
        }
        row.genome = hex::encode(bytes);
    }
    row
}

fn fingerprint(index: usize) -> String {
    format!("{index:032x}")
}

fn write(folder: &Path, index: usize, scale: f32) -> Vec<u8> {
    let bytes = file::encode(scale, &Prepared::read(&genome(index)).unwrap()).unwrap();
    file::write(folder, &file::name(&fingerprint(index)).unwrap(), &bytes).unwrap();
    bytes
}

#[test]
fn broken_and_unknown_entries_are_replaced_without_rewriting_a_good_entry() {
    let folder = Folder::new();
    let original = write(&folder.0, 0, 2.);
    let name = file::name(&fingerprint(0)).unwrap();
    let path = folder.0.join(&name);
    let (header, _) = original.split_at(original.iter().position(|&b| b == b'\n').unwrap());
    let mut header: serde_json::Value = serde_json::from_slice(header).unwrap();
    let changed = |header: &serde_json::Value| {
        let body = &original[original.iter().position(|&b| b == b'\n').unwrap()..];
        [serde_json::to_vec(header).unwrap().as_slice(), body].concat()
    };
    let kind = header["kind"].clone();
    header["kind"] = "creature.unknown".into();
    let unknown = changed(&header);
    header["kind"] = kind;
    header["renderer"] = 0.into();
    let stale = changed(&header);
    let mut changed_pixel = original.clone();
    *changed_pixel.last_mut().unwrap() ^= 1;
    for bad in [&original[..120], &unknown, &stale, &changed_pixel] {
        fs::write(&path, bad).unwrap();
        assert!(file::entry(&fs::read(&path).unwrap()).is_none());
        let mut store = Store::open(&folder.0);
        store.remember(&name, 2., &Prepared::read(&genome(0)).unwrap());
        assert_eq!(fs::read(&path).unwrap(), original);
    }
    let modified = path.metadata().unwrap().modified().unwrap();
    let mut store = Store::open(&folder.0);
    store.remember(&name, 2., &Prepared::read(&genome(0)).unwrap());
    assert_eq!(path.metadata().unwrap().modified().unwrap(), modified);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    }
    assert_eq!(fs::read_dir(&folder.0).unwrap().count(), 1);
}

#[test]
fn a_folder_that_cannot_be_written_leaves_no_entry_or_partial_file() {
    let parent = Folder::new();
    let blocked = parent.0.join("not-a-directory");
    fs::write(&blocked, b"already here").unwrap();
    let mut store = Store::open(&blocked);
    let name = file::name(&fingerprint(0)).unwrap();
    store.remember(&name, 1., &Prepared::read(&genome(0)).unwrap());
    assert!(store.entries.is_empty());
    assert_eq!(fs::read(&blocked).unwrap(), b"already here");
    assert_eq!(fs::read_dir(&parent.0).unwrap().count(), 1);
}

#[test]
fn tidy_keeps_recently_used_pictures_and_evicts_oldest_until_under_the_cap() {
    let folder = Folder::new();
    let now = SystemTime::UNIX_EPOCH + LIFETIME * 3;
    let old_minutes = [60 * 24 * 31, 120, 60, 30];
    let names = old_minutes
        .iter()
        .enumerate()
        .map(|(index, age)| {
            let name = file::name(&fingerprint(index)).unwrap();
            let f = fs::File::create(folder.0.join(&name)).unwrap();
            f.set_len(CAPACITY / 2).unwrap();
            f.set_modified(now - Duration::from_secs(age * 60)).unwrap();
            name
        })
        .collect::<Vec<_>>();
    let mut store = Store::open(&folder.0);
    store.trim(now, CAPACITY, None, true);
    assert_eq!(store.bytes, CAPACITY);
    assert_eq!(store.entries.len(), 2);
    for (index, name) in names.iter().enumerate() {
        assert_eq!(folder.0.join(name).exists(), index >= 2);
    }
}

#[test]
fn first_fleet_stops_waiting_for_a_disk_that_does_not_answer() {
    let (release, stalled) = mpsc::channel::<()>();
    let cache = Arc::new(ImageCache::new(Arc::new(|| {})));
    let mut worker = Worker::start(
        move || {
            let _ = stalled.recv();
            None
        },
        cache,
        Arc::new(|| {}),
    )
    .unwrap();
    let started = Instant::now();
    worker.want(true, [(&fingerprint(0), true)].into_iter());
    worker.take(|_, _| panic!("the disk hasn't answered"));
    let elapsed = started.elapsed();
    // The disk never answers here, so any end shows the limit. A busy test
    // machine can take much longer than the limit to come back.
    assert!(elapsed >= FIRST_WAIT, "waited {elapsed:?}");
    worker.want(true, [(&fingerprint(1), true)].into_iter());
    assert!(worker.first_deadline.is_none(), "a later list waits too");
    worker.take(|_, _| panic!("the disk hasn't answered"));
    let _ = release.send(());
}

fn window(folder: &Path) -> rune::Runtime<App> {
    let size = (1728., 1200.);
    let spec = rune::AppSpec {
        setup: Some(|app: &mut App, wake| {
            app.setup(wake.clone());
            app.creatures.decode_in_background();
            *app.live = Some(Live::for_avatar_benchmark(wake));
        }),
        poll: Some(|app: &mut App, _, tx| app.poll(tx)),
        families: ("System Font, Segoe UI, Inter", "ui-monospace"),
        ..rune::AppSpec::new(
            "Creature startup",
            size,
            || {
                let mut app = App::with_config(
                    Options {
                        sample: true,
                        ..Options::default()
                    },
                    None,
                    true,
                );
                *app.model = Model::live(0, Vec::new(), HashMap::new());
                app
            },
            crate::view,
        )
    };
    let mut rt = rune::App::new(spec).headless_runtime(size, rune::Env::new(false, 2.));
    let folder = folder.to_owned();
    rt.update(move |app, _| {
        app.creatures
            .start_disk(move || Some(folder), Arc::new(|| {}));
        // A busy test machine may need longer to read the files than a
        // person should wait for them.
        app.creatures.disk.as_mut().unwrap().first_wait = Duration::from_secs(8);
        *app.windows.first_mut().rail_open = true;
        let other = app.pages.new_page("Focus", "Focus").unwrap();
        for (page, index) in [("Focus", 0), (&other, 1)] {
            app.pages.get_mut(page).unwrap().edit_root(|root| {
                let group = root.groups()[0].0;
                root.set_agent(group, &genome(index).agent_id);
            });
        }
        app.refresh_views();
    });
    rt
}

fn listed(count: usize, first: usize) -> IdentityUpdate {
    IdentityUpdate::Listed((0..count).map(|index| {
        let row = genome(index);
        let fp = if index == 0 { first } else { index };
        serde_json::from_value(serde_json::json!({
            "agentId": row.agent_id,
            "displayName": format!("Fonso {index:02}"),
            "tag": "", "labels": [], "role": "head",
            "avatar": { "fingerprint": fingerprint(fp), "type": row.avatar_type, "version": row.version },
        })).unwrap()
    }).collect())
}

fn chrome(rt: &rune::Runtime<App>) -> std::collections::BTreeMap<String, [f32; 4]> {
    rt.elements()
        .into_iter()
        .filter_map(|element| {
            let key = element.key?;
            let rail = key.starts_with("cached-creature-40-");
            let tab =
                key.starts_with("cached-creature-18-") && element.rect[1] < crate::shell::TITLE_BAR;
            if element.exiting || (!rail && !tab) {
                return None;
            }
            assert!(key.ends_with("-true"), "an empty creature slot: {key}");
            Some((key, element.rect))
        })
        .collect()
}

fn picture_id(rt: &rune::Runtime<App>) -> [u8; 32] {
    let agent = rt
        .state
        .model
        .agents
        .iter()
        .find(|row| row.id == "agent-00")
        .unwrap();
    let Drawn::Picture(image) = rt
        .state
        .creatures
        .of(agent, Mood::Neutral, Source::Live, 40.)
    else {
        panic!("the first agent has no creature");
    };
    image.id()
}

#[test]
fn creatures_are_in_the_first_rail_and_tab_frame_before_any_genome_reply() {
    let folder = Folder::new();
    for index in 0..12 {
        write(&folder.0, index, 2.);
    }
    let mut rt = window(&folder.0);
    rt.frame(0.);
    assert!(chrome(&rt).is_empty());

    rt.state.live.as_ref().unwrap().queue_for_test(|data| {
        *data.link = Link::Connected {
            modules: 1,
            ready: 1,
        };
        data.apply_fleet_identity(listed(12, 0));
    });
    rt.frame(1. / 60.);
    assert!(rt.state.data.genomes.by_agent.is_empty());
    let first = chrome(&rt);
    assert_eq!(
        first
            .keys()
            .filter(|key| key.starts_with("cached-creature-40-"))
            .count(),
        12
    );
    assert!(
        first
            .keys()
            .filter(|key| key.starts_with("cached-creature-18-"))
            .count()
            >= 2
    );

    rt.state.live.as_ref().unwrap().queue_for_test(|data| {
        let rows: Vec<_> = (0..12).map(genome).collect();
        let asked = rows
            .iter()
            .enumerate()
            .map(|(index, row)| (row.agent_id.clone(), fingerprint(index)))
            .collect();
        data.apply_genomes(asked, Some(rows));
    });
    let ends = Instant::now() + Duration::from_secs(8);
    while rt.state.creatures.live.len() != 12 {
        assert!(
            Instant::now() < ends,
            "the service's genomes did not finish drawing"
        );
        rt.frame(1. / 60.);
        assert_eq!(chrome(&rt), first);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(
        rt.state.creatures.rest.is_empty(),
        "the rest pictures aren't held beside the live ones"
    );
    let old = picture_id(&rt);

    rt.state
        .live
        .as_ref()
        .unwrap()
        .queue_for_test(|data| data.apply_fleet_identity(listed(12, 90)));
    rt.frame(1. / 60.);
    assert_eq!(chrome(&rt), first);
    assert_eq!(picture_id(&rt), old);

    rt.state.live.as_ref().unwrap().queue_for_test(|data| {
        let mut row = genome(1);
        row.agent_id = genome(0).agent_id;
        data.apply_genomes(
            vec![(row.agent_id.clone(), fingerprint(90))],
            Some(vec![row]),
        );
    });
    let ends = Instant::now() + Duration::from_secs(8);
    while picture_id(&rt) == old {
        assert!(
            Instant::now() < ends,
            "the changed creature did not finish drawing"
        );
        rt.frame(1. / 60.);
        assert_eq!(chrome(&rt), first);
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
#[ignore = "measures the first rail and tab pictures for a fleet of 45"]
fn startup_budget() {
    let rows: Vec<_> = (0..45).map(genome).collect();
    let folder = Folder::new();
    for scale in [1., 2.] {
        let started = Instant::now();
        std::thread::scope(|scope| {
            for half in rows.chunks(23) {
                scope.spawn(move || {
                    for row in half {
                        let genome = Prepared::read(row).unwrap();
                        for points in [18, 40] {
                            std::hint::black_box(
                                genome
                                    .image(Mood::Neutral, (points as f32 * scale) as u32)
                                    .unwrap(),
                            );
                        }
                    }
                });
            }
        });
        println!(
            "45 creatures at {scale}×, 18/40pt raster only on two workers: {:?}",
            started.elapsed()
        );

        for index in 0..rows.len() {
            write(&folder.0, index, scale);
        }
        let cache = Arc::new(ImageCache::new(Arc::new(|| {})));
        let folder = folder.0.clone();
        let mut disk = Worker::start(move || Some(folder), cache, Arc::new(|| {})).unwrap();
        let names: Vec<_> = (0..rows.len()).map(fingerprint).collect();
        let started = Instant::now();
        disk.want(true, names.iter().map(|name| (name, true)));
        let mut ready = 0;
        disk.take(|_, _| ready += 1);
        println!(
            "45 cached creatures at {scale}×, {ready} ready at first paint after {:?}",
            started.elapsed()
        );
        let ends = Instant::now() + Duration::from_secs(8);
        while ready < 45 {
            assert!(
                Instant::now() < ends,
                "only {ready} cache pictures have arrived"
            );
            std::thread::sleep(Duration::from_millis(1));
            disk.take(|_, _| ready += 1);
        }
        println!("  all 45 ready after {:?}", started.elapsed());
    }
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "compares real headless window memory after all 45 live creatures are ready"]
fn startup_memory_budget() {
    let use_cache = std::env::var_os("ALFONSO_CREATURES_WARM").is_some();
    let folder = Folder::new();
    for index in 0..45 {
        write(&folder.0, index, 2.);
    }
    let load = if use_cache {
        folder.0.clone()
    } else {
        folder.0.join("cold")
    };
    let mut rt = window(&load);
    rt.frame(0.);
    rt.state.live.as_ref().unwrap().queue_for_test(|data| {
        *data.link = Link::Connected {
            modules: 1,
            ready: 1,
        };
        data.apply_fleet_identity(listed(45, 0));
    });
    rt.frame(1. / 60.);
    rt.state.live.as_ref().unwrap().queue_for_test(|data| {
        let rows: Vec<_> = (0..45).map(genome).collect();
        let asked = rows
            .iter()
            .enumerate()
            .map(|(index, row)| (row.agent_id.clone(), fingerprint(index)))
            .collect();
        data.apply_genomes(asked, Some(rows));
    });
    let ends = Instant::now() + Duration::from_secs(8);
    while rt.state.creatures.live.len() != 45 {
        assert!(Instant::now() < ends);
        rt.frame(1. / 60.);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(rt.state.creatures.rest.is_empty());
    let memory = fs::read_to_string("/proc/self/smaps_rollup").unwrap();
    for line in memory
        .lines()
        .filter(|line| line.starts_with("Rss:") || line.starts_with("Anonymous:"))
    {
        println!("45 creatures (cache present: {use_cache}): {line}");
    }
}
