//! Windows for replaying opening answers without a daemon or saved files.

use std::sync::Arc;

use alfonso_core::wire::Link;
use rune::{Env, Runtime, Tx};

use crate::instance::Run;
use crate::source::Live;
use crate::state::{App, FIRST, Options};

pub mod places;

pub const SIZE: (f32, f32) = (1440., 1080.);

pub struct Reply {
    pub name: &'static str,
    pub prefetch: bool,
    pub names: bool,
    pub apply: fn(&mut App, &mut App),
}

pub struct Place {
    pub name: &'static str,
    pub view: &'static str,
    pub scene: &'static str,
    pub replies: &'static [Reply],
    pub analytics: Option<alfonso_core::analytics::Tab>,
    pub settings: Option<&'static str>,
    pub fonso: Option<Fonso>,
}

#[derive(Clone, Copy)]
pub enum Fonso {
    Board,
    Chat,
    Details,
}

const AGENT: &str = "agent_0000000000000003";

fn state(sample: bool) -> App {
    let options = Options {
        sample,
        ..Options::default()
    };
    // The sample run never dials, but its opening state needn't contain
    // sample answers. Keeping the clock fixed also keeps ages out of diffs.
    let run = Run::classify(true, true, false, true, false);
    App::with_clock(options, None, run, run.clock(true))
}

fn initial() -> App {
    let mut app = state(false);
    *app.data.link = Link::Connected {
        modules: 12,
        ready: 12,
    };
    *app.live = Some(Live::for_avatar_benchmark(Arc::new(|| {})));
    app
}

/// No frames have been drawn yet. The caller can restore the page before the
/// first frame, or draw another page first and then send a click.
pub fn window() -> Runtime<App> {
    let mut rt = crate::app_with_state(SIZE, (720., 480.), initial)
        .headless_runtime(SIZE, Env::new(false, 1.));
    rt.set_system_reduced_motion(true);
    rt
}

/// A scene supplies just the answer a test copies, not the window it draws.
pub fn recorded(scene: &str) -> App {
    let mut app = state(true);
    let (_, setup) = super::picture_scenes()
        .iter()
        .find(|(name, _)| *name == scene)
        .unwrap_or_else(|| panic!("no recorded scene {scene:?}"));
    setup(&mut app);
    app
}

pub fn prepare(app: &mut App, place: &Place, donor: &App, warm: bool) {
    let at = donor.fleet_model().now;
    app.clock.pin_sample_at(at);
    app.model.now = at;
    if place.view == "Computers" {
        computers_account(app, false);
    }
    if place.view == "Analytics" {
        *app.data.analytics = alfonso_core::analytics::Analytics::this_computer();
        app.data.analytics.span = donor.data.analytics.span;
        if place.analytics == Some(alfonso_core::analytics::Tab::Explore) {
            // The Analytics replay supplies Explore's model-by-Fonso table.
            app.data.analytics.set_dimension(
                false,
                alfonso_core::wire::analytics::report::Grouping::Alfonso,
            );
        }
        app.panes.analytics.replay_at = donor.panes.analytics.replay_at;
    }
    if place.settings == Some("licenses") {
        crate::panes::settings::replay_licenses(app, None);
    }
    // The Settings module must already be named for the person to press it.
    // Its schema, which supplies the page's actual content, is still out.
    if warm
        && place
            .settings
            .is_some_and(|page| page.starts_with("module-"))
    {
        app.data
            .settings
            .modules
            .clone_from(&donor.data.settings.modules);
    }
    if let Some(fonso) = place.fonso {
        use crate::views::Component;

        app.data
            .fleet
            .replace(donor.data.fleet.agents.values().cloned().collect());
        app.model.agents.clone_from(&donor.model.agents);
        app.data
            .residences
            .rows
            .clone_from(&donor.data.residences.rows);
        app.data.residences.read = true;
        app.show_view_keyed(place.view);
        app.show_pane_alone(
            AGENT.into(),
            match fonso {
                Fonso::Board => Component::Board,
                Fonso::Chat => Component::Chat,
                Fonso::Details => Component::Alfonso,
            },
        );
        if warm {
            app.show_view_keyed("Fleet");
        }
    }
}

fn computers_account(app: &mut App, answered: bool) {
    use alfonso_fed::RuntimeState;

    let state = if answered {
        RuntimeState::Joined {
            device_list_revision: 0,
            pairing: None,
        }
    } else {
        RuntimeState::Starting
    };
    app.panes.computers.account = crate::source::desktop_account::Driver::for_test(state);
}

pub fn computer_inventory_failure(app: &mut App, why: &str) {
    use alfonso_core::wire::computers::DeviceEvent;

    app.data
        .apply_computer_devices(DeviceEvent::Ended(Some(why.into())));
}

pub fn open_details(app: &mut App, tx: &mut Tx) {
    crate::dialog::details::open(app, AGENT, tx);
}

pub fn shows_details(app: &App) -> bool {
    crate::dialog::details::shown_agent(app, FIRST) == Some(AGENT)
}

fn settings_page(entry: &str) -> alfonso_core::panes::settings::Page {
    use alfonso_core::panes::settings::Page;
    match entry {
        "appearance" => Page::Appearance,
        "setup" => Page::Setup,
        "safety" => Page::Safety,
        "licenses" => Page::Licenses,
        id => Page::Module(id.strip_prefix("module-").expect("module entry").into()),
    }
}

pub fn open_settings(app: &mut App, entry: &str, tx: &mut Tx) {
    crate::panes::settings::go(app, 1, settings_page(entry), tx);
}

pub fn shows_settings(app: &App, entry: &str) -> bool {
    *crate::panes::settings::shown_page(app, FIRST) == settings_page(entry)
}

/// A replay supplies the Settings service's answers itself. It has no consumer to
/// send requests over, but that is not a failure of the simulated watch.
pub fn settings_link(app: &mut App) {
    crate::shown::Shown::quiet(&mut app.settings_reads).replay_link = true;
}

/// A test can deliver Setup's recorded result without running `ck`.
pub fn setup_reading(app: &mut App) {
    app.unfinished.replay_answered = Some(false);
}

pub fn quota_failure(app: &mut App, why: &str) {
    app.data
        .quotas
        .apply(alfonso_core::wire::quota::Event::Failed(why.into()));
}

pub fn show_stale_group(app: &mut App) {
    app.show_view_keyed("Transcripts");
    let mut root = app.view_of(FIRST).root.clone();
    root.set_agent(3, "retired-fonso");
    app.set_shown_root(root);
}

/// A rail shortcut will replace the old Fonso in the same chat pane. The
/// target's messages have not been supplied yet.
pub fn another_chat(app: &mut App, donor: &App) -> (char, String, String) {
    prepare(app, &places::CHAT, donor, false);
    let order = crate::rail::order(&app.model, Some(&app.windows.first().rail_list));
    let index = order
        .iter()
        .position(|row| row.id == AGENT)
        .expect("target on the rail");
    let digit = char::from(b'1' + u8::try_from(index).expect("rail shortcut number"));
    let other = order
        .into_iter()
        .find(|row| row.id != AGENT)
        .expect("another Fonso")
        .id
        .clone();
    app.show_pane_alone(other.clone(), crate::views::Component::Chat);
    let before = crate::chat::moved_away::keyboard_key(app, 2, &other);
    let after = crate::chat::moved_away::keyboard_key(app, 2, AGENT);
    (digit, before, after)
}

pub fn target_chat_draft(app: &App) -> String {
    app.composer(AGENT)
        .expect("the target's message box")
        .draft
        .message()
}

/// Hand a decoded answer to the window on the frame that takes it.
pub fn arrive(rt: &mut Runtime<App>, answer: impl FnOnce(&mut App)) {
    rt.update(|app, _| {
        answer(app);
        // The arrival poll rebuilds the model only if a delivery marks one
        // of the app's observable cells changed. The data above was moved
        // before polling, so signal the delivery from the inbox too.
        app.live.as_ref().unwrap().queue_for_test(|data| {
            crate::shown::Shown::touch(&data.link);
        });
    });
}
