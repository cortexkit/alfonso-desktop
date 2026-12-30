use super::Pin;

pub(super) const PINS: &[Pin] = &[
    Pin {
        dir: "desktop-device-removal-v1",
        manifests: &[(
            "desktop-device-removal-v1.sha256",
            "25c123a66115c47a44eda882f74b7f4b457393e010d09639527df1738f65017e",
        )],
        archived: &[(
            "desktop-device-removal.md",
            "fa3ac825ad4a3523f54b23cd56c2ac1498fa6b27b5a5fc2401d1842fc6ca0a5e",
        )],
    },
    Pin {
        dir: "secret-copies-v1-pretag",
        manifests: &[(
            "SHA256SUMS",
            "09994d75ad152c2ade346ce9fa7624efadbb61f991ccd47c4f3ab37b0e5540e7",
        )],
        archived: &[],
    },
];
