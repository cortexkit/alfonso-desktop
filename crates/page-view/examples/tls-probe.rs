use alfonso_page_view::Rect;

#[cfg(target_os = "linux")]
#[path = "tls_probe/linux.rs"]
mod host;
#[cfg(target_os = "macos")]
#[path = "tls_probe/macos.rs"]
mod host;
#[cfg(windows)]
#[path = "tls_probe/windows.rs"]
mod host;

const BOUNDS: Rect = Rect {
    x: 0.,
    y: 0.,
    width: 400.,
    height: 250.,
    scale: 1.,
};

fn main() -> std::process::ExitCode {
    let code = match host::run() {
        Ok(code) => code,
        Err(error) => {
            eprintln!("TLS probe: no verdict: {error}");
            2
        }
    };
    std::process::ExitCode::from(code as u8)
}
