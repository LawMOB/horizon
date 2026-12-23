//! What the settings' automatic modes decide from each rendered frame: GPU Culling's Auto
//! (`autotune`) and Dynamic Resolution (`dynamic_resolution`).

use horizon_client::autotune::GpuCullingAuto;
use horizon_client::dynamic_resolution::{DynamicResolution, Pace};
use horizon_client::gfx::Renderer;
use horizon_client::graphics::{GpuCullingMode, Graphics};
use horizon_client::perf_overlay::FrameGraph;

// This iOS build renders at the window's pixel size. Leave saved settings intact
// (including those imported from a desktop), but never feed them to the scaler.
const NATIVE_ONLY: bool = cfg!(target_os = "ios");

pub(super) fn dynamic_active(g: &Graphics) -> bool {
    !NATIVE_ONLY && g.dynamic_resolution
}

/// One rendered frame of `r`, its CPU and whole time in milliseconds. `settled`: the player is
/// in a world that has loaded, the only frames either mode counts (a chunk load's slow frames
/// would read as a slow scene).
pub(super) fn observe(
    g: &Graphics,
    settled: bool,
    (culling, dynamic): (&mut GpuCullingAuto, &mut DynamicResolution),
    graph: &mut FrameGraph,
    r: &mut Renderer,
    (cpu_ms, frame_ms): (f32, f32),
) {
    // The performance overlay names the scale while it moves on its own.
    let adaptive = dynamic_active(g);
    graph.dynamic_scale = adaptive.then(|| dynamic.scale(g.resolution_scale));
    if !settled {
        return;
    }
    let gpu_ms = r.gpu_times.last().copied();
    // GPU Culling's Auto, only where it can be switched.
    if g.gpu_culling == GpuCullingMode::Auto
        && horizon_client::graphics::gpu_culling_offer()
            .reason()
            .is_none()
        && let Some(on) = culling.observe(cpu_ms, gpu_ms, frame_ms)
    {
        log::info!(
            "Horizon: GPU Culling Auto turns it {} ({})",
            if on { "on" } else { "off" },
            culling.state()
        );
        if r.set_gpu_culling(on).is_err() {
            culling.reset();
        }
    }
    // Dynamic Resolution: gentle while a shader pack runs (its history starts over at each
    // change), quick for Horizon's own renderer.
    if adaptive {
        let pace = if r.shader_pack_kind().is_some() {
            Pace::Gentle
        } else {
            Pace::Quick
        };
        if let Some(scale) = dynamic.observe_batch(
            &r.gpu_times,
            frame_ms,
            g.resolution_scale,
            g.target_fps,
            pace,
        ) {
            // Debug only: it changes as often as the scene does, which would flood the log.
            log::debug!("Horizon: Dynamic Resolution sets the world to {scale}%");
            apply_world_post(r, g, scale);
        }
    }
}

/// The applied world scale: always 100% on iOS, otherwise fixed or adaptive.
pub(super) fn world_scale(g: &Graphics, dynamic: &DynamicResolution) -> u32 {
    if NATIVE_ONLY {
        100
    } else if g.dynamic_resolution {
        dynamic.scale(g.resolution_scale)
    } else {
        g.resolution_scale
    }
}

/// The world's post-processing settings, at the resolution scale `scale` (percent).
pub(super) fn apply_world_post(r: &mut Renderer, g: &Graphics, scale: u32) {
    // TAA upscaling divides the input *after* the resolution scale is applied.
    let (scale, upscale) = render_ratios(g, scale, NATIVE_ONLY);
    r.set_world_post(
        scale,
        g.fxaa,
        g.taa,
        upscale,
        g.upscaling_sharpness as f32 / 100.0,
    );
}

fn render_ratios(g: &Graphics, scale: u32, native_only: bool) -> (f32, f32) {
    if native_only {
        (1.0, 1.0)
    } else {
        (scale as f32 / 100.0, g.upscaling.ratio())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_client::graphics::Upscaling;

    #[test]
    fn native_rendering_keeps_both_axes_at_surface_size_with_an_old_taa_preset() {
        let g = Graphics {
            dynamic_resolution: true,
            resolution_scale: 75,
            taa: true,
            upscaling: Upscaling::Performance,
            ..Graphics::default()
        };
        let size = |native| {
            let (scale, upscale) = render_ratios(&g, g.resolution_scale, native);
            [1792.0_f32, 828.0].map(|n| (n * scale / upscale).round() as u32)
        };
        assert_eq!(size(true), [1792, 828]);
        assert_eq!(size(false), [672, 311]);
    }
}
