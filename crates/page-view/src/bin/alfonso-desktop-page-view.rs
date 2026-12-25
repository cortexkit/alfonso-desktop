#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    alfonso_page_view::run_helper()
}

#[cfg(not(target_os = "linux"))]
fn main() {}
