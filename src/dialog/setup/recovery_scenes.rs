//! Pictures of restoring a vault on a computer that replaces the last one
//! lost, drawn as pages of the whole-window setup (`full.rs`): the same
//! head, parts column, step and foot, fed from sample pages (`pages`) that
//! no run of `ck` sends. Each page is a scene, `setup-recovery-<mode>`.
//! Nothing here reads, sends or saves anything, and the buttons do nothing.
//!
//! Where setup has no part for something on a page, the nearest part the
//! app already draws stands in for it:
//! - the masked password field is Sign-ins & keys' recovery import field
//!   (`recovery_import::masked_field`);
//! - the chosen file stands in the quiet box those dialogs name a file in
//!   (`passkey_file::named_file`);
//! - the computers are drawn as Backup & Restore lists them, in a card of
//!   that place's face.

use alfonso_core::panes::setup::Standing;
use alfonso_core::setup::state::Part;
use alfonso_core::setup::{Action, PartState, PlanPart};
use rune::{Cx, El, TextEdit, Tx, col, el, row, text};

use super::draw::{self as sheet, choice_key};
use super::full;
use super::scenes::not_set_up;
use super::{Dialog, Opened};
use crate::dialog::recovery_import::masked_field;
use crate::dialog::{ROOT, Weight, foot_action, frame_text, hint_line};
use crate::icons;
use crate::state::{App, InWindow};
use crate::ui::action::{self, Size};
use crate::ui::choice_card::{Card, Mark, choice_card};
use crate::ui::scale::{RADIUS_CARD, S4, S6, S8, S10, S12, S16, TEXT};
use crate::ui::secret_words::{self, SecretWords};
use crate::ui::{REGULAR, SEMIBOLD, icon};

mod pages;
#[cfg(test)]
tests_in! { dialogs: mod tests; }

use pages::{Bit, Page, Reached};

/// The page's main button, and the one beside it.
const GO: &str = "setup-recovery-go";
const BACK: &str = "setup-recovery-back";
const FIELD: &str = "setup-recovery-field";
const WORDS: &str = "setup-recovery-word";
const FILE: &str = "setup-recovery-file";
const FOOT: &str = "setup-recovery-foot";
/// The masked samples: four letters a word, twelve for a password, which
/// the fields draw as dots.
const SAMPLE_WORD: &str = "word";
const SAMPLE_SECRET: &str = "sample-12chr";

/// The page a scene shows, with the masked fields its page draws.
pub(crate) struct Sample {
    mode: &'static str,
    words: SecretWords,
    field: TextEdit,
}

impl Sample {
    fn new(mode: &'static str) -> Self {
        let mut words = SecretWords::default();
        words.ready(alfonso_core::wire::recovery::WORD_COUNT);
        for at in 0..words.len() {
            words.field(at).text = SAMPLE_WORD.into();
        }
        let mut field = TextEdit::default().secure();
        field.text = SAMPLE_SECRET.into();
        Self { mode, words, field }
    }
}

/// Opens setup as the whole window, on the welcome a computer without
/// CortexKit shows, with page `mode` in place of setup's own step.
fn show(s: &mut App, mode: &'static str) {
    not_set_up(s);
    let mut opened = Opened::new(None);
    opened.full = true;
    opened.recovery = Some(Box::new(Sample::new(mode)));
    let which = s.windows.first_id();
    s.open_dialog(which, Dialog::Setup(Box::new(opened)));
}

/// A scene's name: `setup-recovery-` and the page's name, or the other
/// name given where the page's own would repeat a scene setup already has.
macro_rules! scene_name {
    ($mode:literal) => {
        concat!("setup-recovery-", $mode)
    };
    ($mode:literal, $name:literal) => {
        concat!("setup-recovery-", $name)
    };
}

macro_rules! scenes {
    ($($mode:literal $(as $name:literal)?),* $(,)?) => {
        &[$((scene_name!($mode $(, $name)?), |s| show(s, $mode))),*]
    };
}

/// One scene a page, in the order of [`pages::MODES`]. The words page is
/// `setup-recovery-words-entry`: `setup-recovery-words` is already the
/// scene of setup's recorded recovery-words stream.
pub(crate) const SCENES: &[crate::Scene] = scenes!(
    "computer",
    "account",
    "key",
    "linux",
    "passkey",
    "password",
    "words" as "words-entry",
    "old",
    "check",
    "pick",
    "none",
    "skipped",
    "network",
    "missing",
    "method",
    "copy",
    "verifying",
    "interrupted",
    "stopped",
    "abandon",
    "noaccount",
    "email",
    "done",
    "older",
    "registry",
    "earlier",
    "resumeImport",
    "replace",
    "replaceLater",
    "saved",
    "blocked",
    "access",
    "revoke",
    "again",
    "checking",
    "removed",
    "uncertain",
    "finish",
    "changed",
    "legacy",
    "failedCheck",
    "wrong",
    "pending",
    "busy",
);

/// The whole window for the sample page, laid out as `full::frame` lays
/// out setup's own.
pub(super) fn frame(s: &InWindow, sample: &Sample, cx: &Cx<App>) -> El {
    let p = &s.palette;
    let page = pages::of(sample.mode);
    let width = cx.layout_size(ROOT).map_or(0., |size| size[0]);
    let head = full::head(s, Some(pages::SUBTITLE.into()));
    let body = row()
        .key("setup-window-body")
        .w_full()
        .grow(1.)
        .min_h(0.)
        .child(parts(s, sample.mode))
        .child(
            row()
                .grow(1.)
                .min_w(0.)
                .h_full()
                .justify_center()
                .child(step(s, sample, &page).max_w(full::STEP).pt(S4)),
        );
    col()
        .key("setup-recovery")
        .role("group")
        .label(alfonso_core::panes::setup::TITLE)
        .w_full()
        .h_full()
        .fill(p.sheet)
        .child(el().key(full::BAR).w_full().h(crate::shell::TITLE_BAR))
        .child(head.draw(s, width))
        .child(body)
        .child(foot(s, &page))
}

/// The parts column, as `draw::parts` draws setup's own, under the page's
/// heading in place of the count of parts.
fn parts(s: &App, mode: &str) -> El {
    let p = &s.palette;
    col()
        .key("setup-parts")
        .w(full::PARTS)
        .h_full()
        .min_h(0.)
        .fill(p.sheet_2)
        .border_sides([0., 1., 0., 0.], p.rule)
        .border_layout()
        .child(
            row().w_full().px(14.).pt(14.).pb(S8).child(
                frame_text(pages::PARTS_HEADING, 11., 14., SEMIBOLD, p.ink_3).role("heading"),
            ),
        )
        .child(
            col()
                .key(sheet::PARTS_LIST)
                .role("list")
                .w_full()
                .min_h(0.)
                .grow(1.)
                .scroll(rune::ScrollSpec::default())
                .children(pages::parts(mode).into_iter().enumerate().map(
                    |(at, (name, reached))| {
                        sheet::part_row(p, &part(name, reached), Standing::UnderWay)
                            .key(sheet::part_key(at))
                    },
                )),
        )
}

/// A part as setup reports it, so its row takes setup's own mark: done,
/// at work, in need of attention, stopped (setup's mark for a part it
/// skipped), or not reached yet.
fn part(name: &str, reached: Reached) -> Part {
    let (state, line) = match reached {
        Reached::Waiting => (Some(PartState::Waiting), "Waiting"),
        Reached::Done => (Some(PartState::Done), "Done"),
        Reached::Here(line @ "Needs attention") => (Some(PartState::Limited), line),
        Reached::Here(line @ "Stopped") => (Some(PartState::Skipped), line),
        Reached::Here(line) => (Some(PartState::Working), line),
    };
    Part {
        plan: PlanPart {
            component: name.to_owned(),
            name: name.to_owned(),
            module_id: None,
            action: Action::Keep,
            version: None,
            from_version: None,
            planned: String::new(),
            download_bytes: 0,
            limit: None,
            finish: None,
        },
        state,
        text: Some(line.to_owned()),
        done_bytes: None,
        total_bytes: None,
        reason: None,
        command: None,
    }
}

/// The step on the right: the page's title, then its parts in order. A run
/// of choices stands together as setup's question cards do, and a run of
/// computers in one card.
fn step(s: &InWindow, sample: &Sample, page: &Page) -> El {
    let p = &s.palette;
    let mut column = sheet::step_column().child(sheet::title(p, page.title));
    let mut bits = page.bits.iter().peekable();
    let mut choice_at = 0;
    while let Some(bit) = bits.next() {
        column = column.child(match bit {
            Bit::Para(line) => sheet::words(line, 14., REGULAR, p.ink_2),
            Bit::Hint(line) => sheet::words(line, 13., REGULAR, p.ink_3),
            Bit::Note(line) => sheet::notice(p, line, p.warn, &icons::CIRCLE_ALERT),
            Bit::File => file(s),
            Bit::Field(label) => masked_field(s, FIELD, label, &sample.field, true, spare),
            Bit::Words => {
                secret_words::grid(s, &sample.words, WORDS, spare_word, |_, _, _| false).pt(S4)
            }
            Bit::Choice { .. } => {
                let mut cards = vec![card(s, choice_at, bit)];
                choice_at += 1;
                while let Some(next) = bits.next_if(|next| matches!(next, Bit::Choice { .. })) {
                    cards.push(card(s, choice_at, next));
                    choice_at += 1;
                }
                col().w_full().gap(S8).pt(S6).children(cards)
            }
            Bit::Computer { .. } => {
                let mut rows = vec![computer(s, bit)];
                while let Some(next) = bits.next_if(|next| matches!(next, Bit::Computer { .. })) {
                    rows.push(computer(s, next));
                }
                col()
                    .key("setup-recovery-computers")
                    .w_full()
                    .min_w(0.)
                    .px(S16)
                    .py(14.)
                    .gap(S12)
                    .radius(12.)
                    .fill(p.sheet)
                    .border(1., p.rule)
                    .border_layout()
                    .children(rows)
            }
        });
    }
    sheet::step_scroll(column)
}

/// An edit to a sample field goes to the app's spare editor, so nothing
/// typed into a picture is kept.
fn spare(s: &mut App) -> &mut TextEdit {
    s.editor_or_spare(|_| None)
}

fn spare_word(s: &mut App, _at: usize) -> &mut TextEdit {
    spare(s)
}

/// A choice as setup's question cards draw it. A picture takes no press.
fn card(s: &App, at: usize, bit: &Bit) -> El {
    let Bit::Choice {
        label,
        detail,
        picked,
    } = bit
    else {
        return el();
    };
    let detail = [(*detail).to_owned()];
    choice_card(
        s,
        Card {
            key: choice_key(at),
            label,
            detail: &detail,
            mark: Mark::Radio(*picked),
            current: *picked,
            aside: None,
            note: None,
            danger: false,
        },
        |_: &mut App, _: &mut Tx| {},
    )
}

/// The chosen recovery file in the quiet box Sign-ins & keys names a file
/// in, with the button that chooses another at its end.
fn file(s: &App) -> El {
    let p = &s.palette;
    row()
        .key(FILE)
        .w_full()
        .min_w(0.)
        .px(S12)
        .py(S10)
        .gap(S12)
        .center_y()
        .radius(RADIUS_CARD)
        .fill(p.sheet_2)
        .child(
            text(pages::FILE_NAME)
                .font(TEXT)
                .color(p.ink)
                .grow(1.)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .child(action::button(
            p,
            pages::CHOOSE_ANOTHER_FILE,
            Weight::Plain,
            Size::Compact,
            true,
        ))
}

/// A computer as Backup & Restore lists it: its name, the line under it,
/// and a Remove… button where the page offers one.
fn computer(s: &App, bit: &Bit) -> El {
    let p = &s.palette;
    let Bit::Computer { name, line, remove } = *bit else {
        return el();
    };
    let words = |value: &str, size: f32, line: f32, ink| {
        text(value)
            .font(rune::TextStyle::new(size, REGULAR).lh(line))
            .color(ink)
            .min_w(0.)
            .shrink()
            .truncate()
    };
    row()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .center_y()
        .child(icon(&icons::MONITOR, 16., p.ink_3).a11y_hidden())
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .role("label")
                .label(format!("{name}. {line}"))
                .child(words(name, 13., 18., p.ink).a11y_hidden())
                .child(words(line, 12., 16., p.ink_3).a11y_hidden()),
        )
        .children(remove.then(|| {
            action::button(p, pages::REMOVE, Weight::Plain, Size::Compact, true).label(
                alfonso_core::spoken::on(pages::REMOVE, name, sentences::Language::English),
            )
        }))
}

/// The foot as `full::foot` draws setup's: Return's hint at the start, the
/// page's second button, then its main one.
fn foot(s: &App, page: &Page) -> El {
    let p = &s.palette;
    row()
        .key(FOOT)
        .w_full()
        .px(full::FOOT_INSET)
        .py(S16)
        .gap(S8)
        .center_y()
        .border_sides([1., 0., 0., 0.], p.rule)
        .border_layout()
        .child(
            row()
                .grow(1.)
                .min_w(0.)
                .center_y()
                .gap(S16)
                .child(hint_line(s, (&["Return"], page.action))),
        )
        .children(
            page.back
                .map(|back| foot_action(s, BACK, back, Weight::Plain).into_control()),
        )
        .child(foot_action(s, GO, page.action, Weight::Primary).into_control())
}
