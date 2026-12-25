use super::{FIRST_PAGES, Node, Reach, grouped, is_place, kind, places};

/// The views as saved: each one's tree, the Alfonso in focus and the rail's
/// state. Which view each window shows is saved with the window's place.
/// Use [`super::Pages`] for a file with id counters.
#[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq)]
pub struct SavedViews {
    /// The pages in tab order, then the places.
    pub views: Vec<SavedView>,
    /// Whether `views` holds every page the person kept, so a page they
    /// closed stays closed. Files written before pages could be added and
    /// closed lack it, and the app adds the first pages they don't hold.
    #[serde(default)]
    pub pages: bool,
    /// The Alfonso the panes were about. Files written before this was
    /// recorded lack it, and the app opens on the Alfonso first on the rail.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus: Option<String>,
    /// Whether the rail showed names. Files written before this was recorded
    /// lack it, and the rail opens with creatures and icons only.
    #[serde(default)]
    pub rail_open: bool,
    /// The workspace an earlier build's rail showed, by id; none for every
    /// workspace. The app now keeps the rail's choice under `rail_list`
    /// ([`saved_rail`]), which [`super::Pages`] reads, and reads this only
    /// in a file that lacks it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    /// How tall the person dragged the rail's places to, in points; none
    /// shows them all. Files written before this was recorded lack it.
    /// Written by an earlier app, and kept as it was read: the line is now
    /// kept as [`Self::rail_place_rows`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rail_places: Option<u32>,
    /// How many rows the person gave the rail's places by moving the line
    /// between them and the Alfonsos, More's row included; none where every
    /// place fits. Files written before the line could be moved lack it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rail_place_rows: Option<u32>,
}

/// A page or place in the saved file.
/// Use [`super::Page`] for a view that allocates its own node ids.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct SavedView {
    /// A place's name, the template name of a page the app first opened with
    /// ([`FIRST_PAGES`]), or `page-N` for a page the person added.
    #[serde(rename = "name")]
    pub id: String,
    /// A page's name on its tab. Files written before pages could be renamed
    /// lack it, and the page takes its template's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The template a page was made from, which a reset puts it back to.
    /// Files written before pages could be added lack it, and a page's id
    /// names its template.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
    /// The pane arrangement, including sizes and the tab each pane shows.
    pub root: Node,
    /// Whether the person changed the view's panes: split, closed or swapped
    /// one. Files written before this was recorded lack it, and their views
    /// count as not reshaped.
    #[serde(default)]
    pub customized: bool,
    /// Whether the person locked the page's Alfonsos: a press on an Alfonso
    /// in the rail then opens it on another page rather than changing one of
    /// this page's groups ([`super::pick_home`]). The page is shared by every
    /// window, so the lock holds in each of them. Files written before pages
    /// could be locked lack it, and every page in them opens unlocked. An
    /// unlocked page leaves it out, so such a file reads the same in an app
    /// that has no locks.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
}

/// The tree a view opens with. A view the person reshaped opens as they left
/// it. A view they only resized keeps its sizes while the app's default still
/// has the same panes; once the default changes, the view takes the new
/// default, because its arrangement of panes was the app's, not theirs. A view
/// saved before groups existed holds its panes bare, so when the default is
/// made of groups, a group takes them in and the view keeps what the person
/// built. A saved split whose children all have fixed sizes gets a child that
/// grows ([`Node::flexed`]): earlier builds could leave one after a pane was
/// moved away, and the space it left had no edge to drag into it.
pub fn restored(saved: Option<(&Node, bool)>, default: Node) -> (Node, bool) {
    let mut default = default;
    default.prepare_template();
    let has_groups = !default.groups().is_empty();
    let saved = saved.map(|(root, customized)| {
        let mut root = if has_groups {
            grouped(root.clone())
        } else {
            root.clone()
        };
        root.migrate_chats();
        (root.flexed(), customized)
    });
    match saved {
        Some((root, true)) => (root, true),
        Some((root, false)) if root.same_shape(&default) => (root, false),
        _ => (default, false),
    }
}

/// The views a launch opens with: the saved pages in their order, or the
/// first pages when the file predates pages being added and closed, then the
/// places. Saved pages restore against templates with Chat panes: map both
/// trees before comparing their shapes, so replacing the old Transcript tab
/// does not discard a person's sizes or selected level. Use
/// [`super::Pages::initial`] to retain the id counters on restore. Each takes
/// its saved panes as [`restored`] allows.
pub fn initial_views(saved: Option<&SavedViews>) -> Vec<SavedView> {
    let (pages, views) = saved.map_or((false, &[][..]), |saved| {
        (saved.pages, saved.views.as_slice())
    });
    initial_views_from(pages, views)
}

pub(super) fn initial_views_from(pages: bool, saved: &[SavedView]) -> Vec<SavedView> {
    let restore = |id: String, title: Option<String>, template: &str| {
        let (_, default, _) = kind(template)?;
        let found = saved.iter().find(|v| v.id == id);
        // A place's panes are the app's: one rearranged by an earlier build,
        // which let the person do it, opens as the app made it again, keeping
        // only sizes on a tree of the same shape.
        let place = is_place(&id);
        let (root, customized) =
            restored(found.map(|v| (&v.root, v.customized && !place)), default());
        let mut view = SavedView {
            title: title.or_else(|| found.and_then(|v| v.title.clone())),
            template: (!is_place(&id)).then(|| template.to_string()),
            id,
            root,
            customized,
            // A place is never locked: no rail pick changes its panes.
            locked: !place && found.is_some_and(|v| v.locked),
        };
        view.migrate_title();
        Some(view)
    };
    let mut views: Vec<SavedView> = if pages {
        saved
            .iter()
            .filter(|v| !is_place(&v.id))
            .filter_map(|v| {
                let template = v.template.clone().unwrap_or_else(|| v.id.clone());
                restore(v.id.clone(), v.title.clone(), &template)
            })
            .collect()
    } else {
        Vec::new()
    };
    // A file from before pages, or one whose pages all failed to load, opens
    // on the first pages.
    if views.is_empty() {
        views = FIRST_PAGES
            .iter()
            .filter_map(|id| restore(id.to_string(), None, id))
            .collect();
    }
    views.extend(
        places()
            .iter()
            .filter_map(|(name, ..)| restore(name.to_string(), None, name)),
    );
    views
}

impl SavedViews {
    /// Updates saved layouts with legacy chat panes or page titles.
    pub fn migrate_chats(&mut self) -> bool {
        let mut changed = false;
        for view in &mut self.views {
            changed |= view.root.migrate_chats();
            changed |= view.migrate_title();
        }
        changed
    }

    /// Reads the text of `views.json` without touching its file. Panes and
    /// tabs of a component this build has retired are left out.
    pub fn from_text(text: &str) -> serde_json::Result<Self> {
        let mut saved: Self = serde_json::from_str(text)?;
        super::retired::prune(text, saved.views.iter_mut().map(|view| &mut view.root))?;
        Ok(saved)
    }

    /// The text written to `views.json`, with the original field order and indentation.
    pub fn to_text(&self) -> serde_json::Result<String> {
        serde_json::to_string_pretty(self)
    }
}

impl SavedView {
    fn migrate_title(&mut self) -> bool {
        let template = self.template_name();
        let name = super::template_title(template);
        // Older files do not distinguish the default title from an exact
        // copy of it typed by the person. Treat both as the default.
        if name != template && self.title.as_deref().is_none_or(|title| title == template) {
            self.title = Some(name.to_string());
            return true;
        }
        false
    }

    /// The template or place whose arrangement a reset puts back.
    pub fn template_name(&self) -> &str {
        self.template.as_deref().unwrap_or(&self.id)
    }

    /// The title on a page's tab or in the rail.
    pub fn title(&self) -> &str {
        self.title
            .as_deref()
            .unwrap_or_else(|| self.template_name())
    }

    /// Where this view is reached, if its layout is known to this build.
    pub fn reach(&self) -> Option<Reach> {
        kind(self.template_name()).map(|(_, _, reach)| reach)
    }

    /// Whether the view works without Subconscious's modules, as Settings
    /// does, which is reached by a button of its own.
    pub fn works_alone(&self) -> bool {
        self.reach() == Some(Reach::Own)
    }
}

/// A rail's list as the window file and the views file keep it, under the
/// key `rail_list`: `{"sort": "asks", "choices": [...]}`. The sort is
/// `"asks"` (most unanswered questions and approvals first), `"name"` or
/// `"project"`, and each choice is one of
/// `{"workspace": id}`, `{"project": id}`, `{"no_project": id}` (the
/// workspace's Alfonsos with no project), `{"no_project": null}` (those with
/// neither a workspace nor a project) and `{"no_workspace": true}`. No
/// choices shows every workspace.
///
/// Earlier builds kept one workspace under `scope` instead. A file can hold
/// both keys, as one an earlier build rewrote after this one: `rail_list`
/// then wins. Use [`saved_rail::legacy`] for `scope` where `rail_list` is
/// absent.
///
/// Put `#[serde(default, skip_serializing_if = "Option::is_none", with =
/// "crate::views::saved_rail")]` on an `Option<RailList>`. A `rail_list`
/// this build can't read, such as one with a sort a later build added, reads
/// as absent: the sort and choices go together, never one without the
/// other, and the rest of the file still loads.
pub mod saved_rail {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use crate::panes::rail::{Choice, RailList, Sort};

    #[derive(Serialize, Deserialize)]
    #[serde(rename_all = "lowercase")]
    enum SavedSort {
        Asks,
        Name,
        Project,
    }

    #[derive(Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    enum SavedChoice {
        Workspace(String),
        Project(String),
        NoProject(Option<String>),
        /// Always `true`: the key alone names the choice.
        NoWorkspace(bool),
    }

    #[derive(Serialize, Deserialize)]
    struct Saved {
        sort: SavedSort,
        choices: Vec<SavedChoice>,
    }

    pub fn serialize<S: Serializer>(list: &Option<RailList>, out: S) -> Result<S::Ok, S::Error> {
        list.as_ref().map(saved).serialize(out)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(input: D) -> Result<Option<RailList>, D::Error> {
        let value = serde_json::Value::deserialize(input)?;
        let read = serde_json::from_value::<Saved>(value)
            .map_err(|error| error.to_string())
            .and_then(read);
        Ok(read
            .inspect_err(|error| {
                crate::log_line!(
                    "a saved rail list was left out, as it could not be read: {error}"
                );
            })
            .ok())
    }

    /// The list an earlier build's `scope` stands for: every workspace for
    /// none or an empty id, otherwise that one workspace, with the most
    /// unanswered questions and approvals first. The workspace stays chosen
    /// even if it is empty or the only one, until the person clears it.
    pub fn legacy(scope: Option<&str>) -> RailList {
        let choices = scope
            .filter(|id| !id.is_empty())
            .map(|id| Choice::Workspace(id.to_owned()))
            .into_iter()
            .collect();
        RailList {
            sort: Sort::Asks,
            choices,
        }
    }

    fn saved(list: &RailList) -> Saved {
        Saved {
            sort: match list.sort {
                Sort::Asks => SavedSort::Asks,
                Sort::Name => SavedSort::Name,
                Sort::Project => SavedSort::Project,
            },
            choices: list
                .choices
                .iter()
                .map(|choice| match choice {
                    Choice::Workspace(id) => SavedChoice::Workspace(id.clone()),
                    Choice::Project(id) => SavedChoice::Project(id.clone()),
                    Choice::NoProject(within) => SavedChoice::NoProject(within.clone()),
                    Choice::NoWorkspace => SavedChoice::NoWorkspace(true),
                })
                .collect(),
        }
    }

    /// The list `saved` holds. A choice is an id, never a blank one, so a
    /// blank id or a `no_workspace` that isn't `true` makes the whole list
    /// unreadable.
    fn read(saved: Saved) -> Result<RailList, String> {
        let id = |id: String| {
            if id.is_empty() {
                Err("a choice names a blank id".to_owned())
            } else {
                Ok(id)
            }
        };
        let choices = saved
            .choices
            .into_iter()
            .map(|choice| match choice {
                SavedChoice::Workspace(within) => id(within).map(Choice::Workspace),
                SavedChoice::Project(project) => id(project).map(Choice::Project),
                SavedChoice::NoProject(None) => Ok(Choice::NoProject(None)),
                SavedChoice::NoProject(Some(within)) => {
                    id(within).map(|within| Choice::NoProject(Some(within)))
                }
                SavedChoice::NoWorkspace(true) => Ok(Choice::NoWorkspace),
                SavedChoice::NoWorkspace(false) => {
                    Err("no_workspace is false, not true".to_owned())
                }
            })
            .collect::<Result<_, _>>()?;
        let sort = match saved.sort {
            SavedSort::Asks => Sort::Asks,
            SavedSort::Name => Sort::Name,
            SavedSort::Project => Sort::Project,
        };
        Ok(RailList { sort, choices })
    }
}

#[cfg(test)]
mod tests {
    use super::{Node, SavedView, SavedViews, initial_views, restored};
    use crate::views as layout;

    /// A place rearranged by an earlier build, which let the person do it,
    /// opens as the app makes it again, no longer marked rearranged.
    #[test]
    fn a_rearranged_place_opens_as_the_app_makes_it() {
        let saved = SavedViews {
            views: vec![SavedView {
                id: "Rooms".into(),
                title: None,
                template: None,
                root: layout::blank(),
                customized: true,
                locked: false,
            }],
            pages: true,
            focus: None,
            rail_open: false,
            scope: None,
            rail_places: None,
            rail_place_rows: None,
        };
        let views = initial_views(Some(&saved));
        let rooms = views.iter().find(|v| v.id == "Rooms").unwrap();
        assert_eq!(rooms.root, layout::rooms());
        assert!(!rooms.customized);
    }

    #[test]
    fn a_closed_page_stays_closed_and_a_file_from_before_pages_gets_the_first_pages() {
        let page = |id: &str, title: Option<&str>, template: Option<&str>| SavedView {
            id: id.into(),
            title: title.map(str::to_string),
            template: template.map(str::to_string),
            root: layout::blank(),
            customized: true,
            locked: false,
        };
        let saved = |views: Vec<SavedView>, pages: bool| SavedViews {
            views,
            pages,
            focus: None,
            rail_open: false,
            scope: None,
            rail_places: None,
            rail_place_rows: None,
        };
        let pages = |views: &[SavedView]| -> Vec<(String, Option<String>)> {
            views
                .iter()
                .filter(|v| v.template.is_some())
                .map(|v| (v.id.clone(), v.title.clone()))
                .collect()
        };
        // Written with pages: the pages kept, in their order, Focus closed.
        let kept = saved(
            vec![
                page("page-2", Some("Mine"), Some("Blank")),
                page("Fleet", Some("Fleet"), Some("Fleet")),
            ],
            true,
        );
        let views = initial_views(Some(&kept));
        assert_eq!(
            pages(&views),
            [
                ("page-2".into(), Some("Mine".into())),
                ("Fleet".into(), Some("Fleet".into()))
            ]
        );
        assert_eq!(views[0].root, layout::blank(), "a page keeps its panes");
        // The places follow, all of them.
        assert_eq!(views.len(), 2 + super::places().len());
        // From before pages: the first pages, a saved one keeping its panes.
        let old = saved(vec![page("Fleet", None, None)], false);
        let views = initial_views(Some(&old));
        assert_eq!(
            pages(&views),
            [
                ("Focus".into(), None),
                ("Transcripts".into(), Some("Chats".into())),
                ("Fleet".into(), None)
            ]
        );
        assert_eq!(views[2].root, layout::blank());
        // No file at all: the first pages too.
        assert_eq!(pages(&initial_views(None)).len(), 3);
    }

    /// The Usage place as an earlier default saved it, with the sizes a
    /// window gave it: the quotas beside the per-Alfonso cache and context.
    /// It stands for any view saved under an older default.
    const OLD_USAGE: &str = r#"{"type": "split", "axis": "row", "children": [
        {"node": {"type": "pane", "id": 1, "component": "quotas"}, "size": {"fr": 750.0}},
        {"node": {"type": "split", "axis": "column", "children": [
            {"node": {"type": "pane", "id": 2, "component": "cache"}, "size": {"fr": 374.0}},
            {"node": {"type": "pane", "id": 3, "component": "breakdown"}, "size": {"fr": 374.0}}
        ]}, "size": {"fr": 460.0}}
    ]}"#;

    fn old_usage() -> Node {
        serde_json::from_str(OLD_USAGE).unwrap()
    }

    #[test]
    fn a_view_left_as_an_old_default_takes_the_new_default() {
        let (root, customized) = restored(Some((&old_usage(), false)), layout::usage());
        assert_eq!(root, layout::usage());
        assert!(!customized);
    }

    #[test]
    fn a_reshaped_view_opens_as_the_person_left_it() {
        let (root, customized) = restored(Some((&old_usage(), true)), layout::usage());
        assert_eq!(root, old_usage());
        assert!(customized);
    }

    #[test]
    fn notes_join_the_default_focus_but_not_a_customized_saved_focus() {
        let default = layout::focus();
        let pane = default
            .panes()
            .into_iter()
            .find(|(_, kind)| *kind == super::super::Component::Notes)
            .unwrap()
            .0;
        let mut saved = default.clone();
        super::super::close_pane(&mut saved, pane).unwrap();
        let mut prepared = default.clone();
        prepared.prepare_template();
        let mut saved_prepared = saved.clone();
        saved_prepared.migrate_chats();
        assert_eq!(
            restored(Some((&saved, false)), default.clone()),
            (prepared.clone(), false)
        );
        assert_eq!(
            restored(Some((&saved, true)), default),
            (saved_prepared, true)
        );
    }

    #[test]
    fn a_resized_default_keeps_its_sizes() {
        let mut resized = serde_json::to_value(layout::artifacts()).unwrap();
        resized["children"][0]["size"] = serde_json::json!({"fr": 700.0});
        resized["children"][1]["size"] = serde_json::json!({"fr": 500.0});
        let resized: Node = serde_json::from_value(resized).unwrap();
        assert_ne!(resized, layout::artifacts());
        let (root, _) = restored(Some((&resized, false)), layout::artifacts());
        assert_eq!(root, resized);
    }

    #[test]
    fn a_view_saved_before_groups_keeps_its_panes_in_a_group() {
        // The Focus view as the person reshaped it before views had groups:
        // its panes, bare.
        let mut old = layout::focus();
        let Node::Group { root, .. } = &mut old else {
            panic!("the Focus view is one group")
        };
        let bare = (**root).clone();
        let (root, customized) = restored(Some((&bare, true)), layout::focus());
        assert!(customized);
        assert_eq!(root.groups().len(), 1, "the panes are in a group");
        assert_eq!(root.panes(), bare.panes(), "the person's panes are kept");
        // A view of no groups, such as Fleet, stays as it was.
        let (fleet, _) = restored(Some((&layout::fleet(), false)), layout::fleet());
        assert!(fleet.groups().is_empty());
    }

    #[test]
    fn a_view_never_saved_opens_as_the_default() {
        assert_eq!(restored(None, layout::usage()), (layout::usage(), false));
    }
}

#[cfg(test)]
mod chat_tests {
    use super::*;
    use crate::chat_levels::{Detail, Level, Width};
    use crate::views::{Component, LayoutHistory, LayoutSnapshot, PageChoices, Pages, WindowPages};

    fn saved(pane: &str) -> SavedViews {
        SavedViews::from_text(&format!(
            r#"{{
            "pages": true,
            "focus": "focus-id",
            "views": [{{
                "name":"page-1", "title":"My focus", "template":"Focus", "customized":true,
                "root":{{"type":"group", "id":12, "agent":"focus-id", "root":{pane}}}
            }}]
        }}"#
        ))
        .unwrap()
    }

    #[test]
    fn partner_labels_leave_saved_component_ids_and_personal_titles_alone() {
        let mut file = saved(r#"{"type":"pane","id":4,"component":"alfonso"}"#);
        file.views[0].title = Some("My Alfonso".into());
        let text = file.to_text().unwrap();
        let opened = SavedViews::from_text(&text).unwrap();
        assert_eq!(opened.focus.as_deref(), Some("focus-id"));
        assert_eq!(opened.views[0].title(), "My Alfonso");
        assert_eq!(opened.views[0].root.panes(), [(4, Component::Alfonso)]);
        assert_eq!(serde_json::to_value(Component::Alfonso).unwrap(), "alfonso");
        assert_eq!(Component::Alfonso.title(), "Fonso");
        assert_eq!(Component::Fleet.title(), "Fonsos");
    }

    #[test]
    fn old_chat_and_transcript_tabs_keep_one_chat_at_the_shown_level() {
        for (component, level) in [
            ("transcript", Level::Everything),
            ("chat", Level::Conversation),
            ("board", Level::Conversation),
        ] {
            let mut file = saved(&format!(
                r#"{{"type":"pane","id":4,"component":"{component}","tabs":["chat","transcript","board"]}}"#
            ));
            assert!(file.migrate_chats());
            let root = &file.views[0].root;
            assert_eq!(
                root.panes(),
                [(
                    4,
                    if component == "board" {
                        Component::Board
                    } else {
                        Component::Chat
                    }
                )]
            );
            assert_eq!(root.tabs_of(4), [Component::Chat, Component::Board]);
            assert_eq!(
                root.chat_detail(4),
                Some(Detail {
                    level: Some(level),
                    width: Width::Comfortable
                })
            );
            assert!(!file.migrate_chats());
        }
    }

    #[test]
    fn a_lone_transcript_is_read_as_chat_at_everything() {
        let mut file = saved(r#"{"type":"pane","id":4,"component":"transcript"}"#);
        assert!(file.migrate_chats());
        assert_eq!(file.views[0].root.panes(), [(4, Component::Chat)]);
        assert_eq!(
            file.views[0].root.chat_detail(4),
            Some(Detail {
                level: Some(Level::Everything),
                width: Width::Comfortable
            })
        );
    }

    #[test]
    fn a_chat_without_a_level_round_trips_as_following() {
        let mut file = saved(r#"{"type":"pane","id":4,"component":"chat"}"#);
        assert!(!file.migrate_chats());
        assert_eq!(file.views[0].root.chat_detail(4), None);
        let detail = Detail {
            level: None,
            width: Width::Wide,
        };
        assert!(file.views[0].root.set_chat_detail(4, detail));
        let text = file.to_text().unwrap();
        assert!(!text.contains("\"level\""));
        let reopened = SavedViews::from_text(&text).unwrap();
        assert_eq!(
            initial_views(Some(&reopened))[0].root.chat_detail(4),
            Some(detail)
        );
    }

    #[test]
    fn a_file_with_detail_is_unchanged_when_opened() {
        let mut file = saved(
            r#"{"type":"pane","id":4,"component":"chat","chat_detail":{"level":"work","width":"focused"}}"#,
        );
        let before = file.to_text().unwrap();
        assert!(!file.migrate_chats());
        assert_eq!(file.to_text().unwrap(), before);
        assert_eq!(
            file.views[0].root.chat_detail(4).unwrap().level,
            Some(Level::Work)
        );
        assert_eq!(initial_views(Some(&file))[0], file.views[0]);
    }

    #[test]
    fn templates_map_the_old_tabs_and_keep_a_saved_pick_on_the_same_shape() {
        let mut file = SavedViews {
            views: initial_views(None),
            pages: true,
            focus: None,
            rail_open: false,
            scope: None,
            rail_places: None,
            rail_place_rows: None,
        };
        // A fresh template no longer carries the old Transcript tab, so start
        // from the raw Focus layout to stand in for a file saved before the
        // tabs were combined.
        file.views[0].root = crate::views::focus();
        assert!(file.views[0].root.show_tab(4, Component::Transcript));
        let views = initial_views(Some(&file));
        assert!(!views[0].customized);
        assert_eq!(
            views[0].root.chat_detail(4).unwrap().level,
            Some(Level::Everything)
        );
        let views = initial_views(None);
        assert_eq!(views[0].root.chat_detail(4), None);
        assert!(views.iter().all(|view| {
            view.root.panes().iter().all(|(id, shown)| {
                *shown != Component::Transcript
                    && !view.root.tabs_of(*id).contains(&Component::Transcript)
            })
        }));
    }

    #[test]
    fn a_duplicate_keeps_the_chat_detail_and_reset_restores_the_templates() {
        let original = saved(
            r#"{"type":"pane","id":4,"component":"chat","chat_detail":{"level":"everything","width":"wide"}}"#,
        );
        let mut pages = Pages::initial(Some(
            Pages::from_text(&original.to_text().unwrap()).unwrap(),
        ));
        let mut window: WindowPages = WindowPages::new("page-1".into());
        let duplicate = pages.duplicate("page-1", &mut window).unwrap();
        assert_ne!(duplicate, original.views[0].id);
        assert_eq!(
            pages.get(&duplicate).unwrap().root.chat_detail(4),
            Some(Detail {
                level: Some(Level::Everything),
                width: Width::Wide
            })
        );
        let candidates = ["focus-id".into()];
        assert!(pages.reset(&duplicate, 1, |_| true, &candidates, [(1, &mut window)]));
        assert_eq!(pages.get(&duplicate).unwrap().root.chat_detail(4), None);
    }

    #[test]
    fn a_chat_detail_change_is_not_a_layout_undo_step() {
        let mut pages = Pages::initial(None);
        let page = pages.get_mut("Focus").unwrap();
        let mut undo = LayoutHistory::default();
        let detail = Detail {
            level: Some(Level::Work),
            width: Width::Focused,
        };
        let before = LayoutSnapshot::new(page);
        assert!(page.edit_root(|root| root.set_chat_detail(4, detail)));
        undo.record(before, page);
        assert!(!undo.can_take(false));
        let before = LayoutSnapshot::new(page);
        let split = page.split_pane(4, crate::views::Axis::Row).unwrap();
        undo.record(before, page);
        let later = Detail {
            level: Some(Level::Everything),
            width: Width::Wide,
        };
        let before = LayoutSnapshot::new(page);
        assert!(page.edit_root(|root| root.set_chat_detail(4, later)));
        undo.record(before, page);
        assert!(undo.take(false, page, &mut PageChoices::default(), |_| true));
        assert_eq!(page.root.chat_detail(4), Some(later));
        assert!(page.root.find(split).is_none());
        assert!(!undo.can_take(false));
    }
}

#[cfg(test)]
mod template_title_tests {
    use super::*;
    use crate::views::{Pages, page_templates};

    fn transcript_page(views: &[SavedView]) -> &SavedView {
        views.iter().find(|page| page.id == "Transcripts").unwrap()
    }

    fn old_file(title: Option<&str>) -> SavedViews {
        let mut views = initial_views(None);
        views
            .iter_mut()
            .find(|page| page.id == "Transcripts")
            .unwrap()
            .title = title.map(str::to_owned);
        SavedViews {
            views,
            pages: true,
            focus: None,
            rail_open: false,
            scope: None,
            rail_places: None,
            rail_place_rows: None,
        }
    }

    #[test]
    fn a_fresh_default_page_displays_chats_without_changing_its_identity() {
        let views = initial_views(None);
        let page = transcript_page(&views);
        assert_eq!(page.title(), "Chats");
        assert_eq!(page.template_name(), "Transcripts");
    }

    #[test]
    fn a_saved_default_title_opens_as_chats() {
        for title in [None, Some("Transcripts")] {
            let mut file = old_file(title);
            assert!(file.migrate_chats());
            assert_eq!(transcript_page(&file.views).title(), "Chats");
            assert!(!file.migrate_chats());
            assert_eq!(
                transcript_page(&initial_views(Some(&file))).title(),
                "Chats"
            );
        }
    }

    #[test]
    fn a_saved_title_the_person_chose_stays() {
        let mut file = old_file(Some("My old conversations"));
        file.migrate_chats();
        assert_eq!(
            transcript_page(&initial_views(Some(&file))).title(),
            "My old conversations"
        );
    }

    #[test]
    fn the_template_picker_lists_chats_and_new_pages_use_that_name() {
        let templates: Vec<_> = page_templates().collect();
        assert_eq!(templates[1], ("Transcripts", "Chats"));
        let mut pages = Pages::initial(None);
        let page = pages.new_page("Focus", templates[1].0).unwrap();
        let page = pages.get(&page).unwrap();
        assert_eq!(page.title(), "Chats 2");
        assert_eq!(page.template_name(), "Transcripts");
    }
}

#[cfg(test)]
mod lock_tests {
    use crate::views::Pages;

    fn locked(pages: &Pages) -> Vec<&str> {
        pages
            .views()
            .iter()
            .filter(|page| page.locked)
            .map(|page| page.id.as_str())
            .collect()
    }

    #[test]
    fn a_locked_page_is_saved_locked_and_opens_locked_again() {
        let mut pages = Pages::initial(None);
        pages.get_mut("Transcripts").unwrap().set_locked(true);
        let text = pages.to_text().unwrap();
        assert_eq!(
            text.matches("\"locked\": true").count(),
            1,
            "only the locked page writes the field"
        );
        assert!(!text.contains("\"locked\": false"));
        let reopened = Pages::initial(Some(Pages::from_text(&text).unwrap()));
        assert_eq!(locked(&reopened), ["Transcripts"]);
        assert_eq!(reopened.to_text().unwrap(), text);
    }

    #[test]
    fn a_file_from_before_locks_opens_every_page_unlocked() {
        let old = r#"{
            "pages": true,
            "focus": "focus-id",
            "views": [
                {"name": "Focus", "title": "Mine", "template": "Focus", "customized": true,
                 "root": {"type": "group", "id": 12, "agent": "focus-id",
                          "root": {"type": "pane", "id": 4, "component": "chat"}}},
                {"name": "Fleet", "template": "Fleet",
                 "root": {"type": "pane", "id": 1, "component": "empty"}}
            ]
        }"#;
        let pages = Pages::initial(Some(Pages::from_text(old).unwrap()));
        assert_eq!(pages.get("Focus").unwrap().title(), "Mine");
        assert!(locked(&pages).is_empty());
        let saved = super::SavedViews::from_text(old).unwrap();
        assert!(saved.views.iter().all(|view| !view.locked));
    }

    /// Each sort and each kind of choice as a file keeps it, written and
    /// read back unchanged; no choices is every workspace.
    #[test]
    fn a_rail_list_is_kept_as_its_sort_and_typed_choices() {
        use crate::panes::rail::{Choice, RailList, Sort};

        #[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq)]
        struct File {
            #[serde(
                default,
                skip_serializing_if = "Option::is_none",
                with = "super::saved_rail"
            )]
            rail_list: Option<RailList>,
        }
        let every = |sort| RailList {
            sort,
            choices: Vec::new(),
        };
        let mixed = RailList {
            sort: Sort::Asks,
            choices: vec![
                Choice::Workspace("w".into()),
                Choice::Project("p".into()),
                Choice::NoProject(Some("w".into())),
                Choice::NoProject(None),
                Choice::NoWorkspace,
            ],
        };
        for (list, json) in [
            (every(Sort::Asks), r#"{"sort":"asks","choices":[]}"#),
            (every(Sort::Name), r#"{"sort":"name","choices":[]}"#),
            (every(Sort::Project), r#"{"sort":"project","choices":[]}"#),
            (
                mixed,
                r#"{"sort":"asks","choices":[{"workspace":"w"},{"project":"p"},{"no_project":"w"},{"no_project":null},{"no_workspace":true}]}"#,
            ),
        ] {
            let file = File {
                rail_list: Some(list),
            };
            let text = serde_json::to_string(&file).unwrap();
            assert_eq!(text, format!(r#"{{"rail_list":{json}}}"#));
            assert_eq!(serde_json::from_str::<File>(&text).unwrap(), file);
        }
        let none = File { rail_list: None };
        assert_eq!(serde_json::to_string(&none).unwrap(), "{}");
        assert_eq!(serde_json::from_str::<File>("{}").unwrap(), none);
    }
}
