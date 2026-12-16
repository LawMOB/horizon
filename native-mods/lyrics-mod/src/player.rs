//! A single transparent WKWebView owns the media element and its touch targets.
//! Only plain data crosses between the game and UIKit's main queue.
use super::{audio, hud, layout::Layout};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, class, define_class, extern_protocol, msg_send, sel};
use objc2_core_foundation::{CGPoint, CGRect};
use objc2_foundation::NSString;
use serde_json::Value;
use std::cell::RefCell;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[link(name = "WebKit", kind = "framework")]
unsafe extern "C" {}

#[derive(Default)]
struct Mailbox {
    commands: Vec<String>,
    events: Vec<(u64, String)>,
    layout: Layout,
    committed_layout: Option<Layout>,
    hidden: bool,
    stopped: bool,
}

type Shared = Arc<Mutex<Mailbox>>;
pub(super) struct Player(Shared);

impl Player {
    pub fn new(layout: Layout) -> Self {
        let state = Arc::new(Mutex::new(Mailbox { layout, hidden: true, ..Mailbox::default() }));
        let owner = state.clone();
        DispatchQueue::main().exec_async(move || {
            VIEW.with(|slot| {
                slot.take();
                if let Some(view) = View::create(owner.clone()) {
                    slot.replace(Some(view));
                    poll(owner);
                } else {
                    owner.lock().unwrap().stopped = true;
                }
            });
        });
        Self(state)
    }

    pub fn send(&self, command: Value) {
        let json = command.to_string();
        self.0.lock().unwrap().commands.push(json);
    }

    // Only JSON serialized by the lyrics worker is accepted here. Avoid parsing
    // thousands of timestamps again on the game thread.
    pub fn lyrics(&self, generation: u64, lines: &str) {
        let json = format!(r#"{{"type":"lyrics","gen":{generation},"lines":{lines}}}"#);
        self.0.lock().unwrap().commands.push(json);
    }

    pub fn update(&self, layout: Layout, hidden: bool) -> Option<(Vec<(u64, String)>, Option<Layout>)> {
        let mut mailbox = self.0.lock().unwrap();
        if mailbox.stopped { return None; }
        let committed = mailbox.committed_layout.take();
        // The game may still hold the pre-drag layout on this tick. A commit
        // wins once, then the returned layout becomes the game's saved value.
        mailbox.layout = committed.unwrap_or(layout);
        mailbox.hidden = hidden;
        Some((std::mem::take(&mut mailbox.events), committed))
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let owner = self.0.clone();
        owner.lock().unwrap().stopped = true;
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

// UIKit drives dragging at the display's touch rate. No coordinates are sent
// through the title bridge or game tick; only the final layout is committed.
struct DragIvars {
    output: Shared,
    origin: std::cell::Cell<Option<CGPoint>>,
}

extern_protocol!(
    // SAFETY: UIKit defines this protocol and it inherits NSObjectProtocol.
    // Its delegate methods are optional; the implemented selector is below.
    #[name = "UIGestureRecognizerDelegate"]
    unsafe trait HudGestureDelegate: NSObjectProtocol {}
);

define_class!(
    // SAFETY: NSObject has no subclassing requirements. UIKit invokes these
    // target/delegate methods on the main thread, and no UI object leaves it.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[name = "OvertoneLyricsHUDDragTarget"]
    #[ivars = DragIvars]
    struct HudDragTarget;

    unsafe impl NSObjectProtocol for HudDragTarget {}
    unsafe impl HudGestureDelegate for HudDragTarget {}

    impl HudDragTarget {
        #[unsafe(method(gestureRecognizer:shouldReceiveTouch:))]
        fn should_receive_touch(&self, gesture: &AnyObject, touch: &AnyObject) -> bool {
            self.accepts_touch(gesture, touch)
        }

        #[unsafe(method(overtoneDrag:))]
        fn drag(&self, gesture: &AnyObject) {
            // SAFETY: This callback is installed only on our WKWebView's pan.
            // Its window and safe-area guide share the frame coordinate space.
            unsafe {
                let state: isize = msg_send![gesture, state];
                let web: Option<Retained<AnyObject>> = msg_send![gesture, view];
                let Some(web) = web else { return };
                let window: Option<Retained<AnyObject>> = msg_send![&*web, window];
                let Some(window) = window else { return };
                let guide: Retained<AnyObject> = msg_send![&*window, safeAreaLayoutGuide];
                let safe: CGRect = msg_send![&*guide, layoutFrame];
                if state == 1 {
                    let frame: CGRect = msg_send![&*web, frame];
                    self.ivars().origin.set(Some(frame.origin));
                }
                if matches!(state, 1 | 2 | 3)
                    && let Some(origin) = self.ivars().origin.get()
                {
                    let translation: CGPoint = msg_send![gesture, translationInView: &*window];
                    let layout = self.ivars().output.lock().unwrap().layout;
                    let desired = CGPoint::new(origin.x + translation.x, origin.y + translation.y);
                    let frame = layout.positioned(safe, desired).frame(safe);
                    let _: () = msg_send![&*web, setFrame: frame];
                }
                if matches!(state, 3 | 4 | 5) && self.ivars().origin.take().is_some() {
                    let frame: CGRect = msg_send![&*web, frame];
                    let mut output = self.ivars().output.lock().unwrap();
                    if !output.stopped {
                        let layout = output.layout.positioned(safe, frame.origin);
                        output.layout = layout;
                        output.committed_layout = Some(layout);
                    }
                }
            }
        }
    }
);

impl HudDragTarget {
    // Keep early returns in an ordinary Rust bool method. The selector macro
    // converts only the helper result to Objective-C BOOL at the ABI boundary.
    fn accepts_touch(&self, gesture: &AnyObject, touch: &AnyObject) -> bool {
        let state = self.ivars().output.lock().unwrap();
        if state.stopped || state.hidden { return false; }
        drop(state);
        // SAFETY: UIKit supplies its recognizer and touch. Restrict the pan
        // to the cover/title header, excluding the size and corner tools.
        unsafe {
            let web: Option<Retained<AnyObject>> = msg_send![gesture, view];
            let Some(web) = web else { return false };
            let bounds: CGRect = msg_send![&*web, bounds];
            let point: CGPoint = msg_send![touch, locationInView: &*web];
            let scale = bounds.size.width / 340.0;
            scale > 0.0 && point.x >= 0.0 && point.y >= 0.0
                && point.x < 230.0 * scale && point.y <= 48.0 * scale
        }
    }

    fn new(output: Shared) -> Retained<Self> {
        let mtm = MainThreadMarker::new().expect("HUD drag target is created on the main queue");
        let this = Self::alloc(mtm).set_ivars(DragIvars {
            output, origin: std::cell::Cell::new(None),
        });
        // SAFETY: NSObject's designated initializer has this exact signature.
        unsafe { msg_send![super(this), init] }
    }
}

struct View {
    web: Retained<AnyObject>,
    window: Retained<AnyObject>,
    pan: Retained<AnyObject>,
    drag_target: Retained<HudDragTarget>,
    output: Shared,
    started: Instant,
    ready: bool,
    hidden: bool,
    last_seq: u64,
}

impl View {
    fn create(output: Shared) -> Option<Self> {
        // SAFETY: All UIKit and WebKit objects stay on this queue. The app
        // owns one key window. objc2 handles retained and autoreleased returns.
        unsafe {
            let app: Retained<AnyObject> = msg_send![class!(UIApplication), sharedApplication];
            let window: Option<Retained<AnyObject>> = msg_send![&*app, keyWindow];
            let window = window?;
            let config: Retained<AnyObject> = msg_send![class!(WKWebViewConfiguration), new];
            let data: Retained<AnyObject> = msg_send![class!(WKWebsiteDataStore), nonPersistentDataStore];
            let _: () = msg_send![&*config, setWebsiteDataStore: &*data];
            let _: () = msg_send![&*config, setAllowsInlineMediaPlayback: true];
            let _: () = msg_send![&*config, setMediaTypesRequiringUserActionForPlayback: 0_usize];
            let alloc: Allocated<AnyObject> = msg_send![class!(WKWebView), alloc];
            let web: Retained<AnyObject> = msg_send![alloc, initWithFrame: CGRect::default(), configuration: &*config];
            let user_agent = NSString::from_str(audio::USER_AGENT);
            let _: () = msg_send![&*web, setCustomUserAgent: &*user_agent];
            let clear: Retained<AnyObject> = msg_send![class!(UIColor), clearColor];
            let scroll: Retained<AnyObject> = msg_send![&*web, scrollView];
            let _: () = msg_send![&*web, setOpaque: false];
            let _: () = msg_send![&*web, setBackgroundColor: &*clear];
            let _: () = msg_send![&*scroll, setBackgroundColor: &*clear];
            let _: () = msg_send![&*scroll, setScrollEnabled: false];
            let _: () = msg_send![&*web, setHidden: true];
            let drag_target = HudDragTarget::new(output.clone());
            let alloc: Allocated<AnyObject> = msg_send![class!(UIPanGestureRecognizer), alloc];
            let pan: Retained<AnyObject> = msg_send![alloc, initWithTarget: &*drag_target, action: sel!(overtoneDrag:)];
            let _: () = msg_send![&*pan, setDelegate: &*drag_target];
            let _: () = msg_send![&*pan, setMinimumNumberOfTouches: 1_usize];
            let _: () = msg_send![&*pan, setMaximumNumberOfTouches: 1_usize];
            let _: () = msg_send![&*pan, setDelaysTouchesBegan: false];
            let _: () = msg_send![&*pan, setDelaysTouchesEnded: false];
            let _: () = msg_send![&*web, addGestureRecognizer: &*pan];
            let view = Self {
                web, window, pan, drag_target, output, started: Instant::now(), ready: false, hidden: true, last_seq: 0,
            };
            let layout = view.output.lock().unwrap().layout;
            view.layout(layout);
            let _: () = msg_send![&*view.window, addSubview: &*view.web];
            let html = NSString::from_str(hud::PAGE);
            let base: Option<&AnyObject> = None;
            let navigation: Option<Retained<AnyObject>> = msg_send![&*view.web, loadHTMLString: &*html, baseURL: base];
            navigation?;
            Some(view)
        }
    }

    fn layout(&self, layout: Layout) {
        // SAFETY: The attached window owns its layout guide. Frame coordinates
        // are local to the same window and follow rotation and safe-area changes.
        unsafe {
            let guide: Retained<AnyObject> = msg_send![&*self.window, safeAreaLayoutGuide];
            let safe: CGRect = msg_send![&*guide, layoutFrame];
            let current: CGRect = msg_send![&*self.web, frame];
            let frame = if self.drag_target.ivars().origin.get().is_some() {
                // Do not snap back while the finger is moving. Still clamp
                // after a safe-area change or rotation during that gesture.
                layout.positioned(safe, current.origin).frame(safe)
            } else { layout.frame(safe) };
            if current != frame {
                let _: () = msg_send![&*self.web, setFrame: frame];
            }
        }
    }

    fn pump(&mut self) -> bool {
        // SAFETY: Only the main queue reads WKWebView.title. It changes on a
        // control action, never on playback time updates or rendered frames.
        let title: Option<Retained<NSString>> = unsafe { msg_send![&*self.web, title] };
        let title = title.map(|s| s.to_string()).unwrap_or_default();
        self.ready |= title == "ot-ready";
        if !self.ready && self.started.elapsed() > Duration::from_secs(15) {
            return false;
        }
        let event = if title.starts_with('[') && title.len() <= 96 {
            serde_json::from_str::<(u64, u64, String)>(&title).ok()
        } else {
            None
        };
        let (layout, hidden, mut commands) = {
            let mut state = self.output.lock().unwrap();
            if state.stopped { return false; }
            let mut commands = if self.ready { std::mem::take(&mut state.commands) } else { Vec::new() };
            if let Some((seq, generation, action)) = event {
                if seq > self.last_seq && state.events.len() < 32 {
                    self.last_seq = seq;
                    state.events.push((generation, action));
                }
                if seq <= self.last_seq {
                    commands.push(format!(r#"{{"type":"ack","seq":{seq}}}"#));
                }
            }
            (state.layout, state.hidden || !self.ready, commands)
        };
        self.layout(layout);
        if hidden != self.hidden {
            self.hidden = hidden;
            // SAFETY: This view was created on and remains on the main queue.
            unsafe { let _: () = msg_send![&*self.web, setHidden: hidden]; }
            commands.push(format!(r#"{{"type":"visibility","value":{}}}"#, !hidden));
        }
        if !commands.is_empty() {
            // Commands are serialized data, never HTML. Batch a cache hit and
            // its metadata in the same JS task, after the page is ready.
            let mut script = String::new();
            for command in commands {
                script.push_str("window.overtone(");
                script.push_str(&command);
                script.push_str(");");
            }
            let script = NSString::from_str(&script);
            let done: Option<&block2::DynBlock<dyn Fn(*mut AnyObject, *mut AnyObject)>> = None;
            // SAFETY: WebKit takes an NSString and an optional completion block.
            unsafe {
                let _: () = msg_send![&*self.web, evaluateJavaScript: &*script, completionHandler: done];
            }
        }
        true
    }
}

impl Drop for View {
    fn drop(&mut self) {
        // SAFETY: No part of the retained view leaves the main queue. Suspend
        // media first so a pending play request cannot outlive the HUD.
        let done: Option<&block2::DynBlock<dyn Fn()>> = None;
        unsafe {
            let _: () = msg_send![&*self.pan, setEnabled: false];
            let delegate: Option<&AnyObject> = None;
            let _: () = msg_send![&*self.pan, setDelegate: delegate];
            let _: () = msg_send![&*self.web, removeGestureRecognizer: &*self.pan];
            let _: () = msg_send![&*self.web, setAllMediaPlaybackSuspended: true, completionHandler: done];
            let _: () = msg_send![&*self.web, stopLoading];
            let _: () = msg_send![&*self.web, removeFromSuperview];
        }
    }
}

fn poll(owner: Shared) {
    let active = VIEW.with_borrow_mut(|slot| {
        let Some(view) = slot.as_mut().filter(|v| Arc::ptr_eq(&owner, &v.output)) else { return false };
        // The Mods switch stops dispatching hooks, so teardown must also work here.
        if !mod_api::__private::mod_index(super::MOD_ID).is_some_and(mod_api::__private::mod_index_on)
            || !view.pump()
        {
            owner.lock().unwrap().stopped = true;
            slot.take();
            return false;
        }
        true
    });
    if active {
        let _ = DispatchQueue::main().after(DispatchTime::NOW.time(80_000_000), move || poll(owner));
    }
}
