//! The packaged application loads its own Sparkle 2 framework. Cargo runs,
//! tests and offline demos never start an updater.
use objc2::{MainThreadMarker, msg_send, rc::Retained, runtime::AnyObject};
use objc2_foundation::{NSBundle, NSString};
use std::cell::OnceCell;

thread_local! {
    static CONTROLLER: OnceCell<Option<Retained<AnyObject>>> = const { OnceCell::new() };
}

fn load(_: MainThreadMarker) -> Option<Retained<AnyObject>> {
    let app = NSBundle::mainBundle();
    if app.bundleIdentifier()?.to_string() != "com.gitlares.fswhats" {
        return None;
    }
    let path = format!("{}/Sparkle.framework", app.privateFrameworksPath()?);
    let bundle = NSBundle::bundleWithPath(&NSString::from_str(&path))?;
    // SAFETY: load only the framework embedded in our signed application.
    if !unsafe { bundle.load() } {
        log::error!("Could not load the bundled Sparkle framework");
        return None;
    }
    let class = bundle.classNamed(&NSString::from_str("SPUStandardUpdaterController"))?;
    let nil = std::ptr::null::<AnyObject>();
    // SAFETY: Sparkle 2's designated initializer takes BOOL and two nullable
    // delegates. Keep the controller alive across window recreation.
    unsafe {
        let allocated: *mut AnyObject = msg_send![class, alloc];
        let controller: *mut AnyObject = msg_send![allocated,
            initWithStartingUpdater: false, updaterDelegate: nil, userDriverDelegate: nil];
        Retained::from_raw(controller)
    }
}

pub(super) fn available() -> bool {
    CONTROLLER.with(|slot| slot.get().is_some_and(Option::is_some))
}

pub(crate) fn configure(settings: &crate::settings::Settings) {
    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    CONTROLLER.with(|slot| {
        let first = slot.get().is_none();
        let Some(controller) = slot.get_or_init(|| load(main)) else { return };
        // SAFETY: the retained controller owns its SPUUpdater. All calls
        // use Sparkle 2's declared property types on the main thread.
        unsafe {
            let updater: *mut AnyObject = msg_send![&**controller, updater];
            let checks: bool = msg_send![updater, automaticallyChecksForUpdates];
            let downloads: bool = msg_send![updater, automaticallyDownloadsUpdates];
            if checks != settings.check_for_updates {
                let _: () = msg_send![updater, setAutomaticallyChecksForUpdates: settings.check_for_updates];
            }
            if downloads != settings.download_updates_automatically {
                let _: () = msg_send![updater, setAutomaticallyDownloadsUpdates: settings.download_updates_automatically];
            }
            if first {
                let _: () = msg_send![&**controller, startUpdater];
            }
        }
    });
}

pub(super) fn check() {
    CONTROLLER.with(|slot| {
        if let Some(Some(controller)) = slot.get() {
            // SAFETY: menu actions run on the main thread with a live controller.
            unsafe {
                let updater: *mut AnyObject = msg_send![&**controller, updater];
                let ready: bool = msg_send![updater, canCheckForUpdates];
                if ready {
                    let _: () =
                        msg_send![&**controller, checkForUpdates: std::ptr::null::<AnyObject>()];
                }
            }
        }
    });
}
