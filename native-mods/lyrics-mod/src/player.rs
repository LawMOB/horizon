//! A single transparent WKWebView owns the media element and its touch targets.
//! Only plain data crosses between the game and UIKit's main queue.
use super::{audio, hud, layout::Layout};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2::rc::{Allocated, Retained};
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_core_foundation::CGRect;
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

    pub fn update(&self, layout: Layout, hidden: bool) -> Option<Vec<(u64, String)>> {
        let mut mailbox = self.0.lock().unwrap();
        if mailbox.stopped { return None; }
        mailbox.layout = layout;
        mailbox.hidden = hidden;
        Some(std::mem::take(&mut mailbox.events))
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

struct View {
    web: Retained<AnyObject>,
    window: Retained<AnyObject>,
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
            let view = Self {
                web, window, output, started: Instant::now(), ready: false, hidden: true, last_seq: 0,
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
            let frame = layout.frame(safe);
            let current: CGRect = msg_send![&*self.web, frame];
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
        let (layout, hidden, commands) = {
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
