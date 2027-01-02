//! UIKit document picker. Presentation and delegate objects stay on the main thread.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol};
use objc2::{class, define_class, extern_protocol, msg_send, MainThreadMarker, MainThreadOnly};
use objc2_foundation::{NSArray, NSString};

#[link(name = "UIKit", kind = "framework")]
unsafe extern "C" {}

type Picker = (Retained<AnyObject>, Retained<PickerDelegate>);
struct PickerIvars;

thread_local! {
    // UIKit's delegate property is weak. Retain at most one picker/delegate;
    // replace it on the next presentation, after the previous callback returns.
    static PICKER: RefCell<Option<Picker>> = const { RefCell::new(None) };
}

fn finish(result: Result<Option<PathBuf>, String>) {
    if let Ok(mut slot) = crate::schema_files::DIALOG_RESULT.lock() {
        *slot = Some(result);
    }
    crate::schema_files::DIALOG_OPEN.store(false, Ordering::Release);
}

extern_protocol!(
    // SAFETY: UIKit defines this protocol; its delegate methods are optional.
    #[name = "UIDocumentPickerDelegate"]
    unsafe trait DocumentPickerDelegate: NSObjectProtocol {}
);

define_class!(
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[name = "HorizonRustematicaDocumentPickerDelegate"]
    #[ivars = PickerIvars]
    struct PickerDelegate;

    unsafe impl NSObjectProtocol for PickerDelegate {}
    unsafe impl DocumentPickerDelegate for PickerDelegate {}

    impl PickerDelegate {
        #[unsafe(method(documentPicker:didPickDocumentsAtURLs:))]
        fn picked(&self, _picker: &AnyObject, urls: &NSArray<AnyObject>) {
            // Import mode copies into the app's Inbox. The copied URL remains
            // inside our sandbox; no external security-scoped URL is retained.
            let path = unsafe {
                let url: Option<Retained<AnyObject>> = msg_send![urls, firstObject];
                url.and_then(|url| {
                    let path: Option<Retained<NSString>> = msg_send![&*url, path];
                    path.map(|path| PathBuf::from(path.to_string()))
                })
            };
            finish(Ok(path));
        }

        #[unsafe(method(documentPickerWasCancelled:))]
        fn cancelled(&self, _picker: &AnyObject) {
            finish(Ok(None));
        }
    }
);

impl PickerDelegate {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(PickerIvars);
        // SAFETY: NSObject's designated initializer, on the UIKit thread.
        unsafe { msg_send![super(this), init] }
    }
}

pub(crate) fn present(initial_dir: &Path) -> Result<(), String> {
    let mtm = MainThreadMarker::new().ok_or("file picker requires the UIKit thread")?;
    // SAFETY: These UIKit selectors and all retained objects are confined to
    // the main thread. There is no wait, child process or callback polling loop.
    unsafe {
        let app: Retained<AnyObject> = msg_send![class!(UIApplication), sharedApplication];
        let window: Option<Retained<AnyObject>> = msg_send![&*app, keyWindow];
        let window = window.ok_or("the game window is not available")?;
        let controller: Option<Retained<AnyObject>> = msg_send![&*window, rootViewController];
        let mut controller = controller.ok_or("the game view controller is not available")?;
        loop {
            let child: Option<Retained<AnyObject>> = msg_send![&*controller, presentedViewController];
            let Some(child) = child else { break };
            controller = child;
        }
        let kind = NSString::from_str("public.item");
        let types = NSArray::from_slice(&[&*kind]);
        let allocated: Allocated<AnyObject> = msg_send![class!(UIDocumentPickerViewController), alloc];
        // UIDocumentPickerModeImport = 0: UIKit copies into our sandbox.
        let picker: Retained<AnyObject> = msg_send![
            allocated, initWithDocumentTypes: &*types, inMode: 0_isize
        ];
        let delegate = PickerDelegate::new(mtm);
        let _: () = msg_send![&*picker, setDelegate: &*delegate];
        let _: () = msg_send![&*picker, setAllowsMultipleSelection: false];
        // Form sheet avoids an unanchored popover on iPad.
        let _: () = msg_send![&*picker, setModalPresentationStyle: 2_isize];
        if initial_dir.is_dir() {
            let name = NSString::from_str(&initial_dir.to_string_lossy());
            let url: Retained<AnyObject> = msg_send![class!(NSURL), fileURLWithPath: &*name, isDirectory: true];
            let _: () = msg_send![&*picker, setDirectoryURL: &*url];
        }
        let _: () = msg_send![
            &*controller, presentViewController: &*picker, animated: true,
            completion: std::ptr::null::<AnyObject>()
        ];
        PICKER.with_borrow_mut(|slot| *slot = Some((picker, delegate)));
    }
    Ok(())
}
