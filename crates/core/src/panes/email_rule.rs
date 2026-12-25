//! The form that sets a standing rule for sending email: which Fonso may
//! send without asking, through which computer, with which way of sending
//! and from which of its addresses, to whom, and the sentence that says
//! what the rule allows.
//!
//! What the form offers is handed in whole ([`Offer`]), and handed in again
//! whenever a read changes it ([`Form::refresh`]). Every choice is held by
//! the identity the services know it by: a Fonso by its agent ID, a
//! computer by its machine ID, a way of sending by its kind and an address
//! by its whole account, never by its place in a menu or by its name. A
//! menu row is chosen by handing back the [`Choice`] that was drawn, so a
//! row drawn before the list changed chooses nothing.
//!
//! Names are only what is drawn. Where two Fonsos or two computers read
//! alike, the start of each one's ID is drawn under its name; where even
//! that can't tell them apart, neither can be chosen. Two From rows that
//! would read alike can't be chosen either, and then neither can every
//! address at once.
//!
//! The domain or address typed under To is normalized once, the way the
//! service stores it, before it enters the sentence, and [`Form::review`]
//! hands over exactly what the sentence shows. Nothing here asks the input
//! gate, sends or saves.

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use crate::panes::connection_rules::{AddLine, add_line};
use crate::panes::projects::placement::this_computer_label;
use crate::wire::connection_rules::email::{EmailRefusal, EmailRule, Reviewed};
use crate::wire::email_addresses::identifier;
pub use crate::wire::email_addresses::{MethodKind, Sender, Senders, ToPick, recipients};
use crate::wire::permissions::{EmailAccount, EmailRecipients};
use crate::wire::projects::computers::is_machine_id;

/// The dialog's own line, beside its mark and over its title.
pub const HEADER: &str = "Permissions";
pub const TITLE: &str = "Allow sending email";
pub const INTRO: &str = "Choose when a Fonso can send without asking.";
/// The caption over From and To, in the capitals a caption is drawn in.
pub const ADDRESSES: &str = "ADDRESSES";
/// The caption over the sentence, in capitals.
pub const ALLOWS: &str = "WHAT THIS ALLOWS";
/// The row under From that lists every address when all are chosen.
pub const INCLUDED: &str = "Included";
/// What a field reads while nothing is chosen in it.
pub const CHOOSE: &str = "Choose\u{2026}";
/// The line under the sentence, about what saving takes.
pub const SAVE_NOTE: &str = "Verify it\u{2019}s you to save. Revoke at any time in Permissions.";
pub const CANCEL: &str = "Cancel";
/// What Cancel is named once a save's answer was lost: its request has
/// gone, so the button only closes the form. It does just what Cancel does.
pub const CLOSE: &str = "Close";
pub const ALLOW: &str = "Allow sending";
/// What a connection with no name of its own goes by.
pub const UNKNOWN_CONNECTION: &str = "Unknown connection";
/// The line a save leaves when the service refused it because an account
/// it was to send from changed after the review: From is chosen again over
/// the accounts read now.
pub const ACCOUNTS_CHANGED: &str =
    "The accounts you can send from changed. Choose a From address again.";
/// The line a save leaves when its answer was lost or couldn't be read, so
/// the rule may or may not have been saved. It is never sent again.
pub const NOT_CONFIRMED: &str =
    "Alfonso couldn\u{2019}t confirm whether the rule was saved. Look for it in Permissions.";

/// The line a refused save leaves in the form: the accounts' own line when
/// an account changed, and otherwise the words a rule on a connection gets
/// for the same refusal ([`add_line`]), which name `recipient`, the domain
/// or address the refused rule sent to. A refusal of that value is drawn
/// under its field.
pub fn refused_line(refusal: &EmailRefusal, recipient: &str) -> Option<AddLine> {
    match refusal {
        EmailRefusal::ScopeChanged => Some(AddLine::Danger(ACCOUNTS_CHANGED.into())),
        EmailRefusal::Rule(refusal) => add_line(&Err(refusal.clone()), Some("email"), recipient),
    }
}

const OTHER_SENDERS: &str = "Other sender addresses are not included.";
const ONLY_LISTED: &str = "Only the addresses listed here are included.";
const EVERY_RECIPIENT: &str = "Every To, Cc and Bcc address must match.";

/// What a paired computer with no name of its own goes by: the words the
/// Projects place's computer labels give one.
const ANOTHER_COMPUTER: &str = "Another computer";
/// What comes before the start of an ID drawn under a name another Fonso,
/// or another computer, also goes by.
const FONSO_ID: &str = "Fonso ID: ";
const COMPUTER_ID: &str = "Computer ID: ";
/// How many characters of an ID are drawn under a shared name.
const SHORT_ID: usize = 8;
/// The most addresses "All enabled addresses" chooses at once. With more
/// listed, its row is drawn but can't be chosen; one address still can.
const ALL_AT_MOST: usize = 16;

/// A Fonso the rule can be for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fonso {
    /// What the rule's holder names, and what choosing it holds.
    pub agent_id: String,
    pub name: String,
}

/// A computer the rule can send through.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Computer {
    /// Its 32-digit hex machine ID: the computer a saved rule names, and
    /// the one its save goes to.
    pub machine_id: String,
    /// This computer, rather than a paired one.
    pub here: bool,
    /// Its name in the Computers inventory or, for a paired computer
    /// without one there, the one name the computer directory agrees on.
    /// None where it has neither.
    pub name: Option<String>,
    /// Whether its connection is verified and offers every operation that
    /// saving a rule takes. A computer without can be seen in the menu but
    /// not chosen, and while chosen offers no address.
    pub can_save: bool,
    /// The ways of sending it offers, in menu order.
    pub methods: Vec<Method>,
}

/// A way of sending on one computer, and what the read of its addresses
/// gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Method {
    pub kind: MethodKind,
    pub senders: Senders,
}

/// Everything the form can offer: the Fonsos, and the computers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Offer {
    pub fonsos: Vec<Fonso>,
    pub computers: Vec<Computer>,
}

/// The form's menus, top to bottom.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    Fonso,
    Computer,
    Method,
    From,
    To,
}

impl Field {
    pub const ALL: [Field; 5] = [
        Field::Fonso,
        Field::Computer,
        Field::Method,
        Field::From,
        Field::To,
    ];

    /// The words a field's row is drawn with, before what is chosen in it.
    pub fn label(self) -> &'static str {
        match self {
            Self::Fonso => "Fonso",
            Self::Computer => "Computer",
            Self::Method => "Send with",
            Self::From => "From",
            Self::To => "To",
        }
    }
}

/// Words a closed field or a menu row shows, and the quiet line under
/// them, if any.
#[derive(Clone, PartialEq, Eq)]
pub struct Shown {
    pub words: String,
    pub line: Option<String>,
}

impl Shown {
    fn plain(words: impl Into<String>) -> Self {
        Self {
            words: words.into(),
            line: None,
        }
    }

    /// The words as the sentence says them, with the line after them in
    /// brackets.
    fn run(&self) -> String {
        match &self.line {
            Some(line) => format!("{} ({line})", self.words),
            None => self.words.clone(),
        }
    }
}

// What the form draws carries addresses, connection names and the
// recipients typed under To, and may be printed while debugging. Printed
// output says only how a value is made up, never its words.
impl fmt::Debug for Shown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Shown")
            .field("line", &self.line.is_some())
            .finish_non_exhaustive()
    }
}

/// One row of a field's menu: what it shows, whether it is the choice in
/// force, and whether it can be chosen. A row that can't is still drawn,
/// so the person sees it is there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub shown: Shown,
    pub picked: bool,
    pub enabled: bool,
    key: Key,
}

/// What a menu row chooses, by identity. A way of sending is chosen on
/// the computer, by machine ID, whose menu drew it.
#[derive(Clone, PartialEq, Eq)]
enum Key {
    Fonso(String),
    Computer(String),
    Method(String, MethodKind),
    From(FromPick),
    To(ToPick),
}

impl Choice {
    /// The Fonso the row chooses, by its agent id; none for another field's.
    pub fn fonso(&self) -> Option<&str> {
        match &self.key {
            Key::Fonso(id) => Some(id),
            _ => None,
        }
    }
}

impl Key {
    fn field(&self) -> Field {
        match self {
            Self::Fonso(_) => Field::Fonso,
            Self::Computer(_) => Field::Computer,
            Self::Method(..) => Field::Method,
            Self::From(_) => Field::From,
            Self::To(_) => Field::To,
        }
    }
}

// A From row's key holds whole accounts; keep them out of printed output.
impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fonso(_) => f.write_str("Fonso(..)"),
            Self::Computer(_) => f.write_str("Computer(..)"),
            Self::Method(_, kind) => write!(f, "Method(.., {kind:?})"),
            Self::From(pick) => write!(f, "From({pick:?})"),
            Self::To(to) => write!(f, "To({to:?})"),
        }
    }
}

/// A From choice, made on one computer (by machine ID) with one way of
/// sending, with every address the From menu offered there when it was
/// made, as drawn and in the menu's order. That list is what the choice
/// was made over: it is kept while a read on the same computer and way of
/// sending gives the same addresses, drawn the same, in any order, and
/// "every address" means exactly it, in its order. A menu's rows share
/// the one list; it is compared by value, never by where it is kept.
#[derive(Clone, PartialEq, Eq)]
struct FromPick {
    computer: String,
    method: MethodKind,
    offered: Arc<[Offered]>,
    chosen: Chosen,
}

#[derive(Clone, PartialEq, Eq)]
struct Offered {
    account: EmailAccount,
    shown: Shown,
}

#[derive(Clone, PartialEq, Eq)]
enum Chosen {
    One(EmailAccount),
    All,
}

impl fmt::Debug for FromPick {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let chosen = match self.chosen {
            Chosen::One(_) => "One",
            Chosen::All => "All",
        };
        f.debug_struct("FromPick")
            .field("method", &self.method)
            .field("offered", &self.offered.len())
            .field("chosen", &chosen)
            .finish_non_exhaustive()
    }
}

/// What Included lists while every address is chosen: the addresses on
/// one line, or, where an address repeats, each address over its
/// connection's line.
#[derive(Clone, PartialEq, Eq)]
pub enum Included {
    Line(String),
    Pairs(Vec<Shown>),
}

impl fmt::Debug for Included {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Line(_) => f.write_str("Line(..)"),
            Self::Pairs(pairs) => f.debug_tuple("Pairs").field(pairs).finish(),
        }
    }
}

/// What the rule allows: the sentence in runs, each marked true where it
/// is drawn bold, and the line under it.
#[derive(Clone, PartialEq, Eq)]
pub struct Summary {
    pub runs: Vec<(String, bool)>,
    pub note: String,
}

impl fmt::Debug for Summary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Summary")
            .field("runs", &self.runs.len())
            .finish_non_exhaustive()
    }
}

/// The rule the sentence describes, as saving it would set it: the
/// sentence itself, the Fonso and computer by ID, the accounts in the
/// order they were reviewed, and the recipients exactly as the sentence
/// shows them.
#[derive(Clone, PartialEq, Eq)]
pub struct Review {
    pub summary: Summary,
    /// The Fonso's agent ID, which the rule's holder names.
    pub agent_id: String,
    /// The computer's machine ID: where the rule is saved and the one
    /// computer it sends through.
    pub computer: String,
    pub accounts: Vec<EmailAccount>,
    pub recipients: EmailRecipients,
}

impl Review {
    /// The rule this review describes, if it is one this app may save.
    pub fn rule(&self) -> Option<EmailRule> {
        EmailRule::new(&Reviewed {
            agent_id: self.agent_id.clone(),
            computer: self.computer.clone(),
            accounts: self.accounts.clone(),
            recipients: self.recipients.clone(),
        })
    }
}

impl fmt::Debug for Review {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Review")
            .field("accounts", &self.accounts)
            .field("recipients", &self.recipients)
            .finish_non_exhaustive()
    }
}

/// The choices made so far over what the form offers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Form {
    offer: Offer,
    /// The chosen Fonso's agent ID.
    fonso: Option<String>,
    /// The chosen computer's machine ID.
    computer: Option<String>,
    method: Option<MethodKind>,
    from: Option<FromPick>,
    to: Option<ToPick>,
}

impl Form {
    /// The form over `offer`, with nothing chosen.
    pub fn new(offer: Offer) -> Self {
        Self {
            offer,
            ..Self::default()
        }
    }

    /// What the form offers now.
    pub fn offer(&self) -> &Offer {
        &self.offer
    }

    /// Whom the rule sends to, once chosen.
    pub fn to(&self) -> Option<ToPick> {
        self.to
    }

    /// Replaces what the form offers with what a newer read gave, keeping
    /// each choice the new offer still holds:
    ///
    /// - a Fonso or computer while its ID is listed and can still be told
    ///   from every other; a computer that can no longer save stays chosen,
    ///   with its way of sending, but offers no address until it can again;
    /// - a way of sending while the chosen computer still offers it;
    /// - the address or addresses while the From menu offers the same
    ///   accounts, drawn the same, in any order. Any other change to them,
    ///   an added, removed or changed account or a changed line under a
    ///   repeated address, clears From, so it is chosen again over what is
    ///   offered now. A name that isn't drawn may change freely.
    ///
    /// The To choice depends on nothing offered, and stays.
    pub fn refresh(&mut self, offer: Offer) {
        self.offer = offer;
        if self.chosen_fonso().is_none() {
            self.fonso = None;
        }
        if self.chosen_computer().is_none() {
            self.computer = None;
            self.method = None;
        }
        if self.chosen_method().is_none() {
            self.method = None;
        }
        if !self.sender_choice_holds() {
            self.from = None;
        }
    }

    /// What `field` shows while its menu is closed; None while nothing is
    /// chosen in it.
    pub fn shown(&self, field: Field) -> Option<Shown> {
        match field {
            Field::Fonso => self.chosen_fonso().map(|(_, shown)| shown),
            Field::Computer => self.chosen_computer().map(|(_, shown)| shown),
            Field::Method => self
                .chosen_method()
                .map(|method| Shown::plain(method.kind.words())),
            Field::From => {
                let pick = self.from.as_ref()?;
                match &pick.chosen {
                    Chosen::One(account) => pick
                        .offered
                        .iter()
                        .find(|row| row.account == *account)
                        .map(|row| row.shown.clone()),
                    Chosen::All => Some(Shown::plain(all_words(pick.offered.len()))),
                }
            }
            Field::To => Some(Shown::plain(self.to?.words())),
        }
    }

    /// What a screen reader says for `field`'s row: its label and what is
    /// chosen in it, with the line under that after a comma, or Choose…
    /// while nothing is.
    pub fn spoken(&self, field: Field) -> String {
        match self.shown(field) {
            Some(Shown {
                words,
                line: Some(line),
            }) => format!("{}: {words}, {line}", field.label()),
            Some(Shown { words, line: None }) => format!("{}: {words}", field.label()),
            None => format!("{}: {CHOOSE}", field.label()),
        }
    }

    /// The rows of `field`'s menu, in order. Empty while the choice it
    /// depends on isn't made, and for From while there is no address the
    /// rule could be saved with: the read hasn't answered, failed, found
    /// none, or the computer can't save.
    pub fn choices(&self, field: Field) -> Vec<Choice> {
        match field {
            Field::Fonso => self
                .fonsos()
                .into_iter()
                .map(|(fonso, shown, distinct)| Choice {
                    shown,
                    picked: distinct && self.fonso.as_deref() == Some(fonso.agent_id.as_str()),
                    enabled: distinct,
                    key: Key::Fonso(fonso.agent_id.clone()),
                })
                .collect(),
            Field::Computer => self
                .computers()
                .into_iter()
                .map(|(computer, shown, distinct)| Choice {
                    shown,
                    picked: distinct
                        && self.computer.as_deref() == Some(computer.machine_id.as_str()),
                    enabled: distinct && computer.can_save,
                    key: Key::Computer(computer.machine_id.clone()),
                })
                .collect(),
            Field::Method => {
                // Each row names the computer whose menu drew it, so a row
                // drawn for another computer chooses nothing here.
                let Some((computer, _)) = self.chosen_computer() else {
                    return Vec::new();
                };
                let methods = &computer.methods;
                methods
                    .iter()
                    .map(|method| {
                        let distinct = method_distinct(methods, method.kind);
                        Choice {
                            shown: Shown::plain(method.kind.words()),
                            picked: distinct && self.method == Some(method.kind),
                            enabled: distinct,
                            key: Key::Method(computer.machine_id.clone(), method.kind),
                        }
                    })
                    .collect()
            }
            Field::From => self.sender_rows(),
            Field::To => ToPick::ALL
                .iter()
                .map(|&to| Choice {
                    shown: Shown::plain(to.words()),
                    picked: self.to == Some(to),
                    enabled: true,
                    key: Key::To(to),
                })
                .collect(),
        }
    }

    /// Chooses the row `choice` of a menu, as [`Self::choices`] drew it.
    /// Only a row the menu still draws the same, and can be chosen, is:
    /// one drawn before the offer changed, or for another computer or way
    /// of sending, chooses nothing. A row drawn again exactly alike, as
    /// when the same computer is chosen once more, is the same row here;
    /// whether a press on a menu drawn earlier still counts is for the
    /// window's own check of which menu it drew. A new computer clears the
    /// way of sending and the address, and a new way of sending clears the
    /// address: what the old one offered may not be offered now. Returns
    /// whether the form changed.
    pub fn pick(&mut self, choice: &Choice) -> bool {
        let field = choice.key.field();
        let offered = choice.enabled
            && self
                .choices(field)
                .into_iter()
                .any(|row| row.enabled && row.key == choice.key && row.shown == choice.shown);
        if !offered {
            return false;
        }
        match &choice.key {
            Key::Fonso(id) => choose(&mut self.fonso, Some(id.clone())),
            Key::Computer(id) => {
                let changed = choose(&mut self.computer, Some(id.clone()));
                if changed {
                    self.method = None;
                    self.from = None;
                }
                changed
            }
            Key::Method(_, kind) => {
                let changed = choose(&mut self.method, Some(*kind));
                if changed {
                    self.from = None;
                }
                changed
            }
            Key::From(pick) => choose(&mut self.from, Some(pick.clone())),
            Key::To(to) => choose(&mut self.to, Some(*to)),
        }
    }

    /// What Included lists, while every address is chosen.
    pub fn included(&self) -> Option<Included> {
        let pick = self.from.as_ref()?;
        if pick.chosen != Chosen::All {
            return None;
        }
        if any_repeats(&pick.offered) {
            return Some(Included::Pairs(
                pick.offered.iter().map(|row| row.shown.clone()).collect(),
            ));
        }
        Some(Included::Line(
            pick.offered
                .iter()
                .map(|row| row.shown.words.as_str())
                .collect::<Vec<_>>()
                .join(", "),
        ))
    }

    /// What the rule allows, once every choice is made and `typed`, the
    /// domain or address the To choice needs, is one (see [`recipients`]).
    /// None until then.
    pub fn summary(&self, typed: &str) -> Option<Summary> {
        self.reviewed(typed).map(|(summary, _, _)| summary)
    }

    /// The rule [`Self::summary`] describes, with the identities and the
    /// exact values saving it would set. None where there is no sentence,
    /// and for a way of sending whose rules can't be saved yet.
    pub fn review(&self, typed: &str) -> Option<Review> {
        let (fonso, _) = self.chosen_fonso()?;
        let (computer, _) = self.chosen_computer()?;
        if self.chosen_method()?.kind != MethodKind::Gmail {
            return None;
        }
        let (summary, accounts, recipients) = self.reviewed(typed)?;
        Some(Review {
            summary,
            agent_id: fonso.agent_id.clone(),
            computer: computer.machine_id.clone(),
            accounts,
            recipients,
        })
    }

    fn reviewed(&self, typed: &str) -> Option<(Summary, Vec<EmailAccount>, EmailRecipients)> {
        let (_, fonso) = self.chosen_fonso()?;
        let (_, computer) = self.chosen_computer()?;
        let method = self.chosen_method()?;
        if !self.sender_choice_holds() {
            return None;
        }
        let pick = self.from.as_ref()?;
        let (from, from_note, accounts) = match &pick.chosen {
            Chosen::One(account) => {
                let row = pick.offered.iter().find(|row| row.account == *account)?;
                (row.shown.run(), OTHER_SENDERS, vec![account.clone()])
            }
            Chosen::All => {
                // Where an address repeats, what tells the rows apart is
                // their connections, so the sentence names those.
                let kind = if any_repeats(&pick.offered) {
                    "connections"
                } else {
                    "addresses"
                };
                let words = match pick.offered.len() {
                    2 => format!("both {kind} listed above"),
                    count => format!("all {count} {kind} listed above"),
                };
                let accounts = pick.offered.iter().map(|row| row.account.clone());
                (words, ONLY_LISTED, accounts.collect())
            }
        };
        let recipients = recipients(self.to?, typed)?;
        let (to, note) = match &recipients {
            EmailRecipients::Anyone => ("anyone".to_owned(), from_note.to_owned()),
            EmailRecipients::Replies => return None,
            EmailRecipients::Domain(domain) => (
                format!("anyone at {domain}"),
                format!("{EVERY_RECIPIENT} {from_note}"),
            ),
            EmailRecipients::Exact(address) => {
                (address.clone(), format!("{EVERY_RECIPIENT} {from_note}"))
            }
        };
        let summary = Summary {
            runs: vec![
                (
                    format!(
                        "{} can send email through {} on {} from ",
                        fonso.run(),
                        method.kind.words(),
                        computer.run()
                    ),
                    false,
                ),
                (from, true),
                (" to ".to_owned(), false),
                (to, true),
                (" without asking.".to_owned(), false),
            ],
            note,
        };
        Some((summary, accounts, recipients))
    }

    /// Each Fonso with its row's words and line, and whether it can be told
    /// from every other.
    fn fonsos(&self) -> Vec<(&Fonso, Shown, bool)> {
        let named: Vec<Named<'_>> = self
            .offer
            .fonsos
            .iter()
            .map(|fonso| {
                let words = fonso.name.trim();
                Named {
                    id: &fonso.agent_id,
                    id_ok: identifier(&fonso.agent_id),
                    words: words.to_owned(),
                    names: vec![words.to_lowercase()],
                    unnamed: words.is_empty(),
                }
            })
            .collect();
        self.offer
            .fonsos
            .iter()
            .zip(told_apart(&named, FONSO_ID))
            .map(|(fonso, (shown, distinct))| (fonso, shown, distinct))
            .collect()
    }

    /// Each computer with its row's words and line, and whether it can be
    /// told from every other. This computer goes by the words the Projects
    /// place gives it; a paired one by its own name, or Another computer.
    /// Names are compared across this computer and every paired one.
    fn computers(&self) -> Vec<(&Computer, Shown, bool)> {
        let named: Vec<Named<'_>> = self
            .offer
            .computers
            .iter()
            .map(|computer| {
                let name = computer
                    .name
                    .as_deref()
                    .map(str::trim)
                    .filter(|name| !name.is_empty());
                let words = if computer.here {
                    this_computer_label(name)
                } else {
                    name.unwrap_or(ANOTHER_COMPUTER).to_owned()
                };
                // This computer's own name counts as well as its words, so
                // a paired computer with that name is told apart from it.
                let mut names = vec![words.to_lowercase()];
                if let Some(name) = name.map(str::to_lowercase)
                    && !names.contains(&name)
                {
                    names.push(name);
                }
                Named {
                    id: &computer.machine_id,
                    id_ok: is_machine_id(&computer.machine_id),
                    words,
                    names,
                    unnamed: !computer.here && name.is_none(),
                }
            })
            .collect();
        self.offer
            .computers
            .iter()
            .zip(told_apart(&named, COMPUTER_ID))
            .map(|(computer, (shown, distinct))| (computer, shown, distinct))
            .collect()
    }

    fn chosen_fonso(&self) -> Option<(&Fonso, Shown)> {
        let id = self.fonso.as_deref()?;
        self.fonsos()
            .into_iter()
            .find(|(fonso, _, distinct)| *distinct && fonso.agent_id == id)
            .map(|(fonso, shown, _)| (fonso, shown))
    }

    fn chosen_computer(&self) -> Option<(&Computer, Shown)> {
        let id = self.computer.as_deref()?;
        self.computers()
            .into_iter()
            .find(|(computer, _, distinct)| *distinct && computer.machine_id == id)
            .map(|(computer, shown, _)| (computer, shown))
    }

    /// The ways of sending the chosen computer offers; none before one is.
    fn methods(&self) -> &[Method] {
        let Some(id) = self.computer.as_deref() else {
            return &[];
        };
        self.offer
            .computers
            .iter()
            .find(|computer| computer.machine_id == id)
            .filter(|_| self.chosen_computer().is_some())
            .map_or(&[], |computer| &computer.methods)
    }

    fn chosen_method(&self) -> Option<&Method> {
        let kind = self.method?;
        let methods = self.methods();
        methods
            .iter()
            .find(|method| method.kind == kind)
            .filter(|_| method_distinct(methods, kind))
    }

    /// The From menu's addresses as drawn, with the computer and the way of
    /// sending that offer them, while that computer can save and the way of
    /// sending's read answered with a list it can trust. None while there
    /// is nothing to choose from.
    fn offered(&self) -> Option<(&Computer, MethodKind, Vec<Offered>)> {
        let (computer, _) = self.chosen_computer()?;
        let method = self.chosen_method()?;
        let senders = method.senders.list()?;
        if !computer.can_save || senders.iter().any(|sender| sender.kind() != method.kind) {
            return None;
        }
        let offered = senders
            .iter()
            .enumerate()
            .map(|(at, sender)| Offered {
                account: sender.account.clone(),
                shown: Shown {
                    words: sender.address().to_owned(),
                    line: connection_line(senders, at),
                },
            })
            .collect();
        Some((computer, method.kind, offered))
    }

    /// Whether the From choice, if any, was made over what From offers now:
    /// on the same computer with the same way of sending, the same accounts
    /// drawn the same, in any order.
    fn sender_choice_holds(&self) -> bool {
        let Some(pick) = &self.from else {
            return true;
        };
        self.offered().is_some_and(|(computer, method, now)| {
            computer.machine_id == pick.computer
                && method == pick.method
                && same_rows(&now, &pick.offered)
        })
    }

    /// The From menu: each address, then, for two or more, every address
    /// at once. Two rows drawn alike can't be chosen, and while any are,
    /// neither can every address; nor can more than sixteen at once. Every
    /// row names the computer and way of sending whose menu drew it, so a
    /// row drawn for another chooses nothing.
    fn sender_rows(&self) -> Vec<Choice> {
        let Some((computer, method, offered)) = self.offered() else {
            return Vec::new();
        };
        // The spoken label and the sentence are made of the same address
        // and line as the row, and an address can hold neither a comma, a
        // space nor a bracket, so rows drawn alike are exactly the rows
        // that would be spoken or said alike.
        let alike = |at: usize| {
            offered
                .iter()
                .enumerate()
                .any(|(other, them)| other != at && them.shown == offered[at].shown)
        };
        let clear = !(0..offered.len()).any(alike);
        let enabled: Vec<bool> = (0..offered.len()).map(|at| !alike(at)).collect();
        // One list for the whole menu, which every row's choice shares.
        let offered: Arc<[Offered]> = offered.into();
        let snapshot = |chosen: Chosen| {
            Key::From(FromPick {
                computer: computer.machine_id.clone(),
                method,
                offered: Arc::clone(&offered),
                chosen,
            })
        };
        let chosen = self
            .from
            .as_ref()
            .filter(|pick| pick.computer == computer.machine_id && pick.method == method)
            .map(|pick| &pick.chosen);
        let mut rows: Vec<Choice> = offered
            .iter()
            .zip(enabled)
            .map(|(row, enabled)| {
                let one = Chosen::One(row.account.clone());
                Choice {
                    shown: row.shown.clone(),
                    picked: chosen == Some(&one),
                    enabled,
                    key: snapshot(one),
                }
            })
            .collect();
        if offered.len() >= 2 {
            rows.push(Choice {
                shown: Shown::plain(all_words(offered.len())),
                picked: chosen == Some(&Chosen::All),
                enabled: clear && offered.len() <= ALL_AT_MOST,
                key: snapshot(Chosen::All),
            });
        }
        rows
    }
}

/// Sets `slot` to `value`, returning whether that changed it.
fn choose<T: PartialEq>(slot: &mut Option<T>, value: Option<T>) -> bool {
    let changed = *slot != value;
    *slot = value;
    changed
}

/// Whether one way of sending is listed only once on its computer.
fn method_distinct(methods: &[Method], kind: MethodKind) -> bool {
    methods.iter().filter(|method| method.kind == kind).count() == 1
}

/// Whether `now` holds the same rows as `then`, in any order.
fn same_rows(now: &[Offered], then: &[Offered]) -> bool {
    let count = |rows: &[Offered], row: &Offered| rows.iter().filter(|each| *each == row).count();
    now.len() == then.len() && now.iter().all(|row| count(now, row) == count(then, row))
}

/// Whether any address in `rows` is another's too.
fn any_repeats(rows: &[Offered]) -> bool {
    rows.iter().enumerate().any(|(at, row)| {
        rows.iter().enumerate().any(|(other, them)| {
            other != at && them.shown.words.eq_ignore_ascii_case(&row.shown.words)
        })
    })
}

/// The From row that chooses every one of `count` addresses.
fn all_words(count: usize) -> String {
    format!("All enabled addresses ({count})")
}

/// A Fonso or a computer, as its menu row compares and draws it.
struct Named<'a> {
    id: &'a str,
    /// The ID is spelled as the services spell one.
    id_ok: bool,
    words: String,
    /// What it is compared by, trimmed and in lower case.
    names: Vec<String>,
    /// It has no name of its own, so its words could be any such one's.
    unnamed: bool,
}

/// Each of `items`' row, and whether it can be chosen. An item whose name
/// another shares (trimmed, regardless of case), or that has none, is
/// ambiguous: the first eight characters of its ID, after `prefix`, are
/// drawn under it. One can't be chosen when its ID is malformed or listed
/// twice, or when it is ambiguous and so is another whose ID starts the
/// same: what is drawn couldn't say which is which. The whole ID, never
/// its start, is what choosing one holds.
fn told_apart(items: &[Named<'_>], prefix: &str) -> Vec<(Shown, bool)> {
    let ambiguous: Vec<bool> = items
        .iter()
        .enumerate()
        .map(|(at, item)| {
            item.unnamed
                || items.iter().enumerate().any(|(other, them)| {
                    other != at && them.names.iter().any(|name| item.names.contains(name))
                })
        })
        .collect();
    items
        .iter()
        .enumerate()
        .map(|(at, item)| {
            let twin = items.iter().enumerate().any(|(other, them)| {
                other != at
                    && (them.id == item.id
                        || (ambiguous[at]
                            && ambiguous[other]
                            && short_id(them.id) == short_id(item.id)))
            });
            let shown = Shown {
                words: item.words.clone(),
                line: ambiguous[at].then(|| format!("{prefix}{}", short_id(item.id))),
            };
            (shown, item.id_ok && !twin)
        })
        .collect()
}

/// The first eight characters of `id`, or the whole of a shorter one.
fn short_id(id: &str) -> &str {
    id.char_indices()
        .nth(SHORT_ID)
        .map_or(id, |(end, _)| &id[..end])
}

/// Whether another of `senders` has the same address as the one at `at`.
fn repeats(senders: &[Sender], at: usize) -> bool {
    let Some(sender) = senders.get(at) else {
        return false;
    };
    senders
        .iter()
        .enumerate()
        .any(|(other, them)| other != at && them.address().eq_ignore_ascii_case(sender.address()))
}

/// A connection's own name, if it has one that isn't blank and holds no
/// control character, as the Permissions list's connection labels read it.
fn name_of(sender: &Sender) -> Option<&str> {
    sender
        .name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty() && !name.chars().any(char::is_control))
}

/// The line under the address at `at` when another of `senders` has the
/// same address, which tells the two apart: its connection's name, or,
/// where it has none or another connection has the same name, that name
/// or "Unknown connection" with the connection's whole ID after it. None
/// for an address no other sender has, or one with no connection.
pub fn connection_line(senders: &[Sender], at: usize) -> Option<String> {
    if !repeats(senders, at) {
        return None;
    }
    let sender = senders.get(at)?;
    let id = sender.connection_id()?;
    let name = name_of(sender);
    // Each connection counts once, however often it is listed.
    let mut names: HashMap<&str, Option<String>> = HashMap::new();
    for other in senders {
        if let Some(other_id) = other.connection_id() {
            names
                .entry(other_id)
                .or_insert_with(|| name_of(other).map(str::to_lowercase));
        }
    }
    let unique = name.is_some_and(|name| {
        let name = name.to_lowercase();
        names
            .values()
            .filter(|other| other.as_deref() == Some(name.as_str()))
            .count()
            == 1
    });
    Some(match name {
        Some(name) if unique => name.to_owned(),
        _ => format!(
            "{} \u{b7} Connection ID: {id}",
            name.unwrap_or(UNKNOWN_CONNECTION)
        ),
    })
}

#[cfg(test)]
mod tests;
