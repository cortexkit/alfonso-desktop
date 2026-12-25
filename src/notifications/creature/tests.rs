use std::{
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, UNIX_EPOCH},
};

use alfonso_core::{
    model::{Model, Source},
    wire::avatars::StoredGenome,
};

use super::super::{Items, Opens, Policy, Post, Poster, Why};
use super::*;

const FINGERPRINT: &str = "b4c04a5d931e65a48e022b8943678d55";

fn wild() -> Prepared {
    Prepared::read(&StoredGenome {
        agent_id: "sample".into(),
        genome: include_str!("../../../fixtures/avatar-vectors/wild-port-0022.hex").into(),
        avatar_type: avatar::WILD.into(),
        version: Some(2),
    })
    .unwrap()
}

struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let dir =
                std::env::temp_dir().join(format!("alfonso-thumbnails-{}-{n}", std::process::id()));
            match fs::create_dir(&dir) {
                Ok(()) => return Self(dir),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("could not make a test folder: {error}"),
            }
        }
    }

    fn lock(&self) -> File {
        match alfonso_core::instance::claim(&self.0, "running.lock") {
            alfonso_core::instance::Claim::Held(file) => file,
            _ => panic!("test could not acquire its instance lock"),
        }
    }

    fn cache(&self) -> Cache {
        Cache(self.0.join("Alfonso").join(FOLDER))
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Default)]
struct Recorded(Vec<Post>);

impl Poster for Recorded {
    fn post(&mut self, post: Post) -> bool {
        self.0.push(post);
        true
    }

    fn remove(&mut self, _: &str) {}
}

fn post(cache: Option<Cache>, model: &Model) -> Post {
    let mut policy = Policy {
        pictures: cache,
        ..Policy::default()
    };
    let items = Items {
        asks: None,
        computers: Vec::new(),
        cards: None,
        notices: None,
        hints: &Default::default(),
        model,
        data: None,
    };
    let mut poster = Recorded::default();
    policy.post(
        &Opens::Ask(model.asks[0].id.clone()),
        &Why::Asked,
        &items,
        &mut poster,
    );
    poster.0.pop().expect("the notification should still post")
}

fn live_model() -> Model {
    let mut model = Model::sample(0);
    model.source = Source::Live;
    model.asks[0].agent = model.agents[0].id.clone();
    model.agents[0].creature = Some(FINGERPRINT.into());
    model
}

#[test]
fn notification_creature_names_are_hex_and_mood() {
    assert_eq!(
        file_name("Aa5678", Mood::Waiting).as_deref(),
        Some("aa5678-waiting.png")
    );
    for invalid in ["", "../aa", "a\\b", "a:b", "non-hex", "á"] {
        assert!(
            file_name(invalid, Mood::Waiting).is_none(),
            "accepted {invalid:?}"
        );
    }
}

#[test]
fn notification_creature_png_is_square_and_transparent() {
    let root = Temp::new();
    let cache = root.cache();
    let genome = wild();
    let path = cache.0.join(file_name(FINGERPRINT, Mood::Sleepy).unwrap());
    store(&path, &genome, Mood::Sleepy).unwrap();
    let pixels = image::open(&path).unwrap().into_rgba8();
    assert_eq!(pixels.dimensions(), (256, 256));
    for (x, y) in [(0, 0), (0, 255), (255, 0), (255, 255)] {
        assert_eq!(pixels.get_pixel(x, y)[3], 0);
    }
    assert!(pixels.pixels().any(|p| p[3] == 255));
    let native = genome.image(Mood::Sleepy, SIDE).unwrap();
    assert!(
        pixels.as_raw() == &native.pixels,
        "PNG must preserve straight RGBA pixels"
    );
    if let Some(destination) = std::env::var_os("ALFONSO_TEST_NOTIFICATION_PNG") {
        fs::copy(path, destination).unwrap();
    }
}

#[test]
fn notification_creature_does_not_rewrite_an_existing_picture() {
    let root = Temp::new();
    let path = root
        .cache()
        .0
        .join(file_name(FINGERPRINT, Mood::Working).unwrap());
    let genome = wild();
    store(&path, &genome, Mood::Working).unwrap();
    let file = File::options().write(true).open(&path).unwrap();
    file.set_modified(UNIX_EPOCH + Duration::from_secs(1_000_000_000))
        .unwrap();
    let before = file.metadata().unwrap().modified().unwrap();
    drop(file);
    store(&path, &genome, Mood::Working).unwrap();
    assert_eq!(
        fs::metadata(&path).unwrap().modified().unwrap(),
        before,
        "the existing picture was rewritten"
    );
}

#[test]
fn notification_creature_post_uses_the_current_file_or_a_stand_in() {
    let root = Temp::new();
    let cache = root.cache();
    let mut model = live_model();
    let mood = model.mood(&model.agents[0]);
    let other = MOODS.into_iter().find(|other| *other != mood).unwrap();
    assert_eq!(post(Some(cache.clone()), &model).picture, None);

    let stand_in = cache.0.join(file_name(FINGERPRINT, other).unwrap());
    let genome = wild();
    store(&stand_in, &genome, other).unwrap();
    assert_eq!(post(Some(cache.clone()), &model).picture, Some(stand_in));

    let exact = cache.0.join(file_name(FINGERPRINT, mood).unwrap());
    store(&exact, &genome, mood).unwrap();
    assert!(exact.is_absolute());
    assert_eq!(post(Some(cache.clone()), &model).picture, Some(exact));
    model.agents[0].creature = None;
    assert_eq!(post(Some(cache), &model).picture, None);
}

#[test]
fn notification_creature_look_only_and_folderless_runs_never_write_or_attach() {
    let root = Temp::new();
    let lock = root.lock();
    let live = Run::classify(false, false, false, false, false);
    let folder = || Some(root.0.clone());
    assert_eq!(
        Cache::for_run(live, Some(&lock), folder).unwrap().0,
        root.cache().0
    );
    let model = live_model();
    let mood = model.mood(&model.agents[0]);
    let path = root.cache().0.join(file_name(FINGERPRINT, mood).unwrap());
    let scripted = Run::classify(false, false, true, false, false);
    let cache = Cache::for_run(scripted, Some(&lock), folder);
    if let Some(cache) = cache.clone() {
        let (send, receive) = mpsc::unbounded_channel();
        Writer(send).queue(FINGERPRINT, mood, wild());
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(cache.write_queued(receive));
    }
    assert!(
        !path.exists(),
        "a look-only run wrote a notification creature"
    );

    // A look-only or folderless run must ignore files left by an earlier live window.
    store(&path, &wild(), mood).unwrap();
    for cache in [
        cache,
        Cache::for_run(
            Run::classify(false, true, false, false, false),
            Some(&lock),
            folder,
        ),
        Cache::for_run(
            Run::classify(true, false, false, false, false),
            Some(&lock),
            folder,
        ),
        Cache::for_run(
            Run::classify(false, false, false, true, false),
            Some(&lock),
            folder,
        ),
        Cache::for_run(live, Some(&lock), || None),
        Cache::for_run(live, None, folder),
    ] {
        assert!(
            cache.is_none(),
            "a run without permission could start a cache writer"
        );
        assert_eq!(post(cache, &model).picture, None);
    }
}

#[test]
fn notification_creature_housekeeping_keeps_the_newest_300() {
    let root = Temp::new();
    let cache = root.cache();
    prune(&cache.0).unwrap();
    assert!(!cache.0.exists());
    fs::create_dir_all(&cache.0).unwrap();
    let path = |n| cache.0.join(format!("{n:032x}-neutral.png"));
    for n in (0..=302).rev() {
        File::create(path(n))
            .unwrap()
            .set_modified(UNIX_EPOCH + Duration::from_secs(1_000_000_000 + n))
            .unwrap();
    }
    prune(&cache.0).unwrap();
    assert_eq!(fs::read_dir(&cache.0).unwrap().count(), 300);
    for n in 0..=302 {
        assert_eq!(path(n).exists(), n >= 3, "wrong file retained: {n}");
    }
}
