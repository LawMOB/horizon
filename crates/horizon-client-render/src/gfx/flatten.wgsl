// Flat section draws (gfx/flat.rs): copies each section draw's indices into
// one index list, in draw order, offset by the draw's base vertex. Solid
// draws index quads (0 1 2 0 2 3 per quad, as Renderer::quad_indices);
// translucent ones read their sorted indices.
struct Range {
    count: u32,
    // First sorted index, or QUADS for a solid draw (`flatten_seen`: its
    // entry in occlusion culling's phase 2 draws).
    first: u32,
    base: u32,
    // First index in the list (`flatten_seen`: its draw call).
    dst: u32,
}
const QUADS: u32 = 0xffffffffu;
const GROUP: u32 = 64u;
@group(0) @binding(0) var<storage, read> ranges: array<Range>;
@group(0) @binding(1) var<storage, read> sorted: array<u32>;
@group(0) @binding(2) var<storage, read_write> out: array<vec2<u32>>;

fn quad_pairs(base: u32, first: u32, count: u32, lane: u32) {
    for (var pair = lane; pair < count / 2u; pair += GROUP) {
        let vertex = base + (pair / 3u) * 4u;
        let part = pair % 3u;
        let offsets = select(vec2(2u, 0u), vec2(2u, 3u), part == 2u);
        out[first / 2u + pair] = vec2(vertex) + select(offsets, vec2(0u, 1u), part == 0u);
    }
}

@compute @workgroup_size(64)
fn flatten(@builtin(workgroup_id) group: vec3<u32>,
    @builtin(local_invocation_index) lane: u32) {
    let r = group.y * 65535u + group.x;
    if r >= arrayLength(&ranges) {
        return;
    }
    let d = ranges[r];
    if d.first == QUADS {
        quad_pairs(d.base, d.dst, d.count, lane);
        return;
    }
    for (var pair = lane; pair < d.count / 2u; pair += GROUP) {
        let offset = d.first + pair * 2u;
        out[d.dst / 2u + pair] = vec2(d.base) + vec2(sorted[offset], sorted[offset + 1u]);
    }
}

// Occlusion culling's phase 2 (gfx/cull.rs), after its test: the draws as
// the test left them (`DrawIndexedIndirectArgs`, the instance count 1 where
// it saw the section), and phase 2's draw calls, whose index counts start
// at 0. A draw the test saw takes the next indices of its call's run.
@group(0) @binding(3) var<storage, read> draws: array<u32>;
@group(0) @binding(4) var<storage, read_write> calls: array<atomic<u32>>;
const UNSEEN: u32 = 0xffffffffu;
var<workgroup> start: u32;

@compute @workgroup_size(64)
fn flatten_seen(@builtin(workgroup_id) group: vec3<u32>,
    @builtin(local_invocation_index) lane: u32) {
    let r = group.y * 65535u + group.x;
    if r >= arrayLength(&ranges) {
        return;
    }
    let d = ranges[r];
    if lane == 0u {
        var s = UNSEEN;
        if draws[d.first * 5u + 1u] != 0u {
            s = atomicLoad(&calls[d.dst * 5u + 2u]) + atomicAdd(&calls[d.dst * 5u], d.count);
        }
        start = s;
    }
    let s = workgroupUniformLoad(&start);
    if s == UNSEEN {
        return;
    }
    quad_pairs(d.base, s, d.count, lane);
}
