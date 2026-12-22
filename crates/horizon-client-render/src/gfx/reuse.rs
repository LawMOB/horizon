//! Pipelines kept between the renderers built on one device. The start builds
//! three (the boot screen's, the title artwork's, the world's) and a resource
//! reload or a graphics option builds another; each compiled every shader
//! module and pipeline again, though most come out identical (the boot and
//! title renderers' entirely, the world's entity pipelines). On a driver that
//! compiles slowly (a cold shader cache, llvmpipe, a weak CPU) that was seconds
//! of the main thread before the title showed.
//!
//! An object is kept under its descriptor's `Debug` text: wgpu prints the
//! labels, sources, constants, formats and states, and the handles a descriptor
//! names (shader modules, layouts) by their ids, so a descriptor that names a
//! kept handle matches only the same handle. Kept objects stay alive, so their
//! ids are never reused while they are keys.
use std::{
    collections::HashMap,
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

/// CPU-side elapsed time for cache calls in one renderer build. Device calls
/// outside `On` and any deferred driver/GPU work are not measured here.
#[derive(Default)]
struct Measurements {
    hits: u64,
    misses: u64,
    create_time: Duration,
    request_time: Duration,
    // Variants (HDR, MSAA) of the same render pipeline share a label.
    pipeline_misses: HashMap<String, (u64, Duration)>,
}

struct KeptState<T> {
    objects: HashMap<String, (T, u32)>,
    measurements: HashMap<u32, Measurements>,
}

/// One map of kept objects with the generation each was last asked for in.
struct Kept<T> {
    state: Mutex<KeptState<T>>,
}
impl<T> Default for Kept<T> {
    fn default() -> Self {
        Self {
            state: Mutex::new(KeptState {
                objects: HashMap::new(),
                measurements: HashMap::new(),
            }),
        }
    }
}
impl<T: Clone> Kept<T> {
    fn begin(&self, generation: u32) {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .measurements
            .insert(generation, Measurements::default());
    }
    /// The object kept under `key`, else `make`'s, kept. The lock is not
    /// held while `make` compiles. `started` includes descriptor formatting.
    fn get(&self, key: String, generation: u32, started: Instant, make: impl FnOnce() -> T) -> T {
        self.get_named(key, generation, started, None, make)
    }
    fn get_named(
        &self,
        key: String,
        generation: u32,
        started: Instant,
        label: Option<&str>,
        make: impl FnOnce() -> T,
    ) -> T {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((object, used)) = state.objects.get_mut(&key) {
            *used = generation;
            let object = object.clone();
            if let Some(measurements) = state.measurements.get_mut(&generation) {
                measurements.hits += 1;
                measurements.request_time += started.elapsed();
            }
            return object;
        }
        drop(state);
        let create_started = Instant::now();
        let object = make();
        let create_time = create_started.elapsed();
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.objects.insert(key, (object.clone(), generation));
        if let Some(measurements) = state.measurements.get_mut(&generation) {
            measurements.misses += 1;
            measurements.create_time += create_time;
            measurements.request_time += started.elapsed();
            if let Some(label) = label {
                let (count, elapsed) = measurements.pipeline_misses.entry(label.into()).or_default();
                *count += 1;
                *elapsed += create_time;
            }
        }
        object
    }
    fn keep_only(&self, generation: u32) -> (Measurements, usize) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.objects.retain(|_, (_, used)| *used == generation);
        let measurements = state.measurements.remove(&generation).unwrap_or_default();
        (measurements, state.objects.len())
    }
    fn len(&self) -> usize {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .objects
            .len()
    }
}

/// The shader modules, layouts and pipelines of the device's renderers.
#[derive(Default)]
pub struct Reuse {
    generation: std::sync::atomic::AtomicU32,
    shaders: Kept<wgpu::ShaderModule>,
    bind_group_layouts: Kept<wgpu::BindGroupLayout>,
    pipeline_layouts: Kept<wgpu::PipelineLayout>,
    render: Kept<wgpu::RenderPipeline>,
}

impl Reuse {
    /// A renderer starts building: what it asks for is kept, the rest is let
    /// go by [`Reuse::finish`].
    pub fn begin(&self) -> u32 {
        let generation = self
            .generation
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            .wrapping_add(1);
        self.shaders.begin(generation);
        self.bind_group_layouts.begin(generation);
        self.pipeline_layouts.begin(generation);
        self.render.begin(generation);
        generation
    }
    /// The renderer of `generation` is built: objects only older renderers
    /// used are dropped here (the renderers still alive hold their own).
    /// Report hits, misses and CPU-side elapsed time per cached object kind.
    /// Request time includes descriptor formatting, lookups and synchronous creation;
    /// creation time covers only the synchronous device call on a miss.
    pub fn finish(&self, generation: u32) {
        for (kind, (measurements, kept)) in [
            ("shader_modules", self.shaders.keep_only(generation)),
            (
                "bind_group_layouts",
                self.bind_group_layouts.keep_only(generation),
            ),
            ("pipeline_layouts", self.pipeline_layouts.keep_only(generation)),
            ("render_pipelines", self.render.keep_only(generation)),
        ] {
            log::info!(
                "Horizon renderer: reuse generation={generation} {kind} hits={} misses={} kept={kept} create_wall_ms={:.3} request_wall_ms={:.3} (cached calls only)",
                measurements.hits,
                measurements.misses,
                measurements.create_time.as_secs_f64() * 1000.0,
                measurements.request_time.as_secs_f64() * 1000.0,
            );
            let mut costly: Vec<_> = measurements.pipeline_misses.into_iter().collect();
            costly.sort_unstable_by_key(|(_, (_, time))| std::cmp::Reverse(*time));
            for (label, (misses, time)) in costly.into_iter().take(5) {
                log::info!(
                    "Horizon renderer: pipeline_cost generation={generation} label={label:?} misses={misses} create_wall_ms={:.3}",
                    time.as_secs_f64() * 1000.0,
                );
            }
        }
    }
    /// How many objects are kept.
    pub fn len(&self) -> usize {
        self.shaders.len()
            + self.bind_group_layouts.len()
            + self.pipeline_layouts.len()
            + self.render.len()
    }
    fn current(&self) -> u32 {
        self.generation.load(std::sync::atomic::Ordering::Relaxed)
    }
    /// `device`'s `create_*` calls through this cache.
    pub fn on<'a>(&'a self, device: &'a wgpu::Device) -> On<'a> {
        On {
            reuse: self,
            device,
            generation: self.current(),
        }
    }
}

/// A device whose shader modules, layouts and render pipelines come from a
/// [`Reuse`] when one with the same descriptor is kept.
pub struct On<'a> {
    reuse: &'a Reuse,
    device: &'a wgpu::Device,
    generation: u32,
}
impl On<'_> {
    pub fn create_shader_module(
        &self,
        descriptor: wgpu::ShaderModuleDescriptor<'_>,
    ) -> wgpu::ShaderModule {
        let started = Instant::now();
        let key = format!("{descriptor:?}");
        self.reuse.shaders.get(key, self.generation, started, || {
            self.device.create_shader_module(descriptor)
        })
    }
    pub fn create_bind_group_layout(
        &self,
        descriptor: &wgpu::BindGroupLayoutDescriptor<'_>,
    ) -> wgpu::BindGroupLayout {
        let started = Instant::now();
        let key = format!("{descriptor:?}");
        self.reuse
            .bind_group_layouts
            .get(key, self.generation, started, || {
                self.device.create_bind_group_layout(descriptor)
            })
    }
    pub fn create_pipeline_layout(
        &self,
        descriptor: &wgpu::PipelineLayoutDescriptor<'_>,
    ) -> wgpu::PipelineLayout {
        let started = Instant::now();
        let key = format!("{descriptor:?}");
        self.reuse
            .pipeline_layouts
            .get(key, self.generation, started, || {
                self.device.create_pipeline_layout(descriptor)
            })
    }
    pub fn create_render_pipeline(
        &self,
        descriptor: &wgpu::RenderPipelineDescriptor<'_>,
    ) -> wgpu::RenderPipeline {
        let started = Instant::now();
        let key = format!("{descriptor:?}");
        self.reuse.render.get_named(
            key,
            self.generation,
            started,
            descriptor.label,
            || self.device.create_render_pipeline(descriptor),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::Kept;
    use std::time::{Duration, Instant};

    /// A key asked for again gets the kept object without making one; what
    /// the latest generation did not ask for is let go when it finishes.
    #[test]
    fn kept_objects_are_shared_until_a_build_stops_asking() {
        let kept = Kept::<u32>::default();
        let made = std::cell::Cell::new(0);
        let make = |value| {
            made.set(made.get() + 1);
            value
        };
        assert_eq!(kept.get("a".into(), 1, Instant::now(), || make(10)), 10);
        assert_eq!(kept.get("b".into(), 1, Instant::now(), || make(20)), 20);
        kept.keep_only(1);
        assert_eq!(kept.len(), 2);
        // The next build asks for "a" only.
        assert_eq!(kept.get("a".into(), 2, Instant::now(), || make(11)), 10);
        kept.keep_only(2);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept.get("b".into(), 3, Instant::now(), || make(21)), 21);
        assert_eq!(made.get(), 3);
    }

    #[test]
    fn measurements_cover_only_their_renderer_build() {
        let kept = Kept::<u32>::default();
        kept.begin(1);
        kept.get("a".into(), 1, Instant::now(), || 10);
        kept.get("a".into(), 1, Instant::now(), || panic!("cache miss"));
        let (first, retained) = kept.keep_only(1);
        assert_eq!((first.hits, first.misses, retained), (1, 1, 1));
        assert!(first.request_time >= first.create_time);

        kept.begin(2);
        kept.get("a".into(), 2, Instant::now(), || panic!("cache miss"));
        let (second, retained) = kept.keep_only(2);
        assert_eq!((second.hits, second.misses, retained), (1, 0, 1));
        assert_eq!(second.create_time, Duration::ZERO);
        kept.get("a".into(), 2, Instant::now(), || panic!("cache miss"));
        let (reported, _) = kept.keep_only(2);
        assert_eq!((reported.hits, reported.misses), (0, 0));
        assert_eq!(reported.request_time, Duration::ZERO);
    }
}
