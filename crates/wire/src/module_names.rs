//! Desktop still has static labels and sentences assembled with concat!.
//! Keep their English names in one place and check them against the names in
//! translated chat rows. Never use these display labels to route a request.

pub use alfonso_chat::module_names::made_of_id;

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
    (SYNAPSE) => {
        "Local AI Engine"
    };
    (AFT) => {
        "Agent Foundational Toolkit"
    };
    (CEREBELLUM) => {
        "Browser and Computer Use"
    };
    (DAEMON) => {
        "CortexKit"
    };
}

macro_rules! names {
    ($($name:ident => $($id:literal)|+),+ $(,)?) => {
        $(pub const $name: &str = module_name!($name);)+

        pub fn plain(id: &str) -> Option<&'static str> {
            match id {
                $($($id)|+ => Some($name),)+
                _ => None,
            }
        }

        #[cfg(test)]
        #[test]
        fn fixed_labels_match_the_english_chat_catalogue() {
            use sentences::Language::English;
            $($(assert_eq!(alfonso_chat::module_names::plain($id, English).as_deref(), Some($name), "{}", $id);)+)+
        }
    };
}

names! {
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
    MAGIC_CONTEXT => "magic-context" | "mc",
    SYNAPSE => "synapse",
    AFT => "aft",
    CEREBELLUM => "cerebellum",
    DAEMON => "Subconscious",
}

pub fn label(id: &str) -> &str {
    plain(id).unwrap_or(id)
}
