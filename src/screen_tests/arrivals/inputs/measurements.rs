use super::{GLOBAL, HOME, agent_case, live_page, other_agent, queue};
use crate::screen_tests::arrivals::{CHROME, PAGES, pane_cells, parts};

#[test]
#[ignore = "prints build counts for three arrivals on each page"]
fn scoped_arrival_measurements() {
    for &page in PAGES {
        let (mut rt, _link) = live_page(page);
        let on_page = agent_case(&rt);
        let off_page = other_agent(&rt);
        for (case, agent) in [
            ("stored transcript message", &on_page),
            ("board read", &on_page),
            ("fleet activity", &off_page),
        ] {
            let (_, make) = GLOBAL
                .iter()
                .chain(HOME)
                .find(|(name, _)| *name == case)
                .unwrap();
            let change = make(&rt, agent);
            let regions = parts(&rt);
            let panes: Vec<_> = rt
                .state
                .shown_panes(crate::state::FIRST)
                .into_iter()
                .map(|(id, _)| (id, pane_cells::builds_of(id)))
                .collect();
            let chrome = CHROME.map(pane_cells::chrome_builds);
            queue(&mut rt, change);
            let rebuilt: Vec<_> = panes
                .into_iter()
                .filter(|(id, n)| pane_cells::builds_of(*id) != *n)
                .map(|(id, _)| crate::holder::pane_key(id))
                .collect();
            let built_chrome: Vec<_> = CHROME
                .into_iter()
                .zip(chrome)
                .filter(|(key, n)| pane_cells::chrome_builds(key) != *n)
                .map(|(key, _)| key)
                .collect();
            let nodes = rt.elements();
            // Count mounted elements in rebuilt regions, not Rune's walk over
            // every mounted element or its reuse of nested memoized rows.
            let mut elements = 0;
            for key in rebuilt
                .iter()
                .map(String::as_str)
                .chain(built_chrome.iter().copied())
            {
                let path = &nodes
                    .iter()
                    .find(|node| node.key.as_deref() == Some(key))
                    .unwrap_or_else(|| panic!("{page}/{case}: missing region {key}"))
                    .path;
                let prefix = format!("{path}/");
                elements += nodes
                    .iter()
                    .filter(|node| node.path == *path || node.path.starts_with(&prefix))
                    .count();
            }
            let pane_names = rebuilt
                .iter()
                .map(|key| regions[key].as_str())
                .collect::<Vec<_>>()
                .join(", ");
            println!(
                "MEASURE|{page}|{case}|{}|{elements}|{}|{pane_names}",
                rebuilt.len(),
                built_chrome.join(", ")
            );
        }
    }

    let rt = super::busy_fleet::window(super::busy_fleet::REARRANGED_FOCUS);
    let agent = agent_case(&rt);
    let key = rt.state.data.chat_of(&agent).unwrap();
    println!(
        "STEPJOIN|{} input rows",
        rt.state.data.steps.session_rows(&key.1).count()
    );
}
