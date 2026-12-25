//! The union of the reads and watches that live windows need.

/// A request's identity. A pane or window id is not part of it: the same
/// resource may be in view in several places. A watch and a finite read can
/// name distinct resources even when they concern the same data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request<S, R, P = ()> {
    pub source: S,
    pub resource: R,
    pub params: P,
}

/// One requested resource, and whether it is wanted only for visible rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wanted<K> {
    pub key: K,
    pub row_only: bool,
}

/// Demand recomputed from all live windows. Applying only this union keeps
/// one window from cancelling another window's reads or watches.
pub struct Demand<K, Scope = ()> {
    requests: Vec<Wanted<K>>,
    scopes: Vec<Scope>,
}

impl<K, Scope> Default for Demand<K, Scope> {
    fn default() -> Self {
        Self {
            requests: Vec::new(),
            scopes: Vec::new(),
        }
    }
}

impl<K: Eq, Scope: Eq> Demand<K, Scope> {
    /// Contributes a request. It is row-only only if every window wants it
    /// solely for a row that was visible, not for a selected or open view.
    pub fn want(&mut self, key: K, row_only: bool) {
        if let Some(known) = self.requests.iter_mut().find(|old| old.key == key) {
            known.row_only &= row_only;
        } else {
            self.requests.push(Wanted { key, row_only });
        }
    }

    /// Contributes one window's scope for a driver that tracks scopes.
    pub fn scope(&mut self, scope: Scope) {
        if !self.scopes.contains(&scope) {
            self.scopes.push(scope);
        }
    }

    /// Adds another window's demand without removing any prior contribution.
    pub fn include(&mut self, window: Self) {
        for Wanted { key, row_only } in window.requests {
            self.want(key, row_only);
        }
        for scope in window.scopes {
            self.scope(scope);
        }
    }

    /// Each distinct request, in order of its first appearance.
    pub fn requests(&self) -> &[Wanted<K>] {
        &self.requests
    }

    /// Each distinct scope, in order of its first appearance.
    pub fn scopes(&self) -> &[Scope] {
        &self.scopes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    type Query = Request<&'static str, &'static str, Value>;

    fn query(source: &'static str, resource: &'static str, params: Value) -> Query {
        Request {
            source,
            resource,
            params,
        }
    }

    #[test]
    fn demand_union_distinguishes_source_resource_and_query_parameters() {
        let first = query(
            "magic-context",
            "memories",
            json!({"project":"x","text":"a","page":1}),
        );
        let other_source = query("elsewhere", "memories", first.params.clone());
        let other_resource = query("magic-context", "observations", first.params.clone());
        let other_search = query(
            "magic-context",
            "memories",
            json!({"project":"x","text":"b","page":1}),
        );
        let other_page = query(
            "magic-context",
            "memories",
            json!({"project":"x","text":"a","page":2}),
        );
        let mut a = Demand::<_, &str>::default();
        a.want(first.clone(), true);
        a.want(other_source.clone(), true);
        a.scope("workspace-a");
        let mut b = Demand::default();
        b.want(
            query(
                "magic-context",
                "memories",
                json!({"page":1,"text":"a","project":"x"}),
            ),
            false,
        );
        b.want(other_resource.clone(), true);
        b.want(other_search.clone(), false);
        b.want(other_page.clone(), false);
        b.scope("workspace-a");
        b.scope("workspace-b");

        a.include(b);
        assert_eq!(
            a.requests(),
            [
                Wanted {
                    key: first,
                    row_only: false
                },
                Wanted {
                    key: other_source,
                    row_only: true
                },
                Wanted {
                    key: other_resource,
                    row_only: true
                },
                Wanted {
                    key: other_search,
                    row_only: false
                },
                Wanted {
                    key: other_page,
                    row_only: false
                },
            ]
        );
        assert_eq!(a.scopes(), ["workspace-a", "workspace-b"]);
    }

    #[test]
    fn equivalent_watches_survive_either_window_leaving_but_not_both() {
        let watch = Request {
            source: "chat",
            resource: "watch",
            params: ("harness", "session"),
        };
        let demand = |a: bool, b: bool| {
            let mut union = Demand::<_, ()>::default();
            for window in [a, b] {
                if window {
                    union.want(watch.clone(), false);
                }
            }
            union
        };
        for (a, b) in [(true, true), (true, false), (false, true)] {
            assert_eq!(
                demand(a, b).requests(),
                [Wanted {
                    key: watch.clone(),
                    row_only: false
                }]
            );
        }
        assert!(demand(false, false).requests().is_empty());
    }
}
