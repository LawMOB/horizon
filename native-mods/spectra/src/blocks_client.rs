//! Client-side Xray data: resident chunks only, with bounded incremental work.
//! No terrain, lighting, chunk tickets or server state are changed.
use super::Game;
use crate::{chunk::Section, chunk_map::ChunkMap};
use horizon_world::registry::BlockStateId;
use mod_api::LevelRef;
use std::{
    cell::RefCell,
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet, BinaryHeap},
    sync::{Arc, Weak},
    time::{Duration, Instant},
};

type Key = (i32, i32);
const SECTIONS_PER_TICK: usize = 48;
const TIME_PER_TICK: Duration = Duration::from_micros(1_500);
const CACHE_LIMIT: usize = 16_384;
const OUTPUT_LIMIT: usize = 8_192;

struct Request {
    level: LevelRef,
    center: [f64; 3],
    range: u32,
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
    columns: BTreeMap<Key, Column>,
    queued: BTreeSet<Key>,
    queue: BinaryHeap<Reverse<(i64, i32, i32)>>,
    hit_count: usize,
    positions: Vec<[i32; 3]>,
    dirty: bool,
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
        if scan.center != key || scan.range != range {
            scan.move_center(key, range);
        }
        scan.requested = Some(Request { level, center, range });
        out.clear();
        out.extend_from_slice(&scan.positions);
    });
}

pub fn clear() {
    SCAN.with_borrow_mut(|scan| *scan = Scan::default());
}

pub(super) fn tick(game: &Game<'_>) {
    SCAN.with_borrow_mut(|scan| scan.tick(game));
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
        self.columns.clear();
        self.queue.clear();
        self.queued.clear();
        self.positions.clear();
        self.hit_count = 0;
        self.dirty = true;
    }

    fn move_center(&mut self, center: Key, range: u32) {
        self.center = center;
        self.range = range;
        self.synced = None;
        self.positions.clear();
        self.dirty = true;
        // Crossing a chunk border keeps the scan work for the overlapping
        // area, then reorders only pending columns around the new position.
        let outside: Vec<_> = self.columns.keys().copied()
            .filter(|&key| !in_range(key, center, range)).collect();
        for key in outside { self.remove(key); }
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
            self.dirty = true;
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
        self.dirty = true;
        self.enqueue(key);
        true
    }

    /// Drop stale results before scheduling the changed sections. Unchanged
    /// sections, including those already scanned this cycle, stay cached.
    fn touch(&mut self, chunks: &ChunkMap, key: Key) {
        if !in_range(key, self.center, self.range) { self.remove(key); return; }
        let Some(chunk) = chunks.get_chunk(key.0, key.1) else { self.remove(key); return; };
        let column = self.columns.entry(key).or_default();
        if column.sections.len() != chunk.sections.len() || column.min_y != chunk.min_y() {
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
                self.dirty |= !cached.hits.is_empty();
                cached.hits.clear();
                cached.source = Weak::new();
                needs_scan = true;
            }
        }
        if needs_scan { self.enqueue(key); }
    }

    fn tick(&mut self, game: &Game<'_>) {
        let Some(request) = self.requested.take() else { return; };
        if game.native_client_level() != Some(request.level) {
            *self = Self::default();
            return;
        }
        let registry = game.pack.assets.registry;
        let registry_id = std::ptr::from_ref(registry) as usize;
        if self.registry != registry_id {
            self.reset_columns();
            self.states = (0..registry.len()).map(|id| {
                registry.state(BlockStateId(id as u32))
                    .is_some_and(|state| self.selected.contains(state.name.as_str()))
            }).collect();
            self.registry = registry_id;
        }
        self.range = request.range;
        let chunks = &game.world.chunks;
        let now = chunks.touch_cursor();
        if self.synced != Some(now) {
            let touched = self.synced.and_then(|cursor| chunks.touched_since(cursor))
                .map(|keys| keys.copied().collect::<BTreeSet<_>>());
            match touched {
                Some(keys) => for key in keys { self.touch(chunks, key); },
                None => {
                    // Enumerate resident keys, never a range square (even
                    // for range 1000). A wrapped journal preserves unchanged
                    // section caches but removes absent and replaced data.
                    let absent: Vec<_> = self.columns.keys().copied()
                        .filter(|key| !chunks.contains_key(key)).collect();
                    for key in absent { self.remove(key); }
                    for &key in chunks.keys() { self.touch(chunks, key); }
                }
            }
            self.synced = Some(now);
        }

        let started = Instant::now();
        let mut remaining = SECTIONS_PER_TICK;
        while remaining > 0 {
            if started.elapsed() >= TIME_PER_TICK { break; }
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
            // A full cache leaves the section pending. It can be retried as
            // soon as an edited/unloaded column releases space.
            if !truncated { cached.source = Arc::downgrade(section); }
            self.dirty |= !cached.hits.is_empty();
            if truncated || column.sections.iter().zip(&chunk.sections)
                .any(|(c, s)| c.source.as_ptr() != Arc::as_ptr(s))
            { self.enqueue(key); }
        }
        if self.dirty {
            self.positions.clear();
            for column in self.columns.values() {
                for section in &column.sections { self.positions.extend_from_slice(&section.hits); }
            }
            let center = request.center;
            if self.positions.len() > OUTPUT_LIMIT {
                self.positions.select_nth_unstable_by(OUTPUT_LIMIT, |a, b| {
                    distance(*a, center).total_cmp(&distance(*b, center))
                });
                self.positions.truncate(OUTPUT_LIMIT);
            }
            self.positions.sort_unstable_by(|a, b| distance(*a, center).total_cmp(&distance(*b, center)));
            self.dirty = false;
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
}
