use std::{fs, path::Path};

use sha2::{Digest, Sha256};

type FileDigest = (&'static str, &'static str);

struct Pin {
    dir: &'static str,
    manifests: &'static [FileDigest],
    archived: &'static [FileDigest],
}

const PINS: &[Pin] = &[
    Pin {
        dir: "first-download-v1",
        manifests: &[(
            "SHA256SUMS",
            "579d0b973e19240040ca4c8252afc5eda810ba8c2581e73e4e2bb90e648e0044",
        )],
        archived: &[],
    },
    Pin {
        dir: "phone-reader-send-moved-v2",
        manifests: &[(
            "SHA256SUMS",
            "616d9e2e3f40550038c7ba8b57439ba487350d70724d1a1e8299fc58961419a9",
        )],
        archived: &[(
            "README.md",
            "158c96537074eeaab57a20217c6eb7155526c0174104cbee087ff8d53405eb2c",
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
        dir: "phone-reader-stop-held-v2",
        manifests: &[(
            "SHA256SUMS",
            "d70b9b14bab1a38662eac829cc3525fea8e5d3f0245dac2e58f5a6a9b3515145",
        )],
        archived: &[(
            "README.md",
            "3126f7bc513fb810fdabb9a61abbd5a9a6dd2d1e3609ee1c43bba21f8b48520b",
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
        // How the service asks for approval on a card without an end.
        dir: "consent-waits-v1",
        manifests: &[(
            "SHA256SUMS",
            "9b1b6b7ef708a9918fca1de11d8288a25b2752b91a5a0b6577f6d4c7992e7b7c",
        )],
        archived: &[(
            "README.md",
            "b52f886c410a29d2ab080ed2dd18f0ef4818db8e11ba30faaba1f7920f3e0c4f",
        )],
    },
    Pin {
        // Approvals' cards about files and commands of a paired Windows computer.
        dir: "windows-paths-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "b29d09e2defb83e072de697181f9893891b86bd09dd8cbf73151084139167296",
        )],
        archived: &[],
    },
    Pin {
        // The Credential Vault's own keys for a port or an IP address.
        dir: "secret-rule-port-vault-v1",
        manifests: &[(
            "SHA256SUMS",
            "17c51da87f1221acba7b11c87d96639c0f26b2fd3e3f34be80d503f33231613d",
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
        // Automations' (basal) tag catalog-flow-growth-text-v1, at 403b0960.
        dir: "catalog-flow-growth-text-v1",
        manifests: &[(
            "SHA256SUMS",
            "e6f525375f85955b773db974b32db7a825d50ef58a8356d9d12d2c204d4a6a85",
        )],
        archived: &[],
    },
    Pin {
        // The Credential Vault's (claustrum) tag approver-tap-key-v1: the key
        // it keeps for everyday permissions. The manifest covers the README too.
        dir: "approver-tap-key-v1",
        manifests: &[(
            "SHA256SUMS",
            "247c33c14635d73d996e4df452c4c370936bf9278603fd51e9454fedf4ff74ef",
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
        dir: "login-finish-v1",
        manifests: &[(
            "SHA256SUMS",
            "eed01614470a264727938783a3cc18557247f172905453e765d7c4a63e37556f",
        )],
        archived: &[],
    },
    Pin {
        // Handed over by Subconscious on 25 December 2026 before their tags, at
        // commit a1e285c7: this set and the next three are what CortexKit service
        // 0.25.37 says. The older sets beside them are what an older one says.
        dir: "ck-setup-stream-v1-0.25.37-pretag",
        manifests: &[(
            "SHA256SUMS",
            "4d51092a6be1ed7b3ee3c00f13614ffc4eacdc15f4e4940543226b0fe6b642f4",
        )],
        archived: &[],
    },
    Pin {
        // `ck setup operator-prompt --stream` alone from core 0.25.39 on,
        // including the administrator's command when the account is no
        // administrator. The handoff had no `SHA256SUMS` of its own, so the
        // six producer files are pinned by digest (each also matches the
        // producer `SHA256SUMS` at the commit in its PROVENANCE.md).
        dir: "ck-setup-stream-v1-0.25.39-pretag",
        manifests: &[],
        archived: &[
            (
                "README.md",
                "c63dff37fcf770b3581bdd7e9b0be275912bca516f0770b69a976ca76f26b4d2",
            ),
            (
                "operator-prompt-alone-done.jsonl",
                "d9a33838d2be36596d0caca7fcf0bb8eb314e10f18316135a2fbb80d402c890d",
            ),
            (
                "operator-prompt-alone-limited.jsonl",
                "107741660e26b583e9983fd3dcbbd9d9ec134d9b16ac67abddef624cf87cb3e9",
            ),
            (
                "operator-prompt-alone-needs-administrator.jsonl",
                "a5c6105efe5b0672fc4e11b3d41d9507349482f4683ee5e9f332e953af51165d",
            ),
            (
                "operator-prompt-alone-not-now.jsonl",
                "7b88bae55a5499f3edc416a2c7084b6d636f8b6e52abda1252fdde7e02eebb7b",
            ),
            (
                "operator-prompt-alone-nothing-missing.jsonl",
                "ee4cfb79de700425ae345f6428690b6e9a8f2a92593b8b18bb2d37cae127d6e2",
            ),
        ],
    },
    Pin {
        // A change that waits after `config.apply`, and what only a person may do.
        dir: "config-settings-v1-0.25.37-pretag",
        manifests: &[(
            "SHA256SUMS",
            "fb1f203c6226c578dee5a138be4386707f01ba3dfe7196360c517361d3cf6f74",
        )],
        archived: &[(
            "README.md",
            "62cff620e2471042debdc4e5b979aad4d62f3d0f4896db78e4bfad9cab0205db",
        )],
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
            "ab74df9571cf46d3a09c97cd275f3113c0b46b1c135a9fbd40adb2682163110a",
        )],
        archived: &[],
    },
    Pin {
        // Handed over by Approvals (cingulate): a card whose button opens a
        // service's sign-in again. The manifest covers the README too.
        dir: "consent-sign-in-v1",
        manifests: &[(
            "SHA256SUMS",
            "1dd4bcbbabef88f44e0b81d8f3cf997f26dbc0f80a341f170413aef4e3fcbcbc",
        )],
        archived: &[],
    },
    Pin {
        // Handed over by Approvals before its tag: the same card for Google
        // Workspace and Slack.
        dir: "consent-sign-in-v2",
        manifests: &[(
            "SHA256SUMS",
            "db4a45cf58c668241092ab99304a3e6f3e333e5144102eb478bb131263425cbd",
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
        // Cards for saved keys whose rules name a port or an IP address.
        dir: "secret-rule-port-v1",
        manifests: &[(
            "SHA256SUMS",
            "4fd447fcbff75e9ac42d8dbf44315298dab7101432f5f159d00a81e028b58d8e",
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
        // The vault's tag vault-access-approval-vectors-v1.4. The folder keeps
        // the name of the first version that was pinned.
        dir: "vault-access-approval-vectors-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "781d360ab699feb2ce1c7ae723403d9b5cd27ccc7c61c5917fee19ec5a8adf63",
        )],
        archived: &[],
    },
    Pin {
        // The approval key that the Credential Vault keeps. The manifest covers the README too.
        dir: "approver-key-v1",
        manifests: &[(
            "SHA256SUMS",
            "fb1daed3ef59621e0ef5406d5e936ab11da978bf0d48111459608d79361a35e0",
        )],
        archived: &[],
    },
    Pin {
        // Signing in again with another account than the saved one, at the vault (claustrum).
        dir: "login-account-change-v1",
        manifests: &[(
            "SHA256SUMS",
            "8ea11d2c8fe62845e7a6f4de569ed102750808fa00f941ad4a559acb852d2fcd",
        )],
        archived: &[],
    },
    Pin {
        // The vault (claustrum) tag login-warning-v1: sign-in warnings and
        // `key_url` on the key rows that have a key page.
        dir: "login-warning-v1",
        manifests: &[(
            "SHA256SUMS",
            "4929a8d06541056d6e4bf9473617c26fb3172b06a4f656ad09ee07af7f9f9e88",
        )],
        archived: &[],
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
        // Handed over before its tag: `login.providers` with `note` on the
        // provider key whose sentence the vault sends beside `key_url`.
        dir: "login-provider-note-v1",
        manifests: &[(
            "SHA256SUMS",
            "9923f7b33f00545101af41ad5f1263b9fd8f2b7bca1719499e8795df12c513a5",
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
        dir: "device-approval-ops-v1.6",
        manifests: &[(
            "SHA256SUMS",
            "c94eb393ac4f12c2c186e90374987e328f6b857e9f55f307b1bce5d6949d827c",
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
        // Recorded before its tag: a Gmail send that can also be allowed
        // for good.
        dir: "email-send-v1.4-pretag",
        manifests: &[(
            "SHA256SUMS",
            "542c77b4ae3b4ec8c6af0cfea19e7ef193570ed2f08fc6d896dafc564a58c9ae",
        )],
        archived: &[],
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
        // Approvals' samples of config-plan-files/v1, before its tag:
        // settings cards that change settings files or the safety level.
        dir: "config-plan-files-v1",
        manifests: &[(
            "SHA256SUMS",
            "816ef5028374a43a9d93c755ba678dc18ffc1bd0892d209214607b129fa9d6a2",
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
        // Approvals' gmail-send-card-served-v2, recorded before its tag, which
        // comes with Approvals
        // 0.70.0: what its handler serves for Service Connections' Gmail
        // card. The manifest covers the README too.
        dir: "gmail-send-card-served-v2-pretag",
        manifests: &[(
            "SHA256SUMS",
            "3aab776104ce1d605f22edccae7583722df8e86938d25bfca2778ebaa5c376bb",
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
        dir: "shared-dont-allow-v1-pretag",
        manifests: &[(
            "SHA256SUMS",
            "f84c78804fb865e64cc1e82256115ad09bdbfbeceea2dab261f8a5e169852bb3",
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
        // Agent Coordination: the configuration reply, with an automation that
        // comes with an ability and the refusal of a try to switch it.
        dir: "agent-configuration-v1.13",
        manifests: &[
            (
                "SHA256SUMS",
                "63e9ed3a2562e19f51cfc29bca553fa5d61ab196245e9b2766cee4472e7614d5",
            ),
            (
                "SKILL-TICKS.SHA256SUMS",
                "144317dc4fa5663e836afd6c28b4f0c32d98336e5739414a8c4fa2fa561f2c77",
            ),
        ],
        archived: &[],
    },
    Pin {
        // Subconscious' tag ck-setup-stream-v1-v1.7, at 9a48e2df0.
        dir: "ck-setup-stream-v1",
        manifests: &[(
            "SHA256SUMS",
            "b7d7db898d2946040e2dd489785776795e803e0049c12c636b6e21198c6dca25",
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
        // Subconscious' tag ck-upgrade-run-v1-v1.2.
        dir: "ck-upgrade-run-v1",
        manifests: &[(
            "SHA256SUMS",
            "df1bdce68d30a275ba316d975d7e67c33f9e833825166235f30e5cc0c32b4844",
        )],
        archived: &[],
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
        // Subconscious' tag config-stamp-v1-v1.1, at 9a48e2df0. Its manifest covers
        // only the JSON samples, not README.md.
        dir: "config-stamp-v1",
        manifests: &[(
            "SHA256SUMS",
            "410d1411c69c53d8378ecaf6579857eb8baac0fd500fb6c8120ae806f7f4df52",
        )],
        archived: &[(
            "README.md",
            "0cfbb7eaf64e9ef18d90c23dad5c9fda745897c9d7c9a343c0d19841ee4af5d5",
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
        // Chat Views' (Occipital's) tag phone-reader-catalog-withdrawn-v1,
        // at b186e8a7: a chat while the list of AI models can't be used.
        dir: "phone-reader-catalog-withdrawn-v1",
        manifests: &[(
            "SHA256SUMS",
            "cd8dcb140a012f7a2a7d3afe509752d37f174a0d416942445b115ca4e8ad7e34",
        )],
        archived: &[(
            "README.md",
            "e4f61159e0a43c7ea6f7ce4d52eebf62124bdc29c71bb0590cbf578697b9c2cb",
        )],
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
                "2627fa3860d60e79636f4007c9675342f928f10d22f4d0e142c00ba832ffbab6",
            ),
            (
                "SKILL-CHANGES.SHA256SUMS",
                "9c0648e90cd79e1132b82e706ae01c93634283b0b4ad0659d6c717ca923ce913",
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
        // The vault (claustrum) tag login-google-v1.
        dir: "login-google-v1",
        manifests: &[(
            "SHA256SUMS",
            "3ebf45bfbb4a09c301b8184396bdf4aa702ecd3d69bae1ff1181fa387d70e575",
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
        // The vault (claustrum) tag vault-safety-settings-vectors-v1.1. Its
        // manifest covers only the samples, not README.md.
        dir: "vault-safety-settings-v1",
        manifests: &[(
            "SHA256SUMS",
            "0b13ceba52ef183394dca4dbb1c1abf5272299a33f72b32bccac3868ae28092e",
        )],
        archived: &[],
    },
    Pin {
        dir: "login-labelled-key-v1",
        manifests: &[(
            "SHA256SUMS",
            "4bf59cf1b64e25d1d2ff837fc08e9ce428499bae45550da1f9cfbd52acfc650c",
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
            "454ee315d21900cda87f347c8958bf22d8193cb328719dd1b85747cace0c6c23",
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
            "d871fe0f9bf96a736d99a96629c97d6070fb0885617be0be16fd8916e5a85593",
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
        dir: "phone-reader-project-removal-v1",
        manifests: &[(
            "SHA256SUMS",
            "1cfa4f58c7659b33d1dd4c926b322124fb69941b05381b4263ffe65c3962e3f7",
        )],
        archived: &[(
            "README.md",
            "c21b24f6b4d131983e5fd5eb2594e898425413658329379b67a98bf3b8ef1bc8",
        )],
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
        // persona it builds on.
        dir: "persona-authoring-v1.4",
        manifests: &[(
            "SHA256SUMS",
            "12f1ecf796eb8d7ff1b4576a93c3949d63f10c3c4f5110a61e5343d3731664d6",
        )],
        archived: &[(
            "README.md",
            "8aa92e531a759a5b4933904080fbc2ad9a0fdbe44f3c61bf2e49940f1fb30586",
        )],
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
        dir: "phone-reader-tool-result-cut-hosts-v1",
        manifests: &[(
            "SHA256SUMS",
            "6aac1cda4367760aab026d5c116859e2f852c065a5b65a7ce11b5663881e5666",
        )],
        archived: &[(
            "README.md",
            "486cf1767a7b1c3dad00662f7aad336c6aee492a76d8d7040142f89d6920d9c1",
        )],
    },
    Pin {
        dir: "phone-reader-tool-result-cut-v1",
        manifests: &[(
            "SHA256SUMS",
            "fbaedd9fee0203d489bbebddcbd763291d9b4ea561206d651eb54f8034b0d5b3",
        )],
        archived: &[(
            "README.md",
            "691bce52c3c8671379160b2ccdbf6f548c057d0b828f52f2aff0c8d775ce57e1",
        )],
    },
    Pin {
        dir: "phone-reader-tool-result-cut-v2",
        manifests: &[(
            "SHA256SUMS",
            "2b5d936f3bac4eece86b16c573583bae82f1fd1e6efe53ee18fd553f6ca11e8c",
        )],
        archived: &[(
            "README.md",
            "1ec9f2c519b9c5d56918b5681085bef92117819ee1b41561bd3f9e10d7872571",
        )],
    },
    Pin {
        dir: "phone-reader-tool-result-cut-hosts-v2",
        manifests: &[(
            "SHA256SUMS",
            "fc54396ac3354a5c0a597fc7ce59839fe9f187bac4fc89d9d0d2c131c3d3ad45",
        )],
        archived: &[(
            "README.md",
            "9796bf49e6881455a09fbe72fce0ac45726946cd31390a281d08808d04485ca9",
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
        // The vault (claustrum) tag login-providers-own-client-v1.1.
        dir: "login-providers-own-client-v1",
        manifests: &[(
            "SHA256SUMS",
            "90db8db07ddae3bf53b92fe0755d4589c049817746f01fdb29f31b656f611e87",
        )],
        archived: &[],
    },
    Pin {
        dir: "chat-fold-v6",
        manifests: &[(
            "SHA256SUMS",
            "5504db58e3a7b20c98239af0f26f7f38a66fff4222ad915fe4e8b85436ed9f45",
        )],
        archived: &[],
    },
    Pin {
        dir: "phone-reader-reply-method-v5",
        manifests: &[(
            "SHA256SUMS",
            "031cbb60e1737bbd1a3df269bca77d8e51d343feed2423ad9030a52b176167f5",
        )],
        archived: &[(
            "README.md",
            "a5298e75606d51de93c5c190bf5dcd1d4e86d684526ebba78bbd7ccc3833ec1f",
        )],
    },
    Pin {
        dir: "phone-reader-closing-word-v4",
        manifests: &[(
            "SHA256SUMS",
            "3d9a6d4465cb458df3cacb6b0d4c35f080db7b95479ee48f1944092263437a64",
        )],
        archived: &[(
            "README.md",
            "2fee4d29924c78737f43969ed8313c0ca1966190f30f27bdac58a975ccf43e9e",
        )],
    },
    Pin {
        dir: "phone-reader-held-copy-v5",
        manifests: &[(
            "SHA256SUMS",
            "8f8306a8d04207ddc253bba150be01e4ed3a36bf1497a174b79cd855070e802f",
        )],
        archived: &[(
            "README.md",
            "13fd43efa02c60a23b4ab2415292f252855c1fc404a25bd0f86e313d5017d1f0",
        )],
    },
    Pin {
        dir: "phone-reader-host-frames-v4",
        manifests: &[(
            "SHA256SUMS",
            "b34d0fd67a1b9cbedf006d86b46fcdf78fb5f0a5f84f08741db9e306a478f166",
        )],
        archived: &[(
            "README.md",
            "5e7dc02359e985028f079af1b90c3dbcd77455fcd54d24b60a0820af718ab066",
        )],
    },
    Pin {
        dir: "phone-reader-running-v4",
        manifests: &[(
            "SHA256SUMS",
            "811865d507faf814d325adf5e878dbfc6662a522f783685f6f2233efd43bd755",
        )],
        archived: &[(
            "README.md",
            "86ac5ca87e16310b06424c1cafec6d87c163625f87e31536bead7047dfe11247",
        )],
    },
    Pin {
        dir: "phone-reader-simple-hand-off-v8",
        manifests: &[(
            "SHA256SUMS",
            "35ad9ddd2c88d73f46cc5c6279fe1e052cbad8175adba23677a43264a1ac6010",
        )],
        archived: &[(
            "README.md",
            "9ade3b3179180ca255d74afaea98b01911c593730fbe93d3828428f466ea37c5",
        )],
    },
    Pin {
        dir: "phone-reader-simple-v8",
        manifests: &[(
            "SHA256SUMS",
            "fe2319e8f055ed44a3a0b0cc9163ddc36b414f0651fe23cd10976c9d275a7b59",
        )],
        archived: &[(
            "README.md",
            "c9be86f7825a6dc3fcddb158008cd55d7637bdb1b00b0541a19d9f9b9749c589",
        )],
    },
    Pin {
        dir: "phone-reader-search-views-v3",
        manifests: &[(
            "SHA256SUMS",
            "abda8166e02cd3930a3b8e3d0168399f858f5a7475fde6954c3043b2669977ed",
        )],
        archived: &[(
            "README.md",
            "60d8aeb03cababda81dea3c865e37166e40b2692362f92f9370ec7de567b878c",
        )],
    },
    Pin {
        dir: "chat-fold-v5",
        manifests: &[(
            "SHA256SUMS",
            "3a97e6a0e56b9402d116f561034522b76f486c46607dba07a4fdff8cd90bd2df",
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
        // Pre-tag hand-over with no producer manifest: the file is pinned to
        // its own digest, since its evidence texts were shortened here.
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
        dir: "phone-reader-ordered-v9",
        manifests: &[(
            "SHA256SUMS",
            "20dc96c5414ae3af4c0b73a78f99839c9cb72207e32fd4a4390b71564d0b0e0b",
        )],
        archived: &[(
            "README.md",
            "a766423ed35bee02df6fd6de23615e66866e2e0628004960f3951450d3f7c6f7",
        )],
    },
    Pin {
        dir: "phone-reader-chat-arrival-v2",
        manifests: &[(
            "SHA256SUMS",
            "01c9cac4c81d55c2278a6d0f33418c946f8d20a0f4feaf186d1c94730ec4549e",
        )],
        archived: &[(
            "README.md",
            "1af7519db2b2e3a14ae3a6a086e3516f00ac1f445425b4b6449d5cb5efce27b9",
        )],
    },
    Pin {
        dir: "phone-reader-reply-method-v4",
        manifests: &[(
            "SHA256SUMS",
            "137083a05b22e49d51c0b9a81b725b8fd1dc9f10b58d0cdb5eee445c61dbe2f2",
        )],
        archived: &[(
            "README.md",
            "c11856d2d0ac0c98867d228cf3d145e374d16db10265f8314e2febff8ca0c15a",
        )],
    },
    Pin {
        dir: "phone-reader-closing-word-v3",
        manifests: &[(
            "SHA256SUMS",
            "cb129488f92cf9c61a305d7b8e86483d8047772bcb921d7aa521a08c68e6b0ac",
        )],
        archived: &[(
            "README.md",
            "521890558b22242b138c549066901d5e84ee500eab6ed778bf090f9dbc25e76b",
        )],
    },
    Pin {
        dir: "phone-reader-closing-word-v2",
        manifests: &[(
            "SHA256SUMS",
            "fd4d8faf4c6d5189d45ff4ab4b895bec452e0be4b45b7d74d737d35c40cdc5a8",
        )],
        archived: &[(
            "README.md",
            "25d31a4fb9bf157c22cebae1be4aca37167dee81235993b4fdf7cc576a05e94e",
        )],
    },
    Pin {
        dir: "phone-reader-held-copy-v4",
        manifests: &[(
            "SHA256SUMS",
            "16894f61c3e8204d5a928a1613b34b3ee328781e82bead38be9e284f29bdca4b",
        )],
        archived: &[(
            "README.md",
            "427e1a43275426e6d85c49d3e4ce584785323f0571206f3db544eaa71ebf059b",
        )],
    },
    Pin {
        dir: "phone-reader-host-frames-v3",
        manifests: &[(
            "SHA256SUMS",
            "2957594e3e31de87f5fd77ee10aa84a2570fb72f1015e0dcb4f62adb64b3e704",
        )],
        archived: &[(
            "README.md",
            "a82b67f7b5b6fd78dac05a39d731bc7e66ce2b5adf03d8bea427d90e4deb43b0",
        )],
    },
    Pin {
        dir: "phone-reader-recovery-v3",
        manifests: &[(
            "SHA256SUMS",
            "8e7699f4f2b26ef749e7d80926d44695c66f477cd2f58c4da2c593fc3ae65cff",
        )],
        archived: &[(
            "README.md",
            "8ef1a5e827ebc2ab0ae4355fe0582be64aef3f6352172ea0393404b37e5f03fb",
        )],
    },
    Pin {
        dir: "phone-reader-reply-method-v3",
        manifests: &[(
            "SHA256SUMS",
            "7648d8385c699061a747a305b714758aef4d7eb24d4eea5b7ce1e4b97553973d",
        )],
        archived: &[(
            "README.md",
            "78f5f63c8c5aba9cb78febdcac21799618f0426ffb13bb740f6ba6495c9363f6",
        )],
    },
    Pin {
        dir: "phone-reader-server-fallback-v1",
        manifests: &[(
            "SHA256SUMS",
            "31fb442d9797c9b0a73241b77328efcce3afeacafe0aac1e078fad3765d5fd9b",
        )],
        archived: &[(
            "README.md",
            "de605ea816d4dcf4f02f040f677835c6ef7fc73a2fe2d20678d3ccdcdc037c11",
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
        dir: "phone-reader-running-v3",
        manifests: &[(
            "SHA256SUMS",
            "dac5ee254e549c0d13e5df06c8956e484b2cf82b3133eb257d6cb5adf0c80278",
        )],
        archived: &[(
            "README.md",
            "fb95f5bf3d7cc9540b72364844b7035c928cd245400307e0d0cc1db935bcb52f",
        )],
    },
    Pin {
        dir: "phone-reader-say-diff-v3",
        manifests: &[(
            "SHA256SUMS",
            "a712692315c72ec20d0baab4ccba05c2706665aa16fa226245172bcda448f403",
        )],
        archived: &[(
            "README.md",
            "5edbafe6277e7d0fa1d9faa48a08a4252bd974a8a194ce475d309c3e8306a78e",
        )],
    },
    Pin {
        dir: "phone-reader-say-v4",
        manifests: &[(
            "SHA256SUMS",
            "b6b5efa2763261a55930aebc5bb6f70de8d3f99e7c0742c28bcad5d12dd9a377",
        )],
        archived: &[(
            "README.md",
            "6159d6dede46258ee4ef3ffcfdb4f079c87b11655562c55fcd56d1b11e2fe930",
        )],
    },
    Pin {
        dir: "phone-reader-simple-hand-off-v7",
        manifests: &[(
            "SHA256SUMS",
            "935337fd4f30d02764e75eb0ec8980b9a3ec2ada8c1396b39e9b1a0306c8f208",
        )],
        archived: &[(
            "README.md",
            "925971fb0d0eb288dc5c07cccf07e7f58be04b40471719e7bdf4f3d2efc95e8d",
        )],
    },
    Pin {
        dir: "phone-reader-simple-v7",
        manifests: &[(
            "SHA256SUMS",
            "52ce5aba430a572ea9aa6cd706ce27a2ae313b2d1634473a44f7da92344d254e",
        )],
        archived: &[(
            "README.md",
            "0e543473f8a94bafe4c309a46a0b5d5cfddd93ca425234bdb4d9d82abe2fa816",
        )],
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
        dir: "phone-reader-search-views-v2",
        manifests: &[(
            "SHA256SUMS",
            "7c2ece71f6d6e1c53f1021b209155daed0bf172bba40188c4c2325efd1478cfc",
        )],
        archived: &[(
            "README.md",
            "3ef6f32be84e62b323b173ddcf8ab2bf440c1faf75c9dcceae8aadce53bb6c4a",
        )],
    },
    Pin {
        dir: "phone-reader-search-views-v1",
        manifests: &[(
            "SHA256SUMS",
            "826eb172e567a21fd13e555f119b38a49f80be435fe8f51d640554d80b4b1aca",
        )],
        archived: &[],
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
        dir: "phone-reader-running-v2",
        manifests: &[(
            "SHA256SUMS",
            "8d2eb4fb0f772c80b1edb657db8e64be05cb61410d644e7b7a308bba6e40c467",
        )],
        archived: &[(
            "README.md",
            "e58017469da464ddf4773f0c706372006ae1387e271422c92e0a59f4aed24068",
        )],
    },
    Pin {
        dir: "phone-reader-running-v1",
        manifests: &[(
            "SHA256SUMS",
            "1577f625fb8e6dfe8016dc07f70b7b38813009451e36118d3f405b0904b7c4b3",
        )],
        archived: &[(
            "README.md",
            "abad63228739ff73ee51f718b8b8cbe01ca67a476508254d30885a3b520ccf00",
        )],
    },
    Pin {
        dir: "phone-reader-view-summary-v1",
        manifests: &[(
            "SHA256SUMS",
            "0a6c87939131f14bed4cb0a5ae928ee3f958ce5da34a5a3004e229dc1c170537",
        )],
        archived: &[],
    },
    Pin {
        dir: "phone-reader-basal-tool-views-v3",
        manifests: &[(
            "SHA256SUMS",
            "2ec7aca94000d783ba54fd97731deb40a39e59bab53e18385ae20affce2dbe9e",
        )],
        archived: &[(
            "README.md",
            "2f899d2f173ccf8ba589c241c1279f0f5c5646037f0675d730f455ff81af5196",
        )],
    },
    Pin {
        dir: "phone-reader-basal-tool-views-v2",
        manifests: &[(
            "SHA256SUMS",
            "97986f7dc13a512ca3481b2e966fb2c86e8e4fae7767123c5ea7b67f04d61f02",
        )],
        archived: &[(
            "README.md",
            "1e46faa18c27c4c74a09c17e9e8c43e59dd372a597472447d8214e4359a9d32e",
        )],
    },
    Pin {
        dir: "phone-reader-provider-views-v1",
        manifests: &[(
            "SHA256SUMS",
            "678838357c41a4d7d410f58e4e6e1a36283f00e355b8bb488ff4bdb33e7106f6",
        )],
        archived: &[(
            "README.md",
            "b87981857f05c7828ccbf24dc7c579a10cffb9bf9d16ac232498b008bc60f3b9",
        )],
    },
    Pin {
        dir: "chat-fold-v4",
        manifests: &[(
            "SHA256SUMS",
            "7c659c893ceac7a995c03bbd809ab1fed133deead10ca014d4be21d1df0add46",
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
        dir: "phone-reader-tool-picture-v1",
        manifests: &[(
            "SHA256SUMS",
            "50d7c48e1659b97dd3061fe621cc50745aafa0ebf1e81296c098370d213ca916",
        )],
        archived: &[(
            "README.md",
            "f6bb58c6f048b7f4b07d29606b7417f9a8642bd23a3dec94addf44f0fb343052",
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
        dir: "phone-reader-mc-tool-views-v1",
        manifests: &[(
            "SHA256SUMS",
            "46716f8810b4a4325a2ed0fe128ace8ff7038e6e449d92d9ac32a249ea9cd0ec",
        )],
        archived: &[],
    },
    Pin {
        dir: "phone-reader-view-read-v2",
        manifests: &[(
            "SHA256SUMS",
            "d79bca829dd5ca5b69c9fb95fd7e0caf2e407cf0fdb667beb5a9a33fd2577375",
        )],
        archived: &[(
            "README.md",
            "060b27c63966a194b8fcb57883fabd9395f11b4ad69012eddb10d4198f964257",
        )],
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
        dir: "phone-reader-tool-live-v2",
        manifests: &[],
        archived: &[
            (
                "12-template-row.json",
                "c7477ee49e98b07e1ec47d5ab7d4a478ffe164a9f8d33d9346533769af342cce",
            ),
            (
                "12-template-row.request.json",
                "b849075b3505e503745311a8151cdd2b9c3362fe7859b2fc6c59a9db5f763fa2",
            ),
            (
                "13-template-page.json",
                "96a1ab8f9a178a251814b58d6a540aa265b9a96045c2be88ac0e1b2a24e605d7",
            ),
            (
                "13-template-page.request.json",
                "44cff292e747cebd5d087c7438cb06589eeef443a4fd503489b8f3f16ff7fad6",
            ),
        ],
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
        dir: "phone-reader-tool-live-v1",
        manifests: &[],
        archived: &[
            (
                "01-page.json",
                "262e8a6bc3779e43cddaae595b8eb7e7aade7474d6e646766e18533fa45e9611",
            ),
            (
                "01-page.request.json",
                "069af48df8808def3da70681bc62b5df20c320d523b80716750ea90f5a60477a",
            ),
            (
                "02-views.json",
                "27f021608bae83c92929862c8207e325f5a1b2d820c2ff6e542be389204828d0",
            ),
            (
                "02-views.request.json",
                "82718cace66d493ea12bbce1b24f3f23ccc2ca25ce9f1e5522b3d0a27afb2c4c",
            ),
            (
                "03-watch-open.json",
                "b20aff84cb95e057bd5ea6d81653bacf740a99b66c5d4d3b6c34b08771a9ad99",
            ),
            (
                "03-watch-open.request.json",
                "94fde8f5d79bbd699e637fb8c214159bce62ec88eb6e7dec27cda69080ec6769",
            ),
            (
                "04-watch-start.json",
                "6e5f58b20be14d08125f3a70b750939f4b7d069dc137c7f5fc3b99b41a5a2d79",
            ),
            (
                "04-watch-start.request.json",
                "94fde8f5d79bbd699e637fb8c214159bce62ec88eb6e7dec27cda69080ec6769",
            ),
            (
                "05-records-running.json",
                "e9b91be181189a9c208d49c19d3c88c3cd864e9aae1b24c675a53968e499c7bf",
            ),
            (
                "05-records-running.request.json",
                "67cc46881f261c41770956a01b41e56aced461e97ec15f375e5c56351b54c427",
            ),
            (
                "08-watch-record.json",
                "6e5f58b20be14d08125f3a70b750939f4b7d069dc137c7f5fc3b99b41a5a2d79",
            ),
            (
                "08-watch-record.request.json",
                "94fde8f5d79bbd699e637fb8c214159bce62ec88eb6e7dec27cda69080ec6769",
            ),
            (
                "09-records-ended.json",
                "85d1446db89e628a02035313f1f32bc631f14b0d40eee2e7bfe4b14cd4283378",
            ),
            (
                "09-records-ended.request.json",
                "67cc46881f261c41770956a01b41e56aced461e97ec15f375e5c56351b54c427",
            ),
            (
                "10-watch-detail.json",
                "6e5f58b20be14d08125f3a70b750939f4b7d069dc137c7f5fc3b99b41a5a2d79",
            ),
            (
                "10-watch-detail.request.json",
                "94fde8f5d79bbd699e637fb8c214159bce62ec88eb6e7dec27cda69080ec6769",
            ),
            (
                "11-detail.json",
                "29dc7f18bfde776a45b96a9a7e054b58b7de3c5bc5deb8c235562d308ad2a668",
            ),
            (
                "11-detail.request.json",
                "810fc4254aa7dcd10a7e875568934380ae6fb6c70d987d31320138cf2bd1f46c",
            ),
            (
                "README.md",
                "38f394cc9ae720614e5f385f06d3d69c60e415ebed6bc3c13ff1798820666c50",
            ),
            (
                "SHA256SUMS",
                "dbe7a38a326d6b83f4338f54c97882b25edfc4a649cc9035fc7fb0b0061d264f",
            ),
        ],
    },
    Pin {
        dir: "phone-reader-antigravity-v2",
        manifests: &[(
            "SHA256SUMS",
            "037503e3292a1cc8e84a313b20ec097e7aa7017c0d6961e1f68d929626945612",
        )],
        archived: &[(
            "README.md",
            "94af138a46c5ec095e2fb55e96160ef807f6d44c508e4b8f080b89f09f7a0ac9",
        )],
    },
    Pin {
        dir: "phone-reader-antigravity-v3",
        manifests: &[(
            "SHA256SUMS",
            "545610754cae299b30fb0aae01207d1093ed5aa069ce75987f9024b3e40fc3b4",
        )],
        archived: &[(
            "README.md",
            "7db0a936489f97f64228c73540ea5ef7b17e66207ead696cc0802b6f907bade7",
        )],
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
        dir: "phone-reader-tool-display-v12",
        manifests: &[(
            "SHA256SUMS",
            "73419bdacb82fb7cdcadb267cdd4b7c470b7a8abeef0246d088cdda742729875",
        )],
        archived: &[(
            "README.md",
            "2fca3a5caaa858cbc191a8be2c38840bf45fdbd3e21bb0aac72d27af244f6578",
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
            "944887b88b2951e2037722eb944a5a802bc0a19b4e6d4acf33dab3cb8923f047",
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
        // A chat whose summaries no model may write.
        dir: "mc-app-read-summarizer-cause-v1",
        manifests: &[(
            "SHA256SUMS",
            "03f25e75d30e66752080c1ab91cb5196e2c7a1b3cd31c3c8f8b89681be738689",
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
        dir: "phone-reader-quick-session-v3",
        manifests: &[(
            "SHA256SUMS",
            "5ca47d20eaad09b6ed66335316e015f20da898229620c559e403b316f285c8a4",
        )],
        archived: &[(
            "README.md",
            "034b6593dacd0181fd77c6abb14b9b751f1a9801af8c849e44a1f0e98f448dde",
        )],
    },
    Pin {
        dir: "phone-reader-quick-session-v2",
        manifests: &[(
            "SHA256SUMS",
            "60094dff3a944240f3f5666922bf673dd87b64e24d239af84854a47fc58bdb21",
        )],
        archived: &[(
            "README.md",
            "dabd11d04949ed1b8df172f34cb79bf207cccb95ac3a1c16add6e73bba36bf15",
        )],
    },
    Pin {
        dir: "phone-reader-quick-session-v1",
        manifests: &[(
            "SHA256SUMS",
            "84b435e0ef4c8e0f8fbb0ffc1535fd44774233d6dd5d3e91ecfabeaea030531a",
        )],
        archived: &[(
            "README.md",
            "7572a358b65247b969d139b4188710c4b47c7b9f1eef02265b19473d3f31782c",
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
        dir: "phone-reader-limit-window-v3",
        manifests: &[(
            "SHA256SUMS",
            "bcb2c94b5767e40c0133707cd34184e660d351a776901dbc8879b0de79734b3a",
        )],
        archived: &[(
            "README.md",
            "8237f1cf5f089c5f540f1726dbf76872a162c2864c80e9b1ceb4012d0827db91",
        )],
    },
    Pin {
        dir: "phone-reader-send-awaits-v2",
        manifests: &[(
            "SHA256SUMS",
            "b79b35a1ae93e3a623ce0ff4d111326f8c3f569f978f693c40250f57f5dd5ae7",
        )],
        archived: &[(
            "README.md",
            "a72d273190c941d2c6ab262146406ca3a52be5589d150e1666164dd371c0b873",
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
        dir: "phone-reader-fallback-round-v2",
        manifests: &[(
            "SHA256SUMS",
            "3fde1667a9ea06c7bf1b8d2f57221399fc0cab97c9632cfe9938883c18bfc83a",
        )],
        archived: &[(
            "README.md",
            "18a60cc28bb3fbabb3fc7366ba835844d9eecd7ff4dd1fe889e410e7be006de3",
        )],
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
        dir: "phone-reader-notice-records-aft-v6",
        manifests: &[(
            "SHA256SUMS",
            "98fb94601a475da72e35af13db7d085ca6e8954f06aca46119a34e0a0436c598",
        )],
        archived: &[(
            "README.md",
            "42b2355c4a5a21d2621832cc39fa108c42d357e587d76430a570e4c8c6b2d35e",
        )],
    },
    Pin {
        dir: "phone-reader-simple-hand-off-v6",
        manifests: &[(
            "SHA256SUMS",
            "d9b45ccbe6b244e09d895d958b72c7943b6d4505c0e8115200ab282036098f6b",
        )],
        archived: &[(
            "README.md",
            "f9e01e036fe167d500b8d76a35e643ae8a7beb5f69f528d3745d0f798563755c",
        )],
    },
    Pin {
        dir: "phone-reader-tool-tail-v7",
        manifests: &[(
            "SHA256SUMS",
            "9e2a386997ed784140c8b0d1b2e5a8bacbc0a2d1b32b25f03c74c0e94bac058d",
        )],
        archived: &[(
            "README.md",
            "9861cbe8512fd566886b88449300c3337fd5d61358e31441a3f261db3ad1ff98",
        )],
    },
    Pin {
        dir: "phone-reader-tool-versions-v6",
        manifests: &[(
            "SHA256SUMS",
            "41c8f284f1c12f1473a3fac105b0206d9fefb4668a16a102e3938b307dc774d8",
        )],
        archived: &[(
            "README.md",
            "66fcc552a092b7ad2d2daec51d3b4244331a9c80eeed15242ed8d94ac25b0805",
        )],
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
        dir: "connections-local-mcp-v1.4",
        manifests: &[(
            "SHA256SUMS",
            "36551469d6bdee0093315ecdc32cce8c92d32f1a8daa9cad7d14d99c470bbbbc",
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
        // Service Connections tag permissions-deny-revoke-plexus-v1, aed3201f.
        dir: "permissions-deny-revoke-plexus-v1",
        manifests: &[(
            "SHA256SUMS",
            "b3dde22283e1de38f7c7d238742d768eb0837fb3391f923122c67baaeff979b1",
        )],
        archived: &[],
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
            "9d8a71b1141315895372e4936afb3d4237d9b00814ef7396aac3878965f42c0c",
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
        dir: "login-pair-json-v1",
        manifests: &[(
            "SHA256SUMS",
            "cf6371346f467fe71897bd3d1149940c6b46e733c183bc918be38cd4563b6ba3",
        )],
        archived: &[],
    },
    Pin {
        // Recorded runs of `ck account login --signed-in`, handed over on
        // 24 December 2026 before `ck account`'s own tag for them.
        dir: "login-pair-signed-in-v1-pretag",
        manifests: &[(
            "SHA256SUMS",
            "5837326b04c7a2c66e5b158f0433ac2c5f4f7d6abcdefadd3cb4d4c218405e0f",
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
            "c8edd385c7a0f91a85c9dbd1baa87382f9db769b7999c55004f34477f791bd12",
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
        dir: "login-conditions-v1",
        manifests: &[(
            "SHA256SUMS",
            "ec7cbe46d6e25ff267178804911407bf9da4449cb595f3dbce4673a17b6dd711",
        )],
        archived: &[],
    },
    Pin {
        dir: "grant-card-alternatives-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "e5efa1b97f3b1f336b7a17f13806a667c1eeaa45725c6d332a186b636aeb4a59",
        )],
        archived: &[],
    },
    Pin {
        dir: "grant-card-batch-v1",
        manifests: &[(
            "SHA256SUMS",
            "84dea9e42fb8937b652727b040b47620b8feb9743e64d54d1b03163ff1c42b9a",
        )],
        archived: &[],
    },
    Pin {
        dir: "grant-card-batch-v2.3-pretag",
        manifests: &[(
            "SHA256SUMS",
            "fc0dbde8eff5bdd20e42c18197ffbc88dc05a2c19e01bf2b6fbc5dc9cd76a164",
        )],
        archived: &[],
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
        // The Credential Vault's (claustrum) tag approver-sign-lift-v1.
        dir: "approver-sign-lift-v1",
        manifests: &[(
            "SHA256SUMS",
            "b9fd6707fce6e8baf61eaa4d24002e6a37e11e7fb9b181ab154295de04e2a8cf",
        )],
        archived: &[],
    },
    Pin {
        dir: "shared-permissions-by-tap-v1",
        manifests: &[(
            "SHA256SUMS",
            "6d1a241e6eebc56f1641a93a4cddc4dfc9e50a44b76c6e5682f0ebd2e37e7ef4",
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
        dir: "secret-approve-digests-v1",
        manifests: &[(
            "SHA256SUMS",
            "88aab5a4ee9035a3eb6c7ffdd5c35c2e178cb35eb7becba611e6aeaa828f92a9",
        )],
        archived: &[],
    },
    Pin {
        dir: "grant-secrets-v1.3",
        manifests: &[(
            "SHA256SUMS",
            "7525a342d6c334c7bb1987147da8f1cbdab35b46a1ed0598fa10be97e39780d4",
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
        dir: "grant-card-batch-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "a84f57ca362c9afba61d5005902004c54d362c4cdd35add99f8452eeea9cdd3f",
        )],
        archived: &[],
    },
    Pin {
        dir: "desktop-fleet-local-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "50231f3a09113987a23c4e3db544a105424b63a09ab2554a282d5aad41fcb112",
        )],
        archived: &[],
    },
    Pin {
        dir: "secret-fleet-readers-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "19b1aad4fad52d68b7bf6a01c917a25c3be7bc6a1bbb25f5a16588f88991729a",
        )],
        archived: &[],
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
        dir: "manage-phone-v1",
        manifests: &[(
            "SHA256SUMS",
            "ef9e61775912ef74e9657e4c118091d6c73553bd6f5baef765ac736b40366f36",
        )],
        archived: &[],
    },
    Pin {
        dir: "secret-fleet-readers-v1",
        manifests: &[],
        archived: &[
            (
                "README.md",
                "b1c077ef2ded67355430488be02055e342dc473f9ba340dc51c2fce7e20fc33c",
            ),
            (
                "approve-envelopes.json",
                "3d0976c45747a2eb545aaf6fd8ad068ba323005de101bb7edd98b54f95835042",
            ),
            (
                "card-answers.json",
                "8143724d8f9f9b0f629f6db2e27bd33820ba97519ca881eba24fdffd5b3b7b06",
            ),
            (
                "check.rs",
                "64e52443753ae7c484de8324e86b78c9880e9fb9007ee867e4e776453c0829ec",
            ),
            (
                "flow-requests.json",
                "4bcdd8d407e6af22ff794a6623079c5e5fc697c2239a6961cd6e902750e25179",
            ),
            (
                "removals.json",
                "22d19cd146e3f33d1d950da1ca60fea2685cb8e24eb5eb6d7bfe92de6913e3dc",
            ),
            (
                "switch-cards.json",
                "3741bfff40612a38288bb3dcb7b37eb3ba0b057b09f93f0f4d75387fdf41f8f4",
            ),
        ],
    },
    Pin {
        // The vault's Secrets page fleet samples, handed over before the
        // secrets-page-fleet-v1.2 tag. The folder keeps the name of the first
        // version that was pinned. The manifest covers only cases.json.
        dir: "secrets-page-fleet-v1",
        manifests: &[(
            "SHA256SUMS",
            "9a7cefee57c6d2ed7026ed71f051e3b0dba023da361e24169cfc6368a203d2f0",
        )],
        archived: &[(
            "README.md",
            "dc1a34bd5542723692cbb3e58d17ca863e7c92f268ef964de96845779f165816",
        )],
    },
    Pin {
        dir: "secret-use-envelope-v1.3",
        manifests: &[(
            "SHA256SUMS",
            "9c7924dfcf3120f2f36943b8295d7721bd76444395b6fed9e9332f682d53ab31",
        )],
        archived: &[],
    },
    Pin {
        dir: "secret-use-envelope-v1.2",
        manifests: &[(
            "SHA256SUMS",
            "62854f9fa700c1e811d832cd6ddfd821a13bba1762facdc86ae5fbb2722dff43",
        )],
        archived: &[],
    },
    Pin {
        dir: "secret-use-envelope-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "8961e751beb76882fa404ff9d6e9487dd0203bd5e0038f4233363b3bc0be52e2",
        )],
        archived: &[],
    },
    Pin {
        dir: "secret-use-fleet-statements-v1.9",
        manifests: &[(
            "SHA256SUMS",
            "6aedebca41f6bc7d327cd52a10a0a9479ff4be599e7b2a1456a78d5f014a0e78",
        )],
        archived: &[],
    },
    Pin {
        dir: "secret-use-fleet-statements-v1.8",
        manifests: &[(
            "SHA256SUMS",
            "5770fc10c64b54efdab6ead3985192f1909011601b3f6c35e3d3c2657c9ef49f",
        )],
        archived: &[],
    },
    Pin {
        dir: "secret-use-fleet-statements-v1.7",
        manifests: &[(
            "SHA256SUMS",
            "273c45ebd787a007e73b3ae5d700499d70a5d3daf10942c8719be5e876e83d71",
        )],
        archived: &[],
    },
    Pin {
        dir: "secret-use-fleet-statements-v1.4",
        manifests: &[(
            "SHA256SUMS",
            "9baaf98f9990ddc21c341c24915e00df908307ca755d5c6d82c3ef83a4aba1e4",
        )],
        archived: &[],
    },
    Pin {
        dir: "secret-use-fleet-statements-v1.3",
        manifests: &[(
            "SHA256SUMS",
            "73ab27eb9194b43d7f8709dd9a369c10fa5c3a20929465cdd52ca990dbf9475f",
        )],
        archived: &[],
    },
    Pin {
        dir: "secret-use-envelope-v1",
        manifests: &[(
            "SHA256SUMS",
            "116fb15255708787cf194026fd1aa66fa6498847b1a36be5db9be40413505231",
        )],
        archived: &[],
    },
    Pin {
        dir: "secret-use-fleet-statements-v1",
        manifests: &[(
            "SHA256SUMS",
            "9c68890d3b75eb998ef5627d22e500c51b092c37a7b8c7f4569a419a15e9d209",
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
        dir: "grant-secrets-v1.2",
        manifests: &[(
            "SHA256SUMS",
            "536eae53551e114670b4ea9973bb423975286e8ced9201d9cfd521cbb6807ee4",
        )],
        archived: &[],
    },
    Pin {
        dir: "grant-card-secrets-v1.2",
        manifests: &[(
            "SHA256SUMS",
            "a3a22c47f040e38cf5642edad732d9bc3254bdf93f8275a6990716794ebb1ed0",
        )],
        archived: &[],
    },
    Pin {
        dir: "grant-card-v2.3",
        manifests: &[(
            "SHA256SUMS",
            "7b29b86b68c436e4c6a830be305535f336c64e710249752406c6ca571b8fcf39",
        )],
        archived: &[],
    },
    Pin {
        dir: "grant-card-v2.1",
        manifests: &[(
            "SHA256SUMS",
            "06cca439c743d8a8aa649d4954e27582637bd0aeeb87082d8e410839638af9e3",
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
        dir: "chat-list-draft-6",
        manifests: &[(
            "SHA256SUMS",
            "c8508a514cce23b32ebd9ebf611e7a8046dbfe9ecb01127c8ee8a373a6ab6d2a",
        )],
        archived: &[],
    },
    Pin {
        // Chat Views (occipital), tag chat-list-voice-call-v2: a voice call that
        // ended, as an entry of a kind of its own.
        dir: "chat-list-voice-call-v2",
        manifests: &[(
            "SHA256SUMS",
            "8185ce2682e84bd7d08d19bfae67b2fa04ea19bb649c43a0d44ea480b3cf624b",
        )],
        archived: &[],
    },
    Pin {
        // Chat Views (occipital): a chat whose program stops and comes back,
        // while it is open and when it is opened.
        dir: "chat-list-runner-away-v1",
        manifests: &[(
            "SHA256SUMS",
            "084d280862cfea02dfbb0cc1ab00dbe7de3f2bb4fb31dd52869e2f361a20335d",
        )],
        archived: &[],
    },
    Pin {
        // Chat Views' (occipital's) tag chat-list-stopped-v2: the words that the
        // person stopped a Fonso at, on two devices, and a stopped message to
        // the person.
        dir: "chat-list-stopped-v2",
        manifests: &[(
            "SHA256SUMS",
            "627630ab7fe6e4812d79e5ac4dd57fdfbff9e003fd030f5b3fcb14e7f3f3726f",
        )],
        archived: &[],
    },
    Pin {
        // Chat Views (occipital), tag chat-list-stopped-call-v2: every way a
        // call of a tool can end.
        dir: "chat-list-stopped-call-v2",
        manifests: &[(
            "SHA256SUMS",
            "8f28f5d782b1a444d96b511a35159dc2a13146f3fc9d871f3e6bbf6386a52edb",
        )],
        archived: &[],
    },
    Pin {
        // Chat Views (occipital), tag chat-list-switched-v2: a chat before a
        // change of its harness, after it, and after the way back.
        dir: "chat-list-switched-v2",
        manifests: &[(
            "SHA256SUMS",
            "97ca5a7208e3e00b3b2d386fa1e36aa8783153a0eeb52ba32f16b8111c83d8cf",
        )],
        archived: &[],
    },
    Pin {
        // Chat Views (occipital), tag chat-list-vault-wait-v1: a message that
        // waits for the Credential Vault, and one that waited in vain.
        dir: "chat-list-vault-wait-v1",
        manifests: &[(
            "SHA256SUMS",
            "f26f9323fb3179e21bc163552397f4bc77530b5a52a8bdbfbcf1a16a2fcfeda3",
        )],
        archived: &[],
    },
    Pin {
        // Chat Views (occipital), tag chat-list-changed-by-v1:
        // messages that installed modules changed on their way to the model.
        dir: "chat-list-changed-by-v1",
        manifests: &[(
            "SHA256SUMS",
            "d975c6674d5dd9d3240192fc767cca04a56b445c0db33d66edc8875f4005697d",
        )],
        archived: &[],
    },
    Pin {
        dir: "chat-list-played-draft-6",
        manifests: &[(
            "SHA256SUMS",
            "16a63120ab36aed82bd03d67579d6e7d74352dee65fba10c9f9f1774135710c4",
        )],
        archived: &[],
    },
    Pin {
        dir: "grant-repository-owners-v1",
        manifests: &[(
            "SHA256SUMS",
            "8d11bf7e0e37b66a6b41ef1a12bbb4cbb51d9d6e1f26b65214a3d2a24aeb351e",
        )],
        archived: &[],
    },
    Pin {
        dir: "grant-payload-v2.1",
        manifests: &[(
            "SHA256SUMS",
            "0158b5dbf106af81c442f78357b57745d8ac2adc88da8fa6e7b4e1fa10a60423",
        )],
        archived: &[],
    },
    Pin {
        dir: "grant-card-v1",
        manifests: &[(
            "SHA256SUMS",
            "299418c6d12fd56e211aebca01c428b7f5ec36631a72e6b1fea06ff686626de7",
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
        dir: "agent-archive-v1",
        manifests: &[(
            "SHA256SUMS",
            "1f1af1c41623f901a58765993d1447ef3809630d2b2c61eaef45b171f406b488",
        )],
        archived: &[],
    },
    Pin {
        // Backup and Restore's (engram's) tag engram-backup-app-v10, at
        // c6602bc7. The folder kept its name from v5.
        dir: "engram-backup-app-v5",
        manifests: &[(
            "SHA256SUMS",
            "47fab6d64b64cd9c4a1f1ba4a0c40602c94d5db50a27833b9a8f170f23c5acc0",
        )],
        archived: &[],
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
        // Backup and Restore's (engram's) tag engram-backup-join-v1.6, at
        // 78e467b0: a second computer uses the account's backups, one that
        // fell out of them comes back, and one that shares its entry with a
        // copied computer gets a backup of its own. The manifest is this
        // repository's own and covers the producer's README too.
        dir: "engram-backup-join-v1",
        manifests: &[(
            "SHA256SUMS",
            "ec8f07edf96e199a9a7a5d2a92604d509df94b05c28b6b3ec69aa782f0b5a5d8",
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
        dir: "grant-payload-v1",
        manifests: &[(
            "SHA256SUMS",
            "83d6e4916f361bda71faf9e443e14dabfe8a117a21ae1ebf4e19c2415ec79f4b",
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
        // Chat Views' tag phone-reader-aft-read-side-v1 at 6086d5f2. Its
        // manifest covers the requests and replies, but not the README.
        dir: "phone-reader-aft-read-side-v1",
        manifests: &[(
            "SHA256SUMS",
            "e295c556f9a8436065bd13e217cb6b7b42b5a023d9f341a7461b5866401ec9e2",
        )],
        archived: &[(
            "README.md",
            "fc2bc618ba4cf0964cd03a0ef9b4a7da00d07e6e18b7ed49ea0bf093dfe699fd",
        )],
    },
    Pin {
        // Keep both Chat Views recordings: the same open chat can receive
        // new summary words before its older read finishes.
        dir: "phone-reader-aft-read-side-v2",
        manifests: &[(
            "SHA256SUMS",
            "e0f7cbff75af1946f4e8df6259834db630b255cdc47472fa56ebfe136e80c329",
        )],
        archived: &[(
            "README.md",
            "8797f3070b2ea2dd64e9f86465c63db5438359963b3bf8e1fd558079b6844b78",
        )],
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
        dir: "secret-home-vectors-v2",
        manifests: &[(
            "SHA256SUMS",
            "8b9017670466971ae48f858809703b8628ad5329ed3c5878b405315803410b2f",
        )],
        archived: &[],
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
        dir: "ability-access-pretag-b56a756c",
        manifests: &[(
            "SHA256SUMS",
            "b56a756cbb4deeb6c211a09d1dade405bc06da4a411e1d1352618cfb5da298d6",
        )],
        archived: &[(
            "README.md",
            "28fed4fbf921e5ed6b4f1e78ceff818add5c8c6e93c371f28243035c275f0f97",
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
        dir: "thalamus-harness-install-v1.5-pretag",
        manifests: &[(
            "SHA256SUMS",
            "1540ee8d5546eee2bf94d29c97e6230ee41b433e5ff4004e750a696cef67ffaa",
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
        // Connected Devices' pairing watch and confirm samples, handed over on
        // 24 December 2026 before its tag, which comes with today's version.
        dir: "pairing-qr-watch-v3-pretag",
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
        dir: "phone-reader",
        manifests: &[(
            "SHA256SUMS",
            "bf3b9106c2e491ecfe715b99b5bd4f43f03246aa14f817ee1d2f9c3e2926034d",
        )],
        archived: &[],
    },
    Pin {
        dir: "phone-reader-broca-completion-v1",
        manifests: &[(
            "SHA256SUMS",
            "8e99a634f49bcc327c5e39c95789edaa73269658036698263f4cdf479588d1bc",
        )],
        archived: &[],
    },
    Pin {
        dir: "occipital-reader-samples-v4",
        manifests: &[(
            "SHA256SUMS",
            "9bcbbf39d877f126dfd367f3b7f1a0df98524bfbd1186e5b80b02b63d0afac80",
        )],
        archived: &[],
    },
    Pin {
        dir: "phone-reader-queued-sends-v1",
        manifests: &[(
            "SHA256SUMS",
            "8494c78eba5daca4357b5987b4ea0dc52c0e6f6456ce765575df6a2887d6211b",
        )],
        archived: &[],
    },
    Pin {
        dir: "phone-reader-stop-v1",
        manifests: &[(
            "SHA256SUMS",
            "84aeaa82df38cbe9e9555e87e8c64acf7aaaa7e19d30cd386c7bdf253c0cd93b",
        )],
        archived: &[],
    },
    Pin {
        dir: "phone-reader-tool-error-v1",
        manifests: &[(
            "SHA256SUMS",
            "1f2748993eacfcbf2ef3f35de02a40dcf06670fa38adea5bdaa9028c95384135",
        )],
        archived: &[],
    },
    Pin {
        dir: "phone-reader-upload-reference-v1",
        manifests: &[(
            "SHA256SUMS",
            "b953131b3e127638f9f2095f8ab59f9db9ff145f6c13bb496b1fb5944aa2193d",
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
        // The vault (claustrum) hand-over secret-key-unusable-v1 on
        // 24 December 2026 before its tag, at commit 6c50cb64: new service
        // keys refused as unusable, and a corrected key then stored under
        // the same name. `SHA256SUMS` covers the eight JSON samples, not
        // README.md (PROVENANCE.md says why).
        dir: "secret-key-unusable-v1",
        manifests: &[(
            "SHA256SUMS",
            "1eb745891e5ea308433a6833a58c71ef209a4e9de14786b2f51c160a152f42aa",
        )],
        archived: &[(
            "README.md",
            "72a7e819e8e05fce8e40bdb78d4e5525a984e41f30735db3e43468d6eff0dae2",
        )],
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
fn pins_match_published_checksums() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    for pin in PINS {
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
}
