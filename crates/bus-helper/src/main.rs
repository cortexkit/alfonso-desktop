//! `alfonso-desktop-bus`: makes the app's connections to the desktop's bus on
//! Linux. The library beside it says why it exists.

#[cfg(target_os = "linux")]
fn main() {
    use std::os::{fd::AsFd as _, unix::net::UnixStream};

    // The app hands over its socket as standard input.
    let app = match std::io::stdin().as_fd().try_clone_to_owned() {
        Ok(app) => UnixStream::from(app),
        Err(error) => {
            eprintln!("alfonso-desktop-bus: no standard input: {error}");
            std::process::exit(2);
        }
    };
    if rustix::net::sockopt::socket_type(&app).is_err() {
        eprintln!("alfonso-desktop-bus is started by Alfonso and does nothing by itself.");
        std::process::exit(2);
    }
    alfonso_bus_helper::serve(&app);
}

/// Only Linux has this bus, and the packages for other systems leave the
/// program out. It is here so that the whole workspace builds everywhere.
#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("alfonso-desktop-bus is for Linux.");
    std::process::exit(2);
}
