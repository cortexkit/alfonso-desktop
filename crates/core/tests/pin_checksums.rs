use std::{fs, path::Path};

use sha2::{Digest, Sha256};

#[path = "pin_checksums/approvals_and_vault.rs"]
mod approvals_and_vault;

#[path = "pin_checksums/chat.rs"]
mod chat;

/// The newest sets of Service Connections.
#[path = "pin_checksums/service_connections.rs"]
mod service_connections;

#[path = "pin_checksums/device_removal.rs"]
mod device_removal;

type FileDigest = (&'static str, &'static str);

struct Pin {
    dir: &'static str,
    manifests: &'static [FileDigest],
    archived: &'static [FileDigest],
}

const DRAIN_WAIT: Pin = Pin {
    dir: "drain-wait-v1",
    manifests: &[(
        "SHA256SUMS",
        "83aaa2c5dcf643ba239869c88905764e9182f0604f27dcf04bc047c2a27f6625",
    )],
    archived: &[],
};

const DAMAGED_ASTROCYTE: Pin = Pin {
    dir: "store-damaged-astrocyte-v1.1",
    manifests: &[(
        "SHA256SUMS",
        "f6df5fe06c29d44916cf18e1e0ab0f150373d46acbdc791a6706e887b0632853",
    )],
    archived: &[],
};

const PINS: &[Pin] = &[
    Pin {
        dir: "media-prepare-v1",
        manifests: &[],
        archived: &[(
            "prepare.json",
            "c28877d83cf3838b3c03e529640ed053ac0c44241d0ef5ba2362b5b98a9b8481",
        )],
    },
    DAMAGED_ASTROCYTE,
    Pin {
        dir: "restore-review-v1-pretag2",
        manifests: &[(
            "SHA256SUMS",
            "6e372a3d383e45eb4d5078dd0588dc5af782c6769be1ff96c18a0e0328a84019",
        )],
        archived: &[],
    },
    Pin {
        dir: "restore-receipts-v1-pretag",
        manifests: &[(
            "SHA256SUMS",
            "6658d865d7ab8321edfeea407aaa47b775b3e0780ebd21284b75b4ed7e05e9cd",
        )],
        archived: &[],
    },
    Pin {
        dir: "restore-rows-v1-pretag",
        manifests: &[(
            "SHA256SUMS",
            "04634e2979f0caa992df984bb1f6c5fd22a1b96e9220d038f96d574619a60830",
        )],
        archived: &[(
            "README.md",
            "c76ba04e3ab4293666e1c2cf8dc64afeb5698b41d340d3aa23a563932355c8c6",
        )],
    },
    Pin {
        dir: "permissions-catalog-state-v1",
        manifests: &[(
            "SHA256SUMS",
            "636ede4fa6ea06a61f863f222df9f8e631df69e5e47d4877d4d3aefef9e0230f",
        )],
        archived: &[],
    },
    Pin {
        dir: "plexus-0.1.23-pretag",
        manifests: &[(
            "SHA256SUMS",
            "c47e337f4dc83509fb29f5b4e32a9c7bd61f763ed9c7f3fe27a339836cd031ff",
        )],
        archived: &[],
    },
    Pin {
        dir: "fleet-record-status-v1.3",
        manifests: &[(
            "SHA256SUMS",
            "5e0a3e03e44e6914276604f3390b890bf03cd932bef45812cf6e5e12b545ad23",
        )],
        archived: &[],
    },
    Pin {
        dir: "own-app-key-v1",
        manifests: &[(
            "SHA256SUMS",
            "f2221d45519796a831433ca0dc08a1597caaf8ae06390578b490fc1642c73a50",
        )],
        archived: &[],
    },
    Pin {
        dir: "permission-request-v1",
        manifests: &[(
            "SHA256SUMS",
            "73480b150e23183e66fd706bb40890e88cfa5975c8fe81eb556a9c2898a09e27",
        )],
        archived: &[(
            "README.md",
            "e8ae71223a9cdcbc97e6fe5a55ad5bb677ddf1145d66a3dbef33bd8f468ab5c8",
        )],
    },
    Pin {
        dir: "approver-list-v1",
        manifests: &[(
            "SHA256SUMS",
            "66889f88813df22df29cfabc9b9c4f21cf06e3ef08b15e329cb60860903e1658",
        )],
        archived: &[],
    },
    Pin {
        dir: "secret-edit-v1",
        manifests: &[(
            "SHA256SUMS",
            "a9c5016d7b21ee08a38772b803baf88fff16ddb48a91bec01d1d27620b778042",
        )],
        archived: &[],
    },
    Pin {
        dir: "file-pages-v1-pretag",
        manifests: &[
            (
                "SHA256SUMS",
                "ff88b21843fe18eb5b481d7fb2ccb3eaf2edd7efbf23cd0a1dbf8eb4f0a0affa",
            ),
            (
                "v0.83.0/SHA256SUMS",
                "f840dde7528cc0ac4e47faeddd506c84bcd04f681ab4ee5003fa94b1677a71c4",
            ),
        ],
        archived: &[],
    },
    Pin {
        dir: "key-replace-kept-v1",
        manifests: &[(
            "SHA256SUMS",
            "195686a3f53c0efc1d8f941a4e85524790ba7ade0361da9192a3108c4acaa1df",
        )],
        archived: &[],
    },
    Pin {
        dir: "status-joining-refused-v1",
        manifests: &[(
            "SHA256SUMS",
            "970eda01b5ce58a5f584e7696ceca069c47c02da5a6edbaecf0081588a37779e",
        )],
        archived: &[(
            "README.md",
            "a32a1cce2be145479592734caf37e0373dded01ac2547a3c423fb314188de9ea",
        )],
    },
    Pin {
        dir: "flows-causes-v1-pretag4",
        manifests: &[(
            "SHA256SUMS",
            "b342ec9c2021cddebcbcf552afe8a2cf802e03940d6cf48b098df7b99cbae82b",
        )],
        archived: &[(
            "README.md",
            "20952ab48e4fbd1eca7b1f4c757ef16e0ff38c7a362b9f80eaf07b14f469c141",
        )],
    },
    Pin {
        dir: "config-plan-programs-v1-pretag",
        manifests: &[(
            "SHA256SUMS",
            "4838b51c7bae26a9620c8c4e2e65c9225a8323c21253aa1fe31674cb0c490f7b",
        )],
        archived: &[
            (
                "RECORDING.md",
                "8e18d9b521ddd06fcef2fcb82260648e0826de48018f00ec0f0f8716fdde7632",
            ),
            (
                "settings-card-not-sent.json",
                "df6bde551144ad22d944d0085ce8856af87a51b5046b22609bfd1b28b5e8365f",
            ),
        ],
    },
    Pin {
        dir: "device-host-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "a50bb14a3ef9597cbfed22cd8ed1d753c4a33699d7596143f750760212a977e6",
        )],
        archived: &[(
            "README.md",
            "5eb52ae4c743273275a5a3c31b5e3e19a69f088cffeecee3b78a234ef37f557b",
        )],
    },
    Pin {
        dir: "identity-read-v1",
        manifests: &[(
            "SHA256SUMS",
            "50ee9e957861feb66c7c16d2ffd3e9da08e63261a923cfde0fc6b86384724b41",
        )],
        archived: &[],
    },
    Pin {
        dir: "account-read-v1",
        manifests: &[(
            "SHA256SUMS",
            "88f2904421f66e438aa2c5f78309c92bd11b4ddabadecd564df04dd5a5fd5f16",
        )],
        archived: &[(
            "README.md",
            "5ab6b16c55332daaa3326fa258eb551ac04857f23ca7515ca4896eead2509f44",
        )],
    },
    Pin {
        dir: "login-email-json-v1",
        manifests: &[(
            "SHA256SUMS",
            "79d24ac7412b36aedf6d940b107c464d3791154c9bd0dc0876e9672d893316f8",
        )],
        archived: &[],
    },
    Pin {
        dir: "paid-extras-v1",
        manifests: &[(
            "SHA256SUMS",
            "19bc3bf3f78f28bb5d4e58e93784bf9ff923a517720a8719f5e6f9adfe0ff9f0",
        )],
        archived: &[],
    },
    Pin {
        dir: "shared-credit-history-v1",
        manifests: &[(
            "SHA256SUMS",
            "10c0270eb0796c10c04c0f974449d94bb106b1d72dfb6e829b0ef300f0aabbc9",
        )],
        archived: &[],
    },
    Pin {
        dir: "plans-table-v1",
        manifests: &[(
            "SHA256SUMS",
            "13e15e13acc71c8a8d0c16dddfa5450d13e4966bf6c2e1cbcadf5c88fb622f17",
        )],
        archived: &[],
    },
    Pin {
        dir: "host-refusal-hint-vectors-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "90ad010ef23bcce1097dab8d5ea66bd2ee07be18a8d855ce1594631d25a30935",
        )],
        archived: &[],
    },
    Pin {
        dir: "first-download-v1-pretag",
        manifests: &[(
            "SHA256SUMS",
            "579d0b973e19240040ca4c8252afc5eda810ba8c2581e73e4e2bb90e648e0044",
        )],
        archived: &[],
    },
    Pin {
        dir: "restore-status-v1",
        manifests: &[(
            "SHA256SUMS",
            "583e8ff4ddc5b70549453abb41dccd772c9828e83387d6d3368638f27e649437",
        )],
        archived: &[(
            "README.md",
            "4d1c482dd17c506c3c2658d848e773dfb0f0101631ab698ed973797e4bd8fa02",
        )],
    },
    Pin {
        dir: "restore-run-v1-preview",
        manifests: &[(
            "SHA256SUMS",
            "524ac2ef2b21199bf36fb7aa3c74d93b2f6773f87dfa6ffbc3937ff6fb013a18",
        )],
        archived: &[(
            "README.md",
            "c386df075164cb192fd788a697724184523151c3826d3ebf3ac1b8aa22b31b50",
        )],
    },
    Pin {
        dir: "budget-screen-v1",
        manifests: &[(
            "SHA256SUMS",
            "8a3555eb3500cb9c76bb90857b195a3f77ca905b8841a9c2925a98a46b87d8c1",
        )],
        archived: &[(
            "README.md",
            "1358daf7f32223947af3bfdfa56697dd561092aa7c306f04c1975f450285d31e",
        )],
    },
    Pin {
        dir: "quota-wire-v6",
        manifests: &[(
            "SHA256SUMS",
            "e090d7b67e84971d4c7899d0699b703f0dc0944b7acc5823c6e76e72d8fe04d2",
        )],
        archived: &[],
    },
    Pin {
        dir: "quota-wire-v7",
        manifests: &[(
            "SHA256SUMS",
            "5c8d542388da35db369c934b96e7eb6b05bb20a63cdbabc61d0ba80f4cba6374",
        )],
        archived: &[],
    },
    Pin {
        dir: "analytics-origin-v1-pretag",
        manifests: &[(
            "SHA256SUMS",
            "0b85e4fd9f817f871f3c0a53424830bd2c5bb9622eb37087e7323504b2e7aad4",
        )],
        archived: &[(
            "README.md",
            "f99be0158ed9e754a810b08bd3676545dc92eda81162ccd9a9220eb0ce55db8a",
        )],
    },
    Pin {
        dir: "first-recorded-v1",
        manifests: &[(
            "SHA256SUMS",
            "e0d64ab38ed9872d4836eda897fecc0abc7ad7850b3dc8aefe5f736253297441",
        )],
        archived: &[(
            "README.md",
            "d36eb2dbdf72641373f1c3f9f04a649b32c6063b9a4eea9b61db577f2830fb3e",
        )],
    },
    Pin {
        dir: "agent-persona-v1-0.1.1",
        manifests: &[(
            "SHA256SUMS",
            "5bacfad1523913702e4133c671e93b4a31470f00cc4ef553d24fc9b20993ec56",
        )],
        archived: &[(
            "README.md",
            "6278a3ee39d57612ada3a0badbe56d77f6ad55542e59074e64ba6e315bf92bc2",
        )],
    },
    Pin {
        dir: "thalamus-harness-install-v1.6",
        manifests: &[(
            "SHA256SUMS",
            "f9d46951333bc156f2e1dad82ac4f510b3354a267c190c6034fa08d0c56d9681",
        )],
        archived: &[(
            "README.md",
            "fb533660c33dd7025b74cb4f368a1d3083b35dacc4698dc50eceb7f555ee27df",
        )],
    },
    Pin {
        dir: "thalamus-harness-status-computer-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "5df723ab7f90658c52b7164c7f5856fd999014b3deefcc6a3be0466e2da3267d",
        )],
        archived: &[],
    },
    Pin {
        dir: "thalamus-harness-switched-off-v1",
        manifests: &[(
            "SHA256SUMS",
            "294ecadbd6e1c403c346d3068c0e0ce25e24d93354868700e5bef98fcdd61598",
        )],
        archived: &[(
            "README.md",
            "5424f0f64f116e88ded12416971c77dab7b92f4e784db2736d570c4839a8885d",
        )],
    },
    Pin {
        dir: "flows-phone-v1-instance-titles",
        manifests: &[(
            "SHA256SUMS",
            "d65c772600caee331f70ed99fa4449db1117b8498bf09586ade043db9828dcfe",
        )],
        archived: &[(
            "README.md",
            "85af43c3258dc8afe04965d6565e9e4aad5a67451aca68355fd4e7a56c608e06",
        )],
    },
    Pin {
        dir: "flows-replacement-v1-pretag",
        manifests: &[(
            "SHA256SUMS",
            "3aeb80700c39ec98d8a8ee1c51059d33a4fc15a30c24953a2626a1a2617fdac0",
        )],
        archived: &[],
    },
    Pin {
        dir: "flows-phone-v1.14-moved",
        manifests: &[(
            "SHA256SUMS",
            "f2587419bc798f6b5b1a0518d157146d1188f06caab6ebda65d762f46ef861ad",
        )],
        archived: &[(
            "README.md",
            "08835c7b209cc85d7d60bc139c1799f5442cd3ee7545230352c30878ebde3447",
        )],
    },
    Pin {
        dir: "flow-decision-phone-v1.6",
        manifests: &[(
            "SHA256SUMS",
            "09931902ed473f99326acbe416b6863dc3ce138fe75ec1515401b0502635662c",
        )],
        archived: &[],
    },
    Pin {
        dir: "restore-resume-v1-pretag",
        manifests: &[(
            "SHA256SUMS",
            "558379e374a23982d572abddbc999325607eadd4f55f0bdeefd0da33043c07ed",
        )],
        archived: &[],
    },
    Pin {
        dir: "basal-flow-install-cards-v1.14",
        manifests: &[(
            "SHA256SUMS",
            "3a6756ecea866eb8f313633901d809c20c9b2b07596751f67dc486827d26aba5",
        )],
        archived: &[(
            "README.md",
            "af762a52c478da68fa6146e47fc525236cebcffacbb6af274bed1e04a614db62",
        )],
    },
    Pin {
        dir: "flow-decision-phone-v1.5",
        manifests: &[(
            "SHA256SUMS",
            "a32feb6ecd4e5d7b4129e2324e43770ab37ee444037df999e86b813dd58aeda2",
        )],
        archived: &[],
    },
    Pin {
        dir: "basal-flow-install-cards-v1.13",
        manifests: &[(
            "SHA256SUMS",
            "01ea84ef94e6f9f94baa46f724eef954b872e850643f83f0f2a874903bf244ec",
        )],
        archived: &[(
            "README.md",
            "b2b3f85fd7528ae5c22382aa9df8af4da2e0457480141f50a7fac556ef97afbc",
        )],
    },
    Pin {
        dir: "phone-commands-v4",
        manifests: &[(
            "SHA256SUMS",
            "8f42d95436d6ec2c5277bc84a2377e8ea276c99ecadf06e4a550a6c12a610e12",
        )],
        archived: &[(
            "README.md",
            "01edde82ef33837f69380aac32f32884325f41d70e592e4927d2a44ccbe43d55",
        )],
    },
    Pin {
        dir: "ck-machine-v1",
        manifests: &[(
            "SHA256SUMS",
            "ee3931738ef60946f1543829d746c93ed4a90e3a5322d6f720360fdf5e7be3bd",
        )],
        archived: &[(
            "README.md",
            "db7cf756865f5d07811fcdbe072276ae6a61e7183965b330e5dd3275f90046e5",
        )],
    },
    Pin {
        dir: "machine-copy-v1",
        manifests: &[(
            "SHA256SUMS",
            "196941c8b809825ab388464d0f5830d5d73ffa00f7c83009e83ea91601a49f67",
        )],
        archived: &[(
            "README.md",
            "86408164a85f5e3b30c55431a70b544d794a43304af30209dfff62b3f578354c",
        )],
    },
    Pin {
        // What `ck stack` prints: how CortexKit stands, a start, and what a setup
        // left undone.
        dir: "ck-stack-v1",
        manifests: &[(
            "SHA256SUMS",
            "324033902fc8e6e4f4001d13fb6a08935f6a7ca43078317a862c92cf2b7bd689",
        )],
        archived: &[(
            "README.md",
            "4f9a387a5f72e034e4a6fd4cca53eb10e7689eaa087e8131651c74aadb734a43",
        )],
    },
    Pin {
        // Approvals' ordinary cards, with the labels that name what they cover.
        dir: "phone-ordinary-cards-v1.4",
        manifests: &[(
            "SHA256SUMS",
            "89b90cf0fb6d70c5c3272906638068491d5e0829275b39d8634f345c187dc9ad",
        )],
        archived: &[],
    },
    Pin {
        // Approvals' cards about files and commands of a paired Windows computer.
        dir: "windows-paths-v1.2",
        manifests: &[(
            "SHA256SUMS",
            "8fd1cc0ee93010d351bac3b515ab11a778283fa73ab1acfef3a0782b0d68aa65",
        )],
        archived: &[],
    },
    Pin {
        // The daemon's (Subconscious) sample of `config.fleet_renew`, copied on
        // 25 December 2026 before its tag, with a README of this app's own.
        dir: "fleet-renew-v1-pretag",
        manifests: &[(
            "SHA256SUMS",
            "eda9051f12fd198d8d3a9f921a3f3854c4bbaa008b4386c72684968f873f2c29",
        )],
        archived: &[],
    },
    Pin {
        dir: "fleet-setting-list-v1",
        manifests: &[(
            "SHA256SUMS",
            "bb532f1619f6657c0ec78445d059fb304dd0c856f540d499b45b59b18d15d289",
        )],
        archived: &[],
    },
    Pin {
        dir: "fleet-computers-v1",
        manifests: &[(
            "SHA256SUMS",
            "e1b76ba31240a5d552b25cd4a89c419f2a00a6c394515c0872ab3e377cf52e4b",
        )],
        archived: &[],
    },
    Pin {
        // Automations' samples, with pausing, resuming and removing one.
        dir: "flows-phone-v1.13",
        manifests: &[(
            "SHA256SUMS",
            "b61f800323460440c0f893dce6705ea7b5444d468ec6b41f8fadedb23782ab36",
        )],
        archived: &[(
            "README.md",
            "2a4c7fda6d0a1068dd124cf993acab01b3eff2e6d4fc7230757f368c043aa31f",
        )],
    },
    Pin {
        // Agent Coordination's question attachments that give a picture's size.
        dir: "ask-attachments-v1-picture-size",
        manifests: &[(
            "SHA256SUMS",
            "577ed90d11b1177db96109dbce24fde734a88b6aba115cb7be711fc1d1edf460",
        )],
        archived: &[(
            "README.md",
            "6c5c1717df8f0bc3beb54dd07f51142f343633767c3291667d551f0c7fdd311f",
        )],
    },
    Pin {
        // The signed list of signing keys that CortexKit published first.
        dir: "cortexkit-keys-1",
        manifests: &[(
            "SHA256SUMS",
            "04502983e30a8ff980998221587f08e77e283726d132900b66259fc20e7153cd",
        )],
        archived: &[],
    },
    Pin {
        // Subconscious's samples of handing out CortexKit's signed list of
        // signing keys (`trust.keys_get`).
        dir: "trust-keys-get-v1",
        manifests: &[(
            "SHA256SUMS",
            "915b23a9bd4bfa15125a722b54ed2278c877110b772eea3272d07b30aaff2f6b",
        )],
        archived: &[(
            "README.md",
            "0c7d4b5df4f5a571015a16972aa003d2f59c2d7291e0f394af4040421e70cdeb",
        )],
    },
    Pin {
        // Chat Views (occipital), tag phone-chat-take-back-v2: a waiting message,
        // a repeated withdrawal, a late send and four reasons it was not withdrawn.
        dir: "phone-chat-take-back-v2",
        manifests: &[(
            "SHA256SUMS",
            "51ea1176d5c12715aa030d6ef03388e944fc0f6f6eaed97a5f4cfcb6460566bb",
        )],
        archived: &[(
            "README.md",
            "d44bd7c49c8d3d77ee0efdbc241a93257eb1e7520b53386a76682c1777f452dd",
        )],
    },
    Pin {
        dir: "core-stop-session-v1",
        manifests: &[(
            "SHA256SUMS",
            "6432ae5f5becf9824fc86fe323ff0dcfb123d4596538c2d1d23eee3c80495973",
        )],
        archived: &[(
            "README.md",
            "46f1550c2e1b4d71fb034eaccae1dc92546aed60f47496cafced924896f55188",
        )],
    },
    Pin {
        dir: "core-stop-session-v1-0.1.2",
        manifests: &[(
            "SHA256SUMS",
            "7f4107a6d8baff920d5f570f7f4e323adbd6bec75e0227cb074e5d2e76cecf86",
        )],
        archived: &[],
    },
    Pin {
        dir: "phone-stop-all-count-v2",
        manifests: &[(
            "SHA256SUMS",
            "6533cf0eb54032c06352f055a57ee7cd060c33f749517f25275c01a5eafe15ab",
        )],
        archived: &[(
            "README.md",
            "9d2db0e812ccb3f32a06e7ed4c70b9f9afd0484c7aba01bbbaf69f98bedab2ef",
        )],
    },
    Pin {
        // Chat Views' (occipital) recordings of an upload whose project
        // folder is gone, copied on 26 December 2026 from its test
        // vectors at 4314b482, before their tag.
        dir: "phone-uploads-folder-gone-v1",
        manifests: &[(
            "SHA256SUMS",
            "1828bc324f3b2daff6ba3662a3bf796d2a420a5fb7197d70cab98b3b00321bec",
        )],
        archived: &[(
            "README.md",
            "c726a01375a0eb6930d5851dc4e76c4949b7c6a5229eaf22a5c4e4c6a76c3afe",
        )],
    },
    Pin {
        dir: "thalamus-choose-folder-v1",
        manifests: &[(
            "SHA256SUMS",
            "201e714776754435fa26534b842fa3eb7d22240ec7faf937de462c1274dd5b44",
        )],
        archived: &[(
            "README.md",
            "318d93387d137994a8df24c5207275e54a3d8b713afd1d149b9023c0df87cbdc",
        )],
    },
    Pin {
        // Model Runner's (broca) recordings of a message whose model can't be
        // used, copied on 26 December 2026 before their tag. The manifest
        // covers the README too.
        dir: "broca-model-refused-v1-pretag",
        manifests: &[(
            "SHA256SUMS",
            "a8a5be6dec7a366df5fcfc9c1d93f67249d6ea54e8f48eaf492ef4b88fa80d77",
        )],
        archived: &[],
    },
    Pin {
        // Service Connections 0.1.7: the tool rule and the row it produces.
        dir: "rules-prepare-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "07a5f3d4fb8e8cde3a41cad05ddc29ad4b61f77e83c05afd371a47491fca7d3d",
        )],
        archived: &[],
    },
    Pin {
        // Service Connections' (plexus) samples of an "Always allow" that is
        // signed once for all computers, copied on 25 December 2026 before
        // their tag. The manifest covers the README too.
        dir: "rules-prepare-v1.1-pretag",
        manifests: &[(
            "SHA256SUMS",
            "dabedd01861a924da1957f779d0d05797f1ae681d7f6d2db38594fcc37e47db7",
        )],
        archived: &[],
    },
    Pin {
        // Automations' (basal) tag catalog-flow-template-text-v1, at fa9acf0e:
        // what an update changes in an automation's template, in its own words.
        dir: "catalog-flow-template-text-v1",
        manifests: &[(
            "SHA256SUMS",
            "91ba554dfa88759655acb4b155f4a741214ddb6aa25cc68e87575eb410ef15ae",
        )],
        archived: &[],
    },
    Pin {
        // From Agents and Projects (entorhinal), 1 January 2027, not tagged
        // yet: whole reviews that carry those words.
        dir: "catalog-review-template-v1-pretag",
        manifests: &[(
            "SHA256SUMS",
            "8bbb050fad5edcf4ccfdd9c48f02e5b74c25633ab192bc0f5110520f9640cd3f",
        )],
        archived: &[],
    },
    Pin {
        // Automations' (basal) tag catalog-flow-growth-text-v1, at 403b0960.
        dir: "catalog-flow-growth-text-v1",
        manifests: &[(
            "SHA256SUMS",
            "e6f525375f85955b773db974b32db7a825d50ef58a8356d9d12d2c204d4a6a85",
        )],
        archived: &[],
    },
    Pin {
        // Connected Devices' (callosum) tag of the same name: registering that
        // key on this computer and on a paired one. The manifest covers the
        // README too.
        dir: "tap-key-vectors-v1.0",
        manifests: &[(
            "SHA256SUMS",
            "6b1db2094f6cb656afc5df09187a3bb8b156dcb4641457cb8139bfed9550db7d",
        )],
        archived: &[],
    },
    Pin {
        // Approvals' (cingulate) tag of the same name: everyday cards under
        // the setting "Verify it's you for approvals". The manifest covers
        // the README too.
        dir: "card-check-setting-v1.2",
        manifests: &[(
            "SHA256SUMS",
            "007765d8e6b74274914c1d20ed12c07242fe7355b146a8e6b8cc90b27b1f7d86",
        )],
        archived: &[],
    },
    Pin {
        // Approvals' (cingulate) tag answer-history-v1.1: the history of
        // answers. The manifest covers the README too.
        dir: "answer-history-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "ab32f9756ee155d16137060d19f6ed39f4b0b13542c023e56cecf3c99a6128d3",
        )],
        archived: &[],
    },
    Pin {
        // Agent Coordination's file reader, tag operator-file-read-vectors-v1.1.
        dir: "operator-file-read-v1",
        manifests: &[(
            "SHA256SUMS",
            "7ed9c960c98c02586d11212a60306eea83caab6250c466cd66d9aac82d374944",
        )],
        archived: &[],
    },
    Pin {
        // Subconscious's samples of what `ck hub join --stream` prints. The
        // manifest covers the README too.
        dir: "ck-hub-join-stream-v1",
        manifests: &[(
            "SHA256SUMS",
            "e9a1ec76dc9b6f8c9944e43bee3484bc9fd4b49ba28cd64a6367b4a9e7179dab",
        )],
        archived: &[],
    },
    Pin {
        dir: "github-bot-state-v1",
        manifests: &[(
            "SHA256SUMS",
            "905b518912c7d7a728cb302e1fc1df6051a3f63c1dff6f051eeb7a9a94543266",
        )],
        archived: &[],
    },
    Pin {
        // Service Connections': whether a project's Fonsos hear about its
        // GitHub repository.
        dir: "github-coverage-v1",
        manifests: &[(
            "SHA256SUMS",
            "d109732a565227fdf83c9b7e6b5b6f44e5df6a761b112b01a3be60e0ed9ec58c",
        )],
        archived: &[],
    },
    Pin {
        // Handed over before its tag: what the account's program prints while
        // it connects GitHub. The manifest covers the README too.
        dir: "relay-connect-json-v1",
        manifests: &[(
            "SHA256SUMS",
            "d99d943c629a0a5b947631a1feb40849038789fc1b7faca7c165cf8703665986",
        )],
        archived: &[],
    },
    Pin {
        // Automations (basal), tag flows-overview-watch-v2: the list sent as the rows
        // that changed, and removed automations alone.
        dir: "flows-overview-watch-v2",
        manifests: &[(
            "SHA256SUMS",
            "649e31b8fce4bfb282ef31b68331768a8432946afdb34e988c67f696574fc338",
        )],
        archived: &[(
            "README.md",
            "3913a885029282ef4bb4a298db648f17584621b8a86cd26c7f2c239ab425f45a",
        )],
    },
    Pin {
        // Settings cards that say in words what changes. The manifest
        // covers the README too.
        dir: "config-plan-texts-v1",
        manifests: &[(
            "SHA256SUMS",
            "852f2c0b66622fe06ce43fcbc9a98fec6c93571b4360ca9ed1e8d9cae8ad8558",
        )],
        archived: &[],
    },
    Pin {
        // Agent Coordination's reviews, tag reviews-vectors-v1.7: the person's
        // own reviews, with the refusals of a round while its
        // Fonso moves and after.
        dir: "reviews-v1",
        manifests: &[(
            "SHA256SUMS",
            "60fc2b72389f9c93f43cdeff1efd278fbc32c1b473c14fe81b75894d8f9aa6dd",
        )],
        archived: &[(
            "README.md",
            "5909ba137f3ec277a1fe755d3ad200350cc948d835dea6cc225713c48c707f3e",
        )],
    },
    Pin {
        // Handed over before its tag: Magic Context's answers to the app's
        // reads, with a workspace's memories.
        dir: "mc-app-read-samples-v41",
        manifests: &[(
            "SHA256SUMS",
            "8f56d68e4c67d8528c215ff62fd1a69331878e485e25f7ee75ce7bdf5865bbc3",
        )],
        archived: &[],
    },
    Pin {
        // Agent Coordination's (Prefrontal) replies with the computer that a
        // room post was written on.
        dir: "desktop-operator-vectors-v1.17",
        manifests: &[(
            "SHA256SUMS",
            "3de453223348329ec8dcfc143850f6999797a2f6002724d7831dbe1637086863",
        )],
        archived: &[(
            "README.md",
            "d6956eac4d6820bb0082bd184418fdcfd36d9d1fe5f9f23796e1fb6c523450e9",
        )],
    },
    Pin {
        dir: "fleet-status-v1-0.1.1",
        manifests: &[(
            "SHA256SUMS",
            "9fef9671f31bc1ae60e0ae63424ae7e57f7da32b1a961b2f092b54e9d2f7d534",
        )],
        archived: &[(
            "README.md",
            "0c29ad3940f9c1c02b1c9a2d2a24b88b443b847928264d88f7d19a8d317b9026",
        )],
    },
    Pin {
        dir: "quick-sessions-v1-0.1.3",
        manifests: &[(
            "SHA256SUMS",
            "a17a42e5827520da2b62a729d7df93f4c890d6eb4eed84a0b91241142cdcb3c7",
        )],
        archived: &[(
            "README.md",
            "83745214000d52a42f6607bc247443b57b8d95b84bafe965b9abba95294f0098",
        )],
    },
    Pin {
        // Agent Coordination, tag chat-commands-v1.
        dir: "chat-commands-v1",
        manifests: &[(
            "SHA256SUMS",
            "54bff0c69e523d1d18ccbcc4634366eaf332be9d929ed4ac65f4d2f597a0c215",
        )],
        archived: &[(
            "README.md",
            "1f65ea58a6d87090226057bca8b293ec57fe7f95212abe427fa4cbdb5e9c41ea",
        )],
    },
    Pin {
        // Agent Coordination, tag permission-words-v1.
        dir: "prefrontal-permission-words-v1",
        manifests: &[(
            "SHA256SUMS",
            "e1200a55a30bbd415fdfd916a26524bc6aa7091da609e6f80a397ea92d29f205",
        )],
        archived: &[(
            "README.md",
            "3b3ce31599db9a849e389cfea76f8ceb8cdf65e465fe003a3a92339edf6737b6",
        )],
    },
    Pin {
        dir: "work-row-v1.2",
        manifests: &[(
            "SHA256SUMS",
            "2bab51f92752d180fce35d4fcbaef31ee6e1c8e217e3554eae52043f80340931",
        )],
        archived: &[],
    },
    Pin {
        // Prefrontal's Agent Coordination, tag notice-words-v1.1.
        dir: "notice-words-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "bc6aed68548e7de4c302a6afd6be181475761dbba0ff9a070991c65921620b56",
        )],
        archived: &[(
            "README.md",
            "7854119f4f48e5e4c41b8288258e17a2314c296ddb620a6d7a9169c94d676f7e",
        )],
    },
    Pin {
        dir: "not-confirmed-here-v1",
        manifests: &[(
            "SHA256SUMS",
            "01f7e1824d8e48ba32b905111a15ef02334de91f87248ac742dfdcd86f35fd37",
        )],
        archived: &[(
            "README.md",
            "22095b2efcdf3b0e84d9ffe6c3031d065de47963bcb69d14d4f2a1f36853cd4f",
        )],
    },
    Pin {
        dir: "agent-dnd-v1",
        manifests: &[(
            "SHA256SUMS",
            "f72f4f389f91ba898287fd69433e38e55bd69d7b298ee502fae11db09e545e13",
        )],
        archived: &[(
            "README.md",
            "a2a22c3221d0d0bad617f616320757bf96c9dcfd25e180b00a050cae45eda5a0",
        )],
    },
    Pin {
        dir: "persona-authoring-v1-0.1.3",
        manifests: &[(
            "SHA256SUMS",
            "be704379eb0542eea255e91c14b81404a328f300dd4243dddcf53f2efe8dc49e",
        )],
        archived: &[(
            "README.md",
            "b7768bd9f3670bff4e8a1bc9519604fcedcf962e0a412460f35e64ec9e10bef5",
        )],
    },
    Pin {
        dir: "quick-sessions-v1.5",
        manifests: &[(
            "SHA256SUMS",
            "4cf0a48457f90a7a3c5235aa743198008086d05a6810edc78015d702babac583",
        )],
        archived: &[(
            "README.md",
            "080781d44e113e63ec641b4f15cc1760632ca4e1700bd9a92fddb472ee010343",
        )],
    },
    Pin {
        // Agent Coordination v0.1.11, b0d07f069bd0c78af0f2d46399b430a7b49bf3a7.
        dir: "quick-sessions-v1",
        manifests: &[(
            "SHA256SUMS",
            "1a19b1ec4d77efdd7d60d4c0e59aca767ad50be12f01ac90c59c3adc0498e2d0",
        )],
        archived: &[(
            "README.md",
            "80826940aa030ce453c03783d2c52f9c4e39b22f41e11f6513c9d23581d1fe4c",
        )],
    },
    Pin {
        // Agent Coordination v0.1.11, b0d07f069bd0c78af0f2d46399b430a7b49bf3a7.
        dir: "runner-head-set-model-v1",
        manifests: &[(
            "SHA256SUMS",
            "da579b448a11ec01ee2bb94833771ced1fd4390f4769f290d6935a73d6e74689",
        )],
        archived: &[(
            "README.md",
            "6c27a94d4bbf77d3895ff8b1b946f67c7a8bd56b29b91ba9d2f8c0cd7026f536",
        )],
    },
    Pin {
        dir: "thalamus-model-change-costs-v1",
        manifests: &[(
            "SHA256SUMS",
            "f29d7b0986d38327762febc92a2e6ab41bf698b1dc3f315c3897725e37fbe462",
        )],
        archived: &[],
    },
    Pin {
        dir: "fleet-start-status-1225-pretag/agent-details-v1",
        manifests: &[(
            "SHA256SUMS",
            "2f2f1d250cd4772f1f37686a787eeb83154a85fbe37bfb36a8feaf659b734e27",
        )],
        archived: &[(
            "README.md",
            "a92e5976041258b60e84b115c20135569bb3badd97a39cd153ad872262d4e8a4",
        )],
    },
    Pin {
        dir: "fleet-start-status-1225-pretag/fleet-status-v1",
        manifests: &[(
            "SHA256SUMS",
            "f991853b1f2b766fda18d3e9aae0ac12f0c20e5108b669a1cdf75e8fe3bd255a",
        )],
        archived: &[(
            "README.md",
            "1eac51c5fa040d348c10ba43c80e73afd85afdad16187b936d73bb69b2f900fd",
        )],
    },
    Pin {
        dir: "fleet-start-status-1225-pretag/hire-app-v1",
        manifests: &[(
            "SHA256SUMS",
            "1ba0b3fa9b9c4ea0d9dac3ff06f5a4db1cc1ff46685b7fa0714efe8711c79e30",
        )],
        archived: &[(
            "README.md",
            "820645e598bd9d7955041e9007d1b548791ff8caedd05c3133f1cc8b39cec4db",
        )],
    },
    Pin {
        // The vault (claustrum) tag connect-flow-v1.6: `connect.describe`
        // with `key_url` on the single-field keys.
        dir: "connect-flow-v1.6",
        manifests: &[(
            "SHA256SUMS",
            "2f9cf8717dfc4e89788f490e07a75bccb6a584d35bef03734a12b50256f6c992",
        )],
        archived: &[],
    },
    Pin {
        // Handed over before its tag: `connect.describe` with `note` on the
        // provider key beside `key_url`.
        dir: "connect-flow-v1.7",
        manifests: &[(
            "SHA256SUMS",
            "e98b49ddec4b2489d1fee8c5a8492facba530861fa7b2d588197305aca35c251",
        )],
        archived: &[],
    },
    Pin {
        // Recorded before its tag: an ability that takes one typed address.
        dir: "mail-address-v1-pretag",
        manifests: &[(
            "SHA256SUMS",
            "77e1983525bce1854b11926ff7af1a6034a995cba5105963a75d66d0124f81da",
        )],
        archived: &[],
    },
    Pin {
        // Recorded by Connected Devices as computer-pairing-ops-v12:
        // pairing two computers, and `online` and `last_seen_ms` on the computers
        // to pair with.
        dir: "computer-pairing-ops-v12",
        manifests: &[(
            "SHA256SUMS",
            "baf409fe3a036dec19c6a64c24a16656c2b0c85dfe629a5b07389ea11ba2741e",
        )],
        archived: &[],
    },
    Pin {
        dir: "computer-pairing-ops-v13",
        manifests: &[(
            "SHA256SUMS",
            "856254213fa3f7d3790c0113301fb0a28ee72e9fe06099b32c481aa4d532f8b3",
        )],
        archived: &[],
    },
    Pin {
        // Recorded by Connected Devices before its tag: why this computer
        // isn't paired with the hub it knows.
        dir: "hub-conflicts-v1.3",
        manifests: &[(
            "SHA256SUMS",
            "6851f5c9941f2ab1c97375d68e55b91f3869f7706d1ad72761cea7361638e583",
        )],
        archived: &[],
    },
    Pin {
        dir: "devices-computer-returned-v1",
        manifests: &[(
            "SHA256SUMS",
            "096c1c7197a62729e67ed4075f0506f2f6f59cd9e62ff6be15d96cd5fc4ceb3f",
        )],
        archived: &[],
    },
    Pin {
        // Recorded before its tag: another computer uses this computer's
        // identity.
        dir: "devices-identity-in-use-v1",
        manifests: &[(
            "SHA256SUMS",
            "121c35e1ac853ddd9139a051a50a6816eae423cae8673250b3311b673ba55507",
        )],
        archived: &[],
    },
    Pin {
        // Approvals 0.99.0: a question's warnings stay in the history.
        dir: "answer-history-words-v1",
        manifests: &[(
            "SHA256SUMS",
            "9c65a7e697621ebd6f0cda2349ffbc91bc36d5b1d6098bcbf324cb1ca409ae28",
        )],
        archived: &[],
    },
    Pin {
        // Approvals 0.99.0: the cards that Automations files, with their warnings.
        dir: "automation-cards-v1",
        manifests: &[(
            "SHA256SUMS",
            "439d03f876e9b912610d11011eeb08b0209f41343c62b6aa0608ea570d24b45f",
        )],
        archived: &[],
    },
    Pin {
        // Connected Devices 0.1.15 handler recordings, previewed by its owner.
        dir: "start-anew-v2",
        manifests: &[(
            "SHA256SUMS",
            "db1b560577cca74911654d40469ab16c5f717b36b35ca964e2b0501d3886510c",
        )],
        archived: &[],
    },
    Pin {
        dir: "shared-permissions-use-v1",
        manifests: &[(
            "SHA256SUMS",
            "ab794239300f3ae943b8e8d0c8a2bd1d3a71aa2863cd7922396624b4c3af2bd3",
        )],
        archived: &[],
    },
    Pin {
        // Recorded before its tag, for Connected Devices 0.1.16: which devices
        // a computer lets this one add, and whether it counts this Alfonso.
        dir: "devices-lets-us-add-v1",
        manifests: &[(
            "SHA256SUMS",
            "1a762463e1b5ad7172bcfe4a6c847590a7bd005b09dbf5527b4abfa10d43d889",
        )],
        archived: &[],
    },
    Pin {
        // Recorded before its tag: a computer that a pairing with all
        // computers leaves out.
        dir: "devices-batch-left-out-v1",
        manifests: &[(
            "SHA256SUMS",
            "9fec2780e669446c08cc2359abe5df33491d01c23904ea9627c452290a38d7e6",
        )],
        archived: &[],
    },
    Pin {
        // Recorded before its tag: one "They match" that names this app and
        // lets the other computer add computers here.
        dir: "computer-pairing-ops-v14",
        manifests: &[(
            "SHA256SUMS",
            "cc716400971e48421a5e631795799f1d93d243dc293245857c8c46a54ffe36ab",
        )],
        archived: &[],
    },
    Pin {
        dir: "computer-pairing-ops-v17",
        manifests: &[(
            "SHA256SUMS",
            "c34d36288ac10ab5abd4cfb8e890b11f9a06063a64096a0b016d70a16bed3721",
        )],
        archived: &[],
    },
    Pin {
        dir: "device-approval-ops-v1.6",
        manifests: &[(
            "SHA256SUMS",
            "c94eb393ac4f12c2c186e90374987e328f6b857e9f55f307b1bce5d6949d827c",
        )],
        archived: &[],
    },
    Pin {
        dir: "device-approval-ops-v1.7",
        manifests: &[(
            "SHA256SUMS",
            "43e9e17c69cd2c15ab355c208b39f4df6ad8a3d5a0125dc3667a3caf3d5a2f11",
        )],
        archived: &[],
    },
    Pin {
        dir: "device-approval-ops-v1.9",
        manifests: &[(
            "SHA256SUMS",
            "2d2224065fc71a6b131c41b474848ef3f07ca5499961704bc0d4984728f1ee2f",
        )],
        archived: &[],
    },
    Pin {
        dir: "device-approval-ops-v1.8",
        manifests: &[(
            "SHA256SUMS",
            "7fde3f2e108d92dd4b304da305371d74bfd42a3065df563272fd0ce7f96bb335",
        )],
        archived: &[],
    },
    Pin {
        dir: "local-approval-key-v1.3",
        manifests: &[(
            "SHA256SUMS",
            "2ffd6fe02ba7800ab076b850f2e8d79656c8300440278e256168f378ea734f32",
        )],
        archived: &[],
    },
    Pin {
        dir: "callosum-desktop-approver-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "aaeea90f9ddf5e2134fc0443777ade54a20b0edbc5c366335a681df0edf00420",
        )],
        archived: &[],
    },
    Pin {
        dir: "paired-devices-v7",
        manifests: &[(
            "SHA256SUMS",
            "e14ec2649cdaf8c79e62aed56d4b31081f295ccd22a23fce6ac90c36a2b3a4bc",
        )],
        archived: &[],
    },
    Pin {
        dir: "introduce-v1",
        manifests: &[(
            "SHA256SUMS",
            "600943e4d6ca200a697ab9d37edb7b5a0ab44f244c961046960def8ed243c1ea",
        )],
        archived: &[],
    },
    Pin {
        dir: "computers-read-v1.4",
        manifests: &[(
            "SHA256SUMS",
            "157960440b33d63fd2d11879d3066cd738c6bfe9bed4ef90953dbb1c5ddd80ee",
        )],
        archived: &[],
    },
    Pin {
        dir: "devices-local-network-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "7be3086873e3f0fb26854db52055811cf2cd34050f6f4d8db19e265f1516368f",
        )],
        archived: &[],
    },
    Pin {
        // A Gmail send with an option for lasting permission.
        dir: "email-send-v1.6",
        manifests: &[(
            "SHA256SUMS",
            "b379e0e43e599a7ebd02952e2f256099853ff9388639ae5995528d237fbcbd9b",
        )],
        archived: &[(
            "README.md",
            "7a8df2b9072f651cdd9bb63d6e7c7f693a2070e8057d739715e6a219f24db4e8",
        )],
    },
    Pin {
        // Recorded before its tag: connections that share a name and a
        // sign-in, told apart by their purposes.
        dir: "connections-app-v1.19-pretag",
        manifests: &[(
            "SHA256SUMS",
            "a2522c18c2c6200a9a8a14c9073c19b436016b53187e46e6c47db7dd3a6b645b",
        )],
        archived: &[],
    },
    Pin {
        // Tools that are on but that no Fonso is offered, and why.
        dir: "connections-app-v1.22",
        manifests: &[(
            "SHA256SUMS",
            "0da9c80b357bd19bcfe78109e445e8bb39fa385dd2d37d558e0cdcbfa27eb7cb",
        )],
        archived: &[],
    },
    Pin {
        // Why a service can't be reached, where the computer's proxy or a
        // certificate is in the way.
        dir: "connections-app-v1.23",
        manifests: &[(
            "SHA256SUMS",
            "60c014bfeb5718338bc82f0dc538a82c3be36350f6bcb81e2e7f392b5a44c972",
        )],
        archived: &[],
    },
    Pin {
        // Service Connections' samples of the permissions a plugin's saved
        // sign-in lacks, and of the overview once they were added.
        dir: "connections-missing-scopes-v1",
        manifests: &[(
            "SHA256SUMS",
            "432116615b912c73c9cf819395fb63133d9a2db1b780dd7bb4d04e3f21bf4a70",
        )],
        archived: &[],
    },
    Pin {
        dir: "plugin-more-access-v1.1",
        manifests: &[],
        archived: &[
            (
                "ask-for-access-set.json",
                "559f30f075196336daf7419e572aafee4a6c14b3507caafc5de0fca513e29ea4",
            ),
            (
                "overview-hidden-tool.json",
                "cf726ed2005c1fde5023ad3c9e2236b2add59aeabe73ebb74671b668c5f95c08",
            ),
            (
                "overview-nothing-open.json",
                "a261489b8ed987b8a8b911ba550dd3686e21b3ac6921006a396f0f643b378c7a",
            ),
            (
                "overview-open-request.json",
                "414cebaa11ef64aabe768e3f53e02cdad9906b47248a647156e0d51e86a47150",
            ),
            (
                "overview-switched-off.json",
                "2b9129e4f7c8e07bc2241053f7a2d39e51e783283476ec70d21613fa1260481a",
            ),
        ],
    },
    Pin {
        dir: "basal-tool-views-v1.2",
        manifests: &[(
            "SHA256SUMS",
            "b26df6d6049c56e79f7b6366e3d1fb9c15dd73dabb68756096bcdea5b3d00153",
        )],
        archived: &[],
    },
    Pin {
        // Connected Devices' tag config-consent-vectors-v8.1, at 9d379bf3.
        dir: "config-consent-v8.1",
        manifests: &[(
            "SHA256SUMS",
            "e1ef626c7142b572941c9d781747b3b1f2adc66f713ea7f90715bb77b7d8ee73",
        )],
        archived: &[],
    },
    Pin {
        // Recorded before the tag local-approval-key-v1.2: this computer's
        // own registration status, which now names the computer.
        dir: "local-approval-key-v1.2-preview",
        manifests: &[(
            "SHA256SUMS",
            "06296001e45fd3ba2b34aa6e99f429038d82d2e0b31e5699a204ef8c8a94ae11",
        )],
        archived: &[],
    },
    Pin {
        dir: "config-consent-v8.0",
        manifests: &[(
            "SHA256SUMS",
            "781b1da361e84db07c5afd57b25c5c037bb0c39adcb76ac48b5ec6d38b267ce8",
        )],
        archived: &[],
    },
    Pin {
        // Approvals' (cingulate) tag served-time-v1, at 95b9306: the clock of
        // the computer that serves a card, told on every card to an app that
        // declares served-time. The manifest covers the README too.
        dir: "served-time-v1",
        manifests: &[(
            "SHA256SUMS",
            "315661841502a14a94a17ba002a0ea532284dfb4906ed28573f1644fe3807f87",
        )],
        archived: &[],
    },
    Pin {
        // Approvals (cingulate), tag gmail-send-card-served-v2: what its handler
        // serves for Service Connections' Gmail card. The manifest covers the
        // README too.
        dir: "gmail-send-card-served-v2",
        manifests: &[(
            "SHA256SUMS",
            "1f9860cb56cfd9aa72ebe9a017f4e0b160e1e85cdcca8796883aeacc5a0c9d49",
        )],
        archived: &[],
    },
    Pin {
        dir: "shared-always-allow-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "0ef09d84b5966a3fb168ea1ffb8420da6d9429ecc989c1a8cdb4a5fc466cac57",
        )],
        archived: &[],
    },
    Pin {
        dir: "shared-dont-allow-v1",
        manifests: &[(
            "SHA256SUMS",
            "5e263c7cb298ccd5236b2ed42a3fc360dfa971640cf85e31f3de798ead9d5137",
        )],
        archived: &[],
    },
    Pin {
        dir: "option-presence-v1",
        manifests: &[(
            "SHA256SUMS",
            "34ccdcaaddd8cb0f2d6d2ea4b21db4f09a8915792740e6435bd2e64c3835824c",
        )],
        archived: &[],
    },
    Pin {
        // Approvals' samples: settings cards that wait without a deadline, and
        // a card that a newer one replaces. The manifest covers the README too.
        dir: "config-plan-waiting-v1",
        manifests: &[(
            "SHA256SUMS",
            "7dd9cddfa153e37155090576b6ee5f5106e676dc86dc2dc5155b01336cb031b1",
        )],
        archived: &[],
    },
    Pin {
        dir: "config-plan-local-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "2e2ac7b4f3d3facfbac0fdbf0e271f96ec2d20360c69caa078631d16d0c1386e",
        )],
        archived: &[],
    },
    Pin {
        // Agent Coordination: the tools that every Fonso has.
        dir: "agent-configuration-v1.16",
        manifests: &[(
            "ALWAYS-ON.SHA256SUMS",
            "2ca1726fc088d1fe9c58cdb4f6a0d185b7570488c9b1af9c735850e257912569",
        )],
        archived: &[],
    },
    Pin {
        // Agent Coordination: the configuration reply, with an automation that
        // comes with an ability and the refusal of a try to switch it.
        dir: "agent-configuration-v1.15",
        manifests: &[
            (
                "SHA256SUMS",
                "a46c119181f5569f69d00c814a83b8b9752d90ca99752af7f363745c4ab4d9d3",
            ),
            (
                "SKILL-TICKS.SHA256SUMS",
                "144317dc4fa5663e836afd6c28b4f0c32d98336e5739414a8c4fa2fa561f2c77",
            ),
        ],
        archived: &[],
    },
    Pin {
        // Subconscious' tag ck-setup-stream-v1-v1.13, at 94352e0e.
        dir: "ck-setup-stream-v1",
        manifests: &[(
            "SHA256SUMS",
            "36bfeca416725a0f5247301de07d0c7e85127f338139a0638e3c53df16fdfb2e",
        )],
        archived: &[],
    },
    Pin {
        // Subconscious' tag ck-setup-stream-v1-v1.1, at ea8ec577. Kept for an older
        // installed `ck` before v1.4, which stays on computers until updated.
        dir: "ck-setup-stream-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "5971d99748dceaffe06974f6311fb2c43dbf410cc69530b6dd3c788ce3023593",
        )],
        archived: &[],
    },
    Pin {
        // Subconscious' tag ck-app-place-v1-v1.1, at 9a48e2df0.
        dir: "ck-app-place-v1",
        manifests: &[(
            "SHA256SUMS",
            "d16688d50d563fecd3361fc8003a4c396238faa6a1bcae17064446e80425c40d",
        )],
        archived: &[],
    },
    Pin {
        // Subconscious' tag ck-upgrade-run-v1-v1.10. Its manifest
        // covers the samples, not README.md.
        dir: "ck-upgrade-run-v1",
        manifests: &[(
            "SHA256SUMS",
            "8e9918a4ee096de2b3cfdcd27f94af7ef04114e0e7e9ad6b5a8de4c24e3aa467",
        )],
        archived: &[(
            "README.md",
            "96c35856fa68efe9d25a3203d4755e53417ee54b78ffc3cea179fa7ee04e4c3a",
        )],
    },
    Pin {
        // Subconscious' tag config-program-check-v1-v1.0, at 0bbd2c2f9. Its
        // manifest covers only the JSON samples, not README.md.
        dir: "config-program-check-v1",
        manifests: &[(
            "SHA256SUMS",
            "77d89721f8c8c657bdcda973f5eb7d99eddd3e322163684a123dfe2c22c01471",
        )],
        archived: &[(
            "README.md",
            "73fa9cf8984cbb2f05978e794b89384511796dc2f1a75b110432db331d6c7fad",
        )],
    },
    Pin {
        // Subconscious' tag app-open-v1-v1.3.
        dir: "app-open-v1",
        manifests: &[(
            "SHA256SUMS",
            "9aed088de3ba6e85839fc729ec024c1dc67300c83c1d9d41abb0f60c9f5138ff",
        )],
        archived: &[],
    },
    Pin {
        dir: "server-describe-operator-prompt-v1",
        manifests: &[(
            "SHA256SUMS",
            "64a6280db005789abd1b953a70928de3ded435a498d42cb1d1930be295b1dcd5",
        )],
        archived: &[],
    },
    Pin {
        // Subconscious' tag config-stamp-v1-v1.4, at af76869b8. Its manifest covers
        // only the JSON samples, not README.md.
        dir: "config-stamp-v1",
        manifests: &[(
            "SHA256SUMS",
            "dbb767ca3cbc38f258766beb57deeded2bc908634811c5d1c9a48d687fd22eea",
        )],
        archived: &[(
            "README.md",
            "39a45f7805a359789143bc2821c17b930f6efa77ac7e94c7be900c42e53d4734",
        )],
    },
    Pin {
        // Spending Tracker's (astrocyte) tag analytics-reads-v8, at c62beb91.
        dir: "analytics-reads-v8",
        manifests: &[(
            "SHA256SUMS",
            "e2a15e6747d0229fd4e7217bc443c30dcc37295f888d1f81b69f626a46ba96b0",
        )],
        archived: &[],
    },
    Pin {
        // Agent Coordination: a Fonso's skills, their saves and the changes a
        // watch tells of.
        dir: "agent-configuration-skills-v1",
        manifests: &[
            (
                "SHA256SUMS",
                "3960ce9502ce958f36afd7623125e1464e4eac11a07d65acbd441b549f130834",
            ),
            (
                "SKILL-SAVES.SHA256SUMS",
                "3397735023052a254474101c2b2ffece96e7669b4f2b2fab1d9e7e21677427e1",
            ),
            (
                "SKILL-CHANGES.SHA256SUMS",
                "37cb1bfc859b56051dad35835c6d593eb6bb91e6b3daf50ea017be78495f658b",
            ),
        ],
        archived: &[
            (
                "README.md",
                "e7b0fab9e3b76830b12731f95647329ba32c75d1d1be76d20fab8890c52b5fdc",
            ),
            (
                "manifest.json",
                "1d22dbdf4548bcae32f6befc5daa5eff7906a788c8b94bf267e79e8f97ad3baa",
            ),
            (
                "SKILL-SAVES.md",
                "ff04a7be61d45f68d98fac234dc11980991624b3cf7f6525609c1f09816a3ab0",
            ),
        ],
    },
    Pin {
        // Subconscious' answers to `ck app open --after-setup`.
        dir: "ck-app-open-after-setup-v1",
        manifests: &[(
            "SHA256SUMS",
            "35ff4bdec89a5be7f7ce335508d59c5d9d4bb6f613df1fff7cb0373617323504",
        )],
        archived: &[],
    },
    Pin {
        // Automations' (basal) tag catalog-flow-view-v2.5, at ee87ab69.
        dir: "catalog-flow-view-v2.5",
        manifests: &[(
            "SHA256SUMS",
            "1179e889790e204cbb04135ee74b137c0acc3dc28c10c74db01130469f80fab2",
        )],
        archived: &[],
    },
    Pin {
        // Automations' (basal) tag catalog-flow-update-access-v1.1, at 085580b7.
        dir: "catalog-flow-update-access-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "bdd6320e1acea042f9b561781e37df94cd033946c7dd0d86d0bc1a7e8f4edb9d",
        )],
        archived: &[],
    },
    Pin {
        // Automations' (basal) tag basal-flow-install-cards-v1.9, at ee87ab69.
        dir: "basal-flow-install-cards-v1.9",
        manifests: &[(
            "SHA256SUMS",
            "f2563a7bee88f9a4779baf491d40c39d4029bfe6af12bbfbbf8e73f4c718a9bf",
        )],
        archived: &[(
            "README.md",
            "b1832fcc31e6a5a545acdcc40ee2ac7ee6a5dcb13167793328065fdfa4097a63",
        )],
    },
    Pin {
        // Automations' (basal) tag basal-flow-install-cards-v1.10, at
        // b6bad26b: `author` on a verified Fonso's card carries `agent_id`
        // beside `scope`. The manifest covers the three JSON files; README.md
        // is pinned under `archived` and PROVENANCE.md says why.
        dir: "basal-flow-install-cards-v1.10",
        manifests: &[(
            "SHA256SUMS",
            "1143a6630e25192d8b3d5002ccdc131a7c686f92fc4d4690f368f45e577626f7",
        )],
        archived: &[(
            "README.md",
            "02ddabe5372d9bd1a6ab99b7cdc24f9a4ba489bf986d3a0cd60e119bac8e8af1",
        )],
    },
    Pin {
        // Subconscious' tag app-trust-v1-v1.3, vectors/app-trust-v1. Its
        // manifest covers only the samples, not README.md.
        dir: "app-trust-v1",
        manifests: &[(
            "SHA256SUMS",
            "7453f2a5107464a4cab82b5c1893ef94c394d8049d6ca6ba2aa4f1ec2399a47f",
        )],
        archived: &[],
    },
    Pin {
        dir: "apple-mail-send-card-served-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "49dfd7778d7acd16d8b30895a8ecbdd3b605711cdf11861302ca1f63d3e717fd",
        )],
        archived: &[],
    },
    Pin {
        dir: "apple-mail-send-card-served-v1",
        manifests: &[(
            "SHA256SUMS",
            "47ff7fee9fd8be0a4089fb226df0b1980faf95497426457db14439148c58a8c9",
        )],
        archived: &[],
    },
    Pin {
        dir: "permissions-email-scope-v1",
        manifests: &[(
            "SHA256SUMS",
            "ba6c2584d062f8f29bdf9515033e96ad52162aff336c90014333d26413cdd3af",
        )],
        archived: &[],
    },
    Pin {
        dir: "permissions-email-scope-v1.2",
        manifests: &[(
            "SHA256SUMS",
            "4db05d827b9766c2c25b1cabbc82c9003e285c3f7d13891ded398e1540b64815",
        )],
        archived: &[],
    },
    Pin {
        // The vault (claustrum) tag own-client-rescope-v1.
        dir: "own-client-rescope-v1",
        manifests: &[(
            "SHA256SUMS",
            "fc990b4d5adf7e702f97a4ef43b16cea6e41595e17239b6597ecd1ec23165a17",
        )],
        archived: &[],
    },
    Pin {
        dir: "settings-census",
        manifests: &[(
            "SHA256SUMS",
            "4327c48c982e653c616005ece2629fb9c7cb8aff6d33c36b3f518fab28a16d1f",
        )],
        archived: &[],
    },
    Pin {
        dir: "mc-settings-tasks-v2",
        manifests: &[(
            "SHA256SUMS",
            "9c439b06c17eaddea172d566eca00c3e1cfda46cc0587d4ff8391aae546e6aa7",
        )],
        archived: &[],
    },
    Pin {
        // Voice and Media build ded3341, generated from its config.declare.
        dir: "colliculus-provider-caps-ded3341",
        manifests: &[(
            "SHA256SUMS",
            "15c268631971fa1df054c6e50c55927893e427f18536e3ea77811382292d5db4",
        )],
        archived: &[],
    },
    Pin {
        dir: "desktop-media-provider-v1",
        manifests: &[(
            "SHA256SUMS",
            "bacb510465e0d9d33f2aeee782a578899a97fde33edd14f32079f1716e4603b6",
        )],
        archived: &[(
            "README.md",
            "4b02e5bf1837cd91b6f3e5f2631342518ae7e80ab86291f60aad5b7869dd538b",
        )],
    },
    Pin {
        dir: "mc-import-media-v1",
        manifests: &[(
            "SHA256SUMS",
            "9a725c9ad7e62566656b2ac01992722acf2a66e8eae2061483fc7d9be0147434",
        )],
        archived: &[(
            "README.md",
            "cf24cbd0ecb31b4379ed4b1b114bb2d6eb267bbc33e762a7651265b32a363172",
        )],
    },
    Pin {
        // Handed over before its tag: the projects of a Magic Context 0.49
        // store that still have memories or notes to bring.
        dir: "mc-import-projects-v2",
        manifests: &[(
            "SHA256SUMS",
            "254d30ef75a8148d19abc87e9543d1ee2221b22f88d4839a698c1cd6ee9e1efb",
        )],
        archived: &[(
            "README.md",
            "3b5fedf3af28faf75cb0f2525dc39e2e26e3dd62ed5842f2ec605dc49724ebaf",
        )],
    },
    Pin {
        // A scan that names the old projects a chat was in.
        dir: "mc-import-scan-v5",
        manifests: &[(
            "SHA256SUMS",
            "0d24aa2957817c96608f874b723c0bda8cdd85fc905ba26f9fe06816f7752edf",
        )],
        archived: &[(
            "README.md",
            "680876479249692957f35f1455aef6a91cd95252222915813017ae66f7482536",
        )],
    },
    Pin {
        // A scan that says of each program by itself whether its chats could
        // be listed.
        dir: "mc-import-scan-v4",
        manifests: &[(
            "SHA256SUMS",
            "98e3338cd7fce20f75dd05aa4477bea9e901bf8ac422f66ae16f56f5e900995f",
        )],
        archived: &[(
            "README.md",
            "7a5d0bd82effc0d0f26627d7a30dda219a73c1582f4cb4802f50849f2b021c18",
        )],
    },
    Pin {
        dir: "import-run-app-v1",
        manifests: &[(
            "SHA256SUMS",
            "717058dd7c1f0bce857a72356a74e353eedb49ecf80c1a6d880529ac5f902b30",
        )],
        archived: &[],
    },
    Pin {
        dir: "sandbox-escape-desktop-v1",
        manifests: &[(
            "SHA256SUMS",
            "04e190d8a86b5eef2494000333e15ac9151d1d91bee088d54bdf64486b9d639a",
        )],
        archived: &[],
    },
    Pin {
        dir: "sandbox-escape-v1",
        manifests: &[(
            "SHA256SUMS",
            "06506088b3d77c92120bf2eb024b0a602662d7cbb862d09ff6fae452c6053bcf",
        )],
        archived: &[],
    },
    Pin {
        dir: "catalog-flow-asks-v1",
        manifests: &[(
            "SHA256SUMS",
            "d385dbce66c92cd0315a7fd4676978a2ecb364e3b837d72552bcc8bdc2e761b6",
        )],
        archived: &[],
    },
    Pin {
        dir: "catalog-auto-updates-v1",
        manifests: &[(
            "SHA256SUMS",
            "cc5cb544ff537a757105c70a5f251d9308833dc9e87938b8654b11f149917cfd",
        )],
        archived: &[],
    },
    Pin {
        dir: "prefrontal-project-removal-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "06baa8db50c13ce87e717ab29547096c75eba2f2663555784a8cea76067a7313",
        )],
        archived: &[(
            "README.md",
            "a9bd98641e04e0d40ab834188e6d65c7d575d03ce583d9dad878ccb649316fd6",
        )],
    },
    Pin {
        dir: "persona-authoring-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "b02adc169f14166692f3128b1b9a89c917fef9014c6ca47265decded318b6ea3",
        )],
        archived: &[(
            "README.md",
            "07e18ab4d8a6fe6c90d8ba8c03598cbb6985e1b7b13d1619ab71d1868ce31609",
        )],
    },
    Pin {
        dir: "persona-authoring-v1.2",
        manifests: &[(
            "SHA256SUMS",
            "9616c2ca603def4665c1ac16323aa8c94454d7315d26c8e1c08f1c05e2a4bcf7",
        )],
        archived: &[(
            "README.md",
            "07e18ab4d8a6fe6c90d8ba8c03598cbb6985e1b7b13d1619ab71d1868ce31609",
        )],
    },
    Pin {
        // Recorded by Agent Coordination before its tag. The manifest is this
        // repository's own.
        dir: "persona-installed-run-1222",
        manifests: &[(
            "SHA256SUMS",
            "18fd3e796e07b8be93f4b519dbaa475c7458426df401f38003c7e073ddd9c54d",
        )],
        archived: &[],
    },
    Pin {
        // Agent Coordination: a persona that takes over the updates of the
        // persona it builds on, and a release that says what changed.
        dir: "persona-authoring-v1.7",
        manifests: &[(
            "SHA256SUMS",
            "a293fbc2f8ad86e09db5f9b43078852aba929f17588b98f907825f792bacaf41",
        )],
        archived: &[(
            "README.md",
            "17d930ec0022d16e88f82f07b4beef695a93eaa623b614bdd69844bd2d9c10e0",
        )],
    },
    Pin {
        dir: "causes-prefrontal-v1.2",
        manifests: &[],
        archived: &[
            (
                "SHA256SUMS",
                "abcfa6a9d4df344d1781bc2560b5e4cdcae08b39ed303063535e7e1e926a304a",
            ),
            (
                "causes.json",
                "a1bd27b060bab9238d168e2647dba30f197d3c5044e9fedb0e3b1c56e2810a05",
            ),
        ],
    },
    Pin {
        dir: "persona-authoring-v1.3",
        manifests: &[(
            "SHA256SUMS",
            "fd0aa06c33d06df0f8532a995f551174b5a30ee5862565835c8f5270279dfbdc",
        )],
        archived: &[(
            "README.md",
            "07e18ab4d8a6fe6c90d8ba8c03598cbb6985e1b7b13d1619ab71d1868ce31609",
        )],
    },
    Pin {
        dir: "agent-configuration-v1.12",
        manifests: &[(
            "SHA256SUMS",
            "91f02c9c2a1e59070cba2346d93b5937f0c638b76a2cdbd0fe3c57435b233c1a",
        )],
        archived: &[(
            "README.md",
            "01238a125cdf2d83ae69be7585b6e2d0fe4e31756789f27ded8e3f95aaee3b8d",
        )],
    },
    Pin {
        dir: "paired-app-agent-edits-v1.0",
        manifests: &[(
            "SHA256SUMS",
            "b922eb48f81cb2d088d1422cbefdc22b6062cc73f946e642d8b9a339d4595caf",
        )],
        archived: &[(
            "README.md",
            "eeb275724b992c5e4bc9cafe27c2a5047247a3b57a664a5ac2093cf92edccec9",
        )],
    },
    Pin {
        dir: "prefrontal-agent-data-v1.3",
        manifests: &[(
            "SHA256SUMS",
            "479d2fd2db8323987b91ee3121462aecf39fe5ae3e5c8f49d7dd288c387e2eea",
        )],
        archived: &[(
            "README.md",
            "9ec0c6762fe5389de9e12823dca78c7b89755cfa2f47ff55f8f41d4fc916da15",
        )],
    },
    Pin {
        dir: "rooms-operator-v1.18",
        manifests: &[
            (
                "SHA256SUMS",
                "0036ec195ce67cfa0350fd4e55737c378aacd16287269b564124e4afe15e9b7f",
            ),
            (
                "invite/SHA256SUMS",
                "55771fc01141bde97c0ec86823b7621c28b88ff175911547523b56d9802d2e52",
            ),
            (
                "lifecycle/SHA256SUMS",
                "8a239b1f23c88b1c2aae63cbbc178acd38d3f30f4f32e72c0da0a46dc441e0c4",
            ),
            (
                "remove/SHA256SUMS",
                "55b169b29fde809f5390455f602f39eff4e6597b34a10635ab862dd27b7ec3d8",
            ),
        ],
        archived: &[(
            "README.md",
            "264eba0b4ee549ac036909b565d2de4c09e3e566ced7da3b355634036005f7b8",
        )],
    },
    Pin {
        dir: "route-account-choices-v1",
        manifests: &[(
            "SHA256SUMS",
            "2b59d5c836e4c788bbef995f79daff7bd05c0bab6311455f5da8e640f739c05a",
        )],
        archived: &[(
            "README.md",
            "d480c732584916553a93b9000d59290bd83c4340fba4c124100bd228dd547b97",
        )],
    },
    Pin {
        dir: "spelling-hints-v1-pretag",
        manifests: &[(
            "SHA256SUMS",
            "d6113548a5b36eed6161757edeab6d25a2555e1e2c01d63f750cac3fcb867d4b",
        )],
        archived: &[],
    },
    Pin {
        dir: "route-select-media-preferred-v1",
        manifests: &[(
            "SHA256SUMS",
            "e83f02f663c834d712df0915df276203d45d9ab4e7570e8294cec10096b30f77",
        )],
        archived: &[],
    },
    Pin {
        dir: "spend-limit-v1.1-pretag",
        manifests: &[(
            "SHA256SUMS",
            "f2480fccfe773335d609f3e39ee0d47cfdf8d2854bf1d87244585f903a90db0a",
        )],
        archived: &[],
    },
    Pin {
        dir: "spend-card-run-v1-preview",
        manifests: &[(
            "SHA256SUMS",
            "c00d506c1c926fcf583c0a7f01812f4edfa550504d2ce12116f347b7a596d50f",
        )],
        archived: &[],
    },
    Pin {
        // Draft samples from AI Model Routing (striatum) with no tag or
        // commit yet, pinned to the digest their list had when recorded.
        // The list covers README.md and make.py too. One word was corrected
        // here, as PROVENANCE.md says.
        dir: "route-settings-draft-3",
        manifests: &[(
            "SHA256SUMS",
            "5219bf843181f90663049de11040c9a6a4cde1f6608b69aa44dc0673333afbe3",
        )],
        archived: &[],
    },
    Pin {
        dir: "text-references-v4.3",
        manifests: &[(
            "SHA256SUMS",
            "d0720ecc04bea1510af2085501dcf72b9ebfeea10f51392d14590d74509d828e",
        )],
        archived: &[],
    },
    Pin {
        dir: "route-settings-page-v1.3",
        manifests: &[(
            "SHA256SUMS",
            "7ce6b35e025db5e93d8977abff9efcfa246c32710dc388526b6014b527f7d983",
        )],
        archived: &[],
    },
    Pin {
        // Service Connections' cards with their whole text.
        dir: "approval-card-previews-v1",
        manifests: &[(
            "SHA256SUMS",
            "124052bd29c192c9b3dd246414294a03a1f1892b052202fcabeb09cfb69c41ba",
        )],
        archived: &[],
    },
    Pin {
        dir: "route-project-providers-v1",
        manifests: &[(
            "SHA256SUMS",
            "6a6d2aed0d05b60d6c5af6b2f155d800d7a2c66286a283413dd69e521bae3588",
        )],
        archived: &[],
    },
    Pin {
        dir: "route-ordered-account-v1",
        manifests: &[(
            "SHA256SUMS",
            "45dc0ffbb3496161ea4bb41cedfec82ee24187a63246d81df5675ad1d095c10d",
        )],
        archived: &[],
    },
    Pin {
        dir: "route-settings-page-v1.6",
        manifests: &[(
            "SHA256SUMS",
            "a47eba6a9892ff833660c79beb9925721a16a950ae28608fbd88d3b800422f10",
        )],
        archived: &[],
    },
    Pin {
        // AI Model Routing (striatum), tag route-settings-page-v1.5.
        dir: "route-settings-page-v1.5",
        manifests: &[(
            "SHA256SUMS",
            "a0cc7dec0eea6d46f2090d403c17b76481aad01d94fb8f62225ceac43f99a82f",
        )],
        archived: &[],
    },
    Pin {
        // A computer without a settings file.
        dir: "route-settings-page-v1.4",
        manifests: &[(
            "SHA256SUMS",
            "41d0c4485df319f4a73374abe8f5b69a497df9177aad6e90dee869d1ddf647bc",
        )],
        archived: &[],
    },
    Pin {
        dir: "route-settings-page-v1.2",
        manifests: &[(
            "SHA256SUMS",
            "9e03907c1f6d15c8a0b544625535449b74dce926766595b47a76553c2771b4aa",
        )],
        archived: &[],
    },
    Pin {
        dir: "route-settings-page-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "a4a095db6a05a6ef01d186f36a34b968addaaea305d4fe10efe0c489578b65d7",
        )],
        archived: &[],
    },
    Pin {
        dir: "email-send-v1.2",
        manifests: &[(
            "SHA256SUMS",
            "356c5445f24fc67999afecae7f169b9190bb1bad17c3d673440860c6672a818f",
        )],
        archived: &[(
            "README.md",
            "62bcdc0948535b6cbe0edbc079cef1750287ce23cebe1d77be22a698a94f7bab",
        )],
    },
    Pin {
        dir: "gmail-send-card-served-v1",
        manifests: &[(
            "SHA256SUMS",
            "a36bfc7fbc4a64773737d648edd1ec0922441ba11b70cb87b6d0ec7e07a5cc25",
        )],
        archived: &[(
            "README.md",
            "fba3830a6bcdaadf82e139eed8575d8907d80703c079f3ffd1bc519745be636a",
        )],
    },
    Pin {
        dir: "plugin-review-v3.1",
        manifests: &[(
            "SHA256SUMS",
            "ce29cea60484fcc3a59ecf71b977f188c1ddd92b1f9859a35fc6fc28a8034587",
        )],
        archived: &[(
            "README.md",
            "219405506d9e8f659ca480f35eb515b75c9659d8314cf58ab809d668c64e1e01",
        )],
    },
    Pin {
        dir: "route-head-choices-platform-v1",
        manifests: &[(
            "SHA256SUMS",
            "19f8425b3427f3cb38a100bc09659fbdaca42b88e23cbf02c91ebc867fb00a11",
        )],
        archived: &[(
            "README.md",
            "587d4b95f9b53b7ea5ba43edb2bbcf0412366da78fc24d9ee94c76a86ec5e997",
        )],
    },
    Pin {
        dir: "route-consumer-titles-v1",
        manifests: &[(
            "SHA256SUMS",
            "077ff7ad675b62138bc9797fc4a1c4e195bfe3feb090aa55664b41c945fd187a",
        )],
        archived: &[(
            "README.md",
            "b8a1ebc4ce7b1219973f83aa959aac26fa47d78dc532a4c6e472319932f9313b",
        )],
    },
    Pin {
        dir: "route-head-choices-v1",
        manifests: &[(
            "SHA256SUMS",
            "e0122445e74ee838486dfb27760267b20af73f6e86a4f5542777c028c774972c",
        )],
        archived: &[],
    },
    Pin {
        dir: "keep-permissions-v1",
        manifests: &[(
            "SHA256SUMS",
            "98e597167814ab9f6a8a42469ea86df16a5327451a5b2dd1ac7ec0d15227d571",
        )],
        archived: &[],
    },
    Pin {
        // AI Model Routing's answers while the vault keeps a group of keys from
        // it, copied on 26 December 2026 before their tag.
        dir: "route-keys-withheld-v1",
        manifests: &[(
            "SHA256SUMS",
            "9b148606249990405da8c7acf188ed6f16db9ce9287420c8f436d51957a0044e",
        )],
        archived: &[(
            "README.md",
            "2b5db64dfb9bb491c624cb991abd3701f46e96e9bac62e8e456b0a6e9f072339",
        )],
    },
    Pin {
        dir: "route-head-choices-empty-v1",
        manifests: &[(
            "SHA256SUMS",
            "4917f1e5a0cdd22bbe97b8c712b0f32a1f203673d8836793e5b52bf38e157c98",
        )],
        archived: &[(
            "README.md",
            "49658489984b4c042b362d71b9a6186fe8bd244a8401dd1e3547e4edc4c6442d",
        )],
    },
    Pin {
        dir: "sync-change-sets-v1.2",
        manifests: &[(
            "SHA256SUMS",
            "69f9c431b7483cc5ccce204b2b9b4fd4c930fe43b17dc81c4e880496d64f38cf",
        )],
        archived: &[(
            "README.md",
            "11afcb2d5692b5cbf36c3ec42a9edefa57f01942af275b20ecd71215ecb9bcf2",
        )],
    },
    Pin {
        dir: "sync-conflict-listing-v1.3",
        manifests: &[(
            "SHA256SUMS",
            "6d7989ab8e2488c3bc4ecc10a5ad3e78b97a9a6cbfd3de004e74290c1b4f84de",
        )],
        archived: &[(
            "README.md",
            "40436ebe99f57969cdea6c467d45aebf3416a6f96518ffa363984ce72cb271af",
        )],
    },
    Pin {
        dir: "allowance-left-v1",
        manifests: &[(
            "SHA256SUMS",
            "2046450155421e83f9db9a131a58cd9ed0cc7ffec7512c5939e1b6826873a5db",
        )],
        archived: &[(
            "README.md",
            "e23c3cffaf03fcc9dd82718a7b6b8f3556f641054c5299a29d355deedbfbf84e",
        )],
    },
    Pin {
        dir: "budget-allowance-v1",
        manifests: &[(
            "SHA256SUMS",
            "c5ea467a0c68d44690afb18e437324ff2eec6bc0517640f8391108dd383e5146",
        )],
        archived: &[(
            "README.md",
            "c54c705ab215f15357ad0f97098d6f6723add098e0a91129ba4672e7d3ce963e",
        )],
    },
    Pin {
        dir: "own-client-start-v1",
        manifests: &[(
            "SHA256SUMS",
            "8db340e2418e99e8e157684a6e7097fc2b5c00057a5360b40b850efeea163c08",
        )],
        archived: &[],
    },
    Pin {
        dir: "sync-change-sets-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "6b85c91fcf85e39316ca4747c5c6964a57ad3ab7d63281a8e707d12ca4cf6a9d",
        )],
        archived: &[],
    },
    Pin {
        dir: "connect-flow-v1.5",
        manifests: &[(
            "SHA256SUMS",
            "bf78d7c759117b5e1c6d9c46f0c7288d04111fa27294f14b453d21dac0f1ab25",
        )],
        archived: &[],
    },
    Pin {
        dir: "sync-conflict-listing-v1.2",
        manifests: &[(
            "SHA256SUMS",
            "a6f36b80aca22de83025f5ecea808154688027b6deb71cfa023c042ff64dba4e",
        )],
        archived: &[(
            "README.md",
            "91e7607085001e1a1dcd6402d2c5cc1ec9317f9b7334b8c21e7a019c5d83a06e",
        )],
    },
    Pin {
        dir: "sync-change-sets-v1",
        manifests: &[(
            "SHA256SUMS",
            "a95067c016e04fb907863c415f4dfe3e58d43cdfa234c1620f76c0e243535f55",
        )],
        archived: &[],
    },
    Pin {
        dir: "fusiform-catalog",
        manifests: &[],
        archived: &[(
            "served-payloads.json",
            "fb9ad3a217979f6e9fd7257ab9258da00bd956831f132fbb87fc26f4bd3a34e9",
        )],
    },
    Pin {
        // Model Catalog supplied no checksum list for this preview. Verify
        // the desktop sample itself, which has shorter example descriptions.
        dir: "fusiform-time-windows-pretag",
        manifests: &[],
        archived: &[(
            "served-payloads.json",
            "2be7e5cf50b6a90f6e5424bc2456b09b72fecbc3805cb8d352ec51ebee96f536",
        )],
    },
    Pin {
        dir: "charge-allowance-v1",
        manifests: &[(
            "SHA256SUMS",
            "c30625a21ae9a50a323ece6bc87066d37fec436b8029f15cf4a9b2e4d0935ffb",
        )],
        archived: &[(
            "README.md",
            "51f6a8c0b2b4a4d780b059fc832a12220a4bd8bf9023057e405283f51ed7222c",
        )],
    },
    Pin {
        dir: "charge-basis-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "15a52594a48253cb70ca6c6d9b8591093d646f0e9b653ab730636069b1300376",
        )],
        archived: &[(
            "README.md",
            "2df7d3e5b9db29827d1fc88a51e73e9bfdffba61ef0d3d284f878978924b8d35",
        )],
    },
    Pin {
        dir: "thalamus-server-marker-display-v1",
        manifests: &[(
            "SHA256SUMS",
            "80f39f15d9870add617e9cd9c27b24f2957831affc2470aaca5d42f19bd170ee",
        )],
        archived: &[],
    },
    Pin {
        dir: "catalog-github-skills-v1",
        manifests: &[(
            "SHA256SUMS",
            "319b241d994d0e22efd9ee08b535ffbf26f14e542fffaca70e0a0aaed44a3551",
        )],
        archived: &[(
            "README.md",
            "13323ca1588e9b8c0983e1c77ceda5ee14bac1f1d90f84f83ba51ffb71212c5a",
        )],
    },
    Pin {
        dir: "analytics-allowance-v1",
        manifests: &[(
            "SHA256SUMS",
            "51e57f7e2c9e1fb2a08c52b71e1540e82c44a82fe8017d943b609c90bd805b29",
        )],
        archived: &[(
            "README.md",
            "6006632abe606bdc364935343ce11e063bf5c6fd592d0fad32dd0d2732abe885",
        )],
    },
    Pin {
        dir: "analytics-fleet-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "91e3139099d72ba321fae4c037f859a0c37ac66763a6b768158541ebb643f33d",
        )],
        archived: &[],
    },
    Pin {
        dir: "analytics-fleet-v1",
        manifests: &[(
            "SHA256SUMS",
            "3e9b8bd9bf727103c617632280fd3029df077bc9781ea59bd9a946286dead441",
        )],
        archived: &[],
    },
    Pin {
        dir: "awaited-work-approvals-v1",
        manifests: &[(
            "SHA256SUMS",
            "b35bb74b2a95a5c4cb539a95b4da682cd4575bc81d31ce8ed644e3dd3a101814",
        )],
        archived: &[(
            "README.md",
            "822e952b9a4ac6e1ecc6303c4ed3bb06bdabca68480735b7048291e0c7a2cb2b",
        )],
    },
    Pin {
        dir: "awaited-work-approvals-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "8df2ddb90ce625a293bc49205c709725f217a5f47cbbb342594b60f2d5d6b017",
        )],
        archived: &[(
            "README.md",
            "3b336e1b9f9c7a8d04511d3f66288f7082d145ccb7b0f938a36023db4f86ef05",
        )],
    },
    Pin {
        dir: "awaited-work-media-v1",
        manifests: &[(
            "SHA256SUMS",
            "039ad48e7713580481bc262922fe835d1a22c093caed1a2103d81556969dd5fa",
        )],
        archived: &[],
    },
    Pin {
        dir: "avatar-blocked-face-v1",
        manifests: &[(
            "SHA256SUMS",
            "0b1646a9c5751b161a4ea57c79db78f56adc337be33cac24cd29c6e9282f1678",
        )],
        archived: &[],
    },
    Pin {
        dir: "plexus-tool-views-v2.1",
        manifests: &[(
            "SHA256SUMS",
            "1c9cdfb28731648af2755d7b3dbc848ebf43a81fb871718fcaa5ffff33a8a8d0",
        )],
        archived: &[(
            "README.md",
            "2da40fc6f883710cdb205a7e8979f052ea69cc4d9a3ffc7eb5c57c43f8a4c66e",
        )],
    },
    Pin {
        dir: "web-search-card-wait-v1",
        manifests: &[(
            "SHA256SUMS",
            "4dbd076976791773e51d5c8c4125f5534eb2e6b1bfe16fbc2dd1138f55e9fbf0",
        )],
        archived: &[(
            "README.md",
            "b66e95fae46982ba4a60ebd42d6c6469cb1f351e2cb25d033c8166160967bba8",
        )],
    },
    Pin {
        dir: "plexus-tool-views-v2",
        manifests: &[(
            "SHA256SUMS",
            "3f02331fcd38a671decf21f285605cacc868cce49581db608aab87c767aaafd5",
        )],
        archived: &[],
    },
    Pin {
        dir: "chat-words-v31",
        manifests: &[],
        archived: &[
            (
                "chat-call-words.json",
                "86932c6a78afe28799418583189288df1b42c9857d92348215d4e9e2b1ecd271",
            ),
            (
                "chat-call-words-record-over-start.json",
                "8c392a9eef02bff00ca2b5f03757e890067bdc765011f3d339e771941e470795",
            ),
            (
                "chat-moving-line-running.json",
                "d2311d090717ab0569e2c147cb425b29282f569f073d4bc247d569458cd9f25b",
            ),
            (
                "chat-moving-line-thinking.json",
                "637012387d1122955a4cada84107329b63d2015027fac4f0b892c77971c28a34",
            ),
        ],
    },
    Pin {
        dir: "occipital-open-callout-v34",
        manifests: &[],
        archived: &[(
            "reply-open-callout-streamed.json",
            "5721068180cc89f96d238885d50a86a21b6126fe48dc7f768b0f9fd7a8c927fb",
        )],
    },
    Pin {
        dir: "occipital-template-rows-v29",
        manifests: &[],
        archived: &[
            (
                "template-page-read-failed.json",
                "9380c7195b7772552f25cb26a6f19e98868c55c7ac84ccb6c2d8b9c1f355a6b6",
            ),
            (
                "template-page-read-pending.json",
                "252fcee139820c9f9314ef7f0fd023d2df42fd1647903f58a86e283148e5b9f0",
            ),
            (
                "template-page-read-ready.json",
                "1e2725cf3bc526224fb7bf17ef069ce2a0aeb0f7643608f19955c64f20806c9d",
            ),
        ],
    },
    Pin {
        dir: "mc-context-states-calls-v1",
        manifests: &[(
            "SHA256SUMS",
            "5e1731829dbd0fd7ebfc93b7e2d85fdae9753d9084f4608bb7b70230ed21876e",
        )],
        archived: &[(
            "README.md",
            "84a781a4f4d3d7bed8a59bd3a257ece60e85ada07adb45b8a780411b27841f3b",
        )],
    },
    Pin {
        dir: "occipital-template-rows-v28",
        manifests: &[],
        archived: &[
            (
                "format-page-fact-json-number.json",
                "e858b7193edd691c795653d38d98742a8d6c4ec3dc979c49af09004d741ec6e3",
            ),
            (
                "format-page-fact-list.json",
                "438197523f44f269f8ce375b19f7fb24b565b890254bd61b838ab3ff93fc769c",
            ),
            (
                "format-page-fact-text.json",
                "89d77e4fcf95892074f4d67b3997db7f494c5a02da7794cd774689dfc467ff89",
            ),
            (
                "format-page-fact-title-left-out.json",
                "fd2c3b1cd65054fd24fc9d870a3634da5a0934092f770847fe84fb22ed1d7c2c",
            ),
            (
                "format-page-fact-title-with-detail.json",
                "22b9a09179f7c1af223b8ad71244303e3f66bae0942f16ffd757e8e05093c35a",
            ),
            (
                "format-page-fact-tree-number-bytes.json",
                "04ef3aad754177346085c9b21bc698e04261a66087f80221617bef647027b18e",
            ),
            (
                "format-page-fact-tree-number-count.json",
                "c7dd9262b254ea0bcb166e19bc7a8185677f7352df3919651f945f8b8c2349c6",
            ),
            (
                "format-page-fact-yes-no.json",
                "ef790d6d4d0673f29c3a746fbc96026906226afbbcf52c3b41ea6ee77b491775",
            ),
        ],
    },
    Pin {
        dir: "occipital-template-rows-v25",
        manifests: &[(
            "SHA256SUMS",
            "5b6bbf50362c1a6fd49df41d8902d0a114c8ec3af57ebf894f62c89bc60cd87d",
        )],
        archived: &[],
    },
    Pin {
        dir: "updates-v1-0.25.69",
        manifests: &[(
            "SHA256SUMS",
            "95e9db346e81840b47d8cba9c997c91d9cd5a25c824ba2c973720aeead38209b",
        )],
        archived: &[(
            "README.md",
            "12dab6a1c1240f47f8e22b630a943b242d3b54589240b23e42e3c66b2d794fcd",
        )],
    },
    Pin {
        dir: "updates-v1",
        manifests: &[(
            "SHA256SUMS",
            "a4bb4d5e953c72a9788f8bad3b16ee3376e63716fccee97fb6d60c262effa79d",
        )],
        archived: &[(
            "README.md",
            "e50f95153f28060bfed28fb363fea985e131e86636d9fd59eddf9e2276a8c83b",
        )],
    },
    Pin {
        dir: "agent-configuration-v1.10",
        manifests: &[(
            "SHA256SUMS",
            "1187e01546084730044bd8e434a11c78def60cf8d4ce6e77a901a8791baf07a7",
        )],
        archived: &[(
            "README.md",
            "6d97f6e8d120449a10e419ebe5ec9262a9059b7fd5d145176ea3190c9825b3dd",
        )],
    },
    Pin {
        dir: "agent-configuration-v1.8",
        manifests: &[(
            "SHA256SUMS",
            "a0036ceaf2e5eaceee20f7f4a45f40d396e64ff8d5e9cf438a8720da85ecd136",
        )],
        archived: &[(
            "README.md",
            "c9c7249b73d41054bf5a8d02295557533918032ff8769ea6c0059fce0aa17dad",
        )],
    },
    Pin {
        dir: "board-wait-root-v1",
        manifests: &[(
            "SHA256SUMS",
            "2c5ee6f6beffbeabd6b99b0021f843d4d2f654dd3d0fd586c08e9303d62819a3",
        )],
        archived: &[(
            "README.md",
            "c7bf607ed401e2943bdf91527100b2d574ee493e27250d17c14b3be65e0fb765",
        )],
    },
    Pin {
        dir: "agent-persona-v1",
        manifests: &[(
            "SHA256SUMS",
            "71a6ad104ff11d5207cc9e07986c1618f52c946b81e8ec143fac322e14dbed98",
        )],
        archived: &[(
            "README.md",
            "e8a2bc2771a0cc684875fd44fd3a71b10da1e4d1349480a9d896eba29b22a137",
        )],
    },
    Pin {
        // The reply of a Fonso whose new shared instructions wait.
        dir: "agent-persona-v1.5",
        manifests: &[(
            "SHA256SUMS",
            "3059fd36873f19e4c3f97266564b25a790f240a6d3903b7a548cb75b426b7da0",
        )],
        archived: &[],
    },
    Pin {
        // The same set at a later tag, whose private personas name their version.
        dir: "agent-persona-v1-hire-app-v1.13",
        manifests: &[(
            "SHA256SUMS",
            "d39edab004adebac31aaf946260b8f5147681bbcfc5eb0efa34a986edf930708",
        )],
        archived: &[(
            "README.md",
            "bbc278f22788cdf909f52db68f235e25cb07584ca35ce69ec40b4321c4e44d47",
        )],
    },
    Pin {
        dir: "hire-app-v1",
        manifests: &[(
            "SHA256SUMS",
            "3ceae8cf783c0652876beb5124adec6966541b932c616ac68454bc298339960b",
        )],
        archived: &[(
            "README.md",
            "14e4508fd375735b8fd456ef749bfc30503b9fed1dd5c5522d18b0ea6521efcb",
        )],
    },
    Pin {
        dir: "hire-persona-v1.10",
        manifests: &[(
            "SHA256SUMS",
            "19e2cbe1d6882055864ffab18f652b819a3b444f68a8b95136e4453f1b498edf",
        )],
        archived: &[
            (
                "README.md",
                "1ab504d270c168fe1740bf483e6fa3641d61d81e8ffcce11a19318e781a5a9a3",
            ),
            (
                "private-dependency.json",
                "a04dfb00c3fc6780a8fb44c46f5ac2940424cb0b1b10ac9f3ebf80711855dc2d",
            ),
        ],
    },
    Pin {
        dir: "catalog-consumer-replaces-v1",
        manifests: &[(
            "SHA256SUMS",
            "07dc3d7b9d623598457d95737490dc33df78f8a7850d8de0142274c541e47db3",
        )],
        archived: &[(
            "README.md",
            "d9d1eed91ea978a9a016967a6fec31c7b0df684e1c64ddf5239f92d39ef5d9a0",
        )],
    },
    Pin {
        dir: "plugin-review-v3.2",
        manifests: &[(
            "SHA256SUMS",
            "ae7da613298640644a39c0babc10c40ef8215d071d33383c7c8a3927c1003069",
        )],
        archived: &[],
    },
    Pin {
        dir: "plugin-review-v2",
        manifests: &[(
            "SHA256SUMS",
            "cd0f65a8d7d7867edcee0aac99e9a4f65e3ce8291d4b7991f4d5fde838518db5",
        )],
        archived: &[],
    },
    Pin {
        dir: "persona-flows-v1",
        manifests: &[(
            "SHA256SUMS",
            "a072d9fd675b736ea5452d3371f2e24fa4516644f40285f071894416725d6268",
        )],
        archived: &[(
            "README.md",
            "c9c598617c1651bea160ecb0860a180819b24b3b629539f67675d5d1ed44f3b0",
        )],
    },
    Pin {
        dir: "persona-flows-v1-1226-pretag",
        manifests: &[(
            "SHA256SUMS",
            "cb299e3f9bc46eaca499a1c6935c21521c9d4b0f57aa2897d883e813fcd547ab",
        )],
        archived: &[(
            "README.md",
            "6b2f9f4f8eef63cba1dfdda61a97ebe96896d229ba2fa4e2ff87e352350d4c7c",
        )],
    },
    Pin {
        dir: "quick-session-rename-v1",
        manifests: &[(
            "SHA256SUMS",
            "8d8fa0b1f64900449c81d1a618ea2a106183a178a21a23ff8e445fdfb7eea8a7",
        )],
        archived: &[],
    },
    Pin {
        dir: "quick-sessions-v1.4",
        manifests: &[(
            "SHA256SUMS",
            "6e111fb4b50d003f2478f8ea81a0bdf2a47c9a916cff3bac0ff13d72418cb3c4",
        )],
        archived: &[(
            "README.md",
            "02fa555bf04d45342869f8909cf08ba730730b527f8646935ad660cc39953a43",
        )],
    },
    Pin {
        dir: "session-personas-v1.3",
        manifests: &[(
            "SHA256SUMS",
            "d2b8e42bf906e9b0956a5a26c8c83eeddab8a4923dd37816ad8a7741334ca89d",
        )],
        archived: &[(
            "README.md",
            "93769b3d0ce7696189724693eef3a77d48fa082b4a3ad2399fccc3cf179f30b6",
        )],
    },
    Pin {
        dir: "persona-authoring-v1",
        manifests: &[(
            "SHA256SUMS",
            "04e35ff0c040029582ed597df24c4c41e8dea6255696046cd100b3e62547df10",
        )],
        archived: &[(
            "README.md",
            "79d8859f4abd3d260e469436db391a2cdc50bf01572efd3fd2a38f3a724db4cf",
        )],
    },
    Pin {
        dir: "fleet-status-v1",
        manifests: &[(
            "SHA256SUMS",
            "2260fbe22a61d1c545e3c4d9c70b59a35a67b1cd9a2dbef5e5d3bedd5101d46e",
        )],
        archived: &[(
            "README.md",
            "2827fef451720394be35c619b93f91eedd54819308f62477ddabaec8279f8aa0",
        )],
    },
    Pin {
        dir: "plan-change-view-v1",
        manifests: &[(
            "SHA256SUMS",
            "63406256074df712739fb4e583efd49a8e69a5efc832fd0726d2397aa1ac7c97",
        )],
        archived: &[],
    },
    Pin {
        dir: "settings-declaration-v4",
        manifests: &[(
            "SHA256SUMS",
            "c7058dac6b0d4410687eb4364b6196b4227b866b466463c3ada06970965290c1",
        )],
        archived: &[],
    },
    Pin {
        dir: "agent-move-v1",
        manifests: &[(
            "SHA256SUMS",
            "19f6b37ac146a3b4d181d75087940391e4306977e8e15a092a1c02ec043993ec",
        )],
        archived: &[],
    },
    Pin {
        // A computer whose spending record can't be read.
        dir: "budget-fleet-v1.6",
        manifests: &[(
            "SHA256SUMS",
            "3783918671aff3f7907c253ed6b265bff63aee50156b7d3ac06147b6b46605d2",
        )],
        archived: &[],
    },
    Pin {
        dir: "budget-fleet-v1.4",
        manifests: &[(
            "SHA256SUMS",
            "b241cb640f71ac657dd66c3ee25a9cf7e4d0bf97408d6d924e32ac5d076b83b5",
        )],
        archived: &[],
    },
    Pin {
        dir: "budget-fleet-v1.3",
        manifests: &[(
            "SHA256SUMS",
            "252af76a0a7d427dee8119067274e3004d57c3155893b3cce092e585e66c8dee",
        )],
        archived: &[],
    },
    Pin {
        // A chat that waits for its next message.
        dir: "mc-app-read-waiting-v1",
        manifests: &[(
            "SHA256SUMS",
            "f99e6e58a5fdb16c0a8bf3e6c73e62b467dac9feba98b89cd0cb37925f34f780",
        )],
        archived: &[],
    },
    Pin {
        // A chat without a model for summaries, or whose spending approval changed.
        dir: "mc-app-read-summarizer-cause-v2",
        manifests: &[(
            "SHA256SUMS",
            "13450668d5c31041bcdac5b16ff6c3c99f9a027a9010759dbb467dd077c2addf",
        )],
        archived: &[],
    },
    Pin {
        dir: "mc-app-read-summarizer-cause-v3",
        manifests: &[(
            "SHA256SUMS",
            "343d393652177966b76e09af1b523ea6cbcf92cf3defa53114bf57150194c3b5",
        )],
        archived: &[],
    },
    Pin {
        // Several projects registered after one check of the person.
        dir: "project-register-many-v1",
        manifests: &[(
            "SHA256SUMS",
            "f9392ba61d224e8db4d3340280f47360e5c2a1081da0f5dcdf3378672c1e0405",
        )],
        archived: &[],
    },
    Pin {
        dir: "project-folder-v1.4",
        manifests: &[(
            "SHA256SUMS",
            "0f25f435acf41393399b2dcff90d643a9f58d41bfb035c8ca2c0301e5ab91437",
        )],
        archived: &[(
            "README.md",
            "8c66c2908d38fc883ee04c3914b3cbac61d752283803ee94a66c509eee4025a8",
        )],
    },
    Pin {
        dir: "github-picker-v1",
        manifests: &[(
            "SHA256SUMS",
            "3f602163ca18b2b9c84c7ebe63d7795bcc42a97e6f3b86ff433537f2aa1c75d4",
        )],
        archived: &[],
    },
    Pin {
        dir: "budget-unknown-payer-v1",
        manifests: &[(
            "SHA256SUMS",
            "c0911e0d6df81c7f86437a863b8e693e777d2ad2f0876527b282cb8459f9df0e",
        )],
        archived: &[],
    },
    Pin {
        dir: "budget-media-v1.6",
        manifests: &[(
            "SHA256SUMS",
            "92a1de91adf6f59e3505de8fc1cc5bf83fca94d435b94965ce94f62ed02788a0",
        )],
        archived: &[],
    },
    Pin {
        dir: "runner-head-flush-v1",
        manifests: &[(
            "SHA256SUMS",
            "04b73258aac51d24c7e1772ec697b5fd2a0440b92573cc2078b75179e1dde03a",
        )],
        archived: &[(
            "README.md",
            "cf74c4f20d700d5b5076d8177b2726c0c87024ff52a13037eef7c474570bd753",
        )],
    },
    Pin {
        dir: "phone-uploads-folder-check-v1",
        manifests: &[(
            "SHA256SUMS",
            "3e40d6f7764c0a9836064a84348641fc846ec904eed344692f400afbb432ab80",
        )],
        archived: &[(
            "README.md",
            "921468306e9b847004fdf80d3f966f023a0c7f6a9fd378702cac6d3d48c90d10",
        )],
    },
    Pin {
        dir: "phone-uploads-prompt-v4",
        manifests: &[(
            "SHA256SUMS",
            "6ebbd45818834496fc80794c1562841ea6986e593a2ee92171eb7a540e92bab5",
        )],
        archived: &[(
            "README.md",
            "e5494dccf2c026b8319ba529adc9c95a42c200978637d729a5ce8e21453849a9",
        )],
    },
    Pin {
        dir: "phone-uploads-held-v2",
        manifests: &[(
            "SHA256SUMS",
            "f61e941d6b2d7799e9702507dff7c8dd0abcf745a14f3ca268e63b58487a67d9",
        )],
        archived: &[(
            "README.md",
            "01709ae9624c3b64b88a5021575a85e443b79b86102cd0c27927f0b47a7bd328",
        )],
    },
    Pin {
        dir: "phone-uploads-files-need-text-v2",
        manifests: &[(
            "SHA256SUMS",
            "859fd5d44f049cc90c8f6ceeafbda1e862d24592b0b62a775ac60ce9ed46c34c",
        )],
        archived: &[(
            "README.md",
            "1164c358db555e391b05e6ca0fbe774e84979ac825917d05ffb9e9e244f8010c",
        )],
    },
    Pin {
        dir: "phone-uploads-not-permitted-v2",
        manifests: &[(
            "SHA256SUMS",
            "d801cd5f5b956d063eaf07c43850fed255c6409e18fa3261b16d4202217d66d3",
        )],
        archived: &[(
            "README.md",
            "9d581e05e6efe4bf6d5c47fa48f9f227032bba82d5547743acbf1d5f42362482",
        )],
    },
    Pin {
        dir: "phone-uploads-video-v2",
        manifests: &[(
            "SHA256SUMS",
            "1b720192988c2057a27fc61af1a5469528cbed9686568ac423bc132886443d48",
        )],
        archived: &[(
            "README.md",
            "88278bcac83c36329029638fcc44b0a6cdaca84f78a401e1c105072b8ac7c80a",
        )],
    },
    Pin {
        dir: "project-pack-v1",
        manifests: &[(
            "SHA256SUMS",
            "a17d998e8ea70b4978de68468a3ad95503845dd4f3858830ef64bef0b1e78d2a",
        )],
        archived: &[(
            "README.md",
            "6b8ee9f10b25d03f63ff5ce5753cad5db54a7649a1103b11b514e95d9ebec655",
        )],
    },
    Pin {
        dir: "fleet-record-status-v1.2",
        manifests: &[(
            "SHA256SUMS",
            "47a82632930604ab553afde1043eb2fd04d0eca6dddf43246e17514cb7f0f9e3",
        )],
        archived: &[],
    },
    Pin {
        dir: "fleet-setting-publish-v1.3",
        manifests: &[(
            "SHA256SUMS",
            "3f0e1e45784bc5a656e1768b9083f4d10e0b29228cd552bfd0cb46ac9dc4eb65",
        )],
        archived: &[],
    },
    Pin {
        dir: "session-cards-v1",
        manifests: &[(
            "SHA256SUMS",
            "40cc6d6100c6614322528de73536bc55f5304e4add5a9984731ae25079643c8e",
        )],
        archived: &[],
    },
    Pin {
        dir: "settings-declaration-v2",
        manifests: &[(
            "SHA256SUMS",
            "4ec6c9ec9be3953c222120844eacc621e0fbbcec768800354b11244fb3e3dd62",
        )],
        archived: &[],
    },
    Pin {
        dir: "usage-runs-v2.5",
        manifests: &[(
            "SHA256SUMS",
            "3997435aa75a7b8de887dbe0c866e4e9e1df79b0f01606fa826f232c4d7a93c4",
        )],
        archived: &[],
    },
    Pin {
        dir: "usage-runs-v2.4",
        manifests: &[(
            "SHA256SUMS",
            "8f38fa986fb58172f6bda0c3499f6324ac176328d2d44ca5180efe4344ce3106",
        )],
        archived: &[],
    },
    Pin {
        dir: "usage-runs-v2.2",
        manifests: &[(
            "SHA256SUMS",
            "cdf86c5f5c3b762e22e249cbf6a72dfb06688747e82f072f037d18d77c7916b6",
        )],
        archived: &[],
    },
    Pin {
        dir: "usage-runs-v2.1",
        manifests: &[(
            "SHA256SUMS",
            "6bbdf9e7a99cc865a5f69b1517d273221a1ce877ce14ae90980b461a34b2fb9c",
        )],
        archived: &[],
    },
    Pin {
        dir: "usage-runs-v2",
        manifests: &[(
            "SHA256SUMS",
            "6038cae8f694d06123b6731d7c64ec3d15dafc729175eb8ffdb2aeae376f6d32",
        )],
        archived: &[],
    },
    Pin {
        dir: "token-key-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "3d470fffdcf696b0525881d5185829f59152dffef409d4eb075783134c26e30d",
        )],
        archived: &[],
    },
    Pin {
        dir: "budget-media-v1.5",
        manifests: &[(
            "SHA256SUMS",
            "02c57ce0bd9d9eb784c39397ac386887b35f4fa31237a7d1cd932a7546031c35",
        )],
        archived: &[],
    },
    Pin {
        dir: "mcp-signin",
        manifests: &[],
        archived: &[(
            "login-providers.gateway.json",
            "cb7ea9b6d8f1907d37eaef52e5e1887b3747da47e876f027f191d236cc3d3eb8",
        )],
    },
    Pin {
        dir: "budget-media-v1.4",
        manifests: &[(
            "SHA256SUMS",
            "6da6bd6c4fab17a6af128cf90be6182cb3576d4c9252c06ece25bbbf98ee2c61",
        )],
        archived: &[],
    },
    Pin {
        // The Catalog and Add Server scenes still use this snapshot.
        dir: "connections-app-v1.13",
        manifests: &[(
            "SHA256SUMS",
            "9a8ea2f1b0c06a0a1431903d339fc2b97edb104b4334a5ef640f2ad0640f618c",
        )],
        archived: &[],
    },
    Pin {
        dir: "connections-app-v1.17",
        manifests: &[(
            "SHA256SUMS",
            "edafbe5ffac3cb5ae68843337a037cf258fb1f5591bc484816232781edc4c8e3",
        )],
        archived: &[],
    },
    Pin {
        dir: "person-action-rules-v1.10",
        manifests: &[(
            "SHA256SUMS",
            "21917c3dcd3c23885d65c9fb6e8d06e33777e06967425167baa27304fce0b7ad",
        )],
        archived: &[(
            "README.md",
            "2c6cd64588918fb894082fac73346907fbca7f569f368f11a637b11a9a9fec60",
        )],
    },
    Pin {
        dir: "mcp-remote-key-v1",
        manifests: &[(
            "SHA256SUMS",
            "cceca88b626cce0afc1c8e1b02a1ff890e1ef10124af2abef9770e43374645e8",
        )],
        archived: &[],
    },
    Pin {
        // The Add Server scenes still use this snapshot.
        dir: "connections-local-mcp-v1.2",
        manifests: &[(
            "SHA256SUMS",
            "96849b9c4fb32bc41cc6d4ad5e1484d8ed8f815beac9ddcc3ae05d0d21c281f7",
        )],
        archived: &[],
    },
    Pin {
        dir: "connections-local-mcp-v1.6",
        manifests: &[(
            "SHA256SUMS",
            "3d3da61eecfd563357aa4c3274927cc1c977964c44aded9c4d8490db3dd9f447",
        )],
        archived: &[],
    },
    Pin {
        // The Subconscious tag connectors-local-mcp-v1-v1.0.
        dir: "connectors-local-mcp-v1",
        manifests: &[(
            "SHA256SUMS",
            "f4ddba5236cd6d8f7a07563ec19dcbe3459571f9ccddcdd1e1d1efe6bca22cd4",
        )],
        archived: &[],
    },
    Pin {
        // The Subconscious tag mcp-server-entry-v1-v1.3.
        dir: "mcp-server-entry-v1",
        manifests: &[(
            "SHA256SUMS",
            "6b38c5cd169855d1bc89a7d319c9bcbbdcfa9312051a026fe1a11e13f6ae02da",
        )],
        archived: &[],
    },
    Pin {
        dir: "connections-app-v1.4",
        manifests: &[(
            "SHA256SUMS",
            "93cc7fcc8f66bb4c9a5cd4871990fe23ca5f3209b053a4287d0d64f254772521",
        )],
        archived: &[],
    },
    Pin {
        dir: "permissions-deny-revoke-plexus-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "be5c0611d1669659eee4ec53fa8ecbcd30e654138f541c20eafb6ee2e8e92724",
        )],
        archived: &[(
            "README.md",
            "5694b2a5dad6cef6fb1565c3e9266249afa152c303cb991467cd9f28f0bb9607",
        )],
    },
    Pin {
        dir: "permissions-deny-revoke-v1",
        manifests: &[(
            "SHA256SUMS",
            "ba1c3b67ec1746249355b865ac244db9217396c98b81881d244386a486a1ab4c",
        )],
        archived: &[],
    },
    Pin {
        dir: "permissions-github-links-v1",
        manifests: &[(
            "SHA256SUMS",
            "2a2f3e3718bda23e738370f76341ae46c23bd82424a8a21ac9468bd07b9350fe",
        )],
        archived: &[(
            "README.md",
            "c28228c5650c2daf90ab999d07ff67bd8168d04d209ab5cb27ea34d977a744ef",
        )],
    },
    Pin {
        dir: "permissions-linked-rows-v1",
        manifests: &[(
            "SHA256SUMS",
            "319d238814d630beb6edb619e722cbb26b4524db5336b2d5343c49d08d31d6f6",
        )],
        archived: &[],
    },
    Pin {
        dir: "permissions-entry-row-v1",
        manifests: &[
            (
                "SHA256SUMS",
                "1447b00b670fdaacf65f02eeab1bfb4887b0e0d9c50952be2da299408a57a2f9",
            ),
            (
                "inputs/SHA256SUMS",
                "81a6c3bdc26f098ae12923c200667a045d3715876f1c9267dca8f868716cc521",
            ),
        ],
        archived: &[],
    },
    Pin {
        dir: "permissions-fleet-v1.7",
        manifests: &[(
            "SHA256SUMS",
            "55111c8a83dec772fad98c71971f6357dc7243a0ddf6cb80d25aa36dff686631",
        )],
        archived: &[],
    },
    Pin {
        // Agent Coordination's tag of the same name, at ad7e0ca293.
        dir: "held-for-module-v1",
        manifests: &[(
            "SHA256SUMS",
            "7a8025c5080767a833d7140b87e5a9deb7826ada530427d569a43dd3f9c9439a",
        )],
        archived: &[],
    },
    Pin {
        // Agent Coordination's tag of the same name, at ad7e0ca293.
        dir: "module-hooks-permission-v1",
        manifests: &[(
            "SHA256SUMS",
            "fec2d82a6ff5a3e1dee49186a41405edb9d3e8651fd85cd0814d385168c363bc",
        )],
        archived: &[],
    },
    Pin {
        dir: "permissions-installed-module-v1",
        manifests: &[(
            "SHA256SUMS",
            "ff750b8c6bd41c0f6b8355029941aad93cacb42c0f8ce0f82d8d8877fa8036d1",
        )],
        archived: &[],
    },
    Pin {
        // Approvals tag permissions-secret-fleet-served-v1.1, commit 2c02d25.
        dir: "permissions-secret-fleet-served-v1.1",
        manifests: &[
            (
                "SHA256SUMS",
                "8da26f486394542a5de1ce2f6e38b97cef962ba9d3496cd8079acd77ef4bd0a5",
            ),
            (
                "inputs/SHA256SUMS",
                "243c57bfe1d486d86ccb54e80923689ce4f2bb2aba7ce411c54651e2a4d02461",
            ),
        ],
        archived: &[],
    },
    Pin {
        dir: "catalog-browse-v1",
        manifests: &[(
            "SHA256SUMS",
            "179eba4b4663a47d78542617aa8645b13273fd5395b93d18921013e0b40094f9",
        )],
        archived: &[(
            "README.md",
            "ac617b8d96a44589230e7c96941c5f85356dd5dc8b89795daa88cf095a021c0a",
        )],
    },
    Pin {
        // The catalog service's samples after `catalog-browse-title-v1`, with
        // the package icons.
        dir: "catalog-browse-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "7eceffa58b07d5d3f96c31a619d681a8f8492260c1a7711ba03c71616ed8abfd",
        )],
        archived: &[(
            "README.md",
            "ca744446fb97213d8ce70db5fae1b82fb2020ad84423c3e9bd81ecf57328a62f",
        )],
    },
    Pin {
        dir: "ability-access-v8",
        manifests: &[(
            "SHA256SUMS",
            "ee3be20a9c98332e6e6f56ec30830461b7c025d303af97a919e2bf472ab20852",
        )],
        archived: &[(
            "README.md",
            "24457fcedc4541a0c2ee37e0730ba32f14c7c204d4c46c3fa7d266288dabba77",
        )],
    },
    Pin {
        dir: "catalog-install-review-v1",
        manifests: &[(
            "SHA256SUMS",
            "93d78922109cc54e4c71e44a49153ea008238147a89ba41f589b0eacb9cba10e",
        )],
        archived: &[],
    },
    Pin {
        dir: "catalog-flow-view-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "b3f33144bf09e91de4f6dc0580d7b3fcd8299034aa2772bdf22b67b29f71f6a5",
        )],
        archived: &[],
    },
    Pin {
        dir: "catalog-flow-view-v1",
        manifests: &[(
            "SHA256SUMS",
            "729311e45895643f73706698280c3927505722cf934c728148c0133965d299aa",
        )],
        archived: &[],
    },
    Pin {
        dir: "project-relocate-v1",
        manifests: &[(
            "SHA256SUMS",
            "f16a496620b855a28c52323a59fea305a84957dc254354b9bf8a1b7d0f2104e1",
        )],
        archived: &[(
            "README.md",
            "8cbd4f0259f2cc9084283c84a09cd7a777d451e8ab1366ecd9950e8a4aae36dc",
        )],
    },
    Pin {
        dir: "project-removal-v1",
        manifests: &[(
            "SHA256SUMS",
            "b307582532712d79d0f1d7ddd72b837997deab4f13cea6c0fd1931350c16169f",
        )],
        archived: &[(
            "README.md",
            "4617104f933a1a34fe95418bfea5c8b36e50044643273a641d3764357ec71b1e",
        )],
    },
    Pin {
        dir: "project-remove-v1",
        manifests: &[(
            "SHA256SUMS",
            "84b7acbba895073e86e6a7855afed100edabf12dd660f28d411bafd41e0a1faa",
        )],
        archived: &[(
            "README.md",
            "1978b5833e759332174fe0a87a5db12f7d0aac87a90277aaa91c89c981f9e181",
        )],
    },
    Pin {
        dir: "catalog-publish-scopes-v1",
        manifests: &[(
            "SHA256SUMS",
            "fbf42c7e3e0143bc8dc0da104e0492b99e81cddab0fb30853379e52e52e02297",
        )],
        archived: &[(
            "README.md",
            "05b5ce4d3f7f8d1d327fa737bbfdd3b4536153d9fe5d85f115b67290e534a30c",
        )],
    },
    Pin {
        dir: "catalog-release-v1",
        manifests: &[(
            "SHA256SUMS",
            "b9d46913a3de280fda3c0eb5138415799ed0cd626918d6badaede8a152dfb0f7",
        )],
        archived: &[(
            "README.md",
            "f2ea53a6f0a82f4854dc2e7b43ac2f04b7f3ee0229dab82aac5b61d497a9fc95",
        )],
    },
    Pin {
        dir: "catalog-review-v2",
        manifests: &[(
            "SHA256SUMS",
            "1302aefa2a3d29ea75f3c7554fb060bb922c87261057b56532685ee1e32fb619",
        )],
        archived: &[],
    },
    Pin {
        dir: "catalog-hire-v1.8",
        manifests: &[(
            "SHA256SUMS",
            "25f2db486f2f164c49323184cbecf4fbc2cfa3b22d9e65d4a987c931abd28f6e",
        )],
        archived: &[(
            "README.md",
            "63b0b2c70c8616cd0fecb873879774915cc2b1d46b3e778c542c33f4d2d5a02d",
        )],
    },
    Pin {
        dir: "catalog-installed-v1",
        manifests: &[(
            "SHA256SUMS",
            "c2da1643b8160a8db6ac595fce4da8080ee5916b4472afbe78882ddb7d12d8f0",
        )],
        archived: &[],
    },
    Pin {
        dir: "catalog-installed-v1.11",
        manifests: &[(
            "SHA256SUMS",
            "9ac1694db8429061f76db7a28e96b08a076380380f39fe47ac512831c299cdd5",
        )],
        archived: &[],
    },
    Pin {
        dir: "harness-switch-targets-v2",
        manifests: &[(
            "SHA256SUMS",
            "dba6c50601f54e898c60fe78b05fa80019a9840c42fc98acffcc7368ed9ab380",
        )],
        archived: &[],
    },
    Pin {
        dir: "harness-switch-app-v2",
        manifests: &[(
            "SHA256SUMS",
            "accdfc67697892df5d00c799fb327a0d34b49f40b445d0168ff3d38f4fd924cf",
        )],
        archived: &[],
    },
    Pin {
        dir: "harness-switch-targets-v1",
        manifests: &[(
            "SHA256SUMS",
            "d85a96724cad12351fa0c7ca31812e0cd645c9ef00991415339f60efb5da2a66",
        )],
        archived: &[],
    },
    Pin {
        dir: "folder-browse-v1",
        manifests: &[(
            "SHA256SUMS",
            "fade1ac01cbc32c0761dbaa8729f00a1d2962650a4b8544ee51d6b9c0d3d1218",
        )],
        archived: &[(
            "README.md",
            "a82c9eaea029c79ec4617458c3a7d56b4d751437b4e6281b8fe29a41beedd01b",
        )],
    },
    Pin {
        // The persona configuration scenes still use this snapshot.
        dir: "plugin-access-v1",
        manifests: &[(
            "SHA256SUMS",
            "d74b11bfc862a3df15d2270c1eca8b0df6eb06e8c06dfd10148dcb49b38785a5",
        )],
        archived: &[],
    },
    Pin {
        dir: "plugin-access-v1.8",
        manifests: &[(
            "SHA256SUMS",
            "509ef5a4e11adf9a3fb05379ced14de707a73cc7081947bedd55939c59d71f38",
        )],
        archived: &[
            (
                "README.md",
                "e9942e8b2f96c6d59e6e26f939f0ae049c359a1dabdce41d0ee9c5733783c046",
            ),
            (
                "entorhinal/PROVENANCE.md",
                "2c46f042f4e9be6d419eceea0e82e8da41e270d7aaaf82942b53dfea80d908e0",
            ),
        ],
    },
    Pin {
        // Service Connections' re-recorded check replies, before their tag;
        // README.md is pinned as recorded, as no manifest lists it.
        dir: "plugin-access-v1.7",
        manifests: &[(
            "SHA256SUMS",
            "0d4219acc90d24318953fc1a1738d52aef84ac935a4d2196a24796d269f13759",
        )],
        archived: &[(
            "README.md",
            "240ac48954dc36db70c230a85f84fc0310858e8407a938df4804f707be18d361",
        )],
    },
    Pin {
        dir: "flow-install-grants-v2.3",
        manifests: &[(
            "SHA256SUMS",
            "28deec6eaa86fa2fd365da5dc1cced9257a6de1aa6a3a6bb7c150c2d0853e6a8",
        )],
        archived: &[],
    },
    Pin {
        dir: "shared-permissions-by-tap-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "43bac7d413a080b815270716f00011a2d53162ccdda525517a18729fe39d34c9",
        )],
        archived: &[],
    },
    Pin {
        dir: "shared-permissions-writing-v1.1-pretag",
        manifests: &[(
            "SHA256SUMS",
            "aa539ac5b72101093c070690e56f48099b84e22539adb5594861d07991c5ca4e",
        )],
        archived: &[],
    },
    Pin {
        dir: "option-grant-v1",
        manifests: &[(
            "SHA256SUMS",
            "7ee73ba50426369e54fd3103d14e16078d5e62cc2f533561e845d71b5cd4fac8",
        )],
        archived: &[],
    },
    Pin {
        dir: "option-grant-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "d9f99f20042f5a8a87eb09051120bac402042df5fdb1963f3955c73aa5ae155f",
        )],
        archived: &[],
    },
    Pin {
        dir: "catalog-option-grants-v1",
        manifests: &[(
            "SHA256SUMS",
            "b398261cc795d0101e7be8e6cfae1e83c21aadbc1fc87065ed0a1e5215cdcb13",
        )],
        archived: &[(
            "README.md",
            "ce0900d910aceef6c643eb6866fafebbe9aea85d5303541c5462c08cba163852",
        )],
    },
    Pin {
        dir: "permissions-sign-v1.5",
        manifests: &[(
            "SHA256SUMS",
            "af0eb6ee4a89977105fb9ce0a31edbd1abd9db5a91c67e72980e454a4a500b4d",
        )],
        archived: &[],
    },
    Pin {
        dir: "flow-install-grants-v1.6",
        manifests: &[(
            "SHA256SUMS",
            "976a4a5b506d24b35d1e074775e5c1ccec69ca77cfa82769a046c9a4e19486d2",
        )],
        archived: &[],
    },
    Pin {
        dir: "flow-install-grants-v1.4",
        manifests: &[(
            "SHA256SUMS",
            "d8aeb23e894a8e6832d788239f83e7894e8f3250b843627f5d422a8e6fb61b26",
        )],
        archived: &[],
    },
    Pin {
        dir: "desktop-fleet-local-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "4ead48e09a528617638dc936342a5b69b2d52cc966c57048c914f047c9aabc79",
        )],
        archived: &[(
            "README.md",
            "1c7ea5d0eb156bdfd138aa0013ef0c8ce1d3846dfd71c3d4c6aefb16cf560a04",
        )],
    },
    Pin {
        dir: "connect-flow-v2.2",
        manifests: &[(
            "SHA256SUMS",
            "80a4b8e784bc3c035d2062f880eb4a769d0237cd86cc66ba6a5e86737636bb46",
        )],
        archived: &[],
    },
    Pin {
        dir: "flow-approval-grant-replies-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "72be05e69fe76d41eb0f69ca975a0fd94a4dcd4843247b09ef52979e4b513405",
        )],
        archived: &[],
    },
    Pin {
        // Recorded before its tag: what differs when a desktop app changes a
        // login on another computer, instead of the phone.
        dir: "manage-desktop-v1-pretag",
        manifests: &[(
            "SHA256SUMS",
            "c70979ce457312f2dafc5dcc366b721081717c4374ad5f39863ec3c05b96d88e",
        )],
        archived: &[],
    },
    Pin {
        // Recorded before its tag: every `manage.*` request, reply and refusal.
        dir: "manage-phone-v1.2",
        manifests: &[(
            "SHA256SUMS",
            "bd5085817858fde01c145b40ee1c9ad2e838aa976536b41bf2ea1dfc1fe1ea30",
        )],
        archived: &[],
    },
    Pin {
        dir: "manage-phone-v1",
        manifests: &[(
            "SHA256SUMS",
            "ef9e61775912ef74e9657e4c118091d6c73553bd6f5baef765ac736b40366f36",
        )],
        archived: &[],
    },
    Pin {
        dir: "bot-grants-served-v1",
        manifests: &[(
            "SHA256SUMS",
            "cbaabb17008f9d645067fb6d1ded4ac7dea1fa595cece0e95ac6386339f24b8d",
        )],
        archived: &[],
    },
    Pin {
        dir: "voice-message-model-v1",
        manifests: &[(
            "SHA256SUMS",
            "ae493369a13f3d73f6cc23608d84f60cca6c23c51da8076bd2f1fb08e9a36114",
        )],
        archived: &[],
    },
    Pin {
        dir: "engines-read-v1",
        manifests: &[(
            "SHA256SUMS",
            "f3182e9524836e64754615455528471a65188edeba0b80a662eafeefd78f885e",
        )],
        archived: &[],
    },
    Pin {
        // Voice and Media (colliculus) at 819624c, before the tag
        // call-card-v1 is set: the records behind a call's card.
        dir: "call-card-v1",
        manifests: &[(
            "SHA256SUMS",
            "9d09b4de559b0de8dcd78a91a5ffa79ed944bd3e8fba79ef0a244245d902ee07",
        )],
        archived: &[],
    },
    Pin {
        dir: "project-computers-v1",
        manifests: &[(
            "SHA256SUMS",
            "e4122a240ecfe0cedc50a56c1d6caa2498784d577523db124359759a486b5c75",
        )],
        archived: &[(
            "README.md",
            "749e38dc8158385be561a27073392412e55c43c1d768a893a7781ec30574bc8c",
        )],
    },
    Pin {
        dir: "paired-app-actions-v1",
        manifests: &[(
            "SHA256SUMS",
            "a838749bee08a3fc49a6dfa3cd254177add4eb88f54b1d73c0bff620a62f17c3",
        )],
        archived: &[(
            "README.md",
            "2b8a0a6ba2c861acb1f2e68384f8951f90d81d51c151be548b6f5e8ee966080b",
        )],
    },
    Pin {
        // How an app reads a chat's cache history back to its start.
        dir: "usage-cache-steps-history-v1",
        manifests: &[(
            "SHA256SUMS",
            "d273c1f69dd8376a844211a20f9f8d93c2325b9b4d4ad9a599da18e199040a3c",
        )],
        archived: &[(
            "README.md",
            "aa1caefe112c56bac4e1c9591af225c2b71b62a3ac62dad520f5703fd177a9f1",
        )],
    },
    Pin {
        dir: "usage-cache-steps-antigravity-v1",
        manifests: &[(
            "SHA256SUMS",
            "1f0b5e1fdc4b6693c7166ab7057076cf4f4bfba5b6f7b497cac8f30e5d830549",
        )],
        archived: &[(
            "README.md",
            "31836b8e39f7eb90982cf8646346b3a4c24ec42e6bc9ec2c1a0b23a62f689ca8",
        )],
    },
    Pin {
        dir: "usage-cache-steps-estimated-v1",
        manifests: &[(
            "SHA256SUMS",
            "565801a91404b71e5bbab622ef7f14fdc16a5d0292ae65906640f3b8f8ba570d",
        )],
        archived: &[
            (
                "README.md",
                "3e1a4b8d89f8a0223dfaa6fd6966b6d0cd315222b1f5e8c28f6f25f8ff92be22",
            ),
            (
                "SOURCE.md",
                "9c2cd7c98264df184f75123944440a5c58e19a77290484565fd70823742c8b5c",
            ),
        ],
    },
    Pin {
        dir: "usage-steps-hosts-v1",
        manifests: &[(
            "SHA256SUMS",
            "d3644a03c3e63e0cee149ff297f83f59dad129dc5233c0f70f7a23f3428b7795",
        )],
        archived: &[(
            "README.md",
            "4a543746c4cbcd2d1b4be9a75dfcf0ca4068178379bdb562a636bf96279bd302",
        )],
    },
    Pin {
        dir: "usage-steps-summary-v1",
        manifests: &[(
            "SHA256SUMS",
            "b8dcfb1a2a77a07b0380317ee2db3f9231bfb4eb4d3bb65fd778a157e172aeca",
        )],
        archived: &[],
    },
    Pin {
        dir: "usage-steps-summary-v2-preview",
        manifests: &[(
            "SHA256SUMS",
            "e4cb10fc38c8f6b933d93d822542f74f2aef59ec9e7cf11e87c521c8decf7fda",
        )],
        archived: &[(
            "README.md",
            "f48f7034fbf0cc261fe4f232ce0f01b25f60265cc0510e42ba3b3d3f1134b9b4",
        )],
    },
    Pin {
        dir: "usage-steps-estimated-v1",
        manifests: &[(
            "SHA256SUMS",
            "9b2882a02954b752efef9bf26cf560e170362a3bcc02b95b086bba32b9fc2784",
        )],
        archived: &[(
            "README.md",
            "5e70f13d36329c61fbee8ce9f2dafbdf6ecddb8d5e816239e071c92499f6114d",
        )],
    },
    Pin {
        dir: "usage-steps-service-tier-v1",
        manifests: &[(
            "SHA256SUMS",
            "d465ae57cbbef641cbee8e183274da55a9eeb47f7808df18d58851b994fbfb2b",
        )],
        archived: &[],
    },
    Pin {
        dir: "route-settings-schema-v1.2",
        manifests: &[(
            "SHA256SUMS",
            "d71a08e764b4e47081ea1f2ae8d472d68de00658857c7d7c0c31716cb7399335",
        )],
        archived: &[],
    },
    Pin {
        dir: "agent-archive-v1.5",
        manifests: &[(
            "SHA256SUMS",
            "10c7984ee34d3c471b8dfb8233b726ec3bcae4758cec5e81ae056a02641edd31",
        )],
        archived: &[],
    },
    Pin {
        dir: "agent-archive-v1",
        manifests: &[(
            "SHA256SUMS",
            "1f1af1c41623f901a58765993d1447ef3809630d2b2c61eaef45b171f406b488",
        )],
        archived: &[],
    },
    Pin {
        // Backup and Restore's (engram's) sample set, at d6262b3c
        // before its tag. The folder kept its name from v5.
        dir: "engram-backup-app-v5",
        manifests: &[(
            "SHA256SUMS",
            "221f67c26a5332c511ef31b61aa01e52fd2a0d3ac2f86c1fce4b9925e2389649",
        )],
        archived: &[],
    },
    Pin {
        dir: "engram-backup-invitation-v1-pretag",
        manifests: &[(
            "SHA256SUMS",
            "9b4f3ab578e828dc473a7c8b2db1c40ebc2d0bd15c259e9ed51090dc6dada7aa",
        )],
        archived: &[],
    },
    Pin {
        dir: "engram-before-first-backup-v1-pretag",
        manifests: &[(
            "SHA256SUMS",
            "15162ba5fb44e4b04063b720f7c6a8fa9f98ce91c4cde57be812b320e829aa23",
        )],
        archived: &[],
    },
    Pin {
        dir: "engram-folder-did-not-fit-1230-pretag",
        manifests: &[(
            "SHA256SUMS",
            "5cd26e4cc4b668500a8633e1fd808b6905da44840a8e8862352b2f5f0bad368d",
        )],
        archived: &[],
    },
    Pin {
        dir: "engram-account-limit-1230-pretag",
        manifests: &[(
            "SHA256SUMS",
            "a659cc8c7d4a56eb7e30bcb133d9604e9a6a1bb879b727b0424c0247d58335d5",
        )],
        archived: &[(
            "PROVENANCE.md",
            "41f00afa8732aa9d8702c12d81bf6879ee5b91907b873210cbd78bb9dfd424ff",
        )],
    },
    Pin {
        // Backup and Restore's (engram's) tag engram-backup-enable-v1.5, at
        // c6602bc7: turning on backup. The manifest is this repository's own
        // and covers the producer's README too.
        dir: "engram-backup-enable-v1",
        manifests: &[(
            "SHA256SUMS",
            "472fdb3acca9a372e0c648fc8e8404a7cfd6021b33d9a76e9394e973210d2572",
        )],
        archived: &[],
    },
    Pin {
        // Backup and Restore's (engram's) next set at d6262b3c before its tag:
        // a second computer uses the account's backups, one that
        // fell out of them comes back, and one that shares its entry with a
        // copied computer gets a backup of its own. The manifest is this
        // repository's own and covers the producer's README too.
        dir: "engram-backup-join-v1",
        manifests: &[(
            "SHA256SUMS",
            "5397499f0a9b7c3050c9a55845ca2764eafd97460de181ca656d59d326fd84f8",
        )],
        archived: &[],
    },
    Pin {
        dir: "config-consent-v6.1",
        manifests: &[(
            "SHA256SUMS",
            "a3d9efe2dbec6cc42680cb75abed2bc27e5c0eb9e0dd694ff64c210e4a097785",
        )],
        archived: &[],
    },
    Pin {
        dir: "callosum-desktop-approver-v2.3",
        manifests: &[(
            "SHA256SUMS",
            "ac709aaae79e7ef2e28ddde4bb87bacb10c9ea0ced57ebdfc9521ea284c18fd9",
        )],
        archived: &[],
    },
    Pin {
        dir: "local-approval-key-v1",
        manifests: &[(
            "SHA256SUMS",
            "812fb482d5ae45418e55c0ef45fab85a3876692f929b66c72e058951b5b65a33",
        )],
        archived: &[],
    },
    Pin {
        dir: "config-consent-v6",
        manifests: &[(
            "SHA256SUMS",
            "0422459c4a39c00ed5addd1df20cb6dbd2a8a24175ed66a3b3ad59f25cd52b72",
        )],
        archived: &[],
    },
    Pin {
        dir: "engram-project-files-v1",
        manifests: &[(
            "SHA256SUMS",
            "262693a08dd778808308b0ad7d581e6a77b6d29b6ad86fe017915417e7c5f635",
        )],
        archived: &[],
    },
    Pin {
        dir: "project-resolve-v1",
        manifests: &[(
            "SHA256SUMS",
            "884e70293e982a3216acb2743afa97b935a87df755a96c658fe0668eecdae6cb",
        )],
        archived: &[],
    },
    Pin {
        dir: "projects-place-v1",
        manifests: &[(
            "SHA256SUMS",
            "a4ac70e310528f80c74b29fd0844229f722c730e32887d7e1672c8897ac2f80f",
        )],
        archived: &[(
            "README.md",
            "bea7489ad605cf9c26d004a38957ca32926832a87c7aee93ae17f922fccc2c2b",
        )],
    },
    Pin {
        dir: "device-access-v1.6",
        manifests: &[(
            "SHA256SUMS",
            "063e717dd38e738aded9db9fb92d70b8140cdf457aa656dc84da1e4170365612",
        )],
        archived: &[],
    },
    Pin {
        dir: "device-access-v1.2",
        manifests: &[(
            "SHA256SUMS",
            "bc60dc3277847ea1b68eb8bb085288029e0b9354faa0bf9ffeacf011981edfb3",
        )],
        archived: &[(
            "README.md",
            "55c30fbe59bfced890ed92964a54e454df55bf8022add718e91ad240e4fc2857",
        )],
    },
    Pin {
        dir: "callosum-desktop-approver-v2",
        manifests: &[(
            "SHA256SUMS",
            "e75db10e952cf919ae578203101fc4841ff32fbdbe4b4968f0f903bc18624410",
        )],
        archived: &[(
            "README.md",
            "39495cab4ef33574560bd5b13051793e865c1a8579d15656698e31b32f5a7b21",
        )],
    },
    Pin {
        dir: "callosum-desktop-approver-v2.2",
        manifests: &[(
            "SHA256SUMS",
            "10dc9495f58edf870d3a8ab976cf8be0a0e3dde45bb579a043d8283b1e10fb43",
        )],
        archived: &[(
            "README.md",
            "113ccee703d40717339fbe47e3df089518ccd6da00485d2576fcc82db3f208ab",
        )],
    },
    Pin {
        dir: "callosum-desktop-approver-v2.1",
        manifests: &[(
            "SHA256SUMS",
            "ae12fc76b8acc0c18883a0b638a97fac57e7fd9c1014d39e1e5b68b89898454f",
        )],
        archived: &[(
            "README.md",
            "1032f77c5dc434def4df5a8f262d6efbfc7bc2d80f20ef496c115e9d1fd98a8a",
        )],
    },
    Pin {
        // Connected Devices' tag desktop-approver-v2.6: its manifest covers
        // README.md and cases.json.
        dir: "callosum-desktop-approver-v2.6",
        manifests: &[(
            "SHA256SUMS",
            "915618d531b8d46191cbd486b8b441fbabc3d0f223f6f1de29674ea3bbb4e088",
        )],
        archived: &[],
    },
    Pin {
        // Connected Devices' tag remote-pairing-ops-vectors-v2.0: its manifest
        // covers README.md and ops.json.
        dir: "remote-pairing-ops-v2",
        manifests: &[(
            "SHA256SUMS",
            "699579c2a40423c1794170d597a31d1840c64b6e225e09dfe9cd7ab2be5bbbf6",
        )],
        archived: &[],
    },
    Pin {
        dir: "callosum-presence-any-v1",
        manifests: &[(
            "SHA256SUMS",
            "b396e647ecc0095469dbc7e2324ab5530d8a78e799448dfee743d47a4d1a991c",
        )],
        archived: &[],
    },
    Pin {
        dir: "callosum-presence-v1",
        manifests: &[(
            "SHA256SUMS",
            "d351852549462da2ce4eb3f5390bf6716fe2d8681b937499e2970a7e48db6d06",
        )],
        archived: &[],
    },
    Pin {
        dir: "desktop-mcp-signin-v1",
        manifests: &[(
            "SHA256SUMS",
            "da5bf2ff480c5463c6375fc04ecee7630608edd233f88547e5a68fcf39b5c68c",
        )],
        archived: &[(
            "README.md",
            "2c81358b15428b803b0f519eb744bb52eacb52bc970a4d38866eb88e69e50f7d",
        )],
    },
    Pin {
        dir: "connectors-v2",
        manifests: &[(
            "SHA256SUMS",
            "6482f5741a4e107128554e24e0b06da65e56c1d52b5d382ea294920770b18a0b",
        )],
        archived: &[(
            "README.md",
            "b224ca3b7cb548c5269d774152091556742a9923492170fd34cd49f8e8f80583",
        )],
    },
    Pin {
        dir: "claustrum-vault-app-approval-v1",
        manifests: &[(
            "SHA256SUMS",
            "6772af1090a7d4dc8667feaea9c2b7795d48bffa827fd67fa1d957d8da524df3",
        )],
        archived: &[(
            "README.md",
            "adcaa1678513ea90bd975d4b1902e595038554bfd176a6bc4b7d3b32fddcfa80",
        )],
    },
    Pin {
        dir: "claustrum-vault-app-approval-v2",
        manifests: &[(
            "SHA256SUMS",
            "cf07c77cf885905fdc6c25ed2792df2c88cb54ac849bae8f391dcc61233ddb65",
        )],
        archived: &[
            (
                "README.md",
                "a46b0d2ae50028e6756ddf21733ba2016053cb3490b732603d9c7a652bdb3439",
            ),
            (
                "key.pkcs8",
                "69ab3f7b835215387bf78d2d9f78100311ac569c035edf2ef88b8fff8c1c3287",
            ),
            (
                "public.spki",
                "8c05934853568af562c16fe6ab8b2d33dfe58303d63144531b6517a396f7fa00",
            ),
        ],
    },
    Pin {
        dir: "claustrum-vault-access-approval-v1",
        manifests: &[(
            "SHA256SUMS",
            "f355147797a2a08efafd8632e033218d5ffb98f53462d5899cfc2ea730d59511",
        )],
        archived: &[(
            "README.md",
            "c0a64ce0e86b6a5726e33f6b7e94c4957e7e1b909e91d5c5e6eb26dd9d3b267d",
        )],
    },
    Pin {
        dir: "claustrum-secret-envelopes-v1",
        // Claustrum's credentials-core vectors have checksums only for subsets.
        manifests: &[
            (
                "declared-grants-v2.SHA256SUMS",
                "a93fa6e08ecf67987beecf3b6cf9227afc773d2e8bb7301a45cf902a4e5639cd",
            ),
            (
                "declared-grants-v3.SHA256SUMS",
                "7b842a8db7a9b2f7d27fe01a0d0f1fce68088ceb7a99f1466ee5b7dfd4765dad",
            ),
            (
                "desktop-dev-approval-vectors-v1/SHA256SUMS",
                "7300ba195f672692d018d7f3c4e5a3bb3fd3e97cb11d800698fda0f4264f9e0b",
            ),
            (
                "desktop-dev-approval-vectors-v2/SHA256SUMS",
                "8a9d6b37fd3a62aa592bb50aec55190f9d620db25e20e2742cdbfe09694f393d",
            ),
            (
                "multi-host/SHA256SUMS",
                "2b0ec7ffc87a62bd027939648320f94e54fcd6a2b8af8dbf7dbd4a6cd60f0207",
            ),
            (
                "permissions-local-grants-v1.SHA256SUMS",
                "5e6e76fa0760467d8c4d2bdca021c8b9748258c66a2bcd91fd7d5e93dafdf0f1",
            ),
            (
                "recovery-key-v1/SHA256SUMS",
                "0906ec08ec38acced221108146900faf344f3658237005e650789878f6e28418",
            ),
            (
                "recovery-passkey-v1/SHA256SUMS",
                "e524faf3c9fdca0f27c43dc390344d977c73b839e8538ebd8702a8a3bd16ee6f",
            ),
            (
                "secret-basic-auth-vectors-v1/SHA256SUMS",
                "940e1876a2b17d01b7dd89fa07fdeb0aa3cc69d3c656c7c5f41487a842cd1106",
            ),
            (
                "secret-local-use-vectors-v1/SHA256SUMS",
                "257d5e7d6b169a4d84ce0b555e5e74fe2b5ef727e2f80d609bbbc7b0993ed374",
            ),
            (
                "secret-local-use-vectors-v1.2/SHA256SUMS",
                "6d5d00f897425709b1796813ae1d40b654da2092c40152e803d79e3c7ddb0b56",
            ),
        ],
        archived: &[
            (
                "README.declared-grants.md",
                "dbadd066166ebc9a234f4cf552cb030cd0dddd3f2f9355ce3ead0dedf0102be6",
            ),
            (
                "README.permissions-local-grants-v1.md",
                "63b0cbe630fe27ea0a6d703b68b5216eef46c658229a185e6c4efaa0f219b904",
            ),
            (
                "declared-grants-v1.json",
                "0ccffd3468c0779fc65d03c626c658b45f13b1eec3b9b49d475a4ace340db95b",
            ),
            (
                "permissions-credential-grants-v1.json",
                "a19eab58680abbf53945d3bceaeb2403f8c5517b1ca1bffcce05e687eb92b3e8",
            ),
            (
                "secret-approval-resend-v1.json",
                "386b1445a9c1ec5961ded2587526367f91c8e363e78a71de6ee213c9ff55e53b",
            ),
            (
                "secret-approval-v1.json",
                "efd4ba60641586e143bce81087e4f9f5aaf8a99ffede74190303da7d4495cc27",
            ),
            (
                "secret-approval-v2.json",
                "6117ab23408df9aa3ae901ddab58b8ea395ba310e350f4ec8b4e5e9ed338c26a",
            ),
            (
                "secret-basic-auth-vectors-v1/README.md",
                "74bdde295fd35ce20cc6aac6675e06a35d10559ce6a7ffd925318dfab632ecc6",
            ),
            (
                "secret-flow-approval-v1.json",
                "e5859a09b6ac0985672abbda3bbffab2f793d479cb933dc4b6f021d90f34160e",
            ),
            (
                "secret-flow-approval-v2.json",
                "05ec7aef2351f58e7e4151526425c5be70d678bfba85931ccddd0f4de246551c",
            ),
            (
                "secret-flow-credential-v1.json",
                "afeb12915daf36192a933d58e2c10bc67c18f8b69c1f963659b159223854251d",
            ),
            (
                "secret-list-flow-v1.json",
                "f375497e666d8d83f9d31dfd5c631b6852aadff0b047e38eec6b36949648a7b7",
            ),
            (
                "secret-local-use-vectors-v1/README.md",
                "c242ec2067679b703363aa6913707c9e2f7bc8085157f665c23afeee5316ed46",
            ),
            (
                "secret-local-use-vectors-v1.2/README.md",
                "c798ff7263fa698244c03a1e7ace792fe483e59882bc7d859f47666ba44ae780",
            ),
            (
                "secret-worker-agent-v1.json",
                "f2614530d96a7faa73755a54bded23e6718c4026b42f15efd8994c68f9185296",
            ),
        ],
    },
    Pin {
        // Approvals' tag desktop-vault-cards-v1.2, at 3d8b7e7ca1.
        dir: "cingulate-desktop-vault-cards-fed-v1",
        manifests: &[(
            "SHA256SUMS",
            "502e2a9d859d8933ccb79c09a1ee3f469ad45cef756562f9fcc96a5b0a993c98",
        )],
        archived: &[],
    },
    Pin {
        dir: "cingulate-consent-card-applies-to-v1",
        manifests: &[(
            "SHA256SUMS",
            "d7c934829a74a80d8536bcf5285432b5a42ff34a4ff294ad3f875991a813b6a2",
        )],
        archived: &[],
    },
    Pin {
        // Approvals' tag desktop-paired-vault-cards-v1.3, at 3d8b7e7ca1.
        dir: "cingulate-desktop-paired-vault-cards-v1",
        manifests: &[(
            "SHA256SUMS",
            "bbcc4473876fb78c439195b1168875e5258d5be5656f432d2900b540710deb71",
        )],
        archived: &[],
    },
    Pin {
        dir: "quota-wire-v4",
        manifests: &[(
            "SHA256SUMS",
            "8aa73727436a7d653f14e3689cbb082d60653f1407530f0609c8d07bf09caee3",
        )],
        archived: &[],
    },
    Pin {
        // Pre-tag hand-over from insula (Usage Limits): pools a provider
        // doesn't measure. Its manifest is pinned to the digest it had in
        // the hand-over folder.
        dir: "insula-unmetered-v1-pretag",
        manifests: &[(
            "SHA256SUMS",
            "cde4f8278b65fd7d5d903fedfb814d02bbab184de75c0abb61f7f253eddbda40",
        )],
        archived: &[],
    },
    Pin {
        // The vault's tag this-computer-only-desktop-v1.2: the "This computer
        // only" mark on saved keys and agent secrets, recorded from its real
        // handlers.
        dir: "this-computer-only-desktop-v1",
        manifests: &[(
            "SHA256SUMS",
            "56cda521a66943f768472f3d815ff0cb30a9086d215b2042dee2557be9549eb1",
        )],
        archived: &[],
    },
    Pin {
        // The vault's tag connect-ref-bound-v1: a second key refused under
        // one connection reference, recorded from its real handlers.
        // The app replays desktop.json; phone.json is the phone app's.
        dir: "connect-ref-bound-v1",
        manifests: &[(
            "SHA256SUMS",
            "4c8a6df639f9d9129dbb13561b4c20816efc543faa40f5916adf76df0030ca10",
        )],
        archived: &[],
    },
    Pin {
        // Browser and Computer Use: first check and explicit denial on macOS.
        dir: "permission-status-v1",
        manifests: &[(
            "SHA256SUMS",
            "abe369faf08e15dd80c9d8a28845792eed32eed2a5b8869a66d505271ca0b8d1",
        )],
        archived: &[(
            "README.md",
            "7cef1ef64a217e79702406e2711ffe7557a3a9495c255b4cfcd581dd3df132b5",
        )],
    },
    Pin {
        // Browser and Computer Use (cerebellum) tag browser-detection-v1.
        dir: "cerebellum-browser-detect-v1",
        manifests: &[(
            "SHA256SUMS",
            "007022ccb98d9f4c72c64529300e9248fc3bd11f535052cc039e22d8d345e745",
        )],
        archived: &[(
            "README.md",
            "7d8db1ed58f0466f058bdc6f92a103af8e369a7e7d9432a9f90390bfcc8a9064",
        )],
    },
    Pin {
        // A newer Browser and Computer Use build: its browser settings
        // schema and the agent-facing startup messages.
        dir: "cerebellum-browser-settings-9941736a",
        manifests: &[(
            "SHA256SUMS",
            "5cb2d46a9421e2f4e4643c3d60b190d02b50fc346e03e90af08b43761e0286a4",
        )],
        archived: &[],
    },
    Pin {
        dir: "phone-fleet-mixed-v1",
        manifests: &[(
            "SHA256SUMS",
            "4e4dbd2c412342ad92afe88d222753994d40d8315b9e2183962bbda43bc021c7",
        )],
        archived: &[(
            "README.md",
            "b86f9ccec93143ce2d0a4441f0c0ac438964b95abf27b7540a702e01edd9c318",
        )],
    },
    Pin {
        // Browser and Computer Use (cerebellum) samples for an all-or-nothing
        // grant of several abilities under one check (`params.items`).
        dir: "ability-access-grant-items-v1-pre3",
        manifests: &[(
            "SHA256SUMS",
            "e3a59cb378215a855516ea5f318c536b48ca665c4fc896e1387dd882649bac74",
        )],
        archived: &[],
    },
    Pin {
        dir: "phone-uploads-not-permitted-v1",
        manifests: &[(
            "SHA256SUMS",
            "1314ff8ae333cc5b5ef7a8754f3657d6c8ae56b10e3b8070ca628912ce8866c4",
        )],
        archived: &[(
            "README.md",
            "524fd2aca1030f693f9dcdf2745eb63f88279564a6ed46cf910efb40014e90a0",
        )],
    },
    Pin {
        // Pre-tag hand-over from Browser and Computer Use (cerebellum): the
        // ability access set whose lists give `grant_items`. Its manifest
        // is pinned to the digest it had in the hand-over folder; the
        // producer's README, outside the manifest, to the hand-over's copy.
        dir: "ability-access-v1",
        manifests: &[(
            "SHA256SUMS",
            "b56a756cbb4deeb6c211a09d1dade405bc06da4a411e1d1352618cfb5da298d6",
        )],
        archived: &[(
            "README.md",
            "1266ec402e95a1ae1ce59d08fdbc266f07dc769eef5ea8d4424fd611f4cff0cf",
        )],
    },
    Pin {
        // Pre-tag hand-over from Browser and Computer Use (cerebellum): the
        // answers and lists when access is taken away while Apple Mail still
        // holds an email. The manifest is this repository's own, for the four
        // files of the hand-over the app reads.
        dir: "apple-mail-withdrawals-1222b-pretag",
        manifests: &[(
            "SHA256SUMS",
            "1edac462d099d3222f706df7e606e72af65995d4d8eff047a09913b71fd2a72f",
        )],
        archived: &[],
    },
    Pin {
        // Pre-tag hand-over from Browser and Computer Use (cerebellum): the
        // lists, saves and permissions on a computer where a Fonso may be let
        // make changes. The manifest is this repository's own, for the three
        // files of the hand-over the app reads.
        dir: "ability-changes-v1-1223d-pretag",
        manifests: &[(
            "SHA256SUMS",
            "9d7eb0c3b15b516daba3cc9b363375e5e45359214c430b90d651aa2708361c4f",
        )],
        archived: &[],
    },
    Pin {
        // Approvals' (cingulate) tag permissions-save-unconfirmed-v1, at
        // 3a1fe97d: removing a rule while an email it permitted is still with
        // Apple Mail. The manifest covers the README too.
        dir: "permissions-save-unconfirmed-v1",
        manifests: &[(
            "SHA256SUMS",
            "bea8e5cec4a5c5d4e26305b4675d1687346ca767bb603209e3018dfd5a84d471",
        )],
        archived: &[],
    },
    Pin {
        // Approvals 0.88.0, before the tag: a restored list and the notice
        // that remains open across reads until this restore is acknowledged.
        dir: "permissions-went-back-v1",
        manifests: &[(
            "SHA256SUMS",
            "55d793c86c65401df56ce0f55d430178296b16d4f1195b64aba80dcd10578d3e",
        )],
        archived: &[],
    },
    Pin {
        // Approvals' permissions-last-read-v1, recorded before its tag, which
        // comes with Approvals
        // 0.70.0: the list and the removals while a module can't be reached.
        // The manifest covers the README too.
        dir: "permissions-last-read-v1",
        manifests: &[(
            "SHA256SUMS",
            "822f591de796de3556caf2f70f84cc9de91362a87aca7420d3f557da8366913b",
        )],
        archived: &[],
    },
    Pin {
        // Third-Party Harnesses' (thalamus-harness) replies about the
        // programs a sign-in needs, recorded before their tag. The
        // manifest covers the README too.
        dir: "thalamus-harness-install-v1",
        manifests: &[(
            "SHA256SUMS",
            "dea1dfdfab2dd539f4cd841382c9b6cf7f2539657ddee54e3cee4d2b194e1802",
        )],
        archived: &[],
    },
    Pin {
        // The same service's newer set, recorded after that one:
        // each row says whether CortexKit can install the program, or use a
        // copy the person already has.
        dir: "thalamus-harness-install-v1.5",
        manifests: &[(
            "SHA256SUMS",
            "1540ee8d5546eee2bf94d29c97e6230ee41b433e5ff4004e750a696cef67ffaa",
        )],
        archived: &[],
    },
    Pin {
        // The Local AI Engine's (synapse) rows of the models that turn speech
        // into text, copied on 26 December 2026 before their tag. The manifest
        // covers the README too.
        dir: "models-catalog-speech-v1-pretag",
        manifests: &[(
            "SHA256SUMS",
            "dd3fd8ab5d2d73571e916df601ad0e40b133c892b3fe2db140d66ecca72b8cc6",
        )],
        archived: &[],
    },
    Pin {
        // The Local AI Engine's (synapse) replies about its models and their
        // downloads, recorded on 5 December 2026 at commit 49a434b5, before
        // any tag. The manifest covers the README too.
        dir: "model-download-1205",
        manifests: &[(
            "SHA256SUMS",
            "08d30dc0209f2e8f274c237a38f78bc6cb3475f4eb51addee92d5379d90021cd",
        )],
        archived: &[],
    },
    Pin {
        dir: "hub-members-v1",
        manifests: &[(
            "SHA256SUMS",
            "eaabf5a0182559a8a7956505dc31c9ded8021db9a69461582851d0e2b355558d",
        )],
        archived: &[(
            "README.md",
            "340d009b7c4c26bb83ddc52670ff447ccbefcc40c20b20390f2e3f163c15b188",
        )],
    },
    Pin {
        dir: "pairing-qr-ops-v2",
        manifests: &[(
            "SHA256SUMS",
            "ee6b73b235c26967d5742e78185462173e467ec1751eb0c9cf30bf83b19f20f9",
        )],
        archived: &[],
    },
    Pin {
        // Connected Devices' tag `pairing-qr-open-refusals-vectors-v1.0`.
        dir: "pairing-qr-open-refusals-v1",
        manifests: &[(
            "SHA256SUMS",
            "a2369790fff92312e3fc26af3c8b13efe5454172efdc1bfae9bd4c63884cef69",
        )],
        archived: &[],
    },
    Pin {
        // Connected Devices' pairing watch and confirm samples, handed over on
        // 24 December 2026 before its tag, which comes with today's version.
        dir: "pairing-qr-watch-v3",
        manifests: &[(
            "SHA256SUMS",
            "388a735c5c9c1e36d4b2fbf407e276287ea8542f45adca647bd308e4d6cc3218",
        )],
        archived: &[],
    },
    Pin {
        dir: "android-proof-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "f4224b6b3c4e997e4398127f4e37081fd7dd0524cb4b2f505ea67983097fe94c",
        )],
        archived: &[],
    },
    Pin {
        // Only the rows of the device list, of a larger set.
        dir: "android-proof-v1",
        manifests: &[],
        archived: &[
            (
                "README.md",
                "b5004711a845aa7095719a827db8749217212e17b70516fa7026c3c7a2153ade",
            ),
            (
                "devices-rows.json",
                "c419fce91ce26172d5394195481f4446213add804ceffc1bdcb3e38f3040b0c5",
            ),
        ],
    },
    // Sample replies from the chat reader, changed here so their text and
    // metadata no longer belong to a recorded chat. Their manifests are this
    // repository's own and list every file in the folder but themselves.
    Pin {
        dir: "occipital-reader-samples-v4",
        manifests: &[(
            "SHA256SUMS",
            "9bcbbf39d877f126dfd367f3b7f1a0df98524bfbd1186e5b80b02b63d0afac80",
        )],
        archived: &[],
    },
    Pin {
        dir: "phone-uploads-v1",
        manifests: &[(
            "SHA256SUMS",
            "ca3f6243dfdddd3258396c2e93fcf2263528d8ca2dddf83cb51b9cefe534fb2c",
        )],
        archived: &[],
    },
    Pin {
        // Connected Devices' (callosum) app-version-v1 samples: the version a
        // phone or app names in its device row.
        // `hello.json` isn't kept here (PROVENANCE.md says why), so
        // `SHA256SUMS` is this repository's manifest with the producer's
        // lines for `README.md` and `devices-read.json` only.
        dir: "app-version-v1",
        manifests: &[(
            "SHA256SUMS",
            "c5ad450b309da07a24ed135d6fdc87c4fb25041f76192a0a2725e0405c420424",
        )],
        archived: &[],
    },
    Pin {
        // Subconscious's plan samples of core 0.25.40 before their tag: a
        // plan that leaves out a part that doesn't run (`waiting_modules`),
        // with and without other changes (`nothing_to_approve`). The
        // manifest covers the two JSON files under `config-settings-v1/`.
        dir: "core-0.25.40-pretag",
        manifests: &[(
            "SHA256SUMS",
            "9bb7c5fc651e32ca3c6862a48dd64e5a29d83def6e0db37b6c5434630f1872c7",
        )],
        archived: &[(
            "PROVENANCE.md",
            "8301c7bd1f9034e212d0695743d88a23245bcc8b16569ec72612ad0f883df2cf",
        )],
    },
    Pin {
        dir: "ask-review-news-v1",
        manifests: &[(
            "SHA256SUMS",
            "c43f846561108136fd7b7d91600cf37c8f7a023824b70b3040768cf075ced700",
        )],
        archived: &[
            (
                "PROVENANCE.md",
                "7cbfe0c6a75e2fe1966435795a8a88c2f63c0daf4d583af2cb93181487017f1b",
            ),
            (
                "README.md",
                "0b7bb3e831ede529992da3ad642078ac6b03d027e1ab9a95e748ea2624dab744",
            ),
        ],
    },
    Pin {
        // The recipient of a Fonso's question and the matching views of `ask`.
        dir: "ask-recipient-v1",
        manifests: &[
            (
                "SHA256SUMS",
                "4c73af5f04254645e6281776af1a2d60c3f0d39c7d105b8c167f0c9844dab897",
            ),
            (
                "tool-views-ask-v1/SHA256SUMS",
                "afc2085a0adc1f6854e449d2bc1cc683231fc3682affb377a41651a5265a07b9",
            ),
        ],
        archived: &[
            (
                "README.md",
                "25a0f9c05b86bc3e3dc6ddea10c96c2dc0b73f58061d6d20f3967af7d6a3e155",
            ),
            (
                "tool-views-ask-v1/README.md",
                "fe0706ea05ce128de085c9ededdc48a209f2c4b7d6b0f96849a0cfd603c4b42b",
            ),
        ],
    },
    Pin {
        // Every project with memories or notes on this computer.
        dir: "mc-app-read-projects-v1",
        manifests: &[(
            "SHA256SUMS",
            "1d4bf23aff180d3ff45fb0c62e5a57e4991cff616ffb44c7681f7c6889a20bd4",
        )],
        archived: &[(
            "README.md",
            "70d375a26ffc6306d9ede0e2c96e24fc59efebea7f67bf3b28f3cc0d37d2d826",
        )],
    },
    Pin {
        // The same list, which marks a person's own projects.
        dir: "mc-app-read-projects-v2",
        manifests: &[(
            "SHA256SUMS",
            "b3bb78c8194192cbbf4a5fe311f4a96a35fb23d173b188fa6f9a28ff4b388ca9",
        )],
        archived: &[(
            "README.md",
            "a538f387c8e4bda1a89980a50f71a2c0b4d27238f8000bfe8a91523966d8b9cc",
        )],
    },
    Pin {
        // The command to delete what a removed project left on this computer.
        dir: "mc-user-commands-leftovers-delete-v1",
        manifests: &[(
            "SHA256SUMS",
            "a12b5e134e27e197a9eeb7404366d5b5160f428dc9ffdd4c5c207a8cffbe6156",
        )],
        archived: &[(
            "README.md",
            "a16b4652dd26bc0842a1a346ad6ddc50d6726bf33be934fb9936f037f3272a8d",
        )],
    },
    Pin {
        // The projects the person removed, with their names.
        dir: "project-removed-v1",
        manifests: &[(
            "SHA256SUMS",
            "b4b6780a871b59f15781ba2cdb44fc5f384d9d292cc444f35725f3e7c8847d2c",
        )],
        archived: &[(
            "README.md",
            "1c13a0cf4416903fc4e5d687d6182e406fadf0db0fef542acc85932b4b8c1249",
        )],
    },
    Pin {
        // The tag holds both files. The vault also supplied their manifest.
        dir: "recovery-create-fleet-key-v1",
        manifests: &[(
            "SHA256SUMS",
            "210b2b3b6d1f7a7e5e379337fe1bf2959db9e4e8db27f5df893b2722ad07d5d2",
        )],
        archived: &[],
    },
    Pin {
        // The tagged manifest covers the samples but not the README.
        dir: "github-bot-create-json-v1",
        manifests: &[(
            "SHA256SUMS",
            "13024e60b1a947e616d3a22ad625fda927a36790e4590aa4b399f692e96ca2e0",
        )],
        archived: &[(
            "README.md",
            "e5247e7962c54afb209763e53f9bb1c24c2e26ef5df6977c5575859100acc972",
        )],
    },
    Pin {
        dir: "github-bot-create-json-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "e8dd35d24616026d61d0a3a0a9ff5cc637d265718deffe211abb71321e45cd0a",
        )],
        archived: &[(
            "README.md",
            "c1b8d0b0e2e741eee14b03299df294d83fffd1adc2521eb3f9aea1bff83e85a9",
        )],
    },
    Pin {
        dir: "github-bot-relay-retry-json-v1",
        manifests: &[(
            "SHA256SUMS",
            "1d9180c2b9f40c52fa781428c7ca6f896c3b111ff94e1d41539606b4cf2d9189",
        )],
        archived: &[(
            "README.md",
            "05113384c844bba784c5acd1ef86f90ee22530ca732363c8239c5ac2786c4332",
        )],
    },
    Pin {
        dir: "chat-hosts-v1",
        manifests: &[(
            "SHA256SUMS",
            "510fe6217d4adf9d52f8b9aeda06338af0bf9673ec21d46fd1ebd3a503b1de49",
        )],
        archived: &[(
            "README.md",
            "ae500af449897de70d329ae54e7b9c6529c26d5782edd575cc2771128033c418",
        )],
    },
    Pin {
        // The worker control manifest covers the 17 JSON recordings, not README.md.
        dir: "worker-control-v1",
        manifests: &[(
            "SHA256SUMS",
            "0038894dff237485022a86878eeb82f22ca5a529b886c204beed3606b512e0af",
        )],
        archived: &[(
            "README.md",
            "9967afd3d516e0d51157211218f9fc51994603161b414a1fabea2b93e9f6c625",
        )],
    },
    Pin {
        dir: "devices-list-json-v1",
        manifests: &[(
            "SHA256SUMS",
            "26b65e5f12aec1b325b3427f1538e216faa1340b1f45291b26944f0387aa5a10",
        )],
        archived: &[],
    },
];

fn checked_bytes(path: &Path, digest: &str) -> Vec<u8> {
    let bytes = fs::read(path).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
    assert_eq!(
        hex::encode(Sha256::digest(&bytes)),
        digest,
        "{}",
        path.display()
    );
    bytes
}

#[test]
fn pin_checksums_drain_wait() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(DRAIN_WAIT.dir);
    for (name, digest) in DRAIN_WAIT.manifests {
        let manifest = checked_bytes(&dir.join(name), digest);
        for line in std::str::from_utf8(&manifest).unwrap().lines() {
            let (digest, name) = line.split_once("  ").unwrap();
            checked_bytes(&dir.join(name), digest);
        }
    }
}

#[test]
fn pin_checksums_doctor_pretag() {
    let dir =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/ck-doctor-stream-v1-0.25.69");
    let manifest = checked_bytes(
        &dir.join("SHA256SUMS"),
        "061381c8281a813fc1ae33cdf2270714c22e3de9604095a24b1fcb7c09ab9e75",
    );
    for line in std::str::from_utf8(&manifest).unwrap().lines() {
        let (digest, name) = line.split_once("  ").unwrap();
        checked_bytes(&dir.join(name), digest);
    }
}

#[test]
fn desktop_mail_pins_match_the_producer_manifests() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    for (dir, digest, prefixes, count) in [
        (
            "mail-assignments-v1-pretag",
            "2e6d0c533f077d1eac30f2f7d2c3cff43367ce1aa5f7f48445cb9fe5c31dd9f4",
            [""].as_slice(),
            56,
        ),
        (
            "apple-mail-access-lift",
            "6e14fd0e708cb73292495a0e2f5861924cb2cb86c6f0da19ba5749ea492be4fb",
            [""].as_slice(),
            3,
        ),
        (
            "apple-mail-source-draft-3",
            "048b6fea50b28709ee8c6060a5eee026cff6b378527997c9ecd65036829104c1",
            ["management.jsonl"].as_slice(),
            1,
        ),
        (
            "apple-mail-source-v1",
            "63e69c27fc17486f834467e1814beb7496871a85c1dfb22b44bd0b5262a67593",
            [""].as_slice(),
            6,
        ),
        (
            "apple-mail-picker-pair-v1-pretag",
            "4dbcd4481885fc8f3aa32edc59b1601044b6ed30cd6f6d3e1e7aff45863d7d6c",
            ["picker-pair.json"].as_slice(),
            1,
        ),
        (
            "gmail-source-v1-pretag",
            "a5405959f5b1665f14dc4ac30a09ffdb1499a3e95ab7fd378220cf069087dd2b",
            ["source-addresses.json", "state-", "gap-seen.json"].as_slice(),
            11,
        ),
    ] {
        let dir = root.join(dir);
        let manifest = checked_bytes(&dir.join("SHA256SUMS"), digest);
        let mut checked = 0;
        for line in std::str::from_utf8(&manifest).unwrap().lines() {
            let (digest, name) = line.split_once("  ").unwrap();
            if prefixes.iter().any(|prefix| name.starts_with(prefix)) {
                checked_bytes(&dir.join(name), digest);
                checked += 1;
            }
        }
        assert_eq!(checked, count);
    }
}

#[test]
fn pin_checksums_damaged_astrocyte() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    check_pin(&root, &DAMAGED_ASTROCYTE);
}

#[test]
fn companion_recordings_match_the_producer_manifest() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    check_pin(
        &root,
        &Pin {
            dir: "own-alfonso-v1",
            manifests: &[(
                "SHA256SUMS",
                "b7a5232376e26d57afb71b050ce479676593d0766905d9bb44e52c3adeb295b3",
            )],
            archived: &[],
        },
    );
}

#[test]
fn companion_readiness_matches_the_producer_manifest() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    check_pin(
        &root,
        &Pin {
            dir: "own-app-state-v1",
            manifests: &[(
                "SHA256SUMS",
                "569defb450492e73297bd5ba6bfe45eec9dcfa661e3f0b84cbc5daf821a0ac13",
            )],
            archived: &[],
        },
    );
}

#[test]
fn pins_match_published_checksums() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    for pin in PINS
        .iter()
        .chain(service_connections::PINS)
        .chain(approvals_and_vault::PINS)
        .chain(chat::PINS)
        .chain(device_removal::PINS)
    {
        check_pin(&root, pin);
    }
}

fn check_pin(root: &Path, pin: &Pin) {
    let dir = root.join(pin.dir);
    for &(name, digest) in pin.manifests {
        let manifest = dir.join(name);
        let bytes = checked_bytes(&manifest, digest);
        let parent = manifest.parent().unwrap();
        for line in std::str::from_utf8(&bytes).unwrap().lines() {
            let (digest, name) = line.split_once("  ").unwrap();
            checked_bytes(&parent.join(name), digest);
        }
    }
    // These files are not listed in a producer manifest. Their digests are
    // from the producer copies named in each PROVENANCE.md.
    for &(name, digest) in pin.archived {
        checked_bytes(&dir.join(name), digest);
    }
}
