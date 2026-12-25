//! A literal projection of simple YAML fields, not a YAML decoder.

#[derive(Debug, Eq, PartialEq)]
pub struct Column<'a> {
    pub key: &'a str,
    pub value: &'a str,
    pub literal: bool,
}

/// A table is only possible if all nonblank source belongs to a named column.
pub fn yaml_columns(source: &str) -> Option<Vec<Column<'_>>> {
    let mut columns = Vec::<Column<'_>>::new();
    let mut value_start = 0;
    let mut at = 0;
    for line in source.split_inclusive('\n') {
        let start = at;
        at += line.len();
        let line = line.trim_end_matches(['\r', '\n']);
        if line.trim().is_empty() {
            continue;
        }
        if line.starts_with([' ', '\t']) {
            let column = columns.last_mut()?;
            if column.value.is_empty() {
                value_start = start;
            }
            column.value = &source[value_start..start + line.len()];
            column.literal = true;
        } else {
            let (key, value) = field(line)?;
            value_start = start + line.len() - value.len();
            columns.push(Column {
                key: unquote(key),
                value,
                // Show YAML structures and directives as written, without evaluating them.
                literal: value.starts_with(['[', '{', '|', '>', '&', '*', '!']),
            });
        }
    }
    for column in &mut columns {
        if !column.literal {
            column.value = unquote(column.value.trim_end());
        }
    }
    (!columns.is_empty()).then_some(columns)
}

fn field(line: &str) -> Option<(&str, &str)> {
    if line.starts_with(['#', '[', '{', '%'])
        || ["- ", "? ", ": "]
            .iter()
            .any(|prefix| line.starts_with(prefix))
    {
        return None;
    }
    for (colon, _) in line.match_indices(':') {
        let key = line[..colon].trim_end();
        let value = &line[colon + 1..];
        if key.is_empty() || value.starts_with(|c: char| !c.is_whitespace()) {
            continue;
        }
        if key.starts_with(['\'', '"']) && key == unquote(key) {
            continue;
        }
        return Some((key, value.trim_start()));
    }
    None
}

fn unquote(text: &str) -> &str {
    for quote in ['"', '\''] {
        if let Some(inner) = text.strip_prefix(quote).and_then(|s| s.strip_suffix(quote)) {
            return inner;
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_front_matter_yaml_keeps_order_and_shows_values_literally() {
        let source = "title: 'Élan: trip'\n'guide: url': https://example.com\ntags: [rain, sun]\nwaypoints:\n  - lake\n  - hill\nroute: \n  from: home\n\n  to: park\ncaption: |\n  Two lines\n  of text\nempty:\n";
        let columns = yaml_columns(source).unwrap();
        let shown: Vec<_> = columns
            .iter()
            .map(|c| (c.key, c.value, c.literal))
            .collect();
        assert_eq!(
            shown,
            [
                ("title", "Élan: trip", false),
                ("guide: url", "https://example.com", false),
                ("tags", "[rain, sun]", true),
                ("waypoints", "  - lake\n  - hill", true),
                ("route", "  from: home\n\n  to: park", true),
                ("caption", "|\n  Two lines\n  of text", true),
                ("empty", "", false),
            ]
        );
    }

    #[test]
    fn markdown_front_matter_yaml_with_unassigned_text_is_not_a_table() {
        for source in ["\n", "- key: value\n", "title: Trip\n# Notes\n", "  x: y\n"] {
            assert!(yaml_columns(source).is_none(), "{source:?}");
        }
    }
}
