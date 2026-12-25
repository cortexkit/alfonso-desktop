//! Several connections can share a name and the sign-in or key they use, as
//! those to one service for its issues and for its releases do. Where
//! Service Connections says what each is for, Sign-ins & keys lists them as
//! one row with an entry for each. Rules, history and tools stay with the
//! single connection.

use crate::wire::connections::Connection;

/// One row of the services that use a sign-in or key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row<'a> {
    pub name: &'a str,
    /// The connections it stands for, in Service Connections' order.
    pub connections: Vec<&'a Connection>,
}

impl Row<'_> {
    /// Whether it stands for several connections, each told by its purpose.
    pub fn shared(&self) -> bool {
        self.connections.len() > 1
    }
}

fn has_purpose(connection: &Connection) -> bool {
    connection
        .purpose
        .as_deref()
        .is_some_and(|purpose| !purpose.trim().is_empty())
}

/// The rows of `services`, each a connection with the name it is shown by.
/// Those of one name and one credential are one row, at the place of the
/// first, when every one of them has a purpose. Otherwise nothing would
/// tell them apart inside it, and each keeps a row of its own.
pub fn rows<'a>(services: impl IntoIterator<Item = (&'a str, &'a Connection)>) -> Vec<Row<'a>> {
    let services: Vec<_> = services.into_iter().collect();
    let alike = |(name, one): &(&str, &Connection), (other, next): &(&str, &Connection)| {
        name == other && one.credential == next.credential
    };
    let mut rows = Vec::new();
    for (at, service) in services.iter().enumerate() {
        let same: Vec<_> = services
            .iter()
            .enumerate()
            .filter(|(_, other)| alike(service, other))
            .collect();
        let connections = if !same.iter().all(|(_, (_, one))| has_purpose(one)) {
            vec![service.1]
        } else if same[0].0 == at {
            same.iter().map(|(_, (_, one))| *one).collect()
        } else {
            continue;
        };
        rows.push(Row {
            name: service.0,
            connections,
        });
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::connections::{Overview, decode_overview};

    fn recorded() -> Overview {
        decode_overview(fixture_bytes!(
            "connections-app-v1.19-pretag/overview-github-purposes.json"
        ))
        .unwrap()
    }

    fn listed(overview: &Overview) -> Vec<(&str, Vec<Option<&str>>)> {
        let named = overview
            .connections
            .iter()
            .map(|one| (one.name.as_deref().unwrap(), one));
        rows(named)
            .into_iter()
            .map(|row| {
                let purposes = row
                    .connections
                    .iter()
                    .map(|one| one.purpose.as_deref())
                    .collect();
                (row.name, purposes)
            })
            .collect()
    }

    #[test]
    fn five_connections_of_one_name_and_key_are_one_row_in_the_services_order() {
        assert_eq!(
            listed(&recorded()),
            [
                (
                    "GitHub",
                    vec![
                        Some("Issues"),
                        Some("Issue comments"),
                        Some("Pull request comments"),
                        Some("Pull requests"),
                        Some("Releases"),
                    ]
                ),
                ("GitHub Actions", vec![None]),
            ]
        );
    }

    #[test]
    fn one_without_a_purpose_leaves_each_its_own_row() {
        let mut overview = recorded();
        overview.connections[3].purpose = Some(" ".into());
        assert_eq!(listed(&overview).len(), 6);
    }

    #[test]
    fn connections_through_another_key_are_not_joined() {
        let mut overview = recorded();
        overview.connections[0].credential = Some("apikey:github:work".into());
        let rows: Vec<_> = listed(&overview)
            .into_iter()
            .map(|(name, purposes)| (name, purposes.len()))
            .collect();
        assert_eq!(rows, [("GitHub", 1), ("GitHub Actions", 1), ("GitHub", 4)]);
    }
}
