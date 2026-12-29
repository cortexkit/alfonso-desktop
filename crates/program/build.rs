//! Gives the Windows program its icon and its version.

fn main() {
    #[cfg(windows)]
    windows_resources();
}

/// Embeds the finished icon unchanged, and the version of the app, which is
/// the library's: its build script hands it on. This script itself is compiled
/// for the host, so the target check must read Cargo's target environment
/// rather than use `cfg!`.
#[cfg(windows)]
fn windows_resources() {
    use std::env;
    use std::path::Path;

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let version = env::var("DEP_ALFONSO_DESKTOP_VERSION").expect("the library says its version");
    let manifest = env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR");
    let icon = Path::new(&manifest).join("../../assets/icon/Alfonso.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    // Windows can treat a program named Setup as an administrator install.
    // Both names for this executable must run as the signed-in user.
    let level = Path::new(&manifest).join("../../assets/windows/Alfonso.manifest");
    println!("cargo:rerun-if-changed={}", level.display());
    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon(icon.to_str().expect("the repository path is UTF-8"))
        .set_manifest_file(level.to_str().expect("the repository path is UTF-8"))
        .set("ProductName", "Alfonso")
        .set("FileDescription", "Alfonso")
        .set("CompanyName", "CortexKit")
        .set("FileVersion", &version)
        .set("ProductVersion", &version);
    let mut parts = version
        .split('.')
        .map(|part| part.parse::<u64>().unwrap_or(0));
    let mut part = || parts.next().unwrap_or(0) & 0xffff;
    let number = part() << 48 | part() << 32 | part() << 16;
    resource
        .set_version_info(winresource::VersionInfo::FILEVERSION, number)
        .set_version_info(winresource::VersionInfo::PRODUCTVERSION, number);
    resource
        .compile()
        .expect("Windows icon, manifest and version resource");
}
