//! The computer's microphones, for the Input settings' Microphone choice.
//! Voice input records with the same audio library, cpal, so a device
//! picked here is one it finds by the same name.

/// The names of the computer's input devices, in the order the system
/// lists them. Asked each time the Microphone menu opens, so a device
/// plugged in since shows. Empty where the app can't list them yet (Linux,
/// whose build machines lack the headers cpal needs there) or when the
/// system's audio service doesn't answer; the menu then offers the system
/// default alone.
#[cfg(any(target_os = "macos", windows))]
pub(crate) fn list() -> Vec<String> {
    use cpal::traits::{DeviceTrait, HostTrait};

    let host = cpal::default_host();
    let devices = match host.input_devices() {
        Ok(devices) => devices,
        Err(error) => {
            alfonso_core::log_line!("microphones: the system did not list them: {error}");
            return Vec::new();
        }
    };
    let mut names = Vec::new();
    for device in devices {
        // A device unplugged while the list was read has no description.
        let Ok(description) = device.description() else {
            continue;
        };
        let name = description.name().to_owned();
        if !name.is_empty() && !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

#[cfg(not(any(target_os = "macos", windows)))]
pub(crate) fn list() -> Vec<String> {
    Vec::new()
}
