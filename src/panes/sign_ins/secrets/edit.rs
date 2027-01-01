use std::borrow::Cow;

use alfonso_core::sign_ins::secrets::{State, edit as rules};
use alfonso_core::wire::secrets::{Entry, edit as wire};
use rune::{TextEdit, Tx};

use super::{Page, driver, form};
use crate::state::{App, WindowId};

pub(super) mod view;

pub(super) struct Form {
    pub(super) window: WindowId,
    opening: u64,
    generation: u64,
    pub(super) part: rules::Part,
    shown: rules::Reviewed,
    fields: Vec<TextEdit>,
    note: Option<Cow<'static, str>>,
    key_touched: bool,
    pub(super) sent: Option<Sent>,
    pub(super) in_flight: bool,
    read_back: Option<ReadBack>,
    receipt_pending: bool,
    feedback: crate::ui::action::Waiting,
    previous_note: Option<Cow<'static, str>>,
}

const SAVE_WAKE: rune::WakeKey = rune::WakeKey::new(0x5345_4352_4554_4544);

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Sent {
    id: String,
    target: wire::Target,
    change: rules::Change,
    generation: u64,
}

#[derive(Clone, Copy)]
enum ReadBack {
    Unanswered,
    Changed,
    Stale,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Review {
    shown: rules::Reviewed,
    target: wire::Target,
    change: rules::Change,
    opening: u64,
    generation: u64,
}

impl Form {
    pub(super) fn new(
        window: WindowId,
        opening: u64,
        part: rules::Part,
        shown: rules::Reviewed,
    ) -> Self {
        let fields = if part == rules::Part::Websites {
            shown
                .websites
                .iter()
                .map(|address| TextEdit::new(address.clone()))
                .collect()
        } else {
            vec![TextEdit::default().secure()]
        };
        Self {
            window,
            opening,
            generation: opening,
            part,
            shown,
            fields,
            note: None,
            key_touched: false,
            sent: None,
            in_flight: false,
            read_back: None,
            receipt_pending: false,
            feedback: Default::default(),
            previous_note: None,
        }
    }

    pub(super) fn name(&self) -> &str {
        &self.shown.target.name
    }

    fn websites(&self, shown: &rules::Reviewed, ports: bool) -> rules::WebsiteChanges {
        let fields = self
            .fields
            .iter()
            .map(|field| field.text.as_str())
            .collect::<Vec<_>>();
        rules::websites(shown, &fields, ports)
    }

    fn review(&self, book: &State) -> Option<Review> {
        if self.in_flight || self.read_back.is_some() {
            return None;
        }
        let shown = book.reviewed_edit(self.name(), self.part)?;
        let (target, change) =
            if let Some(sent) = self.sent.as_ref().filter(|_| self.receipt_pending) {
                if sent.generation != self.generation {
                    return None;
                }
                (sent.target.clone(), sent.change.clone())
            } else {
                let change = if self.part == rules::Part::Websites {
                    self.websites(&shown, book.takes_ports()).change?
                } else {
                    rules::replacement(&shown, &self.fields.first()?.text).ok()?
                };
                (shown.target.clone(), change)
            };
        Some(Review {
            shown,
            target,
            change,
            opening: self.opening,
            generation: self.generation,
        })
    }

    fn changed(&mut self, generation: u64) {
        self.sent = None;
        self.receipt_pending = false;
        self.note = None;
        self.generation = generation;
    }
}

impl Drop for Form {
    fn drop(&mut self) {
        if self.part != rules::Part::Websites {
            for field in &mut self.fields {
                form::clear(field, true);
            }
        }
    }
}

pub(super) fn declared(s: &App) -> bool {
    s.data
        .local_vault
        .edits_secrets(s.data.sign_ins_transport_epoch)
}

fn enabled(s: &App) -> bool {
    let page = &s.panes.sign_ins.secrets;
    page.selected && !page.waits() && !page.busy && !s.data.module_names.relisting() && declared(s)
}

fn open(s: &mut App, part: rules::Part, drawn: &rules::Reviewed, tx: &mut Tx) {
    let page = &s.panes.sign_ins.secrets;
    if !enabled(s)
        || page.fills_in()
        || page.question.is_some()
        || page.opened.as_deref() != Some(&drawn.target.name)
        || page.book.reviewed_edit(&drawn.target.name, part).as_ref() != Some(drawn)
    {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    let opening = s.panes.sign_ins.open_personal_form();
    s.panes.sign_ins.secrets.edit = Some(Form::new(window, opening, part, drawn.clone()));
    crate::ui::focus(tx, view::field_key(opening, 0));
}

pub(super) fn cancel(s: &mut App, tx: &mut Tx) {
    let page = &s.panes.sign_ins.secrets;
    let Some(form) = page.edit.as_ref() else {
        return;
    };
    if page.busy || form.window != s.windows.id_of(tx.window_key()) {
        return;
    }
    let key = view::button_key(form.name(), form.part);
    s.panes.sign_ins.secrets.edit = None;
    crate::ui::focus(tx, key);
}

fn save(s: &mut App, drawn: Option<&Review>, opening: u64, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let page = &s.panes.sign_ins.secrets;
    if tx.key_repeat()
        || !tx.window_visible()
        || !enabled(s)
        || !driver::has_transport(s)
        || !editor_is_current(page, window, opening)
    {
        return;
    }
    let Some(review) = drawn else {
        if let Some(form) = &mut s.panes.sign_ins.secrets.edit {
            form.key_touched = true;
        }
        return;
    };
    if page
        .edit
        .as_ref()
        .and_then(|form| form.review(&page.book))
        .as_ref()
        != Some(review)
    {
        return;
    }
    let operation = rules::operation(
        &review.shown,
        &review.target,
        &review.change,
        review.generation,
    );
    if !s.allows(view::SAVE, &operation, tx) {
        return;
    }
    let now = crate::gate::now(s);
    let Some(form) = &mut s.panes.sign_ins.secrets.edit else {
        return;
    };
    let id = form
        .sent
        .as_ref()
        .filter(|sent| {
            sent.target == review.target
                && sent.change == review.change
                && sent.generation == review.generation
        })
        .map(|sent| sent.id.clone())
        .or_else(|| wire::new_id(s.clock.now()));
    let Some(id) = id else {
        form.note = rules::refusal(wire::Refusal::Rejected);
        return;
    };
    let value = form.fields.first().map_or("", |field| field.text.as_str());
    let request = review.change.request(&review.target, &id, value);
    form.sent = Some(Sent {
        id,
        target: review.target.clone(),
        change: review.change.clone(),
        generation: review.generation,
    });
    form.in_flight = true;
    form.previous_note = form.note.take();
    form.feedback = crate::ui::action::Waiting::start(now);
    form.feedback.wake(now, SAVE_WAKE, tx);
    driver::send(
        s,
        driver::Call::Put(request),
        driver::Purpose::Edit { opening, window },
        tx,
    );
}

pub(super) fn poll_feedback(s: &mut App, shown: bool, tx: &mut Tx) -> bool {
    use crate::ui::action::Waiting;
    let Some(form) = s.panes.sign_ins.secrets.edit.as_ref() else {
        tx.cancel_wake(SAVE_WAKE);
        return false;
    };
    let now = crate::gate::now(s);
    let next = if shown && (form.in_flight || form.read_back.is_some()) {
        form.feedback.advance(now)
    } else {
        Waiting::Ready
    };
    next.wake(now, SAVE_WAKE, tx);
    if next == form.feedback {
        return false;
    }
    let form = s.panes.sign_ins.secrets.edit.as_mut().unwrap();
    form.feedback = next;
    if !next.busy() {
        form.previous_note = None;
    }
    true
}

fn editor_is_current(page: &Page, window: WindowId, opening: u64) -> bool {
    page.edit.as_ref().is_some_and(|form| {
        form.window == window
            && form.opening == opening
            && page.opened.as_deref() == Some(form.name())
    })
}

pub(super) fn disconnected(page: &mut Page) {
    if let Some(form) = &mut page.edit
        && form.in_flight
    {
        form.in_flight = false;
        form.read_back = Some(ReadBack::Unanswered);
        form.receipt_pending = true;
    }
}

pub(super) fn answered(
    s: &mut App,
    opening: u64,
    window: WindowId,
    reply: wire::Reply,
    tx: &mut Tx,
) {
    let page = &mut s.panes.sign_ins.secrets;
    page.busy = false;
    if !editor_is_current(page, window, opening) {
        driver::read_list(s, tx);
        return;
    }
    let Some(form) = &mut page.edit else {
        return;
    };
    form.in_flight = false;
    let name = form.name().to_owned();
    match reply {
        wire::Reply::Edited => {
            saved(s, tx);
            driver::read_list(s, tx);
        }
        wire::Reply::Unanswered => {
            form.read_back = Some(ReadBack::Unanswered);
            form.receipt_pending = true;
            driver::read_list(s, tx);
        }
        wire::Reply::Changed(row) => {
            form.sent = None;
            form.receipt_pending = false;
            if let Some(row) = row.filter(|row| row.name == name && row.kind == form.shown.kind)
                && let Some(held) = page
                    .book
                    .rows
                    .as_mut()
                    .and_then(|rows| rows.iter_mut().find(|row| row.name == name))
            {
                *held = *row;
                review_changed(s, rules::changed, tx);
            } else {
                form.read_back = Some(ReadBack::Changed);
                driver::read_list(s, tx);
            }
        }
        wire::Reply::Waiting(computer) => {
            page.edit = None;
            if let Some(held) = page
                .book
                .rows
                .as_mut()
                .and_then(|rows| rows.iter_mut().find(|row| row.name == name))
            {
                held.edit.awaits = computer;
            }
            driver::read_list(s, tx);
        }
        wire::Reply::Refused(error) => {
            form.receipt_pending = false;
            if matches!(
                error,
                wire::Refusal::ApprovalStale | wire::Refusal::StatementOutdated
            ) {
                form.sent = None;
                form.read_back = Some(ReadBack::Stale);
                driver::read_list(s, tx);
            } else if error == wire::Refusal::Conflict {
                driver::choose_after_read(s, name, window, tx);
            } else if let Some(words) = rules::refusal(error) {
                report(s, words, tx);
            }
        }
    }
}

/// A list read for an uncertain write is evidence only when its decoded
/// contents match the change. All other list reads update the row under the
/// draft without replacing the fields.
pub(super) fn listed(s: &mut App, read: bool, tx: &mut Tx) {
    let page = &mut s.panes.sign_ins.secrets;
    let Some(form) = &mut page.edit else {
        return;
    };
    let after = form.read_back.take();
    let name = form.name().to_owned();
    let current = read.then(|| page.book.entry(&name)).flatten();
    if matches!(after, Some(ReadBack::Unanswered)) {
        if form.sent.as_ref().is_some_and(|sent| {
            current.is_some_and(|entry| sent.change.observed(&sent.target, entry))
        }) {
            saved(s, tx);
            return;
        }
        // Keep the original request for a receipt check even if a different
        // revision is now listed. A text change instead starts a new edit.
        let words = form.part.uncertain();
        if !read || current.is_some_and(|entry| entry.kind == form.shown.kind) {
            if let Some(shown) = page.book.reviewed_edit(&name, form.part) {
                form.shown = shown;
            }
            report(s, words.into(), tx);
        } else {
            close_with(s, words, tx);
        }
        return;
    }
    if !read {
        if matches!(after, Some(ReadBack::Changed)) {
            review_changed(s, rules::changed, tx);
        } else if matches!(after, Some(ReadBack::Stale)) {
            review_changed(s, rules::outdated, tx);
        }
        return;
    }
    if current.is_none_or(|entry| entry.kind != form.shown.kind) {
        close_with(s, rules::ROW_GONE, tx);
        return;
    }
    let changed = page
        .book
        .reviewed_edit(&name, form.part)
        .is_some_and(|shown| shown != form.shown);
    if matches!(after, Some(ReadBack::Stale)) {
        review_changed(s, rules::outdated, tx);
    } else if matches!(after, Some(ReadBack::Changed)) || changed && !form.receipt_pending {
        review_changed(s, rules::changed, tx);
    }
}

fn saved(s: &mut App, tx: &mut Tx) {
    if let Some(form) = s.panes.sign_ins.secrets.edit.take()
        && s.windows.id_of(tx.window_key()) == form.window
    {
        crate::ui::focus(tx, view::button_key(form.name(), form.part));
        let words = if form.part == rules::Part::Websites {
            "Saved."
        } else {
            "Replaced."
        };
        crate::source::screen_reader::announce(s, tx, words);
    }
}

fn close_with(s: &mut App, words: &'static str, tx: &mut Tx) {
    let page = &mut s.panes.sign_ins.secrets;
    if page.edit.take().is_some() {
        page.notice = Some(words.into());
        crate::source::screen_reader::announce(s, tx, words);
    }
}

fn review_changed(s: &mut App, words: fn(rules::Part) -> &'static str, tx: &mut Tx) {
    let page = &mut s.panes.sign_ins.secrets;
    let Some(form) = &mut page.edit else {
        return;
    };
    if let Some(shown) = page.book.reviewed_edit(form.name(), form.part) {
        form.shown = shown;
    }
    let words = words(form.part);
    report(s, words.into(), tx);
}

fn report(s: &mut App, words: Cow<'static, str>, tx: &mut Tx) {
    if let Some(form) = &mut s.panes.sign_ins.secrets.edit {
        let window = form.window;
        form.note = Some(words.clone());
        if s.windows.id_of(tx.window_key()) == window {
            crate::source::screen_reader::announce(s, tx, &words);
        }
    }
}

/// Names supplied by the vault may be missing; the paired computer's own
/// name is the other source, never its wire identifier.
pub(super) fn sync_line(s: &App, entry: &Entry) -> Option<String> {
    let name = |computer: &wire::Computer| {
        computer
            .name
            .as_deref()
            .filter(|name| !name.is_empty())
            .or_else(|| super::fleet::computer_name(s, &computer.computer))
            .map(str::to_owned)
    };
    if let Some(waiting) = &entry.edit.awaits {
        return Some(rules::waiting(name(waiting).as_deref()));
    }
    let names = entry
        .edit
        .behind
        .iter()
        .map(|computer| name(computer).unwrap_or_else(|| "Another computer".into()))
        .collect::<Vec<_>>();
    rules::behind(&names)
}

pub(super) fn picture(s: &mut App, part: rules::Part, typed: &str, refusal: Option<wire::Refusal>) {
    let window = s.windows.ids()[0];
    let opening = s.panes.sign_ins.open_personal_form();
    let page = &mut s.panes.sign_ins.secrets;
    let name = page
        .opened
        .as_deref()
        .expect("a pictured editor has an open row");
    let shown = page
        .book
        .reviewed_edit(name, part)
        .expect("the pictured row can be edited");
    let mut form = Form::new(window, opening, part, shown);
    if part == rules::Part::Websites {
        form.fields[0] = TextEdit::new(typed);
    } else {
        form.fields[0] = TextEdit::new(typed).secure();
    }
    form.note = refusal.and_then(rules::refusal);
    page.edit = Some(form);
}
