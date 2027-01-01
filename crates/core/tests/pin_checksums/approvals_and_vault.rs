use super::Pin;

pub(super) const PINS: &[Pin] = &[
    Pin {
        dir: "folder-choice-v1",
        manifests: &[(
            "SHA256SUMS",
            "37673808465d79cb92614634ea5a86872fffeb778fcf0d4d3a6dfbe297fe2d17",
        )],
        archived: &[],
    },
    Pin {
        // Approvals' pretag recordings of a program asking for a password,
        // from 20d947de. The manifest covers the producer's README too.
        dir: "secret-program-input-v1",
        manifests: &[(
            "SHA256SUMS",
            "9d1494b7b2e29418829b2b764e1090f4817472f7cded48915aaae29ac6cd724d",
        )],
        archived: &[],
    },
    Pin {
        dir: "config-plan-files-v1",
        manifests: &[(
            "SHA256SUMS",
            "86dc655f5976d1ffb2600b58d081220f72632a4843922ad36d8b0a2192091915",
        )],
        archived: &[],
    },
    Pin {
        dir: "config-plan-v5",
        manifests: &[(
            "SHA256SUMS",
            "1b3a09b9961b960e57a4648ac6ece38a9eb4ef803782a8416dadeefb6bf29703",
        )],
        archived: &[],
    },
    Pin {
        dir: "config-consent-v7.0",
        manifests: &[(
            "SHA256SUMS",
            "7a835e85226942144f80623b7ef5fca00cc6834c10a427a52510c877824f391f",
        )],
        archived: &[],
    },
    Pin {
        dir: "config-consent-v7.1",
        manifests: &[(
            "SHA256SUMS",
            "1fc9d82d759b193bbe1ac84f36507118e6abef94f2a1f0bed23d892e1be6aefb",
        )],
        archived: &[],
    },
    Pin {
        dir: "presence-result-vectors-v1.0",
        manifests: &[(
            "SHA256SUMS",
            "482efb09339a788462cc41ffa36649e252389312d7f299119d5a6ff162d27d8b",
        )],
        archived: &[],
    },
    Pin {
        dir: "config-plan-filed-v1",
        manifests: &[(
            "SHA256SUMS",
            "2af31f9c15a1c02980769542e3b22ad0c7a67408c1397b045df9c2a13444edf5",
        )],
        archived: &[],
    },
    Pin {
        dir: "config-plan-filed-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "0b68a22086b58dee6cc58f1d581ee40863d661a6acebfe5d215c9b432dc4090f",
        )],
        archived: &[],
    },
    Pin {
        dir: "config-plan-authors-v1",
        manifests: &[(
            "SHA256SUMS",
            "6eca98fb085c112d7520477b0c4a6f504c4adde812a392d8434a555b65fbad54",
        )],
        archived: &[],
    },
    Pin {
        dir: "answer-history-v1.4-pretag",
        manifests: &[(
            "SHA256SUMS",
            "e716fbbf5d2b039ccd3bcc70adca828c5097b69f1cebc8a8bbf23f265541a93e",
        )],
        archived: &[],
    },
    Pin {
        dir: "approvals-history-given-v1",
        manifests: &[(
            "SHA256SUMS",
            "13baaf928920fd64e01a4fb0fbeea10b3b8c9ab8ed89db8a0fd1cd9121af1c11",
        )],
        archived: &[],
    },
    Pin {
        dir: "approvals-history-given-v1.2",
        manifests: &[(
            "SHA256SUMS",
            "be7372078d85ef03bb7b16a4918f5ae9d9e1d0107954b728c98f57d2a791c6a7",
        )],
        archived: &[],
    },
    Pin {
        dir: "approvals-history-removals-v1",
        manifests: &[(
            "SHA256SUMS",
            "1f45bf9a0e7e95be0f36a0174734349259df0a9dc3f778b1228a4886806fa432",
        )],
        archived: &[],
    },
    Pin {
        dir: "approvals-history-removals-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "35348f2254fda151f11d9c2b05cd96cb591752c77c4a793cc5ef4ab57f5b93ef",
        )],
        archived: &[],
    },
    Pin {
        dir: "consent-requester-astrocyte-run-v1",
        manifests: &[(
            "SHA256SUMS",
            "f1af984554ab37048f02f26be68fe00eb472091f95e70f96a6e5ee3cc589b1cc",
        )],
        archived: &[],
    },
    Pin {
        // A card with no deadline waits until somebody answers it.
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
        // The Credential Vault's own keys for a port or an IP address.
        dir: "secret-rule-port-vault-v1",
        manifests: &[(
            "SHA256SUMS",
            "17c51da87f1221acba7b11c87d96639c0f26b2fd3e3f34be80d503f33231613d",
        )],
        archived: &[],
    },
    Pin {
        // The Credential Vault's (claustrum) samples of a sign-in that moves
        // to another of the person's computers, copied on 26 December 2026
        // before their tag. The manifest covers the README too.
        dir: "login-move-v1-pretag",
        manifests: &[(
            "SHA256SUMS",
            "1cab8baea2325bf029badc863f34644efd788ee481bfde810a9dc13b8d752d6b",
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
        dir: "login-finish-v1",
        manifests: &[(
            "SHA256SUMS",
            "eed01614470a264727938783a3cc18557247f172905453e765d7c4a63e37556f",
        )],
        archived: &[],
    },
    Pin {
        // Handed over by Approvals before its tag: requests that close because
        // the person stopped the Fonso.
        dir: "consent-person-stopped-v1",
        manifests: &[(
            "SHA256SUMS",
            "dfe0557126ec5df179cfaa0cdcfc72b77074f45bd678f3052bf347ababc8f6a0",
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
        // Cards for saved keys whose rules name a port or an IP address.
        dir: "secret-rule-port-v1",
        manifests: &[(
            "SHA256SUMS",
            "4fd447fcbff75e9ac42d8dbf44315298dab7101432f5f159d00a81e028b58d8e",
        )],
        archived: &[],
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
        dir: "login-account-change-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "e53aa7f5aec4cbce761e96acd82d4837dfeca26a2a7aa74184ab013b59329bc3",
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
        // Google sign-in for Gemini CLI and Antigravity (claustrum, login-google-v1).
        dir: "login-google-v1",
        manifests: &[(
            "SHA256SUMS",
            "3ebf45bfbb4a09c301b8184396bdf4aa702ecd3d69bae1ff1181fa387d70e575",
        )],
        archived: &[],
    },
    Pin {
        // Which keys offer a media choice (claustrum, vault-safety-settings-vectors-v1.1).
        // The manifest covers only the samples, not README.md.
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
        // Providers that require the person's own OAuth client (claustrum, login-providers-own-client-v1.1).
        dir: "login-providers-own-client-v1",
        manifests: &[(
            "SHA256SUMS",
            "90db8db07ddae3bf53b92fe0755d4589c049817746f01fdb29f31b656f611e87",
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
        dir: "ck-setup-join-v1.1-pretag",
        manifests: &[(
            "SHA256SUMS",
            "39de9a3cd7d9a3f18f5055ca56f65678b0adfadd75e94cd797411212b7698789",
        )],
        archived: &[],
    },
    Pin {
        dir: "login-pair-new-computer-v1",
        manifests: &[(
            "SHA256SUMS",
            "2930da3c2a9ce61cfd91c7a16d94ee73140a9f2722a7e7969509d2919b71cb27",
        )],
        archived: &[],
    },
    Pin {
        dir: "login-pair-new-computer-v1.1-pretag",
        manifests: &[(
            "SHA256SUMS",
            "20669c7e2dc5038325d754edf786d82dce84d70997181a08920528a1715d6068",
        )],
        archived: &[],
    },
    Pin {
        dir: "login-pair-sign-in-json-v1",
        manifests: &[(
            "SHA256SUMS",
            "04d7644fdd2fc8d6e4bad0307998a2f853ecfc8b134471a4eaf16ea92bade43d",
        )],
        archived: &[],
    },
    Pin {
        // Recorded runs of `ck account login --signed-in`, handed over on
        // 24 December 2026 before `ck account`'s own tag for them.
        dir: "login-pair-signed-in-v1",
        manifests: &[(
            "SHA256SUMS",
            "5837326b04c7a2c66e5b158f0433ac2c5f4f7d6abcdefadd3cb4d4c218405e0f",
        )],
        archived: &[],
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
        dir: "grant-card-batch-v2.1",
        manifests: &[(
            "SHA256SUMS",
            "0a46317bb028ad668ce44a95999c97c5d198c596a46e15a1ed1aeee9ce85a854",
        )],
        archived: &[],
    },
    Pin {
        // How the vault signs “Allow again” (claustrum, approver-sign-lift-v1).
        dir: "approver-sign-lift-v1",
        manifests: &[(
            "SHA256SUMS",
            "b9fd6707fce6e8baf61eaa4d24002e6a37e11e7fb9b181ab154295de04e2a8cf",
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
        dir: "grant-card-batch-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "a84f57ca362c9afba61d5005902004c54d362c4cdd35add99f8452eeea9cdd3f",
        )],
        archived: &[],
    },
    Pin {
        dir: "secret-card-day-v1",
        manifests: &[(
            "SHA256SUMS",
            "28523321f9fcb22d30a9a10f5bb5bfc7325e2da24c8a02ddf2d10c4ed18f77f5",
        )],
        archived: &[(
            "README.md",
            "0e0dd94db2419f5b95d435a1e6b7a7821cdf4ed0e81f3f9c0ce46ef1535b3215",
        )],
    },
    Pin {
        // Approvals includes both the sign-in action and the older client's
        // decline-only answer. The manifest covers the README too.
        dir: "secret-sign-in-v1",
        manifests: &[(
            "SHA256SUMS",
            "fcb22081a009aaf963c64827fd0d39547a103b49dec90cbee9a6de5eb7e51eea",
        )],
        archived: &[],
    },
    Pin {
        dir: "secret-sign-in-release-v1",
        manifests: &[(
            "SHA256SUMS",
            "de83c2f0439e3abd23aad7b35ac39c99c80cf6eaf9499212cc951362663d6008",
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
        dir: "grant-payload-v1",
        manifests: &[(
            "SHA256SUMS",
            "83d6e4916f361bda71faf9e443e14dabfe8a117a21ae1ebf4e19c2415ec79f4b",
        )],
        archived: &[],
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
        dir: "recovery-transfer-v1",
        manifests: &[(
            "SHA256SUMS",
            "7c4e971b0f961cdf107677e68f85bb69aa865a0c043149b4e3f9b19a48f315c9",
        )],
        archived: &[],
    },
    Pin {
        dir: "recovery-transfer-allow-v1",
        manifests: &[(
            "SHA256SUMS",
            "c8900c7288021e0d7c35d381c227e3ddf61a6bd209d94bf5cb20ba4ab794c4ab",
        )],
        archived: &[(
            "README.md",
            "b8e869edb798434e92f7d5850f897231ab9514679599a2956ffdf1d6823fc1a9",
        )],
    },
    Pin {
        dir: "vault-recovery-transfer-served-v1",
        manifests: &[(
            "SHA256SUMS",
            "b3593f565165b4ee39a8b318479fb2e333dfbfee3db33391c1798f2bb84d5ee1",
        )],
        archived: &[],
    },
    Pin {
        dir: "vault-recovery-transfer-statements-v1",
        manifests: &[(
            "SHA256SUMS",
            "8154dee8611b7374b0818fd35a0108028f3527af43b6524a4187f56a40390872",
        )],
        archived: &[],
    },
    Pin {
        dir: "vault-recovery-transfer-owner-v1",
        manifests: &[(
            "SHA256SUMS",
            "f921754a73fa0991bd197fd285bacd6f753ab3abaeba20454708dab60fc24081",
        )],
        archived: &[],
    },
    Pin {
        dir: "vault-recovery-transfer-undo-1229",
        manifests: &[(
            "SHA256SUMS",
            "6991b1b319190b68041e610d77ac33a42c9ad377de90ab375c598df2bef77a13",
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
        dir: "grant-hour-v1",
        manifests: &[(
            "SHA256SUMS",
            "ed236949b7c948897ce0ec26c871ddacc173a178188320494b480265e9ada983",
        )],
        archived: &[],
    },
    Pin {
        dir: "secret-hour-v1",
        manifests: &[(
            "SHA256SUMS",
            "78b3e09023c5688652bd2a9000cece5ddff557e2655cdc76d9b5674622d48fe2",
        )],
        archived: &[],
    },
    Pin {
        // The vault's list of secrets with sudo passwords of the person's other
        // computers, copied on 26 December 2026 before its tag. It came
        // without a manifest.
        dir: "secret-list-other-computers-v1-pretag",
        manifests: &[],
        archived: &[
            (
                "README.md",
                "41f6cb79979ee27f73ae67ce14a762d13fde2bb7b865d155f00c5e14ce596140",
            ),
            (
                "samples.json",
                "ff099365de3175a8832b2ba8d0b0f0077b8c43321ded997e51c7ceab46806294",
            ),
        ],
    },
    Pin {
        dir: "shown-grants-v1",
        manifests: &[(
            "SHA256SUMS",
            "28ae4c52e8114d1f1a9c5b185d3b36a1daedbcd1e1fceaca78bc98b1a999c9e0",
        )],
        archived: &[],
    },
    Pin {
        dir: "secret-delete-elsewhere-v1",
        manifests: &[(
            "SHA256SUMS",
            "6220d2e37b817b31052958af207a78ec4805cf193e14b7de29e88ad3bc4909bf",
        )],
        archived: &[(
            "README.md",
            "bc7aaf1e6a6c9a0acfc5cd3dde110ab5511567c61c51a7d3cc08f786f356c4ec",
        )],
    },
];
