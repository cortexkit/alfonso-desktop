use std::collections::BTreeMap;

use serde_json::{Map, Value};
use subc_control::config::FLEET_LAYER;

use crate::wire::settings::{Layer, Level, Show, ShowPair};

use super::super::editing::{join, split};
use super::admission::Rule;

/// Checks the reads at one declared unit and borrows just the evidence at it.
pub(super) fn checked_units<'a>(
    pair: &'a ShowPair,
    module: &str,
    path: &str,
    rule: Rule<'_>,
) -> Option<(Unit<'a>, Unit<'a>)> {
    if pair.shown.base_generation != pair.above.base_generation {
        return None;
    }
    let shown = Unit::read(&pair.shown, module, path, true)?;
    let above = Unit::read(&pair.above, module, path, false)?;
    if shown.layers.default != above.layers.default || shown.layers.fleet != above.layers.fleet {
        return None;
    }
    if !shown.layers.has_local() && (shown.value != above.value || shown.sources != above.sources) {
        return None;
    }
    shown.check(path, rule)?;
    above.check(path, rule)?;
    Some((shown, above))
}

pub(super) struct Unit<'a> {
    value: Option<&'a Value>,
    sources: BTreeMap<&'a str, &'a str>,
    layers: Layers<'a>,
}

#[derive(PartialEq)]
pub(super) struct FrozenUnit {
    value: Option<Value>,
    sources: BTreeMap<String, String>,
    default: FrozenNode,
    fleet: Option<FrozenNode>,
    user: Option<FrozenNode>,
}

impl FrozenUnit {
    pub(super) fn matches(&self, unit: &Unit<'_>) -> bool {
        self.value.as_ref() == unit.value
            && self.sources.len() == unit.sources.len()
            && self
                .sources
                .iter()
                .zip(&unit.sources)
                .all(|((path, layer), (p, l))| path == *p && layer == *l)
            && self.default.borrowed() == unit.layers.default
            && self.fleet.as_ref().map(FrozenNode::borrowed) == unit.layers.fleet
            && self.user.as_ref().map(FrozenNode::borrowed) == unit.layers.user
    }
}

impl<'a> Unit<'a> {
    pub(super) fn freeze(&self) -> FrozenUnit {
        FrozenUnit {
            value: self.value.cloned(),
            sources: self
                .sources
                .iter()
                .map(|(&p, &l)| (p.into(), l.into()))
                .collect(),
            default: self.layers.default.freeze(),
            fleet: self.layers.fleet.map(Node::freeze),
            user: self.layers.user.map(Node::freeze),
        }
    }

    fn read(show: &'a Show, module: &str, path: &str, shown: bool) -> Option<Self> {
        let through = (!shown).then_some(FLEET_LAYER);
        if show.module_id != module
            || show.through.as_deref() != through
            || show.project_id.is_some()
            || show.file_error.is_some()
            || !show.effective.is_object()
        {
            return None;
        }
        let [default, rest @ ..] = show.layers.as_slice() else {
            return None;
        };
        let (fleet, user) = match (shown, rest) {
            (true, [user]) => (None, Some(user)),
            (true, [fleet, user]) => (Some(fleet), Some(user)),
            (false, []) => (None, None),
            (false, [fleet]) => (Some(fleet), None),
            _ => return None,
        };
        let default = document(default, "default")?;
        let fleet = match fleet {
            Some(layer) => Some(Node::Value(document(layer, FLEET_LAYER)?)),
            None => None,
        };
        let user = match user {
            Some(layer) => {
                document(layer, "user")?;
                Some(Node::Value(Level::User.document(show)?))
            }
            None => None,
        };
        let layers = Layers {
            default: Node::Value(default),
            fleet,
            user,
            suppress_fleet: user.is_some_and(|user| user.at(path).value().is_some()),
            materialized: false,
        };
        let value = Node::Value(&show.effective).at(path).value();
        let mut sources = BTreeMap::new();
        for (pointer, source) in &show.sources {
            if within(path, pointer) {
                sources.insert(pointer.as_str(), source.as_str());
            } else if value.is_some() && within(pointer, path) {
                // A parent object with members has sources at its leaves,
                // not at the parent's own pointer.
                return None;
            }
        }
        Some(Self {
            value,
            sources,
            layers: layers.at(path),
        })
    }

    fn check(&self, path: &str, rule: Rule<'_>) -> Option<()> {
        let count = match self.value {
            Some(value) => self.check_value(path, value, self.layers, &[rule])?,
            None if matches!(self.layers.highest(), Some((_, Node::Value(_)))) => return None,
            None => 0,
        };
        // A source for an absent member, an object that has leaf sources,
        // or a child of an indivisible value is not evidence for the unit.
        (count == self.sources.len()).then_some(())
    }

    fn check_value(
        &self,
        path: &str,
        value: &Value,
        layers: Layers<'_>,
        rules: &[Rule<'_>],
    ) -> Option<usize> {
        if let Some(object) = value.as_object()
            && !object.is_empty()
            && !rules.iter().any(|rule| rule.opaque())
        {
            layers.check_members(object)?;
            let mut count = 0;
            for (name, value) in object {
                let mut children = Vec::new();
                for rule in rules {
                    children.extend(rule.coverage_children(name)?);
                }
                count +=
                    self.check_value(&join(path, name), value, layers.child(name), &children)?;
            }
            return Some(count);
        }
        layers.check_leaf(self.sources.get(path)?, value, rules)?;
        Some(1)
    }
}

fn document<'a>(layer: &'a Layer, name: &str) -> Option<&'a Value> {
    (layer.layer == name
        && layer.project_id.is_none()
        && layer.workspace_id.is_none()
        && layer.document.is_object())
    .then_some(&layer.document)
}

fn within(path: &str, pointer: &str) -> bool {
    let mut parts = pointer.split('/');
    path.split('/').all(|part| parts.next() == Some(part))
}

#[derive(Clone, Copy, PartialEq)]
enum Node<'a> {
    Missing,
    Blocked,
    Value(&'a Value),
}

#[derive(PartialEq)]
enum FrozenNode {
    Missing,
    Blocked,
    Value(Value),
}

impl FrozenNode {
    fn borrowed(&self) -> Node<'_> {
        match self {
            Self::Missing => Node::Missing,
            Self::Blocked => Node::Blocked,
            Self::Value(value) => Node::Value(value),
        }
    }
}

impl<'a> Node<'a> {
    fn freeze(self) -> FrozenNode {
        match self {
            Self::Missing => FrozenNode::Missing,
            Self::Blocked => FrozenNode::Blocked,
            Self::Value(value) => FrozenNode::Value(value.clone()),
        }
    }

    fn child(self, name: &str) -> Self {
        match self {
            Self::Value(Value::Object(object)) => {
                object.get(name).map_or(Self::Missing, Self::Value)
            }
            Self::Value(_) | Self::Blocked => Self::Blocked,
            Self::Missing => Self::Missing,
        }
    }

    fn at(mut self, mut path: &str) -> Self {
        while let Some((_, name, tail)) = split(path) {
            self = self.child(&name);
            path = tail;
        }
        self
    }

    fn value(self) -> Option<&'a Value> {
        match self {
            Self::Value(value) => Some(value),
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
struct Layers<'a> {
    default: Node<'a>,
    fleet: Option<Node<'a>>,
    user: Option<Node<'a>>,
    suppress_fleet: bool,
    materialized: bool,
}

impl<'a> Layers<'a> {
    fn has_local(self) -> bool {
        self.user.and_then(Node::value).is_some()
    }

    fn contributing(self) -> impl Iterator<Item = (&'static str, Node<'a>)> {
        [
            ("user", self.user),
            (FLEET_LAYER, self.fleet.filter(|_| !self.suppress_fleet)),
            ("default", Some(self.default)),
        ]
        .into_iter()
        .filter_map(|(layer, node)| Some((layer, node?)))
    }

    fn highest(self) -> Option<(&'static str, Node<'a>)> {
        self.contributing().find(|(_, node)| *node != Node::Missing)
    }

    fn check_members(self, effective: &Map<String, Value>) -> Option<()> {
        // Check the names the highest explicit object supplies, not a merge
        // of the documents. The leaf checks establish what supplied each value.
        match self.highest() {
            Some((_, Node::Value(Value::Object(explicit)))) => explicit
                .keys()
                .all(|name| effective.contains_key(name))
                .then_some(()),
            Some(_) => None,
            None => Some(()),
        }
    }

    fn child(self, name: &str) -> Self {
        // A member default may be absent from the default document when a
        // contributing layer supplied an object absent from that document.
        let materialized = self.materialized
            || (self.default == Node::Missing
                && self
                    .contributing()
                    .any(|(_, node)| node.value().is_some_and(Value::is_object)));
        Self {
            default: self.default.child(name),
            fleet: self.fleet.map(|node| node.child(name)),
            user: self.user.map(|node| node.child(name)),
            materialized,
            ..self
        }
    }

    fn at(mut self, mut path: &str) -> Self {
        while let Some((_, name, tail)) = split(path) {
            self = self.child(&name);
            path = tail;
        }
        self
    }

    fn check_leaf(self, source: &str, value: &Value, rules: &[Rule<'_>]) -> Option<()> {
        if let Some((layer, node)) = self.highest() {
            return (layer == source && node.value() == Some(value)).then_some(());
        }
        let mut defaults = rules.iter().filter_map(|rule| rule.default()).peekable();
        (source == "default"
            && self.materialized
            && defaults.peek().is_some()
            && defaults.all(|default| default == value))
        .then_some(())
    }
}
