// Adapted from horizon-ios-source (MIT).
// Copyright (c) 2026 Ludovic Marie and the Horizon contributors.
// See ../../LICENSE for the original license notice.
//! The Performance page's system calls on iOS: thermal state, Low Power Mode, free memory, the
//! display link's frame rate range, the Metal Performance HUD, MetricKit and MetalFX.

use super::{FrameRateRange, LINK};
use crate::{DeviceState, Thermal};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, AnyProtocol, Bool, ClassBuilder, NSObject, Sel};
use objc2::{ClassType, class, msg_send, sel};
use objc2_foundation::NSString;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use wgpu::hal::api::Metal;

#[link(name = "MetalFX", kind = "framework")]
unsafe extern "C" {}
#[link(name = "MetricKit", kind = "framework")]
unsafe extern "C" {}

unsafe extern "C" {
    /// `<os/proc.h>` (iOS 13): bytes the process may still allocate before it reaches its
    /// memory limit; 0 where it doesn't apply.
    fn os_proc_available_memory() -> usize;
}

/// UIKit queries stay on the main thread at window setup and the once-a-second device poll.
/// Frame pacing only reads this cache, without sending Objective-C messages per frame.
static MAXIMUM_FRAME_RATE: AtomicU32 = AtomicU32::new(60);

pub fn maximum_frame_rate() -> u32 {
    MAXIMUM_FRAME_RATE.load(Ordering::Relaxed)
}

pub fn refresh_display_rate() {
    // Safety: UIKit's documented properties, read on the main thread. The application keeps
    // the windows and their screens alive while we inspect them. Use the window's screen for
    // an external display; mainScreen is the fallback before the window becomes key.
    unsafe {
        let application: *mut AnyObject = msg_send![class!(UIApplication), sharedApplication];
        let mut screen: *mut AnyObject = std::ptr::null_mut();
        if !application.is_null() {
            let windows: *mut AnyObject = msg_send![application, windows];
            if !windows.is_null() {
                let count: usize = msg_send![windows, count];
                for index in 0..count {
                    let window: *mut AnyObject = msg_send![windows, objectAtIndex: index];
                    if window.is_null() {
                        continue;
                    }
                    let key: Bool = msg_send![window, isKeyWindow];
                    if key.as_bool() {
                        screen = msg_send![window, screen];
                        break;
                    }
                }
            }
        }
        if screen.is_null() {
            screen = msg_send![class!(UIScreen), mainScreen];
        }
        if !screen.is_null() {
            let maximum: isize = msg_send![screen, maximumFramesPerSecond];
            if maximum > 0 {
                MAXIMUM_FRAME_RATE.store(maximum.clamp(10, 120) as u32, Ordering::Relaxed);
            }
        }
    }
}

pub fn device_state() -> DeviceState {
    refresh_display_rate();
    // Safety: Foundation's documented class method and property reads; the C function takes
    // nothing.
    unsafe {
        let info: *mut AnyObject = msg_send![class!(NSProcessInfo), processInfo];
        let (thermal, low_power) = if info.is_null() {
            (Thermal::Nominal, false)
        } else {
            let state: isize = msg_send![info, thermalState];
            let low: Bool = msg_send![info, isLowPowerModeEnabled];
            (Thermal::of_state(state), low.as_bool())
        };
        let free = os_proc_available_memory();
        let (battery_percent, charging) = battery();
        DeviceState {
            thermal,
            low_power,
            free_memory_mib: (free > 0)
                .then(|| (free / (1024 * 1024)).min(u32::MAX as usize) as u32),
            battery_percent,
            charging,
        }
    }
}

/// `UIDevice`'s battery level and state (monitoring turned on at the first call; main thread).
fn battery() -> (Option<u8>, bool) {
    static MONITORING: AtomicBool = AtomicBool::new(false);
    // Safety: UIKit's documented class method and properties, on the main thread (the game's
    // loop); batteryLevel is a float (-1 unknown), batteryState an NSInteger.
    unsafe {
        let device: *mut AnyObject = msg_send![class!(UIDevice), currentDevice];
        if device.is_null() {
            return (None, false);
        }
        if !MONITORING.swap(true, Ordering::Relaxed) {
            let _: () = msg_send![device, setBatteryMonitoringEnabled: Bool::YES];
        }
        let level: f32 = msg_send![device, batteryLevel];
        let state: isize = msg_send![device, batteryState];
        let percent = (level >= 0.0).then(|| (level * 100.0).round().clamp(0.0, 100.0) as u8);
        // UIDeviceBatteryStateCharging (2) or Full (3).
        (percent, state >= 2)
    }
}

pub fn set_frame_rate(fps: u32) {
    static LAST: AtomicU32 = AtomicU32::new(0);
    let fps = fps.clamp(10, maximum_frame_rate());
    let link = LINK.load(Ordering::Acquire);
    if link.is_null() || LAST.swap(fps, Ordering::Relaxed) == fps {
        return;
    }
    // Safety: the display link made on this (main) thread, alive for the app's life; the
    // range setter exists from iOS 15, the frames-per-second one before.
    unsafe {
        let ranged: Bool = msg_send![link, respondsToSelector: sel!(setPreferredFrameRateRange:)];
        if ranged.as_bool() {
            let range = FrameRateRange::of(crate::frame_rate_range(fps));
            let _: () = msg_send![link, setPreferredFrameRateRange: range];
        } else {
            let _: () = msg_send![link, setPreferredFramesPerSecond: fps as isize];
        }
    }
}

pub fn set_metal_hud(surface: &wgpu::Surface<'_>, on: bool) -> bool {
    // Safety: read access to the surface's layer, which wgpu keeps alive while the guard lives;
    // QuartzCore's documented property setter (iOS 16), with a dictionary or nil.
    unsafe {
        let Some(hal) = surface.as_hal::<Metal>() else {
            return false;
        };
        let layer = hal.render_layer().lock();
        let layer = &**layer as *const _ as *const AnyObject;
        let settable: Bool = msg_send![layer, respondsToSelector: sel!(setDeveloperHUDProperties:)];
        if !settable.as_bool() {
            return false;
        }
        if on {
            let key = NSString::from_str("mode");
            let value = NSString::from_str("default");
            let properties: *mut AnyObject = msg_send![
                class!(NSDictionary),
                dictionaryWithObject: &*value,
                forKey: &*key
            ];
            let _: () = msg_send![layer, setDeveloperHUDProperties: properties];
        } else {
            let none: *const AnyObject = std::ptr::null();
            let _: () = msg_send![layer, setDeveloperHUDProperties: none];
        }
        true
    }
}

/// Where MetricKit's reports go; `None` while the setting is off.
static REPORTS: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Writes each payload of an `NSArray` of `MXMetricPayload`s or `MXDiagnosticPayload`s as JSON.
fn write_payloads(kind: &str, payloads: *mut AnyObject) {
    let Some(dir) = REPORTS.lock().unwrap_or_else(|e| e.into_inner()).clone() else {
        return;
    };
    if payloads.is_null() || std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    // Safety: an NSArray of payloads, which MetricKit keeps alive during the callback;
    // `JSONRepresentation` returns NSData whose bytes are valid for its length.
    unsafe {
        let count: usize = msg_send![payloads, count];
        for i in 0..count {
            let payload: *mut AnyObject = msg_send![payloads, objectAtIndex: i];
            if payload.is_null() {
                continue;
            }
            let data: *mut AnyObject = msg_send![payload, JSONRepresentation];
            if data.is_null() {
                continue;
            }
            let len: usize = msg_send![data, length];
            let bytes: *const std::ffi::c_void = msg_send![data, bytes];
            if bytes.is_null() || len == 0 {
                continue;
            }
            let json = std::slice::from_raw_parts(bytes.cast::<u8>(), len);
            let path = dir.join(format!("{kind}-{stamp}-{i}.json"));
            if let Err(e) = std::fs::write(&path, json) {
                log::warn!("MetricKit: couldn't write {}: {e}", path.display());
            }
        }
    }
}

extern "C-unwind" fn metrics(_this: &AnyObject, _cmd: Sel, payloads: *mut AnyObject) {
    write_payloads("metrics", payloads);
}
extern "C-unwind" fn diagnostics(_this: &AnyObject, _cmd: Sel, payloads: *mut AnyObject) {
    write_payloads("diagnostics", payloads);
}

/// The subscriber object, made once.
fn subscriber() -> Option<*mut AnyObject> {
    static SUBSCRIBER: Mutex<usize> = Mutex::new(0);
    let mut made = SUBSCRIBER.lock().unwrap_or_else(|e| e.into_inner());
    if *made != 0 {
        return Some(*made as *mut AnyObject);
    }
    let class = match AnyClass::get(c"HorizonMetricsSubscriber") {
        Some(class) => class,
        None => {
            let mut builder = ClassBuilder::new(c"HorizonMetricsSubscriber", NSObject::class())?;
            if let Some(protocol) = AnyProtocol::get(c"MXMetricManagerSubscriber") {
                builder.add_protocol(protocol);
            }
            // Safety: both take the payload array (`v@:@`), as the protocol declares them.
            unsafe {
                builder.add_method(
                    sel!(didReceiveMetricPayloads:),
                    metrics as extern "C-unwind" fn(_, _, _),
                );
                builder.add_method(
                    sel!(didReceiveDiagnosticPayloads:),
                    diagnostics as extern "C-unwind" fn(_, _, _),
                );
            }
            builder.register()
        }
    };
    // Safety: `new` on an NSObject subclass; the object is kept for the app's life.
    let object: Option<Retained<AnyObject>> = unsafe { msg_send![class, new] };
    let object = Retained::into_raw(object?);
    *made = object as usize;
    Some(object)
}

pub fn set_diagnostics(dir: Option<&std::path::Path>) -> bool {
    static SUBSCRIBED: AtomicBool = AtomicBool::new(false);
    *REPORTS.lock().unwrap_or_else(|e| e.into_inner()) = dir.map(|d| d.to_path_buf());
    if dir.is_none() && !SUBSCRIBED.load(Ordering::Relaxed) {
        return true;
    }
    let Some(manager_class) = AnyClass::get(c"MXMetricManager") else {
        return false;
    };
    let Some(target) = subscriber() else {
        return false;
    };
    // Safety: MetricKit's documented class method and instance methods, with the subscriber
    // object, which lives for the app's life.
    unsafe {
        let manager: *mut AnyObject = msg_send![manager_class, sharedManager];
        if manager.is_null() {
            return false;
        }
        let on = dir.is_some();
        if on == SUBSCRIBED.swap(on, Ordering::Relaxed) {
            return true;
        }
        if on {
            let _: () = msg_send![manager, addSubscriber: target];
            // What iOS kept from before (a crash's diagnostics come at the next start).
            for (getter, kind) in [
                (sel!(pastDiagnosticPayloads), "diagnostics"),
                (sel!(pastPayloads), "metrics"),
            ] {
                let has: Bool = msg_send![manager, respondsToSelector: getter];
                if has.as_bool() {
                    let past: *mut AnyObject = msg_send![manager, performSelector: getter];
                    write_payloads(kind, past);
                }
            }
        } else {
            let _: () = msg_send![manager, removeSubscriber: target];
        }
    }
    true
}

/// A raw Metal object (`id`), retained.
type Id = Retained<AnyObject>;

/// Retains the object behind a Metal protocol reference.
fn retain<T: ?Sized>(object: &T) -> Option<Id> {
    // Safety: a live Objective-C object (a Metal protocol object), retained once more.
    unsafe { Retained::retain(object as *const T as *const AnyObject as *mut AnyObject) }
}

/// What a scaler was made for: input size, output size, input and output pixel formats.
type ScalerKey = ([usize; 4], [usize; 2]);

/// Scalers kept for the sizes used last (Dynamic Resolution steps between a few).
const KEPT_SCALERS: usize = 4;

#[derive(Default)]
pub struct MetalFx {
    /// Scalers for the sizes used last, the newest first.
    scalers: Vec<(ScalerKey, Id)>,
    /// Scalers replaced in the last few frames: a command buffer still on the GPU may use one.
    retired: Vec<(u8, Id)>,
    /// MetalFX failed once: the world is stretched from then on.
    failed: bool,
}

impl MetalFx {
    pub fn supported(device: &wgpu::Device) -> bool {
        let Some(class) = AnyClass::get(c"MTLFXSpatialScalerDescriptor") else {
            return false;
        };
        // Safety: the device's own Metal device, alive while the guard lives; MetalFX's class
        // method (iOS 16).
        unsafe {
            let Some(hal) = device.as_hal::<Metal>() else {
                return false;
            };
            let raw = &**hal.raw_device() as *const _ as *const AnyObject;
            let ok: Bool = msg_send![class, supportsDevice: raw];
            ok.as_bool()
        }
    }

    fn give_up(&mut self, why: &str) -> bool {
        log::warn!("MetalFX is off for this run: {why}");
        self.failed = true;
        self.retired
            .extend(self.scalers.drain(..).map(|(_, s)| (4, s)));
        false
    }

    pub fn upscale(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        input: &wgpu::Texture,
        output: &wgpu::Texture,
    ) -> bool {
        if self.failed {
            return false;
        }
        self.retired.retain_mut(|(frames, _)| {
            *frames = frames.saturating_sub(1);
            *frames > 0
        });
        // Safety: the Metal objects under wgpu's, retained here so they outlive the guards.
        let objects = unsafe {
            let device = device
                .as_hal::<Metal>()
                .and_then(|d| retain(&**d.raw_device()));
            let input = input.as_hal::<Metal>().and_then(|t| retain(t.raw_handle()));
            let output = output
                .as_hal::<Metal>()
                .and_then(|t| retain(t.raw_handle()));
            device.zip(input).zip(output)
        };
        let Some(((raw_device, input_tex), output_tex)) = objects else {
            return self.give_up("wgpu isn't running on Metal");
        };
        // Safety: MTLTexture's documented property reads.
        let key: ScalerKey = unsafe {
            let size = |t: &AnyObject| -> [usize; 2] {
                let w: usize = msg_send![t, width];
                let h: usize = msg_send![t, height];
                [w, h]
            };
            let format = |t: &AnyObject| -> usize { msg_send![t, pixelFormat] };
            let (i, o) = (size(&input_tex), size(&output_tex));
            (
                [i[0], i[1], o[0], o[1]],
                [format(&input_tex), format(&output_tex)],
            )
        };
        match self.scalers.iter().position(|(made, _)| *made == key) {
            Some(i) => {
                let kept = self.scalers.remove(i);
                self.scalers.insert(0, kept);
            }
            None => match make_scaler(&raw_device, key, &input_tex, &output_tex) {
                Ok(scaler) => {
                    self.scalers.insert(0, (key, scaler));
                    if self.scalers.len() > KEPT_SCALERS
                        && let Some((_, old)) = self.scalers.pop()
                    {
                        self.retired.push((4, old));
                    }
                }
                Err(why) => return self.give_up(why),
            },
        }
        let Some((_, scaler)) = self.scalers.first() else {
            return false;
        };
        let [in_w, in_h, ..] = key.0;
        // Safety: MetalFX's documented setters with this frame's textures, then the encode into
        // the encoder's own command buffer (a fresh encoder only used here, which wgpu ends).
        unsafe {
            let _: () = msg_send![&**scaler, setColorTexture: &*input_tex];
            let _: () = msg_send![&**scaler, setOutputTexture: &*output_tex];
            let _: () = msg_send![&**scaler, setInputContentWidth: in_w];
            let _: () = msg_send![&**scaler, setInputContentHeight: in_h];
            encoder.as_hal_mut::<Metal, _, _>(|hal| {
                let Some(buffer) = hal.and_then(|e| e.raw_command_buffer()) else {
                    return false;
                };
                let buffer = buffer as *const _ as *const AnyObject;
                let _: () = msg_send![&**scaler, encodeToCommandBuffer: buffer];
                true
            })
        }
    }
}

/// A spatial scaler for `key`'s sizes and formats, checked against the textures' usages.
fn make_scaler(
    device: &AnyObject,
    key: ScalerKey,
    input: &AnyObject,
    output: &AnyObject,
) -> Result<Id, &'static str> {
    let class = AnyClass::get(c"MTLFXSpatialScalerDescriptor").ok_or("MetalFX needs iOS 16")?;
    let ([in_w, in_h, out_w, out_h], [in_format, out_format]) = key;
    // Safety: MetalFX's documented descriptor and scaler API (iOS 16); usages are
    // MTLTextureUsage bit sets.
    unsafe {
        let supported: Bool = msg_send![class, supportsDevice: device];
        if !supported.as_bool() {
            return Err("this GPU doesn't support it");
        }
        let descriptor: Option<Id> = msg_send![class, new];
        let descriptor = descriptor.ok_or("no scaler descriptor")?;
        let _: () = msg_send![&*descriptor, setInputWidth: in_w];
        let _: () = msg_send![&*descriptor, setInputHeight: in_h];
        let _: () = msg_send![&*descriptor, setOutputWidth: out_w];
        let _: () = msg_send![&*descriptor, setOutputHeight: out_h];
        let _: () = msg_send![&*descriptor, setColorTextureFormat: in_format];
        let _: () = msg_send![&*descriptor, setOutputTextureFormat: out_format];
        // MTLFXSpatialScalerColorProcessingModePerceptual: display-referred colour.
        let _: () = msg_send![&*descriptor, setColorProcessingMode: 0isize];
        let scaler: Option<Id> = msg_send![&*descriptor, newSpatialScalerWithDevice: device];
        let scaler = scaler.ok_or("the scaler couldn't be made")?;
        let usage = |t: &AnyObject| -> usize { msg_send![t, usage] };
        let needs_in: usize = msg_send![&*scaler, colorTextureUsage];
        let needs_out: usize = msg_send![&*scaler, outputTextureUsage];
        if needs_in & !usage(input) != 0 || needs_out & !usage(output) != 0 {
            return Err("the world's textures lack a usage it needs");
        }
        Ok(scaler)
    }
}
