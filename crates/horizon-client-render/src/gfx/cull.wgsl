// Occlusion culling of solid section draws (gfx/cull.rs).

struct Params {
    // This frame's test: a test that sees its box stores the number.
    stamp: u32,
    // Boxes covering more than this share of the screen count as seen.
    big: f32,
    count: u32,
    pad: u32,
}
// The leading member of terrain.wgsl's Globals.
struct Globals {
    view_proj: mat4x4<f32>,
}

// One test per section or far tile: its visible index (which names its
// origin), then its draws in `phase2` for each solid pass (gfx/cull.rs's
// `place`): the first pass's first draw, both passes' draw counts (the
// second's in the high 16 bits), the second pass's first draw. No draws:
// phase 1 drew it, and the test only tells whether it is still in sight.
// Then its box's lowest and highest corner around the origin: a section's
// padded mesh bounds, or -1 and 17 (`SECTION_BOX`) without mesh bounds.
struct Test {
    data: vec4<u32>,
    low: vec4<f32>,
    high: vec4<f32>,
}
@group(0) @binding(0) var<storage, read> tests: array<Test>;
// Per test: the stamp of the frame whose test saw the box.
@group(0) @binding(1) var<storage, read_write> results: array<atomic<u32>>;
// Phase 2's draws, 5 words each, with instance counts of 0 until seen.
@group(0) @binding(2) var<storage, read_write> phase2: array<u32>;
// Camera-relative origin of each visible section.
@group(0) @binding(3) var<storage, read> origins: array<vec4<f32>>;
@group(0) @binding(4) var<uniform> globals: Globals;
@group(0) @binding(5) var<uniform> params: Params;

struct Box {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat) test: u32,
}

fn corner(origin: vec3<f32>, low: vec3<f32>, high: vec3<f32>, c: u32) -> vec3<f32> {
    return origin + vec3(
        select(low.x, high.x, (c & 1u) != 0u),
        select(low.y, high.y, (c & 2u) != 0u),
        select(low.z, high.z, (c & 4u) != 0u),
    );
}

// Project the padded box to a screen rectangle and rasterize it at the
// closest reversed depth among its eight corners. The uniform depth can
// only add false-visible results: any visible box point is also inside
// this rectangle and passes this conservative depth test. Boxes crossing
// the near plane or covering a large screen area count as visible.
@vertex
fn vs_box(@builtin(vertex_index) v: u32, @builtin(instance_index) t: u32) -> Box {
    // One four-vertex triangle strip covers the rectangle without duplicate vertices.
    let test = tests[t];
    let origin = origins[test.data.x].xyz;
    let low = test.low.xyz;
    let high = test.high.xyz;
    var out: Box;
    out.test = t;
    var lo = vec2(1e30);
    var hi = vec2(-1e30);
    var closest = 0.0;
    var behind = false;
    for (var c = 0u; c < 8u; c++) {
        let p = globals.view_proj * vec4(corner(origin, low, high, c), 1.0);
        // Avoid dividing by an almost-zero clip w near the camera plane.
        behind = behind || p.w <= 1e-6;
        let inv_w = 1.0 / max(p.w, 1e-6);
        let q = p.xy * inv_w;
        lo = min(lo, q);
        hi = max(hi, q);
        closest = max(closest, p.z * inv_w);
    }
    let left = max(lo, vec2(-1.0));
    let right = min(hi, vec2(1.0));
    let size = max(right - left, vec2(0.0));
    let near = all(origin < vec3(1.0) - low) && all(origin > vec3(-1.0) - high);
    if near || behind || size.x * size.y > params.big * 4.0 {
        var p = vec2(-1.0, 1.0);
        if v == 1u {
            p.x += 0.05;
        } else if v >= 2u {
            p.y -= 0.05;
        }
        out.position = vec4(p, 1.0, 1.0);
        return out;
    }
    let x_high = v == 1u || v == 3u;
    let y_high = v == 2u || v == 3u;
    let x = select(left.x, right.x, x_high);
    let y = select(left.y, right.y, y_high);
    out.position = vec4(x, y, clamp(closest, 0.0, 1.0), 1.0);
    return out;
}
// The box is seen at this fragment: store the stamp, and give its phase 2
// draws their instance.
fn see(t: u32) {
    // Many fragments can see the same box. The stamp is atomic even when
    // they store the same value; only the first writer enables its draws.
    if atomicLoad(&results[t]) == params.stamp {
        return;
    }
    if atomicExchange(&results[t], params.stamp) == params.stamp {
        return;
    }
    // Each test owns these draw entries. No other fragment writes them;
    // phase 2 consumes them only after this render pass finishes.
    let test = tests[t].data;
    for (var k = 0u; k < (test.z & 0xffffu); k++) {
        phase2[(test.y + k) * 5u + 1u] = 1u;
    }
    for (var k = 0u; k < (test.z >> 16u); k++) {
        phase2[(test.w + k) * 5u + 1u] = 1u;
    }
}

// Phase 1's depth, where the test runs in the shader (gfx/cull.rs). A depth
// view bound as an unfilterable float: naga's GLSL backend cannot `textureLoad`
// a depth texture, and the texel is the same value.
@group(1) @binding(0) var depth: texture_2d<f32>;

// The world pass's reversed depth test, greater or equal passing, made here:
// where it cannot be forced before a shader that writes storage, a fragment
// that fails it would still write. Where it can, `fs_box_early` (cull.rs)
// runs only for the fragments that pass it.
@fragment
fn fs_box(in: Box) {
    if in.position.z >= textureLoad(depth, vec2<u32>(in.position.xy), 0).r {
        see(in.test);
    }
}
