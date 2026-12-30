//! Sample views of the rail with an applied filter.

use alfonso_core::appearance::{Accent, Theme};
use alfonso_core::model::Workspace;
use alfonso_core::panes::rail::{Choice, RailList, Sort};

use crate::state::App;
use crate::views::Component;

const WORKSPACES: [(&str, &str, usize); 5] = [
    ("cortexkit", "CortexKit", 2),
    ("cloud", "Cloud", 2),
    ("studio", "Studio", 3),
    ("workshop", "Workshop", 3),
    ("field", "Field Lab", 3),
];

pub(crate) fn open(s: &mut App) {
    s.pick_theme(Theme::Light);
    s.pick_accent(Accent::Ink);
    s.show_pane_alone(String::new(), Component::Fleet);
    let sample = std::mem::take(&mut s.model.agents);
    let mut agents = sample.iter().cycle();
    for (id, name, size) in WORKSPACES {
        for at in 0..size {
            let mut agent = agents.next().expect("the sample includes Fonsos").clone();
            if !matches!(id, "cortexkit" | "cloud") {
                agent.id = format!("{id}-{at}");
                agent.pending = Some(0);
            }
            agent.workspace = Some(Workspace {
                id: id.into(),
                name: name.into(),
            });
            s.model.agents.push(agent);
        }
    }
    let window = s.windows.scene_mut();
    *window.rail_open = true;
    window.rail_split.rows = Some(5);
    *window.rail_list = RailList {
        sort: Sort::Name,
        choices: ["cortexkit", "cloud"]
            .map(|id| Choice::Workspace(id.into()))
            .to_vec(),
    };
}

pub(crate) fn waiting(s: &mut App) {
    open(s);
    for agent in &mut s.model.agents {
        if matches!(agent.id.as_str(), "field-0" | "studio-0") {
            agent.pending = Some(1);
        }
    }
}

pub(crate) fn collapsed(s: &mut App) {
    waiting(s);
    *s.windows.scene_mut().rail_open = false;
}

pub(crate) fn no_matches(s: &mut App) {
    open(s);
    s.windows.scene_mut().rail_list.choices = vec![Choice::Workspace("absent".into())];
}

pub(crate) fn dark(s: &mut App) {
    waiting(s);
    s.pick_theme(Theme::Dark);
}

pub(crate) fn focused(s: &mut App) {
    open(s);
    s.windows.scene_mut().rail_panel.scene_focus_filter = true;
}
