//! Loads and saves the local appearance choice, without using the daemon.

use std::path::Path;

use alfonso_core::appearance::{Accent, AppIcon, Appearance, SavedIcon, Theme as ThemeChoice};
use alfonso_core::panes::settings::depth::Depth;

use super::{App, Options};
use crate::instance::Run;
use crate::palette::{Palette, Theme};

/// Older installations did not write appearance.json until a person changed
/// something. Keep their Light default if Alfonso has already saved a window
/// or pages. An unreadable file is not evidence of a fresh installation.
pub(super) fn starts_with_system(run: Run, config: Option<&Path>) -> bool {
    if run.uses_sample_data() || run.draws_pictures() || run.looks_only() {
        return false;
    }
    if run.is_setup() {
        return true;
    }
    config.is_some_and(|dir| {
        [
            alfonso_core::appearance::FILE,
            alfonso_core::placement::FILE_NAME,
            "views.json",
        ]
        .into_iter()
        .all(|name| matches!(dir.join(name).try_exists(), Ok(false)))
    })
}

pub(super) fn initial(options: &Options, path: Option<&Path>, real_window: bool) -> Appearance {
    if options.sample {
        #[cfg(feature = "tooling")]
        return options.sample_appearance.clone();
        #[cfg(not(feature = "tooling"))]
        return Appearance::default();
    }
    let mut appearance = path.map_or_else(Appearance::default, Appearance::read);
    if !real_window {
        appearance.accent = Accent::default();
        appearance.icon = SavedIcon::default();
    }
    appearance
}

pub(super) fn window(
    appearance: &Appearance,
    previous: Option<&Palette>,
) -> Option<(Palette, rune_kit::Kit)> {
    crate::theme::window(
        &Theme::from_choice(appearance.theme),
        appearance.accent,
        previous,
    )
}

/// Show the saved icon before the first window opens and after each pick.
/// Only the regular app's own live window applies a pick to the desktop.
pub(super) fn show_icon(run: Run, appearance: &Appearance) {
    #[cfg(target_os = "macos")]
    run.desktop(|| crate::dock_icon::show(appearance.icon.pick()));
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    crate::desktop_icon::show(run, appearance.icon.pick());
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    let _ = (run, appearance);
}

impl App {
    /// Mount handlers finish before the first paint. Save either choice,
    /// including Light, so later system changes cannot override it. Setup
    /// has no settings path and never writes the regular app's preferences.
    pub(crate) fn start_appearance(&mut self, dark: bool, tx: &mut rune::Tx) {
        if !*self.first_appearance {
            return;
        }
        *self.first_appearance = false;
        if dark {
            self.pick_theme(ThemeChoice::Dark);
        } else {
            self.save_appearance(&self.appearance);
        }
        self.native_appearance(tx);
    }

    pub(crate) fn native_appearance(&mut self, tx: &mut rune::Tx) {
        if *self.first_appearance || !self.run.has_real_window() {
            return;
        }
        let dark = self.appearance.theme == ThemeChoice::Dark;
        let applied = &mut self.windows.get_mut(tx.window_key()).native_dark;
        if *applied != Some(dark) {
            *applied = Some(dark);
            tx.set_color_scheme(if dark {
                rune::ColorScheme::Dark
            } else {
                rune::ColorScheme::Light
            });
        }
    }

    /// Apply an appearance choice to both drawing systems before saving it.
    pub(crate) fn pick_accent(&mut self, accent: Accent) {
        self.pick_appearance(Appearance {
            accent,
            ..self.appearance.clone()
        });
    }

    pub(crate) fn pick_theme(&mut self, theme: ThemeChoice) {
        self.pick_appearance(Appearance {
            theme,
            ..self.appearance.clone()
        });
    }

    /// Unlike the theme and the accent, the icon changes no colour of the
    /// window.
    pub(crate) fn pick_icon(&mut self, icon: AppIcon) {
        self.pick_appearance(Appearance {
            icon: icon.into(),
            ..self.appearance.clone()
        });
    }

    fn pick_appearance(&mut self, appearance: Appearance) {
        if appearance == *self.appearance {
            return;
        }
        if let Some((palette, kit)) = window(&appearance, Some(&self.palette)) {
            *self.palette = palette;
            *self.kit = kit;
        }
        self.save_appearance(&appearance);
        if appearance.icon != self.appearance.icon {
            show_icon(self.run, &appearance);
        }
        *self.appearance = appearance;
    }

    /// The look is the person's setting, shared by every window; a run that
    /// only looks keeps it unsaved.
    fn save_appearance(&self, appearance: &Appearance) {
        if self.run.looks_only() || self.windows.iter().any(|window| window.gate.looks_only()) {
            return;
        }
        let Some(path) = self.appearance_path.as_ref() else {
            return;
        };
        let bytes = serde_json::to_vec(appearance).expect("the appearance choices serialize");
        self.saves.save(path, bytes);
    }

    /// Where the person's own choice of how far Settings pages go is kept:
    /// `settings-view.json`, beside the appearance file in the app's
    /// settings folder.
    fn settings_view_path(&self) -> Option<std::path::PathBuf> {
        Some(self.appearance_path.as_ref()?.parent()?.join(SETTINGS_VIEW))
    }

    /// The person's own choice of how far Settings pages go, as saved the
    /// last time they moved the switch; none if they never have, or the
    /// file can't be read.
    pub(crate) fn saved_settings_view(&self) -> Option<Depth> {
        let bytes = std::fs::read(self.settings_view_path()?).ok()?;
        serde_json::from_slice::<SettingsView>(&bytes)
            .ok()
            .map(|view| view.show)
    }

    /// Keeps the person's choice of how far Settings pages go for the next
    /// time the app opens. A run that only looks keeps it unsaved, as it
    /// does the appearance.
    pub(crate) fn save_settings_view(&self, show: Depth) {
        if self.run.looks_only() || self.windows.iter().any(|window| window.gate.looks_only()) {
            return;
        }
        let Some(path) = self.settings_view_path() else {
            return;
        };
        let bytes = serde_json::to_vec(&SettingsView { show })
            .expect("the Settings view choice serializes");
        self.saves.save(&path, bytes);
    }

    /// Where the person's "Not now" to the offer to protect the settings is
    /// kept, beside the appearance file.
    fn settings_offer_path(&self) -> Option<std::path::PathBuf> {
        Some(
            self.appearance_path
                .as_ref()?
                .parent()?
                .join(SETTINGS_OFFER),
        )
    }

    /// Whether the person said "Not now" to that offer on this computer.
    pub(crate) fn declined_settings_offer(&self) -> bool {
        self.settings_offer_path()
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice::<SettingsOffer>(&bytes).ok())
            .is_some_and(|offer| offer.not_now)
    }

    /// Keeps the person's "Not now". A run that only looks keeps it unsaved,
    /// as it does the appearance.
    pub(crate) fn save_settings_offer(&self) {
        if self.run.looks_only() || self.windows.iter().any(|window| window.gate.looks_only()) {
            return;
        }
        let Some(path) = self.settings_offer_path() else {
            return;
        };
        let bytes = serde_json::to_vec(&SettingsOffer { not_now: true })
            .expect("the answer to the offer serializes");
        self.saves.save(&path, bytes);
    }
}

/// The file that keeps the person's "Not now" to the offer to protect the
/// settings.
pub(crate) const SETTINGS_OFFER: &str = "settings-protection.json";

/// What `settings-protection.json` holds.
#[derive(serde::Serialize, serde::Deserialize)]
struct SettingsOffer {
    not_now: bool,
}

/// Whether this version can read `bytes` as `settings-protection.json`.
pub(super) fn reads_settings_offer(bytes: &[u8]) -> bool {
    serde_json::from_slice::<SettingsOffer>(bytes).is_ok()
}

/// The file that keeps how far Settings pages go once the person moves the
/// switch.
pub(crate) const SETTINGS_VIEW: &str = "settings-view.json";

/// What `settings-view.json` holds.
#[derive(serde::Serialize, serde::Deserialize)]
struct SettingsView {
    /// The switch's position: "simple", "advanced" or "expert".
    show: Depth,
}

/// Whether this version can read `bytes` as `settings-view.json`.
pub(super) fn reads_settings_view(bytes: &[u8]) -> bool {
    serde_json::from_slice::<SettingsView>(bytes).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use alfonso_core::appearance::FILE;

    struct SettingsFolder(std::path::PathBuf);

    impl SettingsFolder {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("alfonso-appearance-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for SettingsFolder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn first_appearance_uses_the_system_once_before_painting_and_keeps_later_choices() {
        for dark in [true, false] {
            let folder = SettingsFolder::new(if dark { "first-dark" } else { "first-light" });
            let file = folder.path().join(FILE);
            let config = folder.path().to_owned();
            let mut rt = crate::app()
                .init(move || App::with_config(Options::default(), Some(&config), false))
                .headless_runtime((1200., 800.), rune::Env::new(dark, 1.));
            rt.frame(0.);
            let first = if dark {
                ThemeChoice::Dark
            } else {
                ThemeChoice::Light
            };
            assert_eq!(rt.state.appearance.theme, first);
            assert_eq!(rt.state.palette.sheet_is_dark(), dark);
            assert_eq!(rt.state.kit.c.bg_deep, rt.state.palette.paper);
            assert!(
                rt.elements()
                    .iter()
                    .any(|e| e.rect == [0., 0., 1200., 800.] && e.fill == rt.state.palette.paper)
            );
            assert!(file.is_file());
            assert_eq!(Appearance::read(&file).theme, first);
            rt.set_system_dark(!dark);
            rt.frame(0.);
            assert_eq!(rt.state.appearance.theme, first);
            rt.update(|s, _| s.pick_theme(ThemeChoice::Warm));
            rt.frame(0.);
            drop(rt);
            let next = App::with_config(Options::default(), Some(folder.path()), false);
            assert!(!*next.first_appearance);
            assert_eq!(next.appearance.theme, ThemeChoice::Warm);
        }
    }

    #[test]
    fn first_appearance_distinguishes_setup_upgrades_and_look_only_runs() {
        let run = Run::classify(false, false, false, true, false);
        let dir = SettingsFolder::new("first-appearance");
        assert!(starts_with_system(run.with_setup(true), None));
        assert!(starts_with_system(run, Some(dir.path())));
        for other in [
            Run::classify(true, false, false, true, false),
            Run::classify(false, true, false, true, false),
            Run::classify(false, false, false, true, true),
            run.with_pictures(true),
        ] {
            assert!(!starts_with_system(other, Some(dir.path())));
        }
        for name in [FILE, "views.json", alfonso_core::placement::FILE_NAME] {
            let path = dir.path().join(name);
            std::fs::write(&path, b"unreadable").unwrap();
            assert!(!starts_with_system(run, Some(dir.path())), "{name}");
            std::fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn appearance_without_a_settings_folder_is_local_to_the_window() {
        let mut app = App::with_config(Options::default(), None, false);
        assert_eq!(app.palette.accent, Accent::Ink);
        assert!(app.appearance_path.is_none());
        app.pick_accent(Accent::Blue);
        assert_eq!(app.palette.accent, Accent::Blue);
        assert!(app.appearance_path.is_none());
        assert_eq!(
            App::with_config(Options::default(), None, false)
                .palette
                .accent,
            Accent::Ink
        );
    }

    #[test]
    fn scripted_window_reads_the_theme_and_does_not_write_appearance() {
        let dir = SettingsFolder::new("script");
        let path = dir.path().join(FILE);
        let before = br#"{"theme":"warm","accent":"violet"}"#;
        std::fs::write(&path, before).unwrap();
        let mut app = App::with_config(Options::default(), Some(dir.path()), true);
        assert_eq!(app.appearance.theme, ThemeChoice::Warm);
        assert_eq!(
            app.palette.paper,
            crate::palette::Srgb::rgb(0xf7f4ee).color()
        );
        assert_eq!(
            app.palette.accent,
            Accent::Ink,
            "a script reads the default"
        );
        app.pick_accent(Accent::Blue);
        app.pick_theme(ThemeChoice::Light);
        assert_eq!(app.appearance.theme, ThemeChoice::Light);
        assert_eq!(
            app.palette.accent,
            Accent::Blue,
            "the script may preview a colour locally"
        );
        assert_eq!(
            std::fs::read(&path).unwrap(),
            before,
            "a script must not write appearance.json"
        );
    }

    /// The switch of how far Settings pages go keeps the person's choice in
    /// a file beside the appearance file; a scripted window reads it and
    /// never writes it.
    #[test]
    fn the_settings_switch_choice_is_kept_beside_appearance_and_a_script_writes_none() {
        let dir = SettingsFolder::new("settings-view");
        let app = App::with_config(Options::default(), Some(dir.path()), false);
        assert_eq!(app.saved_settings_view(), None);
        app.save_settings_view(Depth::Simple);
        assert_eq!(
            std::fs::read_to_string(dir.path().join(SETTINGS_VIEW)).unwrap(),
            r#"{"show":"simple"}"#
        );
        assert_eq!(
            App::with_config(Options::default(), Some(dir.path()), false).saved_settings_view(),
            Some(Depth::Simple)
        );
        let script = App::with_config(Options::default(), Some(dir.path()), true);
        script.save_settings_view(Depth::Expert);
        assert_eq!(
            script.saved_settings_view(),
            Some(Depth::Simple),
            "a script reads the choice and never writes it"
        );
    }

    #[test]
    fn a_not_now_to_the_settings_offer_is_kept_and_a_script_writes_none() {
        let dir = SettingsFolder::new("settings-offer");
        let script = App::with_config(Options::default(), Some(dir.path()), true);
        script.save_settings_offer();
        assert!(!dir.path().join(SETTINGS_OFFER).exists());
        let app = App::with_config(Options::default(), Some(dir.path()), false);
        assert!(!app.declined_settings_offer());
        app.save_settings_offer();
        assert_eq!(
            std::fs::read_to_string(dir.path().join(SETTINGS_OFFER)).unwrap(),
            r#"{"not_now":true}"#
        );
        let next = App::with_config(Options::default(), Some(dir.path()), false);
        assert!(next.declined_settings_offer());
    }

    #[test]
    fn appearance_warm_updates_the_window_ground_and_only_saves_for_an_editable_window() {
        for looks_only in [false, true] {
            let dir = SettingsFolder::new(if looks_only { "preview" } else { "pick" });
            let file = dir.path().join(FILE);
            let before = br#"{"accent":"ink"}"#;
            std::fs::write(&file, before).unwrap();
            let config = dir.path().to_owned();
            let size = (1400., 1000.);
            // Use the design sample so the window cannot connect to a real fleet.
            let mut rt = crate::app()
                .init(move || {
                    App::with_config(
                        Options {
                            sample: true,
                            ..Options::default()
                        },
                        Some(&config),
                        looks_only,
                    )
                })
                .headless_runtime(size, rune::Env::new(false, 1.));
            rt.update(|s, _| {
                crate::panes::settings::scene(s, crate::panes::settings::Scene::Appearance)
            });
            let warm = (0..8)
                .find_map(|_| {
                    rt.frame(0.);
                    crate::screen_tests::labelled(&rt, "Warm")
                })
                .expect("Warm radio is drawn in Appearance");
            assert_ne!(
                rt.state.palette.paper,
                crate::palette::Srgb::rgb(0xf7f4ee).color()
            );
            crate::screen_tests::click(&mut rt, warm);
            let paper = crate::palette::Srgb::rgb(0xf7f4ee).color();
            assert_eq!(rt.state.palette.paper, paper);
            assert_eq!(rt.state.kit.c.bg_deep, paper);
            assert!(
                rt.elements()
                    .iter()
                    .any(|el| el.rect == [0., 0., size.0, size.1] && el.fill == paper),
                "the next frame uses the Warm window ground"
            );
            let expected: &[u8] = if looks_only {
                before
            } else {
                br#"{"theme":"warm","accent":"ink","icon":"automatic"}"#
            };
            assert_eq!(std::fs::read(&file).unwrap(), expected);
        }
    }

    #[test]
    fn a_local_accent_choice_reopens_with_a_new_window() {
        let dir = SettingsFolder::new("reopen");
        let mut app = App::with_config(Options::default(), Some(dir.path()), false);
        assert_eq!(app.palette.accent, Accent::Ink);
        app.pick_accent(Accent::Violet);
        assert_eq!(
            std::fs::read_to_string(dir.path().join(FILE)).unwrap(),
            r#"{"theme":"light","accent":"violet","icon":"automatic"}"#
        );
        let reopened = App::with_config(Options::default(), Some(dir.path()), false);
        assert_eq!(reopened.palette.accent, Accent::Violet);
        assert_eq!(reopened.kit.c.border_focus, reopened.palette.item_ring);
    }

    #[test]
    fn a_picked_app_icon_is_saved_at_once_and_reopens_with_a_new_window() {
        let dir = SettingsFolder::new("icon");
        let file = dir.path().join(FILE);
        let mut app = App::with_config(Options::default(), Some(dir.path()), false);
        assert_eq!(app.appearance.icon.pick(), AppIcon::Automatic);
        for (icon, word) in [
            (AppIcon::Butter, "butter"),
            (AppIcon::Automatic, "automatic"),
            (AppIcon::Plum, "plum"),
        ] {
            app.pick_icon(icon);
            assert_eq!(
                std::fs::read_to_string(&file).unwrap(),
                format!(r#"{{"theme":"light","accent":"ink","icon":"{word}"}}"#)
            );
        }
        let reopened = App::with_config(Options::default(), Some(dir.path()), false);
        assert_eq!(reopened.appearance.icon.pick(), AppIcon::Plum);
    }

    /// Another version of the app may know the word, so a change of accent
    /// here keeps it; the next pick of an icon, Automatic included, replaces
    /// it.
    #[test]
    fn an_unknown_app_icon_stays_in_the_file_until_the_next_pick() {
        let dir = SettingsFolder::new("icon-unknown");
        let file = dir.path().join(FILE);
        std::fs::write(&file, r#"{"accent":"ink","icon":"tangerine"}"#).unwrap();
        let mut app = App::with_config(Options::default(), Some(dir.path()), false);
        assert_eq!(app.appearance.icon.pick(), AppIcon::Automatic);
        app.pick_accent(Accent::Blue);
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            r#"{"theme":"light","accent":"blue","icon":"tangerine"}"#
        );
        app.pick_icon(AppIcon::Automatic);
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            r#"{"theme":"light","accent":"blue","icon":"automatic"}"#
        );
    }

    #[test]
    fn a_scripted_window_shows_the_automatic_icon_and_saves_no_pick() {
        let dir = SettingsFolder::new("icon-script");
        let file = dir.path().join(FILE);
        let before = br#"{"accent":"ink","icon":"butter"}"#;
        std::fs::write(&file, before).unwrap();
        let mut app = App::with_config(Options::default(), Some(dir.path()), true);
        assert_eq!(app.appearance.icon.pick(), AppIcon::Automatic);
        app.pick_icon(AppIcon::Night);
        assert_eq!(app.appearance.icon.pick(), AppIcon::Night);
        assert_eq!(std::fs::read(&file).unwrap(), before);
    }

    /// A file written while the Newest button's look was still a choice
    /// opens with its theme and accent, and the next pick saves the file
    /// without the look.
    #[test]
    fn a_file_with_the_retired_newest_button_look_opens_and_its_next_save_drops_it() {
        for (look, saved) in [
            (
                "pill",
                r#"{"theme":"warm","accent":"violet","newest_button":"pill"}"#,
            ),
            (
                "arrow",
                r#"{"theme":"warm","accent":"violet","newest_button":"arrow"}"#,
            ),
        ] {
            let dir = SettingsFolder::new(&format!("retired-{look}"));
            let file = dir.path().join(FILE);
            std::fs::write(&file, saved).unwrap();
            let mut app = App::with_config(Options::default(), Some(dir.path()), false);
            assert_eq!(app.appearance.theme, ThemeChoice::Warm, "{look}");
            assert_eq!(app.palette.accent, Accent::Violet, "{look}");
            app.pick_accent(Accent::Blue);
            assert_eq!(
                std::fs::read_to_string(&file).unwrap(),
                r#"{"theme":"warm","accent":"blue","icon":"automatic"}"#,
                "{look}"
            );
        }
    }
}
