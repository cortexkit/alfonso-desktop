use std::time::Duration;

use super::*;
use crate::state::{FIRST, Options};
use crate::stopped_error_scenes::{FONSO, report};
use alfonso_core::views::Component;

struct Config(PathBuf);

impl Config {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("alfonso-last-turn-{name}-{}", std::process::id()));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn app(&self, looks_only: bool) -> App {
        App::with_config(
            Options {
                sample: true,
                ..Options::default()
            },
            Some(&self.0),
            looks_only,
        )
    }
}

impl Drop for Config {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn open_chat(s: &mut App, active: bool) {
    s.show_pane_alone_in(s.windows.id_of(FIRST), FONSO.to_owned(), Component::Chat);
    let window = s.windows.first_mut();
    window.on_screen = true;
    *window.window_active = active;
}

#[test]
fn last_turn_failure_seen_in_front_stays_seen_after_restart() {
    let config = Config::new("restart");
    let mut s = config.app(false);
    let first = s.model.now - 1000;
    report(&mut s, FONSO, None);
    open_chat(&mut s, true);
    assert!(!s.poll_last_turn_seen(), "no failure was known yet");
    report(&mut s, FONSO, Some(first));
    assert!(
        s.poll_last_turn_seen(),
        "the failed turn arrived with its chat in front"
    );
    assert!(s.stopped_by_error(FONSO).is_none());
    s.saves.wait(Duration::from_secs(2));
    let file = config.0.join(FILE);
    assert_eq!(
        serde_json::from_slice::<HashMap<String, i64>>(&std::fs::read(&file).unwrap()).unwrap(),
        HashMap::from([(FONSO.to_owned(), first)])
    );
    drop(s);

    let mut restarted = config.app(false);
    report(&mut restarted, FONSO, Some(first));
    assert!(restarted.stopped_by_error(FONSO).is_none());
    report(&mut restarted, FONSO, Some(first + 1));
    open_chat(&mut restarted, false);
    assert!(!restarted.poll_last_turn_seen());
    assert!(restarted.stopped_by_error(FONSO).is_some());
    *restarted.windows.first_mut().window_active = true;
    assert!(restarted.poll_last_turn_seen());
    assert!(restarted.stopped_by_error(FONSO).is_none());
    restarted.saves.wait(Duration::from_secs(2));

    restarted.data.fleet.read = true;
    assert!(
        restarted.poll_last_turn_seen(),
        "retired Fonsos leave the saved record"
    );
    restarted.saves.wait(Duration::from_secs(2));
    assert_eq!(std::fs::read_to_string(file).unwrap(), "{}");
}

#[test]
fn last_turn_failure_look_only_does_not_count_an_open_chat_or_save() {
    let config = Config::new("look-only");
    let mut s = config.app(true);
    let at = s.model.now;
    report(&mut s, FONSO, Some(at));
    open_chat(&mut s, true);
    assert!(!s.poll_last_turn_seen());
    assert!(s.stopped_by_error(FONSO).is_some());
    s.saves.wait(Duration::from_secs(2));
    assert!(!config.0.join(FILE).exists());
}

#[test]
fn session_error_mark_keeps_saved_times_separate_and_prunes_a_row_unknown_since_restart() {
    use crate::source::quick_sessions::scene;

    let config = Config::new("session-times");
    let file = config.0.join(SESSIONS_FILE);
    std::fs::write(&file, r#"{"here":{"same":10},"away":{"same":20}}"#).unwrap();
    std::fs::write(config.0.join(FILE), r#"{"same":30}"#).unwrap();
    let mut s = config.app(false);
    let key = |owner| RowKey {
        owner: OwnerKey::new(owner),
        id: "same".into(),
    };
    let failure = LastTurnFailed {
        at_ms: 20,
        code: "provider_code".into(),
        message: "provider message".into(),
        in_a_row: 1,
    };
    assert!(
        s.session_stopped_by_error(&key("here"), Some(&failure), false)
            .is_some()
    );
    assert!(
        s.session_stopped_by_error(&key("away"), Some(&failure), false)
            .is_none()
    );
    assert!(!s.poll_session_turn_seen(), "no computer has answered");

    scene::computers(&mut s, "here", &[]);
    scene::sessions(&mut s, &[], None);
    assert!(s.poll_session_turn_seen());
    s.saves.wait(Duration::from_secs(2));
    let saved: SessionTimes = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(
        saved,
        BTreeMap::from([("away".into(), BTreeMap::from([("same".into(), 20)]))])
    );
    assert_eq!(
        std::fs::read_to_string(config.0.join(FILE)).unwrap(),
        r#"{"same":30}"#
    );
}
