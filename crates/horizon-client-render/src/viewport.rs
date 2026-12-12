//! Logical screen proportions supplied by a linked client extension.
//!
//! Surface and HDR targets keep their physical size. Only screen projections,
//! GUI layout and pointer coordinates use this viewport. Native overlays can
//! explicitly opt out (for example touchscreen controls).
use std::sync::OnceLock;

static ASPECT_PROVIDER: OnceLock<fn(f32) -> f32> = OnceLock::new();

/// Register the process's screen-aspect provider. A provider returns its input
/// to preserve the native viewport; it must not acquire a renderer/game lock.
/// Returns false when another extension has already installed a provider.
pub fn install_aspect_provider(provider: fn(f32) -> f32) -> bool {
    ASPECT_PROVIDER.set(provider).is_ok()
}

/// The requested projection aspect, or the native aspect for an absent or
/// invalid override. Validation keeps accidental NaN/zero values out of matrices.
pub fn aspect(native: f32) -> f32 {
    let requested = ASPECT_PROVIDER.get().map_or(native, |provider| provider(native));
    valid_aspect(native, requested)
}

fn valid_aspect(native: f32, requested: f32) -> f32 {
    if requested.is_finite() && (0.5..=4.0).contains(&requested) {
        requested
    } else {
        native
    }
}

/// The logical framebuffer used for GUI layout, stretched across the physical
/// surface when an aspect override is active. Native mode preserves every pixel.
pub fn gui_size(physical: [u32; 2]) -> [u32; 2] {
    if physical.contains(&0) {
        return physical;
    }
    let native = physical[0] as f32 / physical[1] as f32;
    size_for_aspect(physical, aspect(native))
}

fn size_for_aspect(physical: [u32; 2], requested: f32) -> [u32; 2] {
    if physical.contains(&0) {
        return physical;
    }
    let native = physical[0] as f32 / physical[1] as f32;
    let requested = valid_aspect(native, requested);
    if requested == native {
        return physical;
    }
    [(f64::from(physical[1]) * f64::from(requested)).round().max(1.0) as u32, physical[1]]
}

/// Physical cursor/touch-mouse position to logical framebuffer pixels, before
/// dividing by the GUI scale. Raw gameplay touch controls must stay physical.
pub fn physical_to_gui(at: [f64; 2], physical: [u32; 2]) -> [f64; 2] {
    map_position(at, physical, gui_size(physical))
}

/// Logical framebuffer pixels to physical pixels, for IME and virtual pointers.
pub fn gui_to_physical(at: [f64; 2], physical: [u32; 2]) -> [f64; 2] {
    map_position(at, gui_size(physical), physical)
}

fn map_position(at: [f64; 2], from: [u32; 2], to: [u32; 2]) -> [f64; 2] {
    std::array::from_fn(|i| {
        if from[i] == 0 { at[i] } else { at[i] * f64::from(to[i]) / f64::from(from[i]) }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_invalid_and_minimized_viewports_keep_the_physical_size() {
        for size in [[1920, 1080], [1170, 2532], [0, 0], [0, 720]] {
            let native = size[0] as f32 / size[1].max(1) as f32;
            assert_eq!(size_for_aspect(size, native), size);
            for invalid in [0.0, -1.0, f32::NAN, f32::INFINITY, 4.1] {
                assert_eq!(size_for_aspect(size, invalid), size);
            }
        }
    }

    #[test]
    fn four_by_three_stretches_gui_and_pointer_over_the_same_surface() {
        let physical = [1920, 1080];
        let logical = size_for_aspect(physical, 4.0 / 3.0);
        assert_eq!(logical, [1440, 1080]);
        // A native button at physical x=1600 is hit at logical x=1200.
        assert_eq!(map_position([1600.0, 900.0], physical, logical), [1200.0, 900.0]);
        assert_eq!(map_position([1200.0, 900.0], logical, physical), [1600.0, 900.0]);
        assert_eq!(map_position([1920.0, 1080.0], physical, logical), [1440.0, 1080.0]);
    }
}
