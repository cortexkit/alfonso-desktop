//! The window itself: the column at the left with the Fonso and the list of
//! pages, on its creature's own ground, and at the right the shown page
//! between its title and its foot.

use alfonso_core::model::Agent;
use alfonso_core::panes::archive as archive_rules;
use alfonso_core::panes::details_dialog as details_rules;
use alfonso_core::panes::details_dialog::elsewhere::Control;
use alfonso_core::panes::details_dialog::window::{self as rules, Part};
use rune::{Align, Cursor, El, Icon, ScrollSpec, Tx, col, el, row, text};

use super::super::{RETIRE, archive, avatar, elsewhere, folders, open_retire, retire};
use super::cards::{card, dot};
use super::inner::{self, Inner};
use super::{
    ARCHIVING, BACK, Opened, PAGE, SCROLL, Window, about, closing, follow_archive, github,
    list_key, mail, over, parts, permissions, save_bar, show,
};
use crate::creatures::PickerSize;
use crate::dialog::persona_config;
use crate::dialog::{BODY_TAB, Chrome, Foot, Ground, Surface};
use crate::icons;
use crate::state::{App, InWindow};
use crate::ui::icon;
use crate::ui::scale::{
    CONTROL_REGULAR, DETAILS_LISTED, DETAILS_NAME, DETAILS_NARROW, DETAILS_PAGE, DETAILS_PURPOSE,
    DETAILS_SHOWN, LABEL, META, RADIUS_CARD, RADIUS_CONTROL, S2, S6, S8, S10, S12, S16, S24, TEXT,
};

const COLUMN: f32 = 264.;
const COLUMN_INSET: f32 = 16.;
/// The room under the list for Archive… and Retire….
const COLUMN_FOOT: f32 = 50.;
/// In a window lower than this the left column has no room for everything, and
/// the Fonso's avatar over the list of pages is drawn smaller.
const SHORT: f32 = 640.;
const PURPOSE_WIDTH: f32 = 224.;
const PAGE_ROW: f32 = 34.;
const HEAD: f32 = 60.;
/// The foot has one height with the keys, the bar or a page's buttons in it,
/// so nothing above it moves when one takes another's place.
const FOOT: f32 = 50.;
const CLOSE: f32 = 28.;

pub(in crate::dialog::details) fn surface(
    s: &InWindow,
    opened: &Opened,
    held: &Window,
    room: [f32; 2],
) -> Surface {
    let agent = if opened.retirement_sent() {
        &opened.original
    } else {
        s.agent(opened.agent()).unwrap_or(&opened.original)
    };
    let available = held.scene_width.map_or(room[0], |width| room[0].min(width));
    let width = rules::WIDTH.min((available - 2. * rules::CLEAR).max(0.));
    let height = rules::HEIGHT.min((room[1] - 2. * rules::CLEAR).max(0.));
    let narrow = available < rules::NARROW;
    held.narrow.set(narrow);
    let column_wide = if narrow { DETAILS_NARROW } else { COLUMN };
    let mail_inside = mail::inside(s, opened);
    let (inside, head_style) = match mail_inside {
        Some((inside, style)) => (Some(inside), style),
        None => (inner::of(s, opened, agent), HeadStyle::default()),
    };
    // The keyboard waits on the window itself where a page inside asks for
    // a hold or has nothing to press yet.
    let focus_surface = inside.is_some() || opened.refocus_add;
    let ended = over(s, opened);
    // Controls of the made-of pages have no place of their own in Tab's
    // order; what stands around them then has none either.
    let tab = match held.part.tab() {
        Some(_) if inside.is_none() => persona_config::tab_place(&held.made),
        _ => BODY_TAB,
    };
    let page = page(
        s,
        opened,
        held,
        agent,
        (inside, head_style),
        width - column_wide,
        tab,
    );
    let column = if narrow {
        narrow_column(s, opened, held, agent, ended)
    } else {
        column(s, opened, held, agent, height, ended)
    };
    let body = row()
        .w_full()
        .h(height)
        .min_h(0.)
        .child(column)
        .child(page)
        // After the page in Tab's order, since Tab goes from the list into it.
        .children((!ended && !narrow).then(|| {
            ends(s, opened, agent, tab)
                .w(COLUMN - 2. * COLUMN_INSET)
                .pin(Some(COLUMN_INSET), None, None, Some(14.))
        }))
        .child(
            crate::dialog::close_button(s)
                .press_on_return()
                .tab_index(0)
                .pin(None, Some((HEAD - CLOSE) / 2.), Some(S24 - 6.), None),
        );
    Surface {
        width,
        label: agent.name.clone(),
        ground: Ground::Flat(s.palette.paper),
        chrome: Chrome {
            padding: 0.,
            scroll: false,
            focus_surface,
        },
        body,
    }
}

fn column(
    s: &InWindow,
    opened: &Opened,
    held: &Window,
    agent: &Agent,
    height: f32,
    ended: bool,
) -> El {
    let p = &s.palette;
    let short = height < SHORT;
    let purpose = s
        .data
        .details
        .by_agent
        .get(opened.agent())
        .and_then(|details| details.purpose.as_deref());
    let place = elsewhere::place(s, opened.agent());
    let who = col()
        .w_full()
        .min_w(0.)
        .shrink_by(0.)
        .items_center()
        .child(avatar::large(
            s,
            opened,
            agent,
            if short {
                PickerSize::LowPortrait
            } else {
                PickerSize::Portrait
            },
        ))
        .child(
            text(agent.name.clone())
                .font(DETAILS_NAME)
                .color(p.ink)
                .max_w(COLUMN - 2. * COLUMN_INSET)
                .min_w(0.)
                .truncate()
                .help(agent.name.clone())
                .mt(S8),
        )
        .children(place.map(|(words, silent)| {
            let ink = if silent { p.page_warning } else { p.ink_2 };
            row()
                .key("details-place")
                .max_w(COLUMN - 2. * COLUMN_INSET)
                .min_w(0.)
                .gap(S6)
                .center_y()
                .mt(S2)
                .child(icon(&icons::MONITOR, 14., ink).a11y_hidden())
                .child(
                    text(words)
                        .font(LABEL)
                        .color(ink)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
        }))
        .children(purpose.map(|purpose| {
            text(purpose.to_owned())
                .key("details-column-purpose")
                .font(DETAILS_PURPOSE)
                .color(p.ink_2)
                .align(Align::Center)
                .max_w(PURPOSE_WIDTH)
                .min_w(0.)
                .wrap()
                .max_lines(if short { 2 } else { 3 })
                .help(purpose.to_owned())
                .mt(4.)
        }));
    let list = (!ended).then(|| list(s, opened, held, agent));
    col()
        .w(COLUMN)
        .h_full()
        .shrink_by(0.)
        .px(COLUMN_INSET)
        .pt(if short { S16 } else { S24 })
        .pb(COLUMN_FOOT)
        .gap(if short { S12 } else { S16 })
        .gradient(p.fleet_wash(agent), p.summary_wash(agent))
        .child(who)
        .children(list)
}

/// The column where there is no room for words: the Fonso's avatar and the pages'
/// signs, each with its name as its help.
fn narrow_column(s: &InWindow, opened: &Opened, held: &Window, agent: &Agent, ended: bool) -> El {
    let p = &s.palette;
    let place = elsewhere::place(s, opened.agent());
    col()
        .w(DETAILS_NARROW)
        .h_full()
        .shrink_by(0.)
        .px(S8)
        .py(S16)
        .gap(S12)
        .items_center()
        .gradient(p.fleet_wash(agent), p.summary_wash(agent))
        .child(
            row()
                .shrink_by(0.)
                .role("img")
                .label(agent.name.clone())
                .help(agent.name.clone())
                .child(avatar::small(s, opened, agent)),
        )
        .children(place.map(|(words, silent)| {
            let ink = if silent { p.warn } else { p.ink_2 };
            row()
                .key("details-place")
                .shrink_by(0.)
                .role("img")
                .label(words.clone())
                .help(words)
                .child(icon(&icons::MONITOR, 14., ink))
        }))
        .children((!ended).then(|| list(s, opened, held, agent)))
}

fn sign(part: Part) -> &'static Icon {
    match part {
        Part::About => &icons::USER,
        Part::Abilities => &icons::PLUG,
        Part::Mail => &icons::MAIL,
        Part::Skills => &icons::BOOK_OPEN,
        Part::Automations => &icons::WORKFLOW,
        Part::Permissions => crate::shell::place_icon(part.words()),
        Part::Folders => &icons::FOLDER,
        Part::GitHub => &icons::GITHUB,
        Part::Memory => &icons::BRAIN,
        Part::Tools => &icons::WRENCH,
        Part::Workers => &icons::USERS,
    }
}

/// The number at a page's right; none where it isn't known.
fn count(s: &App, opened: &Opened, part: Part) -> Option<usize> {
    let made = opened.made_of();
    match part {
        Part::Abilities => {
            let (plugins, abilities) = persona_config::access_lists(s, made);
            let off: &[&str] = if persona_config::mail_limit::is_limited(s, made) {
                &[
                    persona_config::LEGACY_MAIL,
                    alfonso_core::wire::mail::GMAIL,
                    alfonso_core::wire::mail::APPLE_MAIL,
                ]
            } else if s.data.mail.available() {
                &[persona_config::LEGACY_MAIL]
            } else {
                &[]
            };
            rules::abilities_on_except(plugins, abilities, off)
        }
        Part::Skills => {
            let held = s.data.configurations.of(opened.agent())?;
            rules::skills_on(held.read.as_ref()?)
        }
        Part::Automations => persona_config::automations(s, made),
        Part::Permissions => permissions::count(s, opened).filter(|count| *count > 0),
        Part::Folders => folders::count(s, opened),
        Part::Mail => mail::local(s, opened)
            .then(|| {
                s.data
                    .mail
                    .inbox(opened.agent())?
                    .overview
                    .as_ref()
                    .map(|one| one.assignments.len())
            })
            .flatten()
            .filter(|count| *count > 0),
        Part::About | Part::GitHub | Part::Memory | Part::Tools | Part::Workers => None,
    }
}

fn list(s: &InWindow, opened: &Opened, held: &Window, agent: &Agent) -> El {
    let p = &s.palette;
    let narrow = held.narrow.get();
    let changed: Vec<Part> = persona_config::changed_tabs(s, &held.made)
        .into_iter()
        .map(Part::of)
        .collect();
    let rows = rules::parts(github(s, opened), s.data.mail.available()).flat_map(|part| {
        let on = part == held.part;
        let count = count(s, opened, part);
        let changed = changed.contains(&part) || part == Part::Mail && held.mail.dirty();
        let spoken = std::iter::once(part.words().to_owned())
            .chain(count.map(|count| count.to_string()))
            .chain(changed.then(|| rules::NOT_SAVED.to_owned()))
            .collect::<Vec<_>>()
            .join(", ");
        let line = part.starts_group().then(|| {
            el().h(1.)
                .mx(10.)
                .my(5.)
                .shrink_by(0.)
                .fill(p.ink.alpha(0.09))
                .a11y_hidden()
        });
        let row = row()
            .key(list_key(part))
            .role("tab")
            .label(spoken)
            .focus_selected(on)
            .focusable(true)
            // The shown page is the list's one stop for Tab; the arrows reach
            // the others.
            .tab_index(if on { BODY_TAB } else { -1 })
            .keyboard_focus_only()
            .cursor(Cursor::Pointer)
            .w_full()
            .h(PAGE_ROW)
            .shrink_by(0.)
            .px(S10)
            .gap(S10)
            .center_y()
            .radius(RADIUS_CARD);
        let picture = icon(sign(part), 15., if on { p.ink } else { p.ink_2 }).a11y_hidden();
        let row = if narrow {
            row.px(0.)
                .justify_center()
                .help(part.words())
                .child(picture)
                .children(changed.then(|| dot(s).a11y_hidden().pin(None, Some(S6), Some(S6), None)))
        } else {
            row.child(picture)
                .child(
                    text(part.words())
                        .font(if on { DETAILS_SHOWN } else { DETAILS_LISTED })
                        .color(p.ink)
                        .grow(1.)
                        .a11y_hidden(),
                )
                .children(changed.then(|| dot(s).a11y_hidden()))
                .children(count.map(|count| {
                    text(count.to_string())
                        .font(META)
                        .color(p.ink_3)
                        .a11y_hidden()
                }))
        };
        let row = if on {
            let row = row.fill(p.sheet.alpha(0.85));
            if opened.form_open() {
                row
            } else {
                row.autofocus()
            }
        } else {
            row.hover(p.sheet.alpha(0.4))
        };
        line.into_iter()
            .chain([row.on_press(move |s: &mut App, tx: &mut Tx| show(s, part, tx))])
    });
    col()
        .key("details-pages")
        .role("tablist")
        .label(rules::list_label(&agent.name))
        .w_full()
        .min_w(0.)
        .min_h(0.)
        .grow(1.)
        .shrink()
        .gap(S2)
        .scroll(ScrollSpec::default())
        .children(rows)
}

/// The buttons of [`ends`] that take a press now, for the arrow keys.
pub(super) fn end_keys(s: &App, opened: &Opened) -> Vec<String> {
    let going = opened.archive.is_none() && archive::can_resume(s, opened.agent());
    let archives = if going {
        Some(ARCHIVING)
    } else {
        archive::row_control(s, opened.agent())
            .button()
            .map(|_| archive::ROW)
    };
    let retires = retire::row_control(s, opened.agent())
        .button()
        .map(|_| RETIRE);
    archives
        .into_iter()
        .chain(retires)
        .map(str::to_owned)
        .collect()
}

/// Archive… and Retire…, at the column's lower edge or at the end of About,
/// or where only another computer can do it, the words that say so.
fn ends(s: &InWindow, opened: &Opened, agent: &Agent, tab: i32) -> El {
    let p = &s.palette;
    let going = opened.archive.is_none() && archive::can_resume(s, opened.agent());
    let archives = if going {
        Some(quiet(
            s,
            ARCHIVING,
            rules::ARCHIVING,
            p.ink_2,
            true,
            tab,
            follow_archive,
        ))
    } else {
        match archive::row_control(s, opened.agent()) {
            Control::Button { enabled } => Some(
                quiet(
                    s,
                    archive::ROW,
                    archive_rules::ARCHIVE_MORE,
                    p.ink_2,
                    enabled,
                    tab,
                    archive::enter,
                )
                .label(archive_rules::archive_button(&agent.name))
                .help(archive::row_offer(s, opened.agent()).into_owned()),
            ),
            Control::There(words) => Some(there(s, "details-archive-there", words)),
            Control::Nothing => None,
        }
    };
    let retires = match retire::row_control(s, opened.agent()) {
        Control::Button { enabled } => Some(
            quiet(
                s,
                RETIRE,
                details_rules::RETIRE,
                p.danger,
                enabled,
                tab,
                open_retire,
            )
            .label(details_rules::retire_title(&agent.name))
            .help(details_rules::RETIRE_SUMMARY),
        ),
        Control::There(words) => Some(there(s, "details-retire-there", words)),
        Control::Nothing => None,
    };
    row()
        .key("details-ends")
        .h(CONTROL_REGULAR)
        .min_w(0.)
        .gap(S8)
        .center_y()
        .children(archives)
        .child(el().grow(1.))
        .children(retires)
}

pub(super) fn quiet(
    s: &App,
    key: &'static str,
    words: &'static str,
    ink: rune::Color,
    enabled: bool,
    tab: i32,
    press: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> El {
    let p = &s.palette;
    let control = row()
        .key(key)
        .h(CONTROL_REGULAR)
        .px(S10)
        .center_y()
        .shrink_by(0.)
        .radius(RADIUS_CONTROL)
        .role("button")
        .label(words)
        .focusable(enabled)
        .disabled(!enabled)
        .tab_index(tab)
        .keyboard_focus_only()
        .cursor(crate::ui::hand_if(enabled))
        .child(
            text(words)
                .font(LABEL)
                .color(if enabled { ink } else { p.faint_words() })
                .nowrap(),
        );
    if enabled {
        crate::ui::pressable(control.hover(p.sheet.alpha(0.4)), press)
    } else {
        control
    }
}

fn there(s: &App, key: &'static str, words: String) -> El {
    text(words.clone())
        .key(key)
        .font(TEXT)
        .color(s.palette.ink_3)
        .min_w(0.)
        .shrink()
        .truncate()
        .px(S10)
        .help(words)
}

fn page(
    s: &InWindow,
    opened: &Opened,
    held: &Window,
    agent: &Agent,
    inside: (Option<Inner>, HeadStyle),
    width: f32,
    tab: i32,
) -> El {
    let part = held.part;
    let side = col().key(PAGE).h_full().grow(1.).min_w(0.).shrink();
    // The question stands in the foot whatever is shown over it.
    let question = closing::draw(s, opened, tab).map(|question| strip(s).child(question));
    let (inside, style) = inside;
    let Some(inside) = inside else {
        let action = match part {
            Part::Folders => folders::head_action(s, opened, tab),
            Part::Memory => parts::open_memories(s, opened, tab),
            Part::Abilities => persona_config::add_button(s, &held.made),
            Part::Mail => mail::assign(s, opened, tab),
            _ => None,
        };
        let content = match part {
            Part::About => {
                let ends = held
                    .narrow
                    .get()
                    .then(|| ends(s, opened, agent, tab).w_full().shrink_by(0.));
                scrolled(part.words(), about::cards(s, opened, agent, tab, ends))
            }
            Part::Folders => scrolled(part.words(), folders::cards(s, opened, tab)),
            Part::Permissions => permissions::content(s, opened, &agent.name, width, tab),
            Part::Mail => mail::content(s, opened, tab),
            Part::GitHub => scrolled(part.words(), parts::github(s, opened, &agent.name, tab)),
            Part::Memory => scrolled(part.words(), parts::memory(s, opened)),
            Part::Abilities | Part::Skills | Part::Automations | Part::Tools | Part::Workers => {
                filled(persona_config::in_details(s, &held.made))
            }
        };
        let foot = question.unwrap_or_else(|| {
            match save_bar::draw(s, &held.made, &agent.name, tab, width) {
                Some(bar) => strip(s).child(bar),
                None => keys(s, opened, part, width),
            }
        });
        return side
            .child(head(s, part.words(), None, false, action, tab, style))
            .child(content)
            .child(foot);
    };
    let Inner {
        title,
        subtitle,
        body,
        foot,
        said,
        fills,
        back,
    } = inside;
    let content = if fills {
        filled(vec![
            col()
                .w_full()
                .min_w(0.)
                .min_h(0.)
                .grow(1.)
                .shrink()
                .px(S24)
                .pb(S16)
                .child(body),
        ])
    } else {
        // A page of its own starts at its top, whichever was scrolled before.
        scrolled("inside", vec![body])
    };
    side.child(head(s, &title, subtitle, back, None, tab, style))
        .child(content)
        .children((!said.is_empty()).then(|| {
            col()
                .w_full()
                .min_w(0.)
                .shrink_by(0.)
                .px(S24)
                .pb(S16)
                .child(card(s).px(S16).py(S12).gap(S8).children(said))
        }))
        .child(question.unwrap_or_else(|| foot.standing(s, width, S24, FOOT)))
}

/// The cards of a page, 16 apart, in what scrolls between its title and its
/// foot. Each page's has a key of its own, so another starts at its top.
pub(super) fn scrolled(name: &str, cards: Vec<El>) -> El {
    filled(vec![
        col()
            .key(SCROLL)
            .w_full()
            .min_w(0.)
            .min_h(0.)
            .grow(1.)
            .shrink()
            .px(S24)
            .pb(S16)
            .gap(S16)
            .scroll(ScrollSpec::default())
            .children(cards),
    ])
    .key(format!("details-content-{}", name.to_lowercase()))
}

fn filled(content: Vec<El>) -> El {
    col()
        .w_full()
        .min_w(0.)
        .min_h(0.)
        .grow(1.)
        .shrink()
        .children(content)
}

#[derive(Default)]
pub(super) struct HeadStyle {
    pub sign: Option<El>,
    pub back_to: Option<&'static str>,
}

fn head(
    s: &App,
    title: &str,
    subtitle: Option<String>,
    back: bool,
    action: Option<El>,
    tab: i32,
    style: HeadStyle,
) -> El {
    let p = &s.palette;
    let back = back.then(|| {
        crate::ui::pressable(
            row()
                .key(BACK)
                .h(CLOSE)
                .min_w(CLOSE)
                .ml(-6.)
                .mr(-6.)
                .center()
                .shrink_by(0.)
                .radius(RADIUS_CONTROL)
                .role("button")
                .label(rules::BACK)
                .focusable(true)
                .tab_index(tab)
                .keyboard_focus_only()
                .hover(p.sheet_3)
                .cursor(Cursor::Pointer)
                .child(icon(&icons::CHEVRON_LEFT, 18., p.ink_2))
                .children(
                    style
                        .back_to
                        .map(|words| text(words).font(META).color(p.ink_2).a11y_hidden()),
                ),
            |s, tx| {
                super::super::back(s, tx);
            },
        )
    });
    row()
        .w_full()
        .h(HEAD)
        .shrink_by(0.)
        .min_w(0.)
        .pl(S24)
        .pr(S24 + CLOSE)
        .gap(S12)
        .center_y()
        .children(back)
        .children(style.sign)
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .child(
                    text(title.to_owned())
                        .font(DETAILS_PAGE)
                        .color(p.ink)
                        .role("heading")
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
                .children(subtitle.map(|line| {
                    text(line)
                        .font(TEXT)
                        .color(p.ink_3)
                        .min_w(0.)
                        .shrink()
                        .truncate()
                })),
        )
        .children(action)
}

/// The foot's line, for the bar.
fn strip(s: &App) -> El {
    row()
        .w_full()
        .h(FOOT)
        .shrink_by(0.)
        .min_w(0.)
        .px(S24)
        .center_y()
        .border_sides([1., 0., 0., 0.], s.palette.rule)
        .border_layout()
}

/// The keys of the shown page.
fn keys(s: &InWindow, opened: &Opened, part: Part, width: f32) -> El {
    use alfonso_core::panes::details_dialog::Page;
    let mut foot = match &opened.page {
        Page::Identity(edit) => Foot::new(
            edit.avatar
                .is_some()
                .then_some([
                    (&["\u{2190}", "\u{2192}"][..], details_rules::TYPE),
                    (&["R"][..], details_rules::RANDOMIZE),
                ])
                .into_iter()
                .flatten()
                .chain([(&["Return"][..], alfonso_core::panes::hire::SAVE)]),
        ),
        Page::Purpose(_) => Foot::new([(&["Return"][..], alfonso_core::panes::hire::SAVE)]),
        _ => Foot::new([
            (&["\u{2191}", "\u{2193}"][..], rules::PAGE_HINT),
            (&["\u{2192}"][..], rules::INTO_HINT),
        ]),
    };
    let row_open =
        matches!(opened.page, Page::Identity(_) | Page::Purpose(_)) && part == Part::About;
    foot.escape_action(
        if row_open || (opened.on_about() && opened.questions.editing()) {
            details_rules::CANCEL
        } else {
            rules::CLOSE_HINT
        },
    );
    foot.standing(s, width, S24, FOOT)
}
