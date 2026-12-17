//! Client-side Xray data: resident chunks only, with bounded incremental work.
//! No terrain, lighting, chunk tickets or server state are changed.
use super::Game;
use crate::{chunk::Section, chunk_map::ChunkMap};
use horizon_world::registry::BlockStateId;
use mod_api::LevelRef;
use std::{
    cell::RefCell,
    cmp::{Ordering, Reverse},
    collections::{BTreeMap, BTreeSet, BinaryHeap, VecDeque},
    sync::{Arc, Weak},
    time::{Duration, Instant},
};

type Key = (i32, i32);
const SECTIONS_PER_TICK: usize = 48;
const COLUMNS_PER_TICK: usize = 256;
const TIME_PER_TICK: Duration = Duration::from_micros(1_500);
const CACHE_LIMIT: usize = 16_384;
const OUTPUT_LIMIT: usize = 8_192;

struct Request {
    level: LevelRef,
    center: [f64; 3],
    range: u32,
}

struct Reconcile {
    cursor: (u64, u64),
    keys: Vec<Key>,
    next: usize,
}

#[derive(PartialEq)]
struct Match {
    distance: f64,
    position: [i32; 3],
}
impl Eq for Match {}
impl Ord for Match {
    fn cmp(&self, other: &Self) -> Ordering {
        self.distance.total_cmp(&other.distance).then_with(|| self.position.cmp(&other.position))
    }
}
impl PartialOrd for Match {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> { Some(self.cmp(other)) }
}

#[derive(Default)]
struct CachedSection {
    // Weak references detect replacements without retaining chunk data or
    // forcing a deep copy when the game edits a section.
    source: Weak<Section>,
    hits: Vec<[i32; 3]>,
}

#[derive(Default)]
struct Column {
    sections: Vec<CachedSection>,
    next: usize,
    min_y: i32,
}

#[derive(Default)]
struct Scan {
    requested: Option<Request>,
    level: Option<LevelRef>,
    center: Key,
    range: u32,
    selected: BTreeSet<String>,
    states: Vec<bool>,
    registry: usize,
    synced: Option<(u64, u64)>,
    reconcile: Option<Reconcile>,
    // Retain resident keys outside the selection too: crossing a border only
    // schedules the entering strip, without resetting the chunk journal.
    resident: BTreeSet<Key>,
    entering: VecDeque<Key>,
    columns: BTreeMap<Key, Column>,
    queued: BTreeSet<Key>,
    queue: BinaryHeap<Reverse<(i64, i32, i32)>>,
    hit_count: usize,
    positions: Vec<[i32; 3]>,
    dirty: bool,
    nearest: Vec<Match>,
    unpacked: Vec<u32>,
}

thread_local! {
    static SCAN: RefCell<Scan> = RefCell::new(Scan::default());
}

/// Poll this tick, schedule the next one. A LevelRef prevents a previous
/// world or dimension from publishing markers while the next tick is pending.
pub fn request(
    level: LevelRef,
    center: [f64; 3],
    range: u32,
    selected: &BTreeSet<String>,
    out: &mut Vec<[i32; 3]>,
) {
    SCAN.with_borrow_mut(|scan| {
        if selected.is_empty() || !center.iter().all(|v| v.is_finite()) {
            *scan = Scan::default();
            out.clear();
            return;
        }
        let key = center_chunk(center);
        let range = range.clamp(3, 1000);
        if scan.level != Some(level) || scan.selected != *selected {
            *scan = Scan::default();
            scan.level = Some(level);
            scan.selected.clone_from(selected);
        }
        scan.requested = Some(Request { level, center, range });
        out.clear();
        // Maintenance is deferred to the bridge tick, under its deadline.
        if scan.center == key && scan.range == range {
            out.extend_from_slice(&scan.positions);
        }
    });
}

pub fn clear() {
    SCAN.with_borrow_mut(|scan| *scan = Scan::default());
}

pub(super) fn tick(game: &Game<'_>) {
    crate::spans::time("spectra_scan", || SCAN.with_borrow_mut(|scan| scan.tick(game)));
}

fn center_chunk(center: [f64; 3]) -> Key {
    ((center[0].floor() as i32).div_euclid(16),
        (center[2].floor() as i32).div_euclid(16))
}

fn chunk_distance(a: Key, b: Key) -> i64 {
    let x = i64::from(a.0) - i64::from(b.0);
    let z = i64::from(a.1) - i64::from(b.1);
    x * x + z * z
}

fn in_range(key: Key, center: Key, range: u32) -> bool {
    key.0.abs_diff(center.0) <= range && key.1.abs_diff(center.1) <= range
}

fn distance(pos: [i32; 3], center: [f64; 3]) -> f64 {
    pos.into_iter().zip(center).map(|(p, c)| (f64::from(p) + 0.5 - c).powi(2)).sum()
}

impl Scan {
    fn reset_columns(&mut self) {
        self.synced = None;
        self.reconcile = None;
        self.resident.clear();
        self.entering.clear();
        self.columns.clear();
        self.queue.clear();
        self.queued.clear();
        self.hit_count = 0;
        self.invalidate_output();
    }

    fn invalidate_output(&mut self) {
        self.positions.clear();
        self.nearest.clear();
        self.dirty = true;
    }

    fn move_center(&mut self, center: Key, range: u32) {
        let previous = (self.center, self.range);
        self.center = center;
        self.range = range;
        self.invalidate_output();
        // Keep overlapping section caches. Only pending scan priorities and
        // entering resident columns need updating, not the touch cursor.
        let outside: Vec<_> = self.columns.keys().copied()
            .filter(|&key| !in_range(key, center, range)).collect();
        for key in outside { self.remove(key); }
        self.entering.extend(self.resident.iter().copied().filter(|&key| {
            in_range(key, center, range) && !in_range(key, previous.0, previous.1)
        }));
        self.queue = self.queued.iter().map(|&(x, z)| {
            Reverse((chunk_distance((x, z), center), x, z))
        }).collect();
    }

    fn enqueue(&mut self, key: Key) {
        if self.queued.insert(key) {
            self.queue.push(Reverse((chunk_distance(key, self.center), key.0, key.1)));
        }
    }

    fn remove(&mut self, key: Key) {
        if let Some(column) = self.columns.remove(&key) {
            self.hit_count -= column.sections.iter().map(|s| s.hits.len()).sum::<usize>();
            self.invalidate_output();
        }
        // Heap entries are discarded on pop. The set is the authority.
        self.queued.remove(&key);
    }

    /// A nearer newly loaded column must not starve behind a full cache of
    /// farther markers. Evicted columns remain pending and can fill space
    /// again if nearby results disappear or move out of range.
    fn make_room(&mut self, next: Key) -> bool {
        let priority = chunk_distance(next, self.center);
        let farthest = self.columns.iter()
            .filter(|(_, column)| column.sections.iter().any(|s| !s.hits.is_empty()))
            .map(|(&key, _)| (chunk_distance(key, self.center), key))
            .filter(|(distance, _)| *distance > priority)
            .max();
        let Some((_, key)) = farthest else { return false; };
        let column = self.columns.get_mut(&key).expect("cached farthest column");
        for section in &mut column.sections {
            self.hit_count -= section.hits.len();
            section.hits.clear();
            section.source = Weak::new();
        }
        column.next = 0;
        self.invalidate_output();
        self.enqueue(key);
        true
    }

    /// Drop stale results before scheduling the changed sections. Unchanged
    /// sections, including those already scanned this cycle, stay cached.
    fn touch(&mut self, chunks: &ChunkMap, key: Key) {
        let Some(chunk) = chunks.get_chunk(key.0, key.1) else {
            self.resident.remove(&key);
            self.remove(key);
            return;
        };
        self.resident.insert(key);
        if !in_range(key, self.center, self.range) { self.remove(key); return; }
        let column = self.columns.entry(key).or_default();
        let mut invalidated = false;
        if column.sections.len() != chunk.sections.len() || column.min_y != chunk.min_y() {
            invalidated |= column.sections.iter().any(|section| !section.hits.is_empty());
            self.hit_count -= column.sections.iter().map(|s| s.hits.len()).sum::<usize>();
            column.sections.clear();
            column.sections.resize_with(chunk.sections.len(), CachedSection::default);
            column.min_y = chunk.min_y();
            column.next = 0;
            self.dirty = true;
        }
        let mut needs_scan = false;
        for (cached, section) in column.sections.iter_mut().zip(&chunk.sections) {
            if cached.source.as_ptr() != Arc::as_ptr(section) {
                self.hit_count -= cached.hits.len();
                invalidated |= !cached.hits.is_empty();
                cached.hits.clear();
                cached.source = Weak::new();
                needs_scan = true;
            }
        }
        if invalidated { self.invalidate_output(); }
        if needs_scan { self.enqueue(key); }
    }

    /// A partial replay records the exact cursor it reached. On journal wrap,
    /// snapshot only keys and reconcile their sections over subsequent ticks.
    fn synchronize(&mut self, chunks: &ChunkMap, started: Instant, mut columns: usize) -> bool {
        loop {
            if columns == 0 || started.elapsed() >= TIME_PER_TICK { return false; }
            if let Some(reconcile) = &mut self.reconcile {
                if let Some(&key) = reconcile.keys.get(reconcile.next) {
                    reconcile.next += 1;
                    columns -= 1;
                    self.touch(chunks, key);
                    continue;
                }
                self.synced = Some(reconcile.cursor);
                self.reconcile = None;
            }
            let now = chunks.touch_cursor();
            if self.synced == Some(now) { break; }
            if let Some(cursor) = self.synced
                && let Some(keys) = chunks.touched_since(cursor)
            {
                let mut cursor = cursor;
                for &key in keys {
                    if columns == 0 || started.elapsed() >= TIME_PER_TICK {
                        self.synced = Some(cursor);
                        return false;
                    }
                    columns -= 1;
                    self.touch(chunks, key);
                    cursor.1 += 1;
                }
                self.synced = Some(cursor);
            } else {
                let mut keys: Vec<_> = self.columns.keys().copied()
                    .filter(|key| !chunks.contains_key(key)).collect();
                keys.extend(chunks.keys().copied());
                self.resident.clear();
                self.reconcile = Some(Reconcile { cursor: now, keys, next: 0 });
                self.invalidate_output();
            }
        }
        while let Some(key) = self.entering.pop_front() {
            if columns == 0 || started.elapsed() >= TIME_PER_TICK {
                self.entering.push_front(key);
                return false;
            }
            columns -= 1;
            self.touch(chunks, key);
        }
        true
    }

    /// Publish one current snapshot atomically so edits cannot keep restarting
    /// it. Work is capped at CACHE_LIMIT hits and OUTPUT_LIMIT sorted results;
    /// distances are computed once rather than on every comparator call. This
    /// bounded operation can overrun the soft deadline and is timed separately.
    fn publish(&mut self, center: [f64; 3]) {
        self.nearest.clear();
        for column in self.columns.values() {
            for section in &column.sections {
                self.nearest.extend(section.hits.iter().map(|&position| Match {
                    distance: distance(position, center), position,
                }));
            }
        }
        if self.nearest.len() > OUTPUT_LIMIT {
            self.nearest.select_nth_unstable(OUTPUT_LIMIT);
            self.nearest.truncate(OUTPUT_LIMIT);
        }
        self.nearest.sort_unstable();
        self.positions.clear();
        self.positions.extend(self.nearest.iter().map(|hit| hit.position));
        self.dirty = false;
    }

    fn tick(&mut self, game: &Game<'_>) {
        // Shared soft deadline; checked between registry entries, columns,
        // complete sections; bounded publication is atomic and may overrun.
        let started = Instant::now();
        let Some(request) = self.requested.take() else { return; };
        if game.native_client_level() != Some(request.level) {
            *self = Self::default();
            return;
        }
        let center = center_chunk(request.center);
        if self.center != center || self.range != request.range {
            self.move_center(center, request.range);
        }
        let registry = game.pack.assets.registry;
        let registry_id = std::ptr::from_ref(registry) as usize;
        if self.registry != registry_id {
            self.reset_columns();
            self.states.clear();
            self.registry = registry_id;
        }
        while self.states.len() < registry.len() {
            if started.elapsed() >= TIME_PER_TICK { return; }
            let selected = registry.state(BlockStateId(self.states.len() as u32))
                .is_some_and(|state| self.selected.contains(state.name.as_str()));
            self.states.push(selected);
        }
        let chunks = &game.world.chunks;
        if !self.synchronize(chunks, started, COLUMNS_PER_TICK) {
            // Remaining journal entries may invalidate previous output.
            self.dirty = true;
            self.positions.clear();
            return;
        }
        let mut remaining = SECTIONS_PER_TICK;
        while remaining > 0 {
            // Reserve part of the same deadline for publication.
            if started.elapsed() >= TIME_PER_TICK / 2 { break; }
            let Some(Reverse((_, x, z))) = self.queue.pop() else { break; };
            let key = (x, z);
            if !self.queued.remove(&key) { continue; }
            let Some(chunk) = chunks.get_chunk(x, z) else { self.remove(key); continue; };
            let Some(column) = self.columns.get(&key) else { continue; };
            let n = column.sections.len();
            let pending = (0..n).map(|offset| (column.next + offset) % n)
                .find(|&i| column.sections[i].source.as_ptr() != Arc::as_ptr(&chunk.sections[i]));
            let Some(i) = pending else { continue; };
            if self.hit_count >= CACHE_LIMIT && !self.make_room(key) {
                self.enqueue(key);
                break;
            }
            let column = self.columns.get_mut(&key).expect("pending column");
            remaining -= 1;
            column.next = (i + 1) % n;
            let cached = &mut column.sections[i];
            let section = &chunk.sections[i];
            self.hit_count -= cached.hits.len();
            self.dirty |= !cached.hits.is_empty();
            cached.hits.clear();
            let selected = &self.states;
            let matches = |id: u32| selected.get(id as usize).copied().unwrap_or(false);
            let mut truncated = false;
            if section.blocks.maybe_has(matches) {
                self.unpacked.resize(4096, 0);
                section.unpack(self.unpacked.as_mut_slice().try_into().expect("section scratch size"));
                let x0 = x.saturating_mul(16);
                let z0 = z.saturating_mul(16);
                let y0 = chunk.min_y() + i as i32 * 16;
                for (index, &state) in self.unpacked.iter().enumerate() {
                    if !matches(state) { continue; }
                    if self.hit_count == CACHE_LIMIT { truncated = true; break; }
                    cached.hits.push([
                        x0.saturating_add((index & 15) as i32),
                        y0 + (index >> 8) as i32,
                        z0.saturating_add(((index >> 4) & 15) as i32),
                    ]);
                    self.hit_count += 1;
                }
            }
            // A full cache leaves this section pending until room is available.
            if !truncated { cached.source = Arc::downgrade(section); }
            self.dirty |= !cached.hits.is_empty();
            if truncated || column.sections.iter().zip(&chunk.sections)
                .any(|(c, s)| c.source.as_ptr() != Arc::as_ptr(s))
            { self.enqueue(key); }
        }
        if self.dirty && started.elapsed() < TIME_PER_TICK {
            crate::spans::time("spectra_publish", || self.publish(request.center));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk::Chunk;

    fn chunk() -> Arc<Chunk> {
        Arc::new(Chunk::empty(0, 0))
    }

    #[test]
    fn changed_and_unloaded_chunks_drop_stale_markers() {
        let mut chunks = ChunkMap::default();
        chunks.insert((0, 0), chunk());
        let mut scan = Scan { range: 3, ..Scan::default() };
        scan.touch(&chunks, (0, 0));
        let n = chunks.get_chunk(0, 0).unwrap().sections.len();
        assert_eq!(scan.columns[&(0, 0)].sections.len(), n);
        assert!(scan.queued.contains(&(0, 0)));
        let section = chunks.get_chunk(0, 0).unwrap().sections[0].clone();
        let cached = &mut scan.columns.get_mut(&(0, 0)).unwrap().sections[0];
        cached.source = Arc::downgrade(&section);
        cached.hits.push([0, 0, 0]);
        scan.hit_count = 1;
        scan.queued.clear();
        scan.queue.clear();
        // A light-only chunk touch retains the same section snapshot.
        scan.touch(&chunks, (0, 0));
        assert_eq!(scan.hit_count, 1);
        // A changed section pointer loses its old match immediately.
        let changed = Arc::make_mut(chunks.get_mut(&(0, 0)).unwrap());
        changed.sections[0] = Arc::new(Section::default());
        scan.touch(&chunks, (0, 0));
        assert_eq!(scan.hit_count, 0);
        assert!(scan.columns[&(0, 0)].sections[0].hits.is_empty());
        chunks.remove(&(0, 0));
        scan.touch(&chunks, (0, 0));
        assert!(scan.columns.is_empty());
        assert!(!scan.queued.contains(&(0, 0)));
    }

    #[test]
    fn moving_between_chunks_preserves_overlap_and_discards_outside() {
        let mut chunks = ChunkMap::default();
        chunks.insert((0, 0), chunk());
        chunks.insert((-3, 0), Arc::new(Chunk::empty(-3, 0)));
        let mut scan = Scan { range: 3, ..Scan::default() };
        scan.touch(&chunks, (0, 0));
        scan.touch(&chunks, (-3, 0));
        scan.move_center((1, 0), 3);
        assert!(scan.columns.contains_key(&(0, 0)));
        assert!(!scan.columns.contains_key(&(-3, 0)));
        assert_eq!(center_chunk([-0.01, 0.0, -16.01]), (-1, -2));
        assert_eq!(center_chunk([16.0, 0.0, 0.0]), (1, 0));
        assert!(in_range((1000, -1000), (0, 0), 1000));
        assert!(!in_range((1001, 0), (0, 0), 1000));
    }

    #[test]
    fn closer_loaded_column_can_replace_far_markers_at_capacity() {
        let mut scan = Scan { range: 1000, ..Scan::default() };
        let mut far = Column::default();
        far.sections.push(CachedSection {
            source: Weak::new(), hits: vec![[160, 0, 0]; CACHE_LIMIT],
        });
        scan.columns.insert((10, 0), far);
        scan.hit_count = CACHE_LIMIT;
        assert!(scan.make_room((1, 0)));
        assert_eq!(scan.hit_count, 0);
        assert!(scan.queued.contains(&(10, 0)));
        let mut near = Column::default();
        near.sections.push(CachedSection {
            source: Weak::new(), hits: vec![[16, 0, 0]; CACHE_LIMIT],
        });
        scan.columns.insert((1, 0), near);
        scan.hit_count = CACHE_LIMIT;
        assert!(!scan.make_room((10, 0)));
        assert_eq!(scan.hit_count, CACHE_LIMIT);
    }

    #[test]
    fn border_move_keeps_touch_cursor_and_discovers_loaded_entering_column() {
        let mut chunks = ChunkMap::default();
        for x in [-3, 0, 4] { chunks.insert((x, 0), Arc::new(Chunk::empty(x, 0))); }
        let mut scan = Scan { range: 3, ..Scan::default() };
        for x in [-3, 0, 4] { scan.touch(&chunks, (x, 0)); }
        let cursor = chunks.touch_cursor();
        scan.synced = Some(cursor);
        scan.move_center((1, 0), 3);
        assert_eq!(scan.synced, Some(cursor));
        assert!(scan.columns.contains_key(&(0, 0)));
        assert!(!scan.columns.contains_key(&(-3, 0)));
        for _ in 0..100 {
            if scan.synchronize(&chunks, Instant::now(), COLUMNS_PER_TICK) { break; }
        }
        assert!(scan.columns.contains_key(&(4, 0)));
        assert!(scan.queued.contains(&(4, 0)));
        assert_eq!(scan.synced, Some(cursor));
    }

    #[test]
    fn journal_replay_yields_and_resumes_without_skipping_or_exceeding_quota() {
        let mut chunks = ChunkMap::default();
        let cursor = chunks.touch_cursor();
        for x in 0..600 { chunks.insert((x, 0), Arc::new(Chunk::empty(x, 0))); }
        let mut scan = Scan { range: 1000, synced: Some(cursor), ..Scan::default() };
        assert!(!scan.synchronize(&chunks, Instant::now(), COLUMNS_PER_TICK));
        assert!(scan.synced.unwrap().1 - cursor.1 <= COLUMNS_PER_TICK as u64);
        for _ in 0..1000 {
            let before = scan.synced.unwrap();
            let done = scan.synchronize(&chunks, Instant::now(), COLUMNS_PER_TICK);
            assert!(scan.synced.unwrap().1 - before.1 <= COLUMNS_PER_TICK as u64);
            if done { break; }
        }
        assert_eq!(scan.synced, Some(chunks.touch_cursor()));
        assert_eq!(scan.columns.len(), 600);
        assert_eq!(scan.resident.len(), 600);
        assert_eq!(scan.queued.len(), 600);
    }

    #[test]
    fn publication_selects_and_orders_nearest_matches() {
        let mut scan = Scan { dirty: true, ..Scan::default() };
        let hits: Vec<_> = (0..9000).rev().map(|x| [x, 0, 0]).collect();
        scan.columns.insert((0, 0), Column {
            sections: vec![CachedSection { source: Weak::new(), hits }],
            ..Column::default()
        });
        scan.publish([0.5; 3]);
        let expected: Vec<_> = (0..8192).map(|x| [x, 0, 0]).collect();
        assert_eq!(scan.positions, expected);
    }

    #[test]
    fn repeated_section_edits_publish_current_hits_without_stale_markers_or_starvation() {
        let mut chunks = ChunkMap::default();
        chunks.insert((0, 0), chunk());
        let mut scan = Scan { range: 3, ..Scan::default() };
        for x in 0..20 {
            Arc::make_mut(chunks.get_mut(&(0, 0)).unwrap()).sections[0] = Arc::new(Section::default());
            scan.touch(&chunks, (0, 0));
            assert!(scan.positions.is_empty());
            let section = &chunks.get_chunk(0, 0).unwrap().sections[0];
            let cached = &mut scan.columns.get_mut(&(0, 0)).unwrap().sections[0];
            cached.source = Arc::downgrade(section);
            cached.hits.push([x, 0, 0]);
            scan.hit_count = 1;
            scan.publish([0.0; 3]);
            assert_eq!(scan.positions, vec![[x, 0, 0]]);
        }
    }
}
