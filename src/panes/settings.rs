//! Settings: the selected page, the edits it holds and their review.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use alfonso_core::panes::settings::depth::Depth;
use alfonso_core::panes::settings::editing::{self, DraftForms};
use alfonso_core::panes::settings::navigation::{Anchor, RoutingPlace, Tab};
use alfonso_core::panes::settings::routing_page::save::TakesEffect;
use alfonso_core::panes::settings::setup::{FeatureFold, GroupSwitch};
use alfonso_core::panes::settings::{self as rules, Page, search, setup as features};
use alfonso_core::wire::settings::{DraftKey, Level};
use rune::{El, Key, KeyEvent, Mods, Tx};

use super::{Drawn, flows::line, room};
use crate::palette::Palette;
use crate::source::settings_reads::{Demand, Driver, WindowDemand};
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::REGULAR;
use crate::views::Component;

pub(crate) mod about_page;
pub(crate) mod account_pick;
mod app_icon;
mod appearance;
mod approval_page;
pub(crate) mod approval_review;
mod autonomy;
mod browser;
mod check;
pub(crate) mod computer_permissions;
mod editor;
mod fields;
pub(crate) mod file_change;
mod input;
pub(crate) mod licenses_page;
mod models;
mod nav;
mod pages;
pub(crate) mod places;
pub(crate) mod plan_parts;
pub(crate) mod programs;
pub(crate) mod protection;
pub(crate) mod review;
mod routing;
mod routing_page;
pub(crate) use routing_page::{add_to_order, order_joins, task_name};
mod safety_page;
mod sample;
mod scenes;
pub(crate) use scenes::fleet::context_card_schema;
mod scope_picker;
mod search_page;
mod setup_page;
pub(crate) mod sheet;
mod spending;
mod toolbar;
pub(crate) mod updates_page;
use crate::ui::scale::{
    S10, S12, S16, S24, SETTINGS_COLUMN_WIDTH, SETTINGS_FOLD_WIDTH, SETTINGS_LIST_WIDTH,
};
pub(crate) use browser::poll as browser_poll;
pub(crate) use check::poll as check_poll;
pub(crate) use editor::frame as box_frame;
pub(crate) use fields::{draw_reset_card, dropdown};
pub(crate) use licenses_page::poll as licenses_poll;
pub(crate) use models::{Opened as ModelChoice, draw as draw_model_choice};
pub(crate) use nav::{refresh_menus, updates_glyph};
use pages::heading;
pub(crate) use routing_page::scenes::SCENES as ROUTING_PAGE_SCENES;
#[cfg(test)]
pub(crate) use setup_page::{FINISH as SETUP_FINISH, button_key as setup_button_key};
pub(crate) use updates_page::Source as UpdatesSource;
// Budgets in Analytics shows the spending limits, from these inputs.
#[cfg(test)]
pub(crate) use spending::scenes::plan as spending_plan;
pub(crate) use spending::scenes::{Picture as SpendingPicture, scene as spending_scene};
pub(crate) use spending::{open_card, with_inputs as with_spending_inputs};
#[cfg(test)]
tests_in! { settings: mod tests; }

/// Settings scenes for comparing pages and their reviews.
pub(crate) enum Scene {
    Appearance,
    /// Settings' own Setup page.
    #[cfg(any(feature = "tooling", test))]
    Setup,
    ManyFields,
    Refused,
    /// The page of a project whose settings file waits for approval.
    ProjectWaits,
    Ungated,
    NoLink,
    Long,
    Changed,
    Invalid,
    Review,
    ReviewRefused,
    ReviewWaiting,
    ReviewFailed,
    ReviewLong,
}

pub(crate) use approval_page::invites as invites_to_protect;
pub(crate) use scenes::Aft;
pub(crate) use scenes::appearance_among_modules as appearance_scene;
#[cfg(test)]
pub(crate) use scenes::file_change::fonsos_plan as fonsos_change_plan;
pub(crate) use scenes::file_change::install_change as waiting_change_scene;
pub(crate) use scenes::file_change::install_fonsos_change as fonsos_change_scene;
#[cfg(test)]
pub(crate) use scenes::file_change::plan as waiting_change_plan;
#[cfg(test)]
pub(crate) use scenes::licenses::large_licenses;
pub(crate) use scenes::protection_offer_scene;
#[cfg(test)]
pub(crate) use scenes::rework::{State as ReworkState, pictures as rework_pictures};
#[cfg(any(feature = "tooling", test))]
pub(crate) use scenes::updates::live as live_updates_scene;
#[cfg(any(feature = "tooling", test))]
pub(crate) fn leftover_updates_scene(s: &mut App) {
    scenes::updates::as_reported(s, scenes::updates::still_to_do);
}
pub(crate) use scenes::{
    APP_ICON_SCENES, APPROVAL_SCENES, BROWSER_SCENES, CAPY_SCENES, INPUT_SCENES, LICENSES_SCENES,
    MODEL_KINDS_SCENES, SAFETY_SCENES, STORY_SCENES, UPDATE_ALL_SCENES, UPDATES_SCENES,
};

/// The Updates page as the app shows it while Alfonso 0.1.1 waits.
pub(crate) fn restart_page(s: &mut App) {
    scenes::updates::as_reported(s, scenes::updates::restart);
}

/// The same page where a restart wouldn't put 0.1.1 in place.
pub(crate) fn by_hand_page(s: &mut App) {
    scenes::updates::as_reported(s, scenes::updates::by_hand);
}

/// The same page after 0.1.1 couldn't be put in place.
pub(crate) fn failed_update_page(s: &mut App) {
    scenes::updates::as_reported(s, scenes::updates::failed);
}

/// Opens one of the AFT page's pictures without asking Subconscious for anything.
pub(crate) fn aft_scene(s: &mut App, picture: Aft) {
    scenes::aft(s, picture);
}

/// Opens a Settings scene without asking Subconscious for anything.
pub(crate) fn scene(s: &mut App, scene: Scene) {
    match scene {
        Scene::Appearance => sample::setup(s, Page::Appearance),
        #[cfg(any(feature = "tooling", test))]
        Scene::Setup => sample::setup(s, Page::Setup),
        Scene::ManyFields => sample::setup(s, Page::Module("aft".into())),
        Scene::Refused => sample::refused(s),
        Scene::ProjectWaits => scenes::file_change::project_waits(s, true),
        Scene::Ungated => sample::setup(s, Page::Module(rules::MAGIC_CONTEXT.into())),
        Scene::NoLink => s.show_view_keyed(crate::views::SETTINGS_PLACE),
        Scene::Long => sample::long(s),
        Scene::Changed
        | Scene::Invalid
        | Scene::Review
        | Scene::ReviewRefused
        | Scene::ReviewWaiting
        | Scene::ReviewFailed
        | Scene::ReviewLong => sample::editing(s, scene),
    }
}

/// The room under a page's last row, and under the list's last page.
const END: f32 = 24.;

/// The Settings place's shared part: how far pages go, the person's
/// unapproved edits and the menus and forms under way. The page, level and
/// search each window shows are each window's own ([`Views`]), and each
/// window records, as it draws, which modules and levels need fresh data.
pub struct State {
    pub(crate) theme_focused: bool,
    /// Whether a tile of the App icon row holds the keyboard.
    pub(crate) icon_focused: bool,
    /// Whether the Appearance page has the App icon row, as this system's
    /// Settings offers it or not. Sample screens can show the row on any
    /// system.
    pub(crate) icon_offered: bool,
    /// Whether the Input section writes its keys as macOS does (⌘Return,
    /// ⌥Return) rather than as Windows and Linux do (Ctrl+Enter,
    /// Alt+Enter). Sample screens can show either convention on any system.
    pub(crate) input_mac: bool,
    key_menu: Option<nav::KeyMenu>,
    reset_hover: Option<fields::ResetTarget>,
    reset_focus: Option<fields::ResetTarget>,
    /// The row whose control holds the keyboard, so the mark beside it
    /// that says where its value comes from shows its words at once.
    source_focus: Option<fields::ResetTarget>,
    /// For a scene: the setting, or the App icon tile by its color's id,
    /// whose control takes the keyboard once its row is laid out, as if the
    /// person had tabbed to it.
    scene_focus: Option<String>,
    /// Each folding feature's fold on the shown module, by the feature's id.
    feature_folds: BTreeMap<String, FeatureFold>,
    /// The feature turned on just now, whose card says so.
    feature_turned_on: Option<String>,
    form: RefCell<Option<pages::Form>>,
    editors: editor::Editors,
    /// How far pages go once the person moves the switch; none follows
    /// their technical level.
    depth: Option<Depth>,
    /// Whether the saved choice of how far pages go has been read.
    depth_read: bool,
    /// Every editor and rules dialog open on Budgets' draft of the spending
    /// limits, in any window, and which periods each row's change holds.
    pub(crate) budgets: alfonso_core::panes::spending::editors::Editors<
        alfonso_core::panes::settings::review::Owner,
    >,
    /// The budget plan bound to the review dialog. Closing the dialog
    /// before Apply cancels the plan but keeps the draft for editing.
    pub(crate) budget_review: Option<alfonso_core::panes::settings::review::PlanId>,
    /// What each window's review of a module draft shows, while that
    /// window holds the dialog. A dialog that goes, however it goes, gives
    /// back the unsent review or the comparison it showed, and the draft
    /// stays.
    pub(crate) review_dialogs: Vec<crate::dialog::settings_review::Shows>,
    /// Every Add sheet open in any window, by its opening, so the watch
    /// each one keeps on its draft is let go once no window holds it
    /// ([`sheet::reconcile`]).
    pub(crate) sheets: Vec<editing::latch::SheetId>,
    /// What was last announced of a save of AI Model Routing's own page,
    /// while its bar says so: when the saved settings take effect.
    routing_saved: Option<TakesEffect>,
    /// Every such announcement and the window it was made in, for tests.
    #[cfg(test)]
    routing_spoken: Vec<(WindowId, String)>,
    /// The open-source projects inside the app and their license texts,
    /// read once, the first time a window shows the page that lists them.
    pub(crate) licenses: licenses_page::Held,
}

impl Default for State {
    fn default() -> Self {
        Self {
            theme_focused: false,
            icon_focused: false,
            icon_offered: rules::app_icon::offered(),
            input_mac: cfg!(target_os = "macos"),
            key_menu: None,
            reset_hover: None,
            reset_focus: None,
            source_focus: None,
            scene_focus: None,
            feature_folds: BTreeMap::new(),
            feature_turned_on: None,
            form: RefCell::new(None),
            editors: Default::default(),
            depth: None,
            depth_read: false,
            budgets: Default::default(),
            budget_review: None,
            review_dialogs: Vec::new(),
            sheets: Vec::new(),
            routing_saved: None,
            #[cfg(test)]
            routing_spoken: Vec::new(),
            licenses: licenses_page::Held::default(),
        }
    }
}

/// The Settings place as one window shows it: its page and level, its
/// search, the project it was opened from, the row it is at and the map
/// entries it opened. As it draws, the window records which modules and
/// levels need fresh data. Kept in the window's `PaneViews`, so moving
/// through Settings in one window leaves another where it was.
pub struct Views {
    pub(crate) page: Page,
    /// Whether `page` was restored from the window's saved record and still
    /// waits for the service's answer to say whether that page is listed.
    /// A press on another page clears it, and the saved page never comes
    /// back over that press.
    pub(crate) restoring_page: bool,
    level: Level,
    opened_from: Option<(String, String)>,
    /// The row's position when it was picked. After a refresh, `anchor`
    /// identifies it even when the new list puts it at a different position.
    picked: Option<usize>,
    /// The row the window is at, by identity: the row picked, or the
    /// setting whose control the person last used to go deeper. A module's
    /// page and a search mark it and move and reach from it among the rows
    /// as they are now, and it comes back with the window's place in its
    /// history.
    anchor: Option<Anchor>,
    /// The setting a search led to, which its page shows whatever the
    /// switch shows until the window leaves that page. The switch stays.
    reveal: Option<Anchor>,
    open_entries: BTreeSet<(DraftKey, String)>,
    /// The setting for a model whose id the person chose to type, which has
    /// a text box in place of the way to the model dialog while the keyboard
    /// is in it.
    typed_model: Option<(DraftKey, String)>,
    /// What this window's search box holds; a page of matches shows while
    /// it holds words.
    search: String,
    /// Two windows can search different scopes. Drawing one must not evict
    /// the other's index and make it walk the whole catalog again.
    search_cache: RefCell<Option<search_page::Cache>>,
    /// The setting, by its pointer, whose row another place asked Settings
    /// to open at: picked once the page's rows include it.
    pending: Option<String>,
    /// The module and level this window last drew a page of.
    drawn: RefCell<Option<DraftKey>>,
    /// Counts this window's moves to another Settings page or scope, never
    /// a redraw or a fresh read: a control drawn on one visit acts on no
    /// later one ([`rules::review::PageDisplay`]).
    visit: u64,
    picker_problems: BTreeMap<(u64, DraftKey, String), &'static str>,
    /// The modules whose settings at the window's scope its search needs
    /// read, recorded as the search draws.
    searched: RefCell<Vec<DraftKey>>,
    key_row: RefCell<Option<(DraftKey, String)>>,
    seen_keys: RefCell<BTreeSet<(DraftKey, String)>>,
    /// The scope picker's choices as this window's open picker last
    /// showed them, so a newer registry read replaces them only when they
    /// differ. None while the window's scope picker is closed.
    scope_rows: Option<Vec<rules::scope::Choice>>,
    /// The search's match whose button opened the scope picker, while it
    /// is open: only the scopes that can change it can be picked.
    choosing: Option<scope_picker::Choosing>,
    /// Check a task as this window shows it: its task and levels, and the
    /// visit while the window shows the page.
    check: check::Check,
    /// The Fonso browser line on Browser and Computer Use's page as this
    /// window shows it: the visit while the window shows that page.
    browser: browser::Browser,
    /// The rows this window shows open on the Computer permissions page.
    permissions: computer_permissions::Opened,
    /// Where a pointer holds the knob of the slider of the number Fonsos
    /// go by for unanswered questions, until it lets go.
    level_drag: Option<autonomy::Drag>,
    /// The tab and the task this window is at on AI Model Routing's own
    /// page, and what it keeps of them.
    routing: RoutingPlace,
    routing_page: routing_page::View,
    /// The button this window's review of a changed settings file was opened
    /// from. None where something outside Settings opened it.
    change_opener: Option<String>,
    /// The Fonsos, by their place in that review, whose whole reason shows.
    whole_reasons: BTreeSet<usize>,
    program_review: file_change::ProgramSight,
    shown_program_values: BTreeSet<(u64, usize, usize, usize, bool)>,
}

impl Default for Views {
    fn default() -> Self {
        Self {
            page: Page::Appearance,
            restoring_page: false,
            level: Level::User,
            opened_from: None,
            picked: None,
            anchor: None,
            reveal: None,
            open_entries: BTreeSet::new(),
            typed_model: None,
            search: String::new(),
            search_cache: RefCell::new(None),
            pending: None,
            drawn: RefCell::new(None),
            visit: 0,
            picker_problems: BTreeMap::new(),
            searched: RefCell::new(Vec::new()),
            key_row: RefCell::new(None),
            seen_keys: RefCell::new(BTreeSet::new()),
            scope_rows: None,
            choosing: None,
            check: check::Check::default(),
            browser: browser::Browser::default(),
            permissions: Default::default(),
            level_drag: None,
            routing: RoutingPlace::default(),
            routing_page: routing_page::View::default(),
            change_opener: None,
            whole_reasons: BTreeSet::new(),
            program_review: Default::default(),
            shown_program_values: BTreeSet::new(),
        }
    }
}

#[cfg(test)]
impl Views {
    /// The row picked, for tests of whose pick a key moved.
    pub(crate) fn picked_row(&self) -> Option<usize> {
        self.picked
    }
}

impl Views {
    /// The tab of AI Model Routing's own page this window is on.
    pub(crate) fn routing_tab(&self) -> Tab {
        self.routing.tab
    }

    /// The page this window last drew that needs reads, if still selected.
    fn record_draw(&self, s: &App, key: Option<DraftKey>) {
        let mut drawn = self.drawn.borrow_mut();
        if *drawn != key {
            *drawn = key;
            *self.key_row.borrow_mut() = None;
            self.seen_keys.borrow_mut().clear();
            s.wake_for_poll();
        }
    }

    /// The modules a search needs read, recorded at draw so the poll asks
    /// for their settings.
    fn record_search(&self, s: &App, keys: Vec<DraftKey>) {
        let mut searched = self.searched.borrow_mut();
        if *searched != keys {
            *searched = keys;
            s.wake_for_poll();
        }
    }
}

/// Puts a Settings page from a restored window record into `own` before its
/// window's first draw. A page Settings always lists is final at once; one
/// that exists only once a service has answered stays marked `restoring_page`
/// until [`poll_restored_pages`] confirms it is there or gives way to
/// Appearance. Only the page and, on AI Model Routing's own page, its tab come
/// back: no search, picked row, open entry or unapproved change.
pub(crate) fn restore_saved(own: &mut Views, page: Page, tab: Tab) {
    let waits = !matches!(
        page,
        Page::Appearance | Page::Safety | Page::Setup | Page::Licenses | Page::Spending
    );
    own.routing = routing_page::place_on(&page, tab);
    own.page = page;
    own.restoring_page = waits;
}

/// Drops a pending saved-page restore: what the person just did stands from
/// now on. Writes nothing when no restore is pending.
fn clear_restoring_page(s: &mut App, window: WindowId) {
    crate::shown::Shown::apply(&mut s.windows.get_mut(window).panes.settings, |own| {
        if own.restoring_page {
            own.restoring_page = false;
            true
        } else {
            false
        }
    });
}

/// What is known so far about a saved page's place on reopen.
enum SavedStanding {
    /// The service hasn't answered yet: keep showing the page as it loads.
    Unknown,
    /// The page is there (or is one the Remote Builds rule withholds now, which
    /// [`shown_page`] already shows Appearance in place of without losing the page).
    Present,
    /// It is known the page isn't there: open Appearance & input instead.
    Absent,
}

fn saved_standing(s: &App, page: &Page) -> SavedStanding {
    match page {
        Page::Appearance | Page::Safety | Page::Setup | Page::Licenses => SavedStanding::Present,
        Page::Spending => SavedStanding::Absent,
        // Updates is listed once the app has an updates source (installed at
        // setup on a desktop run). Only a picture run never gets one.
        Page::Updates => {
            if updates_page::listed(s) {
                SavedStanding::Present
            } else if s.run().draws_pictures() {
                SavedStanding::Absent
            } else {
                SavedStanding::Unknown
            }
        }
        Page::Approval => {
            if approval_page::listed(s) {
                SavedStanding::Present
            } else if s.data.settings_approval.page.served_known() {
                SavedStanding::Absent
            } else {
                SavedStanding::Unknown
            }
        }
        Page::ComputerPermissions => {
            // `go_on`'s own rule for opening the page. `opens`/`listed` ignore
            // windows still `restoring_page` so this window doesn't list itself.
            if computer_permissions::opens(s) {
                SavedStanding::Present
            } else if computer_permissions::answered(s) {
                SavedStanding::Absent
            } else {
                SavedStanding::Unknown
            }
        }
        Page::Module(id) | Page::Values(id, _) | Page::Check(id) => {
            if rules::module_list(&s.data.settings).is_err() {
                SavedStanding::Unknown
            } else if rules::module_row(&s.data.settings, id).is_some() {
                SavedStanding::Present
            } else {
                SavedStanding::Absent
            }
        }
        Page::License { name, version } => match licenses_page::saved_project(s, name, version) {
            None => SavedStanding::Unknown,
            Some(true) => SavedStanding::Present,
            Some(false) => SavedStanding::Absent,
        },
    }
}

/// Confirms each window's restored Settings page once its service answers
/// (or lets go of it then, on Appearance & input). Until then `page` already
/// holds the saved page, so the window shows that page's loading state and
/// moves straight into it with no step through Appearance and no history
/// entry for Appearance. Runs in the poll, never in a draw.
pub(crate) fn poll_restored_pages(s: &mut App) -> bool {
    let mut changed = false;
    for window in s.windows.ids() {
        if !views(s, window).restoring_page || !shows_settings(s, window) {
            continue;
        }
        let page = views(s, window).page.clone();
        match saved_standing(s, &page) {
            SavedStanding::Unknown => {}
            SavedStanding::Present => {
                clear_restoring_page(s, window);
                changed = true;
            }
            SavedStanding::Absent => {
                clear_restoring_page(s, window);
                show_page(s, window, Page::Appearance, Tab::default());
                // Note Appearance as where the window is without recording a
                // step back to the page that isn't there.
                let here = s.place_of(window);
                crate::shown::Shown::apply(&mut s.windows.get_mut(window).pages, |pages| {
                    pages.history.arrived(here);
                    true
                });
                changed = true;
            }
        }
    }
    changed
}

/// What window `which` shows of Settings.
fn views(s: &App, which: impl Which) -> &Views {
    &s.windows.get(which).panes.settings
}

fn views_mut(s: &mut App, which: impl Which) -> &mut Views {
    &mut s.windows.get_mut(which).panes.settings
}

/// What the last clear Remote Builds answer lets Settings show. Reading
/// it again never removes the rows and is not permission to send changes.
pub(crate) fn visibility(s: &App) -> rules::Visibility {
    rules::Visibility::new(s.data.remote_builds.shows())
}

/// Whether the Remote Builds rule, and nothing else, keeps `page` from
/// showing now: a positive answer would show it. A page with nothing to
/// show for another reason keeps saying so on its own.
fn withheld(s: &App, page: &Page) -> bool {
    let state = &s.data.settings;
    !visibility(s).page_allowed(state, page)
        && rules::Visibility::new(true).page_allowed(state, page)
}

/// The page window `which` draws and acts on: its own page, or Appearance
/// in place of a page the Remote Builds rule withholds now, as Appearance
/// also stands in for the Spending link. The window keeps its own page, so
/// that page comes back with the next positive answer, and no window moves.
pub(crate) fn shown_page(s: &App, which: impl Which) -> &Page {
    static APPEARANCE: Page = Page::Appearance;
    let page = &views(s, which).page;
    if withheld(s, page) { &APPEARANCE } else { page }
}

/// Whether what Settings shows of `module` depends on Remote Builds: the
/// modules whose pages or rows the rule hides without a positive answer.
pub(super) fn affected(module: &str) -> bool {
    !rules::Visibility::default().cache_key(module)
}

/// Strict proof a review control is drawn with, for the press to recheck.
pub(super) fn drawn_proof(s: &App, module: &str) -> Option<u64> {
    if affected(module) {
        s.data.remote_builds.proof_revision()
    } else {
        None
    }
}

/// The Remote Builds answer at a press on `module`'s draft, after checking
/// the wall clock. A press drawn with another answer, even one lost and
/// then given again, finds a different one here.
fn pressed_proof(s: &mut App, module: &str) -> Option<u64> {
    if affected(module) {
        Driver::remote_builds_proof_for_press(s)
    } else {
        None
    }
}

/// The account a navigation or draft control was drawn for. A reread is not
/// a different account; a control from another account still does nothing.
pub(super) fn drawn_account(s: &App, module: &str) -> Option<u64> {
    if affected(module) {
        s.data.remote_builds.account_revision()
    } else {
        None
    }
}

/// Whether the Remote Builds rule can hide the setting at `path` in
/// `module`, or an edit there would change part of what it hides.
fn hideable(module: &str, path: &str) -> bool {
    !rules::Visibility::default().edit_allowed(module, path)
}

/// Whether turning `feature` on or off in `module` can change a setting
/// the Remote Builds rule can hide: its own group, or any value it
/// recommends. Its switch then acts only with the answer it was drawn
/// with, as such a setting's own control does ([`press_context`]); any
/// other feature's switch is bound to no answer.
fn feature_hideable(module: &str, feature: &features::GroupFeature) -> bool {
    hideable(module, &feature.id)
        || feature
            .setup
            .recommended
            .keys()
            .any(|path| hideable(module, path))
}

/// What a control on `path` in `key`'s draft is drawn in
/// ([`editing::EditContext`]), which its press, a pick from a menu it
/// opened, an Add form or an editor it opened must find again: the
/// review's round and, for a setting the Remote Builds rule can hide, the
/// account the control was drawn for. A reread keeps the draft editable;
/// an editor that was drawn for another account does nothing.
fn press_context(s: &App, key: &DraftKey, path: &str) -> editing::EditContext {
    let round = Driver::level_review(&s.data).round(key);
    if !hideable(&key.module_id, path) {
        return round.into();
    }
    editing::EditContext::bound(round, s.data.remote_builds.account_revision())
}

/// The key of an element around a control drawn with the Remote Builds
/// answer held now, when `pinned`. Rune hands a pointer's release to
/// whatever handler stands where the press began, so a press begun with
/// one answer would otherwise act with the one drawn after it. The element
/// takes a new key whenever the answer changes, and a press begun before
/// that finds nothing to release on. The control keeps its own key, which
/// the keyboard's focus follows; [`retire_stale_focus`] reads this key on
/// the focused control's path to let go of the keyboard instead.
fn pin_key(s: &App, pinned: bool, name: &str) -> Option<String> {
    pinned.then(|| {
        format!(
            "{name}{}",
            pin_suffix(s.data.remote_builds.account_revision())
        )
    })
}

fn pinned_review_button(s: &App, pinned: bool, name: &str, control: El) -> El {
    if pinned {
        let key = format!(
            "proof-{name}{}",
            pin_suffix(s.data.remote_builds.proof_revision())
        );
        rune::row().key(key).child(control)
    } else {
        control
    }
}

/// How [`pin_key`] ends a key drawn with the Remote Builds answer `proof`,
/// or with none held.
fn pin_suffix(proof: Option<u64>) -> String {
    match proof {
        Some(proof) => format!("-with-answer-{proof}"),
        None => "-with-no-answer".to_owned(),
    }
}

/// The answer an element keyed by [`pin_key`] was drawn with, read back
/// from one segment of a focused element's path: Some(None) for one drawn
/// with no answer held, and None for any other element.
fn pinned_with(segment: &str) -> Option<Option<u64>> {
    if segment.ends_with(&pin_suffix(None)) {
        return Some(None);
    }
    let (_, proof) = segment.rsplit_once("-with-answer-")?;
    proof.parse().ok().map(Some)
}

/// Each window's poll, after it has taken this frame's Remote Builds
/// answer and before it handles the keys queued for it: while the keyboard
/// is on a control drawn with an answer other than the one held now
/// ([`pin_key`]), the window's Settings pane takes the keyboard. Rune
/// draws the window again before it routes a queued key, and the control
/// keeps its key, so a Return pressed while the window still showed one
/// account's answer would otherwise act for another account the person
/// hasn't seen. A Return on the pane only moves the keyboard to its picked
/// row. A renewal of the same answer, a control no answer binds, and a
/// dialog keep the keyboard where it is.
pub(crate) fn retire_stale_focus(s: &App, tx: &mut Tx) {
    let read = crate::shown::Shown::peek(&s.data.remote_builds);
    let stale = tx.focused_path().is_some_and(|path| {
        path.split('/').any(|segment| {
            let held = if segment.starts_with("proof-") {
                read.proof_revision()
            } else {
                read.account_revision()
            };
            pinned_with(segment).is_some_and(|drawn| drawn != held)
        })
    });
    if let Some(pane) = settings_pane(s, tx.window_key()).filter(|_| stale) {
        crate::ui::focus(tx, crate::holder::pane_key(pane));
    }
}

/// A button pinned to the Remote Builds answer it is drawn with
/// ([`pin_key`]), at its own size.
fn pinned_button(s: &App, pinned: bool, name: &str, control: El) -> El {
    match pin_key(s, pinned, name) {
        Some(key) => rune::row().key(key).child(control),
        None => control,
    }
}

/// A row's controls, or a page of them, pinned to the Remote Builds answer
/// they are drawn with ([`pin_key`]), across the room they are given.
fn pinned_block(s: &App, pinned: bool, name: &str, controls: El) -> El {
    match pin_key(s, pinned, name) {
        Some(key) => rune::col().key(key).w_full().min_w(0.).child(controls),
        None => controls,
    }
}

/// A command chosen earlier must still name a module listed in Settings.
pub(crate) fn command_offers(s: &App, module: &str) -> bool {
    visibility(s).has_settings(&s.data.settings, module)
        && rules::displayed_module(&s.data.settings, &s.data.module_names, module).is_some()
}

/// Whether window `which` shows a Settings pane.
fn shows_settings(s: &App, which: impl Which) -> bool {
    settings_pane(s, which).is_some()
}

/// Whether `window` shows the Setup page, with no search over it.
pub(crate) fn setup_in_sight(s: &App, window: WindowId) -> bool {
    views(s, window).page == Page::Setup && query(s, window).is_none() && shows_settings(s, window)
}

/// The Settings pane window `which` shows, if any.
fn settings_pane(s: &App, which: impl Which) -> Option<u64> {
    s.shown_panes(which)
        .into_iter()
        .find_map(|(pane, part)| (part == Component::Settings).then_some(pane))
}

/// Puts window `window`'s pick back on the row it is at, by identity,
/// after the rows its page shows changed: another depth, another scope or
/// another page, or, while it searches, other matches. A row its page no
/// longer shows leaves nothing picked.
fn repick(s: &mut App, window: WindowId) {
    let Some(anchor) = views(s, window).anchor.clone() else {
        return;
    };
    let picked = if query(s, window).is_some() {
        search_page::position(s, window, &anchor)
    } else if *shown_page(s, window) == Page::Licenses {
        licenses_page::position(s, &anchor)
    } else {
        pages::pick_rows(s, window)
            .iter()
            .position(|row| row.anchor() == anchor)
    };
    if views(s, window).picked != picked {
        views_mut(s, window).picked = picked;
    }
}

/// How far window `which`'s page goes. Every setting shows on AI Model
/// Routing's pages while it has a page of its own, whatever the switch
/// says; every other page goes as far as the person chose ([`depth`]). What
/// a page draws, what a key picks on it and whether a press still counts
/// there all go by this.
fn page_depth(s: &App, which: impl Which) -> Depth {
    if routing_page::shows_everything(s, which) {
        Depth::Expert
    } else {
        depth(s)
    }
}

/// How far pages go: the person's own choice once they move the switch,
/// else their technical level as Fonsos and Projects' profile gives it.
pub(crate) fn depth(s: &App) -> Depth {
    s.panes.settings.depth.unwrap_or_else(|| {
        Depth::for_person(s.data.profile.was_read().then(|| s.data.profile.level()))
    })
}

/// Moves the switch: every page shows settings up to `depth` from now on,
/// and the choice is kept for the next time the app opens. Each window's
/// pick stays on the setting it was on. The window that moved the switch
/// keeps the line the person was reading where it was on the screen, or,
/// when the new depth leaves that line out, its nearest ancestor still
/// shown ([`rules::depth::kept_line`]). How far pages go is no step in any
/// window's history.
fn pick_depth(s: &mut App, pane: u64, depth: Depth, tx: &mut Tx) {
    if s.panes.settings.depth == Some(depth) {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    let before = pages::page_lines(s, window);
    s.panes.settings.depth = Some(depth);
    s.save_settings_view(depth);
    for window in s.windows.ids() {
        repick(s, window);
    }
    let reveal_pick = move |s: &App, tx: &mut Tx| {
        if let Some(pick) = views(s, window).picked {
            tx.scroll_into_view_in(scroll(pane, "page"), pick_key(pane, pick));
        }
    };
    let Some((list, before)) = before else {
        reveal_pick(s, tx);
        return;
    };
    // The list's layout is still the one drawn before the switch, so the
    // line in sight is read from it and found again among the new lines.
    tx.read_anchor(
        pages::list_key(pane, &list),
        move |s: &mut App, anchor: Option<(String, f32)>, tx: &mut Tx| {
            let after = pages::page_lines(s, window).filter(|(module, _)| *module == list);
            let kept = anchor.zip(after).and_then(|((key, offset), (_, after))| {
                let at = before
                    .iter()
                    .position(|line| pages::line_key(pane, line) == key)?;
                let old: Vec<_> = before.iter().map(pages::FormLine::identity).collect();
                let new: Vec<_> = after.iter().map(pages::FormLine::identity).collect();
                let found = rules::depth::kept_line(&old, at, &new)?;
                Some((pages::line_key(pane, &after[found]), offset))
            });
            match kept {
                Some((key, offset)) => tx.scroll_key_to(key, offset),
                None => reveal_pick(s, tx),
            }
        },
    );
}

/// What window `which`'s search box holds, as a search: none while it holds
/// no words.
fn query(s: &App, which: impl Which) -> Option<String> {
    search::query(&views(s, which).search)
}

/// The module and level whose changes window `which`'s page offers to
/// review: the module of a module's page or a setting's page. None while
/// the window's search shows: a search offers no review or discard, and
/// never stands for a draft. None as well on the tabs of AI Model Routing's
/// own page that have a draft of their own.
fn key_for(s: &App, which: impl Which) -> Option<DraftKey> {
    if query(s, which).is_some() || routing_page::shows_own_draft(s, which) {
        return None;
    }
    let id = shown_page(s, which).module()?;
    rules::module_row(&s.data.settings, id).filter(|row| row.gated)?;
    Some(DraftKey::new(id, views(s, which).level.clone()))
}

/// Whether window `which` shows a page of Settings whose draft holds changes
/// that aren't applied, with the bar that counts them. The tabs of AI Model
/// Routing's own page have a draft and a bar of their own.
pub(crate) fn shows_changes(s: &App, which: impl Which) -> bool {
    if !s.view_of(which).works_alone() {
        return false;
    }
    if routing_page::shows_own_draft(s, which) {
        return s.data.routing_page.draft().holds_change();
    }
    key_for(s, which)
        .and_then(|key| s.data.settings.drafts.get(&key))
        .is_some_and(|draft| !draft.held().is_empty())
}

/// A queued press can run after navigation but before the next poll updates
/// the review slot. Check the current page rather than the last frame.
/// Budgets' draft of the spending limits is the draft of a window showing
/// Budgets, or holding one of its dialogs over whatever it shows now.
pub(crate) fn shows_draft(s: &App, which: impl Which, key: &DraftKey) -> bool {
    if !s.windows.has(which) {
        return false;
    }
    let window = s.windows.id_of(which);
    if crate::panes::analytics::budget_edit::key(s).as_ref() == Some(key) {
        return crate::panes::analytics::budgets::shown_in(s, window)
            || crate::panes::analytics::budget_edit::holds_dialog(s, window);
    }
    s.shown_panes(window)
        .iter()
        .any(|(_, part)| *part == Component::Settings)
        && key_for(s, window).is_some_and(|shown| {
            shown == *key
                // A project's page also shows the person's own settings
                // for that one project and module, never any other user
                // draft.
                || matches!(&shown.level, Level::Project(id)
                    if *key == DraftKey::personal_project(&shown.module_id, id))
        })
}

/// Whether window `which` shows the foot that offers Discard for `key`, a
/// draft of the person's own settings for a project that lost its proof of
/// the project for good: any page of its module names it, since its project
/// may be gone. Only that Discard counts this; nothing else may act on such
/// a draft from another page.
pub(crate) fn shows_stranded(s: &App, which: impl Which, key: &DraftKey) -> bool {
    s.windows.has(which)
        && matches!(
            key.part,
            alfonso_core::wire::settings::DraftPart::PersonalProject(_)
        )
        && s.data
            .settings
            .drafts
            .get(key)
            .is_some_and(editing::Draft::personal_stranded)
        && s.shown_panes(which)
            .iter()
            .any(|(_, part)| *part == Component::Settings)
        && key_for(s, which).is_some_and(|shown| shown.module_id == key.module_id)
}

/// Whether a press in window `which` may change `key`'s draft: the window
/// shows Settings, its page is the module's page or one of its settings'
/// pages at its level ([`shows_draft`]), no other window is reviewing it,
/// and AI Model Routing's own page holds no change of the same settings in
/// its draft. A press left over from a window that has since gone to
/// another place in the app changes nothing.
fn editable(s: &App, which: impl Which, key: &DraftKey) -> bool {
    !Driver::read_only(s, which)
        && shows_draft(s, which, key)
        && !routing_page::locks(s, key)
        && !Driver::level_review(&s.data).locked_for(key, Driver::owner(s, which))
}

/// What every open window shows of Settings, each window's part from its
/// own page and its own draw.
pub(crate) fn demand(s: &App) -> Demand {
    Demand::of(
        s.windows
            .ids()
            .into_iter()
            .map(|window| window_demand(s, window))
            .collect(),
    )
    .with_review_level(
        s.windows
            .ids()
            .into_iter()
            .find_map(|window| super::catalog::review::approval_note::followed(s, window)),
    )
    .with_review_level(
        s.windows
            .ids()
            .into_iter()
            .find_map(|window| super::ask_dialog::card_check_level(s, window)),
    )
    // Sign-ins & keys follows the Credential Vault's `secrets_sync`, and the
    // command list has a row for each module's page, also before Settings was
    // ever opened.
    .with_watch_alone(
        !super::sign_ins::windows_showing(s).is_empty()
            || s.windows
                .ids()
                .into_iter()
                .any(|window| super::commands::is_open(s, window)),
    )
    .with_spend_sign_ins(s.spend_sign_ins_in_sight())
}

fn window_demand(s: &App, window: WindowId) -> WindowDemand {
    let own = views(s, window);
    let searching = query(s, window).is_some();
    let key = key_for(s, window).filter(|key| own.drawn.borrow().as_ref() == Some(key));
    // A module overview can mention an order without showing its account
    // list. Only the open setting on the current Routing page can ask for
    // names. The driver checks the exact order path and its provider.
    let order = match (&own.page, key.as_ref()) {
        (Page::Values(id, path), Some(key)) if *id == key.module_id && routing::page(s, key) => {
            Some(path.as_str())
        }
        _ => None,
    };
    let key_row = own
        .key_row
        .borrow()
        .as_ref()
        .filter(|(row_key, _)| Some(row_key) == key.as_ref())
        .map(|(_, path)| path.clone());
    // A refused project file's notice names the project; one neither the
    // registry read for levels nor the Projects page has named asks for
    // the registry once.
    let unnamed = shown_page(s, window).module().is_some_and(|id| {
        rules::project_refusals(&s.data.settings, id, &|project| project_name(s, project)).unnamed
    });
    let searched = if searching {
        own.searched.borrow().clone()
    } else {
        Vec::new()
    };
    WindowDemand::for_level(
        s,
        window,
        key,
        own.opened_from.as_ref().map(|(id, _)| id.clone()),
        key_row,
        scope_picker::open_in(s, window),
    )
    // The window's model choice reads Routing's models, and asks for their
    // names, only while the window shows the page it was opened on.
    .with_model_offers(models::waiting(s, window))
    .with_model_names(models::named_ids(s, window))
    .with_unnamed_projects(unnamed)
    .with_searched(searched)
    .with_search(searching)
    .with_check(matches!(own.page, Page::Check(_)))
    .with_account_order(order)
    .with_level(crate::dialog::details::questions::followed(s, window))
    // Budgets reads the limits' settings while it is shown, and while one
    // of its dialogs stays open over another tab.
    .with_budgets(
        crate::panes::analytics::budgets::shown_in(s, window)
            || crate::panes::analytics::budget_edit::holds_dialog(s, window),
        crate::panes::analytics::budget_edit::key(s),
    )
}

/// A project's name from the project registry, as the level picker's read
/// or the Projects page holds it.
fn project_name(s: &App, project: &str) -> Option<String> {
    let (levels, _) = Driver::level_registry(&s.data);
    levels
        .and_then(|list| list.project(project))
        .or_else(|| {
            s.data
                .projects
                .registry
                .as_ref()
                .and_then(|list| list.project(project))
        })
        .map(|row| row.name.trim())
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
}

/// Window `which` opens Settings from `project`, at its level, or at the
/// person's own settings when there is none.
pub(crate) fn opening_level(s: &mut App, which: impl Which, project: Option<(String, String)>) {
    let level = project
        .as_ref()
        .map_or(Level::User, |(id, _)| Level::Project(id.clone()));
    if views(s, which).opened_from != project {
        views_mut(s, which).opened_from = project;
    }
    if views(s, which).level != level {
        set_level(s, which, level);
    }
}

/// Forgets what was under way on the page window `which` showed: what its
/// draw recorded, its model choice, and, unless another window shows
/// Settings, the shared editors, menus and folds and the card a setting's
/// reset arrow shows.
/// Leaving a page in one window never changes what another window shows.
fn leave_page(s: &mut App, which: impl Which) {
    let window = s.windows.id_of(which);
    let alone = !s
        .windows
        .ids()
        .into_iter()
        .any(|other| other != window && shows_settings(s, other));
    let state = &mut s.panes.settings;
    if alone {
        state.feature_folds.clear();
        state.feature_turned_on = None;
        state.editors = Default::default();
        state.reset_hover = None;
        state.reset_focus = None;
        state.source_focus = None;
    }
    models::close(s, window);
    let own = views_mut(s, window);
    *own.drawn.get_mut() = None;
    *own.key_row.get_mut() = None;
    own.picker_problems.clear();
}

/// Window `which` shows `level`, at the same row where the page still
/// shows it. A review it began of another level ends at its next poll,
/// which sees the window no longer shows that draft.
fn set_level(s: &mut App, which: impl Which, level: Level) {
    let window = s.windows.id_of(which);
    let own = views_mut(s, window);
    own.level = level;
    own.visit += 1;
    leave_page(s, window);
    // A setting's page this scope can't show becomes its module's page
    // before anything on it can act.
    places::normalize(s, window);
    repick(s, window);
    s.wake_for_poll();
}

/// The person picked `level` in the scope menu: a step in the window's
/// history.
fn select_level(s: &mut App, pane: u64, level: Level, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if views(s, window).level != level {
        places::keep(s, window);
        // A narrower scope shows AI Model Routing's list of settings
        // without tabs, and the window stays at that list on the way back.
        let own = views(s, window);
        let list = routing_page::place_on(&own.page, Tab::Advanced);
        if level == Level::User && own.routing != list {
            views_mut(s, window).routing = list;
        }
        set_level(s, window, level);
        tx.scroll_to_instant(scroll(pane, "page"), 0., 0.);
        if let Some(pick) = views(s, window).picked {
            tx.scroll_into_view_in(scroll(pane, "page"), pick_key(pane, pick));
        }
    }
}

/// Changes `key`'s draft for a press in window `which`, when the window may
/// change it ([`editable`]).
fn change<R>(
    s: &mut App,
    which: impl Which,
    key: &DraftKey,
    update: impl FnOnce(&mut DraftForms<'_>) -> (R, bool),
) -> Option<R> {
    change_if(s, which, key, |_| true, update)
}

/// [`change`], for a press that also needs `allowed` to hold, such as a
/// drawn control's check that what it was drawn over still stands. Edits
/// here only change a draft. The review and Apply check live proof separately.
fn change_if<R>(
    s: &mut App,
    which: impl Which,
    key: &DraftKey,
    allowed: impl FnOnce(&App) -> bool,
    update: impl FnOnce(&mut DraftForms<'_>) -> (R, bool),
) -> Option<R> {
    if !s.windows.has(which) {
        return None;
    }
    if !allowed(s) || !editable(s, which, key) {
        return None;
    }
    let role = routing::role(s, &key.module_id);
    let account = s.data.remote_builds.account_revision();
    let mut result = None;
    let mut changed = false;
    crate::shown::Shown::apply(&mut s.data.settings, |state| {
        // Every Add form open on this draft, in any window, compares what
        // it watches before and after the press.
        state.latching(key, |state| {
            let before = state.drafts.get(key).cloned();
            let Some(mut forms) = state.draft_forms(key) else {
                return false;
            };
            let (value, _) = update(&mut forms);
            result = Some(value);
            if forms.draft().is_empty() {
                state.drafts.remove(key);
            } else if let Some(draft) = state.drafts.get_mut(key) {
                draft.bind_remote_builds(key, account);
            }
            // A press never brings the global pay-per-token fallback into a
            // draft, whichever control or parent object it came through, and
            // never drops a change to it the draft holds back from review: the
            // draft goes back to what it held, and the press did nothing.
            let held = before.as_ref().map_or(&[][..], |draft| draft.held());
            if routing::changes_refused(state, key, role, held) {
                match before.clone() {
                    Some(draft) => state.drafts.insert(key.clone(), draft),
                    None => state.drafts.remove(key),
                };
                result = None;
            }
            changed = before.as_ref() != state.drafts.get(key);
            changed
        })
    });
    if changed {
        Driver::update_level_review(s, |review| review.draft_changed(key));
    }
    result
}

/// Window `which`'s press that holds `action` at `path` in `key`'s draft,
/// on a control drawn just now: window tests press edits this way, through
/// the same checks a drawn control's press meets ([`act`]).
#[cfg(test)]
pub(crate) fn stage(
    s: &mut App,
    which: impl Which,
    key: &DraftKey,
    path: &str,
    action: alfonso_core::wire::settings::EditAction,
) {
    let target = fields::target(s, key, path);
    act_stage(s, which, &target, action);
}

/// Changes the draft of the control drawn as `target`, for a press in
/// window `which`: only while that window may change the draft
/// ([`editable`]), the schema and the draft the control was drawn over are
/// still in force, the setting is still drawn where the window is now
/// ([`drawn_here`]), and a list item it was drawn on still stands where it
/// stood. Otherwise the press does nothing: a menu, a chooser or a press
/// left over from a row, a draft, a scope or a window that has been
/// replaced never reaches the one that replaced it.
pub(crate) fn act<R>(
    s: &mut App,
    which: impl Which,
    target: &editing::Target,
    update: impl FnOnce(&mut DraftForms<'_>) -> R,
) -> Option<R> {
    let drawn = |s: &App| {
        let context = press_context(s, &target.key, &target.path);
        target.holds(&s.data.settings, context) && drawn_here(s, which, target)
    };
    change_if(s, which, &target.key, drawn, |forms| {
        if !target.same_item(forms) {
            return (None, false);
        }
        (Some(update(forms)), true)
    })
    .flatten()
}

/// Whether the setting a control acts on is drawn where window `which` is
/// now: on the page it shows of the control's module, inside an entry
/// that is open there, and shown by the depth switch, the search's reveal,
/// the folds and the shown-when conditions that lay that page out
/// ([`rules::rows::shown_now`]), and not hidden by the Remote Builds rule.
/// A control from a page, an entry or a row the window no longer draws
/// changes nothing; one scrolled out of sight still does.
fn drawn_here(s: &App, which: impl Which, target: &editing::Target) -> bool {
    if !s.windows.has(which) || !visibility(s).edit_allowed(&target.key.module_id, &target.path) {
        return false;
    }
    // The saved list may draw these fields before the account is known. A
    // draft can't start until there's an account to keep those edits with.
    if hideable(&target.key.module_id, &target.path)
        && drawn_account(s, &target.key.module_id).is_none()
    {
        return false;
    }
    let own = views(s, which);
    let page = match shown_page(s, which) {
        Page::Module(id) if *id == target.key.module_id => None,
        Page::Values(id, path) if *id == target.key.module_id => Some(path.as_str()),
        _ => return false,
    };
    let Some(Ok(schema)) = s.data.settings.schemas.get(&target.key.module_id) else {
        return false;
    };
    if !rules::rows::drawn_on(schema, page, &target.path)
        || rules::rows::entry_of(schema, page, &target.path).is_some_and(|entry| {
            !own.open_entries
                .contains(&(target.key.clone(), entry.to_owned()))
        })
    {
        return false;
    }
    let Some(rows) = rules::rows::LevelRows::new(
        &s.data.settings,
        Driver::level_reads(&s.data),
        &target.key,
        &[],
    ) else {
        return false;
    };
    let value_of = |at: &str| rows.value(at);
    let sight = rules::rows::Sight {
        at: page_depth(s, which),
        reveal: own
            .reveal
            .as_ref()
            .filter(|reveal| reveal.module == target.key.module_id)
            .map(|reveal| reveal.path.as_str()),
        value_of: &value_of,
    };
    rules::rows::shown_now(
        schema,
        &target.key.level,
        page,
        &target.path,
        &|section| folded(s, which, section),
        &sight,
    )
}

/// The press of a control drawn as `target` that holds `action` at its
/// path, as [`act`] allows.
pub(crate) fn act_stage(
    s: &mut App,
    which: impl Which,
    target: &editing::Target,
    action: alfonso_core::wire::settings::EditAction,
) -> bool {
    act(s, which, target, |forms| forms.stage(&target.path, action)) == Some(true)
}

/// An Add form's place in a window, and its one Add.
///
/// A form is opened from its control in one window, over the draft and the
/// reads as they are then, and pins all of it ([`add_form::AddBinding`]).
/// Its Add acts only while every pin still holds: the same window, pane,
/// page and connection; the draft's own pins in core
/// ([`editing::latch::Opening`]), which a change to anything it watches
/// latches; a window that may change the draft; the control still drawn on
/// its page; and each setting it changes still offering its Add there.
/// Otherwise the Add stages nothing and the form says
/// [`editing::latch::CHANGED`].
pub(crate) mod add_form {
    use alfonso_core::panes::settings::editing::complete_add::{Add, Place, Refused};
    use alfonso_core::panes::settings::editing::latch;
    use alfonso_core::panes::settings::routing as routing_rules;
    use alfonso_core::wire::settings::Edit;

    use super::*;
    use crate::shown::Shown;

    /// An Add form open in one window.
    #[derive(Clone, Debug, PartialEq)]
    pub(crate) struct AddBinding {
        opening: latch::Opening,
        window: WindowId,
        pane: u64,
        page: Page,
        /// The connection to the daemon the form was opened over, by its
        /// epoch: an Add never crosses to a connection made since.
        connection: Option<u64>,
        /// For the person's own settings for the project the window shows:
        /// the page's authority the form's control was drawn under. Such a
        /// form adds only under it ([`pages::personal`]); one without it
        /// adds nothing.
        press: Option<rules::review::PagePress>,
    }

    impl AddBinding {
        pub(crate) fn opening(&self) -> &latch::Opening {
            &self.opening
        }

        /// The window the form was opened in.
        pub(crate) fn window(&self) -> WindowId {
            self.window
        }

        /// The Settings pane whose control opened the form.
        pub(crate) fn pane(&self) -> u64 {
            self.pane
        }
    }

    /// Why a form's Add did nothing. The draft is as it was after each.
    #[derive(Clone, Debug, PartialEq)]
    pub(crate) enum AddFailure {
        /// The setting changed since the form opened: the form says
        /// [`latch::CHANGED`] and adds no more.
        Stale,
        /// The Add itself was refused, and says why ([`Refused::reason`]).
        Refused(Refused),
    }

    /// Opens an Add form in window `which` at `place`, from the control for
    /// the setting at `control`. None where the window may not change the
    /// draft, the control isn't drawn there, or the place takes no Add now.
    pub(crate) fn open(
        s: &mut App,
        which: impl Which,
        control: &str,
        place: Place<'_>,
    ) -> Option<AddBinding> {
        open_bound(s, which, control, place, None)
    }

    /// Opens an Add form, as [`open`] does, for the person's own settings
    /// for the project window `which` shows, under `press`: the page's
    /// authority the control was drawn under, which names that exact draft.
    pub(crate) fn open_personal(
        s: &mut App,
        which: impl Which,
        control: &str,
        place: Place<'_>,
        press: rules::review::PagePress,
    ) -> Option<AddBinding> {
        open_bound(s, which, control, place, Some(press))
    }

    fn open_bound(
        s: &mut App,
        which: impl Which,
        control: &str,
        place: Place<'_>,
        press: Option<rules::review::PagePress>,
    ) -> Option<AddBinding> {
        if !s.windows.has(which) {
            return None;
        }
        let window = s.windows.id_of(which);
        let key = match &press {
            Some(press) => Some(press.key().clone())
                .filter(|key| personal(key) && shows_draft(s, window, key))?,
            None => key_for(s, window)?,
        };
        let pane = settings_pane(s, window)?;
        let context = press_context(s, &key, control);
        let opening = Shown::quiet(&mut s.data.settings).open_add(context, &key, control, place)?;
        let binding = AddBinding {
            opening,
            window,
            pane,
            page: views(s, window).page.clone(),
            connection: s.data.sign_ins_transport_epoch,
            press,
        };
        if !holds(s, window, &binding) {
            close(s, &binding);
            return None;
        }
        Some(binding)
    }

    /// Whether `key` drafts the person's own settings for a project.
    fn personal(key: &DraftKey) -> bool {
        matches!(
            key.part,
            alfonso_core::wire::settings::DraftPart::PersonalProject(_)
        )
    }

    /// Forgets the form: cancelled, dismissed, added, or its window or page
    /// gone.
    pub(crate) fn close(s: &mut App, binding: &AddBinding) {
        Shown::quiet(&mut s.data.settings).close_add(&binding.opening);
    }

    /// Stages `add` from the form `binding`, pressed in window `which`, and
    /// returns the new item's, key's or row's pointer to reveal; the form
    /// is then closed. Every pin is checked first, after the press's one
    /// look at the Remote Builds answer's deadline ([`change_if`]), so a
    /// refusal after that is the Add's own, never a change under the form.
    pub(crate) fn commit(
        s: &mut App,
        which: impl Which,
        binding: &AddBinding,
        add: Add<'_>,
    ) -> Result<String, AddFailure> {
        if !binding.opening.fits(&add) {
            return Err(AddFailure::Stale);
        }
        let key = binding.opening.key().clone();
        let before = held(s, &key);
        let mut tried = Vec::new();
        if personal(&key) {
            if !holds(s, which, binding) {
                return Err(AddFailure::Stale);
            }
            // Never the project file's way of staging: only under the
            // page's authority the form was opened under.
            let Some(press) = &binding.press else {
                return Err(AddFailure::Stale);
            };
            let display = pages::personal::display(s, binding.window);
            return match Driver::edit_page(s, which, &display, press, |forms| {
                forms.complete_add(add)
            }) {
                Some(Ok(path)) => {
                    close(s, binding);
                    Ok(path)
                }
                Some(Err(why)) => Err(AddFailure::Refused(why)),
                None => Err(AddFailure::Stale),
            };
        }
        let mut pinned = false;
        let pins = |s: &App| {
            pinned = holds(s, which, binding);
            pinned
        };
        let staged = change_if(s, which, &key, pins, |forms| {
            let result = forms.complete_add(add);
            tried = forms.draft().held().to_vec();
            (result, true)
        });
        if !pinned {
            return Err(AddFailure::Stale);
        }
        match staged {
            Some(Ok(path)) => {
                close(s, binding);
                Ok(path)
            }
            Some(Err(why)) => Err(AddFailure::Refused(why)),
            // The pins held, so the window could change the draft: only
            // routing's guard puts a draft back as it was.
            None => Err(AddFailure::Refused(Refused::Declined(routing_reason(
                s, &key, &before, &tried,
            )))),
        }
    }

    fn held(s: &App, key: &DraftKey) -> Vec<Edit> {
        s.data
            .settings
            .drafts
            .get(key)
            .map_or_else(Vec::new, |draft| draft.held().to_vec())
    }

    /// Routing's words for the edit it refused when a press would have
    /// turned `before` into `tried`.
    fn routing_reason(s: &App, key: &DraftKey, before: &[Edit], tried: &[Edit]) -> Option<String> {
        let role = routing::role(s, &key.module_id);
        let layer = s
            .data
            .settings
            .show_pairs
            .get(key)
            .and_then(|pair| key.level.document(&pair.shown));
        tried
            .iter()
            .filter(|edit| !before.contains(edit))
            .chain(before.iter().filter(|edit| !tried.contains(edit)))
            .find_map(|edit| routing_rules::refusal(role, layer, &edit.path, &edit.action))
            .map(str::to_owned)
    }

    /// Whether every pin of the form `binding` still holds for a press in
    /// window `which`. A control scrolled out of sight still counts as
    /// drawn. Reads only, so a form may ask while it draws.
    pub(crate) fn holds(s: &App, which: impl Which, binding: &AddBinding) -> bool {
        if !s.windows.has(which) || s.windows.id_of(which) != binding.window {
            return false;
        }
        let key = binding.opening.key();
        let context = press_context(s, key, &binding.opening.target().path);
        let pinned = settings_pane(s, which) == Some(binding.pane)
            && views(s, which).page == binding.page
            && s.data.sign_ins_transport_epoch == binding.connection
            && s.data.settings.add_holds(&binding.opening, context);
        let offered = |s: &App| {
            binding
                .opening
                .settings()
                .into_iter()
                .all(|path| offers_add(s, which, key, path))
        };
        if personal(key) {
            return pinned
                && !Driver::read_only(s, which)
                && binding.press.as_ref().is_some_and(|press| {
                    pages::personal::add_holds(s, binding.window, &binding.opening, press)
                })
                && offered(s);
        }
        pinned
            && editable(s, which, key)
            && drawn_here(s, which, binding.opening.target())
            && offered(s)
    }

    /// Whether window `which` went elsewhere since the form `binding` was
    /// opened in it: it is gone, shows no Settings pane, or shows another
    /// page, another level or a search.
    pub(crate) fn left(s: &App, which: impl Which, binding: &AddBinding) -> bool {
        !s.windows.has(which)
            || s.windows.id_of(which) != binding.window
            || settings_pane(s, which) != Some(binding.pane)
            || views(s, which).page != binding.page
            || if personal(binding.opening.key()) {
                !shows_draft(s, which, binding.opening.key())
            } else {
                key_for(s, which).as_ref() != Some(binding.opening.key())
            }
    }

    /// Whether the setting at `path` offers its Add in window `which`, by
    /// the same tests its page draws the Add by: a setting the Remote
    /// Builds rule doesn't hide, the level's settings read,
    /// a field this level may set, no review holding the draft elsewhere,
    /// nothing this computer lacks, no routing guard, a value the reply
    /// gave in a form this app reads, and the level above already read.
    fn offers_add(s: &App, which: impl Which, key: &DraftKey, path: &str) -> bool {
        if !visibility(s).edit_allowed(&key.module_id, path) {
            return false;
        }
        let state = &s.data.settings;
        let Some(Ok(schema)) = state.schemas.get(&key.module_id) else {
            return false;
        };
        let Some(field) = editing::allowed_field(schema, &key.level, path) else {
            return false;
        };
        let Some(rows) = rules::rows::LevelRows::new(state, Driver::level_reads(&s.data), key, &[])
        else {
            return false;
        };
        let role = rules::rows::RowRole::Field(rules::forms::Position::Row);
        let line = rows.line(field, path, role, &key.module_id);
        state.show_pairs.contains_key(key)
            && !routing_page::locks(s, key)
            && !Driver::level_review(&s.data).locked_for(key, Driver::owner(s, which))
            && !rows.needs().greyed(path)
            && routing::changeable(s, key, schema, path)
            && line.preview.notice().is_none()
            && line.tag.as_ref().is_none_or(rules::rows::Tag::usable)
    }
}

/// Where a row stands on its card.
#[derive(Clone, Copy)]
struct Edge {
    first: bool,
    last: bool,
}

impl Edge {
    fn at(i: usize, count: usize) -> Self {
        Self {
            first: i == 0,
            last: i + 1 == count,
        }
    }
}

fn scroll(pane: u64, part: &str) -> String {
    format!("settings-{part}-{pane}")
}
fn pick_key(pane: u64, pick: usize) -> String {
    format!("settings-row-{pane}-{pick}")
}
fn nav_key(pane: u64, page: &Page) -> String {
    match page {
        Page::Appearance => format!("settings-nav-{pane}-appearance"),
        Page::Setup => format!("settings-nav-{pane}-setup"),
        Page::ComputerPermissions => format!("settings-nav-{pane}-computer-permissions"),
        Page::Updates => format!("settings-nav-{pane}-updates"),
        Page::Safety => format!("settings-nav-{pane}-safety"),
        Page::Approval => format!("settings-nav-{pane}-approval"),
        Page::Spending => format!("settings-nav-{pane}-spending"),
        Page::Module(id) | Page::Values(id, _) | Page::Check(id) => {
            format!("settings-nav-{pane}-module-{id}")
        }
        Page::Licenses | Page::License { .. } => format!("settings-nav-{pane}-licenses"),
    }
}
fn search_key(pane: u64) -> String {
    format!("settings-search-{pane}")
}

/// Opens a Settings page from its top, with no row picked, in the window
/// the press was made in. A page opened from the list or a row ends the
/// window's search. Another page is a step in the window's history: going
/// back finds the window at the row it left from, which is the setting
/// whose own page opened when the person went deeper.
/// Spending is a link to Budgets, so Back returns to the page or search that opened it.
/// AI Model Routing's own page opens at its first tab.
pub(crate) fn go(s: &mut App, pane: u64, page: Page, tx: &mut Tx) {
    go_on(s, pane, page, Tab::default(), tx);
}

/// [`go`], with AI Model Routing's own page open at `tab`.
fn go_on(s: &mut App, pane: u64, page: Page, tab: Tab, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    // A press from here on wins over any page still waiting from the record.
    clear_restoring_page(s, window);
    if page == Page::Spending {
        open_budgets(s, tx);
        return;
    }
    // Updates is a page only while the app has somewhere to read updates
    // from; a press left over from before it went opens nothing.
    if page == Page::Updates && !own_pages(s).updates {
        return;
    }
    // Nor is there a page of permissions while nothing here needs one.
    if page == Page::ComputerPermissions
        && !computer_permissions::opens(s)
        && !own_pages(s).computer_permissions
    {
        return;
    }
    // Nor of settings protection where the service doesn't keep updates working
    // with it on.
    if page == Page::Approval && !own_pages(s).approval {
        return;
    }
    // Nor does one for a page the Remote Builds rule withholds now.
    if withheld(s, &page) {
        return;
    }
    let page = pages::opened(s, window, page);
    if deeper(s, window, &page)
        && let Page::Values(id, path) = &page
    {
        let anchor = Some(Anchor {
            module: id.clone(),
            path: path.clone(),
        });
        if views(s, window).anchor != anchor {
            views_mut(s, window).anchor = anchor;
        }
    }
    places::keep(s, window);
    if !views(s, window).search.is_empty() {
        views_mut(s, window).search.clear();
        s.panes.settings.editors.forget(&search_key(pane));
    }
    if tab != Tab::Advanced {
        routing_page::reach_kept(s, window, &page);
    }
    if views(s, window).page != page {
        show_page(s, window, page, tab);
        tx.scroll_to_instant(scroll(pane, "page"), 0., 0.);
        tx.scroll_into_view_in(scroll(pane, "nav"), nav_key(pane, &views(s, window).page));
    } else if routing_page::shown(s, window).is_some() {
        routing_page::go_to(s, window, pane, RoutingPlace::on(tab), tx);
    }
    crate::ui::focus(tx, crate::holder::pane_key(pane));
}

/// Whether `page` is one of the setting's own pages that window `window`'s
/// page lists: a page the person goes deeper to.
fn deeper(s: &App, window: WindowId, page: &Page) -> bool {
    let Page::Values(id, path) = page else {
        return false;
    };
    match &views(s, window).page {
        _ if query(s, window).is_some() => false,
        Page::Module(module) => module == id,
        Page::Values(module, from) => module == id && places::inside(from, path),
        _ => false,
    }
}

/// Window `window` shows `page` from its top, at no row, and AI Model
/// Routing's own page at `tab`. A review the window began of the page it
/// left ends at the next poll, which sees the window no longer shows that
/// draft.
fn show_page(s: &mut App, window: WindowId, page: Page, tab: Tab) {
    let module_changed = views(s, window).page.module() != page.module();
    if page == Page::Safety {
        crate::source::settings_safety::enter(s);
    }
    if module_changed {
        leave_page(s, window);
    }
    // A model choice belongs to the page it was opened on; coming back to
    // that page doesn't bring it back.
    models::close(s, window);
    let own = views_mut(s, window);
    routing_page::arrive(own, routing_page::place_on(&page, tab));
    own.page = page;
    own.visit += 1;
    own.typed_model = None;
    own.picker_problems.clear();
    *own.drawn.get_mut() = None;
    // A visit to Check a task ends with the page; coming back begins
    // another.
    check::leave(&mut own.check);
    // So does the browser line's: coming back reads again.
    browser::leave(&mut own.browser);
    own.permissions = Default::default();
    // The row and entries this window had open belonged to the page it
    // has left.
    own.picked = None;
    own.anchor = None;
    own.pending = None;
    own.reveal = None;
    places::normalize(s, window);
    s.wake_for_poll();
}

/// Opens Budgets in Analytics in the window the press was made in, where
/// the spending limits are shown and edited. The Analytics tab is the
/// person's one choice, so every window showing Analytics follows.
pub(crate) fn open_budgets(s: &mut App, tx: &mut Tx) {
    use alfonso_core::analytics::{Shortcut, Tab};
    if s.data.analytics.tab != Tab::Budgets {
        s.data.analytics.apply_shortcut(Shortcut::Tab(Tab::Budgets));
    }
    s.open_view_keyed("Analytics", tx);
}

/// Opens Settings on a named page, as a command from the window does.
pub(crate) fn open(s: &mut App, page: Page, tx: &mut Tx) {
    open_on(s, page, Tab::default(), tx);
}

/// [`open`], with AI Model Routing's own page open at `tab`.
fn open_on(s: &mut App, page: Page, tab: Tab, tx: &mut Tx) {
    if page == Page::Spending {
        open_budgets(s, tx);
        return;
    }
    open_from_current(s, tx);
    if let Some((pane, _)) = s
        .view_of(tx.window_key())
        .root
        .panes()
        .into_iter()
        .find(|(_, part)| *part == Component::Settings)
    {
        go_on(s, pane, page, tab, tx);
    }
}

/// Opens Settings on `page` with the row of the setting at `pointer`
/// picked and scrolled into sight, as another place's link to one setting
/// does. Before the page's settings are read there is no row to pick, so
/// the window keeps the pointer and [`pick_pending`] picks it once the row
/// is there. Opening changes nothing by itself.
pub(crate) fn open_at(s: &mut App, page: Page, pointer: &str, tx: &mut Tx) {
    open_on(s, page.clone(), Tab::Advanced, tx);
    // A page that didn't open, as one the Remote Builds rule withholds,
    // leaves no row to pick on the page the window still shows.
    if s.windows.get(tx.window_key()).panes.settings.page != page {
        return;
    }
    s.windows.get_mut(tx.window_key()).panes.settings.pending = Some(pointer.into());
    pick_pending(s, tx);
}

/// Picks the row [`open_at`] asked for once the page's rows include it.
/// The window lets go of it when it no longer shows Settings, when its
/// module's settings can't be read, or when the setting isn't on the page
/// once the page has rows; another page or a row the person picks first
/// drops it too ([`go`], [`pick_row`]).
pub(crate) fn pick_pending(s: &mut App, tx: &mut Tx) {
    let window = tx.window_key();
    let Some(pointer) = s.windows.get(window).panes.settings.pending.clone() else {
        return;
    };
    let pane = s
        .view_of(window)
        .root
        .panes()
        .into_iter()
        .find(|(_, part)| *part == Component::Settings)
        .map(|(pane, _)| pane);
    let failed = match shown_page(s, window) {
        Page::Module(id) => matches!(s.data.settings.schemas.get(id), Some(Err(_))),
        _ => true,
    };
    let rows = pages::pick_rows(s, window);
    let at = rows.iter().position(|row| row.path() == pointer);
    if let (Some(pane), Some(at)) = (pane, at) {
        pick_row(s, pane, at, tx);
    } else if pane.is_none() || failed || !rows.is_empty() {
        s.windows.get_mut(window).panes.settings.pending = None;
    }
}

pub(crate) fn open_from_current(s: &mut App, tx: &mut Tx) {
    if s.view_of(tx.window_key()).id != crate::views::SETTINGS_PLACE {
        let project = s
            .current_agent(tx.window_key())
            .and_then(|id| s.agent(id))
            .and_then(|agent| Some((agent.project_id.as_ref()?.clone(), agent.project.clone())));
        opening_level(s, tx.window_key(), project);
        s.open_view_keyed(crate::views::SETTINGS_PLACE, tx);
    }
}

pub(crate) fn appearance_tab(s: &App, pane: u64, back: bool, tx: &mut Tx) -> bool {
    *shown_page(s, tx.window_key()) == Page::Appearance
        && query(s, tx.window_key()).is_none()
        && appearance::tab(s, pane, back, tx)
}

/// Handle Return and Escape before the text editor changes or leaves the field.
pub(crate) fn editor_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.windows.get(tx.window_key()).dialog.is_some()
        || ev.mods != Mods::default()
        || !matches!(ev.key, Key::Enter | Key::Escape)
    {
        return false;
    }
    let Some((pane, _)) = s
        .shown_panes(tx.window_key())
        .into_iter()
        .find(|(_, part)| *part == Component::Settings)
    else {
        return false;
    };
    if ev.key == Key::Escape
        && !tx.key_repeat()
        && computer_permissions::in_sight(s, s.windows.id_of(tx.window_key()))
        && crate::permission_card::escape_in_settings(s, s.windows.id_of(tx.window_key()))
    {
        return true;
    }
    let Some(focused) = tx.focused().map(str::to_owned) else {
        return false;
    };
    if focused == search_key(pane) {
        if ev.key == Key::Escape {
            // Escape clears the search and leaves the box, as the x does.
            toolbar::clear_search(s, pane, tx);
            return true;
        }
        // Return goes to the match picked, or the first.
        return search_page::enter(s, pane, tx);
    }
    if ev.key == Key::Escape {
        if let Some(path) = focused.strip_prefix(&format!("settings-json-{pane}-"))
            && let Some(key) = key_for(s, tx.window_key())
        {
            let target = fields::target(s, &key, path);
            editor::close(s, pane, &target, false, tx);
            return true;
        }
        if focused.starts_with(&format!("settings-value-{pane}-")) {
            crate::ui::focus(tx, crate::holder::pane_key(pane));
            return true;
        }
    }
    false
}

pub fn key(s: &mut App, pane: u64, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if toolbar::find_key(s, pane, ev, tx) || page_tab(s, pane, ev, tx) {
        return true;
    }
    // A focused editor or button keeps its own keys; row picks belong to the pane.
    if tx.focused() != Some(crate::holder::pane_key(pane).as_str()) {
        return false;
    }
    if query(s, tx.window_key()).is_some() {
        if ev.mods != Mods::default() {
            return false;
        }
        let key = match ev.key {
            Key::Escape => {
                toolbar::clear_search(s, pane, tx);
                return true;
            }
            Key::Up => rules::Key::Up,
            Key::Down => rules::Key::Down,
            Key::Enter => rules::Key::Enter,
            _ => return false,
        };
        return search_page::key(s, pane, key, tx);
    }
    if ev.mods != Mods::default() {
        return false;
    }
    if matches!(
        shown_page(s, tx.window_key()),
        Page::Licenses | Page::License { .. }
    ) {
        return licenses_page::key(s, pane, &ev.key, tx);
    }
    let key = match ev.key {
        Key::Up => rules::Key::Up,
        Key::Down => rules::Key::Down,
        Key::Left => rules::Key::Left,
        Key::Right => rules::Key::Right,
        Key::Enter => rules::Key::Enter,
        _ => return false,
    };
    if *shown_page(s, tx.window_key()) == Page::Appearance && query(s, tx.window_key()).is_none() {
        let Some(accent) = rules::accent_key(s.palette.accent, key) else {
            return false;
        };
        s.pick_accent(accent);
        tx.color_motion(rune::Spring::NONE);
        crate::ui::focus(tx, crate::holder::pane_key(pane));
        return true;
    }
    // The rows of a module's page in the order it draws them, every section
    // at once; up and down pick one, Return reaches its control. The pick
    // is found among the rows as they are now by the setting it is on, as
    // a refresh can add, move or take out rows under it: a picked row that
    // has gone is no pick, so Return never reaches whatever row took its
    // place.
    let rows = pages::pick_rows(s, tx.window_key());
    let picked = views(s, tx.window_key())
        .anchor
        .as_ref()
        .and_then(|anchor| rows.iter().position(|row| row.anchor() == *anchor));
    if key == rules::Key::Enter
        && let Some(target) = picked.and_then(|i| rows.get(i))
    {
        pages::reach(s, pane, target.clone(), tx);
        return true;
    }
    if !matches!(key, rules::Key::Up | rules::Key::Down | rules::Key::Enter) {
        return false;
    }
    let Some(next) = rules::step_row(picked, key, rows.len()) else {
        return false;
    };
    pick_row(s, pane, next, tx);
    true
}

/// Picks row `pick` of the page, and holds it by identity as the row the
/// window is at. Moving the pick is no step in the window's history.
fn pick_row(s: &mut App, pane: u64, pick: usize, tx: &mut Tx) {
    let anchor = places::anchor_of(s, tx.window_key(), pick);
    let views = &mut s.windows.get_mut(tx.window_key()).panes.settings;
    views.picked = Some(pick);
    views.anchor = anchor;
    views.pending = None;
    tx.scroll_into_view_in(scroll(pane, "page"), pick_key(pane, pick));
}

fn page_tab(s: &mut App, pane: u64, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let mods = ev.mods;
    // Rune also maps Ctrl to the command modifier on Windows and Linux.
    let ctrl = mods.ctrl || (!cfg!(target_os = "macos") && mods.cmd);
    if ev.key != Key::Tab
        || !ctrl
        || mods.alt
        || mods.logo
        || (cfg!(target_os = "macos") && mods.cmd)
    {
        return false;
    }
    // Spending is a link to Budgets in Analytics, not a page to step onto.
    let mut pages = nav_pages(s);
    pages.retain(|row| row.page != Page::Spending);
    let page = rules::step_nav(
        &pages,
        shown_page(s, tx.window_key()),
        if mods.shift { -1 } else { 1 },
    );
    go(s, pane, page, tx);
    true
}

/// Which of Settings' own pages the app can show only at times it shows now:
/// Computer permissions while something here needs one, Updates while the
/// app has somewhere to read updates from, and Settings protection where the
/// service keeps updates working with it on.
pub(crate) fn own_pages(s: &App) -> rules::Listed {
    let saved = Driver::listing_in_file(&s.data);
    rules::Listed {
        computer_permissions: computer_permissions::listed(s)
            || saved.is_some_and(|own| {
                own.computer_permissions && !s.data.permission_setup.listing_answered()
            }),
        updates: updates_page::listed(s) || saved.is_some_and(|own| own.updates),
        approval: approval_page::listed(s)
            || saved
                .is_some_and(|own| own.approval && !s.data.settings_approval.page.served_known()),
    }
}

pub(crate) fn import_listed(s: &App) -> bool {
    crate::dialog::import049::offered(s)
        || Driver::listing_in_file(&s.data)
            .is_some_and(|own| own.import && !matches!(&s.data.import049.scan, Some(Ok(_))))
}

pub(crate) fn list_picture(
    s: &App,
    own: rules::Listed,
    import: bool,
) -> crate::state::saved_files::SettingsList {
    use crate::state::saved_files::{SettingsList, SettingsListModule};

    let modules = nav_pages(s)
        .into_iter()
        .filter_map(|row| {
            let id = row.page.module()?.to_owned();
            let icon = rules::displayed_module(&s.data.settings, &s.data.module_names, &id)
                .and_then(|module| module.icon);
            Some(SettingsListModule {
                id,
                title: row.label,
                icon,
            })
        })
        .collect();
    SettingsList::new(
        modules,
        own,
        import,
        s.data.remote_builds.display_mark().map(str::to_owned),
    )
}

/// Settings' own pages that the command list offers, with their names.
pub(crate) fn own_commands(s: &App) -> Vec<(Page, String)> {
    rules::own_commands(own_pages(s))
}

/// The list of Settings pages down the left, as the list, the folded
/// list's picker and Ctrl+Tab go through it: Settings' own pages, with
/// those that [`own_pages`] says show now, then the modules the Remote
/// Builds rule doesn't hide.
fn nav_pages(s: &App) -> Vec<rules::NavPage> {
    let mut pages =
        visibility(s).form_navigation(&s.data.settings, &s.data.module_names, true, own_pages(s));
    // The page can hold the person's changes after its module has gone.
    if routing_page::stands(s) {
        rules::keep_listed(&mut pages, routing_page::module(), routing_page::title(s));
    }
    pages
}

/// Whether Settings is in sight in some window, on any page.
pub(crate) fn in_sight(s: &App) -> bool {
    s.windows.ids().iter().any(|window| {
        s.shown_panes(*window)
            .iter()
            .any(|(_, part)| *part == Component::Settings)
    })
}

/// Whether the Safety level page is in sight: Settings shows it, with no
/// search over it, in some window.
pub(crate) fn safety_in_sight(s: &App) -> bool {
    s.windows.ids().iter().any(|window| {
        views(s, *window).page == Page::Safety
            && query(s, *window).is_none()
            && s.shown_panes(*window)
                .iter()
                .any(|(_, part)| *part == Component::Settings)
    })
}

/// Local pages already have their answers. A search is its own view and
/// does not start the page it covers opening behind it.
pub(super) fn opening_page(s: &App, window: WindowId) -> Option<Page> {
    let page = pages::page_for(s, window);
    (query(s, window).is_none()
        && matches!(
            page,
            Page::Module(_)
                | Page::Values(..)
                | Page::Setup
                | Page::Safety
                | Page::Licenses
                | Page::License { .. }
        ))
    .then_some(page)
}

pub(super) fn opening_ready(s: &App, window: WindowId, page: &Page) -> bool {
    if s.data.health.link_dropped() {
        return true;
    }
    match page {
        Page::Module(id) | Page::Values(id, _) => pages::module_answered(s, window, id),
        Page::Setup => s.unfinished.opening_answered(),
        Page::Safety => s.data.settings_safety.page.read().is_some(),
        Page::Licenses | Page::License { .. } => s.panes.settings.licenses.answered(),
        _ => true,
    }
}

#[cfg(feature = "test-support")]
pub(crate) fn replay_licenses(s: &mut App, donor: Option<&App>) {
    s.panes.settings.licenses =
        licenses_page::Held::replay(donor.map(|s| &s.panes.settings.licenses));
}

/// How Settings fits pane `pane`: whether the list of pages folds behind
/// a button, as it does while the pane is narrower than the list and a
/// page's column need side by side, and the room a page's words and
/// controls get across. Measured on the pane, never on the window or the
/// screen.
#[derive(Clone, Copy)]
struct Fit {
    folded: bool,
    /// The room on either side of the page's column and the bar's ends.
    side: f32,
    /// Whether the page's column leaves room either side of it unused.
    wide: bool,
    /// The room inside the page's column.
    width: f32,
}

fn fit(pane: u64) -> Fit {
    let pane_width = room(pane).map(|[w, _]| w);
    let folded = pane_width.is_some_and(|w| w < SETTINGS_FOLD_WIDTH);
    let side = if folded { S16 } else { S24 };
    let main = pane_width.map_or(SETTINGS_COLUMN_WIDTH, |w| {
        w - if folded { 0. } else { SETTINGS_LIST_WIDTH }
    });
    Fit {
        folded,
        side,
        wide: main > SETTINGS_COLUMN_WIDTH,
        width: (main.min(SETTINGS_COLUMN_WIDTH) - 2. * side - 2.).max(0.),
    }
}

/// The room around a row's words on its card, across and down. A folded
/// pane's rows keep less.
fn row_room(pane: u64) -> (f32, f32) {
    if fit(pane).folded {
        (S12, S10)
    } else {
        (S16, S12)
    }
}

pub fn pane(s: &InWindow, pane: u64) -> Drawn {
    let fit = fit(pane);
    let body = rune::row()
        .w_full()
        .grow(1.)
        .min_h(0.)
        // The find shortcut reaches the search box from anywhere in
        // Settings, a text box included, which would otherwise keep it.
        .on_key_preview(move |s: &mut App, ev: &KeyEvent, tx: &mut Tx| {
            toolbar::find_key(s, pane, ev, tx)
        })
        .children((!fit.folded).then(|| nav::list(s, pane)))
        .child(pages::column(s, pane, fit));
    Drawn {
        body,
        count: None,
        bare: true,
        trailing: None,
        recessed: false,
        column: None,
    }
}

/// Readies the Settings page for the window's poll: reads the person's
/// saved choice of how far pages go, and whether they declined to protect
/// the settings, once, readies the fold of each
/// folding feature on the module each window shows once its switch has
/// been read, and keeps each window's model choice in step with Routing's
/// answers and with the setting it was opened on. It also says what each
/// window shows of AI Model Routing's own page, before what that page asks
/// for goes out.
pub(crate) fn sync_feature_fold(s: &mut App) {
    models::settle(s);
    routing_page::sync(s);
    if !s.panes.settings.depth_read {
        s.panes.settings.depth_read = true;
        if s.panes.settings.depth.is_none() {
            s.panes.settings.depth = s.saved_settings_view();
        }
        if s.declined_settings_offer() {
            crate::source::settings_approval::declined_before(s);
        }
    }
    // A window's search shows matches, not a module's page with its folds.
    let keys: BTreeSet<DraftKey> = s
        .windows
        .ids()
        .into_iter()
        .filter(|window| query(s, *window).is_none())
        .filter_map(|window| key_for(s, window))
        .collect();
    let state = &s.data.settings;
    let shows = visibility(s);
    let mut ready = Vec::new();
    for key in &keys {
        let Some(Ok(schema)) = state.schemas.get(&key.module_id) else {
            continue;
        };
        // A feature the Remote Builds rule hides gets no fold to show.
        for feature in features::group_features(&schema.fields)
            .filter(|feature| feature.folds && shows.field_allowed(&key.module_id, &feature.id))
        {
            if s.panes.settings.feature_folds.contains_key(&feature.id) {
                continue;
            }
            let switch = feature.switch(state, Driver::level_reads(&s.data), key);
            if matches!(switch, GroupSwitch::Reading | GroupSwitch::None) {
                continue;
            }
            let mut fold = FeatureFold::default();
            fold.enter(&feature, &switch);
            ready.push((feature.id.clone(), fold));
        }
    }
    // Written only when something is new: a write marks every row that
    // reads Settings to be built again.
    if !ready.is_empty() {
        s.panes.settings.feature_folds.extend(ready);
    }
}

/// Whether the section a folding feature belongs to shows only its card on
/// window `which`'s page.
fn folded(s: &App, which: impl Which, section: &str) -> bool {
    let Some(key) = key_for(s, which) else {
        return false;
    };
    let Some(Ok(schema)) = s.data.settings.schemas.get(&key.module_id) else {
        return false;
    };
    features::group_features(&schema.fields)
        .filter(|feature| feature.folds && feature.group == section)
        .any(|feature| {
            s.panes
                .settings
                .feature_folds
                .get(&feature.id)
                .is_some_and(|fold| fold.folded)
        })
}

fn note(why: &str, p: &Palette) -> El {
    note_with(why, p, false)
}

/// A note whose words the person may select and copy when `selectable`.
fn note_with(why: &str, p: &Palette, selectable: bool) -> El {
    rune::col().w_full().min_w(0.).child(
        rune::el()
            .w_full()
            .min_w(0.)
            .padding(S10)
            .radius(8.)
            .fill(p.sheet_2)
            .child(
                line(why, 12., REGULAR, p.ink_3)
                    .w_full()
                    .min_w(0.)
                    .wrap_anywhere()
                    .selectable(selectable),
            ),
    )
}

fn notice(s: &App, pane: u64, why: &str) -> El {
    super::notice(s, pane, Component::Settings, why).body
}

/// One row's piece of the white card its section draws: the card's
/// rounded top on its first row and bottom on its last, with a hairline
/// between rows that stops short of the card's left edge.
fn frame(child: El, edge: Edge, p: &Palette) -> El {
    frame_with_divider(child, edge, p, || {
        rune::row()
            .w_full()
            .pl(S16)
            .child(rune::el().w_full().h(1.).fill(p.rule))
    })
}

/// A card keeps the same edges and clipping when its divider needs to
/// stop short of the buttons at the other end of the row.
fn frame_with_divider(child: El, edge: Edge, p: &Palette, divider: impl FnOnce() -> El) -> El {
    let radius = pages::CARD_RADIUS;
    let corners = [
        if edge.first { radius } else { 0. },
        if edge.first { radius } else { 0. },
        if edge.last { radius } else { 0. },
        if edge.last { radius } else { 0. },
    ];
    rune::col()
        .w_full()
        .min_w(0.)
        .fill(p.raised)
        .border_sides(
            [
                if edge.first { 1. } else { 0. },
                1.,
                if edge.last { 1. } else { 0. },
                1.,
            ],
            p.rule,
        )
        .border_layout()
        .corners(corners)
        // A changed row's wash and bar stay inside the card's rounding.
        .clip_corners(corners)
        .child(child)
        .children((!edge.last).then(divider))
}

/// Window tests of an Add form's pins: what another window, a read or a
/// change of page does to an open form's Add. The forms are opened and
/// pressed through [`add_form`], as the form's own controls do.
#[cfg(test)]
mod latch_tests {
    use std::time::Instant;

    use alfonso_core::gate::Gate;
    use alfonso_core::panes::settings::editing::complete_add::{Add, Place};
    use alfonso_core::wire::Link;
    use alfonso_core::wire::settings::{EditAction, Schema, Show, decode_schema, decode_show};
    use rune::Runtime;
    use serde_json::{Value, json};

    use super::add_form::{self, AddBinding, AddFailure};
    use super::*;
    use crate::screen_tests::{settle, window_of};
    use crate::state::FIRST;

    const MODULE: &str = "add-forms";
    const HOSTS: &str = "/hosts";
    const B: Option<&str> = Some("add-forms-b");

    /// A list shown only while a switch is on, the switch, and an
    /// unrelated text.
    fn schema() -> Schema {
        decode_schema(
            &serde_json::to_vec(&json!({
                "module_id": MODULE, "schema_digest": "add-forms",
                "schema": {"type": "object", "properties": {
                    "enabled": {"type": "boolean", "title": "Enabled"},
                    "hosts": {"type": "array", "title": "Hosts", "items": {"type": "string"},
                        "x-ck-shown-when": {"setting": "/enabled", "equals": true}},
                    "other": {"type": "string", "title": "Other"}
                }}
            }))
            .unwrap(),
        )
        .unwrap()
    }

    /// The person's settings at generation 3, with what this computer
    /// lacks for them.
    fn show(dependencies: Value) -> Show {
        let here = json!({"enabled": true, "hosts": ["a"], "other": "o"});
        decode_show(
            &serde_json::to_vec(&json!({
                "module_id": MODULE, "base_generation": 3, "project_id": null,
                "effective": here, "sources": {}, "stamped": true,
                "layers": [{"layer": "user", "document": here}],
                "dependencies": dependencies
            }))
            .unwrap(),
        )
        .unwrap()
    }

    fn key() -> DraftKey {
        DraftKey::new(MODULE, Level::User)
    }

    /// Window A on the module's page, its settings read.
    fn window() -> Runtime<App> {
        let mut rt = window_of((1728., 1080.));
        rt.update(|s, _| {
            s.settings_reads.calls = Some(Vec::new());
            s.settings_reads.now = Some(Instant::now());
            *s.data.link = Link::Connected {
                modules: 5,
                ready: 5,
            };
            sample::setup(s, Page::Module(MODULE.into()));
            let row = serde_json::from_value(json!({
                "module_id": MODULE, "display_name": "Add forms", "gated": true,
                "status": "adopted"
            }))
            .unwrap();
            let roster = s.data.settings.modules.as_mut().unwrap().as_mut().unwrap();
            roster.modules.push(row);
            sample::install(s, (schema(), show(json!([]))));
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        });
        settle(&mut rt, 3);
        rt
    }

    /// Opens window B on the same page.
    fn open_b(rt: &mut Runtime<App>) {
        rt.update(|s, _| s.open_test_window(B.unwrap()));
        rt.set_window_key(B);
        rt.update(|s, tx| {
            let pane = settings_pane(s, B).expect("B shows Settings");
            go(s, pane, Page::Module(MODULE.into()), tx);
            *s.windows.get_mut(B).gate = Gate::settled(crate::gate::now(s));
        });
        rt.set_window_key(None);
        settle(rt, 3);
    }

    /// A press in window `which` that changes the draft through `update`,
    /// as a drawn control's press does.
    fn press(
        rt: &mut Runtime<App>,
        which: Option<&'static str>,
        update: impl FnOnce(&mut DraftForms<'_>) + 'static,
    ) {
        rt.update(move |s, _| {
            let pressed = change(s, which, &key(), |forms| {
                update(forms);
                ((), true)
            });
            assert!(pressed.is_some(), "the window may change the draft");
        });
    }

    fn open(rt: &mut Runtime<App>) -> AddBinding {
        let mut opened = None;
        rt.update(|s, _| opened = add_form::open(s, FIRST, HOSTS, Place::List(HOSTS)));
        opened.expect("the form opens")
    }

    fn commit(rt: &mut Runtime<App>, form: &AddBinding, value: &str) -> Result<String, AddFailure> {
        let add = Add::Item {
            list: HOSTS,
            value: Some(json!(value)),
        };
        let mut result = None;
        rt.update(|s, _| result = Some(add_form::commit(s, FIRST, form, add)));
        result.unwrap()
    }

    fn draft(rt: &Runtime<App>) -> Option<editing::Draft> {
        rt.state.data.settings.drafts.get(&key()).cloned()
    }

    fn hosts(rt: &Runtime<App>) -> Option<EditAction> {
        draft(rt).and_then(|draft| draft.change_at(HOSTS).cloned())
    }

    #[test]
    fn another_windows_unrelated_undo_keeps_the_add_and_a_watched_undo_ends_it() {
        let mut rt = window();
        open_b(&mut rt);
        press(&mut rt, FIRST, |forms| {
            forms.stage("/other", EditAction::Set(json!("p")));
        });
        let form = open(&mut rt);
        // B takes back the draft's only edit: the draft ends, its round
        // doesn't move, and nothing the form watches changed.
        press(&mut rt, B, |forms| forms.revert("/other"));
        assert_eq!(draft(&rt), None);
        assert_eq!(commit(&mut rt, &form, "b"), Ok("/hosts/1".into()));
        assert_eq!(hosts(&rt), Some(EditAction::Set(json!(["a", "b"]))));
        assert!(
            rt.state.data.settings.add_sheets.is_empty(),
            "an Add closes its form"
        );

        // B takes back the list the form would add to.
        let form = open(&mut rt);
        press(&mut rt, B, |forms| forms.revert(HOSTS));
        assert_eq!(commit(&mut rt, &form, "c"), Err(AddFailure::Stale));
        assert_eq!(draft(&rt), None, "a stale form adds nothing");
        // A stale form stays open, saying so, until the person closes it.
        rt.update(|s, _| add_form::close(s, &form));

        // B changes the list and changes it back before the press.
        let form = open(&mut rt);
        press(&mut rt, B, |forms| {
            forms.stage(HOSTS, EditAction::Set(json!(["a", "x"])));
        });
        press(&mut rt, B, |forms| forms.revert(HOSTS));
        assert_eq!(draft(&rt), None);
        assert_eq!(commit(&mut rt, &form, "c"), Err(AddFailure::Stale));
        assert_eq!(draft(&rt), None);
        rt.update(|s, _| add_form::close(s, &form));
        assert!(rt.state.data.settings.add_sheets.is_empty());
    }

    #[test]
    fn a_hidden_control_ends_the_add_but_one_scrolled_out_of_sight_does_not() {
        let mut rt = window();
        open_b(&mut rt);
        let form = open(&mut rt);
        rt.update(|s, tx| {
            let pane = settings_pane(s, FIRST).unwrap();
            tx.scroll_to_instant(scroll(pane, "page"), 0., 100_000.);
        });
        settle(&mut rt, 3);
        assert_eq!(commit(&mut rt, &form, "b"), Ok("/hosts/1".into()));

        // B turns off the switch the list is shown by: an edit the form
        // doesn't watch, which hides its control.
        let form = open(&mut rt);
        press(&mut rt, B, |forms| {
            forms.stage("/enabled", EditAction::Set(json!(false)));
        });
        let id = form.opening().id();
        assert!(!rt.state.data.settings.add_sheets.stale(id));
        let before = draft(&rt);
        assert_eq!(commit(&mut rt, &form, "c"), Err(AddFailure::Stale));
        assert_eq!(draft(&rt), before, "a hidden control adds nothing");
    }

    #[test]
    fn a_need_this_computer_lacks_ends_the_add_with_no_edit() {
        let mut rt = window();
        let form = open(&mut rt);
        // The same settings read again at the same generation, now saying
        // the list needs a module this computer lacks.
        rt.update(|s, _| {
            let lacks = json!([{"path": HOSTS, "unmet_requires": ["archive/v1"]}]);
            sample::install(s, (schema(), show(lacks)));
        });
        settle(&mut rt, 3);
        let id = form.opening().id();
        assert!(
            !rt.state.data.settings.add_sheets.stale(id),
            "no value the form watches changed"
        );
        assert_eq!(commit(&mut rt, &form, "b"), Err(AddFailure::Stale));
        assert_eq!(draft(&rt), None);
    }
}
