//! Lucide marks for module rows. Keeping the SVG bodies in one asset keeps
//! the full catalog out of the Rust source the compiler has to parse.

use std::sync::OnceLock;

use rune::Icon;

const DATA: &[u8] = include_bytes!("../../assets/lucide/icons.tsv");
const GENERIC: &str = "box";

fn icons() -> &'static [Icon] {
    static ICONS: OnceLock<Vec<Icon>> = OnceLock::new();
    ICONS.get_or_init(|| {
        // The generator sorts the names and normalizes every view box to 24
        // points. SVG bodies stay borrowed from the asset until Rune draws one.
        std::str::from_utf8(DATA)
            .expect("generated Lucide asset is UTF-8")
            .lines()
            .map(|line| {
                let (name, body) = line.split_once('\t').expect("generated Lucide record");
                Icon {
                    name,
                    view: 24.,
                    body,
                }
            })
            .collect()
    })
}

fn find(name: &str) -> Option<&'static Icon> {
    let icons = icons();
    let index = icons.binary_search_by(|icon| icon.name.cmp(name)).ok()?;
    Some(&icons[index])
}

/// A catalog name can be absent, or be newer than the bundled Lucide release.
pub(crate) fn module_icon(name: Option<&str>) -> &'static Icon {
    name.and_then(find)
        .unwrap_or_else(|| find(GENERIC).expect("Lucide includes the generic module icon"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_icons_include_the_full_sorted_set_and_fall_back_to_box() {
        let all = icons();
        assert!(all.len() >= 1600);
        assert!(all.windows(2).all(|pair| pair[0].name < pair[1].name));
        for name in ["file-text", "monitor-smartphone", "scan-eye"] {
            let icon = module_icon(Some(name));
            assert_eq!(icon.name, name);
            assert!(icon.body.starts_with("<g ") && icon.body.ends_with("</g>"));
        }
        assert_eq!(module_icon(None).name, "box");
        assert_eq!(module_icon(Some("not-a-lucide-icon")).name, "box");
    }
}
