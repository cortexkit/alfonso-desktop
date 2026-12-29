//! Which persona buttons a computer can answer for. Agent Coordination's
//! entry in the module catalog lists each operation it serves by name, and
//! declares [`AUTHORING`] once it also answers what the editor needs of
//! them: a Catalog persona read whole, a copy saved with changes, and
//! everything a new persona may list. A button is drawn only when all that
//! is behind it is listed, so an older build never shows one that could
//! only be refused.

use subc_client_rs::CatalogList;
use subc_protocol::manifest::ProviderRole;

use super::{Press, Subject, presses};
use crate::wire::{Op, is_prefrontal};

/// Agent Coordination's capability behind New, Edit and Fork.
const AUTHORING: &str = "persona-authoring/v2";
const RELEASE_CHANGES: &str = "persona-release-changes/v1";

/// Whether a release may be published from the app. It stays off until one
/// release has gone from this app to the Catalog and back as an install:
/// publishing is public and can't be undone, so the first try isn't left to
/// the person.
const PUBLISH_PROVEN: bool = false;

/// What the computer's Agent Coordination serves, as buttons need it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Offers {
    /// New, Edit and Fork: read, preview and save, and the status that says
    /// what became of a save whose answer was lost.
    author: bool,
    delete: bool,
    publish: bool,
}

impl Offers {
    /// Every button, for scenes and tests that draw them all.
    pub const ALL: Self = Self {
        author: true,
        delete: true,
        publish: true,
    };

    /// What a computer that serves every operation offers while publishing
    /// is held back.
    #[cfg(any(test, feature = "test-support"))]
    pub fn without_publish() -> Self {
        Self {
            publish: false,
            ..Self::ALL
        }
    }

    pub fn from_catalog(catalog: &CatalogList) -> Self {
        let served: Vec<&str> = catalog
            .modules
            .iter()
            .filter(|module| is_prefrontal(&module.module_id))
            .flat_map(|module| &module.roles)
            .filter_map(|role| match role {
                ProviderRole::ManagementSurface { operations, .. } => Some(operations),
                _ => None,
            })
            .flatten()
            .map(|operation| operation.name.as_str())
            .collect();
        let serves = |ops: &[Op]| ops.iter().all(|op| served.contains(&op.name()));
        let provides = |feature: &str| {
            catalog
                .modules
                .iter()
                .filter(|module| is_prefrontal(&module.module_id))
                .filter_map(|module| module.capabilities.as_ref())
                .any(|capabilities| capabilities.provides.iter().any(|one| one == feature))
        };
        Self {
            author: provides(AUTHORING)
                && serves(&[
                    Op::CorePersonaRead,
                    Op::CorePersonaPreview,
                    Op::CorePersonaSave,
                    Op::CorePersonaRequestStatus,
                ]),
            delete: serves(&[Op::CorePersonaDelete, Op::CorePersonaRequestStatus]),
            publish: PUBLISH_PROVEN
                && provides(RELEASE_CHANGES)
                && serves(&[Op::CorePersonaPublishPrepare]),
        }
    }

    pub fn allows(self, press: Press) -> bool {
        match press {
            Press::New | Press::Edit | Press::Fork => self.author,
            Press::Publish => self.publish,
            Press::Delete => self.delete,
        }
    }

    /// The buttons of `subject`'s card that the computer can answer for, in
    /// the card's order.
    pub fn presses(self, subject: Option<&Subject>) -> Vec<Press> {
        presses(subject)
            .iter()
            .copied()
            .filter(|&press| self.allows(press))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::wire::persona_authoring::SlotReference;

    const AUTHOR: [&str; 4] = [
        "persona.read",
        "persona.preview",
        "persona.save",
        "persona.request_status",
    ];

    fn catalog(module: &str, operations: &[&str]) -> CatalogList {
        let operations: Vec<Value> = operations
            .iter()
            .map(|name| json!({"name": name, "kind": "query"}))
            .collect();
        serde_json::from_value(json!({
            "op": "catalog.list", "generation": 1,
            "modules": [{"module_id": module, "control_ops": [],
                "capabilities": {
                    "provides": [AUTHORING], "requires": [], "must_never_reach": [],
                },
                "roles": [{
                "role": "management_surface", "operations": operations,
                "config_schema": {}, "observability": [], "identity_scope": [],
            }]}],
        }))
        .unwrap()
    }

    fn private() -> Subject {
        let digest = "a".repeat(64);
        Subject::Private {
            slot: SlotReference::parse(&format!("local:persona-reviewer@{digest}")).unwrap(),
            title: "Reviewer".into(),
        }
    }

    #[test]
    fn a_button_needs_every_operation_behind_it() {
        let all: Vec<&str> = AUTHOR
            .into_iter()
            .chain(["persona.delete", "persona.publish_prepare"])
            .collect();
        let offers = Offers::from_catalog(&catalog("prefrontal", &all));
        assert_eq!(offers.presses(None), [Press::New]);
        assert_eq!(
            offers.presses(Some(&private())),
            [Press::Edit, Press::Fork, Press::Delete],
            "Publish waits for a release proven end to end"
        );
        for missing in AUTHOR {
            let some: Vec<&str> = all.iter().copied().filter(|op| *op != missing).collect();
            let offers = Offers::from_catalog(&catalog("prefrontal", &some));
            assert_eq!(offers.presses(None), [], "without {missing}");
            assert_eq!(
                offers.allows(Press::Delete),
                missing != "persona.request_status"
            );
        }
        let offers = Offers::from_catalog(&catalog("prefrontal", &AUTHOR));
        assert!(!offers.allows(Press::Delete));
    }

    /// A build that serves the operations without what the editor needs of
    /// them offers no way into the editor, and still deletes.
    #[test]
    fn a_build_without_the_capability_offers_only_what_it_can_answer() {
        let mut catalog = catalog("prefrontal", &AUTHOR);
        catalog.modules[0]
            .capabilities
            .as_mut()
            .unwrap()
            .provides
            .clear();
        let offers = Offers::from_catalog(&catalog);
        for press in [Press::New, Press::Edit, Press::Fork] {
            assert!(!offers.allows(press), "{press:?}");
        }
    }

    #[test]
    fn another_module_or_an_older_build_offers_nothing() {
        for catalog in [
            catalog("example", &AUTHOR),
            catalog("prefrontal", &["persona.list"]),
        ] {
            assert_eq!(Offers::from_catalog(&catalog), Offers::default());
        }
        assert_eq!(Offers::default().presses(Some(&private())), []);
        assert_eq!(
            Offers::ALL.presses(Some(&private())),
            presses(Some(&private()))
        );
    }
}
