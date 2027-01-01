//! Chat Views supplies these recordings from the cortexkit/occipital
//! repository. The revisions below refer to that repository, not the app.

use super::Pin;

pub(super) const PINS: &[Pin] = &[
    Pin {
        dir: "chat-list-awaits-record-v1",
        manifests: &[(
            "SHA256SUMS",
            "c277fc79283c7a178ce56e15fb4e74c0eabaabe3ae4ca1d6b66d79eb1b2c36c6",
        )],
        archived: &[],
    },
    Pin {
        dir: "chat-restore-waiters-v1.2",
        manifests: &[],
        archived: &[(
            "thal-waiters-v1.2-468628ae.json",
            "d7bad8e927474bc90704e5326e58afe26b0651bf582cc6747a1aba7ac252a93b",
        )],
    },
    Pin {
        dir: "chat-effort-refusal-1229",
        manifests: &[(
            "SHA256SUMS",
            "ebe86425dd794aab985a8ef3013617ca549a67f7ace2bde6b10c9330eeef7d56",
        )],
        archived: &[],
    },
    Pin {
        dir: "chat-retry-unsent-v2",
        manifests: &[(
            "SHA256SUMS",
            "34426f0d9d220a4f80e1683547d1ecab95a58c15c2f19e04c5e4ee6b8ca61e0e",
        )],
        archived: &[],
    },
    Pin {
        dir: "chat-list-pool-reset-v2",
        manifests: &[(
            "SHA256SUMS",
            "bc8c93fdb10a513bc99fe28fbd554dde6e4d83dad415b752da1e4100099e5ae1",
        )],
        archived: &[],
    },
    Pin {
        dir: "chat-pool-projections-1228",
        manifests: &[],
        archived: &[
            (
                "broca-pool-012.json",
                "8f5fee4c211f413eb97eeab26c18cb62a440a7ae5845524e325636d317a1f393",
            ),
            (
                "broca-pool-8708d283.json",
                "ddf982c53cece2abbd3f9f598aedf0ab14171e879edb268a60a0870fe03dcb8f",
            ),
            (
                "thal-reset-103.json",
                "0b37a67f1cd544ec2f1202ee1f9fee2189a72f49c0ec921d509981ba5e1776b7",
            ),
        ],
    },
    Pin {
        dir: "chat-reset-repeated-enqueue-1228",
        manifests: &[],
        archived: &[(
            "repeated-enqueue-8aa24e8f.json",
            "c2e34592bf3781fd81b64e784780db1058c46c59de57168620d1780464e5a594",
        )],
    },
    Pin {
        dir: "chat-list-retry-unsent-v3",
        manifests: &[(
            "SHA256SUMS",
            "c1a81200393bcdd69968aa910149d2e62a7e0c8a19b941c80eb4bd88ca247045",
        )],
        archived: &[],
    },
    Pin {
        dir: "chat-list-retry-unsent-v1",
        manifests: &[(
            "SHA256SUMS",
            "262c422e91c680c2cb7a7a087e86269e3847c18d838e93dac078e26f6da7ced3",
        )],
        archived: &[],
    },
    Pin {
        dir: "chat-retry-unsent-v1",
        manifests: &[(
            "SHA256SUMS",
            "80c5556f49796e915952a27e4fd8a5eb4d6ca673aeaa4db13b5f541c55394824",
        )],
        archived: &[],
    },
    Pin {
        dir: "chat-list-model-change-v1",
        manifests: &[(
            "SHA256SUMS",
            "a80bba0794900484fd93423ec5e9af1d5e46c6eadc5cc90cca599df4dcdc3ab7",
        )],
        archived: &[(
            "README.md",
            "3993c82e060faa442b5564bc63d8072e6dead8a221145069948bc9254227b59f",
        )],
    },
    Pin {
        // Chat Views' three paths for a changed spending approval. The
        // recording manifest covers the JSON files but not the README.
        dir: "chat-list-spending-placement-v1",
        manifests: &[(
            "SHA256SUMS",
            "25e297eb7fba156f2e129be9dd34e12556879f1c40e33ba788ae36f3310130c2",
        )],
        archived: &[(
            "README.md",
            "90f13bed2b04dc2ccc4661369cab2d696aed217cb911d75e1ef89fada9fe6852",
        )],
    },
    Pin {
        dir: "chat-list-folder-gone-v2",
        manifests: &[(
            "SHA256SUMS",
            "588d319b3babaec663defb2ebd08e180e0b537636d84c3fd422139fcfeaeac5e",
        )],
        archived: &[(
            "README.md",
            "dc6d6656e2c51e5d3b8948a2ea9b452898ba806dc32fdf4589c7ab4533355b33",
        )],
    },
    Pin {
        dir: "chat-list-kept-ends-v2",
        manifests: &[(
            "SHA256SUMS",
            "21feed4bc56864c368f6c76d86a3ce7ae4cbb21fd02cd30ff3108bc29191d4be",
        )],
        archived: &[(
            "README.md",
            "0ea252a606f73efee438550e15d29bb213a01abccd1a9c8f9080f14aabbc8f56",
        )],
    },
    Pin {
        dir: "chat-list-spending-unsettled-v1",
        manifests: &[(
            "SHA256SUMS",
            "2754b590031bb846150057f5122fa9c6f8d429418dcccfa5aedda6313ec85720",
        )],
        archived: &[(
            "README.md",
            "2944c0da5eb1f1f3c041971d883bed0cb893bdd47de4efe47ef0aaf4030a52f0",
        )],
    },
    Pin {
        dir: "chat-list-spend-check-v1",
        manifests: &[(
            "SHA256SUMS",
            "47405c2f53fd9486a357c86dcf8e8f809c15ef0f2c724b98ba9075d78407002b",
        )],
        archived: &[(
            "README.md",
            "02a2218c1d4459d45a369fa252d870be8ced6457eb84ab5294e2aaa7b6f88760",
        )],
    },
    Pin {
        dir: "chat-list-account-wait-v1",
        manifests: &[(
            "SHA256SUMS",
            "a80aed89f2b11639d193a662c4603f1711260b93601c627f176860f9a4115969",
        )],
        archived: &[(
            "README.md",
            "c9153cde987a0b953bbbd3e24de5b1d09b34b18d9150e7471e949064596ec9bc",
        )],
    },
    Pin {
        // Chat Views' chat-list-queued-refusals-v1 before the tag. These
        // are entries before the list assigns their revision.
        dir: "chat-list-queued-refusals-v1",
        manifests: &[(
            "SHA256SUMS",
            "f4a70866aeea60989f66f3fc5185ce1bc752d874b8c663a2e92853177d956f97",
        )],
        archived: &[(
            "README.md",
            "d0cddcb953cc6b564b443a1b18b50eead1c9e9f30e0464236b96cac91217d4bb",
        )],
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
        dir: "chat-list-stop-all-v1",
        manifests: &[(
            "SHA256SUMS",
            "f28563ccbf77889df7f190db2fa97bd3e101979f76fef7b101c45a3b71b4eef7",
        )],
        archived: &[(
            "README.md",
            "8327679058a0051dff8e13a2ac8b777af87ec1c942ca9c7ab75a7e70751bea78",
        )],
    },
    Pin {
        // Chat Views' (occipital) recordings of a message that waits for a
        // Fonso the person put to sleep, copied on 26 December 2026 from its test
        // vectors at 723cb597, before their tag.
        dir: "chat-list-asleep-v1",
        manifests: &[(
            "SHA256SUMS",
            "70ab6ad39aeebbc5704a1c031e78809df33f886e451081c158e7343ea2216db6",
        )],
        archived: &[(
            "README.md",
            "7fa287fe0c009ddf09d5c51433e8bed7f30c456de82727946fda05672f5769f8",
        )],
    },
    Pin {
        dir: "chat-list-key-refused-v1",
        manifests: &[(
            "SHA256SUMS",
            "f143127bf482d061d02a82eeccfb38b801a940150d8353d30dacc450b4252266",
        )],
        archived: &[(
            "README.md",
            "15abb39d3d1edc5f8f1e8d4cbd99104d14a9aadde83ead3dffdc2b77c783fafc",
        )],
    },
    Pin {
        // A message held for the backup, a paused reply or the vault.
        dir: "chat-list-holds-v1",
        manifests: &[(
            "SHA256SUMS",
            "20c05eab43f7ccdc52d8aa4ab62ee5fefe71bf21e8b908530b7e290c19929507",
        )],
        archived: &[(
            "README.md",
            "815b3a5daf935acec4ee5a411f74d80c9a732e00f175c83db15521437266ccdf",
        )],
    },
    Pin {
        dir: "ask-open-again-v1",
        manifests: &[(
            "SHA256SUMS",
            "2fec3f097be9716cdd297d8d0c9c94023f67b9e383298b93719f737b06bb9724",
        )],
        archived: &[(
            "README.md",
            "bf2bbe34959d12d3b4a07cd1e321ebd65cec9b098fd2145f4e0be2bb347e12f3",
        )],
    },
    Pin {
        // Agent Coordination's (prefrontal) notices from a message, with the
        // message's tags beside its plain words, from version 0.1.12.
        dir: "say-notice-app-v1.1",
        manifests: &[(
            "SHA256SUMS",
            "f4fbd5de3c12362389ff91d1f66bb943ee72aa8392f7827ac6b49f57cb53d60d",
        )],
        archived: &[(
            "README.md",
            "0228edfa5d9b0b63bc99ffefc1e21e629dfe1c1337fff35e3c08e6479f171635",
        )],
    },
    Pin {
        // Chat Views' (occipital) recordings of what a message it kept ended
        // with, copied on 26 December 2026 from its test
        // vectors at 723cb597, before their tag.
        dir: "chat-list-kept-ends-v1",
        manifests: &[(
            "SHA256SUMS",
            "94d902d2566c5d0ac588c6127c4877317641f902ebfad8b89593f5a0543eb61c",
        )],
        archived: &[(
            "README.md",
            "337f4337fc1d01aad2173b710276455ea83959d1dc647e21107b2545abf90197",
        )],
    },
    Pin {
        // A chat that isn't back from the backup, on read and on send.
        dir: "chat-list-restoring-v1",
        manifests: &[(
            "SHA256SUMS",
            "829948f50e105243a1e86be7381275a32dcf0da2972e1c18bb1b6daba85d1d44",
        )],
        archived: &[(
            "README.md",
            "0b9202c3bf1d3c7d1e94b382a583ceb79cfcf046dd4a0070c8b16d6f45c244df",
        )],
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
];
