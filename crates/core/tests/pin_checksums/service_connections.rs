//! Service Connections recordings for plugin permissions, action history
//! and repository coverage. Each directory names its source in PROVENANCE.md.

use super::Pin;

pub(super) const PINS: &[Pin] = &[
    Pin {
        // A disconnected organization next to an unchosen repository, and one
        // that another CortexKit account holds.
        dir: "github-coverage-v1.3",
        manifests: &[(
            "SHA256SUMS",
            "a4494bb6c2d32603b808ff18a35c924446e590038afa6d0bb914acc912671f57",
        )],
        archived: &[],
    },
    Pin {
        // A less restrictive tool label needs approval.
        dir: "connections-app-v1.26",
        manifests: &[(
            "SHA256SUMS",
            "e273cee6890e3f9ba8630e2b7a94ad9dbc1fd8636558774909064de600ec44bd",
        )],
        archived: &[],
    },
    Pin {
        // The history of a connection with a card that ended without an
        // answer and one that was withdrawn. No manifest lists the README.
        dir: "person-action-rules-v1.13",
        manifests: &[(
            "SHA256SUMS",
            "0864bbc10bc7406f4a25903242a848f8c1199e179e0a5a810ca6a205ab5be3e6",
        )],
        archived: &[(
            "README.md",
            "759747aa82673c3a6b330a24fde1170759551860c093e967c31557f1a888b705",
        )],
    },
    Pin {
        // Each plugin's name in the list of who may use it. No manifest
        // lists the README and the source note.
        dir: "plugin-access-v1.14",
        manifests: &[(
            "SHA256SUMS",
            "c9211b9451d976def7a9519e0bfe538ba128ce43c40aa7cef888709f4d6d2c50",
        )],
        archived: &[
            (
                "README.md",
                "85561525addae08e3f345a9ad713b29d4a12323b3b44e21b3a40d2bbf41ca5fb",
            ),
            (
                "entorhinal/PROVENANCE.md",
                "2c46f042f4e9be6d419eceea0e82e8da41e270d7aaaf82942b53dfea80d908e0",
            ),
        ],
    },
    Pin {
        // A plugin's row that names the signed record its permission
        // comes from.
        dir: "shared-permissions-writing-v1.2",
        manifests: &[(
            "SHA256SUMS",
            "cf85a5fc0e9f3b29c80e6592062f6e265b7786d3cbe36d346848989409dd7b37",
        )],
        archived: &[],
    },
    Pin {
        // A GitHub repository that two projects have, and one that has
        // another name now.
        dir: "github-coverage-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "de303ac3f8fe5c6762df2f42625b9c7524462ad161be30c773a600a61a7be285",
        )],
        archived: &[],
    },
];
