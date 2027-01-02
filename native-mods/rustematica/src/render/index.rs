//! Пространственный кэш блоков размещения для быстрого рендера больших схем.
//!
//! Кэш строится один раз на размещение (по неизменяемой `Arc<Schematic>`) и
//! хранит не-воздушные блоки в координатах схемы, разбитые на секции 16×16×16.
//! Во время кадра опрашиваются только секции рядом с камерой, а число
//! кандидатов ограничивается бюджетами кадра (instances/quads/lines).

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};
use std::sync::Arc;

use crate::placement::placement::Placement;
use crate::schematic::litematic::Schematic;
use crate::schematic::palette::PaletteEntry;
use crate::schematic::transform::{LocalBlockPos, Mirror, Rotation};

/// Идентификатор содержимого схемы, для которого построен индекс.
///
/// Включает указатели на контейнеры (быстрое обнаружение замены/переаллокации)
/// и дешёвый тег содержимого (палитры, позиции/размеры регионов, массив блоков),
/// чтобы правки схемы на месте тоже инвалидировали индекс.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RenderIndexKey {
    schematic_ptr: usize,
    regions_ptr: usize,
    regions_len: usize,
    block_count: usize,
    revision: u64,
    content_tag: u64,
}

fn hash_int(hash: &mut u64, value: i64) {
    for &byte in &value.to_le_bytes() {
        *hash ^= byte as u64;
        *hash = hash.wrapping_mul(0x100_0000_01b3);
    }
}

fn schematic_content_tag(schematic: &Schematic) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    hash_int(&mut hash, schematic.regions.len() as i64);
    for region in &schematic.regions {
        hash_int(&mut hash, region.position.x as i64);
        hash_int(&mut hash, region.position.y as i64);
        hash_int(&mut hash, region.position.z as i64);
        hash_int(&mut hash, region.size.x as i64);
        hash_int(&mut hash, region.size.y as i64);
        hash_int(&mut hash, region.size.z as i64);
        hash_int(&mut hash, region.blocks.len() as i64);
        hash_int(&mut hash, region.blocks.as_ptr() as usize as i64);
        hash_int(&mut hash, region.block_count as i64);
        hash_int(&mut hash, region.revision as i64);
        hash_int(&mut hash, region.palette.len() as i64);
    }
    hash
}

impl RenderIndexKey {
    /// Ключ для размещения (меняется при замене `Arc<Schematic>` или правке схемы).
    pub fn for_placement(placement: &Placement) -> Self {
        let schematic = &placement.schematic;
        Self {
            schematic_ptr: Arc::as_ptr(schematic) as usize,
            regions_ptr: schematic.regions.as_ptr() as usize,
            regions_len: schematic.regions.len(),
            block_count: schematic.total_block_count(),
            revision: schematic.revision,
            content_tag: schematic_content_tag(schematic),
        }
    }
}

/// Блок внутри секции: смещение 0..15 по каждой оси + индекс состояния.
/// Camera clip-space test for ghost blocks, built from the frame's camera-relative
/// view and projection matrices. Blocks behind the camera or outside the screen
/// bounds are skipped before they enter the nearest-block heap.
#[derive(Clone, Copy, Debug)]
pub struct ViewFrustum {
    camera: [f64; 3],
    clip: [f32; 16],
}

impl ViewFrustum {
    /// `view` and `projection` are column-major 4×4 matrices from
    /// `mod_api::Camera` (`view` is camera-relative).
    pub fn new(camera: [f64; 3], view: &[f32; 16], projection: &[f32; 16]) -> Self {
        let mut clip = [0.0f32; 16];
        for col in 0..4 {
            for row in 0..4 {
                let mut sum = 0.0f32;
                for k in 0..4 {
                    sum += projection[k * 4 + row] * view[col * 4 + k];
                }
                clip[col * 4 + row] = sum;
            }
        }
        Self { camera, clip }
    }

    #[inline]
    pub fn contains_block(&self, wx: i32, wy: i32, wz: i32) -> bool {
        let x = (wx as f64 + 0.5 - self.camera[0]) as f32;
        let y = (wy as f64 + 0.5 - self.camera[1]) as f32;
        let z = (wz as f64 + 0.5 - self.camera[2]) as f32;
        let m = &self.clip;
        let cx = m[0] * x + m[4] * y + m[8] * z + m[12];
        let cy = m[1] * x + m[5] * y + m[9] * z + m[13];
        let cw = m[3] * x + m[7] * y + m[11] * z + m[15];
        if !cw.is_finite() || cw <= 0.0 {
            return false;
        }
        // Small margin covers block extents and avoids popping at the screen edges.
        const MARGIN: f32 = 1.2;
        cx.abs() <= cw * MARGIN && cy.abs() <= cw * MARGIN
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SectionBlock {
    pub ox: u8,
    pub oy: u8,
    pub oz: u8,
    pub state_id: u32,
}

/// Кандидат на отрисовку, возвращённый пространственным запросом.
#[derive(Clone, Copy, Debug)]
pub struct IndexedCandidate<T: Copy> {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub state_id: u32,
    pub dist2: f64,
    pub meta: T,
}

/// Пространственный индекс не-воздушных блоков размещения в координатах схемы.
pub struct PlacementRenderIndex {
    /// Уникальные строки состояний блоков (индекс — `state_id`).
    pub states: Vec<Arc<str>>,
    /// Секции 16×16×16 (ключ — координаты секции в координатах схемы).
    pub sections: HashMap<(i32, i32, i32), Vec<SectionBlock>>,
    /// Общее количество проиндексированных блоков.
    pub block_count: usize,
}

impl PlacementRenderIndex {
    /// Построить индекс по всем не-воздушным блокам размещения (без фильтра слоёв).
    pub fn build(placement: &Placement) -> Self {
        let mut states: Vec<Arc<str>> = Vec::new();
        let mut state_ids: HashMap<String, u32> = HashMap::new();
        let mut entry_states: HashMap<usize, u32> = HashMap::new();
        let mut sections: HashMap<(i32, i32, i32), Vec<SectionBlock>> = HashMap::new();
        let mut block_count = 0usize;

        for block in placement.iter_blocks_unfiltered() {
            let entry_key = block.entry as *const PaletteEntry as usize;
            let state_id = if let Some(&id) = entry_states.get(&entry_key) {
                id
            } else {
                let text = block.entry.state_string();
                let id = if let Some(&id) = state_ids.get(&text) {
                    id
                } else {
                    let id = states.len() as u32;
                    states.push(Arc::from(text.as_str()));
                    state_ids.insert(text, id);
                    id
                };
                entry_states.insert(entry_key, id);
                id
            };
            let s = block.schematic;
            let section_key = (s.x >> 4, s.y >> 4, s.z >> 4);
            sections.entry(section_key).or_default().push(SectionBlock {
                ox: (s.x & 15) as u8,
                oy: (s.y & 15) as u8,
                oz: (s.z & 15) as u8,
                state_id,
            });
            block_count += 1;
        }

        Self {
            states,
            sections,
            block_count,
        }
    }

    /// Найти до `limit` ближайших к камере блоков в радиусе `view_distance`.
    ///
    /// `classify` получает мировые координаты и `state_id`; `None` исключает
    /// блок (фильтр слоёв/стиля/сравнения уже применён к секции или здесь).
    pub fn collect_nearest<T: Copy>(
        &self,
        placement: &Placement,
        camera: [f64; 3],
        view_distance: f64,
        player_world_y: Option<i32>,
        limit: usize,
        mut classify: impl FnMut(i32, i32, i32, u32) -> Option<T>,
    ) -> Vec<IndexedCandidate<T>> {
        if limit == 0 || self.sections.is_empty() {
            return Vec::new();
        }
        let view_dist2 = view_distance * view_distance;
        let transform = placement.transform();
        let identity = transform.rotation == Rotation::R0 && transform.mirror == Mirror::None;
        let inverse = transform.inverse();
        let origin = placement.origin;

        // Мировая AABB вокруг камеры -> локальная AABB схемы.
        let pad = view_distance + 1.0;
        let world_min = [
            (camera[0] - pad).floor() as i32,
            (camera[1] - pad).floor() as i32,
            (camera[2] - pad).floor() as i32,
        ];
        let world_max = [
            (camera[0] + pad).ceil() as i32,
            (camera[1] + pad).ceil() as i32,
            (camera[2] + pad).ceil() as i32,
        ];
        let mut local_min = [i32::MAX; 3];
        let mut local_max = [i32::MIN; 3];
        for &wx in &[world_min[0], world_max[0]] {
            for &wy in &[world_min[1], world_max[1]] {
                for &wz in &[world_min[2], world_max[2]] {
                    let local = inverse.transform(LocalBlockPos::new(
                        wx.saturating_sub(origin.x),
                        wy.saturating_sub(origin.y),
                        wz.saturating_sub(origin.z),
                    ));
                    let values = [local.x, local.y, local.z];
                    for axis in 0..3 {
                        local_min[axis] = local_min[axis].min(values[axis]);
                        local_max[axis] = local_max[axis].max(values[axis]);
                    }
                }
            }
        }

        let min_schematic_y = placement.schematic.bounds().map(|b| b.1).unwrap_or(0);
        let (layer_min_sy, layer_max_sy) =
            placement.schematic_y_range(player_world_y, min_schematic_y);

        let sx0 = local_min[0] >> 4;
        let sx1 = local_max[0] >> 4;
        let sy0 = local_min[1] >> 4;
        let sy1 = local_max[1] >> 4;
        let sz0 = local_min[2] >> 4;
        let sz1 = local_max[2] >> 4;

        let mut pending: Vec<(f64, (i32, i32, i32))> = Vec::new();
        for sy in sy0..=sy1 {
            let sec_min_y = sy.saturating_mul(16);
            let sec_max_y = sec_min_y.saturating_add(15);
            if sec_max_y < layer_min_sy || sec_min_y > layer_max_sy {
                continue;
            }
            for sz in sz0..=sz1 {
                for sx in sx0..=sx1 {
                    let key = (sx, sy, sz);
                    if !self.sections.contains_key(&key) {
                        continue;
                    }
                    let bx = sx.saturating_mul(16);
                    let by = sy.saturating_mul(16);
                    let bz = sz.saturating_mul(16);
                    let (tmin_x, tmin_y, tmin_z, tmax_x, tmax_y, tmax_z) =
                        transform.transform_bounds((
                            bx,
                            by,
                            bz,
                            bx.saturating_add(15),
                            by.saturating_add(15),
                            bz.saturating_add(15),
                        ));
                    let min_x = origin.x.saturating_add(tmin_x) as f64 + 0.5;
                    let min_y = origin.y.saturating_add(tmin_y) as f64 + 0.5;
                    let min_z = origin.z.saturating_add(tmin_z) as f64 + 0.5;
                    let max_x = origin.x.saturating_add(tmax_x) as f64 + 0.5;
                    let max_y = origin.y.saturating_add(tmax_y) as f64 + 0.5;
                    let max_z = origin.z.saturating_add(tmax_z) as f64 + 0.5;
                    let dx = if camera[0] < min_x {
                        min_x - camera[0]
                    } else if camera[0] > max_x {
                        camera[0] - max_x
                    } else {
                        0.0
                    };
                    let dy = if camera[1] < min_y {
                        min_y - camera[1]
                    } else if camera[1] > max_y {
                        camera[1] - max_y
                    } else {
                        0.0
                    };
                    let dz = if camera[2] < min_z {
                        min_z - camera[2]
                    } else if camera[2] > max_z {
                        camera[2] - max_z
                    } else {
                        0.0
                    };
                    let dist2 = dx * dx + dy * dy + dz * dz;
                    if dist2 <= view_dist2 {
                        pending.push((dist2, key));
                    }
                }
            }
        }
        pending.sort_by(|a, b| {
            a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1))
        });

        let mut heap: BinaryHeap<HeapItem<T>> = BinaryHeap::with_capacity(limit.min(65_536) + 1);
        for (section_dist2, key) in pending {
            if heap.len() >= limit {
                if let Some(worst) = heap.peek() {
                    if section_dist2 > worst.dist2 {
                        break;
                    }
                }
            }
            let Some(blocks) = self.sections.get(&key) else {
                continue;
            };
            let base_x = key.0.saturating_mul(16);
            let base_y = key.1.saturating_mul(16);
            let base_z = key.2.saturating_mul(16);
            for block in blocks {
                let sy = base_y + block.oy as i32;
                if sy < layer_min_sy || sy > layer_max_sy {
                    continue;
                }
                let sx = base_x + block.ox as i32;
                let sz = base_z + block.oz as i32;
                let (tx, ty, tz) = if identity {
                    (sx, sy, sz)
                } else {
                    let t = transform.transform(LocalBlockPos::new(sx, sy, sz));
                    (t.x, t.y, t.z)
                };
                let wx = origin.x.saturating_add(tx);
                let wy = origin.y.saturating_add(ty);
                let wz = origin.z.saturating_add(tz);
                let dx = wx as f64 + 0.5 - camera[0];
                let dy = wy as f64 + 0.5 - camera[1];
                let dz = wz as f64 + 0.5 - camera[2];
                let dist2 = dx * dx + dy * dy + dz * dz;
                if dist2 > view_dist2 {
                    continue;
                }
                if heap.len() >= limit {
                    if let Some(worst) = heap.peek() {
                        if dist2 > worst.dist2 {
                            continue;
                        }
                    }
                }
                let Some(meta) = classify(wx, wy, wz, block.state_id) else {
                    continue;
                };
                let item = HeapItem {
                    dist2,
                    x: wx,
                    y: wy,
                    z: wz,
                    state_id: block.state_id,
                    meta,
                };
                if heap.len() < limit {
                    heap.push(item);
                } else if let Some(worst) = heap.peek() {
                    if item.compare_key() < worst.compare_key() {
                        heap.pop();
                        heap.push(item);
                    }
                }
            }
        }

        let mut result: Vec<IndexedCandidate<T>> = heap
            .into_vec()
            .into_iter()
            .map(|item| IndexedCandidate {
                x: item.x,
                y: item.y,
                z: item.z,
                state_id: item.state_id,
                dist2: item.dist2,
                meta: item.meta,
            })
            .collect();
        result.sort_by(|a, b| {
            a.dist2
                .total_cmp(&b.dist2)
                .then_with(|| (a.x, a.y, a.z, a.state_id).cmp(&(b.x, b.y, b.z, b.state_id)))
        });
        result
    }
}

#[derive(Clone, Copy)]
struct HeapItem<T: Copy> {
    dist2: f64,
    x: i32,
    y: i32,
    z: i32,
    state_id: u32,
    meta: T,
}

impl<T: Copy> HeapItem<T> {
    fn compare_key(&self) -> (f64, i32, i32, i32, u32) {
        (self.dist2, self.x, self.y, self.z, self.state_id)
    }
}

impl<T: Copy> PartialEq for HeapItem<T> {
    fn eq(&self, other: &Self) -> bool {
        self.dist2.total_cmp(&other.dist2) == Ordering::Equal
            && self.x == other.x
            && self.y == other.y
            && self.z == other.z
            && self.state_id == other.state_id
    }
}

impl<T: Copy> Eq for HeapItem<T> {}

impl<T: Copy> PartialOrd for HeapItem<T> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl<T: Copy> Ord for HeapItem<T> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.dist2
            .total_cmp(&other.dist2)
            .then_with(|| (self.x, self.y, self.z, self.state_id).cmp(&(other.x, other.y, other.z, other.state_id)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::placement::placement::{LayerMode, Placement};
    use crate::schematic::litematic::Schematic;
    use crate::schematic::palette::{Palette, PaletteEntry};
    use crate::schematic::region::RegionInfo;
    use crate::schematic::transform::{LocalBlockPos, Mirror, Rotation};
    use std::collections::HashSet;

    fn placement_with_ids(size: LocalBlockPos, ids: &[u32]) -> Placement {
        let mut palette = Palette::new();
        palette.add(PaletteEntry::new("minecraft:air".into(), vec![]));
        palette.add(PaletteEntry::new("minecraft:stone".into(), vec![]));
        let region = RegionInfo::from_ids(
            "Main".into(),
            LocalBlockPos::new(0, 0, 0),
            size,
            palette,
            ids,
        )
        .unwrap();
        let schematic = Arc::new(Schematic::from_regions("Test", vec![region]));
        Placement::new(schematic, LocalBlockPos::new(0, 64, 0))
    }

    #[test]
    fn index_collects_nearest_blocks_within_budget_and_distance() {
        // 20x1x20 solid platform: 400 stone blocks.
        let ids = vec![1u32; 20 * 20];
        let placement = placement_with_ids(LocalBlockPos::new(20, 1, 20), &ids);
        let index = PlacementRenderIndex::build(&placement);
        assert_eq!(index.block_count, 400);
        assert_eq!(index.states.len(), 1);
        assert_eq!(&*index.states[0], "minecraft:stone");

        let camera = [0.5, 64.5, 0.5];
        let nearest = index.collect_nearest(&placement, camera, 96.0, Some(64), 25, |_, _, _, _| {
            Some(())
        });
        assert_eq!(nearest.len(), 25);
        // Все выбранные блоки — действительно ближайшие: дистанции не убывают.
        for pair in nearest.windows(2) {
            assert!(pair[0].dist2 <= pair[1].dist2);
        }
        let selected: HashSet<(i32, i32, i32)> =
            nearest.iter().map(|c| (c.x, c.y, c.z)).collect();
        assert!(selected.contains(&(0, 64, 0)));
        assert!(selected.contains(&(1, 64, 0)));
        assert!(selected.contains(&(0, 64, 1)));
        // Дальний угол (19,64,19) не попадает в 25 ближайших.
        assert!(!selected.contains(&(19, 64, 19)));

        // Вне радиуса — пусто.
        let far = index.collect_nearest(
            &placement,
            [1000.0, 1000.0, 1000.0],
            16.0,
            Some(64),
            100,
            |_, _, _, _| Some(()),
        );
        assert!(far.is_empty());
    }

    #[test]
    fn index_respects_layers_transform_and_origin_without_rebuild() {
        // 2x3x2 region: all stone.
        let ids = vec![1u32; 2 * 3 * 2];
        let mut placement = placement_with_ids(LocalBlockPos::new(2, 3, 2), &ids);
        let index = PlacementRenderIndex::build(&placement);
        assert_eq!(index.block_count, 12);

        placement.layer_mode = LayerMode::Single { layer: 1 };
        let layer_cells = index.collect_nearest(
            &placement,
            [1.0, 66.0, 1.0],
            10.0,
            Some(65),
            100,
            |_, _, _, _| Some(()),
        );
        assert_eq!(layer_cells.len(), 4);
        assert!(layer_cells.iter().all(|c| c.y == 65));

        // Смена origin не требует перестройки индекса.
        placement.origin = LocalBlockPos::new(30, 70, -10);
        placement.layer_mode = LayerMode::All;
        let moved = index.collect_nearest(
            &placement,
            [31.0, 71.0, -9.0],
            10.0,
            Some(70),
            100,
            |_, _, _, _| Some(()),
        );
        assert_eq!(moved.len(), 12);
        assert!(moved.iter().all(|c| (30..=31).contains(&c.x)));
        assert!(moved.iter().all(|c| (70..=72).contains(&c.y)));
        assert!(moved.iter().all(|c| (-10..=-9).contains(&c.z)));

        // Поворот и отражение: координаты совпадают с итератором размещения.
        for rotation in [Rotation::R0, Rotation::R90, Rotation::R180, Rotation::R270] {
            for mirror in [Mirror::None, Mirror::X, Mirror::Z, Mirror::XZ] {
                placement.origin = LocalBlockPos::new(5, 60, 7);
                placement.rotation = rotation;
                placement.mirror = mirror;
                let mut expected: HashSet<(i32, i32, i32)> = HashSet::new();
                for block in placement.iter_blocks(Some(60)) {
                    expected.insert((block.world.x, block.world.y, block.world.z));
                }
                let got: HashSet<(i32, i32, i32)> = index
                    .collect_nearest(
                        &placement,
                        [6.0, 61.0, 8.0],
                        100.0,
                        Some(60),
                        100,
                        |_, _, _, _| Some(()),
                    )
                    .into_iter()
                    .map(|c| (c.x, c.y, c.z))
                    .collect();
                assert_eq!(got, expected, "{rotation:?} {mirror:?}");
            }
        }
    }

    #[test]
    #[ignore]
    fn bench_large_index_and_collection() {
        use std::time::Instant;
        // 128x64x128 solid = 1,048,576 blocks.
        let size = LocalBlockPos::new(128, 64, 128);
        let ids = vec![1u32; 128 * 64 * 128];
        let t0 = Instant::now();
        let placement = placement_with_ids(size, &ids);
        println!("setup ids: {:?}", t0.elapsed());
        let t0 = Instant::now();
        let index = PlacementRenderIndex::build(&placement);
        println!("build 1M solid: {:?} sections={} blocks={}", t0.elapsed(), index.sections.len(), index.block_count);
        let camera = [64.0, 96.0, 64.0];
        let t0 = Instant::now();
        let mut total = 0usize;
        for _ in 0..20 {
            let got = index.collect_nearest(&placement, camera, 96.0, Some(64), 16_384, |_,_,_,_| Some(()));
            total += got.len();
        }
        println!("collect 20x (1M solid, limit 16k): {:?} total={}", t0.elapsed(), total);
        // Sparse huge: 256x32x256 volume = 2,097,152 cells with 1/32 filled.
        let mut sparse = vec![0u32; 256 * 32 * 256];
        for i in (0..sparse.len()).step_by(32) { sparse[i] = 1; }
        let sparse_placement = placement_with_ids(LocalBlockPos::new(256, 32, 256), &sparse);
        let t0 = Instant::now();
        let sparse_index = PlacementRenderIndex::build(&sparse_placement);
        println!("build 2M cells sparse: {:?} blocks={}", t0.elapsed(), sparse_index.block_count);
    }

    #[test]
    fn index_key_changes_after_in_place_edit() {
        let ids = vec![1u32; 2];
        let mut placement = placement_with_ids(LocalBlockPos::new(2, 1, 1), &ids);
        let key_before = RenderIndexKey::for_placement(&placement);
        let schematic = Arc::make_mut(&mut placement.schematic);
        let dirt = PaletteEntry::new("minecraft:dirt".into(), vec![]);
        assert!(crate::editor::operations::set_block(schematic, 0, 0, 0, dirt.clone()).unwrap());
        let key_after = RenderIndexKey::for_placement(&placement);
        assert_ne!(key_before, key_after);

        // Replacement with an entry already in the palette leaves the palette
        // and geometry fingerprint unchanged; the revision must still differ.
        let schematic = Arc::make_mut(&mut placement.schematic);
        assert!(crate::editor::operations::set_block(schematic, 1, 0, 0, dirt).unwrap());
        let key_after_second = RenderIndexKey::for_placement(&placement);
        assert_ne!(key_after, key_after_second);
    }

    #[test]
    fn index_filters_before_applying_limit() {
        let ids = vec![1u32; 10 * 10];
        let placement = placement_with_ids(LocalBlockPos::new(10, 1, 10), &ids);
        let index = PlacementRenderIndex::build(&placement);
        // Отбрасываем все чётные X: лимит должен заполниться нечётными.
        let got = index.collect_nearest(
            &placement,
            [0.5, 64.5, 0.5],
            96.0,
            Some(64),
            10,
            |x, _, _, _| if x % 2 == 1 { Some(()) } else { None },
        );
        assert_eq!(got.len(), 10);
        assert!(got.iter().all(|c| c.x % 2 == 1));
    }

    #[test]
    fn view_frustum_rejects_behind_and_offscreen_blocks() {
        // Identity view (camera-relative), clip_x = x_rel, clip_y = y_rel,
        // clip_w = z_rel: only points with positive z_rel can be visible.
        let view = [
            1.0, 0.0, 0.0, 0.0, //
            0.0, 1.0, 0.0, 0.0, //
            0.0, 0.0, 1.0, 0.0, //
            0.0, 0.0, 0.0, 1.0,
        ];
        let projection = [
            1.0, 0.0, 0.0, 0.0, //
            0.0, 1.0, 0.0, 0.0, //
            0.0, 0.0, 0.0, 1.0, //
            0.0, 0.0, 0.0, 0.0,
        ];
        let frustum = ViewFrustum::new([0.0, 0.0, 0.0], &view, &projection);
        assert!(frustum.contains_block(0, 0, 10));
        assert!(frustum.contains_block(5, 5, 10));
        assert!(!frustum.contains_block(0, 0, -10));
        assert!(!frustum.contains_block(20, 0, 10));
    }
}
