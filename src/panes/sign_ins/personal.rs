//! Signing in with the person's own OAuth app, which Google Workspace and
//! Slack ask for the first time an account signs in: the setup step that
//! says how to make the app at the provider, with a link to the provider's
//! own console, and takes the app's client ID and client secret.
//!
//! Every caller draws the same body ([`body`]) for a form it keeps
//! ([`Form`]), opened under a number from the place's one count of setup
//! forms ([`super::State::open_personal_form`]), and decides what Continue
//! does. Nothing here sends anything: opening the form, typing in it and
//! its link only change what the window shows, or open the provider's page
//! in the browser through the app's one guarded way out.
//!
//! What is typed stays in the form's two fields and leaves them only by
//! [`Form::take`], moved into the erasing text a request takes. The secret
//! is masked as it is typed, and neither value is ever copied, printed,
//! logged or kept anywhere else.

use alfonso_core::sign_ins::state::ReviewRefusal;
use alfonso_core::sign_ins::words::HIDDEN_VALUE;
use alfonso_core::wire::connect::Client;
use alfonso_core::wire::login::Provider;
use alfonso_core::wire::login::create::KeyText;
use rune::{Cursor, El, Key, Mods, Span, TextEdit, TextStyle, Tx, col, row, text, text_input};

use super::add::{field_row, problem};
use crate::icons::EXTERNAL_LINK;
use crate::state::App;
use crate::ui::scale::{BODY, RADIUS_CARD, S4, S6, S12, TEXT};
use crate::ui::{MEDIUM, SEMIBOLD, icon};

/// The vault's provider keys for the two services whose setup this app can
/// explain. They are the vault's own list of providers that take the
/// person's own app (`PERSONAL_PROVIDERS`), which a test holds them to.
const GOOGLE: &str = "google-workspace";
const SLACK: &str = "slack";

pub(crate) const CLIENT_ID: &str = "Client ID";
pub(crate) const CLIENT_SECRET: &str = "Client secret";
/// The line under the two fields.
pub(crate) const NOTE: &str =
    "The vault saves these details for next time only if you sign in successfully.";
/// What Add says, in place of Continue, when Slack is picked: Slack's first
/// sign-in is made from its plugin in Catalog, never from Add.
pub(crate) const SLACK_IN_CATALOG: &str =
    "To sign in to Slack for the first time, open the Slack plugin in Catalog.";

/// What a sign-in with the person's own app says once the vault has opened
/// it: the browser on this computer finishes it.
pub(crate) const BROWSER_STEP: &str =
    "Open the sign-in page in a browser on this computer. Return to Alfonso when you’re done.";

/// What a refused Continue says, for the refusals the person can do
/// something about.
const ALREADY_SAVED: &str =
    "This sign-in is already in the vault. Open it in Sign-ins & keys and choose Sign in again.";
const CANT_CONFIRM: &str = "The vault can’t confirm the available sign-ins. Try again in a moment.";
const OTHER_SIGN_IN: &str = "Finish or cancel the other sign-in first.";
const NOT_ANSWERED: &str =
    "The vault hasn’t answered the previous sign-in request yet. Try again in a moment.";
const NO_LONGER: &str = "This setup is no longer available. Go back and choose a sign-in again.";

/// The words a refused Continue shows under the note, or none for a refusal
/// the person didn't cause and can't act on: the gate's, for a press that
/// wasn't one, says nothing, as every gated control does.
pub(crate) fn refusal_words(refusal: ReviewRefusal) -> Option<&'static str> {
    match refusal {
        ReviewRefusal::Gate(_) => None,
        ReviewRefusal::IdTaken => Some(ALREADY_SAVED),
        ReviewRefusal::Inventory | ReviewRefusal::Catalog => Some(CANT_CONFIRM),
        ReviewRefusal::PanelOpen => Some(OTHER_SIGN_IN),
        ReviewRefusal::StartOutstanding => Some(NOT_ANSWERED),
        _ => Some(NO_LONGER),
    }
}

/// The two services whose setup this app can explain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Setup {
    Google,
    Slack,
}

/// A piece of a step's sentence: plain, the bold the provider's own names
/// for its controls are set in, or an address set as code.
#[derive(Clone, Copy)]
enum Run {
    Plain(&'static str),
    Strong(&'static str),
    Code(&'static str),
}

use Run::{Code, Plain, Strong};

/// Google's page opens with every choice already right, because the link
/// names them. A person who doesn't know that stops there and wonders what
/// to choose, so the first step says to leave them.
const GOOGLE_STEPS: [&[Run]; 3] = [
    &[
        Plain("Google’s page opens with the right choices made: a new project, "),
        Strong("Desktop app"),
        Plain(", and "),
        Strong("Use this client for an AI-powered agent"),
        Plain(". Leave them as they are."),
    ],
    &[
        Plain("Accept Google’s terms and press "),
        Strong("Continue"),
        Plain("."),
    ],
    &[Plain(
        "Copy the two values Google shows and paste them here.",
    )],
];

const SLACK_STEPS: [&[Run]; 3] = [
    &[
        Plain("Create an internal app in your Slack workspace. Under "),
        Strong("Agents"),
        Plain(", turn on "),
        Strong("Slack MCP Server"),
        Plain("."),
    ],
    &[
        Plain("In "),
        Strong("OAuth & Permissions"),
        Plain(", add both redirect URLs and save:\n"),
        Code("http://localhost"),
        Plain(" and "),
        Code("http://127.0.0.1"),
    ],
    &[
        Plain("Copy the two values from "),
        Strong("Basic Information"),
        Plain("."),
    ],
];

impl Setup {
    /// The setup a catalog entry's first sign-in needs: only an entry the
    /// vault marks as signing in with the person's own app, for one of the
    /// two services this app can explain.
    pub(crate) fn of(entry: &Provider) -> Option<Self> {
        if entry.client != Client::Own {
            return None;
        }
        Self::for_provider(&entry.provider)
    }

    /// The setup for the vault's provider key `provider`, if it is one of
    /// the two services this app can explain.
    pub(crate) fn for_provider(provider: &str) -> Option<Self> {
        match provider {
            GOOGLE => Some(Self::Google),
            SLACK => Some(Self::Slack),
            _ => None,
        }
    }

    fn link_words(self) -> &'static str {
        match self {
            Self::Google => "Open Google Cloud setup",
            Self::Slack => "Open Slack app settings",
        }
    }

    /// The provider's page where the app is made.
    pub(crate) fn link(self) -> &'static str {
        match self {
            Self::Google => {
                "https://console.cloud.google.com/auth/overview/personal?apis=ws,wsmcp,tasksmcp&clientType=desktop&isAgent=true"
            }
            Self::Slack => "https://api.slack.com/apps?new_app=1",
        }
    }

    fn steps(self) -> &'static [&'static [Run]; 3] {
        match self {
            Self::Google => &GOOGLE_STEPS,
            Self::Slack => &SLACK_STEPS,
        }
    }

    fn id_placeholder(self) -> &'static str {
        match self {
            Self::Google => "Client ID from Google",
            Self::Slack => "Client ID from Slack",
        }
    }

    fn secret_placeholder(self) -> &'static str {
        match self {
            Self::Google => "Client secret from Google",
            Self::Slack => "Client secret from Slack",
        }
    }
}

/// The form a control was drawn for: the number the form was opened under,
/// and how many times its fields had changed then. A press acts only while
/// both are still the form's, so a press, a held Return or a click released
/// late never acts on another form, or on values the person has since
/// changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Bound {
    pub(crate) opening: u64,
    pub(crate) revision: u64,
}

/// One opening of the setup: the service it is for, the number it was
/// opened under, a count of the changes to its fields, the two fields, and
/// what its last Continue was refused for. It has no way to be copied or
/// printed; dropping it erases what was typed.
pub(crate) struct Form {
    opening: u64,
    revision: u64,
    setup: Setup,
    client_id: TextEdit,
    client_secret: TextEdit,
    problem: Option<&'static str>,
}

impl Form {
    pub(super) fn holds_changes(&self) -> bool {
        [&self.client_id, &self.client_secret]
            .into_iter()
            .any(|edit| !edit.text.trim().is_empty())
    }
}

impl Form {
    /// An empty form for `setup`, under `opening`, a number no other form
    /// had ([`super::State::open_personal_form`]).
    pub(crate) fn new(setup: Setup, opening: u64) -> Self {
        Self {
            opening,
            revision: 0,
            setup,
            client_id: TextEdit::default(),
            client_secret: TextEdit::default().secure(),
            problem: None,
        }
    }

    /// The form as a picture shows it: made-up values typed in both fields,
    /// the secret masked as ever.
    pub(crate) fn sample(setup: Setup, opening: u64, client_id: &str, client_secret: &str) -> Self {
        let mut form = Self::new(setup, opening);
        form.client_id = TextEdit::new(client_id);
        form.client_secret = TextEdit::new(client_secret).secure();
        form
    }

    pub(crate) fn setup(&self) -> Setup {
        self.setup
    }

    pub(crate) fn opening(&self) -> u64 {
        self.opening
    }

    pub(crate) fn bound(&self) -> Bound {
        Bound {
            opening: self.opening,
            revision: self.revision,
        }
    }

    /// Whether the form is still the one, with the same values, that
    /// `bound` was drawn for.
    pub(crate) fn is(&self, bound: Bound) -> bool {
        self.bound() == bound
    }

    /// Whether both values are typed: neither is empty or only spaces.
    pub(crate) fn ready(&self) -> bool {
        !self.client_id.text.trim().is_empty() && !self.client_secret.text.trim().is_empty()
    }

    /// What the last Continue was refused for, as the form says it.
    #[cfg(test)]
    pub(crate) fn problem(&self) -> Option<&'static str> {
        self.problem
    }

    /// Shows what `refusal` means under the note, or nothing for one the
    /// person can't act on.
    pub(crate) fn refused(&mut self, refusal: ReviewRefusal) {
        self.problem = refusal_words(refusal);
    }

    /// A field's text changed: the form counts one more change, even when
    /// the text is back to what it was, and an old refusal goes.
    fn edited(&mut self) {
        self.revision += 1;
        self.problem = None;
    }

    /// Moves both values out of their fields, as the request takes them.
    /// The fields are left empty, and the form counts a change.
    pub(crate) fn take(&mut self) -> (KeyText, KeyText) {
        let values = self.take_values();
        self.revision += 1;
        values
    }

    fn take_values(&mut self) -> (KeyText, KeyText) {
        let id = KeyText::new(std::mem::take(&mut self.client_id.text));
        self.client_id = TextEdit::default();
        let secret = KeyText::new(std::mem::take(&mut self.client_secret.text));
        self.client_secret = TextEdit::default().secure();
        (id, secret)
    }
}

impl Drop for Form {
    fn drop(&mut self) {
        // What was typed leaves memory erased, as a key's text does.
        drop(self.take_values());
    }
}

/// Which of the two fields.
#[derive(Clone, Copy)]
enum Field {
    Id,
    Secret,
}

/// What a caller of [`body`] gives it: the start of its controls' keys,
/// where it keeps its form, and what its Continue does.
pub(crate) struct Owner {
    /// The keys of the body's controls start with this.
    pub(crate) prefix: &'static str,
    /// The caller's form opened under the number given, while it is open.
    pub(crate) form: fn(&mut App, u64) -> Option<&mut Form>,
    /// Continue, for the form as a control showed it.
    pub(crate) submit: fn(&mut App, Bound, &mut Tx),
}

/// The client ID field of the form opened under `opening`. Each opening's
/// fields have keys of their own, so a key typed for one form never lands
/// in the next.
pub(crate) fn client_id_key(prefix: &str, opening: u64) -> String {
    format!("{prefix}-{opening}-client-id")
}

pub(crate) fn client_secret_key(prefix: &str, opening: u64) -> String {
    format!("{prefix}-{opening}-client-secret")
}

pub(crate) fn link_key(prefix: &str) -> String {
    format!("{prefix}-link")
}

/// The setup's body: how to make the app, with the link to the provider's
/// page; the two fields; the line saying what the vault keeps; and what
/// the last Continue was refused for. The caller puts it in its own frame.
pub(crate) fn body(s: &App, form: &Form, owner: &Owner) -> El {
    let p = &s.palette;
    col()
        .key(format!("{}-body", owner.prefix))
        .w_full()
        .min_w(0.)
        .gap(S12)
        .child(guide(s, form, owner))
        .child(field_row(
            s,
            CLIENT_ID,
            field(s, form, owner, Field::Id),
            false,
        ))
        .child(field_row(
            s,
            CLIENT_SECRET,
            field(s, form, owner, Field::Secret),
            false,
        ))
        .child(
            text(NOTE)
                .font(TEXT)
                .color(p.ink_2)
                .w_full()
                .min_w(0.)
                .wrap_anywhere(),
        )
        .children(form.problem.map(|words| problem(s, words)))
}

/// The grey box with the link to the provider's page and the numbered
/// steps.
fn guide(s: &App, form: &Form, owner: &Owner) -> El {
    let p = &s.palette;
    let setup = form.setup;
    let opening = form.opening;
    let find = owner.form;
    let words = setup.link_words();
    let link = row()
        .key(link_key(owner.prefix))
        .role("link")
        .label(words)
        .focusable(true)
        .keyboard_focus_only()
        .center_y()
        .gap(S6)
        .cursor(Cursor::Pointer)
        .child(
            text(words)
                .font(LINK)
                .color(p.link_ink)
                .nowrap()
                .a11y_hidden(),
        )
        .child(icon(&EXTERNAL_LINK, LINK_ICON, p.link_ink).a11y_hidden());
    let link = crate::ui::pressable(link, move |s: &mut App, tx: &mut Tx| {
        open_setup(s, find, opening, setup, tx);
    });
    col()
        .key(format!("{}-guide", owner.prefix))
        .w_full()
        .min_w(0.)
        .padding(S12)
        .gap(GUIDE_GAP)
        .radius(RADIUS_CARD)
        .fill(p.sheet_2)
        .child(row().min_w(0.).child(link))
        .child(
            col().w_full().min_w(0.).gap(STEP_GAP).children(
                setup
                    .steps()
                    .iter()
                    .enumerate()
                    .map(|(at, runs)| step(s, at, runs)),
            ),
        )
}

/// The link's words: the body's size, a little heavier.
const LINK: TextStyle = TextStyle {
    weight: MEDIUM,
    ..BODY
};
const LINK_ICON: f32 = 13.;
/// The room between the link and the steps, and between two steps.
const GUIDE_GAP: f32 = 9.;
const STEP_GAP: f32 = 7.;
/// The column a step's number stands in.
const NUMBER: f32 = 20.;

/// One numbered step, its names of the provider's controls in bold and its
/// addresses as code, each a span of the one wrapping line.
fn step(s: &App, at: usize, runs: &[Run]) -> El {
    let p = &s.palette;
    let mut words = String::new();
    let mut spans = Vec::new();
    for run in runs {
        let start = words.len();
        match run {
            Plain(part) => words.push_str(part),
            Strong(part) => {
                words.push_str(part);
                spans.push(Span::new(start, words.len()).weight(SEMIBOLD));
            }
            Code(part) => {
                words.push_str(part);
                spans.push(Span {
                    mono: true,
                    ..Span::new(start, words.len())
                });
            }
        }
    }
    row()
        .w_full()
        .min_w(0.)
        .gap(S4)
        .child(
            text(format!("{}.", at + 1))
                .font(BODY)
                .color(p.ink_3)
                .w(NUMBER)
                .nowrap(),
        )
        .child(
            text(words)
                .font(BODY)
                .color(p.ink)
                .spans(spans)
                .grow(1.)
                .shrink()
                .min_w(0.)
                .wrap_anywhere(),
        )
}

/// One of the two fields. Its edits reach only the form it was drawn for,
/// and count as a change to it; Return presses Continue for the form and
/// values it was drawn for, once, never while held.
fn field(s: &App, form: &Form, owner: &Owner, which: Field) -> El {
    let p = &s.palette;
    let (edit, key, label, placeholder) = match which {
        Field::Id => (
            &form.client_id,
            client_id_key(owner.prefix, form.opening),
            CLIENT_ID,
            form.setup.id_placeholder(),
        ),
        Field::Secret => (
            &form.client_secret,
            client_secret_key(owner.prefix, form.opening),
            CLIENT_SECRET,
            form.setup.secret_placeholder(),
        ),
    };
    let opening = form.opening;
    let bound = form.bound();
    let (find, submit) = (owner.form, owner.submit);
    let field = text_input(edit, BODY)
        .key(key)
        .label(label)
        .single_line()
        .placeholder(placeholder, p.ink_3)
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .grow(1.)
        .min_w(0.)
        .no_focus_ring()
        .focusable(true)
        .on_edit(move |s: &mut App| editor(s, find, opening, which))
        .on_input_change(move |s: &mut App, _: &mut Tx| {
            if let Some(form) = find(s, opening) {
                form.edited();
            }
        })
        .on_input_key(move |s: &mut App, event, tx| {
            if event.mods != Mods::default() || event.key != Key::Enter {
                return false;
            }
            if !tx.key_repeat() {
                submit(s, bound, tx);
            }
            true
        });
    match which {
        Field::Id => field,
        Field::Secret => field.secure().a11y_value(HIDDEN_VALUE),
    }
}

/// The field's text in the form opened under `opening`, or, once that form
/// is gone, an empty masked editor nothing reads, which the next late edit
/// replaces and so erases.
fn editor(
    s: &mut App,
    find: fn(&mut App, u64) -> Option<&mut Form>,
    opening: u64,
    which: Field,
) -> &mut TextEdit {
    // Looked up twice: handing back the first lookup's field on one branch
    // would keep the whole app borrowed on the other.
    if find(s, opening).is_some() {
        let form = find(s, opening).expect("the form found a moment ago is still open");
        return match which {
            Field::Id => &mut form.client_id,
            Field::Secret => &mut form.client_secret,
        };
    }
    let spare = &mut s.panes.sign_ins.personal_spare;
    *spare = TextEdit::default().secure();
    spare
}

/// The setup's link, pressed: the provider's page opens in the browser, by
/// the app's one guarded way out, while the form it was drawn in is still
/// open. Nothing opens by itself, and a held key opens it once.
fn open_setup(
    s: &mut App,
    find: fn(&mut App, u64) -> Option<&mut Form>,
    opening: u64,
    setup: Setup,
    tx: &mut Tx,
) {
    if tx.key_repeat() || find(s, opening).is_none_or(|form| form.setup != setup) {
        return;
    }
    crate::panes::document::outside::web(s, setup.link().into(), tx);
}

#[cfg(test)]
mod tests {
    use alfonso_core::wire::login::create::PERSONAL_PROVIDERS;

    use super::*;

    /// The two services this app explains are exactly the vault's list of
    /// providers that sign in with the person's own app.
    #[test]
    fn the_setups_are_the_vaults_own_client_providers() {
        assert_eq!(PERSONAL_PROVIDERS, [GOOGLE, SLACK]);
    }

    /// Taking the values leaves both fields empty, the secret's still
    /// masked, and counts a change; editing clears a refusal.
    #[test]
    fn taking_the_values_empties_the_fields_and_counts_a_change() {
        let mut form = Form::new(Setup::Google, 7);
        assert!(!form.ready());
        form.client_id = TextEdit::new("synthetic-id");
        form.client_secret = TextEdit::new("synthetic-secret").secure();
        assert!(form.ready());
        let before = form.bound();
        let (id, secret) = form.take();
        assert!(!id.is_blank() && !secret.is_blank());
        assert!(form.client_id.text.is_empty() && form.client_secret.text.is_empty());
        assert!(form.client_secret.is_secure());
        assert_ne!(form.bound(), before);
        assert!(!form.ready());
        form.refused(ReviewRefusal::IdTaken);
        assert!(form.problem.is_some());
        form.edited();
        assert_eq!(form.problem, None);
    }

    /// A press that wasn't one says nothing; every other refusal says what
    /// to do.
    #[test]
    fn only_the_gates_refusal_is_silent() {
        assert_eq!(
            refusal_words(ReviewRefusal::Gate(alfonso_core::gate::Refusal::TooSoon)),
            None
        );
        for refusal in [
            ReviewRefusal::IdTaken,
            ReviewRefusal::Catalog,
            ReviewRefusal::Inventory,
            ReviewRefusal::PanelOpen,
            ReviewRefusal::StartOutstanding,
            ReviewRefusal::Changed,
            ReviewRefusal::EntryMatch,
            ReviewRefusal::NotCurrent,
        ] {
            assert!(refusal_words(refusal).is_some(), "{refusal:?} says nothing");
        }
    }
}
