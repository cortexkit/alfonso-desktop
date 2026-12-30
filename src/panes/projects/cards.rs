//! The place's cards: the search across the top, then each workspace's
//! heading with its projects as cards under it. A registry holds dozens of
//! projects, so the lines are a virtual list: only the rows near sight are
//! built.

use std::rc::Rc;

use alfonso_core::panes::projects::cards::{
    self as card_rules, CARD_GAP, CARD_HEIGHT, Line, PAD, Place, Who,
};
use rune::{
    Cursor, El, GrowthSpec, Key, Mods, ScrollSpec, TextStyle, col, el, row, text, text_input,
};

use super::{
    draw::{Tone, button, button_keyed, line, number},
    *,
};
use crate::ui::scale::{RADIUS_CARD, S4, S6, S8, S10, S12, S16, TEXT};
use crate::{
    icons,
    shown::Shown,
    state::InWindow,
    ui::{MEDIUM, REGULAR, SEMIBOLD, avatar, icon},
};

/// The space under a workspace's heading and above it.
const HEADING_ABOVE: f32 = 4.;
const HEADING_BELOW: f32 = 10.;
/// The space between one workspace's last row of cards and the next
/// workspace's heading.
const SECTION_GAP: f32 = 20.;
/// The side of the tile a card leads with.
const LEAD: f32 = 44.;
/// The creature in a card's lead: 40 points, the native avatar size nearest 42
/// points, so it is drawn from its own raster and not scaled.
const CREATURE: f32 = 40.;

/// What one line of the place draws, kept apart from the registry so the
/// rows Rune builds later need nothing borrowed from it.
enum Entry {
    Heading(Heading),
    Cards(Vec<Card>),
}

struct Heading {
    pick: Pick,
    name: String,
    count: Option<usize>,
    folder: Option<String>,
    /// The workspace's id and name, for its "Add a project…".
    add: Option<(String, String)>,
    open: bool,
}

struct Card {
    pick: Pick,
    id: Option<String>,
    name: String,
    workspace: Option<String>,
    folders: Option<String>,
    place: Option<Place>,
    /// The id and name of the Alfonso the card leads with, and how many
    /// more work in the project.
    lead: Option<(String, String, usize)>,
    who: Option<Last>,
    unapproved: usize,
    missing_folder: Option<&'static str>,
}

/// The card's last line, owned.
enum Last {
    Waiting(String),
    Nobody,
    Named {
        name: String,
        computer: Option<String>,
        more: Option<String>,
    },
}

/// The search and "Add a workspace…" across the top, and the cards under
/// them.
pub(super) fn column(s: &InWindow, pane: u64, listing: &Listing) -> El {
    let p = &s.palette;
    let state = &s.panes.projects;
    let own = &s.window().panes.projects;
    let window = s.id();
    let query = &state.query.text;
    let searching = !query.is_empty();
    let groups = found(s, listing, query);
    let columns = columns(s, window, pane);
    let lines = card_rules::lines(&groups, &own.closed, searching, columns);
    let home = s
        .documents
        .home
        .as_deref()
        .and_then(std::path::Path::to_str);
    let known = super::computers::Known::new(s);
    let keys: Rc<Vec<String>> = Rc::new(
        lines
            .iter()
            .map(|&line| line_key(&groups, line, columns))
            .collect(),
    );
    let entries: Rc<Vec<Entry>> = Rc::new(
        lines
            .iter()
            .map(|&line| entry(s, &groups, line, &own.closed, searching, home, &known))
            .collect(),
    );
    // The space under each line: a row of cards keeps the gap to the next
    // row, and a workspace's last line the gap to the next heading. The
    // space belongs to the line above it, so the list itself has no gap
    // for the edge of the viewport to fall in.
    let below: Rc<Vec<f32>> = Rc::new(
        (0..lines.len())
            .map(|at| match (lines[at], lines.get(at + 1)) {
                (_, None) => PAD,
                (Line::Heading { .. }, Some(Line::Cards { .. })) => HEADING_BELOW,
                (Line::Cards { .. }, Some(Line::Cards { .. })) => CARD_GAP,
                (_, Some(Line::Heading { .. })) => SECTION_GAP,
            })
            .collect(),
    );
    let found_count: usize = groups.iter().map(|group| group.projects.len()).sum();
    let picked = own.cursor.clone();
    let version = (
        Rc::clone(&keys),
        Shown::version(&s.data.projects),
        Shown::version(&s.panes.projects),
        Shown::version(&s.data.fleet),
        // Moving the project's lead agent or renaming a computer changes
        // the card without changing the project's folders.
        Shown::version(&s.data.project_computers),
        s.data.computer_names_stamp(),
        crate::shown::ShownBy::version(&s.data.places),
    );
    let lines_el = if lines.is_empty() && searching && listing.projects.is_some() {
        col().key(LIST).grow(1.).min_h(0.).child(
            line(
                format!("No project matches “{query}”."),
                12.5,
                REGULAR,
                p.ink_3,
            )
            .wrap_anywhere(),
        )
    } else {
        let count = lines.len();
        col()
            .key(LIST)
            .role("list")
            .label("Projects and workspaces")
            .w_full()
            .grow(1.)
            .min_h(0.)
            .scroll(ScrollSpec::default())
            .child(
                col()
                    .w_full()
                    .growth(GrowthSpec::default())
                    .virtual_rows(
                        count,
                        CARD_HEIGHT + CARD_GAP,
                        move |_: &App, index| keys[index].clone().into(),
                        move |s: &App, index| {
                            // Rune builds the rows in sight later, handing each the app.
                            let s = &InWindow::new(s, window);
                            let body = match &entries[index] {
                                Entry::Heading(heading) => heading_row(
                                    s,
                                    pane,
                                    heading,
                                    picked.as_ref() == Some(&heading.pick),
                                ),
                                Entry::Cards(cards) => el()
                                    .role("listitem")
                                    // A line of the list holds the cards
                                    // that stand side by side.
                                    .label(names(cards))
                                    .w_full()
                                    .min_w(0.)
                                    .equal_columns(columns)
                                    .gap(CARD_GAP)
                                    .children(cards.iter().map(|one| {
                                        card(s, pane, one, picked.as_ref() == Some(&one.pick))
                                    })),
                            };
                            col().w_full().min_w(0.).pb(below[index]).child(body)
                        },
                    )
                    .virtual_rows_version(version),
            )
    };
    list_column(s, pane, searching.then_some(found_count), lines_el)
}

pub(super) fn list_column(s: &InWindow, pane: u64, found: Option<usize>, body: El) -> El {
    col()
        .key("projects-list-column")
        .grow(1.)
        .min_w(0.)
        .min_h(0.)
        .gap(S16)
        .child(search(s, pane, found))
        .child(body)
}

// Only this computer's listing supplies folders on cards and workspace headings.
fn local_folder(known: &super::computers::Known<'_>, path: String) -> String {
    if known.identified() {
        format!("{} · {path}", known.here_short())
    } else {
        path
    }
}

fn entry(
    s: &App,
    groups: &[GroupRows<'_>],
    line: Line,
    closed: &std::collections::HashSet<Pick>,
    searching: bool,
    home: Option<&str>,
    known: &super::computers::Known<'_>,
) -> Entry {
    match line {
        Line::Heading { group } => {
            let rows = &groups[group];
            let pick = rows.group.key();
            let workspace = rows.group.workspace;
            Entry::Heading(Heading {
                open: searching || !closed.contains(&pick),
                pick,
                name: rows.group.name().into(),
                count: rows.count,
                folder: workspace
                    .and_then(|workspace| workspace.root.as_ref()?.as_deref())
                    .map(|root| {
                        local_folder(known, alfonso_core::panes::folder::shown_path(root, home))
                    }),
                add: workspace.and_then(|workspace| {
                    let id = workspace
                        .workspace_id
                        .as_deref()
                        .filter(|id| !id.is_empty())?;
                    Some((id.to_owned(), workspace.name.clone()))
                }),
            })
        }
        Line::Cards { group, from, to } => {
            let rows = &groups[group];
            let workspace = rows.group.workspace.map(|w| w.name.clone());
            Entry::Cards(
                rows.projects[from..to]
                    .iter()
                    .map(|&row| one_card(s, row, workspace.clone(), home, known))
                    .collect(),
            )
        }
    }
}

fn one_card(
    s: &App,
    row: ProjectRow<'_>,
    workspace: Option<String>,
    home: Option<&str>,
    known: &super::computers::Known<'_>,
) -> Card {
    let project = row.project;
    let about = card_rules::about(&s.data.fleet, project, |agent| {
        s.agent(agent)
            .and_then(|agent| agent.reference_project.as_ref())
    });
    let lead = about
        .alfonsos
        .as_deref()
        .and_then(card_rules::lead)
        .map(|lead| {
            (
                lead.alfonso.agent_id.clone(),
                lead.alfonso.display_name.clone(),
                lead.more,
            )
        });
    let who = card_rules::who(row, about.alfonsos.as_deref()).map(|who| match &who {
        Who::MissingFolder(_) | Who::Waiting(_) => Last::Waiting(who.words().unwrap_or_default()),
        Who::Nobody => Last::Nobody,
        Who::Named { name, .. } => Last::Named {
            name: (*name).to_owned(),
            computer: lead
                .as_ref()
                .and_then(|(id, _, _)| known.head(s, id))
                .map(str::to_owned),
            more: who.words(),
        },
    });
    Card {
        pick: row.key(),
        id: project.id().map(str::to_owned),
        name: project.name.clone(),
        workspace,
        // How many computers hold its folders, when every source agrees
        // on more than one; it then stands for the count of folders here.
        folders: alfonso_core::panes::projects::placement::computers_on_card(
            project.id().and_then(|id| known.count(s, id)),
        )
        .or_else(|| card_rules::folder_count(project)),
        place: card_rules::place(project, about.repository, home).map(|place| match place {
            Place::Folder(path) => Place::Folder(local_folder(known, path)),
            repository => repository,
        }),
        lead,
        who,
        unapproved: row.unapproved(),
        missing_folder: rules::missing_folder_summary(project),
    }
}

/// The search across the top of the cards, the number of projects it found
/// while it holds a query, and "Add a workspace…" beside it.
fn search(s: &InWindow, pane: u64, found: Option<usize>) -> El {
    let p = &s.palette;
    let state = &s.panes.projects;
    let field = text_input(
        &state.query,
        TextStyle::new(13., REGULAR).lh(13. * super::super::LINE_HEIGHT),
    )
    .key(SEARCH)
    .label("Search projects")
    .single_line()
    .placeholder("Search projects, folders, repositories and Fonsos", p.ink_3)
    .color(p.ink)
    .caret(p.ink, p.text_selection)
    .min_w(0.)
    .grow(1.)
    .no_focus_ring()
    .on_edit(move |s: &mut App| &mut s.panes.projects.query)
    .on_input_key(move |s: &mut App, ev, tx| {
        if ev.key == Key::Escape && ev.mods == Mods::default() {
            actions::back(s, pane, tx)
        } else if ev.key == Key::Tab
            && !ev.mods.cmd
            && !ev.mods.ctrl
            && !ev.mods.alt
            && !ev.mods.logo
        {
            draw::focus_next(s, pane, ev.mods.shift, tx)
        } else {
            false
        }
    });
    let field = if state.scene_focus == Some(SEARCH) {
        field.autofocus()
    } else {
        field
    };
    let box_ = row()
        .key("projects-search")
        .grow(1.)
        .min_w(0.)
        .shrink()
        .h(44.)
        .center_y()
        .gap(S10)
        .px(14.)
        .radius(10.)
        .fill(p.sheet)
        .border(
            1.,
            if state.scene_focus == Some(SEARCH) {
                p.control_ring
            } else {
                p.control_rule
            },
        )
        .border_layout()
        .focus_visible_within_ring(2., 0., p.control_ring)
        .child(icon(&icons::SEARCH, 16., p.ink_3).a11y_hidden())
        .child(field)
        .children(
            found.map(|count| line(number(count, "project", "projects"), 12., REGULAR, p.ink_3)),
        );
    row()
        .key("projects-toolbar")
        .w_full()
        .min_w(0.)
        .center_y()
        .gap(S12)
        .child(box_)
        .children(crate::dialog::import049::offered(s).then(|| {
            button(
                s,
                pane,
                alfonso_core::panes::import049::OPEN,
                Action::Import049,
                Tone::Plain,
                true,
            )
        }))
        .child(button(
            s,
            pane,
            "Add a workspace…",
            Action::AddWorkspace,
            Tone::Plain,
            s.panes.projects.sending.is_none(),
        ))
}

/// The names of the projects whose cards stand on one line.
fn names(cards: &[Card]) -> String {
    let names: Vec<&str> = cards.iter().map(|card| card.name.as_str()).collect();
    names.join(", ")
}

/// A workspace's heading: its fold, its name, which picks it, how many
/// projects it holds and its folder, with "Add a project…" at its end.
fn heading_row(s: &InWindow, pane: u64, heading: &Heading, picked: bool) -> El {
    let p = &s.palette;
    let Heading {
        pick,
        name,
        count,
        folder,
        add,
        open,
    } = heading;
    let key = row_key(pick);
    let label = count.map_or_else(
        || name.clone(),
        |count| format!("{name}, {}", number(count, "project", "projects")),
    );
    let fold = pick.clone();
    let chosen = pick.clone();
    let chevron = row()
        .key(format!("{key}-disclose"))
        .role("button")
        .label(if *open {
            format!("Close {name}")
        } else {
            format!("Open {name}")
        })
        .cursor(Cursor::Pointer)
        .child(
            icon(
                if *open {
                    &icons::CHEVRON_DOWN
                } else {
                    &icons::CHEVRON_RIGHT
                },
                16.,
                p.ink_3,
            )
            .a11y_hidden(),
        )
        .on_press(move |s: &mut App, tx: &mut rune::Tx| {
            let own = &mut s.windows.get_mut(tx.window_key()).panes;
            let closed = &mut own.projects.closed;
            if !closed.remove(&fold) {
                closed.insert(fold.clone());
            }
            show_pick(s, fold.clone(), false, pane, tx);
        });
    let title = row()
        .key(key.clone())
        .role("button")
        .label(label.clone())
        .focus_selected(picked)
        .cursor(Cursor::Pointer)
        .min_w(0.)
        .shrink()
        .child(
            line(name, 13., SEMIBOLD, p.ink)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .on_press(move |s: &mut App, tx: &mut rune::Tx| {
            show_pick(s, chosen.clone(), true, pane, tx)
        });
    let add = add.as_ref().map(|(id, workspace)| {
        let action = Action::AddProject {
            workspace: id.clone(),
            name: workspace.clone(),
        };
        // Each heading has its own button; the workspace's page beside the
        // cards keeps the plain key of the same action.
        let key = format!("{}:{id}", action.id());
        button_keyed(
            s,
            pane,
            "Add a project…",
            action,
            Tone::Plain,
            s.panes.projects.sending.is_none(),
            key,
        )
        .label(format!("Add a project to {workspace}"))
    });
    let bar = row()
        .key(format!("{key}-heading"))
        .role("group")
        .label(label)
        .w_full()
        .min_w(0.)
        .min_h(32.)
        .px(S8)
        .gap(S8)
        .center_y()
        .radius(RADIUS_CARD)
        .child(chevron)
        .child(title)
        .children(count.map(|count| line(count.to_string(), 12., REGULAR, p.ink_3)))
        .children(folder.as_ref().map(|folder| {
            line(folder, 12., REGULAR, p.ink_3)
                .min_w(0.)
                .shrink()
                .truncate_middle()
                .help(folder.clone())
        }))
        .child(el().grow(1.).min_w(0.))
        .children(add);
    let bar = if picked {
        bar.fill(p.neutral_wash)
    } else {
        bar
    };
    col().w_full().min_w(0.).pt(HEADING_ABOVE).child(bar)
}

/// One project's card: the creature of its Alfonso, its name, where its
/// work lives, and who works in it.
fn card(s: &InWindow, pane: u64, card: &Card, picked: bool) -> El {
    let p = &s.palette;
    let pick = card.pick.clone();
    let mut spoken = format!("Project {}", card.name);
    if let Some(workspace) = &card.workspace {
        spoken.push_str(&format!(", in workspace {workspace}"));
    }
    match &card.who {
        Some(Last::Named {
            name,
            computer,
            more,
        }) => {
            spoken.push_str(&format!(", {name}"));
            if let Some(computer) = computer {
                spoken.push_str(&format!(" · {computer}"));
            }
            if let Some(more) = more {
                spoken.push_str(&format!(" {more}"));
            }
        }
        Some(Last::Nobody) => spoken.push_str(", no Fonso"),
        _ => {}
    }
    if let Some(Place::Folder(path)) = &card.place {
        spoken.push_str(&format!(", {path}"));
    }
    if let Some(words) = card.missing_folder {
        spoken.push_str(", ");
        spoken.push_str(words);
    } else {
        match card.unapproved {
            0 => {}
            1 => spoken.push_str(", one folder not approved"),
            n => spoken.push_str(&format!(", {n} folders not approved")),
        }
    }
    // The picked card's outline is drawn thicker; its padding gives way by
    // as much, so nothing inside the card moves.
    let edge = if picked { 2. } else { 1. };
    let name = row()
        .w_full()
        .min_w(0.)
        .center_y()
        .gap(S8)
        .child(
            line(&card.name, 13., SEMIBOLD, p.ink)
                .grow(1.)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .children(
            card.folders
                .as_ref()
                .map(|folders| line(folders, 10.5, REGULAR, p.ink_3)),
        );
    let place = card.place.as_ref().map(|place| {
        let (mark, words) = match place {
            Place::Repository(repository) => (&icons::GITHUB, repository),
            Place::Folder(folder) => (&icons::FOLDER, folder),
        };
        let value = line(words, 12., REGULAR, p.ink_3).min_w(0.).shrink();
        row()
            .w_full()
            .min_w(0.)
            .center_y()
            .gap(S6)
            .child(icon(mark, 14., p.ink_3).a11y_hidden())
            .child(match place {
                Place::Folder(_) => value.truncate_middle().help(words.clone()),
                Place::Repository(_) => value.truncate(),
            })
    });
    let who = card.who.as_ref().map(|who| match who {
        Last::Waiting(words) => row()
            .w_full()
            .min_w(0.)
            .center_y()
            .gap(S6)
            .child(icon(&icons::CIRCLE_ALERT, 14., p.warn).a11y_hidden())
            .child({
                let value = line(words, 12., MEDIUM, p.page_warning).min_w(0.).shrink();
                if card.missing_folder.is_some() {
                    value.wrap_anywhere()
                } else {
                    value.truncate()
                }
            }),
        Last::Nobody => row()
            .w_full()
            .min_w(0.)
            .center_y()
            .gap(S8)
            .child(line("No Fonso", 12., REGULAR, p.ink_3))
            .children(card.id.clone().map(|id| {
                // The same hire as the side's "Hire an Alfonso…", which the
                // keyboard reaches with Tab once the card is picked.
                row()
                    .key(format!("projects-card-hire:{id}"))
                    .role("button")
                    .label(format!("Hire a Fonso for {}", card.name))
                    .cursor(Cursor::Pointer)
                    .child(line("Hire…", 12., MEDIUM, p.ink_2))
                    .on_press(move |s: &mut App, tx: &mut rune::Tx| {
                        actions::activate(s, Action::Hire(id.clone()), pane, tx)
                    })
            })),
        Last::Named {
            name,
            computer,
            more,
        } => row()
            .w_full()
            .min_w(0.)
            .center_y()
            .gap(S4)
            .child(
                line(name, 12., REGULAR, p.ink_2)
                    .min_w(0.)
                    .shrink()
                    .truncate(),
            )
            .children(computer.as_ref().map(|computer| {
                crate::ui::computer_name(s, &format!("· {computer}"), |part| {
                    super::computers::words(part, TEXT, p.ink_3)
                })
                // Give up the location first. Sharing the loss with the
                // name cuts even a two-letter name down to an initial.
                .shrink_by(10_000.)
                .help(crate::ui::computer_spoken(s, computer))
            }))
            .children(more.as_ref().map(|more| {
                let count = match (&card.lead, computer) {
                    (Some((_, _, n)), Some(_)) => format!("+{n}"),
                    _ => more.clone(),
                };
                line(count, 12., REGULAR, p.ink_3)
            })),
    });
    row()
        .key(row_key(&pick))
        .role("button")
        .label(spoken)
        .focus_selected(picked)
        .cursor(Cursor::Pointer)
        .min_w(0.)
        .h(CARD_HEIGHT)
        .px(14. - edge)
        .gap(S12)
        .center_y()
        .radius(12.)
        .fill(p.sheet)
        .border(edge, if picked { p.picked_rule } else { p.rule })
        .border_layout()
        .on_press(move |s: &mut App, tx: &mut rune::Tx| show_pick(s, pick.clone(), true, pane, tx))
        .child(lead(s, card.lead.as_ref()))
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .gap(1.)
                .child(name)
                .children(place)
                .children(who),
        )
}

/// The tile a card leads with: its Alfonso's creature, with how many more
/// work in the project, or a plain folder for a project with none. An
/// Alfonso this app holds no creature for has its initials on a disc, as
/// the rail draws one.
fn lead(s: &App, lead: Option<&(String, String, usize)>) -> El {
    let p = &s.palette;
    let Some((agent, name, more)) = lead else {
        return row()
            .size(LEAD, LEAD)
            .center()
            .radius(10.)
            .fill(p.sheet_2)
            .child(icon(&icons::FOLDER, 20., p.ink_3).a11y_hidden());
    };
    let creature = s.agent(agent).map_or_else(
        || {
            row()
                .size(CREATURE, CREATURE)
                .center()
                .radius(CREATURE / 2.)
                .fill(p.sheet_3)
                .border(1., p.rule)
                .border_layout()
                .child(line(crate::rail::initials(name), 13., SEMIBOLD, p.ink_2))
        },
        |agent| avatar(s, agent, CREATURE),
    );
    row()
        .size(LEAD, LEAD)
        .center()
        .child(creature.a11y_hidden())
        .children((*more != 0).then(|| {
            row()
                .pin(None, None, Some(-4.), Some(-4.))
                .px(S4)
                .radius(8.)
                .fill(p.sheet)
                .border(1., p.rule)
                .border_layout()
                .child(
                    text(format!("+{more}"))
                        .font(TextStyle::new(10.5, SEMIBOLD).lh(14.))
                        .color(p.ink_2),
                )
        }))
}
