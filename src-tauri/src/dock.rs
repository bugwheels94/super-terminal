//! macOS dock menu (right-click on the dock icon). Tauri has no API for it, so this
//! adds `applicationDockMenu:` to the app delegate that tao installs.

use std::cell::OnceCell;
use std::sync::OnceLock;

use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Imp, NSObject, NSObjectProtocol, Sel};
use objc2::{define_class, msg_send, sel, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSApplication, NSMenu, NSMenuItem};
use objc2_foundation::NSString;

type Callback = Box<dyn Fn() + Send + Sync>;

static ON_NEW_WINDOW: OnceLock<Callback> = OnceLock::new();

thread_local! {
    // Main thread only: AppKit objects are not Send.
    static DOCK_MENU: OnceCell<(Retained<NSMenu>, Retained<DockTarget>)> = const { OnceCell::new() };
}

define_class!(
    // Target for the dock menu items.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SuperTerminalDockTarget"]
    struct DockTarget;

    unsafe impl NSObjectProtocol for DockTarget {}

    impl DockTarget {
        #[unsafe(method(newWindow:))]
        fn new_window(&self, _sender: Option<&AnyObject>) {
            tracing::debug!("Dock menu: New Window");
            if let Some(callback) = ON_NEW_WINDOW.get() {
                callback();
            }
        }
    }
);

impl DockTarget {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        unsafe { msg_send![super(this), init] }
    }
}

/// `- (NSMenu *)applicationDockMenu:(NSApplication *)sender`
unsafe extern "C-unwind" fn application_dock_menu(
    _this: *mut AnyObject,
    _cmd: Sel,
    _sender: *mut AnyObject,
) -> *mut NSMenu {
    DOCK_MENU.with(|cell| {
        cell.get()
            .map(|(menu, _)| Retained::as_ptr(menu) as *mut NSMenu)
            .unwrap_or(std::ptr::null_mut())
    })
}

/// Add a "New Window" item to the dock menu. Must be called on the main thread after
/// the event loop exists (e.g. in Tauri's `setup`).
pub fn install(on_new_window: impl Fn() + Send + Sync + 'static) {
    let Some(mtm) = MainThreadMarker::new() else {
        tracing::warn!("Dock menu must be installed on the main thread");
        return;
    };
    if ON_NEW_WINDOW.set(Box::new(on_new_window)).is_err() {
        return; // already installed
    }

    let target = DockTarget::new(mtm);
    let menu = NSMenu::new(mtm);
    let item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str("New Window"),
            Some(sel!(newWindow:)),
            &NSString::from_str(""),
        )
    };
    unsafe { item.setTarget(Some(&target)) };
    menu.addItem(&item);

    let app = NSApplication::sharedApplication(mtm);
    let Some(delegate) = app.delegate() else {
        tracing::warn!("No app delegate; dock menu not installed");
        return;
    };
    let object: &AnyObject = delegate.as_ref();
    let class: &AnyClass = object.class();
    unsafe {
        let imp: Imp = std::mem::transmute::<
            unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> *mut NSMenu,
            Imp,
        >(application_dock_menu);
        let added = objc2::ffi::class_addMethod(
            class as *const AnyClass as *mut AnyClass,
            sel!(applicationDockMenu:),
            imp,
            c"@@:@".as_ptr(),
        );
        if !added.as_bool() {
            tracing::warn!("App delegate already has a dock menu; not replacing it");
            return;
        }
    }
    DOCK_MENU.with(|cell| {
        let _ = cell.set((menu, target));
    });
    // AppKit caches which optional delegate methods exist when the delegate is set.
    app.setDelegate(None);
    app.setDelegate(Some(&delegate));
}
