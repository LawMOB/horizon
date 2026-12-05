//! iOS display refresh, thermal state, MetalFX and diagnostics.
// Adapted from horizon-ios-source (MIT).
// Copyright (c) 2026 Ludovic Marie and the Horizon contributors.
// The accompanying LICENSE retains the MIT notice.

/// Device temperature reported by NSProcessInfo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Thermal {
    #[default]
    Nominal,
    Fair,
    Serious,
    Critical,
}
impl Thermal {
    pub fn of_state(state: isize) -> Self {
        match state {
            ..=0 => Self::Nominal,
            1 => Self::Fair,
            2 => Self::Serious,
            _ => Self::Critical,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Nominal => "Cool",
            Self::Fair => "Warm",
            Self::Serious => "Hot",
            Self::Critical => "Very hot",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DeviceState {
    pub thermal: Thermal,
    pub low_power: bool,
    pub free_memory_mib: Option<u32>,
    pub battery_percent: Option<u8>,
    pub charging: bool,
}

pub fn device_state() -> DeviceState {
    imp::device_state()
}
/// The frame cap the current display can present. Unlimited options use its maximum;
/// saved presets retain their requested FPS so they still work on ProMotion devices.
pub fn effective_frame_cap(limit: i32) -> i32 {
    frame_cap_for_display(limit, imp::maximum_frame_rate())
}

fn frame_cap_for_display(limit: i32, maximum: u32) -> i32 {
    let maximum = maximum.clamp(10, 120) as i32;
    if (1..260).contains(&limit) {
        limit.min(maximum)
    } else {
        maximum
    }
}

/// The reference implementation's minimum, maximum and preferred refresh rates.
pub fn frame_rate_range(fps: u32) -> (f32, f32, f32) {
    let fps = fps.clamp(10, 120) as f32;
    ((fps * 2.0 / 3.0).max(10.0).round(), fps, fps)
}
pub fn window_ready() {
    imp::refresh_display_rate();
    imp::request_high_frame_rate();
}
pub fn set_frame_rate(fps: u32) {
    imp::set_frame_rate(fps)
}
pub fn set_metal_hud(surface: &wgpu::Surface<'_>, on: bool) -> bool {
    imp::set_metal_hud(surface, on)
}
pub fn set_diagnostics(dir: Option<&std::path::Path>) -> bool {
    imp::set_diagnostics(dir)
}

pub struct MetalFx(imp::MetalFx);
impl Default for MetalFx {
    fn default() -> Self {
        Self::new()
    }
}
impl MetalFx {
    pub fn new() -> Self {
        Self(imp::MetalFx::default())
    }
    pub fn supported(device: &wgpu::Device) -> bool {
        imp::MetalFx::supported(device)
    }
    /// Use a fresh encoder, as wgpu and raw Metal commands cannot mix in one encoder.
    pub fn upscale(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        input: &wgpu::Texture,
        output: &wgpu::Texture,
    ) -> bool {
        self.0.upscale(device, encoder, input, output)
    }
}

#[cfg(not(target_os = "ios"))]
mod imp {
    pub fn refresh_display_rate() {}
    pub fn maximum_frame_rate() -> u32 {
        120
    }
    pub fn request_high_frame_rate() {}
    pub fn device_state() -> super::DeviceState {
        super::DeviceState::default()
    }
    pub fn set_frame_rate(_fps: u32) {}
    pub fn set_metal_hud(_surface: &wgpu::Surface<'_>, _on: bool) -> bool {
        false
    }
    pub fn set_diagnostics(_dir: Option<&std::path::Path>) -> bool {
        false
    }
    #[derive(Default)]
    pub struct MetalFx;
    impl MetalFx {
        pub fn supported(_device: &wgpu::Device) -> bool {
            false
        }
        pub fn upscale(
            &mut self,
            _device: &wgpu::Device,
            _encoder: &mut wgpu::CommandEncoder,
            _input: &wgpu::Texture,
            _output: &wgpu::Texture,
        ) -> bool {
            false
        }
    }
}

#[cfg(target_os = "ios")]
mod imp {
    use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
    mod perf;
    pub use perf::{
        MetalFx, device_state, maximum_frame_rate, refresh_display_rate, set_diagnostics,
        set_frame_rate, set_metal_hud,
    };
    static LINK: AtomicPtr<objc2::runtime::AnyObject> = AtomicPtr::new(std::ptr::null_mut());
    #[link(name = "QuartzCore", kind = "framework")]
    unsafe extern "C" {}

    /// `CAFrameRateRange`.
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct FrameRateRange {
        minimum: f32,
        maximum: f32,
        preferred: f32,
    }
    impl FrameRateRange {
        fn of(range: (f32, f32, f32)) -> Self {
            Self {
                minimum: range.0,
                maximum: range.1,
                preferred: range.2,
            }
        }
    }
    // Safety: three floats, as QuartzCore declares the struct.
    unsafe impl objc2::Encode for FrameRateRange {
        const ENCODING: objc2::Encoding = objc2::Encoding::Struct(
            "CAFrameRateRange",
            &[
                <f32 as objc2::Encode>::ENCODING,
                <f32 as objc2::Encode>::ENCODING,
                <f32 as objc2::Encode>::ENCODING,
            ],
        );
    }

    /// A display link asking for the screen's maximum frame rate, kept for the app's life.
    /// iOS runs a ProMotion display at 60 Hz unless something asks for more (Info.plist's
    /// CADisableMinimumFrameDurationOnPhone allows it); the game's Metal frames, drawn from its own
    /// loop, then come as fast as the display.
    pub fn request_high_frame_rate() {
        use objc2::rc::Retained;
        use objc2::runtime::{AnyClass, AnyObject, Bool, ClassBuilder, NSObject, Sel};
        use objc2::{ClassType, class, msg_send, sel};
        use objc2_foundation::NSString;
        static DONE: AtomicBool = AtomicBool::new(false);
        if DONE.swap(true, Ordering::Relaxed) {
            return;
        }
        extern "C-unwind" fn tick(_this: &AnyObject, _cmd: Sel, _link: *mut AnyObject) {}
        let class = match AnyClass::get(c"HorizonFrameRateTarget") {
            Some(class) => class,
            None => {
                let Some(mut builder) =
                    ClassBuilder::new(c"HorizonFrameRateTarget", NSObject::class())
                else {
                    return;
                };
                // Safety: the method's signature matches the selector (`tick:` takes the link).
                unsafe {
                    builder.add_method(sel!(tick:), tick as extern "C-unwind" fn(_, _, _));
                }
                builder.register()
            }
        };
        // Safety: QuartzCore's and Foundation's documented methods; the target and the link live
        // as long as the app (the run loop keeps the link, the link its target).
        unsafe {
            let target: Option<Retained<AnyObject>> = msg_send![class, new];
            let Some(target) = target else {
                return;
            };
            let link: *mut AnyObject = msg_send![
                class!(CADisplayLink),
                displayLinkWithTarget: &*target,
                selector: sel!(tick:)
            ];
            if link.is_null() {
                return;
            }
            let ranged: Bool =
                msg_send![link, respondsToSelector: sel!(setPreferredFrameRateRange:)];
            if ranged.as_bool() {
                let range = FrameRateRange::of(super::frame_rate_range(maximum_frame_rate()));
                let _: () = msg_send![link, setPreferredFrameRateRange: range];
            } else {
                let fps = maximum_frame_rate() as isize;
                let _: () = msg_send![link, setPreferredFramesPerSecond: fps];
            }
            let run_loop: *mut AnyObject = msg_send![class!(NSRunLoop), mainRunLoop];
            let mode = NSString::from_str("kCFRunLoopCommonModes");
            let _: () = msg_send![link, addToRunLoop: run_loop, forMode: &*mode];
            std::mem::forget(target);
            LINK.store(link, Ordering::Release);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_cap_uses_the_display_without_overriding_lower_caps() {
        assert_eq!(frame_cap_for_display(120, 60), 60);
        assert_eq!(frame_cap_for_display(120, 120), 120);
        assert_eq!(frame_cap_for_display(30, 60), 30);
        assert_eq!(frame_cap_for_display(10, 120), 10);
        for unlimited in [0, -1, 260, 1000] {
            assert_eq!(frame_cap_for_display(unlimited, 60), 60);
            assert_eq!(frame_cap_for_display(unlimited, 120), 120);
        }
        // The governor, dynamic resolution and display link receive the same budget.
        let cap = frame_cap_for_display(120, 60);
        assert_eq!(frame_rate_range(cap as u32), (40.0, 60.0, 60.0));
    }
}
