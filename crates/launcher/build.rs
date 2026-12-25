//! Gives the Windows launcher the same finished icon and product metadata as
//! the app, without running a resource tool on another operating system.

#[cfg(windows)]
use std::{env, path::Path};

fn main() {
    #[cfg(windows)]
    {
        // A build script is compiled for the host. This also leaves a Windows
        // host building a non-Windows target with no resource work to do.
        if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
            return;
        }
        let icon =
            Path::new(&env::var("CARGO_MANIFEST_DIR").expect("Cargo sets the manifest directory"))
                .join("../../assets/icon/Alfonso.ico");
        println!("cargo:rerun-if-changed={}", icon.display());
        let mut resource = winresource::WindowsResource::new();
        resource
            .set_icon(icon.to_str().expect("the repository path is UTF-8"))
            .set("ProductName", "Alfonso")
            .set("FileDescription", "Alfonso")
            .set("CompanyName", "CortexKit");
        resource
            .compile()
            .expect("Windows icon and version resource");
    }
}
