//! macOS uses the executable’s UUID to name the app in local network prompts.
//! Linking Setup separately prevents a prompt for Alfonso from naming Setup.

mod areas;

fn main() {
    // Outside its own bundle this program must not start a copy of the
    // regular app with the installer’s identity.
    if !alfonso_desktop::is_setup_program() {
        std::process::exit(1);
    }
    alfonso_desktop::run(&areas::AREAS);
}
