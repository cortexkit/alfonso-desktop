//! The title bar and the open rail drawn with Rune kit's own shell parts,
//! beside the ones `shell.rs` draws by hand, to compare the two
//! (`--frame-kit` on the command line).
//!
//! The collapsed rail still comes from `shell.rs`; the kit draws only the
//! expanded rail.

use alfonso_core::model::{AgentState, harness_name};
use alfonso_core::panes::rail::{Heading, Row, lay_out};
use rune::{Cx, El, col, row};
use rune_kit::IconButton;
use rune_kit::IconButtonVariant;
use rune_kit::shell::{
    RowStatus, Sidebar, SidebarHeader, SidebarRow, SidebarSection, TabItem, TabOrientation,
    TabReorder, TabStrip, WindowTitlebar,
};

use crate::icons;
use crate::shell::{self, RAIL_OPEN, TITLE_BAR, WINDOW_BUTTONS_END};
use crate::state::{App, InWindow};
use crate::ui::avatar;
use crate::ui::scale::{S2, S8};
use crate::views::Reach;

/// The key of the tab strip's element, which the strip measures itself by.
const STRIP: &str = "views";

/// The title bar: back and forward, the views as the kit's tab strip, then
/// what `shell.rs` puts at the bar's end. `layer` takes what the strip draws
/// over the window while a tab is dragged.
pub fn title_bar(s: &InWindow, cx: &mut Cx<App>, layer: &mut Vec<El>) -> El {
    let k = &s.kit;
    let window = s.id();
    let insets = cx.chrome_insets();
    let tabs = s
        .views()
        .iter()
        .filter(|view| view.reach() == Some(Reach::Tab))
        .map(|view| {
            let id = view.id.clone();
            let anchor = format!("t-{id}");
            let open = s
                .window()
                .menu
                .as_ref()
                .is_some_and(|menu| menu.anchored_to(&anchor));
            let tab = TabItem::new(view.id.as_str(), view.title())
                .closable(false)
                .decorate(move |tab, _| {
                    crate::menu::trigger(tab, open).on_secondary_press(move |s: &mut App, _, tx| {
                        crate::pages::menu(s, &id, anchor.clone(), tx);
                    })
                });
            // A view of one Alfonso leads with its creature.
            let creature = match s.groups_shown(window, view).as_slice() {
                [(_, agent)] => s.agent(agent).map(|agent| avatar(s, agent, 16.)),
                _ => None,
            };
            match creature {
                Some(creature) => tab.avatar(creature),
                None => tab.icon(shell::page_icon(view.template_name())),
            }
        });
    let showing = s.view();
    let strip = TabStrip::new(STRIP, TabOrientation::Horizontal)
        .label("Views")
        .tabs(tabs)
        // Neither a place nor a quick session is a tab.
        .active(
            (showing.reach() == Some(Reach::Tab) && !crate::rail::quick_area::stands(s, window))
                .then_some(showing.id.as_str()),
        )
        .viewport_width(cx.layout_size(STRIP).map(|size| size[0]))
        .drag_state(&s.window().tab_drag, move |s: &mut App| {
            &mut s.windows.get_mut(window).tab_drag
        })
        .trailing_action(
            IconButton::new(&icons::PLUS)
                .variant(IconButtonVariant::GhostMuted)
                .label("New page")
                .on_press(|s: &mut App, tx: &mut rune::Tx| {
                    crate::pages::act(s, alfonso_core::views::PageAction::New, tx)
                })
                .build(k)
                .key("new-page"),
        )
        .on_select(|s: &mut App, key, tx| s.open_view_keyed(key, tx))
        .on_double_click(|s: &mut App, id, tx| {
            s.open_view_keyed(id, tx);
            crate::pages::act(s, alfonso_core::views::PageAction::Rename, tx);
        })
        .on_reorder(|s: &mut App, moved: TabReorder, tx| {
            crate::pages::drag(s, tx.window_key(), &moved.id, moved.to)
        })
        .build_layered(k, layer);
    let arrow = |key: &'static str, name: &'static str, shape: &'static rune::Icon, forward| {
        IconButton::new(shape)
            .variant(IconButtonVariant::GhostMuted)
            .label(name)
            .disabled(!s.can_go(window, forward))
            .on_press(move |s: &mut App, tx: &mut rune::Tx| s.go(forward, tx))
            .build(k)
            .key(key)
            .keyboard_focus_only()
            .preserve_focus_on_press(true)
    };
    let mut bar = WindowTitlebar::from_insets(insets)
        .key("title-bar")
        .height(TITLE_BAR)
        .fill(s.palette.paper)
        // macOS draws its window buttons at the left of the bar, so the
        // tabs start well clear of them.
        .leading_padding(if insets.leading > 0. {
            (WINDOW_BUTTONS_END - insets.leading).max(0.) + 20.
        } else {
            12.
        })
        .trailing_padding(shell::VIEW_INSET + shell::PANE_INSET)
        .gap(S8)
        .leading(
            row()
                .gap(S2)
                .center_y()
                .child(arrow("go-back", "Go back", &icons::CHEVRON_LEFT, false))
                .child(arrow(
                    "go-forward",
                    "Go forward",
                    &icons::CHEVRON_RIGHT,
                    true,
                )),
        )
        .tabs(strip);
    for control in shell::trailing(s, cx) {
        bar = bar.trailing(control);
    }
    bar.build(k)
}

/// The rail, open: the kit's sidebar, headed by the rail's own header, with
/// one row for each Alfonso (its creature, its name, what it runs in, a
/// count of what waits on the person or a spinner while it works), then
/// how many Fonsos a filter hides, and the places and Settings as its foot.
/// Collapsed, it is `shell.rs`'s rail.
pub fn rail(s: &InWindow, cx: &Cx<App>) -> El {
    let window = s.id();
    if !*s.window().rail_open {
        return shell::rail(s, cx);
    }
    let k = &s.kit;
    let shown = s.shown_agents();
    let current = s.current_agent();
    let counts = s.model.need_counts();
    let laid = lay_out(&s.model, &s.window().rail_list, &shown);
    let mut sidebar = Sidebar::new()
        .label("Fonsos")
        .header(crate::rail::head::draw(s, laid.hidden_waiting));
    // Rows under a workspace's heading are a section of the sidebar; rows
    // before any such heading stand in the list by themselves.
    let mut section: Option<SidebarSection> = None;
    for line in laid.rows {
        let row = match line {
            Row::Heading(Heading::Project(name)) => SidebarHeader::new(name).build(k),
            Row::Heading(heading) => {
                if let Some(done) = section.take() {
                    sidebar = sidebar.section(done);
                }
                section = Some(SidebarSection::new(match heading {
                    Heading::Workspace(name) => name,
                    _ => "Also in this view".to_string(),
                }));
                continue;
            }
            // The kit's rows keep their own spacing.
            Row::Gap => continue,
            Row::Alfonso(agent, nest) => {
                use alfonso_core::panes::chat_start;

                let needs = counts.get(agent.id.as_str()).copied().unwrap_or(0);
                let harness = harness_name(&agent.harness);
                let id = agent.id.clone();
                // An Alfonso with no session has no harness to name; its
                // project stands in.
                let start = s.data.chat_start(&agent.id);
                let pause = (start.is_none()
                    && agent.paused.is_some()
                    && s.data.moved_away(&agent.id).is_none())
                .then(|| alfonso_core::panes::alfonso::pause_words(agent, s.shown_now(), s.zone()))
                .flatten();
                let usual = if let Some(start) = start {
                    chat_start::short(start).to_owned()
                } else if let Some(pause) = &pause {
                    pause.line.clone()
                } else if harness.is_empty() {
                    agent.project.clone()
                } else {
                    harness
                };
                // The kit's second line is words alone, so the Alfonso it
                // reports to, when the row isn't indented under it, is named
                // after an arrow drawn as text.
                let subtitle = match nest.elsewhere() {
                    Some(supervisor) => format!("\u{21b3} {supervisor}  {usual}"),
                    None => usual.clone(),
                };
                let mut row = SidebarRow::new(agent.name.clone())
                    .avatar(avatar(s, agent, 16.))
                    .subtitle(subtitle)
                    .depth(nest.depth() as u8)
                    .selected(current == Some(agent.id.as_str()))
                    .on_select(move |s: &mut App, tx| s.press_alfonso(&id, tx));
                if needs > 0 {
                    row = row.badge(needs.to_string());
                } else if start.is_none()
                    && agent.state == AgentState::Working
                    && s.data.moved_away(&agent.id).is_none()
                {
                    row = row.status(RowStatus::Busy);
                }
                let row = row.build(k).key(format!("rail-{}", agent.id));
                let (row, spoken) = if let Some(pause) = &pause {
                    (
                        row.help(pause.explanation().to_owned()),
                        pause.explanation(),
                    )
                } else {
                    (row, usual.as_str())
                };
                // The kit names the row by its words, the arrow among them;
                // a screen reader hears whom it reports to in words instead.
                match nest.reports_to {
                    Some(supervisor) => {
                        let name = if spoken.is_empty() {
                            agent.name.clone()
                        } else {
                            format!("{}, {spoken}", agent.name)
                        };
                        row.label(format!("{name}, reports to {supervisor}"))
                    }
                    None if start.is_some() || pause.is_some() => {
                        row.label(format!("{}, {spoken}", agent.name))
                    }
                    None => row,
                }
            }
        };
        match section.take() {
            Some(open) => section = Some(open.row(row)),
            None => sidebar = sidebar.child(row),
        }
    }
    if let Some(done) = section {
        sidebar = sidebar.section(done);
    }
    if !s.window().quick_sessions.sessions
        && let Some(summary) = crate::rail::filter_summary(s, laid.hidden, laid.hidden_waiting)
    {
        sidebar = sidebar.child(summary);
    }
    let places = crate::rail::places(s.views()).map(|view| {
        let id = view.id.clone();
        SidebarRow::new(view.title().to_string())
            .icon(shell::place_icon(view.title()))
            .selected(view.id == s.view().id)
            .on_select(move |s: &mut App, tx| s.press_view(&id, tx))
            .build(k)
            .key(format!("place-{}", view.title()))
    });
    let foot = col()
        .w_full()
        .children(places)
        .child(
            SidebarRow::new("Settings")
                .icon(&icons::SETTINGS)
                .build(k)
                .key("open-settings"),
        )
        .child(
            SidebarRow::new("Collapse the rail")
                .icon(&icons::PANEL_LEFT_CLOSE)
                .detail(format!("{}\\", crate::ui::MOD))
                .on_select(move |s: &mut App, _| *s.windows.get_mut(window).rail_open = false)
                .build(k)
                .key("toggle-rail"),
        );
    col()
        .key("rail")
        .w(RAIL_OPEN)
        .h_full()
        .on_focus_within_change(crate::rail::split::keyboard)
        .child(sidebar.footer(foot).build(k))
}
