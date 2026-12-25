//! Loads the plug-in out of finished app bundles as the Dock does, gives each
//! a tile, and checks what it puts there. `script/test-dock-tile.sh` builds
//! the bundles and runs this:
//!
//! ```sh
//! cargo run -p alfonso-dock-tile --example host -- path/to/Alfonso.app ...
//! ```
//!
//! It changes the pick kept for each app's bundle identifier while it runs,
//! and puts back what was there.

#[cfg(target_os = "macos")]
fn main() {
    macos::main();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("the Dock plug-in is for macOS only");
}

#[cfg(target_os = "macos")]
mod macos {
    use std::{
        cell::Cell,
        path::{Path, PathBuf},
        time::{Duration, Instant},
    };

    use alfonso_dock_tile_pick as pick;
    use objc2::{
        AllocAnyThread as _, ClassType as _, DefinedClass as _, MainThreadMarker, define_class,
        msg_send,
        rc::Retained,
        runtime::{AnyClass, AnyProtocol, NSObject},
    };
    use objc2_app_kit::{NSDockTile, NSImage, NSImageView, NSView};
    use objc2_foundation::{NSBundle, NSData, NSDate, NSRunLoop, NSString};

    define_class!(
        /// A tile that counts how often it was asked to draw itself, and
        /// draws nothing: there may be no Dock here.
        // SAFETY: `NSDockTile` has no rule against a subclass.
        #[unsafe(super(NSDockTile))]
        #[name = "AlfonsoTestDockTile"]
        #[ivars = Cell<usize>]
        struct Tile;

        impl Tile {
            #[unsafe(method(display))]
            fn display(&self) {
                self.ivars().set(self.ivars().get() + 1);
            }
        }
    );

    impl Tile {
        fn new() -> Retained<Self> {
            let this = Self::alloc().set_ivars(Cell::new(0));
            // SAFETY: the superclass's own initializer.
            unsafe { msg_send![super(this), init] }
        }

        fn view(&self) -> Option<Retained<NSView>> {
            self.contentView(MainThreadMarker::new().unwrap())
        }
    }

    /// One app bundle with its plug-in loaded and a tile for it.
    struct App {
        id: String,
        plug_in: PathBuf,
        instance: Retained<NSObject>,
        tile: Retained<Tile>,
        /// The pick kept before this program ran.
        before: Option<String>,
    }

    impl Drop for App {
        fn drop(&mut self) {
            pick::tell(&self.id, self.before.as_deref());
        }
    }

    impl App {
        fn load(app: &Path) -> Self {
            let bundle = |path: &Path| {
                NSBundle::bundleWithPath(&NSString::from_str(path.to_str().unwrap()))
                    .unwrap_or_else(|| panic!("no bundle at {}", path.display()))
            };
            let main = bundle(app);
            let id = main.bundleIdentifier().expect("an identifier").to_string();
            let named = main
                .objectForInfoDictionaryKey(&NSString::from_str("NSDockTilePlugIn"))
                .and_then(|value| value.downcast::<NSString>().ok())
                .expect("the app names its Dock plug-in")
                .to_string();
            assert_eq!(named, pick::PLUG_IN);
            let plug_in = app.join("Contents/PlugIns").join(named);
            let class: &AnyClass = bundle(&plug_in)
                .principalClass()
                .expect("the plug-in has a principal class");
            println!("{id}: {}", class.name().to_string_lossy());
            let protocol =
                AnyProtocol::get(c"NSDockTilePlugIn").expect("the protocol of Dock plug-ins");
            assert!(class.conforms_to(protocol), "{class:?} is no Dock plug-in");
            // SAFETY: `new` of a subclass of `NSObject`.
            let instance: Retained<NSObject> = unsafe { msg_send![class, new] };
            Self {
                before: pick::read(&id),
                id,
                plug_in,
                instance,
                tile: Tile::new(),
            }
        }

        fn give(&self, tile: Option<&Tile>) {
            let tile: Option<&NSDockTile> = tile.map(|tile| tile.as_super());
            // SAFETY: the one method of the protocol, checked in `load`.
            unsafe { msg_send![&*self.instance, setDockTile: tile] }
        }

        fn drawn(&self) -> usize {
            self.tile.ivars().get()
        }

        /// The app picks `id`, and the tile is drawn again for it.
        fn pick(&self, id: Option<&str>) {
            let drawn = self.drawn();
            assert!(pick::tell(&self.id, id), "couldn't save {id:?}");
            let end = Instant::now() + Duration::from_secs(10);
            while self.drawn() == drawn {
                assert!(
                    Instant::now() < end,
                    "the plug-in heard nothing of {id:?} within 10 s"
                );
                wait(Duration::from_millis(20));
            }
            assert_eq!(self.drawn(), drawn + 1, "drawn once for {id:?}");
        }

        /// The tile shows the plug-in's own picture of `id` and nothing else.
        fn shows(&self, id: &str) {
            let view = self
                .tile
                .view()
                .unwrap_or_else(|| panic!("no view for {id}"))
                .downcast::<NSImageView>()
                .expect("an image view");
            assert_eq!(view.frame().size, self.tile.size());
            let file = self.plug_in.join(format!("Contents/Resources/{id}.icns"));
            let file = NSString::from_str(file.to_str().unwrap());
            let picture = NSImage::initWithContentsOfFile(NSImage::alloc(), &file)
                .unwrap_or_else(|| panic!("macOS can't read the picture of {id}"));
            assert_eq!(
                pixels(&view.image().expect("a picture")),
                pixels(&picture),
                "another picture than {id}'s"
            );
        }

        /// The tile holds no view, so macOS draws the app's own icon.
        fn shows_the_normal_icon(&self, when: &str) {
            assert!(self.tile.view().is_none(), "a view on the tile {when}");
        }
    }

    fn pixels(picture: &NSImage) -> Retained<NSData> {
        picture.TIFFRepresentation().expect("a picture with pixels")
    }

    /// Lets the system's messages in for `time`.
    fn wait(time: Duration) {
        let end = NSDate::dateWithTimeIntervalSinceNow(time.as_secs_f64());
        NSRunLoop::currentRunLoop().runUntilDate(&end);
    }

    pub fn main() {
        let bundles: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
        assert!(!bundles.is_empty(), "give the paths of the app bundles");
        let apps: Vec<App> = bundles.iter().map(|path| App::load(path)).collect();
        for app in &apps {
            pick::tell(&app.id, None);
        }
        for app in &apps {
            app.give(Some(&app.tile));
            assert_eq!(app.drawn(), 1);
            app.shows_the_normal_icon("before any pick");
        }
        for (at, app) in apps.iter().enumerate() {
            let others: Vec<usize> = apps.iter().map(App::drawn).collect();
            for id in ["butter", "night", "lagoon"] {
                app.pick(Some(id));
                app.shows(id);
            }
            app.pick(None);
            app.shows_the_normal_icon("for Automatic after a color");
            app.pick(Some("plum"));
            app.shows("plum");
            app.pick(Some("tangerine"));
            app.shows_the_normal_icon("for a color this version doesn't know");
            for (other, drawn) in others.into_iter().enumerate() {
                if other != at {
                    let now = apps[other].drawn();
                    assert_eq!(now, drawn, "one app's pick reached another");
                }
            }
        }
        for app in &apps {
            // A color picked before the Dock gives the tile, as at login.
            app.give(None);
            let drawn = app.drawn();
            pick::tell(&app.id, Some("coral"));
            wait(Duration::from_millis(500));
            assert_eq!(app.drawn(), drawn, "it still listens without a tile");
            app.give(Some(&app.tile));
            assert_eq!(app.drawn(), drawn + 1);
            app.shows("coral");
            app.give(None);
        }
        println!("Passed: the Dock plug-in of {} app bundle(s)", apps.len());
    }
}
