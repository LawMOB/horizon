// Animated block sprites (gfx/animate.rs), as vanilla's animate_sprite_blit
// and animate_sprite_interpolate shaders draw them: each job writes its
// frame, or the frame mixed with the next one, into one mip level of its
// sprite array layer. One invocation per texel; the job is the z coordinate.
struct Job {
    layer: u32,
    // Word offsets of the two frames' mip chains in `frames`.
    current: u32,
    next: u32,
    // Thousandths of the way from `current` to `next` (0: `current` alone).
    millis: u32,
    // Edge of the chains' first level.
    edge: u32,
}
@group(0) @binding(0) var<storage, read> frames: array<u32>;
@group(0) @binding(1) var<storage, read> jobs: array<Job>;
@group(0) @binding(2) var level: texture_storage_2d_array<rgba8unorm, write>;

fn channels(rgba: u32) -> vec4<u32> {
    return vec4(rgba & 0xffu, (rgba >> 8u) & 0xffu, (rgba >> 16u) & 0xffu, rgba >> 24u);
}

fn frame_pixel(job: Job, pixel: vec2<u32>, size: u32) -> vec4<f32> {
    // mipmap::generate: the levels at least as large as the chain's first
    // repeat it by whole pixels, the smaller ones are the chain's own.
    var texel: u32;
    if size >= job.edge {
        var source = pixel;
        if size != job.edge {
            if (size & (size - 1u)) == 0u && (job.edge & (job.edge - 1u)) == 0u {
                let shift = countTrailingZeros(size) - countTrailingZeros(job.edge);
                source = pixel >> vec2(shift);
            } else {
                source = pixel / vec2(size / job.edge);
            }
        }
        texel = source.y * job.edge + source.x;
    } else {
        // Every level above this one, each a quarter of the one before.
        texel = 4u * (job.edge * job.edge - size * size) / 3u + pixel.y * size + pixel.x;
    }
    let current = frames[job.current + texel];
    if job.millis == 0u {
        return unpack4x8unorm(current);
    }
    let next = channels(frames[job.next + texel]);
    let color = (channels(current) * (1000u - job.millis) + next * job.millis + 500u) / 1000u;
    return vec4<f32>(color) / 255.0;
}

@compute @workgroup_size(8, 8)
fn animate(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(level).x;
    if id.x >= size || id.y >= size {
        return;
    }
    let job = jobs[id.z];
    textureStore(level, id.xy, job.layer, frame_pixel(job, id.xy, size));
}

@group(0) @binding(3) var next_level: texture_storage_2d_array<rgba8unorm, write>;
@group(0) @binding(4) var next_level_2: texture_storage_2d_array<rgba8unorm, write>;
@group(0) @binding(5) var next_level_3: texture_storage_2d_array<rgba8unorm, write>;

@compute @workgroup_size(8, 8)
fn animate_tail(@builtin(global_invocation_id) id: vec3<u32>) {
    let job = jobs[id.z];
    textureStore(level, id.xy, job.layer, frame_pixel(job, id.xy, 8u));
    if id.x < 4u && id.y < 4u {
        textureStore(next_level, id.xy, job.layer, frame_pixel(job, id.xy, 4u));
        if id.x < 2u && id.y < 2u {
            textureStore(next_level_2, id.xy, job.layer, frame_pixel(job, id.xy, 2u));
            if id.x == 0u && id.y == 0u {
                textureStore(next_level_3, id.xy, job.layer, frame_pixel(job, id.xy, 1u));
            }
        }
    }
}

// The levels above the small-mip tail in a 64 px array. The binding layout
// names adjacent levels here, and 8/4/2/1 in animate_tail. Each store uses
// the same source-chain lookup and integer blend as the per-level kernel.
@compute @workgroup_size(8, 8)
fn animate_top(@builtin(global_invocation_id) id: vec3<u32>) {
    let job = jobs[id.z];
    textureStore(level, id.xy, job.layer, frame_pixel(job, id.xy, 64u));
    if id.x < 32u && id.y < 32u {
        textureStore(next_level, id.xy, job.layer, frame_pixel(job, id.xy, 32u));
        if id.x < 16u && id.y < 16u {
            textureStore(next_level_2, id.xy, job.layer, frame_pixel(job, id.xy, 16u));
        }
    }
}
