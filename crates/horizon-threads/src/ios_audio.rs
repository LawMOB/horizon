//! The iOS output session, following Horizon Pocket Edition's ambient policy.
//! Game audio stays beside another app's music and follows the ring switch.
//! The session is activated before CPAL opens its first output or recovers one.

use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
use objc2_foundation::NSString;

#[link(name = "AVFAudio", kind = "framework")]
unsafe extern "C" {}

/// Configure and activate the shared session. A refusal leaves the output free
/// to try its existing route; it never starts a download or waits for a worker.
pub fn activate() -> bool {
    // SAFETY: the class returns its shared retained session; callable on any thread.
    let session: Option<Retained<AnyObject>> =
        unsafe { msg_send![class!(AVAudioSession), sharedInstance] };
    let Some(session) = session else {
        return false;
    };
    let category = NSString::from_str("AVAudioSessionCategoryAmbient");
    // SAFETY: the category is an NSString and error is an optional NSError**.
    let configured: bool = unsafe {
        msg_send![
            &*session,
            setCategory: &*category,
            error: std::ptr::null_mut::<*mut AnyObject>()
        ]
    };
    if !configured {
        return false;
    }
    // SAFETY: setActive:error: takes BOOL and an optional NSError**.
    unsafe {
        msg_send![
            &*session,
            setActive: true,
            error: std::ptr::null_mut::<*mut AnyObject>()
        ]
    }
}
