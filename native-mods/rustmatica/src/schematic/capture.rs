//! Создание `.litematic` из выделенной области мира.
//!
//! Сохраняет полные block state строки (включая все свойства: facing/half/shape
//! ступенек, type/waterlogged плит, свойства стекла/стёкол, ковров и нитей).
//! Перед чтением проверяет загруженность чанков; запись — через временный файл,
//! с подтверждением перезаписи и резервной копией.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::compare::scan::WorldDataProvider;
use crate::schematic::litematic::Schematic;
use crate::schematic::palette::{Palette, PaletteEntry};
use crate::schematic::region::RegionInfo;
use crate::schematic::transform::LocalBlockPos;

/// Параметры создания схемы из области мира.
#[derive(Clone, Debug)]
pub struct CaptureOptions {
    /// Имя схемы/региона.
    pub name: String,
    /// Автор.
    pub author: String,
    /// Описание.
    pub description: String,
    /// Включать ли воздух (влияет на палитру/поведение редактора).
    pub include_air: bool,
    /// Разрешить незагруженные чанки как воздух (иначе — ошибка).
    pub unloaded_as_air: bool,
}

impl Default for CaptureOptions {
    fn default() -> Self {
        Self {
            name: "schematic".into(),
            author: "Rustematica".into(),
            description: String::new(),
            include_air: false,
            unloaded_as_air: false,
        }
    }
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Создать схему из прямоугольной области мира `(min_x, min_y, min_z, max_x, max_y, max_z)`.
///
/// Все свойства блоков сохраняются как есть (canonical block state string).
/// Если в области есть незагруженные чанки:
/// - `unloaded_as_air = false` — возвращает ошибку (нельзя считать их воздухом);
/// - `unloaded_as_air = true` — явно заполняет их воздухом.
pub fn capture_region(
    world: &dyn WorldDataProvider,
    bounds: (i32, i32, i32, i32, i32, i32),
    options: &CaptureOptions,
) -> Result<Schematic, String> {
    let (min_x, min_y, min_z, max_x, max_y, max_z) = bounds;
    if max_x < min_x || max_y < min_y || max_z < min_z {
        return Err("Invalid selection bounds".into());
    }
    let sx = max_x
        .checked_sub(min_x)
        .and_then(|v| v.checked_add(1))
        .ok_or_else(|| "Selection width overflows".to_string())?;
    let sy = max_y
        .checked_sub(min_y)
        .and_then(|v| v.checked_add(1))
        .ok_or_else(|| "Selection height overflows".to_string())?;
    let sz = max_z
        .checked_sub(min_z)
        .and_then(|v| v.checked_add(1))
        .ok_or_else(|| "Selection length overflows".to_string())?;
    let volume = (sx as usize)
        .checked_mul(sy as usize)
        .and_then(|v| v.checked_mul(sz as usize))
        .ok_or_else(|| "Selection volume overflows".to_string())?;

    // Проверяем загруженность всех чанков, пересекающих выделение.
    let mut loaded: HashMap<(i32, i32), bool> = HashMap::new();
    let mut unloaded_chunks = 0usize;
    let cx0 = min_x.div_euclid(16);
    let cx1 = max_x.div_euclid(16);
    let cz0 = min_z.div_euclid(16);
    let cz1 = max_z.div_euclid(16);
    for cz in cz0..=cz1 {
        for cx in cx0..=cx1 {
            let ok = world.is_chunk_loaded(cx, cz);
            loaded.insert((cx, cz), ok);
            if !ok {
                unloaded_chunks += 1;
            }
        }
    }
    if unloaded_chunks > 0 && !options.unloaded_as_air {
        return Err(format!(
            "Selection contains {unloaded_chunks} unloaded chunk(s); move closer (or enable export_unloaded_mode=1 to save them as air)"
        ));
    }

    let mut palette = Palette::new();
    // Воздух всегда id 0.
    palette.add(PaletteEntry::new("minecraft:air".into(), vec![]));
    let mut ids = vec![0u32; volume];
    let sx_u = sx as usize;
    let sz_u = sz as usize;

    for ly in 0..sy {
        let wy = min_y + ly;
        for lz in 0..sz {
            let wz = min_z + lz;
            let cz = wz.div_euclid(16);
            for lx in 0..sx {
                let wx = min_x + lx;
                let chunk_loaded = *loaded
                    .get(&(wx.div_euclid(16), cz))
                    .unwrap_or(&false);
                if !chunk_loaded {
                    // Разрешено только при unloaded_as_air=true (проверено выше),
                    // клетка остаётся воздухом.
                    continue;
                }
                let index = ((ly as usize * sz_u) + lz as usize) * sx_u + lx as usize;
                let Some((block_id, properties)) = world.get_block(wx, wy, wz) else {
                    continue;
                };
                let mut entry = PaletteEntry::new(block_id, properties);
                entry.canonicalize();
                if entry.is_air() {
                    continue;
                }
                let palette_id = palette.add(entry);
                ids[index] = palette_id;
            }
        }
    }
    // Если include_air=false, air всё равно остаётся в палитре id 0 (нужен для пустых клеток);
    // ids уже ссылаются на не-воздушные записи.
    let _ = options.include_air;

    let region_name = options.name.clone();
    let region = RegionInfo::from_ids(
        region_name,
        LocalBlockPos::new(0, 0, 0),
        LocalBlockPos::new(sx, sy, sz),
        palette,
        &ids,
    )?;
    let mut schematic = Schematic::from_region(&options.name, region);
    let now = unix_now();
    schematic.metadata.author = options.author.clone();
    schematic.metadata.description = options.description.clone();
    schematic.metadata.time_created = now;
    schematic.metadata.time_modified = now;
    Ok(schematic)
}

/// Результат сохранения схемы на диск.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveOutcome {
    /// Путь сохранённого файла.
    pub path: PathBuf,
    /// Путь резервной копии, если файл перезаписывался.
    pub backup: Option<PathBuf>,
}

/// Сохранить схему в `.litematic`: временный файл + атомарная замена.
///
/// Если файл уже существует: без `overwrite` возвращает ошибку; с `overwrite`
/// сначала создаёт резервную копию рядом (`<file>.bak`), затем заменяет файл.
pub fn save_with_backup(
    schematic: &Schematic,
    path: &Path,
    overwrite: bool,
) -> Result<SaveOutcome, String> {
    let existed = path.exists();
    if existed && !overwrite {
        return Err(format!(
            "Schema already exists: {}. Pass 'confirm' to overwrite (a backup will be created)",
            path.display()
        ));
    }
    let data = schematic.to_litematic().map_err(|e| e.to_string())?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create schema directory: {e}"))?;
    }
    let backup = if existed {
        let mut name = path.as_os_str().to_os_string();
        name.push(".bak");
        let backup_path = PathBuf::from(name);
        std::fs::copy(path, &backup_path)
            .map_err(|e| format!("Failed to create backup {}: {e}", backup_path.display()))?;
        Some(backup_path)
    } else {
        None
    };

    let mut tmp_name = path.as_os_str().to_os_string();
    tmp_name.push(".tmp");
    let tmp = PathBuf::from(tmp_name);
    std::fs::write(&tmp, &data)
        .map_err(|e| format!("Failed to write temporary file {}: {e}", tmp.display()))?;

    if std::fs::rename(&tmp, path).is_err() {
        // Windows: если цель существует/занята — заменяем аккуратно (бэкап уже есть).
        let _ = std::fs::remove_file(path);
        if std::fs::rename(&tmp, path).is_err() {
            let _ = std::fs::remove_file(&tmp);
            std::fs::write(path, &data)
                .map_err(|e| format!("Failed to write schema file: {e}"))?;
        }
    }
    Ok(SaveOutcome {
        path: path.to_path_buf(),
        backup,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compare::scan::WorldDataProvider;
    use crate::schematic::litematic::load_schematic;

    struct FakeWorld {
        blocks: HashMap<(i32, i32, i32), (String, Vec<(String, String)>)>,
        loaded: bool,
    }

    impl FakeWorld {
        fn new() -> Self {
            Self {
                blocks: HashMap::new(),
                loaded: true,
            }
        }
        fn put(&mut self, x: i32, y: i32, z: i32, state: &str) {
            let entry = PaletteEntry::parse_state_string(state).unwrap();
            self.blocks
                .insert((x, y, z), (entry.block_id, entry.properties));
        }
    }

    impl WorldDataProvider for FakeWorld {
        fn get_block(&self, x: i32, y: i32, z: i32) -> Option<(String, Vec<(String, String)>)> {
            self.blocks.get(&(x, y, z)).cloned()
        }
        fn is_chunk_loaded(&self, _chunk_x: i32, _chunk_z: i32) -> bool {
            self.loaded
        }
        fn min_y(&self) -> i32 {
            -64
        }
        fn height(&self) -> i32 {
            384
        }
    }

    fn temp_path(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "rustematica_capture_{}_{}_{}",
            tag,
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("test.litematic")
    }

    #[test]
    fn captures_stair_slab_glass_carpet_tripwire_properties() {
        let mut world = FakeWorld::new();
        let states = [
            (0, 0, 0, "minecraft:oak_stairs[facing=east,half=top,shape=straight,waterlogged=false]"),
            (1, 0, 0, "minecraft:stone_stairs[facing=north,half=bottom,shape=inner_left,waterlogged=true]"),
            (2, 0, 0, "minecraft:andesite_stairs[facing=west,half=top,shape=outer_right,waterlogged=false]"),
            (3, 0, 0, "minecraft:stone_slab[type=top,waterlogged=false]"),
            (4, 0, 0, "minecraft:stone_slab[type=bottom,waterlogged=true]"),
            (5, 0, 0, "minecraft:oak_slab[type=double,waterlogged=false]"),
            (0, 0, 1, "minecraft:glass"),
            (1, 0, 1, "minecraft:light_gray_stained_glass"),
            (2, 0, 1, "minecraft:glass_pane[east=true,north=false,south=true,waterlogged=false,west=false]"),
            (3, 0, 1, "minecraft:red_stained_glass_pane[east=false,north=true,south=false,waterlogged=true,west=true]"),
            (4, 0, 1, "minecraft:moss_carpet"),
            (5, 0, 1, "minecraft:red_carpet"),
            (6, 0, 1, "minecraft:white_carpet"),
            (7, 0, 1, "minecraft:black_carpet"),
            (0, 0, 2, "minecraft:tripwire[attached=false,disarmed=false,east=true,north=false,powered=false,south=true,west=false]"),
            (1, 0, 2, "minecraft:tripwire[attached=true,disarmed=true,east=false,north=true,powered=true,south=false,west=true]"),
            (2, 0, 2, "minecraft:tripwire_hook[attached=false,facing=south,powered=false]"),
            (3, 0, 2, "minecraft:tripwire_hook[attached=true,facing=west,powered=true]"),
        ];
        for (x, y, z, state) in states {
            world.put(x, y, z, state);
        }
        let options = CaptureOptions {
            name: "variants".into(),
            author: "Tester".into(),
            description: "stairs slabs glass carpets tripwire".into(),
            include_air: false,
            unloaded_as_air: false,
        };
        let sch = capture_region(&world, (0, 0, 0, 7, 0, 2), &options).unwrap();
        assert_eq!(sch.size(), Some((8, 1, 3)));
        assert_eq!(sch.total_block_count(), states.len());
        assert_eq!(sch.metadata.author, "Tester");
        assert_eq!(sch.metadata.description, "stairs slabs glass carpets tripwire");

        let region = &sch.regions[0];
        for (x, _y, z, state) in states {
            let got = region
                .entry_at(x, 0, z)
                .map(PaletteEntry::state_string)
                .unwrap_or_default();
            // Свойства могут быть отсортированы canonicalize — сравниваем как множества.
            let want = PaletteEntry::parse_state_string(state).unwrap();
            let have = PaletteEntry::parse_state_string(&got).unwrap();
            assert_eq!(have.block_id, want.block_id, "block id at {x},0,{z}");
            let mut wp = want.properties.clone();
            let mut hp = have.properties.clone();
            wp.sort();
            hp.sort();
            assert_eq!(hp, wp, "properties at {x},0,{z}: {got}");
        }

        // Сохранение и повторная загрузка сохраняют все состояния.
        let path = temp_path("variants");
        let outcome = save_with_backup(&sch, &path, false).unwrap();
        assert!(outcome.backup.is_none());
        let bytes = std::fs::read(&path).unwrap();
        let loaded = load_schematic(&bytes).unwrap();
        assert_eq!(loaded.total_block_count(), states.len());
        assert_eq!(loaded.metadata.name, "variants");
        for (x, _y, z, state) in states {
            let want = PaletteEntry::parse_state_string(state).unwrap();
            let got = loaded.regions[0].entry_at(x, 0, z).unwrap();
            assert_eq!(got.block_id, want.block_id);
            let mut wp = want.properties.clone();
            let mut gp = got.properties.clone();
            wp.sort();
            gp.sort();
            assert_eq!(gp, wp, "reloaded properties at {x},0,{z}");
        }
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn overwrite_requires_confirm_and_creates_backup() {
        let mut world = FakeWorld::new();
        world.put(0, 0, 0, "minecraft:stone");
        let options = CaptureOptions {
            name: "ov".into(),
            ..Default::default()
        };
        let first = capture_region(&world, (0, 0, 0, 0, 0, 0), &options).unwrap();
        let path = temp_path("overwrite");
        save_with_backup(&first, &path, false).unwrap();
        let old_bytes = std::fs::read(&path).unwrap();

        world.put(0, 0, 0, "minecraft:oak_stairs[facing=south,half=bottom,shape=straight,waterlogged=false]");
        let second = capture_region(&world, (0, 0, 0, 0, 0, 0), &options).unwrap();
        let err = save_with_backup(&second, &path, false).unwrap_err();
        assert!(err.contains("already exists"));
        assert_eq!(std::fs::read(&path).unwrap(), old_bytes);

        let outcome = save_with_backup(&second, &path, true).unwrap();
        let backup = outcome.backup.expect("backup path");
        assert!(backup.exists());
        assert_eq!(std::fs::read(&backup).unwrap(), old_bytes);
        let reloaded = load_schematic(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            reloaded.regions[0].entry_at(0, 0, 0).unwrap().block_id,
            "minecraft:oak_stairs"
        );
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn unloaded_chunks_are_refused_unless_air_mode_enabled() {
        let mut world = FakeWorld::new();
        world.put(0, 0, 0, "minecraft:stone");
        world.loaded = false;
        let mut options = CaptureOptions {
            name: "unloaded".into(),
            ..Default::default()
        };
        let err = capture_region(&world, (0, 0, 0, 15, 0, 15), &options).unwrap_err();
        assert!(err.contains("unloaded chunk"));
        options.unloaded_as_air = true;
        let sch = capture_region(&world, (0, 0, 0, 15, 0, 15), &options).unwrap();
        assert_eq!(sch.total_block_count(), 0);
    }
}
