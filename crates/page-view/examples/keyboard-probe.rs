fn main() {
    #[cfg(target_os = "linux")]
    std::process::exit(alfonso_page_view::measure_keyboard());
    #[cfg(not(target_os = "linux"))]
    {
        eprintln!("keyboard probe: needs X11 on Linux");
        std::process::exit(2);
    }
}
