use super::*;

/// Compare observable draw commands across changing depths, including a single-pixel
/// opening and an opening outside the projected box but in the same depth tile.
#[test]
fn compute_occlusion_preserves_holes_and_complete_runs_across_frames() {
    let _gpu = crate::gfx::test_gpu::lock();
    let Some(adapter) = crate::gfx::test_gpu::adapter() else { return };
    let flags = wgpu::DownlevelFlags::VERTEX_STORAGE
        | wgpu::DownlevelFlags::FRAGMENT_WRITABLE_STORAGE
        | wgpu::DownlevelFlags::COMPUTE_SHADERS;
    if !adapter.get_downlevel_capabilities().flags.contains(flags)
        || adapter.limits().max_storage_buffers_per_shader_stage < 5
        || !crate::gfx::test_gpu::supports_depth_load(&adapter)
    {
        eprintln!("skipped: compute occlusion capabilities unavailable");
        return;
    }
    let (device, queue) = crate::gfx::test_gpu::device(&adapter);
    let mut cull = Cull::new(&device, wgpu::TextureFormat::Rgba8Unorm, DepthTest::InShader)
        .expect("the shader depth-test pipeline");
    assert!(cull.enable_compute(&device), "the supported compute culler validates");
    cull.always = true;
    let mut projection = glam::Mat4::from_scale(glam::Vec3::splat(0.05));
    projection.w_axis.z = 1.0;
    let bounds = [
        [[-8.0, -8.0, -12.0], [8.0, 8.0, -10.0]],
        [[-8.0, -8.0, -18.0], [8.0, 8.0, -16.0]],
        [[-18.0, -18.0, -12.0], [18.0, 18.0, -10.0]],
        [[-0.1; 3], [0.1; 3]],
        // A small box reaches the last partial tile's bottom-right corner.
        [[19.4, -20.0, -18.0], [20.0, -19.4, -16.0]],
    ];
    let origins = buffer(&device, "Test origins", 16, TESTS_USAGE);
    queue.write_buffer(&origins, 0, bytemuck::cast_slice(&[0.0f32; 4]));
    let globals = buffer(&device, "Test projection", 64,
        wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST);
    queue.write_buffer(&globals, 0, bytemuck::cast_slice(&projection.to_cols_array()));
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Odd-sized occlusion depth"),
        size: wgpu::Extent3d { width: 65, height: 67, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let depth = texture.create_view(&Default::default());
    let hole_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("One-pixel occluder opening"),
        source: wgpu::ShaderSource::Wgsl(r#"
@vertex fn vs(@builtin(vertex_index) v: u32) -> @builtin(position) vec4<f32> {
    let xy = vec2(f32(v & 1u), f32(v >> 1u)) * 4.0 - 1.0;
    return vec4(xy, 0.0, 1.0);
}
"#.into()),
    });
    let hole_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("Depth-only opening"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &hole_shader,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: Default::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        fragment: None,
        multiview_mask: None,
        cache: None,
    });
    // Nonzero instance-count guards catch writes beyond either packed range.
    let commands = bounds.len() * 5 + 2;
    cull.phase2_capacity = commands as u64;
    cull.phase2 = buffer(&device, "Readable phase 2", commands as u64 * WORDS,
        PHASE2_USAGE | wgpu::BufferUsages::COPY_SRC);
    for (clear, hole, visible) in [
        (0.3, None, [true, false, true, true, false]),
        (0.6, None, [false, false, true, true, false]),
        (0.6, Some((24, 24)), [true, true, true, true, false]),
        (0.6, Some((18, 24)), [false, false, true, true, false]),
        (0.6, Some((64, 66)), [false, false, true, true, true]),
        (0.0, None, [true; 5]),
        (0.6, None, [false, false, true, true, false]),
    ] {
        assert!(cull.begin(&device));
        let mut draws = vec![[6u32, 0, 0, 0, 0]; commands];
        draws[0] = [6, 77, 1, 2, 3];
        draws[commands - 1] = [6, 88, 4, 5, 6];
        for (i, bounds) in bounds.iter().enumerate() {
            let first = 1 + i * 5;
            for k in 0..5 {
                draws[first + k] = [6 * (k + 1) as u32, 0, k as u32, 10 + i as u32, i as u32];
            }
            let test = cull.deferred(0, i as u32, 5, 90, *bounds).unwrap();
            cull.place(test, 0, first as u32, 2);
            cull.place(test, 1, first as u32 + 2, 3);
        }
        let mut expected = draws.clone();
        for (i, seen) in visible.into_iter().enumerate() {
            for draw in &mut expected[1 + i * 5..1 + (i + 1) * 5] {
                draw[1] = u32::from(seen);
            }
        }
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Uniform depth with optional one-pixel opening"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            if let Some((x, y)) = hole {
                pass.set_pipeline(&hole_pipeline);
                pass.set_scissor_rect(x, y, 1, 1);
                pass.draw(0..3, 0..1);
            }
        }
        let mut uploads = super::super::upload::Uploads::new(&device);
        cull.upload(&device, &mut uploads, &mut encoder, &draws, &origins, &globals);
        cull.bind_depth(&device, &depth);
        cull.test_pass(&mut encoder, None);
        let result_bytes = bounds.len() as u64 * 4;
        let draw_bytes = commands as u64 * WORDS;
        let read = buffer(&device, "Compute occlusion results", result_bytes + draw_bytes, READBACK_USAGE);
        encoder.copy_buffer_to_buffer(&cull.results, 0, &read, 0, result_bytes);
        encoder.copy_buffer_to_buffer(&cull.phase2, 0, &read, result_bytes, draw_bytes);
        uploads.finish(&encoder);
        queue.submit([encoder.finish()]);
        read.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let data = read.slice(..).get_mapped_range().unwrap();
        let results: Vec<u32> = bytemuck::pod_collect_to_vec(&data[..result_bytes as usize]);
        for (i, seen) in visible.into_iter().enumerate() {
            assert_eq!(results[i] == cull.stamp, seen, "depth {clear}, hole {hole:?}, box {i}");
        }
        let got: Vec<[u32; 5]> = bytemuck::pod_collect_to_vec(&data[result_bytes as usize..]);
        assert_eq!(got, expected, "complete draw commands: depth {clear}, hole {hole:?}");
    }
}
