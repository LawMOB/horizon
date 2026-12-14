//! The only UIKit boundary. Retained views never cross the main queue. The game
//! reads only a small playback snapshot, even when rendering on another thread.
use dispatch2::{DispatchQueue, DispatchTime};
use objc2::rc::{Allocated, Retained};
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::NSString;
use std::cell::RefCell;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[link(name = "WebKit", kind = "framework")]
unsafe extern "C" {}

#[derive(Clone, Copy)]
pub(super) struct Snapshot {
    pub status: &'static str,
    pub position: u64,
    // Fraction of the physical window occupied by the player and its margin.
    pub reserved: f32,
}

type Shared = Arc<Mutex<Snapshot>>;

pub(super) struct Player(Shared);

impl Player {
    pub fn play(id: String, left: bool) -> Self {
        let state = Arc::new(Mutex::new(Snapshot { status: "loading", position: 0, reserved: 0.4 }));
        let output = state.clone();
        DispatchQueue::main().exec_async(move || {
            VIEW.with(|slot| {
                slot.take();
                if let Some(view) = View::create(&id, left, output.clone()) {
                    slot.replace(Some(view));
                    poll(output);
                } else {
                    *output.lock().unwrap() = Snapshot { status: "unavailable", position: 0, reserved: 0.0 };
                }
            });
        });
        Self(state)
    }

    pub fn snapshot(&self) -> Snapshot {
        *self.0.lock().unwrap()
    }

    pub fn set_suspended(&self, suspended: bool) {
        let owner = self.0.clone();
        DispatchQueue::main().exec_async(move || VIEW.with_borrow(|slot| {
            if let Some(view) = slot.as_ref().filter(|v| Arc::ptr_eq(&owner, &v.output)) {
                // SAFETY: iOS 16+ WKWebView, called once for each visibility transition.
                let completion: Option<&block2::DynBlock<dyn Fn()>> = None;
                unsafe {
                    let _: () = msg_send![&*view.web, setAllMediaPlaybackSuspended: suspended, completionHandler: completion];
                    let _: () = msg_send![&*view.web, setHidden: suspended];
                }
            }
        }));
    }

    pub fn set_left(&self, left: bool) {
        let owner = self.0.clone();
        DispatchQueue::main().exec_async(move || VIEW.with_borrow_mut(|slot| {
            if let Some(view) = slot.as_mut().filter(|v| Arc::ptr_eq(&owner, &v.output)) {
                view.left = left;
                view.layout();
            }
        }));
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let owner = self.0.clone();
        DispatchQueue::main().exec_async(move || VIEW.with_borrow_mut(|slot| {
            if slot.as_ref().is_some_and(|v| Arc::ptr_eq(&owner, &v.output)) {
                slot.take();
            }
        }));
    }
}

thread_local! {
    static VIEW: RefCell<Option<View>> = const { RefCell::new(None) };
}

struct View {
    web: Retained<AnyObject>,
    window: Retained<AnyObject>,
    output: Shared,
    left: bool,
    started: Instant,
}

// A local wrapper around the public IFrame API. Only the validated video ID
// enters the page. The title carries state and media time back to WebKit,
// without exposing any script message handler or native functions to the page.
const PAGE: &str = r#"<!doctype html><html><head>
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="referrer" content="strict-origin-when-cross-origin">
<style>body,html,#player{margin:0;width:100%;height:100%;background:black;overflow:hidden}</style>
</head><body><div id="player"></div><script>
let player, failed = false;
function sample() {
  if (failed || !player || typeof player.getPlayerState !== 'function') return;
  const time = Math.max(0, Math.floor((player.getCurrentTime() || 0) * 1000));
  document.title = 'ot:' + player.getPlayerState() + ':' + time;
}
function error() { failed = true; document.title = 'ot:error:0'; }
function onYouTubeIframeAPIReady() {
  player = new YT.Player('player', {
    width: '100%', height: '100%', videoId: '__VIDEO__',
    playerVars: {playsinline:1, controls:1, origin:location.origin, autoplay:1},
    events: {onReady:sample, onStateChange:sample, onAutoplayBlocked:sample, onError:error}
  });
  setInterval(sample, 200);
}
</script><script src="https://www.youtube.com/iframe_api" onerror="error()"></script>
</body></html>"#;

impl View {
    fn create(id: &str, left: bool, output: Shared) -> Option<Self> {
        if id.len() != 11 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')) {
            return None;
        }
        // SAFETY: Called on the main queue. Horizon's single-window iOS app
        // owns the key UIWindow. All object returns use objc2 ownership rules.
        unsafe {
            let app: Retained<AnyObject> = msg_send![class!(UIApplication), sharedApplication];
            let window: Option<Retained<AnyObject>> = msg_send![&*app, keyWindow];
            let window = window?;
            let bundle: Retained<AnyObject> = msg_send![class!(NSBundle), mainBundle];
            let identifier: Option<Retained<NSString>> = msg_send![&*bundle, bundleIdentifier];
            let origin = NSString::from_str(&format!("https://{}/", identifier?.to_string().to_ascii_lowercase()));
            let base: Option<Retained<AnyObject>> = msg_send![class!(NSURL), URLWithString: &*origin];
            let base = base?;
            let config: Retained<AnyObject> = msg_send![class!(WKWebViewConfiguration), new];
            let data: Retained<AnyObject> = msg_send![class!(WKWebsiteDataStore), nonPersistentDataStore];
            let _: () = msg_send![&*config, setWebsiteDataStore: &*data];
            let _: () = msg_send![&*config, setAllowsInlineMediaPlayback: true];
            let _: () = msg_send![&*config, setMediaTypesRequiringUserActionForPlayback: 0_usize];
            let alloc: Allocated<AnyObject> = msg_send![class!(WKWebView), alloc];
            let web: Retained<AnyObject> = msg_send![alloc, initWithFrame: CGRect::default(), configuration: &*config];
            let view = Self { web, window, output, left, started: Instant::now() };
            view.layout();
            let _: () = msg_send![&*view.window, addSubview: &*view.web];
            let html = NSString::from_str(&PAGE.replace("__VIDEO__", id));
            let navigation: Option<Retained<AnyObject>> = msg_send![&*view.web, loadHTMLString: &*html, baseURL: &*base];
            navigation?;
            Some(view)
        }
    }

    fn layout(&self) {
        // SAFETY: Both objects are retained on the main queue. UIKit uses
        // points here, independent of the game's optional stretched viewport.
        unsafe {
            let bounds: CGRect = msg_send![&*self.window, bounds];
            let width = bounds.size.width.max(1.0);
            let margin = (width * 0.07).clamp(8.0, 60.0);
            let w = (width * 0.26).clamp(200.0, 320.0);
            let x = if self.left { margin } else { width - w - margin };
            let frame = CGRect::new(CGPoint::new(x, 8.0), CGSize::new(w, 200.0));
            let current: CGRect = msg_send![&*self.web, frame];
            if current != frame {
                let _: () = msg_send![&*self.web, setFrame: frame];
            }
            self.output.lock().unwrap().reserved = ((w + margin + 6.0) / width) as f32;
        }
    }
}

impl Drop for View {
    fn drop(&mut self) {
        // SAFETY: The thread-local owner runs on the main queue, including
        // swaps. Detaching and releasing the last WKWebView stops playback.
        unsafe {
            let _: () = msg_send![&*self.web, stopLoading];
            let _: () = msg_send![&*self.web, removeFromSuperview];
        }
    }
}

fn poll(owner: Shared) {
    let active = VIEW.with_borrow_mut(|slot| {
        let Some(view) = slot.as_ref().filter(|v| Arc::ptr_eq(&owner, &v.output)) else { return false };
        // The Mods switch suspends all game hooks, so check it here as well.
        if !mod_api::__private::mod_index(super::MOD_ID).is_some_and(mod_api::__private::mod_index_on) {
            owner.lock().unwrap().status = "stopped";
            slot.take();
            return false;
        }
        view.layout();
        // SAFETY: WKWebView.title returns a nullable NSString on the main queue.
        let title: Option<Retained<NSString>> = unsafe { msg_send![&*view.web, title] };
        let title = title.map(|s| s.to_string()).unwrap_or_default();
        let mut snapshot = owner.lock().unwrap();
        if let Some((state, time)) = title.strip_prefix("ot:").and_then(|s| s.split_once(':')) {
            snapshot.position = time.parse().unwrap_or_default();
            snapshot.status = match state {
                "1" => "",
                "2" => "paused",
                "3" => "loading",
                "0" => "finished",
                "error" => "unavailable",
                _ => "play_hint",
            };
        } else if view.started.elapsed() > Duration::from_secs(20) {
            snapshot.status = "unavailable";
        }
        true
    });
    if active {
        let _ = DispatchQueue::main().after(DispatchTime::NOW.time(200_000_000), move || poll(owner));
    }
}
