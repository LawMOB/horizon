//! Регион — блок данных схемы (палитра + packed LongArray Litematica).

use crate::schematic::palette::{Palette, PaletteEntry};
use crate::schematic::transform::LocalBlockPos;

/// Максимальный объём одного региона (защита от повреждённых/вредоносных файлов).
pub const MAX_REGION_VOLUME: usize = 256 * 1024 * 1024;

/// Информация о регионе схемы.
#[derive(Clone, Debug)]
pub struct RegionInfo {
    /// Имя региона в файле (например, "Main").
    pub name: String,
    /// Позиция региона в координатах схемы.
    pub position: LocalBlockPos,
    /// Размер региона в блоках.
    pub size: LocalBlockPos,
    /// Палитра для этого региона.
    pub palette: Palette,
    /// Упакованный массив блоков (LitematicaBitArray, long array из NBT).
    pub blocks: Vec<i64>,
    /// Количество не воздушных блоков в регионе.
    pub block_count: usize,
    /// Счётчик правок содержимого региона (инвалидирует производные кэши).
    pub revision: u64,
}

/// Минимальное число бит на запись в Litematica: 1 для палитры из одного элемента,
/// иначе max(2, ceil(log2(palette_size))).
pub fn bits_for_palette(palette_len: usize) -> usize {
    if palette_len <= 1 {
        return 1;
    }
    let mut bits = 0usize;
    let mut value = palette_len - 1;
    while value > 0 {
        bits += 1;
        value >>= 1;
    }
    bits.max(2)
}

/// Размер региона по умолчанию, используемый в проверках валидации.
pub const REGION_SIZE: i32 = 1024;

/// Количество long-значений, нужных Litematica для `volume` записей по `bits` бит.
pub fn packed_long_count(volume: usize, bits: usize) -> usize {
    if volume == 0 || bits == 0 {
        return 0;
    }
    let total_bits = volume
        .checked_mul(bits)
        .expect("block volume * bits overflows usize");
    total_bits.div_ceil(64)
}

/// Прочитать запись из упакованного массива. Возвращает 0, если индекс вне массива.
pub fn packed_get(packed: &[i64], bits: usize, index: usize) -> u32 {
    if bits == 0 || bits > 32 || packed.is_empty() {
        return 0;
    }
    let start = index * bits;
    let start_arr = start >> 6;
    if start_arr >= packed.len() {
        return 0;
    }
    let start_bit = start & 63;
    let mask: u128 = (1u128 << bits) - 1;
    let low = (packed[start_arr] as u64 as u128) >> start_bit;
    let high = if start_bit + bits > 64 {
        if start_arr + 1 >= packed.len() {
            return 0;
        }
        (packed[start_arr + 1] as u64 as u128) << (64 - start_bit)
    } else {
        0
    };
    ((low | high) & mask) as u32
}

/// Записать запись в упакованный массив (массив должен быть достаточной длины).
pub fn packed_set(packed: &mut [i64], bits: usize, index: usize, value: u32) {
    if bits == 0 || bits > 32 {
        return;
    }
    let mask: u64 = if bits == 64 { u64::MAX } else { (1u64 << bits) - 1 };
    let value = (value as u64) & mask;
    let start = index * bits;
    let start_arr = start >> 6;
    let start_bit = start & 63;
    let first_bits = (64 - start_bit).min(bits);
    let first_mask: u64 = if first_bits == 64 {
        u64::MAX
    } else {
        (1u64 << first_bits) - 1
    };
    if start_arr >= packed.len() {
        return;
    }
    let first_shifted = first_mask << start_bit;
    let cur = packed[start_arr] as u64;
    packed[start_arr] = ((cur & !first_shifted) | ((value & first_mask) << start_bit)) as i64;
    if first_bits < bits && start_arr + 1 < packed.len() {
        let second_bits = bits - first_bits;
        let second_mask: u64 = (1u64 << second_bits) - 1;
        let cur2 = packed[start_arr + 1] as u64;
        let insert = (value >> first_bits) & second_mask;
        packed[start_arr + 1] = ((cur2 & !second_mask) | insert) as i64;
    }
}

impl RegionInfo {
    /// Создать регион из упакованных данных (без проверки; используйте `from_packed`).
    pub fn new(
        position: LocalBlockPos,
        size: LocalBlockPos,
        palette: Palette,
        blocks: Vec<i64>,
        block_count: usize,
    ) -> Self {
        Self {
            name: String::new(),
            position,
            size,
            palette,
            blocks,
            block_count,
            revision: 0,
        }
    }

    /// Создать регион из LongArray Litematica с проверкой размеров.
    pub fn from_packed(
        name: String,
        position: LocalBlockPos,
        size: LocalBlockPos,
        palette: Palette,
        blocks: Vec<i64>,
    ) -> Result<Self, String> {
        if size.x <= 0 || size.y <= 0 || size.z <= 0 {
            return Err(format!(
                "region '{name}' has invalid size {}x{}x{}",
                size.x, size.y, size.z
            ));
        }
        let volume = (size.x as usize)
            .checked_mul(size.y as usize)
            .and_then(|v| v.checked_mul(size.z as usize))
            .ok_or_else(|| format!("region '{name}' volume overflows"))?;
        if volume > MAX_REGION_VOLUME {
            return Err(format!(
                "region '{name}' volume {volume} exceeds limit {MAX_REGION_VOLUME}"
            ));
        }
        if palette.is_empty() {
            return Err(format!("region '{name}' has an empty palette"));
        }
        let bits = bits_for_palette(palette.len());
        let needed = packed_long_count(volume, bits);
        let mut blocks = blocks;
        if blocks.len() < needed {
            if palette.len() <= 1 {
                // Litematica may omit BlockStates entirely for a single-entry palette.
                blocks.resize(needed, 0);
            } else {
                return Err(format!(
                    "region '{name}' BlockStates has {} longs, expected at least {needed}",
                    blocks.len()
                ));
            }
        }
        let mut region = Self {
            name,
            position,
            size,
            palette,
            blocks,
            block_count: 0,
            revision: 0,
        };
        region.recount_blocks();
        Ok(region)
    }

    /// Создать регион из массива id палитры (по индексному порядку x + sx*(z + sz*y)).
    pub fn from_ids(
        name: String,
        position: LocalBlockPos,
        size: LocalBlockPos,
        palette: Palette,
        ids: &[u32],
    ) -> Result<Self, String> {
        if size.x <= 0 || size.y <= 0 || size.z <= 0 {
            return Err(format!(
                "region '{name}' has invalid size {}x{}x{}",
                size.x, size.y, size.z
            ));
        }
        let volume = (size.x as usize)
            .checked_mul(size.y as usize)
            .and_then(|v| v.checked_mul(size.z as usize))
            .ok_or_else(|| format!("region '{name}' volume overflows"))?;
        if volume > MAX_REGION_VOLUME {
            return Err(format!(
                "region '{name}' volume {volume} exceeds limit {MAX_REGION_VOLUME}"
            ));
        }
        if palette.is_empty() {
            return Err(format!("region '{name}' has an empty palette"));
        }
        if ids.len() != volume {
            return Err(format!(
                "region '{name}' expects {volume} block ids, got {}",
                ids.len()
            ));
        }
        let bits = bits_for_palette(palette.len());
        let mut blocks = vec![0i64; packed_long_count(volume, bits)];
        for (index, &id) in ids.iter().enumerate() {
            packed_set(&mut blocks, bits, index, id);
        }
        let mut region = Self {
            name,
            position,
            size,
            palette,
            blocks,
            block_count: 0,
            revision: 0,
        };
        region.recount_blocks();
        Ok(region)
    }

    /// Объём региона в блоках.
    pub fn volume(&self) -> usize {
        (self.size.x.max(0) as usize)
            * (self.size.y.max(0) as usize)
            * (self.size.z.max(0) as usize)
    }

    /// Текущее число бит на запись (выводится из размера палитры).
    pub fn bits(&self) -> usize {
        bits_for_palette(self.palette.len())
    }

    /// Пересчитать количество не воздушных блоков.
    pub fn recount_blocks(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        let volume = self.volume();
        let bits = self.bits();
        let palette = &self.palette;
        let blocks = &self.blocks;
        let mut count = 0usize;
        // Быстрый путь для одноэлементной палитры.
        if palette.len() == 1 {
            if !palette.get(0).is_none_or(|e| e.is_air()) {
                count = volume;
            }
            self.block_count = count;
            return;
        }
        // Представляем "не воздушные" id в виде bool-таблицы.
        let non_air: Vec<bool> = palette.iter().map(|e| !e.is_air()).collect();
        for index in 0..volume {
            let id = packed_get(blocks, bits, index) as usize;
            if non_air.get(id).copied().unwrap_or(false) {
                count += 1;
            }
        }
        self.block_count = count;
    }

    /// Локальный индекс блока в регионе.
    pub fn local_index(&self, lx: i32, ly: i32, lz: i32) -> Option<usize> {
        if lx < 0 || ly < 0 || lz < 0 || lx >= self.size.x || ly >= self.size.y || lz >= self.size.z {
            return None;
        }
        Some((ly as usize * self.size.z as usize + lz as usize) * self.size.x as usize + lx as usize)
    }

    /// Получить локальные координаты в регионе (относительно position региона).
    pub fn to_local(&self, world_x: i32, world_y: i32, world_z: i32) -> Option<LocalBlockPos> {
        let lx = world_x.checked_sub(self.position.x)?;
        let ly = world_y.checked_sub(self.position.y)?;
        let lz = world_z.checked_sub(self.position.z)?;
        if lx < 0 || ly < 0 || lz < 0 {
            return None;
        }
        if lx >= self.size.x || ly >= self.size.y || lz >= self.size.z {
            return None;
        }
        Some(LocalBlockPos::new(lx, ly, lz))
    }

    /// Получить id палитры по мировым координатам (координатам схемы).
    pub fn palette_id_at(&self, world_x: i32, world_y: i32, world_z: i32) -> Option<u32> {
        let local = self.to_local(world_x, world_y, world_z)?;
        self.palette_id_at_local(local.x, local.y, local.z)
    }

    /// Получить id палитры по локальным координатам внутри региона.
    pub fn palette_id_at_local(&self, lx: i32, ly: i32, lz: i32) -> Option<u32> {
        let index = self.local_index(lx, ly, lz)?;
        if self.palette.len() <= 1 {
            return Some(0);
        }
        Some(packed_get(&self.blocks, self.bits(), index))
    }

    /// Получить запись палитры по координатам схемы.
    pub fn entry_at(&self, x: i32, y: i32, z: i32) -> Option<&PaletteEntry> {
        let id = self.palette_id_at(x, y, z)?;
        self.palette.get(id)
    }

    /// Записать id палитры по локальным координатам. Возвращает false при выходе за границы.
    pub fn set_palette_id_local(&mut self, lx: i32, ly: i32, lz: i32, id: u32) -> bool {
        let Some(index) = self.local_index(lx, ly, lz) else {
            return false;
        };
        let bits = self.bits();
        let needed = packed_long_count(self.volume(), bits);
        if self.blocks.len() < needed {
            self.blocks.resize(needed, 0);
        }
        let old_id = if self.palette.len() <= 1 {
            0
        } else {
            packed_get(&self.blocks, bits, index)
        };
        let old_air = self.palette.get(old_id).is_none_or(|e| e.is_air());
        let new_air = self.palette.get(id).is_none_or(|e| e.is_air());
        packed_set(&mut self.blocks, bits, index, id);
        match (old_air, new_air) {
            (true, false) => self.block_count += 1,
            (false, true) => self.block_count = self.block_count.saturating_sub(1),
            _ => {}
        }
        self.revision = self.revision.wrapping_add(1);
        true
    }

    /// Добавить запись в палитру региона, при необходимости перепаковать BlockStates.
    pub fn add_palette_entry(&mut self, entry: PaletteEntry) -> u32 {
        self.revision = self.revision.wrapping_add(1);
        let old_bits = self.bits();
        let idx = self.palette.add(entry);
        let new_bits = self.bits();
        if new_bits != old_bits {
            let volume = self.volume();
            let ids: Vec<u32> = (0..volume)
                .map(|index| packed_get(&self.blocks, old_bits, index))
                .collect();
            let mut blocks = vec![0i64; packed_long_count(volume, new_bits)];
            for (index, &id) in ids.iter().enumerate() {
                packed_set(&mut blocks, new_bits, index, id);
            }
            self.blocks = blocks;
        }
        idx
    }

    /// Все id в индексном порядке (x + sx*(z + sz*y)).
    pub fn ids(&self) -> Vec<u32> {
        let volume = self.volume();
        let bits = self.bits();
        if self.palette.len() <= 1 {
            return vec![0; volume];
        }
        (0..volume)
            .map(|index| packed_get(&self.blocks, bits, index))
            .collect()
    }

    /// Проверить, что позиция внутри региона.
    pub fn contains(&self, x: i32, y: i32, z: i32) -> bool {
        let Some(lx) = x.checked_sub(self.position.x) else {
            return false;
        };
        let Some(ly) = y.checked_sub(self.position.y) else {
            return false;
        };
        let Some(lz) = z.checked_sub(self.position.z) else {
            return false;
        };
        (0..self.size.x).contains(&lx)
            && (0..self.size.y).contains(&ly)
            && (0..self.size.z).contains(&lz)
    }

    /// Минимальная Y позиция.
    pub fn min_y(&self) -> i32 {
        self.position.y
    }

    /// Максимальная Y позиция.
    pub fn max_y(&self) -> i32 {
        self.position.y + self.size.y - 1
    }

    /// Максимальная X позиция.
    pub fn max_x(&self) -> i32 {
        self.position.x + self.size.x - 1
    }

    /// Максимальная Z позиция.
    pub fn max_z(&self) -> i32 {
        self.position.z + self.size.z - 1
    }

    /// Перебор всех не воздушных блоков: (x, y, z) в координатах схемы и запись палитры.
    pub fn iter_blocks(&self) -> RegionBlockIter<'_> {
        RegionBlockIter {
            region: self,
            index: 0,
            volume: self.volume(),
            bits: self.bits(),
        }
    }
}

/// Итератор по не воздушным блокам региона.
pub struct RegionBlockIter<'a> {
    region: &'a RegionInfo,
    index: usize,
    volume: usize,
    bits: usize,
}

impl<'a> Iterator for RegionBlockIter<'a> {
    type Item = (i32, i32, i32, u32, &'a PaletteEntry);

    fn next(&mut self) -> Option<Self::Item> {
        let sx = self.region.size.x as usize;
        let sz = self.region.size.z as usize;
        while self.index < self.volume {
            let index = self.index;
            self.index += 1;
            let id = if self.region.palette.len() <= 1 {
                0
            } else {
                packed_get(&self.region.blocks, self.bits, index)
            };
            let Some(entry) = self.region.palette.get(id) else {
                continue;
            };
            if entry.is_air() {
                continue;
            }
            let x = (index % sx) as i32;
            let z = ((index / sx) % sz) as i32;
            let y = (index / (sx * sz)) as i32;
            return Some((
                self.region.position.x + x,
                self.region.position.y + y,
                self.region.position.z + z,
                id,
                entry,
            ));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn palette(n: usize) -> Palette {
        let mut p = Palette::new();
        for i in 0..n {
            p = {
                let mut q = p.clone();
                q.add(PaletteEntry::new(format!("minecraft:test_{i}"), vec![]));
                q
            };
        }
        p
    }

    #[test]
    fn bits_follow_litematica_rules() {
        assert_eq!(bits_for_palette(0), 1);
        assert_eq!(bits_for_palette(1), 1);
        assert_eq!(bits_for_palette(2), 2);
        assert_eq!(bits_for_palette(3), 2);
        assert_eq!(bits_for_palette(4), 2);
        assert_eq!(bits_for_palette(5), 3);
        assert_eq!(bits_for_palette(8), 3);
        assert_eq!(bits_for_palette(9), 4);
        assert_eq!(bits_for_palette(17), 5);
    }

    #[test]
    fn packed_round_trip_across_long_boundaries() {
        for bits in [2usize, 3, 5, 7, 11, 17, 32] {
            let max = if bits == 32 { u32::MAX } else { (1u32 << bits) - 1 };
            let count = 300;
            let mut packed = vec![0i64; packed_long_count(count, bits)];
            let values: Vec<u32> = (0..count as u32)
                .map(|i| i.wrapping_mul(2654435761) & max)
                .collect();
            for (i, &v) in values.iter().enumerate() {
                packed_set(&mut packed, bits, i, v);
            }
            for (i, &v) in values.iter().enumerate() {
                assert_eq!(packed_get(&packed, bits, i), v, "bits={bits} index={i}");
            }
        }
    }

    #[test]
    fn region_from_ids_and_back() {
        let p = palette(9);
        let size = LocalBlockPos::new(5, 4, 3);
        let volume = 60usize;
        let ids: Vec<u32> = (0..volume).map(|i| (i % 9) as u32).collect();
        let region = RegionInfo::from_ids(
            "Main".into(),
            LocalBlockPos::new(10, 20, 30),
            size,
            p,
            &ids,
        )
        .unwrap();
        for y in 0..3 {
            for z in 0..3 {
                for x in 0..5 {
                    let idx = (y * 3 + z) * 5 + x;
                    assert_eq!(
                        region
                            .palette_id_at(10 + x as i32, 20 + y as i32, 30 + z as i32)
                            .unwrap(),
                        ids[idx]
                    );
                }
            }
        }
    }

    #[test]
    fn palette_growth_repacks_correctly() {
        let mut p = Palette::new();
        let air = PaletteEntry::new("minecraft:air".into(), vec![]);
        p.add(air.clone());
        let size = LocalBlockPos::new(4, 4, 4);
        let ids = vec![0u32; 64];
        let mut region = RegionInfo::from_ids(
            "Main".into(),
            LocalBlockPos::new(0, 0, 0),
            size,
            p,
            &ids,
        )
        .unwrap();
        // Add a fifth entry (crosses 2-bit -> 3-bit boundary) then set the last cell.
        let mut new_id = 0;
        for i in 0..5 {
            new_id = region.add_palette_entry(PaletteEntry::new(
                format!("minecraft:block_{i}"),
                vec![],
            ));
        }
        assert_eq!(region.bits(), 3);
        assert!(region.set_palette_id_local(3, 3, 3, new_id));
        assert_eq!(region.palette_id_at_local(0, 0, 0), Some(0));
        assert_eq!(region.palette_id_at_local(3, 3, 3), Some(new_id));
    }
}
