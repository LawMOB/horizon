// Included in horizon_mod_render::render so the overlay shares WorldDrawn and wgpu.
//
// The game side builds quads per section into `blazematica::overlay::SCENE`; this uploads the
// sections that changed and draws them. The GPU objects are kept in `blazematica::overlay::GPU`
// (the mod's crate has no wgpu, so it holds them as `Any`). A depth buffer of the pass's own keeps
// the ghosts' inner faces hidden; the world's depth (`render_needs`) hides what is behind
// terrain, unless the overlay is set to show through it. The highlights come in a second pass
// over all of it, never tested against the world.
fn blazematica_world_drawn(world: &mut WorldDrawn<'_>) {
    const SHADER: &str = r#"
struct U { clip: mat4x4<f32>, params: vec4<f32>, offset: vec4<f32> };
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var atlas_sampler: sampler;
@group(0) @binding(3) var world_depth: texture_depth_2d;

struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) @interpolate(flat) back: u32,
};

@vertex fn vs(@location(0) p: vec3<f32>, @location(1) uv: vec2<f32>, @location(2) layer: u32,
              @location(3) color: vec4<f32>, @location(4) light: u32,
              @location(5) normal: vec4<f32>) -> Out {
    var o: Out;
    o.pos = u.clip * vec4<f32>(p, 1.0);
    o.uv = uv;
    o.color = color;
    // A flat face gives every corner the same answer.
    let rel = p + u.offset.xyz;
    o.back = select(0u, 1u, normal.w > 0.5 && dot(rel, normal.xyz) > 0.0);
    return o;
}

@fragment fn fs(in: Out) -> @location(0) vec4<f32> {
    if in.back == 1u { discard; }
    if u.params.y < 0.5 {
        // Reversed depth: 1 is near, 0 the sky. Behind the world's surface: hidden.
        let dims = vec2<f32>(textureDimensions(world_depth));
        let at = clamp(in.pos.xy * u.params.zw, vec2<f32>(0.0), dims - vec2<f32>(1.0));
        let d = textureLoad(world_depth, vec2<i32>(at), 0);
        if in.pos.z < d - 0.000002 { discard; }
    }
    let t = textureSampleLevel(atlas, atlas_sampler, in.uv, 0.0);
    if t.a < 0.1 { discard; }
    return t * in.color;
}
"#;
    /// Bytes per vertex (`blazematica::overlay::Vertex`).
    const STRIDE: u64 = std::mem::size_of::<blazematica::overlay::Vertex>() as u64;

    struct Gpu {
        /// The device everything here was made on: after device recovery the game draws with a
        /// new one, whose format may be the same.
        device: wgpu::Device,
        format: wgpu::TextureFormat,
        pipeline: wgpu::RenderPipeline,
        layout: wgpu::BindGroupLayout,
        sampler: wgpu::Sampler,
        uniform: wgpu::Buffer,
        /// The same for the highlights' pass (always through terrain).
        marks_uniform: wgpu::Buffer,
        white: wgpu::Texture,
        depth: Option<(wgpu::TextureView, [u32; 2])>,
        /// Per section: the revision uploaded, its vertex buffer and quad count.
        sections: std::collections::HashMap<[i32; 3], (u64, wgpu::Buffer, u32)>,
        marks: std::collections::HashMap<[i32; 3], (u64, wgpu::Buffer, u32)>,
        indices: Option<(wgpu::Buffer, u32)>,
        revision: u64,
    }

    fn new_gpu(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Gpu {
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::VERTEX_FRAGMENT, ty, count: None };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Blazematica ghost bindings"),
            entries: &[
                entry(0, wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }),
                entry(
                    1,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(2, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
                entry(
                    3,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
            ],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Blazematica ghost shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Blazematica ghost layout"),
            bind_group_layouts: &[Some(&layout)],
            ..Default::default()
        });
        // pos, uv, layer, color, light, normal (then glint_uv, unused).
        let attributes = wgpu::vertex_attr_array![
            0 => Float32x3, 1 => Float32x2, 2 => Uint32, 3 => Unorm8x4, 4 => Uint32, 5 => Snorm8x4
        ];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Blazematica ghosts"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: STRIDE,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &attributes,
                })],
            },
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Blazematica atlas"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let uniform_buffer = || {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Blazematica ghost uniform"),
                size: 96,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let (uniform, marks_uniform) = (uniform_buffer(), uniform_buffer());
        let white = wgpu::util::DeviceExt::create_texture_with_data(
            device,
            queue,
            &wgpu::TextureDescriptor {
                label: Some("Blazematica white"),
                size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &[255, 255, 255, 255],
        );
        Gpu {
            device: device.clone(),
            format,
            pipeline,
            layout,
            sampler,
            uniform,
            marks_uniform,
            white,
            depth: None,
            sections: std::collections::HashMap::new(),
            marks: std::collections::HashMap::new(),
            indices: None,
            revision: u64::MAX,
        }
    }

    /// Brings the GPU's sections in line with the scene: gone ones dropped, changed ones
    /// uploaded again, the rest kept.
    fn sync(gpu: &mut Gpu, device: &wgpu::Device, scene: &mut blazematica::overlay::Scene) {
        gpu.revision = scene.revision;
        for (wanted, have) in [(&mut scene.sections, &mut gpu.sections), (&mut scene.marks, &mut gpu.marks)] {
            have.retain(|k, (rev, ..)| wanted.get(k).is_some_and(|(r, _)| r == rev));
            for (key, (rev, quads)) in wanted.iter_mut() {
                let n = (quads.len() / 4) as u32;
                if have.contains_key(key) || n == 0 {
                    continue;
                }
                let buffer = wgpu::util::DeviceExt::create_buffer_init(
                    device,
                    &wgpu::util::BufferInitDescriptor {
                        label: Some("Blazematica ghost vertices"),
                        contents: bytemuck::cast_slice(&quads[..n as usize * 4]),
                        usage: wgpu::BufferUsages::VERTEX,
                    },
                );
                have.insert(*key, (*rev, buffer, n));
                *quads = Vec::new();
            }
        }
        let most = gpu.sections.values().chain(gpu.marks.values()).map(|(_, _, n)| *n).max().unwrap_or(0);
        if most > 0 && gpu.indices.as_ref().is_none_or(|(_, n)| *n < most) {
            let n = most.next_power_of_two();
            let data: Vec<u32> = (0..n).flat_map(|q| [0, 1, 2, 0, 2, 3].map(|i| q * 4 + i)).collect();
            let buffer = wgpu::util::DeviceExt::create_buffer_init(
                device,
                &wgpu::util::BufferInitDescriptor {
                    label: Some("Blazematica ghost indices"),
                    contents: bytemuck::cast_slice(&data),
                    usage: wgpu::BufferUsages::INDEX,
                },
            );
            gpu.indices = Some((buffer, n));
        }
    }

    /// Whether section `key` may be on screen: false only when all its corners lie beyond one
    /// side of the view (or all behind the camera). The frames (keys far out of the world) are
    /// always drawn.
    fn in_view(clip: &glam::Mat4, key: [i32; 3], anchor: [i32; 3]) -> bool {
        if key.iter().any(|&v| v <= i32::MIN + 16) {
            return true;
        }
        let lo = [0, 1, 2].map(|i| (i64::from(key[i]) * 16 - i64::from(anchor[i])) as f32);
        let mut out = [0u8; 5];
        for c in 0..8 {
            let p = glam::Vec3::new(
                lo[0] + if c & 1 == 0 { 0.0 } else { 16.0 },
                lo[1] + if c & 2 == 0 { 0.0 } else { 16.0 },
                lo[2] + if c & 4 == 0 { 0.0 } else { 16.0 },
            );
            let q = *clip * p.extend(1.0);
            out[0] += u8::from(q.x < -q.w);
            out[1] += u8::from(q.x > q.w);
            out[2] += u8::from(q.y < -q.w);
            out[3] += u8::from(q.y > q.w);
            out[4] += u8::from(q.w <= 0.0);
        }
        out.iter().all(|&n| n < 8)
    }

    let mut scene = blazematica::overlay::SCENE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(scene) = scene.as_mut() else { return };
    if !scene.visible || (scene.sections.is_empty() && scene.marks.is_empty()) {
        return;
    }
    let mut slot = blazematica::overlay::GPU.lock().unwrap_or_else(|e| e.into_inner());
    let fresh = slot.as_ref().and_then(|b| b.downcast_ref::<Gpu>()).is_none_or(|g| g.format != world.color_format || g.device != *world.device);
    if fresh {
        // Made anew, on a new device or for a new format: what was uploaded before is gone with
        // the old one, so the overlay's geometry is built again (`lost`).
        if slot.is_some() {
            scene.lost = true;
        }
        *slot = Some(Box::new(new_gpu(world.device, world.queue, world.color_format)));
    }
    let Some(gpu) = slot.as_mut().and_then(|b| b.downcast_mut::<Gpu>()) else { return };
    if gpu.revision != scene.revision {
        sync(gpu, world.device, scene);
    }
    let Some((indices, _)) = &gpu.indices else { return };
    let indices = indices.clone();
    let anchor = glam::DVec3::new(f64::from(scene.anchor[0]), f64::from(scene.anchor[1]), f64::from(scene.anchor[2]));
    let offset = (anchor - world.camera).as_vec3();
    let clip = world.jittered * glam::Mat4::from_translation(offset);
    let scale = [
        world.depth_size[0] as f32 / world.size[0].max(1) as f32,
        world.depth_size[1] as f32 / world.size[1].max(1) as f32,
    ];
    let uniform = |through: bool| {
        let mut u = [0.0f32; 24];
        u[..16].copy_from_slice(&clip.to_cols_array());
        u[16..20].copy_from_slice(&[0.0, if through { 1.0 } else { 0.0 }, scale[0], scale[1]]);
        u[20..23].copy_from_slice(&[offset.x, offset.y, offset.z]);
        u
    };
    world.queue.write_buffer(&gpu.uniform, 0, bytemuck::cast_slice(&uniform(scene.through)));
    world.queue.write_buffer(&gpu.marks_uniform, 0, bytemuck::cast_slice(&uniform(true)));
    let atlas_view = world.atlas.map_or_else(|| gpu.white.create_view(&Default::default()), |a| a.create_view(&Default::default()));
    let group_with = |buffer: &wgpu::Buffer| {
        world.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Blazematica ghost resources"),
            layout: &gpu.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&atlas_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&gpu.sampler) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(world.depth) },
            ],
        })
    };
    let (group, marks_group) = (group_with(&gpu.uniform), group_with(&gpu.marks_uniform));
    let size = world.size;
    if gpu.depth.as_ref().is_none_or(|(_, s)| *s != size) {
        let texture = world.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Blazematica ghost depth"),
            size: wgpu::Extent3d { width: size[0].max(1), height: size[1].max(1), depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        gpu.depth = Some((texture.create_view(&Default::default()), size));
    }
    let Some((depth, _)) = &gpu.depth else { return };
    // The ghosts, then the highlights over them: each pass with a depth buffer of its own.
    for (group, sections) in [(&group, &gpu.sections), (&marks_group, &gpu.marks)] {
        if sections.is_empty() {
            continue;
        }
        let mut pass = world.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Blazematica ghosts"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: world.color_view,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: depth,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Discard }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_pipeline(&gpu.pipeline);
        pass.set_bind_group(0, group, &[]);
        pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
        for (key, (_, buffer, quads)) in sections {
            if !in_view(&clip, *key, scene.anchor) {
                continue;
            }
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw_indexed(0..quads * 6, 0, 0..1);
        }
    }
}
