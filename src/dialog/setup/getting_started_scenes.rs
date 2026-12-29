//! Pictures of sample Getting started pages for a first run, each drawn as a
//! step of setup as the whole window (`super::full`), with its head, its step
//! (title, lead and parts) and its foot's keys and buttons. A named scene shows
//! one page; nothing the app does opens them, and their buttons do nothing.
//! Each page's words and parts are plain sample data in `pages`, drawn by
//! `parts` with the app's existing parts.

#[cfg(any(feature = "tooling", test))]
mod pages;
#[cfg(any(feature = "tooling", test))]
mod parts;
#[cfg(test)]
tests_in! { dialogs: mod tests; }

#[cfg(any(feature = "tooling", test))]
pub(crate) use drawn::draw;

#[cfg(not(any(feature = "tooling", test)))]
pub(crate) const SCENES: &[crate::Scene] = &[];

/// One scene per page, `getting-started-<page>`, in the sample's order.
#[cfg(any(feature = "tooling", test))]
pub(crate) const SCENES: &[crate::Scene] = &[
    ("getting-started-welcome", |s| show(s, "welcome")),
    ("getting-started-plan", |s| show(s, "plan")),
    ("getting-started-installing", |s| show(s, "installing")),
    ("getting-started-about", |s| show(s, "about")),
    ("getting-started-account", |s| show(s, "account")),
    ("getting-started-join", |s| show(s, "join")),
    ("getting-started-models", |s| show(s, "models")),
    ("getting-started-skip-model", |s| show(s, "skip-model")),
    ("getting-started-import", |s| show(s, "import")),
    ("getting-started-google", |s| show(s, "google")),
    ("getting-started-money", |s| show(s, "money")),
    ("getting-started-local", |s| show(s, "local")),
    ("getting-started-progress", |s| show(s, "progress")),
    ("getting-started-safety", |s| show(s, "safety")),
    ("getting-started-phone", |s| show(s, "phone")),
    ("getting-started-backup", |s| show(s, "backup")),
    ("getting-started-recovery", |s| show(s, "recovery")),
    ("getting-started-connections", |s| show(s, "connections")),
    ("getting-started-first", |s| show(s, "first")),
    ("getting-started-profile", |s| show(s, "profile")),
    ("getting-started-hello", |s| show(s, "hello")),
    ("getting-started-waiting", |s| show(s, "waiting")),
    ("getting-started-return", |s| show(s, "return")),
    ("getting-started-project", |s| show(s, "project")),
    ("getting-started-parent", |s| show(s, "parent")),
    ("getting-started-empty", |s| show(s, "empty")),
    ("getting-started-github", |s| show(s, "github")),
    ("getting-started-public", |s| show(s, "public")),
    ("getting-started-clone", |s| show(s, "clone")),
    ("getting-started-exists", |s| show(s, "exists")),
];

/// Shows the page `key` as the whole window.
#[cfg(any(feature = "tooling", test))]
pub(crate) fn show(s: &mut crate::state::App, key: &'static str) {
    *s.getting_started = Some(key);
}

#[cfg(any(feature = "tooling", test))]
mod drawn {
    use alfonso_core::panes::setup as rules;
    use alfonso_core::panes::setup::Standing;
    use alfonso_core::setup::state::Part as SetupPart;
    use alfonso_core::setup::{Action, PartState, PlanPart};
    use rune::{Align, Color, Cursor, Cx, El, ScrollSpec, TextStyle, col, el, row, text};

    use super::pages::{self, Page, Part};
    use super::parts;
    use crate::dialog::setup::draw as sheet;
    use crate::dialog::{Head, ROOT, foot_action, frame_text, head_tile, hint_line};
    use crate::icons;
    use crate::shell::TITLE_BAR;
    use crate::state::{App, InWindow};
    use crate::ui::action::{self, Size, Weight};
    use crate::ui::scale::{
        BODY, CONTROL_REGULAR, HEADING, LABEL, RADIUS_CONTROL, S2, S4, S6, S8, S12, S16, S24,
    };
    use crate::ui::{REGULAR, SEMIBOLD, avatar, icon};

    /// The head's second line: whose setup this is.
    const SUBTITLE: &str = "Alfonso · Setup";
    /// The most the step takes across, its inset included, as setup's step
    /// stands in the whole window.
    const STEP: f32 = 720.;
    /// Setup's step inset at its sides, which the foot keeps at its ends.
    const INSET: f32 = 28.;
    /// The room between a step's parts, and above and below them: a little
    /// closer than setup's own step, so the longest pages stand whole in a
    /// window 640 points high.
    const STEP_GAP: f32 = S12;
    const STEP_Y: f32 = S16;
    /// The parts list's width in setup as the whole window.
    const PARTS: f32 = 340.;
    const BACK: &str = "Back";
    const BACK_ICON: f32 = 14.;

    // The welcome's own sizes, as the app's welcome draws them: it is the
    // one screen that stands alone in the window.
    const WELCOME_TITLE: f32 = 26.;
    const WELCOME_LINE: f32 = 15.;
    const WELCOME_LEADING: f32 = 1.4;
    const WELCOME_TILE: f32 = 64.;
    const WELCOME_TILE_RADIUS: f32 = 18.;
    const WELCOME_GLYPH: f32 = 30.;
    const WELCOME_WIDTH: f32 = 520.;

    /// The page a scene shows, as the whole window, or none.
    pub(crate) fn draw(s: &InWindow, cx: &Cx<App>) -> Option<El> {
        let key = (*s.getting_started)?;
        if key == pages::WELCOME {
            return Some(welcome(s));
        }
        let width = cx.layout_size(ROOT).map_or(0., |size| size[0]);
        let (label, side, step, foot) = if key == pages::INSTALLING {
            installing(s)
        } else {
            let page = pages::page_of(key)?;
            (page.label, None, step(s, page), foot(s, page))
        };
        let p = &s.palette;
        // Setup's head as the whole window draws it, its title the step's
        // name, with no close button.
        let mut head = Head::new(s, label).title_content(
            text(label)
                .font(HEADING)
                .color(p.ink)
                .role("heading")
                .min_w(0.)
                .shrink()
                .truncate(),
        );
        head.tile = Some(head_tile(&icons::PACKAGE_CHECK, p.sheet_2, p.ink));
        head.subtitle = Some(SUBTITLE.into());
        head.close_last = true;
        let body = row()
            .key("getting-started-body")
            .w_full()
            .grow(1.)
            .min_h(0.)
            .children(side)
            .child(
                row()
                    .grow(1.)
                    .min_w(0.)
                    .h_full()
                    .justify_center()
                    .child(step.max_w(STEP)),
            );
        Some(
            col()
                .key("getting-started")
                .role("group")
                .label(label)
                .w_full()
                .h_full()
                .fill(p.sheet)
                .child(el().w_full().h(TITLE_BAR).window_drag())
                .child(head.draw(s, width).window_drag())
                .child(body)
                .child(foot),
        )
    }

    /// The step: the creature over it if the page has one, the title, the
    /// lead and the parts, scrolling under the head as setup's step does.
    fn step(s: &App, page: &Page) -> El {
        let p = &s.palette;
        // The creature stands at the title's start, so a page that has one
        // takes no more height than one that doesn't.
        let creature = page.creature.and_then(|id| {
            let agent = s.model.agents.iter().find(|agent| agent.id == id)?;
            Some(avatar(s, agent, 46.).a11y_hidden())
        });
        let title = row()
            .w_full()
            .min_w(0.)
            .gap(S12)
            .center_y()
            .children(creature)
            .child(
                col()
                    .grow(1.)
                    .min_w(0.)
                    .shrink()
                    .child(sheet::title(p, page.title)),
            );
        scrolled(
            col()
                .w_full()
                .min_w(0.)
                .px(INSET)
                .py(STEP_Y)
                .gap(STEP_GAP)
                .child(title)
                .child(sheet::words(page.lead, 14., REGULAR, p.ink_2))
                .children(parts::parts(s, page.parts)),
        )
    }

    fn scrolled(column: El) -> El {
        col()
            .key("getting-started-step")
            .min_w(0.)
            .grow(1.)
            .shrink()
            .h_full()
            .scroll(ScrollSpec::default())
            .child(column)
    }

    /// The foot as setup's whole window has it: Back at its start, the keys
    /// that work, then Skip and the step's button.
    fn foot(s: &App, page: &Page) -> El {
        let chooses = page.parts.iter().any(|part| match part {
            Part::Opt(_) => true,
            Part::Pair(pair) => pair.iter().any(|part| matches!(part, Part::Opt(_))),
            _ => false,
        });
        let mut hints: Vec<crate::dialog::Hint> = Vec::new();
        if chooses {
            hints.push((&["↑", "↓"][..], rules::CHOOSE));
        }
        hints.push((&["Return"][..], page.action));
        if page.back {
            hints.push((&["Esc"][..], BACK));
        }
        let mut buttons = Vec::new();
        if let Some(skip) = page.skip {
            buttons
                .push(foot_action(s, "getting-started-skip", skip, Weight::Plain).into_control());
        }
        buttons.push(
            foot_action(s, "getting-started-continue", page.action, Weight::Primary).into_control(),
        );
        foot_row(s, page.back.then(|| back(s)), &hints, buttons)
    }

    fn foot_row(
        s: &App,
        leading: Option<El>,
        hints: &[crate::dialog::Hint],
        buttons: Vec<El>,
    ) -> El {
        let p = &s.palette;
        row()
            .key("getting-started-foot")
            .w_full()
            .px(INSET)
            .py(S16)
            .gap(S8)
            .center_y()
            .border_sides([1., 0., 0., 0.], p.rule)
            .border_layout()
            .children(leading)
            .child(
                row()
                    .grow(1.)
                    .min_w(0.)
                    .center_y()
                    .gap(S16)
                    .children(hints.iter().map(|hint| hint_line(s, *hint))),
            )
            .children(buttons)
    }

    /// Back at the foot's start, as a step of adding a sign-in has it.
    fn back(s: &App) -> El {
        let p = &s.palette;
        row()
            .key("getting-started-back")
            .role("button")
            .label(BACK)
            .focusable(true)
            .h(CONTROL_REGULAR)
            .px(S8)
            .gap(S6)
            .center_y()
            .radius(RADIUS_CONTROL)
            .hover(p.sheet_3)
            .cursor(Cursor::Pointer)
            .child(icon(&icons::CHEVRON_LEFT, BACK_ICON, p.ink_2).a11y_hidden())
            .child(text(BACK).font(LABEL).color(p.ink).nowrap())
    }

    /// The install under way: setup's parts list down the side, the count
    /// and what one part does in the step, and the arrows to look through
    /// the parts.
    fn installing(s: &App) -> (&'static str, Option<El>, El, El) {
        let p = &s.palette;
        let list: Vec<SetupPart> = pages::PARTS
            .iter()
            .enumerate()
            .map(|(at, (name, bytes))| sample_part(at, name, *bytes))
            .collect();
        let side = col()
            .key("getting-started-parts")
            .w(PARTS)
            .h_full()
            .min_h(0.)
            .fill(p.sheet_2)
            .border_sides([0., 1., 0., 0.], p.rule)
            .border_layout()
            .child(
                row().w_full().px(14.).pt(14.).pb(S8).child(
                    frame_text(
                        rules::parts_heading(list.len()),
                        11.,
                        14.,
                        SEMIBOLD,
                        p.ink_3,
                    )
                    .role("heading"),
                ),
            )
            .child(
                col()
                    .role("list")
                    .w_full()
                    .min_h(0.)
                    .grow(1.)
                    .scroll(ScrollSpec::default())
                    .children(
                        list.iter()
                            .map(|part| sheet::part_row(p, part, Standing::UnderWay)),
                    ),
            );
        let count = format!("{} of {} installed", pages::INSTALLED, list.len());
        let step = scrolled(
            col()
                .w_full()
                .min_w(0.)
                .px(INSET)
                .py(STEP_Y)
                .gap(STEP_GAP)
                .child(sheet::words(&count, 14., REGULAR, p.ink_2))
                .child(sheet::bar(
                    p,
                    pages::INSTALLED as f32 / list.len() as f32,
                    6.,
                ))
                .child(el().h(S8))
                .child(parts::caption(s, pages::INSTALLING_PART))
                .child(sheet::title(p, pages::INSTALLING_TITLE))
                .child(sheet::words(pages::INSTALLING_LEAD, 14., REGULAR, p.ink_2)),
        );
        let foot = foot_row(
            s,
            None,
            &[(&["←", "→"][..], pages::INSTALLING_EXPLORE)],
            Vec::new(),
        );
        (pages::INSTALLING_LABEL, Some(side), step, foot)
    }

    /// The part at `at` of the install under way: the parts before
    /// [`pages::INSTALLED`] done, the next one downloading, the rest
    /// waiting their turn.
    fn sample_part(at: usize, name: &str, bytes: u64) -> SetupPart {
        let (state, text, done) = match at.cmp(&pages::INSTALLED) {
            std::cmp::Ordering::Less => (Some(PartState::Done), Some("installed"), None),
            std::cmp::Ordering::Equal => (
                Some(PartState::Working),
                Some("downloading"),
                Some(bytes * 2 / 5),
            ),
            std::cmp::Ordering::Greater => (None, None, None),
        };
        SetupPart {
            plan: PlanPart {
                component: name.to_lowercase(),
                name: name.to_owned(),
                module_id: None,
                action: Action::Install,
                version: None,
                from_version: None,
                planned: "would install".to_owned(),
                download_bytes: bytes,
                limit: None,
                finish: None,
            },
            state,
            text: text.map(str::to_owned),
            done_bytes: done,
            total_bytes: done.map(|_| bytes),
            reason: None,
            command: None,
        }
    }

    /// The welcome, laid out as the app's welcome is: the tile, the name and
    /// who makes it, what the two are, and Let's go.
    fn welcome(s: &InWindow) -> El {
        let p = &s.palette;
        let center = |line: &str, style: TextStyle, ink: Color| {
            text(line)
                .font(style)
                .color(ink)
                .w_full()
                .align(Align::Center)
                .wrap()
        };
        let tile = row()
            .size(WELCOME_TILE, WELCOME_TILE)
            .center()
            .radius(WELCOME_TILE_RADIUS)
            .fill(p.sheet)
            .border(1., p.rule)
            .border_layout()
            .a11y_hidden()
            .child(icon(&icons::PACKAGE_CHECK, WELCOME_GLYPH, p.ink));
        let column = col()
            .w_full()
            .max_w(WELCOME_WIDTH)
            .px(S24)
            .items_center()
            .gap(S16)
            .child(tile)
            .child(
                col()
                    .w_full()
                    .items_center()
                    .gap(S2)
                    .child(
                        center(
                            pages::WELCOME_TITLE,
                            TextStyle::new(WELCOME_TITLE, SEMIBOLD)
                                .lh((WELCOME_TITLE * WELCOME_LEADING).round()),
                            p.ink,
                        )
                        .role("heading")
                        .label(pages::WELCOME_TITLE),
                    )
                    .child(center(pages::WELCOME_BY, BODY, p.ink_3)),
            )
            .child(center(
                pages::WELCOME_LINE,
                TextStyle::new(WELCOME_LINE, REGULAR).lh((WELCOME_LINE * WELCOME_LEADING).round()),
                p.ink_2,
            ))
            .child(el().h(S2))
            .child(
                action::pointer_focus(
                    p,
                    pages::WELCOME_GO,
                    Weight::Primary,
                    Size::Form,
                    None,
                    true,
                )
                .key("getting-started-go"),
            )
            .child(
                col()
                    .items_center()
                    .child(el().h(S4))
                    .child(hint_line(s, (&["Return"], pages::WELCOME_GO))),
            );
        col()
            .key("getting-started-welcome")
            .w_full()
            .h_full()
            .center()
            .fill(p.paper)
            .child(el().absolute(0., 0.).w_full().h(TITLE_BAR).window_drag())
            .child(column)
    }
}
