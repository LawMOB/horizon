//! Draw over terrain with Horizon's own depth mode. Never replace terrain or
//! touch the chunk mesh. Complete boxes share a per-view budget with other mods.
use super::entities::Entities;
use super::settings::{Config, ENTITIES, Layer, PLAYERS, Style, XRAY};
use mod_api::{Camera, WorldDepth, WorldDrawContext, WorldLine, WorldQuad, WorldRenderView, WorldText};

type Point = [f64; 3];
const DEPTH: WorldDepth = WorldDepth::ThroughWalls;
const EDGES: [[usize; 2]; 12] = [
    [0,1], [1,3], [3,2], [2,0], [4,5], [5,7], [7,6], [6,4], [0,4], [1,5], [2,6], [3,7],
];
const FACES: [[usize; 4]; 6] = [
    [0,1,3,2], [4,5,7,6], [0,4,6,2], [1,5,7,3], [0,1,5,4], [2,3,7,6],
];

fn midpoint(lo: Point, hi: Point) -> Point {
    std::array::from_fn(|i| (lo[i] + hi[i]) * 0.5)
}

// Test an enclosing sphere before spending any of the view's draw budget.
// Use the real view (including roll and bob) and stretched projection.
fn visible(camera: &Camera, center: Point, radius: f64) -> bool {
    let [x, y, z] = std::array::from_fn(|i| center[i] - camera.position[i]);
    let v = &camera.view;
    let axis = |i: usize| x * f64::from(v[i]) + y * f64::from(v[i + 4])
        + z * f64::from(v[i + 8]) + f64::from(v[i + 12]);
    let depth = -axis(2);
    if depth + radius <= f64::from(camera.near) { return false; }
    let px = f64::from(camera.projection[0]).abs();
    let py = f64::from(camera.projection[5]).abs();
    axis(0).abs() * px <= depth + radius * (1.0 + px)
        && axis(1).abs() * py <= depth + radius * (1.0 + py)
}

// Invert the rigid view transform at a point just beyond the near plane, so
// tracers converge at the crosshair even during bobbing and camera roll.
fn tracer_origin(camera: &Camera) -> Point {
    let v = &camera.view;
    std::array::from_fn(|i| {
        let j = i * 4;
        camera.position[i] - f64::from(v[j] * v[12] + v[j+1] * v[13]
            + v[j+2] * (v[14] + camera.near.max(0.05) * 2.0))
    })
}

#[derive(Default)]
pub(super) struct Renderer {
    lines: Vec<WorldLine>,
    quads: Vec<WorldQuad>,
    tags: Vec<WorldText>,
    line_limit: usize,
    quad_limit: usize,
    origin: Point,
}

impl Renderer {
    fn cuboid(&mut self, lo: Point, hi: Point, layer: Layer) -> bool {
        // One malformed body must not make the engine reject all other boxes
        // in this frame's atomic geometry batch.
        if (0..3).any(|i| !lo[i].is_finite() || !hi[i].is_finite() || hi[i] < lo[i]) {
            return false;
        }
        let edges = layer.style != Style::Filled;
        let fill = layer.style != Style::Outline;
        let line_cost = if edges { 12 } else { 0 } + usize::from(layer.lines);
        if self.lines.len() + line_cost > self.line_limit
            || (fill && self.quads.len() + 6 > self.quad_limit) { return false; }
        let corners: [Point; 8] = std::array::from_fn(|bits| {
            std::array::from_fn(|i| if bits & (1 << i) == 0 { lo[i] } else { hi[i] })
        });
        if fill {
            let color = layer.color | if edges { 0x3000_0000 } else { 0x5400_0000 };
            for face in FACES {
                self.quads.push(WorldQuad::new(face.map(|i| corners[i]), color, DEPTH));
            }
        }
        if edges {
            for [a,b] in EDGES {
                self.lines.push(WorldLine::new(corners[a], corners[b], layer.color | 0xf000_0000, 1.45, DEPTH));
            }
        }
        if layer.lines {
            self.lines.push(WorldLine::new(self.origin, midpoint(lo, hi), layer.color | 0xad00_0000, 1.1, DEPTH));
        }
        true
    }

    pub fn render(&mut self, camera: &Camera, view: &WorldRenderView, draw: &mut dyn WorldDrawContext,
                  config: &Config, entities: &Entities, blocks: &[[i32; 3]]) {
        let usage = draw.usage();
        self.line_limit = usage.line_capacity.saturating_sub(usage.lines) as usize;
        self.quad_limit = usage.quad_capacity.saturating_sub(usage.quads) as usize;
        self.origin = tracer_origin(camera);
        self.lines.clear();
        self.quads.clear();
        self.tags.clear();
        for target in entities.targets() {
            let layer = config.layers[if target.player { PLAYERS } else { ENTITIES }];
            if !layer.enabled { continue; }
            let [lo, hi] = target.bounds(view.partial_tick);
            let center = midpoint(lo, hi);
            let radius = (0..3).map(|i| (hi[i] - lo[i]).abs()).sum::<f64>() * 0.5;
            if !radius.is_finite() || !visible(camera, center, radius) { continue; }
            if !self.cuboid(lo, hi, layer) { continue; }
            let color = layer.color | 0xff00_0000;
            if layer.skeleton {
                for [a, b] in target.bones(view.partial_tick) {
                    if self.lines.len() >= self.line_limit { break; }
                    if a.iter().chain(&b).all(|n| n.is_finite()) {
                        self.lines.push(WorldLine::new(a, b, color, 2.35, DEPTH));
                    }
                }
            }
            if !layer.names && !layer.health { continue; }
            let mut label = String::new();
            if layer.names && let Some(name) = &target.name {
                label.extend(name.chars().filter(|c| !c.is_control()).take(36));
            }
            if layer.health && let Some((hp, max)) = target.health {
                use std::fmt::Write;
                if !label.is_empty() { label.push_str("  "); }
                let _ = write!(label, "{hp:.1}/{max:.0} \u{2665}");
            }
            if !label.is_empty() {
                let distance = (0..3).map(|i| (center[i] - view.camera[i]).powi(2)).sum::<f64>().sqrt();
                let at = [center[0], hi[1] + 0.12 + distance * 0.018, center[2]];
                self.tags.push(WorldText::new(at, label, color, DEPTH).scale(0.88).scale_with_distance().background());
            }
        }
        // Give names/health and skeletons priority over dense ore veins.
        if !self.quads.is_empty() { let _ = draw.quads(&self.quads); self.quads.clear(); }
        for tag in &self.tags {
            if draw.text(tag).is_err() { break; }
        }
        let layer = config.layers[XRAY];
        if layer.enabled {
            let usage = draw.usage();
            self.quad_limit = usage.quad_capacity.saturating_sub(usage.quads) as usize;
            for &pos in blocks {
                let lo = pos.map(f64::from);
                if !visible(camera, lo.map(|n| n + 0.5), 0.87) { continue; }
                if !self.cuboid(lo, lo.map(|n| n + 1.0), layer) { break; }
            }
        }
        if !self.quads.is_empty() { let _ = draw.quads(&self.quads); }
        if !self.lines.is_empty() { let _ = draw.lines(&self.lines); }
    }
}
