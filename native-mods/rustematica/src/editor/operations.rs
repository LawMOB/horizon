//! Чистые операции редактирования схемы (без истории и API).

use std::path::Path;

use crate::schematic::litematic::Schematic;
use crate::schematic::palette::{Palette, PaletteEntry};
use crate::schematic::region::{packed_get, packed_long_count, packed_set, RegionInfo};
use crate::schematic::transform::{LocalBlockPos, Mirror, Rotation, SchematicTransform};

/// Найти регион, содержащий точку (изменяемая ссылка).
pub fn find_region_mut(schematic: &mut Schematic, x: i32, y: i32, z: i32) -> Option<&mut RegionInfo> {
    schematic
        .regions
        .iter_mut()
        .find(|region| region.contains(x, y, z))
}

/// Установить блок в точке схемы. Возвращает `false`, если точка вне регионов.
pub fn set_block(
    schematic: &mut Schematic,
    x: i32,
    y: i32,
    z: i32,
    entry: PaletteEntry,
) -> Result<bool, String> {
    let Some(region) = find_region_mut(schematic, x, y, z) else {
        return Err(format!("Position ({x}, {y}, {z}) is outside the schematic"));
    };
    let Some(local) = region.to_local(x, y, z) else {
        return Err(format!("Position ({x}, {y}, {z}) is outside the schematic"));
    };
    let old_id = region.palette_id_at_local(local.x, local.y, local.z).unwrap_or(0);
    if region.palette.get(old_id) == Some(&entry) {
        return Ok(false);
    }
    let id = region.add_palette_entry(entry);
    let changed = region.set_palette_id_local(local.x, local.y, local.z, id);
    if changed {
        refresh_metadata(schematic);
    }
    Ok(changed)
}

/// Удалить блок (заменить воздухом). Возвращает `false`, если уже воздух.
pub fn remove_block(schematic: &mut Schematic, x: i32, y: i32, z: i32) -> Result<bool, String> {
    let air = PaletteEntry::new("minecraft:air".into(), vec![]);
    set_block(schematic, x, y, z, air)
}

/// Заменить блок (псевдоним `set_block` для редактора).
pub fn replace_block(
    schematic: &mut Schematic,
    x: i32,
    y: i32,
    z: i32,
    entry: PaletteEntry,
) -> Result<bool, String> {
    set_block(schematic, x, y, z, entry)
}

/// Массовая замена блоков: во всех регионах записи, совпадающие с `from`
/// (по id блока или полной строке состояния), заменяются на `to`.
/// Возвращает количество заменённых блоков.
pub fn mass_replace(schematic: &mut Schematic, from: &str, to: &PaletteEntry) -> Result<usize, String> {
    let from = from.trim();
    if from.is_empty() {
        return Err("Source block is empty".into());
    }
    let from_entry = PaletteEntry::parse_state_string(from);
    let mut total = 0usize;
    for region in &mut schematic.regions {
        let old_bits = region.bits();
        let volume = region.volume();
        let mut ids: Vec<u32> = (0..volume)
            .map(|i| {
                if region.palette.len() <= 1 {
                    0
                } else {
                    packed_get(&region.blocks, old_bits, i)
                }
            })
            .collect();
        let matches: Vec<usize> = ids
            .iter()
            .enumerate()
            .filter_map(|(index, &id)| {
                let entry = region.palette.get(id)?;
                let hit = match &from_entry {
                    Some(full) => entry == full,
                    None => entry.block_id == from,
                };
                hit.then_some(index)
            })
            .collect();
        if matches.is_empty() {
            continue;
        }
        let target_id = region.add_palette_entry(to.clone());
        let new_bits = region.bits();
        let needed = packed_long_count(volume, new_bits);
        if region.blocks.len() < needed {
            region.blocks.resize(needed, 0);
        }
        for index in &matches {
            ids[*index] = target_id;
        }
        // Перепаковываем все записи (add_palette_entry уже перепаковал при смене bits,
        // поэтому пишем ids заново с актуальными bits).
        for (index, &id) in ids.iter().enumerate() {
            packed_set(&mut region.blocks, new_bits, index, id);
        }
        region.recount_blocks();
        total += matches.len();
    }
    if total > 0 {
        refresh_metadata(schematic);
    }
    Ok(total)
}

/// Применить геометрический трансформ ко всей схеме (регионы и блоки).
pub fn transform_schematic(schematic: &mut Schematic, transform: SchematicTransform) -> Result<(), String> {
    let mut new_regions = Vec::with_capacity(schematic.regions.len());
    for region in &schematic.regions {
        let old_min = region.position;
        let old_max = LocalBlockPos::new(
            region.position.x + region.size.x - 1,
            region.position.y + region.size.y - 1,
            region.position.z + region.size.z - 1,
        );
        let bounds = transform.transform_bounds((
            old_min.x, old_min.y, old_min.z, old_max.x, old_max.y, old_max.z,
        ));
        let new_pos = LocalBlockPos::new(bounds.0, bounds.1, bounds.2);
        let new_size = LocalBlockPos::new(
            bounds.3 - bounds.0 + 1,
            bounds.4 - bounds.1 + 1,
            bounds.5 - bounds.2 + 1,
        );
        let new_volume = (new_size.x as usize) * (new_size.y as usize) * (new_size.z as usize);
        let mut new_ids = vec![0u32; new_volume];
        let mut new_palette = Palette::new();
        let old_bits = region.bits();
        for (x, y, z, id, entry) in region_all_blocks(region) {
            let p = transform.transform(LocalBlockPos::new(x, y, z));
            let lx = p.x - new_pos.x;
            let ly = p.y - new_pos.y;
            let lz = p.z - new_pos.z;
            if lx < 0 || ly < 0 || lz < 0 || lx >= new_size.x || ly >= new_size.y || lz >= new_size.z {
                continue;
            }
            let palette_id = new_palette.add(entry.clone());
            let _ = (id, old_bits);
            let index = (ly as usize * new_size.z as usize + lz as usize) * new_size.x as usize + lx as usize;
            new_ids[index] = palette_id;
        }
        // Гарантируем, что палитра не пуста даже для пустого региона.
        if new_palette.is_empty() {
            new_palette.add(PaletteEntry::new("minecraft:air".into(), vec![]));
        }
        let new_region = RegionInfo::from_ids(region.name.clone(), new_pos, new_size, new_palette, &new_ids)?;
        new_regions.push(new_region);
    }
    schematic.regions = new_regions;
    refresh_metadata(schematic);
    Ok(())
}

/// Все блоки региона (включая воздух): (x, y, z, palette_id, entry).
fn region_all_blocks(region: &RegionInfo) -> Vec<(i32, i32, i32, u32, &PaletteEntry)> {
    let volume = region.volume();
    let bits = region.bits();
    let sx = region.size.x as usize;
    let sz = region.size.z as usize;
    let mut out = Vec::with_capacity(volume);
    for index in 0..volume {
        let id = if region.palette.len() <= 1 {
            0
        } else {
            packed_get(&region.blocks, bits, index)
        };
        let Some(entry) = region.palette.get(id) else {
            continue;
        };
        if sx == 0 || sz == 0 {
            continue;
        }
        let lx = (index % sx) as i32;
        let lz = ((index / sx) % sz) as i32;
        let ly = (index / (sx * sz)) as i32;
        out.push((
            region.position.x + lx,
            region.position.y + ly,
            region.position.z + lz,
            id,
            entry,
        ));
    }
    out
}

/// Повернуть схему на 90° против часовой.
pub fn rotate_schematic(schematic: &mut Schematic, steps_ccw: u8) -> Result<(), String> {
    let rotation = match steps_ccw % 4 {
        0 => Rotation::R0,
        1 => Rotation::R90,
        2 => Rotation::R180,
        _ => Rotation::R270,
    };
    transform_schematic(schematic, SchematicTransform::new(rotation, Mirror::None))
}

/// Отразить схему.
pub fn mirror_schematic(schematic: &mut Schematic, mirror: Mirror) -> Result<(), String> {
    transform_schematic(schematic, SchematicTransform::new(Rotation::R0, mirror))
}

/// Обновить `metadata.block_count` и отметить содержимое схемы изменённым.
pub fn refresh_metadata(schematic: &mut Schematic) {
    schematic.metadata.block_count = schematic.total_block_count() as i64;
    schematic.revision = schematic.revision.wrapping_add(1);
}

/// Сохранить схему в файл `.litematic` (атомарно через временный файл).
pub fn save_as(schematic: &Schematic, path: &Path) -> Result<(), String> {
    let data = schematic.to_litematic().map_err(|e| e.to_string())?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("Failed to create directory: {e}"))?;
    }
    let tmp = path.with_extension("litematic.tmp");
    std::fs::write(&tmp, &data).map_err(|e| format!("Failed to write temporary file: {e}"))?;
    if std::fs::rename(&tmp, path).is_err() {
        let _ = std::fs::remove_file(&tmp);
        std::fs::write(path, &data).map_err(|e| format!("Failed to write file: {e}"))?;
    }
    Ok(())
}
