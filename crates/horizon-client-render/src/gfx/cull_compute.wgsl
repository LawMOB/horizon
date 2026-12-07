// Conservative phase-one depth queries for the optional Metal compute culler.
// Cached MIN depth covers whole 8x8 tiles; partial boundary tiles read their
// exact pixels so a hole outside the tested rectangle cannot expose its box.
struct Params {
    stamp: u32,
    big: f32,
    count: u32,
    pad: u32,
}
struct Globals {
    view_proj: mat4x4<f32>,
}
struct Test {
    data: vec4<u32>,
    low: vec4<f32>,
    high: vec4<f32>,
}
@group(0) @binding(0) var<storage, read> tests: array<Test>;
@group(0) @binding(1) var<storage, read_write> results: array<atomic<u32>>;
@group(0) @binding(2) var<storage, read_write> phase2: array<u32>;
@group(0) @binding(3) var<storage, read> origins: array<vec4<f32>>;
@group(0) @binding(4) var<uniform> globals: Globals;
@group(0) @binding(5) var<uniform> params: Params;
@group(1) @binding(0) var depth: texture_2d<f32>;
@group(1) @binding(1) var<storage, read_write> tile_depth: array<f32>;

fn finite4(v: vec4<f32>) -> bool {
    let exponent = bitcast<vec4<u32>>(v) & vec4(0x7f800000u);
    return all(exponent != vec4(0x7f800000u));
}

// The depth is reversed: the smallest value is the least occluding pixel.
// A zero/invalid pixel keeps the tile open. Edge tiles include every actual
// pixel, including the last row/column of an odd-sized world target.
@compute @workgroup_size(8, 8)
fn reduce_depth(@builtin(global_invocation_id) gid: vec3<u32>) {
    let size = textureDimensions(depth);
    let tile_count = (size + vec2(7u)) / 8u;
    if any(gid.xy >= tile_count) {
        return;
    }
    let first = gid.xy * 8u;
    let end = min(first + vec2(8u), size);
    var nearest_occluder = 1.0;
    for (var y = first.y; y < end.y; y++) {
        for (var x = first.x; x < end.x; x++) {
            let z = textureLoad(depth, vec2<i32>(i32(x), i32(y)), 0).r;
            if !(z >= 0.0 && z <= 1.0) {
                nearest_occluder = 0.0;
            } else {
                nearest_occluder = min(nearest_occluder, z);
            }
        }
    }
    tile_depth[gid.y * tile_count.x + gid.x] = nearest_occluder;
}

// One invocation owns each test and its two packed phase-two draw ranges.
fn mark_visible(index: u32) {
    atomicStore(&results[index], params.stamp);
    let draw = tests[index].data;
    for (var k = 0u; k < (draw.z & 0xffffu); k++) {
        phase2[(draw.y + k) * 5u + 1u] = 1u;
    }
    for (var k = 0u; k < (draw.z >> 16u); k++) {
        phase2[(draw.w + k) * 5u + 1u] = 1u;
    }
}

@compute @workgroup_size(64)
fn test_boxes(@builtin(global_invocation_id) gid: vec3<u32>) {
    // The Rust dispatch wraps workgroup rows at 32768 groups, 64 tests each.
    let index = gid.x + gid.y * 2097152u;
    if index >= params.count {
        return;
    }
    let test = tests[index];
    let origin = origins[test.data.x].xyz;
    let low = test.low.xyz;
    let high = test.high.xyz;
    if !finite4(vec4(origin, 1.0)) || !finite4(test.low) || !finite4(test.high)
        || any(low > high) {
        mark_visible(index);
        return;
    }
    let near = all(origin < vec3(1.0) - low) && all(origin > vec3(-1.0) - high);
    if near {
        mark_visible(index);
        return;
    }
    var lo = vec2(1e30);
    var hi = vec2(-1e30);
    var closest = 0.0;
    for (var c = 0u; c < 8u; c++) {
        let corner = origin + vec3(
            select(low.x, high.x, (c & 1u) != 0u),
            select(low.y, high.y, (c & 2u) != 0u),
            select(low.z, high.z, (c & 4u) != 0u),
        );
        let clip = globals.view_proj * vec4(corner, 1.0);
        if !finite4(clip) || clip.w <= 1e-6 {
            mark_visible(index);
            return;
        }
        let q = clip.xyz / clip.w;
        if !finite4(vec4(q, 1.0)) {
            mark_visible(index);
            return;
        }
        lo = min(lo, q.xy);
        hi = max(hi, q.xy);
        closest = max(closest, q.z);
    }
    let left = max(lo, vec2(-1.0));
    let right = min(hi, vec2(1.0));
    if any(left > right) {
        return;
    }
    let extent = max(right - left, vec2(0.0));
    if closest >= 1.0 || extent.x * extent.y > params.big * 4.0 {
        mark_visible(index);
        return;
    }
    let size = textureDimensions(depth);
    let last_pixel = vec2<i32>(size) - vec2(1);
    // NDC y grows upward; depth texture y grows downward. floor/ceil include
    // the entire projected rectangle, with conservative edge rounding.
    let uv_low = vec2(left.x * 0.5 + 0.5, 0.5 - right.y * 0.5);
    let uv_high = vec2(right.x * 0.5 + 0.5, 0.5 - left.y * 0.5);
    let first = clamp(vec2<i32>(floor(uv_low * vec2<f32>(size))), vec2(0), last_pixel);
    let last = clamp(vec2<i32>(ceil(uv_high * vec2<f32>(size))) - vec2(1), first, last_pixel);
    let first_tile = first / 8;
    let last_tile = last / 8;
    let tile_count = (size + vec2(7u)) / 8u;
    // Positive bias can only make another box visible, never hide one.
    let query_depth = clamp(closest + 1e-6, 0.0, 1.0);
    for (var ty = first_tile.y; ty <= last_tile.y; ty++) {
        for (var tx = first_tile.x; tx <= last_tile.x; tx++) {
            let minimum = tile_depth[u32(ty) * tile_count.x + u32(tx)];
            if query_depth < minimum {
                continue;
            }
            let tile_first = vec2(tx, ty) * 8;
            let tile_last = min(tile_first + vec2(7), last_pixel);
            if all(tile_first >= first) && all(tile_last <= last) {
                mark_visible(index);
                return;
            }
            // The cached minimum might be outside the rectangle. Examine only
            // its intersection before declaring a partial tile visible.
            let begin = max(tile_first, first);
            let end = min(tile_last, last);
            for (var y = begin.y; y <= end.y; y++) {
                for (var x = begin.x; x <= end.x; x++) {
                    let z = textureLoad(depth, vec2(x, y), 0).r;
                    if !(z > query_depth) {
                        mark_visible(index);
                        return;
                    }
                }
            }
        }
    }
}
