//! The plug-in's one class, and what it puts on the tile.

use std::{
    cell::RefCell,
    ffi::{CStr, CString, OsStr},
    os::unix::ffi::OsStrExt as _,
    path::{Path, PathBuf},
    sync::OnceLock,
};

use alfonso_dock_tile_pick as pick;
use objc2::{
    AllocAnyThread as _, ClassType as _, MainThreadMarker, MainThreadOnly as _, ProtocolType as _,
    msg_send,
    rc::Retained,
    runtime::{
        AnyObject, AnyProtocol, ClassBuilder, NSObject, NSObjectProtocol, ProtocolBuilder, Sel,
    },
    sel,
};
use objc2_app_kit::{NSDockTile, NSImage, NSImageScaling, NSImageView};
use objc2_foundation::{
    NSDictionary, NSDistributedNotificationCenter, NSNotificationSuspensionBehavior, NSPoint,
    NSRect, NSString,
};

/// Runs as the Dock loads the library, so that the class is there when it
/// asks for the bundle's principal class.
#[used]
#[unsafe(link_section = "__DATA,__mod_init_func,mod_init_funcs")]
static AT_LOAD: extern "C" fn() = {
    extern "C" fn at_load() {
        // The library has its own copy of Rust's standard library, so this
        // silences panics here and nowhere else in the process. The tests
        // are a program of their own, which has to say why one failed.
        if !cfg!(test) {
            std::panic::set_hook(Box::new(|_| {}));
        }
        guarded(|| {
            register();
        });
    }
    at_load
};

/// A panic may not unwind into the system's code, which called this.
fn guarded(run: impl FnOnce()) {
    if let Err(panic) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)) {
        // Dropping what a panic carries could panic again.
        std::mem::forget(panic);
    }
}

/// The app bundle this library lies in.
struct Home {
    /// The app's bundle identifier.
    app: String,
    /// The plug-in's own bundle.
    plug_in: PathBuf,
}

fn home() -> Option<&'static Home> {
    static HOME: OnceLock<Option<Home>> = OnceLock::new();
    HOME.get_or_init(|| {
        let (app, plug_in) = bundles(&library()?)?;
        Some(Home {
            app: info(&app, "CFBundleIdentifier")?,
            plug_in,
        })
    })
    .as_ref()
}

/// The file this code was loaded from. Asked of the loader, because a class
/// made at run time belongs to no bundle.
fn library() -> Option<PathBuf> {
    let mut found = std::mem::MaybeUninit::<libc::Dl_info>::zeroed();
    let here = library as fn() -> Option<PathBuf>;
    // SAFETY: `dladdr` fills the record it is given; an address of this
    // library is only looked up, never called through.
    let found = unsafe {
        if libc::dladdr(here as *const libc::c_void, found.as_mut_ptr()) == 0 {
            return None;
        }
        found.assume_init()
    };
    if found.dli_fname.is_null() {
        return None;
    }
    // SAFETY: the loader's own text, which stays while the library is loaded.
    let name = unsafe { CStr::from_ptr(found.dli_fname) };
    Some(PathBuf::from(OsStr::from_bytes(name.to_bytes())))
}

/// The app's bundle and the plug-in's, for a library at
/// `<app>/Contents/PlugIns/<plug-in>/Contents/MacOS/<name>`.
fn bundles(library: &Path) -> Option<(PathBuf, PathBuf)> {
    let plug_in = library.ancestors().nth(3)?;
    let app = plug_in.ancestors().nth(3)?;
    (library.starts_with(plug_in.join("Contents/MacOS"))
        && plug_in.starts_with(app.join("Contents/PlugIns")))
    .then(|| (app.to_owned(), plug_in.to_owned()))
}

/// A text the Info.plist of the bundle at `bundle` holds. Read from the file,
/// not through `NSBundle`, which may be in the middle of loading this library.
fn info(bundle: &Path, key: &str) -> Option<String> {
    let file = NSString::from_str(bundle.join("Contents/Info.plist").to_str()?);
    // SAFETY: a property list's keys are texts; what a key holds is checked.
    let info: Option<Retained<NSDictionary<NSString, AnyObject>>> = unsafe {
        msg_send![NSDictionary::<NSString, AnyObject>::class(), dictionaryWithContentsOfFile: &*file]
    };
    let value = info?.objectForKey(&NSString::from_str(key))?;
    Some(value.downcast::<NSString>().ok()?.to_string())
}

/// AppKit's protocol for these plug-ins. AppKit only declares it in a header
/// and doesn't make it known to the running program. A compiler puts it into
/// each Objective-C or Swift plug-in, so this one makes it where it is missing.
fn protocol() -> Option<&'static AnyProtocol> {
    const NAME: &CStr = c"NSDockTilePlugIn";
    AnyProtocol::get(NAME).or_else(|| {
        let mut protocol = ProtocolBuilder::new(NAME)?;
        protocol.add_protocol(<dyn NSObjectProtocol>::protocol()?);
        protocol.add_method_description::<(Option<&NSDockTile>,), ()>(sel!(setDockTile:), true);
        Some(protocol.register())
    })
}

/// Makes the class the plug-in's Info.plist names. The name differs with the
/// app's bundle identifier, because macOS may load the plug-ins of the
/// released app and of a development build into one process. That can't hold
/// two classes of one name: the second app would show the first one's pick.
fn register() -> Option<()> {
    let name = CString::new(info(&home()?.plug_in, "NSPrincipalClass")?).ok()?;
    let protocol = protocol()?;
    // None when it is there already, from this library loaded before.
    let mut class = ClassBuilder::new(&name, NSObject::class())?;
    class.add_protocol(protocol);
    // SAFETY: both functions take and return what these methods do.
    unsafe {
        class.add_method(
            sel!(setDockTile:),
            set_dock_tile as extern "C-unwind" fn(_, _, _),
        );
        class.add_method(
            sel!(pickChanged:),
            pick_changed as extern "C-unwind" fn(_, _, _),
        );
    }
    class.register();
    Some(())
}

/// A tile the Dock gave to an instance of the class.
struct Held {
    plug_in: Retained<NSObject>,
    tile: Retained<NSDockTile>,
}

thread_local! {
    /// The tiles in use, on the main thread. Holding the instance keeps it
    /// alive for as long as it listens.
    static HELD: RefCell<Vec<Held>> = const { RefCell::new(Vec::new()) };
}

/// The Dock gives the app's tile, or nil once the app has none any more.
extern "C-unwind" fn set_dock_tile(this: &NSObject, _: Sel, tile: Option<&NSDockTile>) {
    guarded(|| match MainThreadMarker::new() {
        Some(main) => take(this, tile, main),
        // Views belong to the main thread. The system keeps both objects
        // until the call has run there.
        // SAFETY: the method takes one object and returns nothing.
        None => unsafe {
            msg_send![
                this,
                performSelectorOnMainThread: sel!(setDockTile:),
                withObject: tile,
                waitUntilDone: false
            ]
        },
    });
}

/// The app said that its pick changed.
extern "C-unwind" fn pick_changed(this: &NSObject, _: Sel, _: &AnyObject) {
    guarded(|| {
        let Some(main) = MainThreadMarker::new() else {
            return;
        };
        let tile = HELD.with_borrow(|held| {
            let held = held.iter().find(|held| std::ptr::eq(&*held.plug_in, this));
            held.map(|held| held.tile.clone())
        });
        if let (Some(tile), Some(home)) = (tile, home()) {
            show(&tile, home, main);
        }
    });
}

fn take(this: &NSObject, tile: Option<&NSDockTile>, main: MainThreadMarker) {
    let Some(home) = home() else {
        return;
    };
    // `this` lives on through the lines below, which may let go of the last
    // hold on it.
    let this: Retained<NSObject> = this.into();
    let center = NSDistributedNotificationCenter::defaultCenter();
    let name = NSString::from_str(&home.app);
    // SAFETY: the instance is alive, and stops listening before it is let go.
    unsafe { center.removeObserver_name_object(&this, Some(&name), None) };
    let before = HELD.with_borrow_mut(|held| {
        let at = held.iter().position(|held| held.plug_in == this);
        at.map(|at| held.swap_remove(at))
    });
    drop(before);
    let Some(tile) = tile else {
        return;
    };
    let tile: Retained<NSDockTile> = tile.into();
    HELD.with_borrow_mut(|held| {
        held.push(Held {
            plug_in: this.clone(),
            tile: tile.clone(),
        });
    });
    // Without this behavior macOS holds the message back while the Dock's
    // process isn't the active one, which it never is.
    // SAFETY: the method takes one object, and `HELD` keeps the instance.
    unsafe {
        center.addObserver_selector_name_object_suspensionBehavior(
            &this,
            sel!(pickChanged:),
            Some(&name),
            None,
            NSNotificationSuspensionBehavior::DeliverImmediately,
        );
    }
    show(&tile, home, main);
}

/// Puts the picked color on the tile. For Automatic, and for an id without a
/// picture, the tile gets no view of ours: only then does macOS draw the
/// app's own icon in the light, dark, tinted or clear look the person chose.
fn show(tile: &NSDockTile, home: &Home, main: MainThreadMarker) {
    let view = pick::read(&home.app)
        .and_then(|id| pick::picture(&home.plug_in, &id))
        .and_then(|file| {
            let file = NSString::from_str(file.to_str()?);
            let picture = NSImage::initWithContentsOfFile(NSImage::alloc(), &file)?;
            let place = NSRect::new(NSPoint::ZERO, tile.size());
            let view = NSImageView::initWithFrame(NSImageView::alloc(main), place);
            view.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
            view.setImage(Some(&picture));
            Some(view)
        });
    tile.setContentView(view.as_deref().map(|view| view.as_ref()));
    tile.display();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_is_the_bundle_the_plug_in_lies_in() {
        let app = Path::new("/Applications/Alfonso.app");
        let plug_in = app.join("Contents/PlugIns").join(pick::PLUG_IN);
        assert_eq!(
            bundles(&plug_in.join("Contents/MacOS/AlfonsoDockTile")),
            Some((app.to_owned(), plug_in.clone()))
        );
        // The library as Cargo leaves it, or a plug-in in no app.
        for other in [
            Path::new("/work/target/debug/libalfonso_dock_tile.dylib").to_owned(),
            Path::new("/work")
                .join(pick::PLUG_IN)
                .join("Contents/MacOS/AlfonsoDockTile"),
            plug_in.join("Contents/Resources/AlfonsoDockTile"),
        ] {
            assert_eq!(bundles(&other), None, "{other:?}");
        }
    }

    #[test]
    fn a_panic_stays_inside() {
        guarded(|| panic!("inside"));
    }
}
