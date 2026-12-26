//! Names shown to the person, separate from the ids used on the wire and in logs.

/// A fleet module name as a literal, for messages built with `concat!`.
#[macro_export]
macro_rules! module_name {
    (PREFRONTAL) => {
        "Agent Coordination"
    };
    (BROCA) => {
        "Model Runner"
    };
    (THALAMUS) => {
        "Third-Party Harnesses"
    };
    (INSULA) => {
        "Usage Limits"
    };
    (CLAUSTRUM) => {
        "Credential Vault"
    };
    (CALLOSUM) => {
        "Connected Devices"
    };
    (ENTORHINAL) => {
        "Fonsos and Projects"
    };
    (ASTROCYTE) => {
        "Spending Tracker"
    };
    (BASAL) => {
        "Automations"
    };
    (OCCIPITAL) => {
        "Chat Views"
    };
    (COLLICULUS) => {
        "Voice and Media"
    };
    (ENGRAM) => {
        "Backup and Restore"
    };
    (PLEXUS) => {
        "Service Connections"
    };
    (CINGULATE) => {
        "Approvals"
    };
    (FUSIFORM) => {
        "Model Catalog"
    };
    (STRIATUM) => {
        "AI Model Routing"
    };
    (MAGIC_CONTEXT) => {
        "Context and Memory Manager"
    };
    (CEREBELLUM) => {
        "Browser and Computer Use"
    };
    (AFT) => {
        "Agent Foundational Toolkit"
    };
    (DAEMON) => {
        "CortexKit"
    };
}

macro_rules! fleet_names {
    ($($name:ident => $($id:literal)|+),+ $(,)?) => {
        $(pub const $name: &str = module_name!($name);)+

        /// A known fleet module's name. Other modules can supply their own name.
        pub fn plain(module_id: &str) -> Option<&'static str> {
            match module_id {
                $($($id)|+ => Some($name),)+
                _ => None,
            }
        }
    };
}

fleet_names! {
    PREFRONTAL => "prefrontal" | "prefrontal-core",
    BROCA => "broca",
    THALAMUS => "thalamus" | "thalamus-harness",
    INSULA => "insula",
    CLAUSTRUM => "claustrum",
    CALLOSUM => "callosum",
    ENTORHINAL => "entorhinal",
    ASTROCYTE => "astrocyte",
    BASAL => "basal",
    OCCIPITAL => "occipital",
    COLLICULUS => "colliculus",
    ENGRAM => "engram",
    PLEXUS => "plexus",
    CINGULATE => "cingulate",
    FUSIFORM => "fusiform",
    STRIATUM => "striatum",
    MAGIC_CONTEXT => "magic-context",
    AFT => "aft",
    CEREBELLUM => "cerebellum",
    // The service that runs the modules, by the name the log gives it. A
    // person knows it as CortexKit.
    DAEMON => "Subconscious",
}

/// A module's name where no name has been supplied by the catalog.
pub fn label(module_id: &str) -> &str {
    plain(module_id).unwrap_or(module_id)
}

/// Words made of a module's id, where nobody supplied a name and a person
/// reads it in a sentence: `hide-phones` becomes "Hide phones". The iPhone
/// and Android apps do the same.
pub fn made_of_id(module_id: &str) -> String {
    let words = module_id.replace(['-', '_'], " ");
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut letters = words.chars();
    letters.next().map_or_else(
        || module_id.to_owned(),
        |first| first.to_uppercase().chain(letters).collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::{label, made_of_id, plain};

    #[test]
    fn a_name_is_made_of_an_id_only_where_there_are_words_in_it() {
        for (id, name) in [
            ("hide-phones", "Hide phones"),
            ("my_own--filter", "My own filter"),
            ("translate", "Translate"),
            ("\u{e9}cole", "\u{c9}cole"),
            ("--", "--"),
            ("", ""),
        ] {
            assert_eq!(made_of_id(id), name);
        }
    }

    /// The log's name for the service that runs the modules never reaches a
    /// person, who knows it as CortexKit.
    #[test]
    fn the_service_that_runs_the_modules_is_cortexkit() {
        assert_eq!(label("Subconscious"), "CortexKit");
    }

    #[test]
    fn fleet_names_match_the_names_recorded_by_setup() {
        for (stream, id) in [
            (
                fixture!("ck-setup-stream-v1/full-install.jsonl"),
                "claustrum",
            ),
            (
                fixture!("ck-setup-stream-v1/dry-run.jsonl"),
                "magic-context",
            ),
        ] {
            let plan = stream
                .lines()
                .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
                .find(|event| event["type"] == "plan")
                .unwrap();
            let part = plan["parts"]
                .as_array()
                .unwrap()
                .iter()
                .find(|part| part["module_id"] == id)
                .unwrap();
            assert_eq!(label(id), part["name"].as_str().unwrap(), "{id}");
        }
    }

    #[test]
    fn aliases_share_a_name_and_extensions_keep_their_fallback() {
        assert_eq!(label("prefrontal-core"), "Agent Coordination");
        assert_eq!(label("prefrontal"), "Agent Coordination");
        assert_eq!(label("thalamus-harness"), "Third-Party Harnesses");
        assert_eq!(plain("other-extension"), None);
        assert_eq!(label("other-extension"), "other-extension");
    }
}
