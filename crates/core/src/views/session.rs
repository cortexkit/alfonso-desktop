//! Project a page's group body into panes for one quick session.

use super::{Child, Component, Extent, Node, PANE_INSET, STRIP};

/// The optional readers a quick session can show alongside Chat. The default
/// set is Chat alone, and no page-only component can be added to it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Availability {
    pub context: bool,
    pub breakdown: bool,
    pub context_map: bool,
    pub step_log: bool,
    pub cache: bool,
}

impl Availability {
    fn contains(self, component: Component) -> bool {
        match component {
            Component::Chat => true,
            Component::Context => self.context,
            Component::Breakdown => self.breakdown,
            Component::ContextMap => self.context_map,
            Component::StepLog => self.step_log,
            Component::Cache => self.cache,
            _ => false,
        }
    }
}

/// Keep the available panes of `body` and pick Chat in the hinted Chat leaf,
/// or the first Chat leaf in reading order. Other leaves keep their source
/// picks where possible. `body` is already resolved for the current window.
///
/// # Panics
///
/// The source must be a group body, without group wrappers, and must hold
/// Chat or Transcript. The caller chooses a fallback body when needed.
pub fn project(body: &Node, winner_hint: Option<u64>, available: Availability) -> Node {
    let mut body = body.clone();
    body.prepare_template();
    let winner = winner_hint
        .and_then(|id| find_chat(&body, Some(id)))
        .or_else(|| find_chat(&body, None))
        .expect("a quick session's source body must hold Chat or Transcript");
    project_node(body, winner, available).expect("the winning Chat pane always survives")
}

fn find_chat(node: &Node, hint: Option<u64>) -> Option<u64> {
    match node {
        Node::Pane {
            id,
            component,
            tabs,
            ..
        } => {
            let holds_chat = if tabs.is_empty() {
                *component == Component::Chat
            } else {
                tabs.contains(&Component::Chat)
            };
            (holds_chat && hint.is_none_or(|hint| *id == hint)).then_some(*id)
        }
        Node::Split { children, .. } => children.iter().find_map(|c| find_chat(&c.node, hint)),
        Node::Group { .. } => panic!("a quick session's source body must not contain groups"),
    }
}

fn project_node(node: Node, winner: u64, available: Availability) -> Option<Node> {
    match node {
        Node::Pane {
            id,
            component,
            mut tabs,
            ..
        } => {
            if tabs.is_empty() {
                tabs.push(component);
            }
            tabs.retain(|&tab| available.contains(tab) && (tab != Component::Chat || id == winner));
            let first = *tabs.first()?;
            let component = if id == winner {
                Component::Chat
            } else if tabs.contains(&component) {
                component
            } else {
                first
            };
            if tabs.len() == 1 {
                return Some(Node::pane(id, component));
            }
            Some(Node::Pane {
                id,
                component,
                tabs,
                chat_detail: None,
            })
        }
        Node::Split { axis, children } => {
            let mut children: Vec<_> = children
                .into_iter()
                .filter_map(|Child { node, size }| {
                    // Keep the extent at this level even if the child split collapses.
                    Some(Child {
                        node: project_node(node, winner, available)?,
                        size,
                    })
                })
                .collect();
            match children.len() {
                0 => None,
                1 => children.pop().map(|child| child.node),
                len => {
                    // Leave a child to fill the spare room without stretching a
                    // bare strip when another child can take it instead.
                    if children.iter().all(|c| matches!(c.size, Extent::Px(_))) {
                        let fill = children
                            .iter()
                            .rposition(|c| !is_strip(c))
                            .unwrap_or(len - 1);
                        children[fill].size = Extent::Fr(1.);
                    }
                    Some(Node::Split { axis, children })
                }
            }
        }
        Node::Group { .. } => panic!("a quick session's source body must not contain groups"),
    }
}

fn is_strip(child: &Child) -> bool {
    matches!(child.size, Extent::Px(points) if points <= STRIP + 2. * PANE_INSET)
        && matches!(&child.node, Node::Pane { tabs, .. } if tabs.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat_levels::{Detail, Level, Width};
    use crate::views::{column, focus, row};
    use Component::*;
    use Extent::{Fr, Px};

    fn readers(cache: bool) -> Availability {
        Availability {
            context: true,
            breakdown: true,
            context_map: true,
            step_log: true,
            cache,
        }
    }

    fn tabbed(id: u64, component: Component, tabs: &[Component]) -> Node {
        Node::Pane {
            id,
            component,
            tabs: tabs.to_vec(),
            chat_detail: None,
        }
    }

    #[test]
    fn focus_projects_to_chat_and_its_readers_without_changing_the_source() {
        let source = focus();
        let original = source.clone();
        let body = source.group_root().expect("Focus is one group");
        let chat = tabbed(4, Chat, &[Chat, ContextMap]);
        let context = column(vec![
            (Node::pane(5, Context), Px(48.)),
            (Node::pane(6, Breakdown), Fr(1.)),
        ]);
        assert_eq!(
            project(body, None, readers(false)),
            row(vec![(chat.clone(), Fr(50.)), (context.clone(), Fr(27.))]),
        );
        assert_eq!(
            project(body, None, readers(true)),
            row(vec![
                (
                    column(vec![(Node::pane(3, Cache), Px(48.)), (chat, Fr(1.))]),
                    Fr(50.),
                ),
                (context, Fr(27.)),
            ]),
        );
        assert_eq!(
            project(body, None, Availability::default()),
            Node::pane(4, Chat),
        );
        assert_eq!(source, original);
    }

    #[test]
    fn legacy_tabs_combine_in_place_without_carrying_over_chat_detail() {
        let body = Node::Pane {
            id: 8,
            component: Breakdown,
            tabs: vec![Notes, ContextMap, Transcript, Breakdown, Chat, Work],
            chat_detail: Some(Detail {
                level: Some(Level::Everything),
                width: Width::Wide,
            }),
        };
        let original = body.clone();
        assert_eq!(
            project(&body, None, readers(true)),
            tabbed(8, Chat, &[ContextMap, Chat, Breakdown]),
        );
        assert_eq!(body, original);
        assert_eq!(
            project(&Node::pane(9, Transcript), None, Availability::default()),
            Node::pane(9, Chat),
        );
    }

    #[test]
    fn only_a_chat_leaf_can_win_and_other_leaves_keep_their_surviving_picks() {
        let body = row(vec![
            (tabbed(1, Breakdown, &[Chat, Context, Breakdown]), Fr(2.)),
            (
                tabbed(2, Notes, &[Chat, StepLog, Notes, ContextMap]),
                Fr(3.),
            ),
            (Node::pane(3, Context), Fr(4.)),
        ]);
        assert_eq!(
            project(&body, Some(2), readers(false)),
            row(vec![
                (tabbed(1, Breakdown, &[Context, Breakdown]), Fr(2.)),
                (tabbed(2, Chat, &[Chat, StepLog, ContextMap]), Fr(3.)),
                (Node::pane(3, Context), Fr(4.)),
            ]),
        );
        let first_wins = row(vec![
            (tabbed(1, Chat, &[Chat, Context, Breakdown]), Fr(2.)),
            (tabbed(2, StepLog, &[StepLog, ContextMap]), Fr(3.)),
            (Node::pane(3, Context), Fr(4.)),
        ]);
        assert_eq!(project(&body, Some(3), readers(false)), first_wins);
        assert_eq!(project(&body, None, readers(false)), first_wins);
    }

    #[test]
    fn cache_availability_preserves_tab_order_or_collapses_the_cache_strip() {
        let body = row(vec![
            (Node::pane(1, Chat), Fr(5.)),
            (
                column(vec![
                    (Node::pane(2, Cache), Px(48.)),
                    (tabbed(3, Cache, &[Context, Cache, StepLog]), Fr(1.)),
                ]),
                Fr(3.),
            ),
        ]);
        assert_eq!(project(&body, None, readers(true)), body);
        assert_eq!(
            project(&body, None, readers(false)),
            row(vec![
                (Node::pane(1, Chat), Fr(5.)),
                (tabbed(3, Context, &[Context, StepLog]), Fr(3.)),
            ]),
        );
    }

    #[test]
    fn fixed_only_splits_leave_the_last_non_strip_to_fill_or_the_last_strip() {
        let context_tabs = tabbed(3, Context, &[Context, Breakdown]);
        let body = row(vec![
            (Node::pane(1, Chat), Fr(5.)),
            (
                column(vec![
                    (Node::pane(2, Breakdown), Px(120.)),
                    (context_tabs.clone(), Px(48.)),
                    (Node::pane(4, Context), Px(48.)),
                    (Node::pane(5, Notes), Fr(1.)),
                ]),
                Fr(3.),
            ),
            (
                column(vec![
                    (
                        row(vec![
                            (Node::pane(6, Cache), Px(96.)),
                            (Node::pane(7, Board), Fr(1.)),
                        ]),
                        Px(48.),
                    ),
                    (Node::pane(8, Context), Px(47.)),
                    (Node::pane(9, Breakdown), Px(32.)),
                    (Node::pane(10, Empty), Fr(1.)),
                ]),
                Fr(2.),
            ),
        ]);
        assert_eq!(
            project(&body, None, readers(true)),
            row(vec![
                (Node::pane(1, Chat), Fr(5.)),
                (
                    column(vec![
                        (Node::pane(2, Breakdown), Px(120.)),
                        (context_tabs, Fr(1.)),
                        (Node::pane(4, Context), Px(48.)),
                    ]),
                    Fr(3.),
                ),
                (
                    column(vec![
                        (Node::pane(6, Cache), Px(48.)),
                        (Node::pane(8, Context), Px(47.)),
                        (Node::pane(9, Breakdown), Fr(1.)),
                    ]),
                    Fr(2.),
                ),
            ]),
        );
    }

    #[test]
    #[should_panic(expected = "source body must hold Chat or Transcript")]
    fn a_body_without_chat_or_transcript_is_not_a_source() {
        project(&Node::pane(1, Context), None, readers(true));
    }
}
