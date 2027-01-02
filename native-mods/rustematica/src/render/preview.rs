//! Isometric voxel preview of a schematic for the mod menu.
//!
//! The preview is rendered once into a small RGBA bitmap (software z-buffer,
//! orthographic isometric camera), cached in `ModState` and uploaded into the
//! shared HUD `horizon/modimage` slot by `client_tick_pre`. The menu then draws
//! it with a single `DrawContext::sprite` call, so a schematic with thousands
//! of blocks costs nothing per frame.
//!
//! Colours come from the running game (`block_state_map_color` /
//! `block_state_map_color_rgba`), with a small fallback for states the client
//! does not know. No game-data tables are embedded in the mod.

use std::collections::HashMap;

use crate::schematic::litematic::Schematic;
use crate::schematic::palette::PaletteEntry;

/// Square size of the generated preview texture (pixels).
pub const PREVIEW_SIZE: u32 = 160;

/// Safety cap for very large schematics; the preview stays responsive.
/// Sized so that full builds like the 47k-block `2b2t-jesus` statue are
/// rendered completely instead of being cut off by y-order.
const MAX_PREVIEW_BLOCKS: usize = 1_000_000;

/// Cached preview bitmap and its upload state.
#[derive(Clone, Debug)]
pub struct PreviewCache {
    /// Schema key + schema allocation pointer + size; changes rebuild the image.
    pub key: String,
    /// Key of the schematic shown in the image (`state.schemas` key).
    pub schema_key: String,
    /// Bitmap width in pixels.
    pub width: u32,
    /// Bitmap height in pixels.
    pub height: u32,
    /// RGBA pixels, row-major from the top left.
    pub rgba: Vec<u8>,
    /// Whether the current bitmap was uploaded into `horizon/modimage`.
    pub uploaded: bool,
}

const ISO_X: f32 = 0.866_025_4;
const ISO_Y: f32 = 0.5;

struct Projector {
    scale: f32,
    min_u: f32,
    min_v: f32,
    off_x: f32,
    off_y: f32,
}

impl Projector {
    fn project(&self, x: f32, y: f32, z: f32) -> [f32; 3] {
        let u = (x - z) * ISO_X;
        let v = (x + z) * ISO_Y - y;
        [
            self.off_x + (u - self.min_u) * self.scale,
            self.off_y + (v - self.min_v) * self.scale,
            x + y + z,
        ]
    }
}

fn color_to_rgb(color: u32) -> [u8; 3] {
    [
        ((color >> 16) & 0xFF) as u8,
        ((color >> 8) & 0xFF) as u8,
        (color & 0xFF) as u8,
    ]
}

fn shade_rgb(rgb: [u8; 3], shade: f32) -> [u8; 3] {
    let scale = |v: u8| ((v as f32) * shade).round().clamp(0.0, 255.0) as u8;
    [scale(rgb[0]), scale(rgb[1]), scale(rgb[2])]
}

struct FaceVertex {
    x: f32,
    y: f32,
    depth: f32,
}

fn raster_triangle(
    a: &FaceVertex,
    b: &FaceVertex,
    c: &FaceVertex,
    rgb: [u8; 3],
    size: usize,
    depth: &mut [f32],
    pixels: &mut [[u8; 4]],
) {
    let min_x = a.x.min(b.x).min(c.x).floor().max(0.0) as i32;
    let max_x = (a.x.max(b.x).max(c.x).ceil() as i32).min(size as i32 - 1);
    let min_y = a.y.min(b.y).min(c.y).floor().max(0.0) as i32;
    let max_y = (a.y.max(b.y).max(c.y).ceil() as i32).min(size as i32 - 1);
    if min_x > max_x || min_y > max_y {
        return;
    }
    let area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    if area.abs() < 1.0e-6 {
        return;
    }
    let inv_area = 1.0 / area;
    for py in min_y..=max_y {
        let fy = py as f32 + 0.5;
        for px in min_x..=max_x {
            let fx = px as f32 + 0.5;
            let w0 = ((b.x - fx) * (c.y - fy) - (c.x - fx) * (b.y - fy)) * inv_area;
            let w1 = ((c.x - fx) * (a.y - fy) - (a.x - fx) * (c.y - fy)) * inv_area;
            let w2 = 1.0 - w0 - w1;
            if w0 < -1.0e-4 || w1 < -1.0e-4 || w2 < -1.0e-4 {
                continue;
            }
            let z = w0 * a.depth + w1 * b.depth + w2 * c.depth;
            let index = py as usize * size + px as usize;
            if z > depth[index] {
                depth[index] = z;
                pixels[index] = [rgb[0], rgb[1], rgb[2], 255];
            }
        }
    }
}

fn raster_quad(
    p0: [f32; 3],
    p1: [f32; 3],
    p2: [f32; 3],
    p3: [f32; 3],
    rgb: [u8; 3],
    size: usize,
    depth: &mut [f32],
    pixels: &mut [[u8; 4]],
) {
    let v = |p: [f32; 3]| FaceVertex {
        x: p[0],
        y: p[1],
        depth: p[2],
    };
    raster_triangle(&v(p0), &v(p1), &v(p2), rgb, size, depth, pixels);
    raster_triangle(&v(p0), &v(p2), &v(p3), rgb, size, depth, pixels);
}

/// Build an isometric RGBA preview of `schematic`.
///
/// `color_of` returns `0xRRGGBB` for a palette entry (normally resolved from
/// the running game's map colours by the caller). Empty schematics produce a
/// fully transparent bitmap.
pub fn build_schematic_preview<F>(
    schematic: &Schematic,
    size: u32,
    color_of: F,
) -> Vec<u8>
where
    F: Fn(&PaletteEntry) -> u32,
{
    let size = size.max(8) as usize;
    let transparent = vec![0u8; size * size * 4];

    // Collect non-air blocks (deduplicated across overlapping regions).
    let mut cells: HashMap<(i32, i32, i32), [u8; 3]> = HashMap::new();
    'regions: for region in &schematic.regions {
        let palette_colors: Vec<[u8; 3]> = region
            .palette
            .iter()
            .map(|entry| color_to_rgb(color_of(entry)))
            .collect();
        for (x, y, z, palette_id, _) in region.iter_blocks() {
            let Some(&rgb) = palette_colors.get(palette_id as usize) else {
                continue;
            };
            cells.insert((x, y, z), rgb);
            if cells.len() >= MAX_PREVIEW_BLOCKS {
                break 'regions;
            }
        }
    }
    if cells.is_empty() {
        return transparent;
    }

    let mut min_x = i32::MAX;
    let mut min_y = i32::MAX;
    let mut min_z = i32::MAX;
    let mut max_x = i32::MIN;
    let mut max_y = i32::MIN;
    let mut max_z = i32::MIN;
    for &(x, y, z) in cells.keys() {
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        min_z = min_z.min(z);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
        max_z = max_z.max(z);
    }

    // Projected extents of the bounding box corners (with the +1 cube extents).
    let mut min_u = f32::INFINITY;
    let mut max_u = f32::NEG_INFINITY;
    let mut min_v = f32::INFINITY;
    let mut max_v = f32::NEG_INFINITY;
    for x in [min_x as f32, max_x as f32 + 1.0] {
        for y in [min_y as f32, max_y as f32 + 1.0] {
            for z in [min_z as f32, max_z as f32 + 1.0] {
                let u = (x - z) * ISO_X;
                let v = (x + z) * ISO_Y - y;
                min_u = min_u.min(u);
                max_u = max_u.max(u);
                min_v = min_v.min(v);
                max_v = max_v.max(v);
            }
        }
    }
    let span_u = (max_u - min_u).max(1.0e-3);
    let span_v = (max_v - min_v).max(1.0e-3);
    let pad = 3.0f32.max(size as f32 * 0.03);
    let avail = (size as f32 - 2.0 * pad).max(1.0);
    let scale = (avail / span_u).min(avail / span_v);
    let used_w = span_u * scale;
    let used_h = span_v * scale;
    let projector = Projector {
        scale,
        min_u,
        min_v,
        off_x: (size as f32 - used_w) * 0.5,
        off_y: (size as f32 - used_h) * 0.5,
    };

    let mut depth = vec![f32::NEG_INFINITY; size * size];
    let mut pixels = vec![[0u8; 4]; size * size];

    // Camera at (+x, +y, +z): only +X (east), +Y (top) and +Z (south) faces face it.
    for (&(x, y, z), &rgb) in &cells {
        let fx = x as f32;
        let fy = y as f32;
        let fz = z as f32;
        if !cells.contains_key(&(x, y + 1, z)) {
            let rgb = shade_rgb(rgb, 1.0);
            raster_quad(
                projector.project(fx, fy + 1.0, fz),
                projector.project(fx + 1.0, fy + 1.0, fz),
                projector.project(fx + 1.0, fy + 1.0, fz + 1.0),
                projector.project(fx, fy + 1.0, fz + 1.0),
                rgb,
                size,
                &mut depth,
                &mut pixels,
            );
        }
        if !cells.contains_key(&(x + 1, y, z)) {
            let rgb = shade_rgb(rgb, 0.82);
            raster_quad(
                projector.project(fx + 1.0, fy, fz),
                projector.project(fx + 1.0, fy + 1.0, fz),
                projector.project(fx + 1.0, fy + 1.0, fz + 1.0),
                projector.project(fx + 1.0, fy, fz + 1.0),
                rgb,
                size,
                &mut depth,
                &mut pixels,
            );
        }
        if !cells.contains_key(&(x, y, z + 1)) {
            let rgb = shade_rgb(rgb, 0.64);
            raster_quad(
                projector.project(fx, fy, fz + 1.0),
                projector.project(fx + 1.0, fy, fz + 1.0),
                projector.project(fx + 1.0, fy + 1.0, fz + 1.0),
                projector.project(fx, fy + 1.0, fz + 1.0),
                rgb,
                size,
                &mut depth,
                &mut pixels,
            );
        }
    }

    let mut rgba = Vec::with_capacity(size * size * 4);
    for pixel in pixels {
        rgba.extend_from_slice(&pixel);
    }
    rgba
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schematic::palette::Palette;
    use crate::schematic::region::RegionInfo;
    use crate::schematic::transform::LocalBlockPos;

    fn test_schematic(size: [i32; 3], ids: &[u32]) -> Schematic {
        let mut palette = Palette::new();
        palette.add(PaletteEntry::new("minecraft:air".into(), vec![]));
        palette.add(PaletteEntry::new("minecraft:stone".into(), vec![]));
        let region = RegionInfo::from_ids(
            "Main".into(),
            LocalBlockPos::new(0, 0, 0),
            LocalBlockPos::new(size[0], size[1], size[2]),
            palette,
            ids,
        )
        .unwrap();
        Schematic::from_regions("Preview", vec![region])
    }

    #[test]
    fn empty_schematic_is_transparent() {
        let schematic = Schematic::new("empty");
        let rgba = build_schematic_preview(&schematic, 32, |_| 0xFF0000);
        assert_eq!(rgba.len(), 32 * 32 * 4);
        assert!(rgba.chunks_exact(4).all(|p| p[3] == 0));
    }

    #[test]
    fn single_block_preview_is_visible_and_shaded() {
        let schematic = test_schematic([1, 1, 1], &[1]);
        let rgba = build_schematic_preview(&schematic, 64, |entry| {
            if entry.block_id == "minecraft:stone" {
                0x80_80_80
            } else {
                0
            }
        });
        let opaque: Vec<_> = rgba.chunks_exact(4).filter(|p| p[3] == 255).collect();
        assert!(opaque.len() > 20, "one cube should cover a visible area");
        // Three visible faces have three distinct shades of grey.
        let mut distinct: Vec<[u8; 4]> = opaque.iter().map(|p| [p[0], p[1], p[2], p[3]]).collect();
        distinct.sort_unstable();
        distinct.dedup();
        assert!(distinct.len() >= 3, "expected top/east/south shades: {distinct:?}");
        // Transparent background remains around the cube.
        assert!(rgba.chunks_exact(4).any(|p| p[3] == 0));
    }

    #[test]
    fn preview_uses_palette_colour() {
        let schematic = test_schematic([2, 1, 1], &[1, 1]);
        let rgba = build_schematic_preview(&schematic, 48, |_| 0xE0_20_20);
        let opaque: Vec<_> = rgba.chunks_exact(4).filter(|p| p[3] == 255).collect();
        assert!(!opaque.is_empty());
        assert!(opaque.iter().all(|p| p[0] > p[1] && p[0] > p[2]));
    }

    #[test]
    fn tall_preview_is_not_truncated_at_old_block_cap() {
        // 25,600 stone blocks under a green top layer: more than the old
        // 24,000-block cap, which stopped iterating before the top layer.
        let mut palette = Palette::new();
        palette.add(PaletteEntry::new("minecraft:air".into(), vec![]));
        palette.add(PaletteEntry::new("minecraft:stone".into(), vec![]));
        palette.add(PaletteEntry::new("minecraft:diamond_block".into(), vec![]));
        // 80 x 40 x 8 = 25,600 blocks; the top y layer is the green cap.
        let mut ids = vec![1u32; 80 * 40 * 8];
        let last_layer = ids.len() - 80 * 8;
        for id in &mut ids[last_layer..] {
            *id = 2;
        }
        let region = RegionInfo::from_ids(
            "Monument".into(),
            LocalBlockPos::new(0, 0, 0),
            LocalBlockPos::new(80, 40, 8),
            palette,
            &ids,
        )
        .unwrap();
        let schematic = Schematic::from_regions("Spire", vec![region]);
        let rgba = build_schematic_preview(&schematic, 64, |entry| match entry.block_id.as_str() {
            "minecraft:stone" => 0xE0_20_20,
            "minecraft:diamond_block" => 0x20_E0_20,
            _ => 0,
        });
        let has_green = rgba
            .chunks_exact(4)
            .any(|p| p[3] == 255 && p[1] > p[0] && p[1] > p[2]);
        assert!(has_green, "top block must be visible in the preview");
        let has_red = rgba
            .chunks_exact(4)
            .any(|p| p[3] == 255 && p[0] > p[1] && p[0] > p[2]);
        assert!(has_red, "lower stone blocks must still be drawn");
    }
}
