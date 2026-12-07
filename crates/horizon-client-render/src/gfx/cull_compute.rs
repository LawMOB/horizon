//! Optional conservative compute replacement for Metal's raster occlusion test.
//! Depth minima are shared by all boxes; partial tile edges still inspect the
//! actual pixels, preserving the screen-rectangle test's rejection strength.
use std::num::NonZeroU64;

use crate::gfx::pack_timing::PassTiming;

const TILE: u32 = 8;
const ROW: u32 = 32_768;

/// Existing culler resources: their layouts and readback contracts do not change.
pub(super) struct Inputs<'a> {
    pub depth: &'a wgpu::TextureView,
    pub tests: &'a wgpu::Buffer,
    pub results: &'a wgpu::Buffer,
    pub phase2: &'a wgpu::Buffer,
    pub origins: &'a wgpu::Buffer,
    pub globals: &'a wgpu::Buffer,
    pub params: &'a wgpu::Buffer,
}

struct Group {
    tests: wgpu::Buffer,
    results: wgpu::Buffer,
    phase2: wgpu::Buffer,
    origins: wgpu::Buffer,
    globals: wgpu::Buffer,
    params: wgpu::Buffer,
    group: wgpu::BindGroup,
}

struct Depth {
    view: wgpu::TextureView,
    size: [u32; 2],
    tiles: [u32; 2],
    _minimum: wgpu::Buffer,
    group: wgpu::BindGroup,
}

pub(super) struct ComputeCull {
    layout: wgpu::BindGroupLayout,
    depth_layout: wgpu::BindGroupLayout,
    reduce: wgpu::ComputePipeline,
    test: wgpu::ComputePipeline,
    group: Option<Group>,
    depth: Option<Depth>,
}

impl ComputeCull {
    /// Refused pipelines leave the existing raster path available to the caller.
    pub(super) fn new(device: &wgpu::Device) -> Option<Self> {
        let limits = device.limits();
        if limits.max_storage_buffers_per_shader_stage < 5
            || limits.max_compute_invocations_per_workgroup < 64
            || limits.max_compute_workgroup_size_x < 64
            || limits.max_compute_workgroup_size_y < 8
            || limits.max_compute_workgroups_per_dimension < ROW
        {
            return None;
        }
        let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let internal = device.push_error_scope(wgpu::ErrorFilter::Internal);
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty,
            count: None,
        };
        let storage = |read_only| wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let uniform = wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Compute section culling"),
            entries: &[
                entry(0, storage(true)),
                entry(1, storage(false)),
                entry(2, storage(false)),
                entry(3, storage(true)),
                entry(4, uniform),
                entry(5, uniform),
            ],
        });
        let depth_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Compute section depth tiles"),
            entries: &[
                entry(
                    0,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(1, storage(false)),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Compute section culling"),
            bind_group_layouts: &[Some(&layout), Some(&depth_layout)],
            ..Default::default()
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Compute section culling"),
            source: wgpu::ShaderSource::Wgsl(include_str!("cull_compute.wgsl").into()),
        });
        let pipeline = |name| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(name),
                layout: Some(&pipeline_layout),
                module: &module,
                entry_point: Some(name),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let reduce = pipeline("reduce_depth");
        let test = pipeline("test_boxes");
        let error = pollster::block_on(internal.pop())
            .or(pollster::block_on(validation.pop()));
        if let Some(error) = error {
            log::warn!("Horizon renderer: compute occlusion unavailable ({error}); keeping raster test");
            return None;
        }
        Some(Self {
            layout,
            depth_layout,
            reduce,
            test,
            group: None,
            depth: None,
        })
    }

    /// Rebind only when a source buffer or the depth target was replaced.
    pub(super) fn prepare(&mut self, device: &wgpu::Device, input: Inputs<'_>) {
        let same = self.group.as_ref().is_some_and(|g| {
            g.tests == *input.tests
                && g.results == *input.results
                && g.phase2 == *input.phase2
                && g.origins == *input.origins
                && g.globals == *input.globals
                && g.params == *input.params
        });
        if !same {
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Compute section culling"),
                layout: &self.layout,
                entries: &[
                    whole(0, input.tests),
                    whole(1, input.results),
                    whole(2, input.phase2),
                    whole(3, input.origins),
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: input.globals,
                            offset: 0,
                            size: NonZeroU64::new(64),
                        }),
                    },
                    whole(5, input.params),
                ],
            });
            self.group = Some(Group {
                tests: input.tests.clone(),
                results: input.results.clone(),
                phase2: input.phase2.clone(),
                origins: input.origins.clone(),
                globals: input.globals.clone(),
                params: input.params.clone(),
                group,
            });
        }
        let texture = input.depth.texture();
        let size = [texture.width(), texture.height()];
        let same = self
            .depth
            .as_ref()
            .is_some_and(|d| d.view == *input.depth && d.size == size);
        if !same {
            let tiles = size.map(|n| n.div_ceil(TILE));
            let minimum = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Occlusion depth tile minima"),
                size: u64::from(tiles[0]) * u64::from(tiles[1]) * 4,
                usage: wgpu::BufferUsages::STORAGE,
                mapped_at_creation: false,
            });
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Compute section depth tiles"),
                layout: &self.depth_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(input.depth),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: minimum.as_entire_binding(),
                    },
                ],
            });
            self.depth = Some(Depth {
                view: input.depth.clone(),
                size,
                tiles,
                _minimum: minimum,
                group,
            });
        }
    }

    pub(super) fn run(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        mut timing: Option<&mut PassTiming>,
        count: u32,
    ) {
        let (Some(group), Some(depth)) = (&self.group, &self.depth) else {
            return;
        };
        if count == 0 {
            return;
        }
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("Occlusion depth tiles"),
                timestamp_writes: timing
                    .as_deref_mut()
                    .and_then(|t| t.compute_writes("Occlusion depth tiles")),
            });
            pass.set_pipeline(&self.reduce);
            pass.set_bind_group(0, &group.group, &[]);
            pass.set_bind_group(1, &depth.group, &[]);
            // Each workgroup cooperatively reduces one complete depth tile.
            pass.dispatch_workgroups(depth.tiles[0], depth.tiles[1], 1);
        }
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("Occlusion test"),
                timestamp_writes: timing.and_then(|t| t.compute_writes("Occlusion test")),
            });
            pass.set_pipeline(&self.test);
            pass.set_bind_group(0, &group.group, &[]);
            pass.set_bind_group(1, &depth.group, &[]);
            let groups = count.div_ceil(64);
            pass.dispatch_workgroups(groups.min(ROW), groups.div_ceil(ROW), 1);
        }
    }
}

fn whole(binding: u32, buffer: &wgpu::Buffer) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry {
        binding,
        resource: buffer.as_entire_binding(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn compute_occlusion_shader_validates_and_translates_to_metal() {
        let source = include_str!("cull_compute.wgsl");
        let module = naga::front::wgsl::parse_str(source).unwrap();
        let info = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all() - naga::valid::Capabilities::EARLY_DEPTH_TEST,
        )
        .validate(&module)
        .unwrap();
        for entry in ["reduce_depth", "test_boxes"] {
            let (_, translated) = naga::back::msl::write_string(
                &module,
                &info,
                &naga::back::msl::Options {
                    fake_missing_bindings: true,
                    ..Default::default()
                },
                &naga::back::msl::PipelineOptions {
                    entry_point: Some((naga::ShaderStage::Compute, entry.to_owned())),
                    ..Default::default()
                },
            )
            .unwrap_or_else(|e| panic!("{entry}: {e}"));
            for name in translated.entry_point_names {
                name.unwrap_or_else(|e| panic!("{entry}: {e:?}"));
            }
        }
    }
}
