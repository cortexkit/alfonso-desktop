//! The persona editor's dialog: one opening of the editor on one computer,
//! with its title, its tabs and its foot.
//!
//! It opens from the Catalog's persona cards and New persona…
//! (`panes::catalog::personas`), or from any caller through [`open`] with
//! the computer and the control to hand the keyboard back to; closing it
//! changes nothing the caller holds, and tells the caller ([`hand_back`]).
//! Each opening holds its own core [`Opening`], bound to that computer and
//! that connection to it, and the draft of the persona's Overview
//! ([`Draft`]).
//!
//! [`frame`] draws the title, the tabs and the foot; each tab's content is
//! drawn by its own module ([`overview`] here, the others by the editor's
//! area modules). This also holds the smaller dialogs of the editor's steps
//! ([`Step`]) that open over it.

mod frame;
mod overview;
pub(in crate::dialog) use overview::base_words;
pub(crate) mod renewal_scenes;
pub(crate) mod scenes;
mod source;
#[cfg(test)]
tests_in! { persona: mod tests; }

use std::sync::atomic::{AtomicU64, Ordering};

use alfonso_core::panes::catalog::installed_row;
use alfonso_core::panes::persona_authoring::{ComputerId, Opening, OpeningToken};
use alfonso_core::panes::persona_editor::discard::Baseline;
use alfonso_core::panes::persona_editor::draft::{Draft, Field, SourceFacts};
use alfonso_core::panes::persona_editor::lists::{Inputs, Lists, TRY_AGAIN};
use alfonso_core::panes::persona_editor::names;
use alfonso_core::panes::persona_editor::served::InputsRead;
use alfonso_core::panes::persona_editor::{Entry, Origin, Start, Tab, Unread};
use alfonso_core::panes::persona_template::options::Options;
use alfonso_core::panes::persona_template::vocabulary::Served;
use alfonso_core::wire::cloud_catalog::browse::Kind;
use alfonso_core::wire::persona_authoring::Slug;
use rune::{El, Key, KeyEvent, Mods, TextEdit, TextStyle, Tx, col, row, text};

pub(in crate::dialog) use frame::ACTION_KEY;
pub(super) use frame::draw;
#[cfg(test)]
tests_in! { persona: pub(in crate::dialog) use overview::use_key; }

use super::{Dialog, Foot, Frame, Ground, Head, Hint, persona_instructions};
use crate::shown::Shown;
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::SEMIBOLD;
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{BODY as UNREAD_WORDS, S10 as UNREAD_GAP, S24};

/// The editor's width.
pub(crate) const WIDTH: f32 = 746.;
/// The line under a step's title naming what it acts on.
const SUBJECT_SIZE: f32 = 14.;
const SUBJECT_LINE: f32 = 18.;

/// One opening of the editor.
pub struct Opened {
    pub(in crate::dialog) entry: Entry,
    /// The core opening: its reads, writes and previews, bound to this
    /// computer and this connection to it.
    pub(in crate::dialog) opening: Opening,
    tab: Tab,
    /// The name of the computer whose personas it edits, when known.
    pub(in crate::dialog) computer: Option<String>,
    /// The persona's Overview as the person has it now.
    pub(in crate::dialog) draft: Draft,
    pub(in crate::dialog) baseline: Baseline,
    /// The Overview's text fields as typed: title, name and summary.
    edits: Edits,
    /// The persona's tool groups, skills and flows as the person has them
    /// now, drawn and changed by `persona_lists`.
    pub(in crate::dialog) lists: Lists,
    /// The service's names for this computer's tool groups, skills and
    /// flows, and what may be added: empty until the service is read.
    pub(in crate::dialog) inputs: Inputs,
    /// Where the read that fills `inputs` stands, for the persona the
    /// editor is about (`persona_lists::source`).
    pub(in crate::dialog) inputs_read: InputsRead,
    /// The persona's options as the person has them now, and what the
    /// service says of them, drawn and changed by `persona_options`.
    pub(in crate::dialog) options: Options,
    options_open: bool,
    problem: Option<Problem>,
    /// The persona's instructions as the person has them now, drawn and
    /// changed by `persona_instructions`.
    pub(in crate::dialog) instructions: persona_instructions::Instructions,
    /// What the last preview served of the template's inputs for the
    /// template kind it previewed, offered by Insert value, Insert
    /// condition and Template inputs (`persona_insert`). `None` until a
    /// preview has answered.
    pub(in crate::dialog) served: Option<Served>,
    /// Where the read that fills an edit or a copy stands, while it hasn't
    /// (`persona_save::source`).
    pub(in crate::dialog) unread: Option<Unread>,
    /// The control the keyboard goes back to when the editor closes.
    pub(crate) return_focus: String,
}

impl Opened {
    fn revision(&self, field: &str) -> u64 {
        match field {
            "prompt" => self.instructions.rules.revision(),
            "options" => self.options.revision(),
            "capabilities" | "skills" | "flows" => self.lists.revision(),
            _ => self.draft.revision(),
        }
    }

    fn problem(&self) -> Option<&Problem> {
        self.problem
            .as_ref()
            .filter(|problem| self.revision(problem.field) == problem.revision)
    }

    pub(in crate::dialog) fn show_problem(&mut self, tab: Tab, field: &'static str, words: String) {
        self.problem = Some(Problem {
            tab,
            field,
            words,
            revision: self.revision(field),
        });
        self.tab = tab;
    }

    fn changed(&self, tab: Tab) -> bool {
        self.baseline.changed(
            tab,
            &self.draft,
            &self.lists,
            &self.options,
            &self.instructions.rules,
        )
    }

    pub(in crate::dialog) fn duplicate_name(&self, s: &App) -> bool {
        use crate::panes::catalog::personas::HERE;
        let Some(title) = self.draft.text(Field::Title) else {
            return false;
        };
        if self.entry.computer != ComputerId::new(HERE) {
            return false;
        }
        let own = match &self.entry.start {
            Start::Edit { slot, .. } => Some(&slot.slug),
            _ => None,
        };
        let catalog = &s.data.cloud_catalog;
        let installed = catalog.packages.iter().flatten().filter_map(|package| {
            (package.kind == Kind::Persona
                && installed_row(package, catalog.installed.as_ref()).is_some())
            .then_some(package.title.as_deref())
            .flatten()
        });
        let private = self.opening.list().or_else(|| s.data.persona_list.list());
        let titles = private
            .iter()
            .flat_map(|list| list.rows())
            .filter_map(|row| {
                (row.is_latest() && Some(&row.slot().slug) != own).then_some(row.title())
            });
        names::duplicate(title, titles.chain(installed))
    }

    pub(in crate::dialog) fn save_slug(&self) -> Option<Slug> {
        self.draft.save_slug(|slug| {
            self.opening
                .list()
                .is_some_and(|list| list.rows().iter().any(|row| &row.slot().slug == slug))
        })
    }

    /// Whether the person changed the persona and no save of it is on its way.
    /// A read may still fill a copy's source, which is no change of theirs.
    pub(super) fn holds_changes(&self, s: &App) -> bool {
        let owner = &s.data.persona_list.owner;
        let computer = &self.entry.computer;
        let saving = !owner.is_free(computer) && owner.unresolved(computer).is_none();
        let now = (
            &self.draft,
            &self.lists,
            &self.options,
            &self.instructions.rules,
        );
        !saving && self.baseline.differs(now.0, now.1, now.2, now.3)
    }
}

struct Problem {
    tab: Tab,
    field: &'static str,
    words: String,
    revision: u64,
}

fn alert(s: &InWindow, words: &str) -> El {
    text(words.to_owned())
        .font(UNREAD_WORDS)
        .color(s.palette.danger)
        .role("alert")
        .min_w(0.)
        .wrap()
}

pub(in crate::dialog) fn problem_at(s: &InWindow, opened: &Opened, field: &str) -> Option<El> {
    let problem = opened.problem().filter(|problem| problem.field == field)?;
    Some(alert(s, &problem.words))
}

fn field_problem(s: &InWindow, opened: &Opened, field: Field) -> Option<El> {
    match field {
        Field::Title if opened.duplicate_name(s) => Some(alert(s, names::DUPLICATE)),
        Field::Title => problem_at(s, opened, "title"),
        Field::Summary => problem_at(s, opened, "summary"),
        Field::BuildsOn => problem_at(s, opened, "extends"),
    }
}

/// The editors of the Overview's text fields. Each holds what the field
/// shows; the draft hears each change.
pub(crate) struct Edits {
    title: TextEdit,
    summary: TextEdit,
}

impl Edits {
    fn of(draft: &Draft, copy: bool) -> Self {
        let edit = |field| TextEdit::new(draft.text(field).unwrap_or_default());
        let mut title = edit(Field::Title);
        if copy {
            title.set_selection(0, title.text.len());
        }
        Self {
            title,
            summary: edit(Field::Summary),
        }
    }

    fn get(&self, field: Field) -> Option<&TextEdit> {
        match field {
            Field::Title => Some(&self.title),
            Field::Summary => Some(&self.summary),
            Field::BuildsOn => None,
        }
    }

    fn get_mut(&mut self, field: Field) -> Option<&mut TextEdit> {
        match field {
            Field::Title => Some(&mut self.title),
            Field::Summary => Some(&mut self.summary),
            Field::BuildsOn => None,
        }
    }
}

impl Opened {
    #[cfg(test)]
    pub(crate) fn entry(&self) -> &Entry {
        &self.entry
    }

    #[cfg(test)]
    pub(crate) fn tab(&self) -> Tab {
        self.tab
    }

    /// The persona's Overview as the person has it now.
    pub(in crate::dialog) fn draft(&self) -> &Draft {
        &self.draft
    }

    pub(in crate::dialog) fn token(&self) -> OpeningToken {
        self.opening.binding().opening
    }

    /// Brings the Overview's text fields up to the draft, after a read
    /// filled it. A field that already shows the draft's text keeps its
    /// caret.
    pub(in crate::dialog) fn show_draft(&mut self) {
        for field in [Field::Title, Field::Summary] {
            let text = self.draft.text(field).unwrap_or_default();
            if let Some(edit) = self.edits.get_mut(field)
                && edit.text != text
            {
                *edit = TextEdit::new(text);
            }
        }
    }

    /// The same opening on tab `tab`, for a scene.
    pub(crate) fn on(mut self, tab: Tab) -> Self {
        self.tab = tab;
        self
    }

    pub(in crate::dialog) fn open_options(&mut self) {
        self.options_open = true;
    }

    /// The same opening with `words` typed into text field `field`, for a
    /// scene. A field the person can't change keeps what it had.
    pub(crate) fn typed(mut self, field: Field, words: &str) -> Self {
        if self.draft.set_text(field, words)
            && let Some(edit) = self.edits.get_mut(field)
        {
            *edit = TextEdit::new(words);
        }
        self
    }

    /// The same opening building on `base`, for a scene.
    pub(crate) fn building_on(
        mut self,
        base: Option<alfonso_core::wire::persona_authoring::Base>,
    ) -> Self {
        self.draft.set_builds_on(base);
        self
    }

    /// The same opening with an edit's lists and options read from `body`,
    /// and the service's names `inputs`, for a scene or a test.
    pub(crate) fn with_lists(
        mut self,
        body: &alfonso_core::wire::persona_authoring::Body,
        inputs: Inputs,
    ) -> Self {
        self.lists.load(body);
        self.options.load(body);
        self.baseline.load_body(body);
        self.inputs = inputs;
        self
    }

    /// The same opening with an edit's instructions read as `prompt`, for
    /// a scene or a test.
    pub(crate) fn with_instructions(mut self, prompt: &str) -> Self {
        self.instructions.load(prompt);
        self.baseline.load_prompt(prompt);
        self
    }

    /// The same opening with the template's inputs as a preview served
    /// them, for a scene or a test.
    pub(crate) fn with_served(mut self, served: Served) -> Self {
        self.served = Some(served);
        self
    }
}

/// The key of the button that reads again what the persona of opening
/// `token` is made of.
fn read_again_key(token: OpeningToken) -> String {
    format!("persona-editor-{}-read-again", token.0)
}

/// The line that stands for what isn't known yet of the persona `opened`
/// edits or copies: that it is being read, or that it couldn't be, with a
/// button that reads it again.
pub(in crate::dialog) fn unread(s: &InWindow, opened: &Opened) -> Option<El> {
    let unread = opened.unread.as_ref()?;
    let p = &s.palette;
    let (window, token) = (s.id(), opened.token());
    let again = (*unread != Unread::Reading).then(|| {
        crate::ui::pressable(
            action::button(p, TRY_AGAIN, Weight::Plain, Size::Form, true)
                .key(read_again_key(token))
                .tab_index(super::BODY_TAB),
            move |s: &mut App, _: &mut Tx| {
                super::persona_save::source::read_for_editor(s, window, token);
            },
        )
    });
    Some(
        col()
            .key(format!("persona-editor-{}-unread", token.0))
            .w_full()
            .min_w(0.)
            .gap(UNREAD_GAP)
            .child(
                text(unread.words(&opened.entry.start))
                    .font(UNREAD_WORDS)
                    .color(p.ink_3)
                    .role("status")
                    .min_w(0.)
                    .wrap(),
            )
            .children(again.map(|again| row().child(again))),
    )
}

/// The count of openings this run of the app made, so that no two share a
/// token.
static OPENINGS: AtomicU64 = AtomicU64::new(0);

/// A token no other opening of this run of the app has: for an editor, or
/// for a confirmation that writes through a core opening of its own.
pub(in crate::dialog) fn next_token() -> OpeningToken {
    OpeningToken(OPENINGS.fetch_add(1, Ordering::Relaxed) + 1)
}

/// A new opening of `entry`, on the computer named `computer`, handing the
/// keyboard back to `return_focus` when it closes. `source` is what the app
/// knows of a copy's source.
fn opened_from(
    entry: Entry,
    computer: Option<String>,
    return_focus: String,
    source: SourceFacts,
) -> Opened {
    let token = next_token();
    let opening = Opening::new(token, entry.computer.clone(), entry.generation);
    let draft = Draft::new(&entry.start, source);
    let baseline = Baseline::new(&entry.start, &draft);
    let edits = Edits::of(&draft, draft.copied().is_some());
    let lists = Lists::new(&entry.start);
    let options = Options::new(&entry.start);
    let instructions = persona_instructions::Instructions::new(&entry.start);
    let unread = (entry.start != Start::New).then_some(Unread::Reading);
    Opened {
        entry,
        opening,
        tab: Tab::default(),
        computer,
        draft,
        baseline,
        edits,
        lists,
        inputs: Inputs::default(),
        inputs_read: InputsRead::default(),
        options,
        options_open: false,
        problem: None,
        instructions,
        served: None,
        unread,
        return_focus,
    }
}

/// A new opening of `entry` over window `which`, knowing of a copy's
/// source what that window holds.
pub(crate) fn opened_over(
    s: &App,
    which: WindowId,
    entry: Entry,
    computer: Option<String>,
    return_focus: String,
) -> Opened {
    let source = source::facts(s, which, &entry);
    opened_from(entry, computer, return_focus, source)
}

/// Opens the editor on `entry` over window `which`. Whatever was open there
/// goes, except what the caller keeps itself, such as a message not yet
/// sent.
pub(crate) fn open(
    s: &mut App,
    which: impl Which,
    entry: Entry,
    computer: Option<String>,
    return_focus: String,
) {
    let which = s.windows.id_of(which);
    let opened = opened_over(s, which, entry, computer, return_focus);
    let token = opened.token();
    s.open_dialog(which, Dialog::PersonaEditor(Box::new(opened)));
    // What a save rests on: the computer's list, the version edited or
    // copied, and what is installed there.
    super::persona_save::source::read_for_editor(s, which, token);
}

/// Whether `dialog` is an editor some other place than the Catalog opened,
/// which is told once the editor has closed ([`hand_back`]).
fn has_caller(dialog: &Dialog) -> bool {
    matches!(dialog, Dialog::PersonaEditor(opened) if opened.entry.origin == Origin::Caller)
}

/// Whether what closes next in window `which` is an editor its caller hears
/// of.
pub(super) fn hands_back(s: &App, which: impl Which) -> bool {
    Shown::peek(&s.windows.get(which).dialog)
        .as_ref()
        .is_some_and(has_caller)
}

/// The editor a caller opened over window `window` has closed, after its
/// save or without one: the caller has the window back. An editor opened
/// from the Catalog closes with nothing more to do.
pub(super) fn hand_back(s: &mut App, window: WindowId) {
    crate::source::quick_sessions::saves::replace::editor_closed(s, window);
}

/// Whether window `which` holds an editor a caller opened, on top or under a
/// step. What a copy of a Catalog persona rests on, the packages and what is
/// installed, is read while one is open; the Catalog itself, which reads
/// them for the editors it opens, need not be in sight.
pub(crate) fn wants_catalog(s: &App, which: impl Which) -> bool {
    let window = s.windows.get(which);
    let covered = Shown::peek(&window.covered_dialogs);
    Shown::peek(&window.dialog)
        .iter()
        .chain(covered.iter().map(|(dialog, _)| dialog))
        .any(has_caller)
}

/// The editor of opening `token` in window `which`, on top or under a step
/// opened over it: a field's change can still arrive while a step covers
/// the editor. None once that window has closed, as an answer it asked for
/// can come after.
pub(in crate::dialog) fn held_mut(
    s: &mut App,
    which: impl Which,
    token: OpeningToken,
) -> Option<&mut Opened> {
    let window = s.windows.find_mut(which)?;
    let covered = window.covered_dialogs.iter_mut().map(|(dialog, _)| dialog);
    window
        .dialog
        .as_mut()
        .into_iter()
        .chain(covered)
        .find_map(|dialog| match dialog {
            Dialog::PersonaEditor(opened) if opened.token() == token => Some(&mut **opened),
            _ => None,
        })
}

pub(in crate::dialog) fn tab_key(opening: OpeningToken, tab: Tab) -> String {
    format!("persona-editor-{}-tab-{}", opening.0, tab.words())
}

/// Shows tab `tab` of the editor open in window `which`, when it is still
/// opening `token`, the one whose tab was pressed.
pub(in crate::dialog) fn pick_tab(s: &mut App, which: WindowId, token: OpeningToken, tab: Tab) {
    if let Some(Dialog::PersonaEditor(opened)) = &mut *s.windows.get_mut(which).dialog
        && opened.token() == token
        && opened.tab != tab
    {
        opened.tab = tab;
    }
}

/// The editor's keys: with a tab focused, Left and Right move to the tab
/// beside it and show it, as a row of tabs answers.
pub(super) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() || !matches!(ev.key, Key::Left | Key::Right) {
        return false;
    }
    let which = s.windows.id_of(tx.window_key());
    let Some(Dialog::PersonaEditor(opened)) = &*s.windows.get(which).dialog else {
        return false;
    };
    let token = opened.token();
    let on_tab = tx
        .focused()
        .is_some_and(|focused| Tab::ALL.iter().any(|tab| tab_key(token, *tab) == focused));
    if !on_tab {
        return false;
    }
    let next = opened.tab.step(if ev.key == Key::Left { -1 } else { 1 });
    pick_tab(s, which, token, next);
    crate::ui::focus(tx, tab_key(token, next));
    true
}

// --- The editor's steps ----------------------------------------------------------

/// A smaller dialog of the editor, one of its steps (adding tools, an
/// option, a value or a condition, a preview, the review of a save or a
/// deletion, publishing), with its title and width. What each shows is
/// drawn by its own module.
pub(crate) struct Step {
    title: String,
    width: f32,
    /// A line under the title, naming what the step acts on.
    subject: Option<String>,
}

impl Step {
    pub(crate) fn new(title: impl Into<String>, width: f32) -> Self {
        Self {
            title: title.into(),
            width,
            subject: None,
        }
    }
}

/// The frame of `step`, with `key` on its body.
pub(super) fn step_frame(s: &InWindow, step: &Step, key: String) -> Frame {
    let p = &s.palette;
    let hints: [Hint; 0] = [];
    let mut foot = Foot::new(hints);
    foot.cancel = true;
    Frame {
        width: step.width,
        label: step.title.clone(),
        ground: Ground::Flat(p.sheet),
        focus_surface: true,
        scroll: false,
        head: Head::new(s, step.title.clone()),
        body: col()
            .key(key)
            .w_full()
            .min_w(0.)
            .padding(S24)
            .children(step.subject.as_ref().map(|subject| {
                text(subject.clone())
                    .font(TextStyle::new(SUBJECT_SIZE, SEMIBOLD).lh(SUBJECT_LINE))
                    .color(p.ink)
                    .min_w(0.)
                    .wrap_anywhere()
            })),
        foot,
    }
}
