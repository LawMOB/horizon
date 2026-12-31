//! Bounded capture-only Metal measurements. No logging or waiting on the hot path.
use super::ios_pacing::Pace;
use std::collections::VecDeque;
use std::sync::{Arc, atomic::{AtomicU64, Ordering}};
use std::time::Duration;

// Must match Queue::with_present_probe. Keep only numbers, never a drawable.
type Stamp = Arc<[AtomicU64; 7]>;
const WINDOW: usize = 16;
const KEEP: usize = 64; // separate samples for consecutive and non-consecutive frame IDs
const LONG: u64 = 30_000_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Mode {
    #[default]
    Off,
    Display,
    Detail,
}

impl Mode {
    pub(super) fn select(option: Option<&str>, gpu_detail: bool) -> Self {
        match option {
            Some("off") => Self::Off,
            Some("display") => Self::Display,
            Some("detail") => Self::Detail,
            _ if gpu_detail => Self::Detail,
            _ => Self::Off,
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Context {
    pub(super) frame: u32,
    pub(super) t: Duration,
    pub(super) cpu_gap: Option<Duration>,
    pub(super) drawable: Option<Duration>,
    pub(super) drawable_end_ns: Option<u64>,
    pub(super) to_submit: Option<Duration>,
    pub(super) pending: Option<u8>,
    pub(super) scene_done: Option<bool>,
    pub(super) decision: Decision,
    pub(super) pace: Pace,
    pub(super) pressure: bool,
}

struct Pending {
    stamp: Stamp,
    ctx: Context,
    reset: bool,
}

// Clock domains are monotonic uptime on iOS. Never turn missing values,
// early delivery or clock inversions into apparently precise zero waits.
fn delta(later: u64, earlier: u64) -> Option<u64> {
    if earlier == 0 || later == u64::MAX || earlier == u64::MAX {
        None
    } else {
        later.checked_sub(earlier)
    }
}

#[derive(Clone, Copy, Default)]
struct Phases {
    commit_display: Option<u64>,
    queue: Option<u64>,
    gpu: Option<u64>,
    gpu_display: Option<u64>,
    completion: Option<u64>,
    delivery: Option<u64>,
    transaction: bool,
}

impl Phases {
    fn read(stamp: &Stamp, shown: u64) -> Self {
        let commit = stamp[1].load(Ordering::Acquire);
        let callback = stamp[4].load(Ordering::Acquire);
        let (start, end) = if callback != 0 {
            (stamp[2].load(Ordering::Relaxed), stamp[3].load(Ordering::Relaxed))
        } else {
            (0, 0)
        };
        Self {
            commit_display: delta(shown, commit),
            queue: delta(start, commit),
            gpu: delta(end, start),
            gpu_display: delta(shown, end),
            completion: delta(callback, end),
            delivery: delta(stamp[5].load(Ordering::Relaxed), shown),
            transaction: stamp[6].load(Ordering::Relaxed) != 0,
        }
    }
}

struct Gap {
    prev: u32,
    ns: u64,
    ctx: Context,
    plus2: Option<Context>,
    phases: Phases,
    shown: u64,
}

// Recovery keeps the stall build's exact thresholds and three-frame window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Decision {
    #[default]
    Disabled,
    NotStaged,
    Baseline,
    ShortGap,
    Oversize,
    NoSample,
    Below26,
    Below80Pct,
    FirstMiss,
    Armed,
    Cooldown,
    Direct,
    DirectAbort,
    DirectEnd,
}

pub(super) fn classify(gap: Duration, drawable: Option<Duration>) -> Decision {
    if gap >= Duration::from_millis(80) {
        Decision::Oversize
    } else if gap < Duration::from_millis(30) {
        Decision::ShortGap
    } else if let Some(wait) = drawable {
        if wait < Duration::from_millis(26) {
            Decision::Below26
        } else if wait < gap * 4 / 5 {
            Decision::Below80Pct
        } else {
            Decision::FirstMiss
        }
    } else {
        Decision::NoSample
    }
}

fn is_drawable_miss(gap: Option<Duration>, drawable: Option<Duration>) -> bool {
    gap.is_some_and(|gap| classify(gap, drawable) == Decision::FirstMiss)
}

#[derive(Default)]
pub(super) struct RecoveryLog {
    counts: [u32; Decision::DirectEnd as usize + 1],
    pub(super) breaks: [u32; 7],
    pub(super) reset_play: u32,
    pub(super) reset_unknown: u32,
    pub(super) reset_hz: u32,
    pub(super) reset_interrupt: u32,
    pub(super) reset_output: u32,
    pub(super) reset_eligibility: u32,
    pub(super) lost_first: u32,
    pub(super) lost_armed: u32,
    pub(super) lost_cooldown: u32,
    pub(super) last: Decision,
}

impl RecoveryLog {
    pub(super) fn record(&mut self, decision: Decision) {
        self.last = decision;
        self.counts[decision as usize] += 1;
    }
}

// Capture-only means keep a normal baseline alongside the outliers. Missing
// callback timestamps do not become zero queue/display durations.
#[derive(Default)]
struct PhaseMean {
    samples: u32,
    total_ns: u128,
}

impl PhaseMean {
    fn add(&mut self, ns: Option<u64>) {
        if let Some(ns) = ns {
            self.samples += 1;
            self.total_ns += u128::from(ns);
        }
    }

    fn mean_ns(&self) -> Option<u64> {
        (self.samples != 0).then(|| (self.total_ns / u128::from(self.samples)) as u64)
    }
}

#[derive(Default)]
struct PhaseMeans {
    seen: u32,
    commit: PhaseMean,
    queue: PhaseMean,
    gpu_display: PhaseMean,
}

impl PhaseMeans {
    fn record(&mut self, phases: Phases) {
        self.seen += 1;
        self.commit.add(phases.commit_display);
        self.queue.add(phases.queue);
        self.gpu_display.add(phases.gpu_display);
    }
}

// Keep the largest outliers over the whole capture, not just the first burst.
#[derive(Default)]
struct Intervals {
    count: u32,
    hinted: u32,
    hinted_ge30: u32,
    ge25: u32,
    ge30: u32,
    ge50: u32,
    max_ns: u64,
    same_cpu: u32,
    drawable_plus2: u32,
    both: u32,
    available_plus2: u32,
    // [hinted][interval >= LONG], separately for adjacent and bridge records.
    phases: [[PhaseMeans; 2]; 2],
    worst: Vec<Gap>,
}

impl Intervals {
    fn record(&mut self, event: Gap) {
        let ns = event.ns;
        self.count += 1;
        let hinted = event.ctx.pace == Pace::Hinted;
        self.phases[usize::from(hinted)][usize::from(ns >= LONG)].record(event.phases);
        self.hinted += u32::from(hinted);
        self.max_ns = self.max_ns.max(ns);
        self.ge25 += u32::from(ns >= 25_000_000);
        if ns < LONG {
            return;
        }
        self.ge30 += 1;
        self.hinted_ge30 += u32::from(hinted);
        self.ge50 += u32::from(ns >= 50_000_000);
        let same = event.ctx.cpu_gap.is_some_and(|d| d >= Duration::from_nanos(LONG));
        let plus2 = event.plus2.is_some_and(|c| is_drawable_miss(c.cpu_gap, c.drawable));
        self.same_cpu += u32::from(same);
        self.drawable_plus2 += u32::from(plus2);
        self.both += u32::from(same && plus2);
        self.available_plus2 += u32::from(event.plus2.is_some_and(|c| c.drawable.is_some()));
        if self.worst.len() < KEEP {
            self.worst.push(event);
        } else if let Some(smallest) = self.worst.iter_mut().min_by_key(|g| g.ns)
            && ns > smallest.ns
        {
            *smallest = event;
        }
    }
}

// At entry to nextDrawable the staged scene has already been submitted.
// Compare that instant with the two preceding presentedTime values, not
// callback delivery. These are application frames, not Metal queue slots.
#[derive(Default)]
struct SceneLead {
    history: [Option<(u32, u64)>; 2],
    bins: [u32; 3],
    unknown: u32,
}

impl SceneLead {
    fn observe(&mut self, ctx: Context, shown: u64, reset: bool) {
        if reset {
            self.history = [None; 2];
        }
        let [older, last] = self.history;
        let valid = shown != 0 && shown != u64::MAX;
        self.history = [last, valid.then_some((ctx.frame, shown))];
        if ctx.pending.is_none() {
            return; // Direct has no staged scene before acquire.
        }
        let start = ctx
            .drawable_end_ns
            .filter(|&end| end <= shown)
            .zip(ctx.drawable)
            .and_then(|(end, wait)| end.checked_sub(u64::try_from(wait.as_nanos()).ok()?));
        let (Some((a, first)), Some((b, second)), Some(start)) = (older, last, start) else {
            self.unknown += 1;
            return;
        };
        if !valid
            || a.checked_add(1) != Some(b)
            || b.checked_add(1) != Some(ctx.frame)
            || first >= second
            || second >= shown
            || start == 0
            || start >= shown
        {
            self.unknown += 1;
            return;
        }
        self.bins[usize::from(start < first) + usize::from(start < second)] += 1;
    }
}

#[derive(Default)]
pub(super) struct DisplayTrace {
    lead: SceneLead,
    pub(super) mode: Mode,
    pending: VecDeque<Pending>,
    previous: Option<(u32, u64)>,
    total: u32,
    valid: u32,
    zero: u32,
    expired: u32,
    tail: u32,
    reversed: u32,
    resets: u32,
    detail_samples: u32,
    slow_queue: u32,
    max_queue: u64,
    max_gpu: u64,
    max_delivery: u64,
    drawable_slow: u32,
    end_near_display: u32,
    drawable_comparable: u32,
    drawable_slow_matched: u32,
    adjacent: Intervals,
    bridged: Intervals,
}

impl DisplayTrace {
    pub(super) fn new(mode: Mode) -> Self {
        let mut out = Self { mode, ..Self::default() };
        if mode != Mode::Off {
            out.pending.reserve(WINDOW);
            out.adjacent.worst.reserve(KEEP);
            out.bridged.worst.reserve(KEEP);
        }
        out
    }

    pub(super) fn begin(&mut self, reset: bool) -> Stamp {
        let mut stamp = if self.pending.len() == WINDOW {
            self.retire(false)
        } else {
            Stamp::default()
        };
        if let Some(words) = Arc::get_mut(&mut stamp) {
            for word in words {
                *word.get_mut() = 0;
            }
        } else {
            // A callback still has a reference, possibly after the time limit.
            stamp = Stamp::default();
        }
        self.total += 1;
        self.pending.push_back(Pending {
            stamp: Arc::clone(&stamp),
            ctx: Context::default(),
            reset,
        });
        stamp
    }

    pub(super) fn presented(&mut self, ctx: Context) {
        if let Some(row) = self.pending.back_mut() {
            row.ctx = ctx;
        }
    }


    fn retire(&mut self, finish: bool) -> Stamp {
        let Pending { stamp, ctx, reset } = self.pending.pop_front().expect("queued present");
        if reset {
            self.previous = None;
            self.resets += 1;
        }
        let shown = stamp[0].load(Ordering::Acquire);
        if self.mode == Mode::Detail {
            self.lead.observe(ctx, shown, reset);
        }
        let phases = Phases::read(&stamp, shown);
        if let (Some(queue), Some(gpu)) = (phases.queue, phases.gpu) {
            self.detail_samples += 1;
            self.slow_queue += u32::from(queue >= 16_666_667);
            self.max_queue = self.max_queue.max(queue);
            self.max_gpu = self.max_gpu.max(gpu);
        }
        if shown == 0 {
            if finish {
                self.tail += 1;
            } else {
                self.expired += 1;
            }
            // No callback yet. Don't join across an unknown presentation.
            self.previous = None;
            return stamp;
        }
        if shown == u64::MAX {
            // A callback explicitly returned zero. The next interval, if
            // measurable, is a bridge and not a single displayed frame.
            self.zero += 1;
            return stamp;
        }
        self.valid += 1;
        self.max_delivery = self.max_delivery.max(phases.delivery.unwrap_or(0));
        let Some((prev, last)) = self.previous.replace((ctx.frame, shown)) else {
            return stamp;
        };
        if shown <= last || prev >= ctx.frame {
            self.reversed += 1;
            self.previous = None;
            return stamp;
        }
        let plus2 = match (self.pending.front(), self.pending.get(1)) {
            (Some(a), Some(b)) if !a.reset && !b.reset
                && a.ctx.frame == ctx.frame + 1 && b.ctx.frame == ctx.frame + 2 => Some(b.ctx),
            _ => None,
        };
        let ns = shown - last;
        let row = Gap { prev, ns, ctx, plus2, phases, shown };
        if ctx.frame - prev == 1 {
            if let Some(later) = plus2.filter(|c| is_drawable_miss(c.cpu_gap, c.drawable)) {
                self.drawable_slow += 1;
                self.drawable_slow_matched += u32::from(ns >= LONG);
                if let Some(end) = later.drawable_end_ns {
                    self.drawable_comparable += 1;
                    self.end_near_display += u32::from(end.abs_diff(shown) <= 2_000_000);
                }
            }
            self.adjacent.record(row);
        } else {
            self.bridged.record(row);
        }
        stamp
    }

    pub(super) fn finish(&mut self) {
        while !self.pending.is_empty() {
            self.retire(true);
        }
        self.adjacent.worst.sort_unstable_by_key(|g| g.ctx.frame);
        self.bridged.worst.sort_unstable_by_key(|g| g.ctx.frame);
    }
}


#[cfg(target_os = "ios")]
impl RecoveryLog {
    pub(super) fn log(&self) {
        let [disabled, not_staged, baseline, short, oversized, no_sample, below26, below80,
            first, armed, cooldown, direct, abort, end] = self.counts;
        log::info!(
            "Horizon iOS recovery decisions: disabled={disabled} not_staged={not_staged} baseline={baseline} short={short} ge80={oversized} no_sample={no_sample} lt26={below26} lt80pct={below80} first_miss={first} armed={armed} cooldown={cooldown} direct={direct} abort={abort} end={end}"
        );
        let [focus, title, player, screen, ime, fps, unsettled] = self.breaks;
        log::info!(
            "Horizon iOS recovery resets: not_playing={} hz_unknown={} hz_non60={} interrupt={} output={} ineligible={} lost_recent={} lost_direct={} lost_cooldown={} focus={focus} title={title} no_player={player} screen={screen} ime={ime} fps_lt60={fps} unsettled={unsettled}",
            self.reset_play, self.reset_unknown, self.reset_hz, self.reset_interrupt,
            self.reset_output, self.reset_eligibility, self.lost_first,
            self.lost_armed, self.lost_cooldown,
        );
    }
}


#[cfg(target_os = "ios")]
impl DisplayTrace {
    pub(super) fn log(&self) {
        if self.mode == Mode::Off {
            log::info!("Horizon iOS display: mode=Off");
            return;
        }
        let ms = |ns: Option<u64>| ns.map_or_else(|| "na".to_owned(), |n| format!("{:.3}", n as f64 / 1e6));
        let dur = |d: Option<Duration>| ms(d.map(|d| d.as_nanos() as u64));
        log::info!(
            "Horizon iOS display: mode={:?} submitted={} valid={} no_timestamp={} expired={} pending_tail={} nonmonotonic={} segments={} detail_samples={} queue_ge_16ms67={} max_queue_ms={} max_present_gpu_ms={} max_delivery_ms={}",
            self.mode, self.total, self.valid, self.zero, self.expired, self.tail, self.reversed,
            self.resets, self.detail_samples, self.slow_queue,
            ms((self.detail_samples > 0).then_some(self.max_queue)),
            ms((self.detail_samples > 0).then_some(self.max_gpu)),
            ms((self.valid > 0).then_some(self.max_delivery)),
        );
        if self.mode == Mode::Detail {
            let [one, two, ge3] = self.lead.bins;
            log::info!(
                "Horizon iOS scene lead: one={one} two={two} ge3={ge3} unknown={}",
                self.lead.unknown,
            );
        }
        log::info!(
            "Horizon iOS drawable links: eligible_plus2={} display_ge_30ms={} comparable={} end_within_2ms={}",
            self.drawable_slow, self.drawable_slow_matched, self.drawable_comparable, self.end_near_display,
        );
        for (kind, bucket) in [("adjacent", &self.adjacent), ("bridge", &self.bridged)] {
            log::info!(
                "Horizon iOS display intervals: kind={kind} count={} ge_25ms={} ge_30ms={} ge_50ms={} max_ms={} slow_same_cpu={} slow_plus2_available={} slow_plus2_drawable={} slow_both={} omitted={} hinted={} hinted_ge_30ms={} unhinted={} unhinted_ge_30ms={}",
                bucket.count, bucket.ge25, bucket.ge30, bucket.ge50,
                ms((bucket.count > 0).then_some(bucket.max_ns)), bucket.same_cpu,
                bucket.available_plus2, bucket.drawable_plus2, bucket.both,
                bucket.ge30 as usize - bucket.worst.len(),
                bucket.hinted, bucket.hinted_ge30,
                bucket.count - bucket.hinted, bucket.ge30 - bucket.hinted_ge30,
            );
            for (hinted, groups) in bucket.phases.iter().enumerate() {
                for (slow, group) in groups.iter().enumerate().filter(|(_, g)| g.seen != 0) {
                    log::info!(
                        "Horizon iOS display phases: kind={kind} hinted={} ge_30ms={} samples={} commit_samples={} commit_mean_ms={} queue_samples={} queue_mean_ms={} gpu_display_samples={} gpu_display_mean_ms={}",
                        hinted != 0, slow != 0, group.seen,
                        group.commit.samples, ms(group.commit.mean_ns()),
                        group.queue.samples, ms(group.queue.mean_ns()),
                        group.gpu_display.samples, ms(group.gpu_display.mean_ns()),
                    );
                }
            }
            for gap in &bucket.worst {
                let c = gap.ctx;
                let p = gap.phases;
                let next = gap.plus2;
                let end_delta = next.and_then(|s| s.drawable_end_ns).map_or_else(
                    || "na".to_owned(),
                    |end| format!("{:.3}", (i128::from(end) - i128::from(gap.shown)) as f64 / 1e6),
                );
                log::info!(
                    "Horizon iOS display gap: kind={kind} frame={} prev={} t={:.3}s gap_ms={} cpu_gap_ms={} prev_to_submit_ms={} drawable_ms={} decision={:?} commit_display_ms={} queue_ms={} present_gpu_ms={} gpu_display_ms={} complete_lag_ms={} delivery_ms={} transaction={} plus2={} plus2_cpu_ms={} plus2_drawable_ms={} plus2_pending={} plus2_scene_done={} end_minus_display_ms={end_delta} pace={:?} hinted={} pressure={} plus2_pace={}",
                    c.frame, gap.prev, c.t.as_secs_f64(), ms(Some(gap.ns)), dur(c.cpu_gap),
                    dur(c.to_submit), dur(c.drawable), c.decision, ms(p.commit_display), ms(p.queue),
                    ms(p.gpu), ms(p.gpu_display), ms(p.completion), ms(p.delivery), p.transaction,
                    next.map_or_else(|| "na".to_owned(), |c| c.frame.to_string()),
                    dur(next.and_then(|c| c.cpu_gap)), dur(next.and_then(|c| c.drawable)),
                    next.and_then(|c| c.pending).map_or_else(|| "na".to_owned(), |n| n.to_string()),
                    next.and_then(|c| c.scene_done).map_or_else(|| "na".to_owned(), |v| v.to_string()),
                    c.pace, c.pace == Pace::Hinted, c.pressure,
                    next.map_or_else(|| "na".to_owned(), |later| format!("{:?}", later.pace)),
                );
            }
        }
    }
}


/// Outstanding callbacks among at most three *earlier* presents. This is an
/// observation of callback delivery, not the driver queue's physical length.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Backlog {
    sampled: u8,
    completion: u8,
    display: u8,
}

impl Backlog {
    #[cfg(target_os = "ios")]
    pub(super) fn label(self) -> String {
        if self.sampled == 0 {
            return "na".to_owned();
        }
        format!("{}/{}/{}", self.completion, self.display, self.sampled)
    }
}

impl DisplayTrace {
    pub(super) fn backlog(&self) -> Backlog {
        let mut out = Backlog::default();
        if self.mode == Mode::Detail {
            for row in self.pending.iter().rev().take(3) {
                out.sampled += 1;
                out.completion += u8::from(row.stamp[4].load(Ordering::Acquire) == 0);
                out.display += u8::from(row.stamp[0].load(Ordering::Acquire) == 0);
                if row.reset {
                    break;
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push(q: &mut DisplayTrace, frame: u32, shown: u64, reset: bool) -> Stamp {
        let stamp = q.begin(reset);
        stamp[0].store(shown, Ordering::Release);
        q.presented(Context { frame, ..Context::default() });
        stamp
    }

    #[test]
    fn lead_counts_submitted_scenes_against_display_time_even_if_delivery_is_late() {
        let mut q = DisplayTrace::new(Mode::Detail);
        for (frame, start) in [(1, 1), (2, 5), (3, 9), (4, 20), (5, 40)] {
            let stamp = push(&mut q, frame, u64::from(frame) * 10, frame == 1);
            stamp[5].store(500, Ordering::Release);
            let ctx = &mut q.pending.back_mut().unwrap().ctx;
            ctx.pending = Some(0);
            ctx.drawable_end_ns = Some(start + 4);
            ctx.drawable = Some(Duration::from_nanos(4));
        }
        q.finish();
        // #3: neither older frame shown; #4: one shown; #5: both shown.
        assert_eq!(q.lead.bins, [1, 1, 1]);
        assert_eq!(q.lead.unknown, 2);
    }

    #[test]
    fn lead_requires_two_consecutive_displays_and_a_valid_staged_wait() {
        let mut lead = SceneLead::default();
        for (frame, shown) in [(1, 10), (2, 20), (3, 30), (4, u64::MAX), (5, 50),
                               (6, 60), (8, 80), (9, 90), (10, 100), (11, 110)] {
            let ctx = Context {
                frame,
                pending: (frame != 11).then_some(0),
                drawable_end_ns: Some(if frame == 10 { 1 } else { 9 }),
                drawable: Some(Duration::from_nanos(2)),
                ..Context::default()
            };
            lead.observe(ctx, shown, frame == 3);
        }
        assert_eq!(lead.bins, [0; 3]);
        assert_eq!(lead.unknown, 9);
    }

    #[test]
    fn pending_callbacks_do_not_cross_a_resume() {
        let mut q = DisplayTrace::new(Mode::Detail);
        push(&mut q, 1, 0, true);
        let next = push(&mut q, 2, 0, true);
        next[4].store(900, Ordering::Release);
        let before = q.backlog();
        assert_eq!((before.sampled, before.completion, before.display), (1, 0, 1));
        next[0].store(u64::MAX, Ordering::Release);
        assert_eq!(q.backlog().display, 0);
    }

    #[test]
    fn phase_baselines_separate_misses_and_do_not_fill_missing_timestamps() {
        let mut q = DisplayTrace::new(Mode::Detail);
        for (frame, shown, commit) in [
            (1, 100_000_000, None),
            (2, 116_666_666, Some(90_000_000)),
            (3, 150_000_000, Some(120_000_000)),
            (4, u64::MAX, None),
            (5, 183_333_333, None),
        ] {
            let stamp = push(&mut q, frame, shown, frame == 1);
            q.pending.back_mut().unwrap().ctx.pace = Pace::Hinted;
            if let Some(commit) = commit {
                stamp[1].store(commit, Ordering::Release);
                stamp[2].store(commit + 1_000_000, Ordering::Relaxed);
                stamp[3].store(commit + 2_000_000, Ordering::Relaxed);
                stamp[4].store(commit + 3_000_000, Ordering::Release);
            }
        }
        q.finish();
        assert_eq!(q.adjacent.count, 2);
        let normal = &q.adjacent.phases[1][0];
        assert_eq!(normal.seen, 1);
        assert_eq!(normal.commit.mean_ns(), Some(26_666_666));
        assert_eq!(normal.queue.mean_ns(), Some(1_000_000));
        assert_eq!(normal.gpu_display.mean_ns(), Some(24_666_666));
        let slow = &q.adjacent.phases[1][1];
        assert_eq!(slow.seen, 1);
        assert_eq!(slow.commit.mean_ns(), Some(30_000_000));
        assert_eq!(q.bridged.count, 1);
        let bridged = &q.bridged.phases[1][1];
        assert_eq!(bridged.seen, 1);
        assert_eq!(bridged.queue.samples, 0);
        assert_eq!(bridged.queue.mean_ns(), None);
        assert_eq!(q.zero, 1);
    }

    #[test]
    fn capture_defaults_and_overrides() {
        assert_eq!(Mode::select(None, false), Mode::Off);
        assert_eq!(Mode::select(Some("auto"), true), Mode::Detail);
        assert_eq!(Mode::select(Some("off"), true), Mode::Off);
        assert_eq!(Mode::select(Some("display"), false), Mode::Display);
        assert_eq!(Mode::select(Some("detail"), false), Mode::Detail);
    }

    #[test]
    fn out_of_order_callbacks_are_matched_in_submission_order() {
        let mut q = DisplayTrace::new(Mode::Detail);
        let a = push(&mut q, 10, 0, true);
        let b = push(&mut q, 11, 133_000_000, false);
        a[0].store(100_000_000, Ordering::Release);
        for (word, ns) in b[1..].iter().zip([110_000_000, 115_000_000, 116_000_000,
                                             128_000_000, 140_000_000, 0]) {
            word.store(ns, Ordering::Release);
        }
        push(&mut q, 12, 150_000_000, false);
        push(&mut q, 13, 166_000_000, false);
        let later = &mut q.pending.back_mut().unwrap().ctx;
        later.cpu_gap = Some(Duration::from_millis(33));
        later.drawable = Some(Duration::from_millis(28));
        later.drawable_end_ns = Some(134_000_000);
        q.finish();
        assert_eq!((q.valid, q.adjacent.count, q.adjacent.ge30), (4, 3, 1));
        let event = &q.adjacent.worst[0];
        assert_eq!((event.prev, event.ctx.frame, event.plus2.unwrap().frame), (10, 11, 13));
        assert_eq!(event.phases.queue, Some(5_000_000));
        assert_eq!(event.phases.gpu, Some(1_000_000));
        assert_eq!(event.phases.gpu_display, Some(17_000_000));
        assert_eq!(event.phases.delivery, Some(7_000_000));
        assert_eq!((q.adjacent.drawable_plus2, q.end_near_display), (1, 1));
    }

    #[test]
    fn gap_keeps_the_original_hint_even_if_two_frames_later_we_are_recovering() {
        let mut q = DisplayTrace::new(Mode::Detail);
        push(&mut q, 1, 100_000_000, true);
        push(&mut q, 2, 133_330_000, false);
        q.pending.back_mut().unwrap().ctx.pace = Pace::Hinted;
        push(&mut q, 3, 150_000_000, false);
        push(&mut q, 4, 166_667_000, false);
        let later = &mut q.pending.back_mut().unwrap().ctx;
        later.pace = Pace::Resync;
        later.pressure = true;
        push(&mut q, 5, u64::MAX, false);
        push(&mut q, 6, 200_000_000, false);
        q.finish();
        assert_eq!((q.adjacent.count, q.adjacent.hinted, q.adjacent.hinted_ge30), (3, 1, 1));
        assert_eq!((q.bridged.ge30, q.bridged.hinted_ge30), (1, 0));
        let gap = &q.adjacent.worst[0];
        assert_eq!(gap.ctx.pace, Pace::Hinted);
        assert!(!gap.ctx.pressure);
        assert_eq!(gap.plus2.unwrap().pace, Pace::Resync);
        assert!(gap.plus2.unwrap().pressure);
    }

    #[test]
    fn reported_zero_unknown_and_interrupt_are_distinct() {
        let mut q = DisplayTrace::new(Mode::Display);
        push(&mut q, 1, 10_000_000, true);
        push(&mut q, 2, u64::MAX, false);
        push(&mut q, 3, 60_000_000, false);
        push(&mut q, 4, 0, false);
        push(&mut q, 5, 120_000_000, false);
        push(&mut q, 6, 160_000_000, false);
        push(&mut q, 7, 2_000_000_000, true);
        push(&mut q, 8, 2_016_000_000, false);
        push(&mut q, 9, 2_015_000_000, false);
        q.finish();
        assert_eq!((q.zero, q.tail, q.reversed, q.resets), (1, 1, 1, 2));
        assert_eq!((q.bridged.ge30, q.adjacent.ge30, q.adjacent.count), (1, 1, 2));
        assert_eq!(q.bridged.worst[0].prev, 1);
        assert_eq!(q.adjacent.worst[0].ctx.frame, 6);
        assert!(q.adjacent.worst[0].plus2.is_none());
        assert!(q.adjacent.worst[0].phases.queue.is_none());
        assert_eq!(q.total, q.valid + q.zero + q.expired + q.tail);
    }

    #[test]
    fn late_callback_cannot_overwrite_a_recycled_stamp() {
        let mut q = DisplayTrace::new(Mode::Detail);
        let held = push(&mut q, 1, 0, true);
        for i in 2..=WINDOW as u32 {
            push(&mut q, i, u64::from(i) * 16_000_000, false);
        }
        let next = push(&mut q, WINDOW as u32 + 1, 272_000_000, false);
        held[0].store(1, Ordering::Release);
        assert!(!Arc::ptr_eq(&held, &next));
        q.finish();
        assert_eq!((q.expired, q.reversed, q.adjacent.ge30), (1, 0, 0));
    }

    #[test]
    fn later_burst_keeps_its_own_worst_case_and_totals() {
        let mut q = DisplayTrace::new(Mode::Display);
        let mut shown = 1_000_000;
        for i in 0..=KEEP as u32 {
            push(&mut q, i + 1, shown, i == 0);
            shown += 33_000_000;
        }
        push(&mut q, KEEP as u32 + 2, shown + 50_000_000, false);
        q.finish();
        assert_eq!(q.adjacent.ge30, KEEP as u32 + 1);
        assert_eq!(q.adjacent.worst.len(), KEEP);
        assert_eq!(q.adjacent.worst.last().unwrap().ns, 83_000_000);
        assert_eq!(q.adjacent.ge50, 1);
    }

    #[test]
    fn recovery_misses_still_require_both_thresholds() {
        let ms = Duration::from_millis;
        assert_eq!(classify(ms(29), Some(ms(28))), Decision::ShortGap);
        assert_eq!(classify(ms(30), None), Decision::NoSample);
        assert_eq!(classify(ms(30), Some(ms(25))), Decision::Below26);
        assert_eq!(classify(ms(35), Some(ms(27))), Decision::Below80Pct);
        assert_eq!(classify(ms(35), Some(ms(28))), Decision::FirstMiss);
        assert_eq!(classify(ms(80), Some(ms(78))), Decision::Oversize);
    }
}
