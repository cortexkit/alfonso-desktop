use crate::panes::{cache, needs as needs_rules, rooms as room_rules};

/// What a pane shows. Saved views name components in snake case.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Component {
    /// The Alfonso in focus: its creature, name, state and status.
    Alfonso,
    /// The Alfonso's board.
    Board,
    /// The Alfonso's own open notes for its home chat.
    Notes,
    /// The Alfonso's asks for the person.
    Asks,
    /// The Alfonso's delegated work.
    Work,
    /// The commands the Alfonso and its delegated workers run, and those
    /// that ended in the last hour, live from AFT.
    Shells,
    /// The Alfonso's recent activity.
    Timeline,
    /// The Alfonso's prompt cache.
    Cache,
    /// The Alfonso's context status.
    Context,
    /// The Alfonso's context breakdown.
    Breakdown,
    /// The chat with everything in it: tool calls, reasoning, notices and
    /// wakes, as their switches say.
    Transcript,
    /// The same chat as the conversation alone: the person's messages, the
    /// Alfonso's words and the app's own status lines.
    Chat,
    /// What needs the person across every Alfonso.
    Needs,
    /// A card for every Alfonso.
    Fleet,
    /// Every room the person can see.
    RoomList,
    /// The room picked in the room list.
    Room,
    /// The members of the room picked.
    RoomMembers,
    /// The account's other computers, live from callosum.
    Computers,
    /// The local vault's sign-ins and keys.
    SignIns,
    /// The project and workspace list and its picked detail.
    Projects,
    /// The fixed place for the person's and the projects' Magic Context data.
    MagicContext,
    /// The account's backups, from Backup and Restore (engram): how they
    /// stand, storage, restore points of every computer and restoring from
    /// one. The Backup & Restore place's one pane.
    Backup,
    /// The Memories of one project: the project of the Alfonso whose group
    /// holds the pane (a group is the part of a page about one Alfonso).
    Memories,
    /// The dreamer's tasks and runs for that same project.
    Dreamer,
    /// Provider accounts' limits and credit, live from insula.
    Quotas,
    /// How fast every computer's models write together, averaged over the
    /// last minute, five minutes and hour, live from Astrocyte.
    Stats,
    /// What the fleet's model work cost and how much quota it used over a
    /// span of days, from Astrocyte's history.
    Analytics,
    /// The focused Alfonso's artifacts and reviews.
    Artifacts,
    /// The artifact picked in the Artifacts list.
    Reader,
    /// The flows installed on this computer, live from basal.
    Flows,
    /// The flow picked in the Flows list, in full.
    FlowDetails,
    /// The CortexKit catalog's packages, and the open MCP directory, read
    /// from the catalog's host.
    Catalog,
    /// The package or directory entry picked in the Catalog list, in full.
    Package,
    /// Devices asking to join the person's account, or being removed from
    /// it, from callosum.
    DeviceApprovals,
    /// The standing permissions the person gave on this computer, live from
    /// cingulate.
    Permissions,
    /// The Alfonso's whole context as boxes sized by the tokens each piece
    /// costs, from Magic Context.
    ContextMap,
    /// A message-by-message log of calls and token counts, added on request.
    StepLog,
    /// The app's settings and each module's, the Settings place's one pane.
    /// No picker offers it: Settings is reached by its own button and key.
    Settings,
    /// CortexKit's modules on this computer: the ones needing attention, the
    /// brain they make up and the list of them all, live from Subconscious.
    /// No picker offers it: only its own place shows it.
    StatusPage,
    /// Nothing yet: the person picks what the pane shows. A saved view naming
    /// a component this build does not have loads as an empty pane.
    #[serde(other)]
    Empty,
}

/// What a component is about. A group is the part of a page about one
/// Alfonso, so what a pane in a group can be set to show depends on this.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// The Alfonso whose group holds the pane, or that Alfonso's project.
    Alfonso,
    /// The whole computer, the same wherever the pane sits.
    Computer,
}

/// The components about one Alfonso that still make sense in a pane outside
/// any group, so a picker there offers them beside the computer's. None
/// does yet: each shows nothing, or something else, without its Alfonso.
const ALFONSO_WITHOUT_A_GROUP: &[Component] = &[];

/// The height of a pane's sheet drawn as a strip: one row and no header, as
/// the Focus page draws its cache and context strips, 48 points high with the
/// room round each pane's sheet. Each component with a strip draws it below
/// 76 to 92 points, so this is the least such a pane is drawn at.
pub const STRIP: f32 = 40.;

/// The height of the title or tab row in a pane's sheet, not its drag grip.
pub const PANE_HEADER: f32 = 32.;

/// The least width and height of a pane whose component draws the same at
/// every size, or whose smallest form has no size of its own.
pub const LEAST_PLAIN: [f32; 2] = [240., 120.];

/// The least width and height of a pane with a message box under its
/// posts: its header, one post and the whole box, whose field, attach,
/// microphone and send controls need 320 points across to stay readable.
pub const LEAST_WITH_MESSAGE_BOX: [f32; 2] = [320., 200.];

impl Component {
    /// The least width and height, in points, a pane showing this component
    /// is drawn at: its sheet with its border and any header, the size the
    /// pane's own rules measure to pick a form. Each is the smallest size at
    /// which the component's smallest form still draws whole, its header,
    /// controls and a row in sight; words that are cut short by design may
    /// be. A page never lays a pane out smaller, nor lets a divider drag it
    /// smaller, unless the screen itself is smaller than the page.
    pub fn least_size(self) -> [f32; 2] {
        match self {
            // The one-row strips: an avatar, name and state tag, with the
            // status cut short; the caption, figures and bar; the latest
            // event, ask or room; the providers' line.
            Component::Alfonso
            | Component::Breakdown
            | Component::Asks
            | Component::Timeline
            | Component::RoomList
            | Component::Quotas => [240., STRIP],
            // The members' count strip, whose caption shortens to fit 170
            // points beside the count.
            Component::RoomMembers => [170., STRIP],
            // The caption and figures take 210 points of the strip and the
            // steps' squares fill what is left.
            Component::Cache => [240., STRIP],
            // Used tokens, the window and the meter; the caption comes from
            // 300 points and the cache's figure from 380.
            Component::Context => [200., STRIP],
            // The title, or tabs, and the count of running work.
            Component::Work => [200., STRIP],
            // The summary: the caption, the count on the person and one lane,
            // with later lanes folded into one line.
            Component::Board => [160., 80.],
            // The counts strip under the header: each Alfonso's avatar and
            // count of asks.
            Component::Needs => [240., 80.],
            // One tile: an avatar, name and place in a card.
            Component::Fleet => [240., 160.],
            // One project card, 240 points at least, inside the pane's
            // padding, with the picked project's detail in its place.
            Component::Projects => [288., 200.],
            Component::Transcript | Component::Chat | Component::Room => LEAST_WITH_MESSAGE_BOX,
            Component::Notes
            | Component::Shells
            | Component::Computers
            | Component::SignIns
            | Component::MagicContext
            | Component::Backup
            | Component::Memories
            | Component::Dreamer
            | Component::Stats
            | Component::Analytics
            | Component::Artifacts
            | Component::Reader
            | Component::Flows
            | Component::FlowDetails
            | Component::Catalog
            | Component::Package
            | Component::DeviceApprovals
            | Component::Permissions
            | Component::ContextMap
            | Component::StepLog
            | Component::Settings
            | Component::StatusPage
            | Component::Empty => LEAST_PLAIN,
        }
    }
}

impl Component {
    /// Whether the pane shows an Alfonso's chat, whole or as the
    /// conversation alone: the panes that hold its message box.
    pub fn is_chat(self) -> bool {
        matches!(self, Component::Transcript | Component::Chat)
    }

    /// What the component is about. An empty pane is about nothing yet.
    /// Every component names its scope here, so a new one has to choose.
    pub fn scope(self) -> Option<Scope> {
        use Scope::{Alfonso, Computer};
        match self {
            Component::Alfonso
            | Component::Board
            | Component::Notes
            | Component::Asks
            | Component::Work
            | Component::Shells
            | Component::Timeline
            | Component::Cache
            | Component::Context
            | Component::Breakdown
            | Component::Transcript
            | Component::Chat
            | Component::ContextMap
            | Component::StepLog
            | Component::Artifacts
            | Component::Reader
            | Component::Memories
            | Component::Dreamer
            | Component::Flows
            | Component::FlowDetails
            | Component::Permissions => Some(Alfonso),
            Component::Needs
            | Component::Fleet
            | Component::RoomList
            | Component::Room
            | Component::RoomMembers
            | Component::Computers
            | Component::SignIns
            | Component::Projects
            | Component::MagicContext
            | Component::Backup
            | Component::Quotas
            | Component::Stats
            | Component::Analytics
            | Component::DeviceApprovals
            | Component::Catalog
            | Component::Package
            | Component::Settings
            | Component::StatusPage => Some(Computer),
            Component::Empty => None,
        }
    }

    /// Whether a picker offers this component for a pane inside a group
    /// (`in_group`) or outside any. In a group every pane is about that
    /// group's Alfonso, so only what is about an Alfonso is offered there;
    /// outside one, what is about the whole computer, and the few things
    /// about an Alfonso that make sense without one. An empty pane fits
    /// anywhere. A pane already showing something else keeps it: this only
    /// decides what is offered.
    pub fn offered(self, in_group: bool) -> bool {
        match self.scope() {
            None => true,
            Some(Scope::Alfonso) => in_group || ALFONSO_WITHOUT_A_GROUP.contains(&self),
            Some(Scope::Computer) => !in_group,
        }
    }

    /// What a picker lists for a pane inside a group or outside any, in
    /// [`Self::PICKABLE`]'s order.
    pub fn offers(in_group: bool) -> impl Iterator<Item = Component> {
        Self::PICKABLE
            .iter()
            .copied()
            .filter(move |component| component.offered(in_group))
    }

    /// Everything a pane can be set to show, in the order the picker lists them.
    pub const PICKABLE: &[Component] = &[
        Component::Alfonso,
        Component::Chat,
        Component::Transcript,
        Component::Board,
        Component::Notes,
        Component::Asks,
        Component::Work,
        Component::Shells,
        Component::Timeline,
        Component::Cache,
        Component::Context,
        Component::Breakdown,
        Component::ContextMap,
        Component::Memories,
        Component::Dreamer,
        Component::StepLog,
        Component::Needs,
        Component::Fleet,
        Component::RoomList,
        Component::Room,
        Component::RoomMembers,
        Component::Computers,
        Component::Quotas,
        Component::Stats,
        Component::Analytics,
        Component::Artifacts,
        Component::Reader,
        Component::Flows,
        Component::FlowDetails,
        Component::Catalog,
        Component::Package,
        Component::DeviceApprovals,
        Component::Permissions,
        Component::Empty,
    ];

    /// The component's name on a pane's tab, shorter where its title is
    /// long.
    pub fn tab_title(self) -> &'static str {
        match self {
            Component::Work => "Work",
            other => other.title(),
        }
    }

    /// The heading of a pane showing this component.
    pub fn title(self) -> &'static str {
        match self {
            Component::Alfonso => "Fonso",
            Component::Board => "Board",
            Component::Notes => "Notes",
            Component::Asks => "Asks",
            Component::Work => "Delegated work",
            Component::Shells => crate::panes::shells::TITLE,
            Component::Timeline => "Timeline",
            Component::Cache => cache::Subject::Alfonso.caption(),
            Component::Context => "Context",
            Component::Breakdown => "Context breakdown",
            Component::Transcript => "Transcript",
            Component::Chat => "Chat",
            Component::Needs => needs_rules::TITLE,
            Component::Fleet => "Fonsos",
            Component::RoomList => room_rules::ROOMS_TITLE,
            Component::Room => "Room",
            Component::RoomMembers => room_rules::MEMBERS_TITLE,
            Component::Computers => "Computers",
            Component::SignIns => super::kinds::SIGN_INS_PLACE,
            Component::Projects => crate::panes::projects::TITLE,
            Component::MagicContext => crate::magic_context::place::TITLE,
            Component::Backup => crate::panes::backup::TITLE,
            Component::Memories => crate::magic_context::place::Tab::Memories.words(),
            Component::Dreamer => crate::magic_context::place::Tab::Dreamer.words(),
            Component::Quotas => crate::panes::quotas::CAPTION,
            Component::Stats => crate::panes::stats::TITLE,
            Component::Analytics => "Analytics",
            Component::Artifacts => "Artifacts",
            Component::Reader => "Reader",
            Component::Flows => crate::panes::flows::LIST_TITLE,
            Component::FlowDetails => crate::panes::flows::DETAILS_TITLE,
            Component::Catalog => crate::panes::catalog::TITLE,
            Component::Package => crate::panes::catalog::SIDE_TITLE,
            Component::DeviceApprovals => "Device approvals",
            Component::Permissions => "Permissions",
            Component::ContextMap => crate::panes::context_map::TITLE,
            Component::StepLog => "Step log",
            Component::Settings => "Settings",
            Component::StatusPage => super::kinds::STATUS_PAGE_PLACE,
            Component::Empty => "Empty pane",
        }
    }

    /// The keys a pane answers to beyond Tab and g, by its component.
    pub fn pane_keys(self) -> crate::pane_keys::Hints {
        use crate::pane_keys as hints;
        match self {
            Component::Alfonso => hints::ALFONSO,
            Component::Board => hints::BOARD,
            Component::Notes => hints::NOTES,
            Component::Asks => hints::ASKS,
            Component::Cache => hints::CACHE,
            Component::RoomList => hints::ROOM_LIST,
            Component::Computers => hints::COMPUTERS,
            Component::SignIns => hints::SIGN_INS,
            Component::Projects => hints::PROJECTS,
            Component::MagicContext => hints::MAGIC_CONTEXT,
            Component::Backup => hints::BACKUP,
            Component::Memories => hints::MEMORIES,
            Component::Dreamer => hints::DREAMER,
            Component::Artifacts => hints::ARTIFACTS,
            Component::Permissions => hints::PERMISSIONS,
            Component::DeviceApprovals => hints::DEVICE_APPROVALS,
            Component::Reader => hints::READER,
            Component::Room => hints::ROOM,
            Component::Transcript => hints::TRANSCRIPT,
            Component::Chat => hints::CHAT,
            Component::Needs => hints::NEEDS,
            Component::RoomMembers => hints::ROOM_MEMBERS,
            Component::Fleet => hints::FLEET,
            Component::Settings => hints::SETTINGS,
            Component::Work => hints::WORK,
            Component::Shells => hints::SHELLS,
            Component::Analytics => hints::ANALYTICS,
            Component::Flows => hints::FLOWS,
            Component::FlowDetails => hints::FLOW_DETAILS,
            Component::Catalog => hints::CATALOG,
            Component::Package => hints::PACKAGE,
            Component::Quotas => hints::QUOTAS,
            Component::Stats => hints::STATS,
            Component::ContextMap => hints::CONTEXT_MAP,
            Component::StepLog => hints::STEP_LOG,
            Component::Timeline => hints::TIMELINE,
            Component::Context => hints::CONTEXT,
            Component::Breakdown => hints::BREAKDOWN,
            Component::StatusPage => hints::STATUS_PAGE,
            Component::Empty => hints::EMPTY,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Component, Scope};

    /// Every component's scope as the table of what each pane is about says:
    /// a pane about one Alfonso or its project, or about the whole computer.
    #[test]
    fn each_component_says_what_it_is_about() {
        use Component::*;
        let alfonso = [
            Alfonso,
            Board,
            Notes,
            Asks,
            Work,
            Shells,
            Timeline,
            Cache,
            Context,
            Breakdown,
            Transcript,
            Chat,
            ContextMap,
            StepLog,
            Artifacts,
            Reader,
            Memories,
            Dreamer,
            Flows,
            FlowDetails,
            Permissions,
        ];
        let computer = [
            Needs,
            Fleet,
            RoomList,
            Room,
            RoomMembers,
            Computers,
            SignIns,
            Projects,
            MagicContext,
            Backup,
            Quotas,
            Stats,
            Analytics,
            DeviceApprovals,
            Catalog,
            Package,
            Settings,
            StatusPage,
        ];
        for component in alfonso {
            assert_eq!(component.scope(), Some(Scope::Alfonso), "{component:?}");
        }
        for component in computer {
            assert_eq!(component.scope(), Some(Scope::Computer), "{component:?}");
        }
        assert_eq!(Empty.scope(), None);
    }

    /// A pane in a group is offered only what is about that group's Alfonso,
    /// so Permissions there can't list every Alfonso's grants by mistake and
    /// Rooms or the Alfonsos' cards aren't offered as if they were about it. A
    /// pane outside any group is offered what is about the whole computer.
    /// An empty pane can be picked anywhere.
    #[test]
    fn a_group_offers_only_what_is_about_its_alfonso() {
        let in_group: Vec<Component> = Component::offers(true).collect();
        let outside: Vec<Component> = Component::offers(false).collect();
        for component in [
            Component::Permissions,
            Component::Memories,
            Component::Dreamer,
            Component::Board,
        ] {
            assert!(in_group.contains(&component), "{component:?} in a group");
            assert!(!outside.contains(&component), "{component:?} outside");
        }
        for component in [
            Component::Fleet,
            Component::Quotas,
            Component::Stats,
            Component::RoomList,
            Component::Needs,
            Component::Analytics,
        ] {
            assert!(!in_group.contains(&component), "{component:?} in a group");
            assert!(outside.contains(&component), "{component:?} outside");
        }
        assert!(
            in_group
                .iter()
                .all(|component| component.scope() != Some(Scope::Computer)),
            "a group offers nothing about the whole computer: {in_group:?}"
        );
        assert!(
            outside
                .iter()
                .all(|component| component.scope() != Some(Scope::Alfonso)),
            "outside a group nothing about one Fonso is offered yet: {outside:?}"
        );
        assert!(in_group.contains(&Component::Empty) && outside.contains(&Component::Empty));
        // Between them, the two lists still offer everything a picker can.
        assert_eq!(
            in_group.len() + outside.len(),
            Component::PICKABLE.len() + 1
        );
    }
}
