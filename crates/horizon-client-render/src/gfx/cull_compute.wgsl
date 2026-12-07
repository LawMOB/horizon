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

var<workgroup> tile_minimum: array<f32, 64>;

// One workgroup owns one 8x8 tile. Its lanes read adjacent depth pixels,
// then reduce their minima together instead of serially loading 64 pixels
// in every invocation. Reversed depth uses the least occluding pixel;
// invalid pixels keep the tile open, and out-of-target edge lanes are neutral.
@compute @workgroup_size(8, 8)
fn reduce_depth(
    @builtin(workgroup_id) tile: vec3<u32>,
    @builtin(local_invocation_id) pixel: vec3<u32>,
    @builtin(local_invocation_index) lane: u32,
) {
    let size = textureDimensions(depth);
    let tile_count = (size + vec2(7u)) / 8u;
    let at = tile.xy * 8u + pixel.xy;
    var minimum = 1.0;
    if all(at < size) {
        let z = textureLoad(depth, vec2<i32>(at), 0).r;
        minimum = select(0.0, z, z >= 0.0 && z <= 1.0);
    }
    tile_minimum[lane] = minimum;
    workgroupBarrier();
    for (var stride = 32u; stride > 0u; stride /= 2u) {
        if lane < stride {
            tile_minimum[lane] = min(tile_minimum[lane], tile_minimum[lane + stride]);
        }
        workgroupBarrier();
    }
    if lane == 0u {
        tile_depth[tile.y * tile_count.x + tile.x] = tile_minimum[0];
    }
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
