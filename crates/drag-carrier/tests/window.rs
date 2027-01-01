#[cfg(target_os = "macos")]
#[path = "../src/mac.rs"]
// Reuse the production AppKit setup without running a child or its input loop.
#[allow(dead_code)]
mod mac;

fn main() {
    #[cfg(target_os = "macos")]
    {
        panel_uses_tile_frame_and_accessory_policy();
        println!("test panel_uses_tile_frame_and_accessory_policy ... ok");
    }
}

#[cfg(target_os = "macos")]
fn panel_uses_tile_frame_and_accessory_policy() {
    use alfonso_drag_carrier::{Frame, Frames};
    use objc2::{MainThreadMarker, msg_send, rc::autoreleasepool};
    use objc2_core_foundation::CGRect;

    let main = MainThreadMarker::new().expect("AppKit needs the main thread");
    autoreleasepool(|_| {
        let tile = Frame {
            x: 120.,
            y: 120.,
            width: 220.,
            height: 50.,
        };
        let card = Frame {
            x: 100.,
            y: 90.,
            width: 260.,
            height: 190.,
        };
        let app = mac::accessory_app(main).expect("accessory application");
        let panel = mac::panel(main, Frames { card, tile }).expect("drag panel");
        // SAFETY: these reads are on the main thread and take no arguments.
        unsafe {
            let policy: isize = msg_send![&*app, activationPolicy];
            let frame: CGRect = msg_send![&*panel, frame];
            let level: isize = msg_send![&*panel, level];
            let ignores: bool = msg_send![&*panel, ignoresMouseEvents];
            let accessible: bool = msg_send![&*panel, isAccessibilityElement];
            assert_eq!(policy, 1, "activation policy must be accessory");
            assert_eq!(
                (
                    frame.origin.x,
                    frame.origin.y,
                    frame.size.width,
                    frame.size.height
                ),
                (tile.x, tile.y, tile.width, tile.height)
            );
            assert_eq!(level, 21);
            assert!(
                !ignores,
                "the panel must take the press even though it is clear"
            );
            assert!(!accessible, "the card beneath is the accessibility target");
        }
    });
}
