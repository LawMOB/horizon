//! Applying the output a renderer resolves (`output::resolve_output`). Each observation of the
//! settings, the destination's capabilities and the display resolves one candidate. One that
//! changes only values (the luminance, the UI brightness, what the display reports) updates
//! them in place. Another encoding or frame is built and the swapchain configured for it before
//! the snapshot says so. One that fails is never published as active, and is not tried again
//! until the request, the capabilities or the surface change. Auto keeps HDR on through a
//! moment's loss of the display's report ([`auto_grace`]).
use super::{DisplayReading, DisplayWatch, Renderer, hdr, output};
use crate::graphics::HdrMode;
use output::{EffectiveOutput, FrameRequest, OutputCapabilities};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::{Duration, Instant};

/// What an output's resources are made for: the encoding presented and the frame.
type Key = (Option<hdr::Output>, output::FrameConfiguration);
fn key(output: &EffectiveOutput) -> Key {
    (output.encoding, output.frame)
}

/// An output whose resources or swapchain configuration failed, with the capabilities it
/// failed on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Rejected {
    key: Key,
    caps: OutputCapabilities,
}

/// What applying an output changes in a renderer.
trait Present {
    /// Builds what `output` presents and configures the swapchain for it, then swaps the new
    /// resources in. On an error the resources stay as they were, and the swapchain may be
    /// configured for neither output.
    fn present(&mut self, output: &EffectiveOutput) -> std::result::Result<(), String>;
    /// Presents SDR whatever happens: a swapchain that doesn't configure now is configured
    /// again before the next frame (`surface_unconfigured`).
    fn present_sdr(&mut self);
}

/// The snapshot to publish for `candidate` after `applied`, on `caps`. The same resources
/// take the candidate's values as they are. Other ones are presented first and published only
/// once that worked. On a failure the output applied stays where it presents again, else
/// SDR, and the failed one is kept in `rejected` until the candidate's resources or the
/// capabilities change.
fn commit(
    target: &mut impl Present,
    applied: &EffectiveOutput,
    candidate: EffectiveOutput,
    caps: OutputCapabilities,
    rejected: &mut Option<Rejected>,
) -> EffectiveOutput {
    let wanted = key(&candidate);
    if rejected.is_some_and(|r| r.key != wanted || r.caps != caps) {
        *rejected = None;
    }
    if wanted == key(applied) {
        return candidate;
    }
    let kept = EffectiveOutput {
        encoding: applied.encoding,
        ..candidate
    };
    if rejected.is_some() {
        return kept;
    }
    let Err(e) = target.present(&candidate) else {
        return candidate;
    };
    log::warn!(
        "Horizon renderer: {} could not be presented ({e}); keeping {}",
        name(candidate.encoding),
        name(applied.encoding)
    );
    *rejected = Some(Rejected { key: wanted, caps });
    if target.present(&kept).is_ok() {
        return kept;
    }
    log::warn!(
        "Horizon renderer: {} no longer presents; SDR",
        name(kept.encoding)
    );
    target.present_sdr();
    EffectiveOutput {
        encoding: None,
        ..candidate
    }
}

fn name(encoding: Option<hdr::Output>) -> &'static str {
    encoding.map_or("SDR", hdr::Output::name)
}

/// The swapchain's configuration for `encoding`: `config` (what every pipeline draws in), or
/// HDR10 or scRGB, which HDR output's last pass draws, or frame generation's present thread
/// copies to where the surface takes copies.
pub(super) fn surface_config(
    config: &wgpu::SurfaceConfiguration,
    encoding: Option<hdr::Output>,
) -> wgpu::SurfaceConfiguration {
    let mut config = config.clone();
    if let Some(output) = encoding {
        config.format = output.format();
        config.view_formats = vec![output.format()];
        config.color_space = output.color_space();
        config.usage =
            wgpu::TextureUsages::RENDER_ATTACHMENT | config.usage & wgpu::TextureUsages::COPY_DST;
    }
    config
}

/// Frames the swapchain may hold ahead of the display (its images, less one). Fifo shows
/// every frame in order, so each extra image is a frame of input lag: it keeps 2. Mailbox
/// and Immediate always show the newest frame, so extra images cost only memory. They are
/// needed where the compositor scans the game's frames out directly (fullscreen on GNOME
/// Wayland): it hands images back only at the display's refresh, so with 2 frames ahead the
/// game drew one frame per refresh even with VSync off, with 3 two, with 6 up to five.
pub(super) fn frame_latency(mode: wgpu::PresentMode) -> u32 {
    match mode {
        wgpu::PresentMode::Mailbox | wgpu::PresentMode::Immediate => 6,
        _ => 2,
    }
}

/// Metal allows one or two frames ahead. Mode 3 adds one application target,
/// never a fourth CAMetalLayer drawable. Read the choice once per renderer.
#[cfg(any(target_os = "ios", test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum IosFifo {
    Adaptive,
    Short,
    Direct,
    Staged,
}

#[cfg(any(target_os = "ios", test))]
impl IosFifo {
    fn choose(name: &str, requested: Option<&str>) -> Self {
        if name != "Apple A13" && !name.starts_with("Apple A13 ") {
            return Self::Adaptive;
        }
        match requested {
            Some("1") => Self::Short,
            Some("2") => Self::Direct,
            _ => Self::Staged,
        }
    }

    #[cfg(target_os = "ios")]
    pub(super) fn new(name: &str) -> Self {
        let setting = std::env::var("HORIZON_IOS_FIFO").ok();
        let mode = Self::choose(name, setting.as_deref().or(option_env!("HORIZON_IOS_FIFO")));
        log::info!("Horizon iOS FIFO policy: {mode:?} ({name})");
        mode
    }
}

/// One reusable surface-sized texture. Submissions share the same ordered
/// queue: the previous copy is always ahead of the next write to this target.
#[cfg(target_os = "ios")]
#[derive(Default)]
pub(super) struct FifoStage {
    // The view owns its texture. Replacing the target drops both together.
    image: Option<wgpu::TextureView>,
    unavailable: bool,
    pub(super) recovery: StagedRecovery,
}

#[cfg(target_os = "ios")]
impl FifoStage {
    pub(super) fn reset_recovery(&mut self) {
        self.recovery = StagedRecovery::default();
    }

    pub(super) fn disable(&mut self) {
        self.reset_recovery();
        self.image = None;
        self.unavailable = true;
    }

    pub(super) fn target(
        &mut self,
        device: &wgpu::Device,
        config: &wgpu::SurfaceConfiguration,
    ) -> Option<wgpu::Texture> {
        if self.unavailable {
            return None;
        }
        let size = wgpu::Extent3d {
            width: config.width,
            height: config.height,
            depth_or_array_layers: 1,
        };
        if self.image.as_ref().is_none_or(|v| {
            let t = v.texture();
            t.size() != size || t.format() != config.format
        }) {
            self.image = None;
            self.image = super::frame_targets::made(device, super::frame_targets::Kind::Fifo, || {
                let texture = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("Horizon iOS FIFO staging"),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: config.format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &config.view_formats,
                });
                texture.create_view(&wgpu::TextureViewDescriptor {
                    format: Some(config.format.remove_srgb_suffix()),
                    ..Default::default()
                })
            });
            self.unavailable = self.image.is_none();
        }
        self.image.as_ref().map(|view| view.texture().clone())
    }

    pub(super) fn view_for(&self, target: &wgpu::Texture) -> Option<wgpu::TextureView> {
        // A readback stand-in can have the same size and format as the stage.
        self.image.as_ref().filter(|v| v.texture() == target).cloned()
    }
}

#[cfg(any(target_os = "ios", test))]
#[derive(Default)]
pub(super) struct IosPacing {
    previous: Option<Instant>,
    steady: u8,
    misses: u64,
    backed_off: bool,
}

#[cfg(any(target_os = "ios", test))]
impl IosPacing {
    fn observe(
        &mut self,
        mode: IosFifo,
        acquired: Instant,
        preset: u32,
        refresh_millihertz: Option<u32>,
        playing: bool,
        current: u32,
    ) -> u32 {
        // Staging never changes the CAMetalLayer depth. Explicit mode 1 is a
        // short-queue experiment; a refusal or repeated misses ends the trial.
        if mode == IosFifo::Short {
            if !self.backed_off && playing && current == 1 {
                if let Some(previous) = self.previous.replace(acquired) {
                    let gap = acquired.saturating_duration_since(previous);
                    self.misses = (self.misses << 1) | u64::from(gap >= Duration::from_millis(24));
                    self.backed_off = self.misses.count_ones() >= 4;
                }
            } else {
                self.pause();
            }
            return if self.backed_off || (!playing && current != 1) { 2 } else { 1 };
        }
        if mode != IosFifo::Adaptive
            || preset != 120
            || refresh_millihertz.is_some_and(|rate| !(59_000..=61_000).contains(&rate))
        {
            *self = Self::default();
            return 2;
        }
        if self.backed_off {
            return 2;
        }
        if !playing || refresh_millihertz.is_none() {
            self.pause();
            return current;
        }
        let Some(previous) = self.previous.replace(acquired) else {
            return current;
        };
        let elapsed = acquired.saturating_duration_since(previous);
        if current == 1 {
            self.misses = (self.misses << 1) | u64::from(elapsed >= Duration::from_millis(24));
            if self.misses.count_ones() >= 4 {
                self.backed_off = true;
                return 2;
            }
        } else if (Duration::from_millis(12)..=Duration::from_millis(21)).contains(&elapsed) {
            self.steady += 1;
            if self.steady == 90 {
                self.pause();
                return 1;
            }
        } else {
            self.steady = 0;
        }
        current
    }

    pub(super) fn pause(&mut self) {
        self.previous = None;
        self.steady = 0;
        self.misses = 0;
    }
}

/// A short trial of the existing early-acquire path after an alternating
/// series of late Metal drawables. The layer keeps the same queue depth.
#[cfg(any(target_os = "ios", test))]
#[derive(Default)]
pub(super) struct StagedRecovery {
    previous: Option<Instant>,
    recent: u8,
    remaining: u8,
    cooldown: u8,
}

#[cfg(any(target_os = "ios", test))]
impl StagedRecovery {
    #[cfg(target_os = "ios")]
    pub(super) fn enabled() -> bool {
        let value = std::env::var("HORIZON_IOS_FIFO_RECOVERY").ok();
        value.as_deref().or(option_env!("HORIZON_IOS_FIFO_RECOVERY")) != Some("0")
    }

    pub(super) fn direct(&self) -> bool {
        self.remaining != 0
    }

    fn presented(&mut self, now: Instant, drawable: Option<Duration>, held: Duration) {
        let Some(previous) = self.previous.replace(now) else {
            return;
        };
        let gap = now.saturating_duration_since(previous);
        if self.direct() {
            // Direct holds the drawable while encoding. Bail out on the first
            // missed refresh or if CPU work consumes most of the next slot.
            self.remaining -= 1;
            if gap >= Duration::from_millis(24) || held >= Duration::from_millis(12) {
                self.remaining = 0;
            }
            if !self.direct() {
                self.cooldown = 120;
            }
            return;
        }
        if self.cooldown > 0 {
            self.cooldown -= 1;
            return;
        }
        // Count only delays inside nextDrawable, not a stalled tick, an
        // application interruption or a slow copy. Misses can alternate.
        if gap >= Duration::from_millis(80) {
            self.recent = 0;
            return;
        }
        let delayed = gap >= Duration::from_millis(30)
            && drawable.is_some_and(|d| d >= Duration::from_millis(26) && d >= gap * 4 / 5);
        self.recent = ((self.recent << 1) | u8::from(delayed)) & 0b111;
        if self.recent.count_ones() >= 2 {
            self.recent = 0;
            self.remaining = 8;
        }
    }
}

// Only store CPU timestamps on complete Staged frames. A GPU reading
// received here may belong to a much earlier submission.
#[cfg(any(target_os = "ios", test))]
#[derive(Debug)]
struct StagedGap {
    frame: u32,
    end: Instant,
    gap: Duration,
    to_submit: Duration,
    to_acquire: Duration,
    wait: Duration,
    next_drawable: Option<Duration>,
    copy: Duration,
    present: Duration,
}

#[cfg(any(target_os = "ios", test))]
const GAP_LIMIT: usize = 64;

/// Successful FIFO presents, including frames with no touch input. GPU samples
/// arrive in delayed batches, so they have their own denominator.
#[cfg(any(target_os = "ios", test))]
#[derive(Default)]
pub(super) struct FifoCapture {
    pub(super) wait: Duration,
    measured: u32,
    long_drawable: u32,
    max_drawable: Duration,
    max_other: Duration,
    recovery_frames: u32,
    recovery_long_gaps: u32,
    max_recovery_gap: Duration,
    pub(super) staged: u32,
    pub(super) staged_times: Option<(Instant, Instant)>,
    started: Option<Instant>,
    slow_staged: Vec<StagedGap>,
    dropped_gaps: u32,
    previous: Option<Instant>,
    sdr: u32,
    hdr: u32,
    max_wait: Duration,
    long_wait: u32,
    max_held: Duration,
    gaps: u32,
    long_gaps: u32,
    max_gap: Duration,
    gpu_samples: u32,
    gpu_late: u32,
}

#[cfg(any(target_os = "ios", test))]
impl FifoCapture {
    fn begin() -> Self {
        Self {
            started: Some(Instant::now()),
            slow_staged: Vec::with_capacity(GAP_LIMIT),
            ..Self::default()
        }
    }

    fn record_gap(
        &mut self,
        previous: Instant,
        now: Instant,
        held: Duration,
        gap: Duration,
        next_drawable: Option<Duration>,
    ) {
        let Some((submitted, copied)) = self.staged_times else {
            return;
        };
        let to_submit = submitted.saturating_duration_since(previous);
        if self.slow_staged.len() == GAP_LIMIT {
            self.dropped_gaps += 1;
            return;
        }
        self.slow_staged.push(StagedGap {
            frame: self.sdr + self.hdr,
            end: now,
            gap,
            to_submit,
            to_acquire: gap.saturating_sub(to_submit + self.wait + held),
            wait: self.wait,
            next_drawable,
            copy: held.saturating_sub(now.saturating_duration_since(copied)),
            present: now.saturating_duration_since(copied),
        });
    }

    fn presented(
        &mut self,
        now: Instant,
        held: Duration,
        hdr: bool,
        gpu_ms: &[f32],
        next_drawable: Option<Duration>,
        recovering: bool,
    ) {
        if let Some(elapsed) = next_drawable {
            self.measured += 1;
            self.long_drawable += u32::from(elapsed >= Duration::from_millis(28));
            self.max_drawable = self.max_drawable.max(elapsed);
            self.max_other = self.max_other.max(self.wait.saturating_sub(elapsed));
        }
        self.recovery_frames += u32::from(recovering);
        if hdr {
            self.hdr += 1;
        } else {
            self.sdr += 1;
        }
        self.max_wait = self.max_wait.max(self.wait);
        self.long_wait += u32::from(self.wait >= Duration::from_millis(28));
        self.max_held = self.max_held.max(held);
        if let Some(previous) = self.previous.replace(now) {
            let gap = now.saturating_duration_since(previous);
            self.gaps += 1;
            if recovering {
                self.max_recovery_gap = self.max_recovery_gap.max(gap);
                self.recovery_long_gaps += u32::from(gap >= Duration::from_millis(30));
            }
            if gap >= Duration::from_millis(30) {
                self.long_gaps += 1;
                self.record_gap(previous, now, held, gap, next_drawable);
            }
            self.max_gap = self.max_gap.max(gap);
        }
        self.staged_times = None;
        for &ms in gpu_ms {
            if ms.is_finite() && ms > 0.0 {
                self.gpu_samples += 1;
                self.gpu_late += u32::from(ms > 1000.0 / 60.0);
            }
        }
    }
}

#[cfg(target_os = "ios")]
#[derive(Default)]
pub(super) struct TouchTimings {
    count: u32,
    submit: Duration,
    present: Duration,
    worst: Duration,
    late: u32,
    drawable: Duration,
    longest_drawable: Duration,
}

#[cfg(target_os = "ios")]
impl Renderer {
    pub fn interrupt_ios_pacing(&mut self) {
        self.ios_pacing.pause();
        self.ios_fifo_stage.reset_recovery();
        self.ios_touch_received = None;
        self.acquired_at = None;
        if let Some(stats) = &mut self.ios_fifo_capture {
            stats.previous = None;
        }
    }

    pub fn begin_ios_fifo_capture(&mut self, requested: HdrMode) {
        self.ios_fifo_capture = Some(FifoCapture::begin());
        self.ios_touch_timings = Default::default();
        log::info!(
            "Horizon iOS output: requested={requested:?} offered={} held={} configured={} \
             pending_first_frame={} surface={}x{} scale={:.0}% upscale={:.2}x present={:?} latency={} policy={:?}",
            self.output.offered.map_or("none", hdr::Output::name),
            self.output.held,
            name(self.output.encoding),
            self.hdr_marker.is_some(),
            self.config.width,
            self.config.height,
            self.world_post.scale * 100.0,
            self.world_post.upscale,
            self.config.present_mode,
            self.config.desired_maximum_frame_latency,
            self.ios_fifo_mode,
        );
    }

    pub fn finish_ios_fifo_capture(&mut self) {
        let Some(stats) = self.ios_fifo_capture.take() else {
            return;
        };
        let ms = |duration: Duration| duration.as_secs_f64() * 1000.0;
        log::info!(
            "Horizon iOS FIFO: presented_sdr={} presented_hdr={} staged={} acquire_ge_28ms={} \
             acquire_max={:.2}ms acquire_to_present_max={:.2}ms intervals={} \
             present_gap_ge_30ms={} present_gap_max={:.2}ms gpu_samples={} gpu_over_16ms67={}",
            stats.sdr,
            stats.hdr,
            stats.staged,
            stats.long_wait,
            ms(stats.max_wait),
            ms(stats.max_held),
            stats.gaps,
            stats.long_gaps,
            ms(stats.max_gap),
            stats.gpu_samples,
            stats.gpu_late,
        );
        log::info!(
            "Horizon iOS Metal: measured={} next_drawable_ge_28ms={} next_drawable_max={:.3}ms \
             acquire_other_max={:.3}ms recovery={} recovery_frames={} recovery_gap_ge_30ms={} \
             recovery_gap_max={:.3}ms",
            stats.measured,
            stats.long_drawable,
            ms(stats.max_drawable),
            ms(stats.max_other),
            self.ios_recovery_enabled,
            stats.recovery_frames,
            stats.recovery_long_gaps,
            ms(stats.max_recovery_gap),
        );
        if let Some(started) = stats.started {
            for event in &stats.slow_staged {
                let metal = event.next_drawable.map_or_else(
                    || "next_drawable=na acquire_other=na".to_owned(),
                    |wait| {
                        format!(
                            "next_drawable={:.3}ms acquire_other={:.3}ms",
                            ms(wait),
                            ms(event.wait.saturating_sub(wait)),
                        )
                    },
                );
                log::info!(
                    "Horizon iOS Staged gap: frame={} t={:.3}s gap={:.3}ms prev_to_submit={:.3}ms \
                     submit_to_acquire={:.3}ms acquire={:.3}ms copy_submit={:.3}ms \
                     copy_to_present={:.3}ms {metal}",
                    event.frame,
                    event.end.saturating_duration_since(started).as_secs_f64(),
                    ms(event.gap),
                    ms(event.to_submit),
                    ms(event.to_acquire),
                    ms(event.wait),
                    ms(event.copy),
                    ms(event.present),
                );
            }
        }
        if stats.dropped_gaps != 0 {
            log::info!("Horizon iOS Staged gap: omitted={}", stats.dropped_gaps);
        }
        self.finish_ios_touch_timings();
    }

    pub(super) fn record_ios_present(&mut self, touch: Option<(Instant, Duration)>, staged: bool) {
        let Some(acquired) = self.acquired_at else {
            return;
        };
        let recovering = self.ios_fifo_stage.recovery.direct();
        let observe = self.ios_recovery_enabled && (staged || recovering);
        if touch.is_none() && self.ios_fifo_capture.is_none() && !observe {
            return;
        }
        let now = Instant::now();
        let held = now.saturating_duration_since(acquired);
        let next_drawable = self.ios_next_drawable.take();
        if let Some(stats) = &mut self.ios_fifo_capture {
            stats.presented(
                now,
                held,
                self.hdr.is_some(),
                &self.gpu_times,
                next_drawable,
                recovering,
            );
        }
        if observe {
            self.ios_fifo_stage.recovery.presented(now, next_drawable, held);
        }
        if let Some((received, submit)) = touch {
            let present = now.saturating_duration_since(received);
            let index = usize::from(self.config.desired_maximum_frame_latency != 1);
            let stats = &mut self.ios_touch_timings[index];
            stats.count += 1;
            stats.submit += submit;
            stats.present += present;
            stats.worst = stats.worst.max(present);
            stats.late += u32::from(present > Duration::from_nanos(16_666_667));
            stats.drawable += held;
            stats.longest_drawable = stats.longest_drawable.max(held);
        }
    }

    pub fn finish_ios_touch_timings(&mut self) {
        self.ios_touch_received = None;
        for (index, slot) in self.ios_touch_timings.iter_mut().enumerate() {
            let stats = std::mem::take(slot);
            if stats.count > 0 {
                let ms = |duration: Duration| duration.as_secs_f64() * 1000.0;
                log::info!(
                    "Horizon iOS touch: FIFO latency {} samples={} submit_mean={:.2}ms present_mean={:.2}ms present_max={:.2}ms over_16ms67={} acquire_to_present_mean={:.2}ms acquire_to_present_max={:.2}ms",
                    index + 1,
                    stats.count,
                    ms(stats.submit) / f64::from(stats.count),
                    ms(stats.present) / f64::from(stats.count),
                    ms(stats.worst),
                    stats.late,
                    ms(stats.drawable) / f64::from(stats.count),
                    ms(stats.longest_drawable),
                );
            }
        }
    }

    pub fn observe_ios_fifo(
        &mut self,
        acquired: Instant,
        preset: u32,
        refresh_millihertz: Option<u32>,
        playing: bool,
    ) {
        if !playing || !matches!(refresh_millihertz, Some(59_000..=61_000)) {
            self.ios_fifo_stage.reset_recovery();
        }
        let current = self.config.desired_maximum_frame_latency;
        let desired = self.ios_pacing.observe(
            self.ios_fifo_mode,
            acquired,
            preset,
            refresh_millihertz,
            playing,
            current,
        );
        if current == desired || self.config.present_mode != wgpu::PresentMode::Fifo {
            return;
        }
        let Some(surface) = &self.surface else {
            return;
        };
        let _change = crate::spans::guard("ios_fifo_change");
        self.frame_gen.stop_to_configure();
        self.queue.wait();
        let mut config = self.surface_config();
        config.desired_maximum_frame_latency = desired;
        if let Err(error) = Self::configure(
            &self.device,
            surface,
            &config,
            self.hdr.as_ref(),
            &self.device_lost,
        ) {
            self.ios_pacing.backed_off = true;
            self.config.desired_maximum_frame_latency = 2;
            log::warn!("Horizon iOS: FIFO latency {desired} refused ({error}), restoring 2");
            self.configure_surface();
            return;
        }
        self.config.desired_maximum_frame_latency = desired;
        log::info!("Horizon iOS: FIFO latency {current} -> {desired}");
    }
}

/// How long Auto keeps HDR on once the display stops reporting it. A fixed window that
/// coalesces the report's churn as a display wakes or the window moves to another one; not a
/// measured sleep/wake time.
const AUTO_OFF_DELAY: Duration = Duration::from_millis(500);

/// The display's report `update_output` resolves Auto with at `now`. While Auto presents HDR
/// and the surface still offers that encoding, a report that turns false or unknown starts
/// the timer `since`, once, and HDR stays on at the values last applied until it has held
/// for [`AUTO_OFF_DELAY`]; a positive report before then clears it. Off and On, a changed
/// offer, and entering HDR take `raw` at once.
fn auto_grace(
    now: Instant,
    mode: HdrMode,
    offered: Option<hdr::Output>,
    raw: DisplayReading,
    applied: &EffectiveOutput,
    since: &mut Option<Instant>,
) -> DisplayReading {
    let lost = mode == HdrMode::Auto
        && applied.encoding.is_some()
        && offered == applied.encoding
        && raw.hdr != Some(true);
    if !lost {
        if since.take().is_some() && raw.hdr == Some(true) {
            log::info!("Horizon renderer: the display reports HDR again; HDR stays on");
        }
    } else if since.is_none() {
        log::info!(
            "Horizon renderer: the display stopped reporting HDR; Auto keeps it on for {} ms",
            AUTO_OFF_DELAY.as_millis()
        );
        *since = Some(now);
    } else if grace_over(*since, now) {
        *since = None;
    }
    graced(*since, raw, applied)
}

fn grace_over(since: Option<Instant>, now: Instant) -> bool {
    since.is_some_and(|since| now.saturating_duration_since(since) >= AUTO_OFF_DELAY)
}

/// What the display reports as the output takes it: during Auto's grace (`since`), HDR at the
/// luminance `applied` was resolved with; `raw` otherwise.
fn graced(
    since: Option<Instant>,
    raw: DisplayReading,
    applied: &EffectiveOutput,
) -> DisplayReading {
    match since {
        Some(_) => DisplayReading {
            luminance: applied.reported,
            primaries: applied.primaries,
            hdr: Some(true),
            ..raw
        },
        None => raw,
    }
}

/// Whether the output resolves again at `now`: a due poll (`read`, with the surface's
/// `offer`; on Wayland, an event) changed `reading` or `caps`, or Auto's grace `since` is
/// over. Its end reads the display once more first, however long until the next poll, unless
/// a read since the deadline did (the last read is a `DISPLAY_POLL` before the next). With a
/// reader thread, a poll takes what it handed over instead and reads nothing; only the end of
/// the grace reads here.
fn poll_display(
    watch: Option<&mut DisplayWatch>,
    reading: &mut DisplayReading,
    caps: &mut OutputCapabilities,
    since: Option<Instant>,
    now: Instant,
    read: impl FnOnce() -> DisplayReading,
    offer: impl FnOnce() -> Option<Option<hdr::Output>>,
) -> bool {
    let over = grace_over(since, now);
    let Some(watch) = watch else {
        return over;
    };
    let mut at_once = false;
    if let (Some(since), Some(next)) = (since.filter(|_| over), &mut watch.polled)
        && *next < since + AUTO_OFF_DELAY + super::DISPLAY_POLL
    {
        *next = now;
        at_once = true;
    }
    if !at_once && let Some(reader) = &watch.reader {
        let Some((read, offered, _)) = reader.latest() else {
            return over;
        };
        watch.polled = Some(now + super::DISPLAY_POLL);
        if read != *reading {
            super::log_os_reported(read.luminance);
        }
        return observe(reading, caps, read, offered) || over;
    }
    let Some(read) = watch.poll(*reading, now, read) else {
        return over;
    };
    let offered = offer_fresh(Some(watch), offer);
    observe(reading, caps, read, offered) || over
}

/// What the surface offers now (`offer`), read on the render thread after any display read
/// there. A reading the reader thread started before this returns may hold the old offer, and
/// is dropped (`DisplayReader::read_fresh`).
fn offer_fresh(
    watch: Option<&mut DisplayWatch>,
    offer: impl FnOnce() -> Option<Option<hdr::Output>>,
) -> Option<Option<hdr::Output>> {
    let offered = offer();
    if let Some(reader) = watch.and_then(|watch| watch.reader.as_mut()) {
        reader.read_fresh(Instant::now());
    }
    offered
}

/// What a [`DisplayReader`] hands over at each read: the display's report, the surface's
/// offer and when the read started.
type Handed = (DisplayReading, Option<Option<hdr::Output>>, Instant);

/// Vulkan wants a surface's host access externally synchronized while a swapchain is made
/// for it: the reader's capability query and a configure (`Renderer::configure`) never overlap.
pub(super) static SURFACE_QUERY: Mutex<()> = Mutex::new(());

/// Reads a polled display every `DISPLAY_POLL` on a thread of its own and hands the reading
/// over: DXGI's walk and the surface's capabilities stalled the render thread 3-7 ms at each
/// poll (#18535). It holds the surface, so it ends (dropped) before the renderer lets that go.
pub(super) struct DisplayReader {
    handed: mpsc::Receiver<Handed>,
    /// Dropped to end the thread at once.
    stop: Option<mpsc::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
    /// When the last read the render thread made itself finished (`read_fresh`).
    fresh: Option<Instant>,
}

impl DisplayReader {
    /// `None` on macOS, where AppKit answers on the main thread only.
    fn start(surface: &Arc<wgpu::Surface<'static>>, adapter: &wgpu::Adapter) -> Option<Self> {
        if cfg!(target_os = "macos") {
            return None;
        }
        let (send, handed) = mpsc::channel();
        let (stop, stopped) = mpsc::channel::<()>();
        let (surface, adapter) = (Arc::clone(surface), adapter.clone());
        let thread = std::thread::Builder::new()
            .name("Display watch".into())
            .spawn(move || {
                while stopped.recv_timeout(super::DISPLAY_POLL)
                    == Err(mpsc::RecvTimeoutError::Timeout)
                {
                    let started = Instant::now();
                    let reading = DisplayReading::read(Some(&*surface), &adapter);
                    let offered = {
                        let _configure =
                            SURFACE_QUERY.lock().unwrap_or_else(PoisonError::into_inner);
                        offer(Some(&*surface), &adapter)
                    };
                    if send.send((reading, offered, started)).is_err() {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Self {
            handed,
            stop: Some(stop),
            thread: Some(thread),
            fresh: None,
        })
    }

    /// The newest reading handed over since the last call, of those that started after the
    /// last fresh read: one already running then may be handed over after it, but is older.
    fn latest(&self) -> Option<Handed> {
        let fresh = self.fresh;
        self.handed
            .try_iter()
            .filter(|(.., started)| fresh.is_none_or(|fresh| *started >= fresh))
            .last()
    }

    /// The render thread read the display itself, finishing at `finished`.
    fn read_fresh(&mut self, finished: Instant) {
        self.fresh = Some(finished);
    }
}

impl Drop for DisplayReader {
    fn drop(&mut self) {
        self.stop = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// What `surface` offers now (`None` offscreen): Vulkan's offered formats can change with
/// desktop HDR or the window's output, and a display can offer the other encoding.
fn offer(surface: Option<&wgpu::Surface>, adapter: &wgpu::Adapter) -> Option<Option<hdr::Output>> {
    Some(hdr::output(&surface?.get_capabilities(adapter)))
}

/// Takes what a due poll read into `reading` and `caps`: the display's report `now`, and what
/// the surface offers (`offer`, `None` without a surface). Whether either changed, the offer
/// alone included.
fn observe(
    reading: &mut DisplayReading,
    caps: &mut OutputCapabilities,
    now: DisplayReading,
    offer: Option<Option<hdr::Output>>,
) -> bool {
    let before = (*reading, caps.hdr);
    *reading = now;
    if let Some(offer) = offer {
        caps.hdr = offer;
    }
    before != (*reading, caps.hdr)
}

/// A renderer applying an output, with the marker its HDR output's start writes.
struct Applying<'a> {
    renderer: &'a mut Renderer,
    marker: &'a std::path::Path,
}

impl Present for Applying<'_> {
    fn present(&mut self, output: &EffectiveOutput) -> std::result::Result<(), String> {
        let r = &mut *self.renderer;
        let current = r.hdr.as_ref().map(|hdr| hdr.output);
        let switching = output.encoding.is_some_and(|e| current != Some(e));
        // If the game dies before HDR output shows a frame, its pipelines' build included, the
        // marker is still there at the next start, which then holds HDR output back on this
        // driver.
        if output.encoding.is_none() || switching {
            r.mark_hdr_start(output.encoding.is_some(), self.marker);
        }
        let built = match output.encoding {
            Some(encoding) if switching => Some(r.build_hdr(encoding, output)?),
            _ => None,
        };
        if let Some(surface) = &r.surface {
            #[cfg(target_os = "ios")]
            r.ios_fifo_stage.reset_recovery();
            r.frame_gen.stop_to_configure();
            // The submit thread may still present to the old swapchain.
            r.queue.wait();
            let hdr = built.as_ref().or(r.hdr.as_ref());
            let configured = Renderer::configure(
                &r.device,
                surface,
                &surface_config(&r.config, output.encoding),
                hdr.filter(|_| output.encoding.is_some()),
                &r.device_lost,
            );
            r.frame_gen.refused = configured.is_err();
            configured?;
            r.surface_unconfigured = false;
        }
        if output.encoding.is_none() {
            r.hdr = None;
        } else if built.is_some() {
            r.hdr = built;
        }
        Ok(())
    }

    fn present_sdr(&mut self) {
        self.renderer.present_sdr();
    }
}

/// Whether a swapchain that did not configure for HDR output's `presented` encoding goes SDR in
/// the same frame: the surface, read again, offers no HDR (the window is now on a display
/// without it). Offered the other encoding, the next frame's output moves to that one and
/// keeps HDR output's tuning (`Hdr::retargeted`). An SDR swapchain that fails tries nothing more.
fn sdr_at_once(presented: Option<hdr::Output>, offered: Option<Option<hdr::Output>>) -> bool {
    presented.is_some() && offered == Some(None)
}

/// The output published once HDR output's swapchain did not configure for `applied` and the
/// surface, read again, `offered` this. SDR at once (`sdr_at_once`): `present_sdr`, and the
/// snapshot says SDR on the same frame, so HDR output, the snapshot and the swapchain agree
/// before the next frame (which configures nothing more). Else `applied` as it was.
fn refused(
    applied: EffectiveOutput,
    offered: Option<Option<hdr::Output>>,
    present_sdr: impl FnOnce(),
) -> EffectiveOutput {
    if !sdr_at_once(applied.encoding, offered) {
        return applied;
    }
    present_sdr();
    EffectiveOutput {
        encoding: None,
        ..applied
    }
}

impl Renderer {
    fn present_sdr(&mut self) {
        self.hdr = None;
        self.drop_hdr_marker();
        if let Some(surface) = &self.surface {
            self.frame_gen.stop_to_configure();
            self.queue.wait();
            self.surface_unconfigured =
                Self::configure(&self.device, surface, &self.config, None, &self.device_lost)
                    .is_err();
        }
    }

    /// After the window surface did not configure: what it offers now, where HDR output
    /// presents an encoding the surface may no longer offer. The output resolves again at the
    /// next frame rather than at the next display poll, up to `DISPLAY_POLL` of skipped frames
    /// later (#18536); with no HDR offered, SDR is configured already.
    pub(super) fn surface_refused(&mut self) {
        let presented = self.hdr.as_ref().map(|hdr| hdr.output);
        if presented.is_none() {
            return;
        }
        let (surface, adapter) = (self.surface.as_deref(), &self.adapter);
        let offered = offer_fresh(self.display.as_mut(), || offer(surface, adapter));
        if offered.is_none_or(|offered| offered == presented) {
            return;
        }
        self.output_caps.hdr = offered.flatten();
        self.display_fresh = true;
        let applied = self.output;
        self.output = refused(applied, offered, || {
            log::info!("Horizon renderer: the window surface offers no HDR now; SDR");
            self.present_sdr();
        });
    }

    /// HDR output presenting `encoding` for `output`, made apart from the one presented: from
    /// it where there is one, keeping the player's tuning (`Hdr::retargeted`). An error is
    /// the device's, caught here rather than left for the next frame.
    fn build_hdr(
        &self,
        encoding: hdr::Output,
        output: &EffectiveOutput,
    ) -> std::result::Result<hdr::Hdr, String> {
        let validation = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let memory = self.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let mut hdr = match &self.hdr {
            Some(hdr) => hdr.retargeted(&self.device, &self.queue, encoding),
            None => {
                let mut hdr = hdr::Hdr::new(
                    &self.device,
                    &self.queue,
                    output.frame.format,
                    encoding,
                    output.frame.hud_layer,
                );
                hdr.look = self.hdr_lighting_setting;
                hdr
            }
        };
        let memory = pollster::block_on(memory.pop());
        if let Some(e) = memory.or(pollster::block_on(validation.pop())) {
            return Err(e.to_string());
        }
        // The metadata the swapchain's configuration sends.
        [hdr.paper_white, hdr.peak, hdr.black] = output.nits;
        hdr.reference_80 = self.hdr_reference_80();
        hdr.ui = output.ui_brightness;
        hdr.gamut = output.boost();
        Ok(hdr)
    }

    /// HDR output (Horizon setting) as `settings` ask for it on this renderer's frame
    /// (`output::resolve_output`): HDR10 or scRGB at paper white, the world's highlights
    /// expanded up to the peak. Off where the surface can't present it. Offscreen
    /// (`hdr::offscreen_output`) the frame is drawn the same and its HDR screenshot taken,
    /// but nothing is presented, and Auto takes its defaults: no display reports.
    pub fn update_output(
        &mut self,
        settings: &crate::graphics::Graphics,
        marker: &std::path::Path,
    ) {
        self.set_ray_tracing(settings.ray_tracing);
        let now = Instant::now();
        self.watch_hdr(settings.hdr);
        // Auto's grace ends on a fresh read, also where a settings change comes before the
        // frame's `display_changed`.
        if grace_over(self.auto_off_since, now) {
            self.read_display(now);
        }
        self.hold_hdr_back(settings);
        let reading = auto_grace(
            now,
            settings.hdr,
            self.output_caps.hdr,
            self.reading,
            &self.output,
            &mut self.auto_off_since,
        );
        let candidate = output::resolve_output(
            settings,
            self.output_caps,
            reading,
            self.output.frame,
            self.surface.is_some() || self.offscreen.is_some(),
        );
        let (applied, caps) = (self.output, self.output_caps);
        let mut rejected = self.output_rejected.take();
        let renderer = &mut Applying {
            renderer: self,
            marker,
        };
        let next = commit(renderer, &applied, candidate, caps, &mut rejected);
        self.output_rejected = rejected;
        let [paper_white, peak, black] = next.nits;
        if next.encoding != applied.encoding {
            match next.encoding {
                Some(output) => log::info!(
                    "Horizon renderer: HDR on: {} ({:?}), {paper_white}/{peak} nits",
                    output.name(),
                    output.format()
                ),
                None => log::info!("Horizon renderer: HDR off"),
            }
            self.measure_emission();
        }
        if let Some(hdr) = &mut self.hdr {
            hdr.ui = next.ui_brightness;
            hdr.gamut = next.boost();
            if (hdr.paper_white, hdr.peak, hdr.black) != (paper_white, peak, black) {
                (hdr.paper_white, hdr.peak, hdr.black) = (paper_white, peak, black);
                self.send_hdr_metadata();
            }
        }
        self.output = next;
    }

    /// Follows the selected mode even when Auto currently wants SDR. Off never asks
    /// the system about the display; selecting On or Auto starts a fresh watch.
    fn watch_hdr(&mut self, mode: crate::graphics::HdrMode) {
        if mode == crate::graphics::HdrMode::Off {
            self.display = None;
            self.display_fresh = false;
            self.reading.stop_watching();
            self.follow_reference_80();
        } else if self.display.is_none() {
            let (watch, now) =
                DisplayWatch::new(&self.window, self.surface.as_deref(), &self.adapter);
            self.display = Some(watch);
            self.start_display_reader();
            let offer = offer(self.surface.as_deref(), &self.adapter);
            self.output_caps.hdr = offer.unwrap_or(self.output_caps.hdr);
            self.reading = now;
            self.display_fresh = true;
            self.follow_reference_80();
        }
    }

    /// Whether an scRGB swapchain's reference white is 80 nits (`hdr::surface_scale`): on
    /// Wayland, for the drivers that set no luminances (`hdr::scrgb_reference_80`).
    fn hdr_reference_80(&self) -> bool {
        self.display.as_ref().is_some_and(DisplayWatch::wayland) && {
            let info = self.adapter.get_info();
            hdr::scrgb_reference_80(info.vendor, &info.driver)
        }
    }
    /// Keeps HDR output's `reference_80` right when the watch starts or stops, and sends the
    /// metadata again on its scale.
    fn follow_reference_80(&mut self) {
        let reference_80 = self.hdr_reference_80();
        if let Some(hdr) = &mut self.hdr
            && hdr.reference_80 != reference_80
        {
            hdr.reference_80 = reference_80;
            self.send_hdr_metadata();
        }
    }

    /// Whether this renderer's frame is the one a renderer made now would draw in
    /// (`requested_frame`). The game makes the renderer again when it
    /// isn't (docs/design/hdr-linear-light.md, "When it changes"), and the new one
    /// takes this one's world (`take_world`).
    pub fn frame_follows(
        &self,
        settings: &crate::graphics::Graphics,
        request: FrameRequest,
    ) -> bool {
        self.requested_frame(settings, request) == self.output.frame
    }
    /// The frame a renderer made now would draw in (`output::resolve_frame`) for `settings`
    /// and the pack's `request`, with what this renderer's destination offers and its display
    /// reports.
    pub fn requested_frame(
        &self,
        settings: &crate::graphics::Graphics,
        request: FrameRequest,
    ) -> output::FrameConfiguration {
        output::resolve_frame(
            settings,
            request,
            self.caps_for(settings),
            graced(self.auto_off_since, self.reading, &self.output),
            self.config.format,
        )
    }

    /// The swapchain's configuration: `config` (what every pipeline draws in), or
    /// HDR10 or scRGB while HDR output is on.
    pub(super) fn surface_config(&self) -> wgpu::SurfaceConfiguration {
        surface_config(&self.config, self.hdr.as_ref().map(|hdr| hdr.output))
    }

    /// After a new window surface: what it offers, and an output that failed on the old one
    /// may be tried again. The settings apply again.
    pub(super) fn surface_recreated(&mut self) {
        #[cfg(target_os = "ios")]
        self.ios_fifo_stage.reset_recovery();
        let offer = offer(self.surface.as_deref(), &self.adapter);
        self.output_caps.hdr = offer.unwrap_or(self.output_caps.hdr);
        self.display_fresh = true;
        self.output_rejected = None;
        self.start_display_reader();
    }

    /// A polled display's reads move to a thread for the window surface there is now
    /// (`DisplayReader`), replacing the one there was.
    fn start_display_reader(&mut self) {
        if let Some(watch) = &mut self.display
            && watch.polled.is_some()
        {
            watch.reader = None;
            watch.reader = self
                .surface
                .as_ref()
                .and_then(|s| DisplayReader::start(s, &self.adapter));
        }
    }

    /// Ends the display reader's thread, which holds the surface: before the surface is
    /// handed over or made again.
    pub(super) fn stop_display_reader(&mut self) {
        if let Some(watch) = &mut self.display {
            watch.reader = None;
        }
    }

    /// Whether what the system reports for the display, or what the surface offers, changed
    /// (another output, the player recalibrating the desktop, desktop HDR offering the other
    /// encoding): the settings' Auto values and the output follow it then, so apply them
    /// again. Each due poll reads the surface's capabilities as well, even when the display
    /// reports the same. So does the end of Auto's grace (`auto_grace`), with or without a
    /// poll or an event then.
    pub fn display_changed(&mut self) -> bool {
        super::flush_display_log();
        if std::mem::take(&mut self.display_fresh) {
            return true;
        }
        self.read_display(Instant::now())
    }

    /// The display read where a poll is due or Auto's grace is over (`poll_display`).
    fn read_display(&mut self, now: Instant) -> bool {
        let (surface, adapter) = (self.surface.as_deref(), &self.adapter);
        poll_display(
            self.display.as_mut(),
            &mut self.reading,
            &mut self.output_caps,
            self.auto_off_since,
            now,
            || DisplayReading::read(surface, adapter),
            || offer(surface, adapter),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphics::{Graphics, HdrMode, Reported};
    use hdr::Output::{Pq, ScRgb};
    use output::tests::{snapshot, window};

    #[test]
    fn newest_frame_modes_keep_more_images() {
        assert_eq!(frame_latency(wgpu::PresentMode::Fifo), 2);
        assert_eq!(frame_latency(wgpu::PresentMode::Mailbox), 6);
        assert_eq!(frame_latency(wgpu::PresentMode::Immediate), 6);
    }

    #[test]
    fn fifo_gaps_exclude_interruptions_and_count_gpu_batches_separately() {
        let mut stats = FifoCapture::default();
        let now = Instant::now();
        let ms = Duration::from_millis;
        stats.presented(now, ms(1), false, &[], None, false);
        stats.wait = ms(28);
        stats.presented(now + ms(30), ms(2), false, &[14.0, 18.0, f32::NAN], None, false);
        stats.previous = None;
        stats.wait = ms(4);
        stats.presented(now + ms(4000), ms(1), true, &[0.0], None, false);
        assert_eq!((stats.sdr, stats.hdr), (2, 1));
        assert_eq!((stats.gaps, stats.long_gaps, stats.max_gap), (1, 1, ms(30)));
        assert_eq!(
            (stats.long_wait, stats.max_wait, stats.max_held),
            (1, ms(28), ms(2))
        );
        assert_eq!((stats.gpu_samples, stats.gpu_late), (2, 1));
    }

    #[test]
    fn staged_gaps_keep_the_matching_submit_and_ignore_direct_and_resumed_frames() {
        let mut stats = FifoCapture::begin();
        let start = stats.started.unwrap();
        let ms = Duration::from_millis;
        stats.presented(start, ms(1), false, &[], None, false);
        stats.wait = ms(28);
        stats.staged_times = Some((start + ms(3), start + ms(34)));
        stats.presented(start + ms(35), ms(2), false, &[], Some(ms(27)), false);
        stats.presented(start + ms(73), ms(2), false, &[], Some(ms(28)), true);
        stats.previous = None;
        stats.staged_times = Some((start + ms(1000), start + ms(1031)));
        stats.presented(start + ms(1032), ms(2), false, &[], None, false);
        assert_eq!(stats.long_gaps, 2);
        assert_eq!(stats.slow_staged.len(), 1);
        let row = &stats.slow_staged[0];
        assert_eq!((row.frame, row.end, row.gap), (2, start + ms(35), ms(35)));
        assert_eq!((row.to_submit, row.to_acquire), (ms(3), ms(2)));
        assert_eq!((row.wait, row.copy, row.present), (ms(28), ms(1), ms(1)));
        assert_eq!(row.next_drawable, Some(ms(27)));
        assert_eq!((stats.measured, stats.long_drawable), (2, 1));
        assert_eq!((stats.max_drawable, stats.max_other), (ms(28), ms(1)));
        assert_eq!((stats.recovery_frames, stats.recovery_long_gaps), (1, 1));
        assert_eq!(stats.max_recovery_gap, ms(38));
        for i in 1..=GAP_LIMIT as u64 {
            let at = start + ms(1032 + i * 35);
            stats.staged_times = Some((at - ms(32), at - ms(1)));
            stats.presented(at, ms(2), false, &[], None, false);
        }
        assert_eq!(stats.slow_staged.len(), GAP_LIMIT);
        assert_eq!(stats.dropped_gaps, 1);
        assert_eq!(stats.long_gaps, GAP_LIMIT as u32 + 2);
    }

    #[test]
    fn only_a_burst_of_metal_waits_can_switch_the_next_frame_to_direct() {
        let ms = Duration::from_millis;
        let mut pace = StagedRecovery::default();
        let t = Instant::now();
        // No sample, CPU stalls and isolated misses cannot start a trial.
        for (at, wait) in [
            (0, None),
            (33, Some(30)),
            (66, None),
            (116, Some(26)),
            (133, Some(13)),
        ] {
            pace.presented(t + ms(at), wait.map(ms), ms(1));
            assert!(!pace.direct());
        }
        // Gaps like frames 29115 and 29117 in the A13 capture, one good frame between.
        pace.presented(t + ms(183), Some(ms(45)), ms(1));
        pace.presented(t + ms(200), Some(ms(13)), ms(1));
        assert!(!pace.direct());
        pace.presented(t + ms(233), Some(ms(27)), ms(1));
        for i in 1..=8 {
            assert!(pace.direct());
            pace.presented(t + ms(233 + 17 * i), Some(ms(13)), ms(4));
        }
        assert!(!pace.direct());
    }

    #[test]
    fn recovery_stops_on_the_first_slow_direct_frame_and_will_not_oscillate() {
        let ms = Duration::from_millis;
        for (gap, held) in [(33, 3), (17, 13)] {
            let mut pace = StagedRecovery::default();
            let t = Instant::now();
            for at in [0, 33, 66] {
                pace.presented(t + ms(at), Some(ms(30)), ms(1));
            }
            assert!(pace.direct());
            let end = t + ms(66 + gap);
            pace.presented(end, Some(ms(gap - held)), ms(held));
            assert!(!pace.direct());
            for i in 1..=120 {
                pace.presented(end + ms(33 * i), Some(ms(30)), ms(1));
                assert!(!pace.direct());
            }
            for i in 121..=122 {
                pace.presented(end + ms(33 * i), Some(ms(30)), ms(1));
            }
            assert!(pace.direct());
        }
    }

    #[test]
    fn a13_keeps_two_frames_even_after_sustained_steady_play() {
        for name in ["Apple A13 GPU", "Apple A13"] {
            let mode = IosFifo::choose(name, None);
            assert_eq!(mode, IosFifo::Staged);
            let mut pacing = IosPacing::default();
            let mut now = Instant::now();
            let mut latency = 1;
            for _ in 0..240 {
                now += Duration::from_millis(17);
                latency = pacing.observe(mode, now, 120, Some(60_000), true, latency);
                assert_eq!(latency, 2);
            }
        }
    }

    #[test]
    fn a13_short_trial_backs_off_and_stays_direct_across_pauses() {
        assert_eq!(IosFifo::choose("Apple A13", Some("2")), IosFifo::Direct);
        assert_eq!(IosFifo::choose("Apple A13 GPU", Some("3")), IosFifo::Staged);
        assert_eq!(IosFifo::choose("Apple A14 GPU", Some("3")), IosFifo::Adaptive);
        let mode = IosFifo::choose("Apple A13 GPU", Some("1"));
        let mut pacing = IosPacing::default();
        let mut now = Instant::now();
        let display = Some(60_000);
        assert_eq!(pacing.observe(mode, now, 60, display, false, 2), 2);
        assert_eq!(pacing.observe(mode, now, 60, display, true, 2), 1);
        for _ in 0..4 {
            now += Duration::from_millis(33);
            assert_eq!(pacing.observe(mode, now, 60, display, true, 1), 1);
        }
        now += Duration::from_millis(33);
        assert_eq!(pacing.observe(mode, now, 60, display, true, 1), 2);
        pacing.pause();
        assert_eq!(pacing.observe(mode, now, 60, display, true, 2), 2);
    }

    #[test]
    fn ios_short_queue_needs_stable_play_and_recovers_from_missed_refreshes() {
        let mut pacing = IosPacing::default();
        let mut now = Instant::now();
        let mut latency = 2;
        let mut frame = |ms, preset, refresh, playing| {
            now += Duration::from_millis(ms);
            latency = pacing.observe(IosFifo::Adaptive, now, preset, refresh, playing, latency);
            latency
        };
        for refresh in [None, Some(120_000)] {
            for _ in 0..100 {
                assert_eq!(frame(17, 120, refresh, true), 2);
            }
        }
        let display = Some(60_000);
        for _ in 0..90 {
            assert_eq!(frame(17, 120, display, true), 2);
        }
        assert_eq!(frame(17, 120, display, true), 1);
        assert_eq!(frame(500, 120, display, false), 1);
        assert_eq!(frame(500, 120, display, true), 1);
        for _ in 0..3 {
            assert_eq!(frame(33, 120, display, true), 1);
        }
        assert_eq!(frame(33, 120, display, true), 2);
        for _ in 0..120 {
            assert_eq!(frame(17, 120, display, true), 2);
        }
        assert_eq!(frame(17, 60, display, true), 2);
        for _ in 0..90 {
            assert_eq!(frame(17, 120, display, true), 2);
        }
        assert_eq!(frame(17, 120, display, true), 1);
        assert_eq!(frame(17, 60, display, true), 2);
    }

    /// A swapchain that records what it was asked to present, and fails `fails`.
    #[derive(Default)]
    struct Swapchain {
        fails: Vec<Option<hdr::Output>>,
        /// Each encoding presented, with the luminance its metadata sends.
        asked: Vec<(Option<hdr::Output>, [f32; 3])>,
        sdr: usize,
    }
    impl Present for Swapchain {
        fn present(&mut self, output: &EffectiveOutput) -> std::result::Result<(), String> {
            self.asked.push((output.encoding, output.nits));
            if self.fails.contains(&output.encoding) {
                return Err("unsupported".into());
            }
            Ok(())
        }
        fn present_sdr(&mut self) {
            self.sdr += 1;
        }
    }

    const NO_PACK: FrameRequest = FrameRequest {
        linear_pack: false,
        linear_blend: false,
        ray_tracing: false,
        shaders_pack: false,
    };
    fn on() -> Graphics {
        Graphics {
            hdr: HdrMode::On,
            ..Graphics::default()
        }
    }
    /// The candidate on a renderer whose frame is `applied`'s.
    fn candidate(
        settings: &Graphics,
        caps: OutputCapabilities,
        reading: DisplayReading,
        applied: &EffectiveOutput,
    ) -> EffectiveOutput {
        output::resolve_output(settings, caps, reading, applied.frame, true)
    }

    /// HDR stays on while the display offers scRGB instead of HDR10 and then HDR10 again:
    /// the swapchain, its metadata and the snapshot follow each, with no Off between.
    #[test]
    fn the_output_follows_pq_to_scrgb_and_back_while_hdr_stays_on() {
        let settings = on();
        let (mut caps, reading) = window(Some(Pq), Some(true));
        let mut applied = snapshot(&settings, NO_PACK, caps, reading);
        assert_eq!(applied.encoding, Some(Pq));
        let (mut swapchain, mut rejected) = (Swapchain::default(), None);
        for encoding in [ScRgb, Pq] {
            caps.hdr = Some(encoding);
            let next = candidate(&settings, caps, reading, &applied);
            applied = commit(&mut swapchain, &applied, next, caps, &mut rejected);
            assert_eq!(
                (applied.encoding, applied.offered),
                (Some(encoding), Some(encoding))
            );
            assert_eq!(
                applied.frame,
                snapshot(&settings, NO_PACK, caps, reading).frame
            );
        }
        let metadata = [400.0, 1000.0, 0.0];
        assert_eq!(
            swapchain.asked,
            [(Some(ScRgb), metadata), (Some(Pq), metadata)]
        );
        assert_eq!((rejected, swapchain.sdr), (None, 0));
    }

    /// The display reports the same luminance and HDR, but the surface now offers scRGB: the
    /// next due poll reads it, and the output follows with the same nits and report.
    #[test]
    fn a_change_of_offer_alone_is_seen_at_the_next_poll() {
        let settings = on();
        let (mut caps, mut reading) = window(Some(Pq), Some(true));
        let applied = snapshot(&settings, NO_PACK, caps, reading);
        let start = std::time::Instant::now();
        let mut watch = DisplayWatch {
            #[cfg(target_os = "linux")]
            wayland: None,
            polled: Some(start + super::super::DISPLAY_POLL),
            reader: None,
        };
        let same = reading;
        assert_eq!(watch.poll(reading, start, || unreachable!()), None);
        let due = start + super::super::DISPLAY_POLL;
        assert_eq!(watch.poll(reading, due, || same), Some(same));
        assert_eq!(watch.polled, Some(due + super::super::DISPLAY_POLL));
        assert!(observe(&mut reading, &mut caps, same, Some(Some(ScRgb))));
        // Nothing changed at the next poll, and offscreen nothing is offered to read.
        assert!(!observe(&mut reading, &mut caps, same, Some(Some(ScRgb))));
        assert!(!observe(&mut reading, &mut caps, same, None));
        let next = candidate(&settings, caps, reading, &applied);
        let published = commit(&mut Swapchain::default(), &applied, next, caps, &mut None);
        assert_eq!(published.encoding, Some(ScRgb));
        assert_eq!(
            (published.nits, published.reported, published.system_hdr),
            (applied.nits, applied.reported, applied.system_hdr)
        );
    }

    /// With a reader thread the render thread reads nothing at a due poll: it takes the newest
    /// reading handed over, the surface's offer with it, or nothing. Only the end of Auto's
    /// grace reads at once, and a reading handed over before it doesn't override that read.
    #[test]
    fn the_render_thread_only_takes_what_the_reader_hands_over() {
        /// A poll outside Auto's grace, which must not read.
        fn poll(
            watch: &mut DisplayWatch,
            reading: &mut DisplayReading,
            caps: &mut OutputCapabilities,
            now: Instant,
        ) -> bool {
            poll_display(
                Some(watch),
                reading,
                caps,
                None,
                now,
                || unreachable!(),
                || unreachable!(),
            )
        }
        let (mut caps, mut reading) = window(Some(Pq), Some(true));
        // Frames on a clock that ends before now: a fresh read finishes at the real time.
        let start = Instant::now() - Duration::from_secs(10);
        let at = |ms| start + Duration::from_millis(ms);
        let (hand, handed) = mpsc::channel();
        let mut watch = DisplayWatch {
            #[cfg(target_os = "linux")]
            wayland: None,
            polled: Some(start),
            reader: Some(DisplayReader {
                handed,
                stop: None,
                thread: None,
                fresh: None,
            }),
        };
        // Long past due, nothing handed over.
        assert!(!poll(&mut watch, &mut reading, &mut caps, at(5000)));
        // The thread's read: the offer alone changed.
        let same = reading;
        hand.send((same, Some(Some(ScRgb)), at(5005))).unwrap();
        assert!(poll(&mut watch, &mut reading, &mut caps, at(5010)));
        assert_eq!((reading, caps.hdr), (same, Some(ScRgb)));
        assert!(!poll(&mut watch, &mut reading, &mut caps, at(5020)));
        // Auto's grace from 5100 ends at 5600, the last read before it: read at once, and an
        // older reading the thread handed over meanwhile is dropped. So is one the thread
        // started while that read asked for the offer.
        let lost = DisplayReading {
            hdr: Some(false),
            ..same
        };
        hand.send((lost, Some(None), at(5590))).unwrap();
        let mut reads = 0;
        let read = || {
            reads += 1;
            same
        };
        let since = Some(at(5100));
        let (during, offered_after) = (hand.clone(), Some(Some(ScRgb)));
        let offered = move || {
            // Strictly before the cutoff taken after this returns: two `Instant::now()` can be equal.
            let started = Instant::now() - Duration::from_nanos(1);
            during.send((lost, Some(None), started)).unwrap();
            offered_after
        };
        let ended = poll_display(
            Some(&mut watch),
            &mut reading,
            &mut caps,
            since,
            at(5600),
            read,
            offered,
        );
        assert!(ended);
        assert_eq!((reads, reading, caps.hdr), (1, same, Some(ScRgb)));
        assert!(!poll(&mut watch, &mut reading, &mut caps, at(5610)));
        // A read the thread started before that read finished, handed over after it: dropped.
        hand.send((lost, Some(None), at(5599))).unwrap();
        assert!(!poll(&mut watch, &mut reading, &mut caps, at(5620)));
        assert_eq!((reading, caps.hdr), (same, Some(ScRgb)));
        // One it started after: taken.
        hand.send((lost, Some(None), Instant::now())).unwrap();
        assert!(poll(&mut watch, &mut reading, &mut caps, at(5640)));
        assert_eq!((reading, caps.hdr), (lost, None));
    }

    /// A configure refused after a display move reads the offer at once (`surface_refused`):
    /// a reading the thread started before that, handed over after it, would put the old
    /// offer back, so it is dropped.
    #[test]
    fn a_reading_from_before_a_refused_configure_is_dropped() {
        let (mut caps, mut reading) = window(Some(Pq), Some(true));
        let (hand, handed) = mpsc::channel();
        let mut watch = DisplayWatch {
            #[cfg(target_os = "linux")]
            wayland: None,
            polled: Some(Instant::now()),
            reader: Some(DisplayReader {
                handed,
                stop: None,
                thread: None,
                fresh: None,
            }),
        };
        // Strictly before the cutoff: two `Instant::now()` in a row can be equal.
        let before = Instant::now() - std::time::Duration::from_secs(1);
        let offered = offer_fresh(Some(&mut watch), || Some(None));
        caps.hdr = offered.flatten();
        hand.send((reading, Some(Some(Pq)), before)).unwrap();
        let now = Instant::now();
        let polled = poll_display(
            Some(&mut watch),
            &mut reading,
            &mut caps,
            None,
            now,
            || unreachable!(),
            || unreachable!(),
        );
        assert!(!polled);
        assert_eq!(caps.hdr, None);
    }

    /// The display's luminance, the UI brightness or Color Boost change on the same output: the values
    /// follow, and nothing is built or configured again.
    #[test]
    fn new_nits_on_the_same_output_build_nothing() {
        let mut settings = on();
        let (caps, mut reading) = window(Some(Pq), Some(true));
        let applied = snapshot(&settings, NO_PACK, caps, reading);
        reading.luminance = Some(Reported {
            paper_white: 250,
            peak: 600,
            peak_guessed: false,
        });
        // 150 nits under the reported paper white of 250: 0.6 of it.
        settings.hdr_ui_nits = 150;
        // Color Boost too: a new matrix on the same output.
        settings.hdr_color_boost = 50;
        let mut swapchain = Swapchain::default();
        let next = candidate(&settings, caps, reading, &applied);
        let published = commit(&mut swapchain, &applied, next, caps, &mut None);
        assert_eq!(published, next);
        assert_eq!(published.nits, [250.0, 600.0, 0.0]);
        assert_eq!(published.ui_brightness, 0.6);
        assert!(applied.gamut.is_none() && published.gamut.is_some());
        assert!(swapchain.asked.is_empty());
    }

    /// On Wayland, Color Boost follows the encoding presented: kept on PQ when the move to
    /// scRGB fails, left to the compositor once scRGB presents.
    #[test]
    fn color_boost_follows_the_encoding_presented_on_wayland() {
        let settings = Graphics {
            hdr_color_boost: 50,
            ..on()
        };
        let (mut caps, mut reading) = window(Some(Pq), Some(true));
        reading.compositor = true;
        let pq = snapshot(&settings, NO_PACK, caps, reading);
        assert!(pq.boost().is_some());
        caps.hdr = Some(ScRgb);
        let next = candidate(&settings, caps, reading, &pq);
        let mut failing = Swapchain {
            fails: vec![Some(ScRgb)],
            ..Default::default()
        };
        let kept = commit(&mut failing, &pq, next, caps, &mut None);
        assert_eq!(kept.encoding, Some(Pq));
        assert!(kept.boost().is_some() && !kept.compositor_stretches());
        let scrgb = commit(&mut Swapchain::default(), &pq, next, caps, &mut None);
        assert_eq!(scrgb.encoding, Some(ScRgb));
        assert!(scrgb.boost().is_none() && scrgb.compositor_stretches());
    }

    /// An encoding that fails is never the snapshot's: the output applied stays where it
    /// presents again, else SDR. It is not tried again each frame, nor for new nits, only
    /// once the request or the capabilities change.
    #[test]
    fn an_output_that_fails_is_never_active_nor_tried_every_frame() {
        let settings = on();
        let (mut caps, mut reading) = window(Some(Pq), Some(true));
        let pq = snapshot(&settings, NO_PACK, caps, reading);
        caps.hdr = Some(ScRgb);
        let mut swapchain = Swapchain {
            fails: vec![Some(ScRgb)],
            ..Default::default()
        };
        let mut rejected = None;
        let next = candidate(&settings, caps, reading, &pq);
        let published = commit(&mut swapchain, &pq, next, caps, &mut rejected);
        assert_eq!(published.encoding, Some(Pq));
        assert_eq!(swapchain.asked.len(), 2, "scRGB, then HDR10 again");
        // Frames after, and a new luminance: no new attempt.
        for paper_white in [400, 400, 300] {
            reading.luminance = Some(Reported {
                paper_white,
                peak: 1000,
                peak_guessed: false,
            });
            let next = candidate(&settings, caps, reading, &published);
            let again = commit(&mut swapchain, &published, next, caps, &mut rejected);
            assert_eq!(again.encoding, Some(Pq));
            assert_eq!(again.nits[0], paper_white as f32);
        }
        assert_eq!(swapchain.asked.len(), 2);
        // Another request (HDR Off, then On) tries it again.
        let off = Graphics::default();
        let sdr = commit(
            &mut swapchain,
            &published,
            candidate(&off, caps, reading, &published),
            caps,
            &mut rejected,
        );
        assert_eq!((sdr.encoding, rejected), (None, None));
        let next = candidate(&settings, caps, reading, &sdr);
        assert_eq!(
            commit(&mut swapchain, &sdr, next, caps, &mut rejected).encoding,
            None
        );
        assert_eq!(
            swapchain.asked.iter().map(|a| a.0).collect::<Vec<_>>(),
            [Some(ScRgb), Some(Pq), None, Some(ScRgb), None]
        );
        // So does another capability (the hold lifted here stands for any).
        caps.held = true;
        let held = candidate(&settings, caps, reading, &sdr);
        assert_eq!(held.encoding, None);
        commit(&mut swapchain, &sdr, held, caps, &mut rejected);
        caps.held = false;
        let asked = swapchain.asked.len();
        let next = candidate(&settings, caps, reading, &sdr);
        commit(&mut swapchain, &sdr, next, caps, &mut rejected);
        assert_eq!(swapchain.asked.len(), asked + 2);
        // The output applied failing too: SDR, never the failed one.
        let mut broken = Swapchain {
            fails: vec![Some(ScRgb), Some(Pq)],
            ..Default::default()
        };
        let next = candidate(&settings, caps, reading, &pq);
        let published = commit(&mut broken, &pq, next, caps, &mut None);
        assert_eq!((published.encoding, broken.sdr), (None, 1));
        assert_eq!(settings.hdr, HdrMode::On, "the mode stays");
        // A new surface forgets the failure (`surface_recreated`): the same request on the
        // same capabilities is tried again.
        let mut swapchain = Swapchain {
            fails: vec![Some(ScRgb)],
            ..Default::default()
        };
        let mut rejected = None;
        let next = candidate(&settings, caps, reading, &pq);
        for _ in 0..2 {
            commit(&mut swapchain, &pq, next, caps, &mut rejected);
        }
        assert_eq!(swapchain.asked.len(), 2);
        rejected = None;
        commit(&mut swapchain, &pq, next, caps, &mut rejected);
        assert_eq!(swapchain.asked.len(), 4);
    }

    /// The window on a display without HDR: HDR10 no longer configures and the surface, read
    /// again, offers no HDR, so SDR is configured in the same frame. Offered scRGB instead, the
    /// next frame moves to it; an SDR swapchain that fails, an encoding still offered or no
    /// surface change nothing.
    #[test]
    fn hdr_that_no_longer_configures_goes_sdr_in_the_same_frame() {
        assert!(sdr_at_once(Some(Pq), Some(None)));
        for (presented, offered) in [
            (Some(Pq), Some(Some(ScRgb))),
            (Some(ScRgb), Some(Some(ScRgb))),
            (None, Some(None)),
            (Some(Pq), None),
        ] {
            assert!(
                !sdr_at_once(presented, offered),
                "{presented:?} {offered:?}"
            );
        }
        // SDR is presented and published on the same frame, and the next frame, resolving on
        // the offer read, configures nothing more.
        let settings = on();
        let (mut caps, reading) = window(Some(Pq), Some(true));
        let pq = snapshot(&settings, NO_PACK, caps, reading);
        let mut swapchain = Swapchain::default();
        let sdr = refused(pq, Some(None), || swapchain.present_sdr());
        assert_eq!(
            (sdr.encoding, sdr.frame, swapchain.sdr),
            (None, pq.frame, 1)
        );
        caps.hdr = None;
        let next = candidate(&settings, caps, reading, &sdr);
        let published = commit(&mut swapchain, &sdr, next, caps, &mut None);
        assert_eq!((published.encoding, swapchain.sdr), (None, 1));
        assert!(swapchain.asked.is_empty());
        // Offered scRGB, nothing changes at once.
        assert_eq!(refused(pq, Some(Some(ScRgb)), || unreachable!()), pq);
    }

    /// A window in Auto presenting HDR10 at 400/1000 nits on the layered frame, followed on
    /// fake time as the game follows a renderer each frame: `display_changed`, then
    /// `update_output` where it says so.
    struct Auto {
        settings: Graphics,
        start: Instant,
        watch: DisplayWatch,
        reading: DisplayReading,
        caps: OutputCapabilities,
        applied: EffectiveOutput,
        since: Option<Instant>,
        swapchain: Swapchain,
        /// What the system reports when it is read, and when (ms) it was.
        report: DisplayReading,
        reads: Vec<u64>,
        /// The game follows the frame: the frames it made the
        /// renderer again for. `None`: the renderer keeps the frame it was made with.
        made: Option<Vec<output::FrameConfiguration>>,
    }
    impl Auto {
        /// `polled`: the system is read every `DISPLAY_POLL` from 0, else it sends events
        /// (`event`), as on Wayland.
        fn new(polled: bool) -> Self {
            let settings = Graphics {
                hdr: HdrMode::Auto,
                ..Graphics::default()
            };
            let (caps, reading) = window(Some(Pq), Some(true));
            let applied = snapshot(&settings, NO_PACK, caps, reading);
            assert!(applied.encoding == Some(Pq) && applied.frame.hud_layer);
            let start = Instant::now();
            Self {
                settings,
                start,
                watch: DisplayWatch {
                    #[cfg(target_os = "linux")]
                    wayland: None,
                    polled: polled.then_some(start),
                    reader: None,
                },
                reading,
                caps,
                applied,
                since: None,
                swapchain: Swapchain::default(),
                report: reading,
                reads: Vec::new(),
                made: None,
            }
        }
        /// A frame at `ms`.
        fn frame(&mut self, ms: u64) {
            if self.read_display(ms) {
                self.update(ms);
            }
        }
        /// `Renderer::read_display` at `ms`.
        fn read_display(&mut self, ms: u64) -> bool {
            let now = self.start + Duration::from_millis(ms);
            let (report, offer, reads) = (self.report, Some(self.caps.hdr), &mut self.reads);
            let read = || {
                reads.push(ms);
                report
            };
            let (reading, caps) = (&mut self.reading, &mut self.caps);
            poll_display(
                Some(&mut self.watch),
                reading,
                caps,
                self.since,
                now,
                read,
                || offer,
            )
        }
        /// Frames from `from` to `to` ms, every 10 ms.
        fn frames(&mut self, from: u64, to: u64) {
            for ms in (from..=to).step_by(10) {
                self.frame(ms);
            }
        }
        /// What the system reports from `ms` on: HDR `hdr`, with no luminance unless it is
        /// HDR, at 300/800 nits then.
        fn reports(&mut self, hdr: Option<bool>, offer: Option<hdr::Output>) {
            self.report = DisplayReading {
                luminance: (hdr == Some(true)).then_some(Reported {
                    paper_white: 300,
                    peak: 800,
                    peak_guessed: false,
                }),
                primaries: None,
                hdr,
                compositor: false,
            };
            self.caps.hdr = offer;
        }
        /// The system's event at `ms`, with what it now `reports`.
        fn event(&mut self, ms: u64, hdr: Option<bool>, offer: Option<hdr::Output>) {
            self.reports(hdr, offer);
            self.reading = self.report;
            self.update(ms);
        }
        /// `update_output` at `ms`, in its order.
        fn update(&mut self, ms: u64) {
            let now = self.start + Duration::from_millis(ms);
            if grace_over(self.since, now) {
                self.read_display(ms);
            }
            let applied = &self.applied;
            let reading = auto_grace(
                now,
                self.settings.hdr,
                self.caps.hdr,
                self.reading,
                applied,
                &mut self.since,
            );
            let next = candidate(&self.settings, self.caps, reading, applied);
            self.applied = commit(&mut self.swapchain, applied, next, self.caps, &mut None);
            // While HDR stays on, the frame the game asks for (`Renderer::requested_frame`) is
            // this one: no new renderer.
            let reading = graced(self.since, self.reading, &self.applied);
            let frame = output::resolve_frame(
                &self.settings,
                NO_PACK,
                self.caps,
                reading,
                wgpu::TextureFormat::Bgra8UnormSrgb,
            );
            let Some(made) = &mut self.made else {
                assert_eq!(
                    frame == self.applied.frame,
                    self.applied.hdr_on(),
                    "{ms} ms"
                );
                return;
            };
            if frame != self.applied.frame {
                // The game's `follow_frame`: a renderer for that frame, which presents SDR
                // until the settings are applied to it, with a watch and a timer of its own.
                made.push(frame);
                let new = output::resolve_output(&self.settings, self.caps, reading, frame, false);
                let next = candidate(&self.settings, self.caps, self.reading, &new);
                self.since = None;
                self.applied = commit(&mut self.swapchain, &new, next, self.caps, &mut None);
            }
        }
        fn presented(&self) -> Vec<Option<hdr::Output>> {
            self.swapchain.asked.iter().map(|a| a.0).collect()
        }
    }

    /// The display's report flickers off and back, false or unknown: HDR stays on, nothing
    /// is presented again, and the shader `Frame`, what the settings show as active and the
    /// nits stay as they were applied, even while the report says nothing of them.
    #[test]
    fn a_report_that_flickers_off_and_back_swaps_nothing() {
        for lost in [Some(false), None] {
            let mut auto = Auto::new(false);
            let before = auto.applied;
            auto.event(0, Some(true), Some(Pq));
            auto.frames(0, 90);
            let fresh = auto.applied;
            assert_eq!(fresh.nits, [300.0, 800.0, 0.0], "a positive report applies");
            auto.event(100, lost, Some(Pq));
            auto.frames(100, 390);
            assert_eq!(auto.applied, fresh, "{lost:?}");
            assert!(auto.applied.requests_hdr(HdrMode::Auto) && auto.applied.display().hdr);
            auto.event(400, Some(true), Some(Pq));
            auto.frames(400, 1500);
            assert_eq!((auto.applied, auto.since), (fresh, None), "{lost:?}");
            assert!(auto.presented().is_empty(), "{lost:?}");
            assert_eq!(auto.applied.frame, before.frame);
        }
    }

    /// Auto on, off and on again where the frame follows HDR: the system's HDR turns off
    /// (Win+Alt+B, the window on another display) and comes back. HDR turns off once the loss
    /// has held, and the renderer is made for the 8-bit frame; back, it is made for the
    /// layered one, and the output is the one it started with: encoding, frame, nits and UI
    /// brightness.
    #[test]
    fn auto_on_off_on_ends_on_the_output_it_started_with() {
        let mut auto = Auto::new(true);
        auto.made = Some(Vec::new());
        let (before, reported) = (auto.applied, auto.report);
        auto.frames(0, 1990);
        assert_eq!(auto.applied, before);
        auto.reports(Some(false), Some(Pq));
        auto.frames(2000, 2490);
        assert_eq!(auto.applied, before, "the loss has not held yet");
        auto.frames(2500, 3990);
        let off = auto.applied;
        assert_eq!((off.encoding, off.system_hdr), (None, Some(false)));
        assert_eq!(
            (off.frame.format, off.frame.hud_layer),
            (wgpu::TextureFormat::Bgra8Unorm, false)
        );
        assert_eq!(auto.made.as_deref(), Some(&[off.frame][..]));
        auto.report = reported;
        auto.frames(4000, 5990);
        assert_eq!(auto.applied, before);
        assert_eq!(auto.made.as_deref(), Some(&[off.frame, before.frame][..]));
        // Off once; on again on the 8-bit frame as the display says so, then on the frame
        // made for it.
        assert_eq!(auto.presented(), [None, Some(Pq), Some(Pq)]);
    }

    /// A loss held through 600 ms turns HDR off once, at 500 ms, and on an event-driven
    /// display with no event then. The same loss reported again doesn't restart the timer.
    #[test]
    fn a_loss_held_turns_hdr_off_once_at_the_deadline() {
        for lost in [Some(false), None] {
            let mut auto = Auto::new(false);
            auto.event(0, lost, Some(Pq));
            auto.frames(0, 190);
            auto.event(200, lost, Some(Pq));
            auto.frames(200, 490);
            assert_eq!(auto.applied.encoding, Some(Pq), "{lost:?}");
            auto.frame(500);
            assert_eq!(auto.applied.encoding, None, "{lost:?}");
            auto.frames(500, 3000);
            assert_eq!(auto.presented(), [None], "{lost:?}");
            assert_eq!(auto.since, None);
        }
    }

    /// Where the system is polled, a false read by the poll that starts the timer is read
    /// again at the deadline, not two seconds after, before it counts: the display came back
    /// meanwhile, so HDR stays; where it didn't, HDR turns off then. The two-second cadence
    /// stays otherwise.
    #[test]
    fn a_polled_false_is_read_again_at_the_deadline() {
        for back in [true, false] {
            let mut auto = Auto::new(true);
            auto.frames(0, 1990);
            auto.reports(Some(false), Some(Pq));
            auto.frame(2000);
            assert_eq!(
                (auto.applied.encoding, auto.since.is_some()),
                (Some(Pq), true)
            );
            if back {
                auto.reports(Some(true), Some(Pq));
            }
            auto.frames(2010, 2490);
            assert_eq!(auto.applied.encoding, Some(Pq), "never before the deadline");
            auto.frames(2500, 4990);
            assert_eq!(auto.reads, [0, 2000, 2500, 4500], "back {back}");
            let after = if back { vec![] } else { vec![None] };
            assert_eq!(auto.presented(), after, "back {back}");
        }
    }

    /// A settings change at the deadline, before the frame's poll (a slider, F11), reads the
    /// display before the grace ends, and the frame after reads it no more: the display came
    /// back meanwhile, so HDR stays; where it didn't, HDR turns off then, once.
    #[test]
    fn a_settings_change_at_the_deadline_reads_the_display_first() {
        for back in [true, false] {
            let mut auto = Auto::new(true);
            auto.frames(0, 1990);
            auto.reports(Some(false), Some(Pq));
            auto.frame(2000);
            if back {
                auto.reports(Some(true), Some(Pq));
            }
            auto.frames(2010, 2490);
            auto.update(2500);
            assert_eq!(auto.applied.hdr_on(), back, "back {back}");
            auto.frames(2500, 4990);
            assert_eq!(auto.reads, [0, 2000, 2500, 4500], "back {back}");
            let after = if back { vec![] } else { vec![None] };
            assert_eq!(auto.presented(), after, "back {back}");
        }
    }

    /// A positive report clears the timer: a later loss has its own 500 ms.
    #[test]
    fn a_positive_report_clears_the_timer() {
        let mut auto = Auto::new(false);
        auto.event(100, Some(false), Some(Pq));
        auto.event(300, Some(true), Some(Pq));
        auto.event(700, Some(false), Some(Pq));
        auto.frames(700, 1190);
        assert_eq!(auto.applied.encoding, Some(Pq));
        auto.frame(1200);
        assert_eq!(auto.presented(), [None]);
    }

    /// Off acts at once, and On or Off clear the timer: Auto again starts it anew.
    #[test]
    fn off_and_on_take_no_grace() {
        let mut auto = Auto::new(false);
        auto.event(100, Some(false), Some(Pq));
        auto.settings.hdr = HdrMode::Off;
        auto.update(200);
        assert_eq!((auto.presented(), auto.since), (vec![None], None));
        let mut auto = Auto::new(false);
        auto.event(100, Some(false), Some(Pq));
        auto.settings.hdr = HdrMode::On;
        auto.update(200);
        assert_eq!((auto.applied.encoding, auto.since), (Some(Pq), None));
        auto.settings.hdr = HdrMode::Auto;
        auto.update(300);
        auto.frames(300, 790);
        assert_eq!(auto.applied.encoding, Some(Pq));
        auto.frame(800);
        assert_eq!(auto.presented(), [None]);
    }

    /// The surface no longer offering the encoding presented ends the grace at once: SDR
    /// without a report, the other encoding with one.
    #[test]
    fn an_encoding_no_longer_offered_is_not_kept() {
        for offer in [None, Some(ScRgb)] {
            let mut auto = Auto::new(false);
            auto.event(100, Some(false), Some(Pq));
            auto.event(200, Some(false), offer);
            assert_eq!((auto.presented(), auto.since), (vec![None], None));
            let mut auto = Auto::new(false);
            auto.event(100, None, offer);
            assert_eq!(auto.presented(), [None], "{offer:?}");
        }
        let mut auto = Auto::new(false);
        auto.event(100, Some(false), Some(Pq));
        auto.event(200, Some(true), Some(ScRgb));
        assert_eq!(auto.presented(), [Some(ScRgb)]);
    }

    /// Two windows' timers run apart.
    #[test]
    fn two_renderers_keep_their_own_timer() {
        let (mut a, mut b) = (Auto::new(false), Auto::new(false));
        b.start = a.start;
        a.event(100, Some(false), Some(Pq));
        b.event(300, Some(false), Some(Pq));
        a.event(400, Some(true), Some(Pq));
        for ms in (300..=900).step_by(10) {
            a.frame(ms);
            b.frame(ms);
            assert_eq!(b.applied.hdr_on(), ms < 800, "{ms} ms");
        }
        assert_eq!((a.presented(), b.presented()), (vec![], vec![None]));
    }
}
