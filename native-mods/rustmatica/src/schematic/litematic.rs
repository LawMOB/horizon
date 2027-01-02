//! Формат `.litematic` (Litematica): чтение и запись.

use std::io::{Read, Write};

use flate2::read::{GzDecoder, ZlibDecoder};
use flate2::write::GzEncoder;
use flate2::Compression;

use crate::errors::{codes, ParseError};
use crate::schematic::metadata::SchematicMetadata;
use crate::schematic::nbt::{parse_nbt_compound, write_nbt, NbtNode};
use crate::schematic::palette::{Palette, PaletteEntry};
use crate::schematic::region::RegionInfo;
use crate::schematic::transform::LocalBlockPos;

/// Версия формата Litematica по умолчанию при записи.
pub const DEFAULT_LITEMATICA_VERSION: i32 = 6;
/// Версия данных Minecraft по умолчанию при записи (1.21.x).
pub const DEFAULT_DATA_VERSION: i32 = 3955;

/// Загруженная схема.
#[derive(Clone, Debug)]
pub struct Schematic {
    /// Метаданные.
    pub metadata: SchematicMetadata,
    /// Регионы.
    pub regions: Vec<RegionInfo>,
    /// Сущности (NBT-списки `Entities` из регионов).
    pub entities: Vec<NbtNode>,
    /// Block entities (NBT-списки `TileEntities` из регионов).
    pub block_entities: Vec<NbtNode>,
    /// Корневой NBT (для lossless сохранения).
    pub raw_root: Option<NbtNode>,
    /// `MinecraftDataVersion` из корня файла.
    pub data_version: i32,
    /// Счётчик правок содержимого (инвалидирует производные кэши, например
    /// пространственный индекс рендера).
    pub revision: u64,
}

impl Schematic {
    /// Создать пустую схему.
    pub fn new(name: &str) -> Self {
        Self {
            metadata: SchematicMetadata {
                name: name.to_string(),
                ..SchematicMetadata::default()
            },
            regions: Vec::new(),
            entities: Vec::new(),
            block_entities: Vec::new(),
            raw_root: None,
            data_version: DEFAULT_DATA_VERSION,
            revision: 0,
        }
    }

    /// Создать схему из одного региона.
    pub fn from_region(name: &str, region: RegionInfo) -> Self {
        let mut schematic = Self::new(name);
        schematic.regions.push(region);
        schematic.metadata.block_count = schematic.total_block_count() as i64;
        schematic.metadata.version = DEFAULT_LITEMATICA_VERSION;
        schematic
    }

    /// Создать схему из набора регионов.
    pub fn from_regions(name: &str, regions: Vec<RegionInfo>) -> Self {
        let mut schematic = Self::new(name);
        schematic.regions = regions;
        schematic.metadata.block_count = schematic.total_block_count() as i64;
        schematic.metadata.version = DEFAULT_LITEMATICA_VERSION;
        schematic
    }

    /// Получить общее количество не воздушных блоков во всех регионах.
    pub fn total_block_count(&self) -> usize {
        self.regions.iter().map(|r| r.block_count).sum()
    }

    /// Получить количество регионов.
    pub fn region_count(&self) -> usize {
        self.regions.len()
    }

    /// Получить границы схемы: `(min_x, min_y, min_z, max_x, max_y, max_z)`.
    pub fn bounds(&self) -> Option<(i32, i32, i32, i32, i32, i32)> {
        if self.regions.is_empty() {
            return None;
        }
        let mut min_x = i32::MAX;
        let mut min_y = i32::MAX;
        let mut min_z = i32::MAX;
        let mut max_x = i32::MIN;
        let mut max_y = i32::MIN;
        let mut max_z = i32::MIN;

        for region in &self.regions {
            min_x = min_x.min(region.position.x);
            min_y = min_y.min(region.position.y);
            min_z = min_z.min(region.position.z);
            max_x = max_x.max(region.position.x + region.size.x - 1);
            max_y = max_y.max(region.position.y + region.size.y - 1);
            max_z = max_z.max(region.position.z + region.size.z - 1);
        }

        Some((min_x, min_y, min_z, max_x, max_y, max_z))
    }

    /// Размеры схемы (ширина, высота, глубина) по границам регионов.
    pub fn size(&self) -> Option<(i32, i32, i32)> {
        let (min_x, min_y, min_z, max_x, max_y, max_z) = self.bounds()?;
        Some((max_x - min_x + 1, max_y - min_y + 1, max_z - min_z + 1))
    }

    /// Проверить валидность (есть регионы с корректными размерами).
    pub fn is_valid(&self) -> bool {
        !self.regions.is_empty() && self.regions.iter().all(|r| r.size.x > 0 && r.size.y > 0 && r.size.z > 0)
    }

    /// Найти регион, содержащий точку в координатах схемы.
    pub fn region_at(&self, x: i32, y: i32, z: i32) -> Option<&RegionInfo> {
        self.regions.iter().find(|region| region.contains(x, y, z))
    }

    /// Запись палитры в точке схемы (первый подходящий регион).
    pub fn entry_at(&self, x: i32, y: i32, z: i32) -> Option<&PaletteEntry> {
        self.region_at(x, y, z)?.entry_at(x, y, z)
    }

    /// Сериализовать схему в NBT-дерево (без сжатия).
    pub fn to_nbt(&self) -> NbtNode {
        let data_version = if self.data_version > 0 {
            self.data_version
        } else {
            DEFAULT_DATA_VERSION
        };
        let version = if self.metadata.version > 0 {
            self.metadata.version
        } else {
            DEFAULT_LITEMATICA_VERSION
        };
        let (min_x, min_y, min_z, max_x, max_y, max_z) = match self.bounds() {
            Some(b) => b,
            None => (0, 0, 0, 0, 0, 0),
        };
        let enclosing = vec3_compound(
            max_x.saturating_sub(min_x).saturating_add(1),
            max_y.saturating_sub(min_y).saturating_add(1),
            max_z.saturating_sub(min_z).saturating_add(1),
        );
        let total_blocks = self.total_block_count().min(i32::MAX as usize) as i32;
        let total_volume = self
            .regions
            .iter()
            .fold(0usize, |acc, r| acc.saturating_add(r.volume()))
            .min(i32::MAX as usize) as i32;

        let metadata = NbtNode::compound(vec![
            ("Name", NbtNode::String(self.metadata.name.clone())),
            ("Author", NbtNode::String(self.metadata.author.clone())),
            (
                "Description",
                NbtNode::String(self.metadata.description.clone()),
            ),
            ("TimeCreated", NbtNode::Long(self.metadata.time_created)),
            ("TimeModified", NbtNode::Long(self.metadata.time_modified)),
            ("EnclosingSize", enclosing),
            (
                "RegionCount",
                NbtNode::Int(self.regions.len().min(i32::MAX as usize) as i32),
            ),
            ("TotalBlocks", NbtNode::Int(total_blocks)),
            ("TotalVolume", NbtNode::Int(total_volume)),
        ]);

        let mut used_names: Vec<String> = Vec::with_capacity(self.regions.len());
        let mut region_fields: Vec<(String, NbtNode)> = Vec::with_capacity(self.regions.len());
        for (index, region) in self.regions.iter().enumerate() {
            let base = if region.name.is_empty() {
                if index == 0 {
                    "Main".to_string()
                } else {
                    format!("Region_{index}")
                }
            } else {
                region.name.clone()
            };
            let mut name = base.clone();
            let mut suffix = 1usize;
            while used_names.iter().any(|n| n == &name) {
                name = format!("{base}_{suffix}");
                suffix += 1;
            }
            used_names.push(name.clone());

            let palette: Vec<NbtNode> = region
                .palette
                .iter()
                .map(|entry| {
                    let props: Vec<(String, NbtNode)> = entry
                        .properties
                        .iter()
                        .map(|(k, v)| (k.clone(), NbtNode::String(v.clone())))
                        .collect();
                    NbtNode::compound(vec![
                        ("Name", NbtNode::String(entry.block_id.clone())),
                        ("Properties", NbtNode::Compound(props)),
                    ])
                })
                .collect();

            let (tile_entities, entities) = if index == 0 {
                (
                    self.block_entities.clone(),
                    self.entities.clone(),
                )
            } else {
                (Vec::new(), Vec::new())
            };

            let region_node = NbtNode::compound(vec![
                (
                    "Position",
                    vec3_compound(region.position.x, region.position.y, region.position.z),
                ),
                (
                    "Size",
                    vec3_compound(region.size.x, region.size.y, region.size.z),
                ),
                ("BlockStatePalette", NbtNode::List(palette)),
                ("BlockStates", NbtNode::LongArray(region.blocks.clone())),
                ("TileEntities", NbtNode::List(tile_entities)),
                ("Entities", NbtNode::List(entities)),
                ("PendingBlockTicks", NbtNode::List(Vec::new())),
                ("PendingFluidTicks", NbtNode::List(Vec::new())),
                ("DataVersion", NbtNode::Int(data_version)),
            ]);
            region_fields.push((name, region_node));
        }

        NbtNode::compound(vec![
            ("MinecraftDataVersion", NbtNode::Int(data_version)),
            ("Version", NbtNode::Int(version)),
            ("Metadata", metadata),
            ("Regions", NbtNode::Compound(region_fields)),
        ])
    }

    /// Сериализовать схему в GZip-сжатый `.litematic`.
    pub fn to_litematic(&self) -> Result<Vec<u8>, ParseError> {
        let nbt = self.to_nbt();
        let raw = write_nbt("", &nbt).map_err(|e| ParseError {
            code: codes::SCHEMA_CORRUPT,
            detail: format!("Failed to encode NBT: {e}"),
        })?;
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&raw).map_err(|e| ParseError {
            code: codes::SCHEMA_CORRUPT,
            detail: format!("Failed to compress schematic: {e}"),
        })?;
        encoder.finish().map_err(|e| ParseError {
            code: codes::SCHEMA_CORRUPT,
            detail: format!("Failed to finish compression: {e}"),
        })
    }

    /// Сохранить схему в файл `.litematic`.
    pub fn save_to_file(&self, path: &std::path::Path) -> Result<(), ParseError> {
        let data = self.to_litematic()?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| ParseError {
                code: codes::SCHEMA_CORRUPT,
                detail: format!("Failed to create directory: {e}"),
            })?;
        }
        std::fs::write(path, data).map_err(|e| ParseError {
            code: codes::SCHEMA_CORRUPT,
            detail: format!("Failed to write schematic file: {e}"),
        })
    }
}

fn vec3_compound(x: i32, y: i32, z: i32) -> NbtNode {
    NbtNode::compound(vec![
        ("x", NbtNode::Int(x)),
        ("y", NbtNode::Int(y)),
        ("z", NbtNode::Int(z)),
    ])
}

fn corrupt(detail: impl Into<String>) -> ParseError {
    ParseError {
        code: codes::SCHEMA_CORRUPT,
        detail: detail.into(),
    }
}

fn read_vec3(node: &NbtNode, key: &str) -> Result<LocalBlockPos, ParseError> {
    let compound = node
        .get_compound_node(key)
        .ok_or_else(|| corrupt(format!("Missing '{key}' compound")))?;
    let x = compound
        .get_int("x")
        .ok_or_else(|| corrupt(format!("Missing '{key}.x'")))?;
    let y = compound
        .get_int("y")
        .ok_or_else(|| corrupt(format!("Missing '{key}.y'")))?;
    let z = compound
        .get_int("z")
        .ok_or_else(|| corrupt(format!("Missing '{key}.z'")))?;
    Ok(LocalBlockPos::new(x, y, z))
}

/// Загрузить схему из байтов `.litematic` (GZip/Zlib или несжатый NBT).
pub fn load_schematic(data: &[u8]) -> Result<Schematic, ParseError> {
    if data.is_empty() {
        return Err(corrupt("Empty schematic data"));
    }
    let mut schematic = if data.len() >= 2 && data[0] == 0x1f && data[1] == 0x8b {
        let mut decoder = GzDecoder::new(data);
        let mut uncompressed = Vec::new();
        decoder
            .read_to_end(&mut uncompressed)
            .map_err(|_| corrupt("Failed to decompress GZip data"))?;
        parse_nbt_root(&uncompressed)?
    } else if data.len() >= 2 && data[0] == 0x78 {
        let mut decoder = ZlibDecoder::new(data);
        let mut uncompressed = Vec::new();
        let ok = decoder.read_to_end(&mut uncompressed).is_ok();
        if ok && !uncompressed.is_empty() {
            parse_nbt_root(&uncompressed)?
        } else {
            parse_nbt_root(data)?
        }
    } else {
        parse_nbt_root(data)?
    };
    crate::version_compat::normalize_schematic(&mut schematic);
    Ok(schematic)
}

/// Загрузить схему из файла `.litematic`.
pub fn load_schematic_file(path: &std::path::Path) -> Result<Schematic, ParseError> {
    let data = std::fs::read(path).map_err(|e| corrupt(format!("Failed to read file: {e}")))?;
    load_schematic(&data)
}

/// Разобрать корневой NBT в структуру схемы.
fn parse_nbt_root(data: &[u8]) -> Result<Schematic, ParseError> {
    let (_root_name, fields) = parse_nbt_compound(data).map_err(|e| corrupt(format!("Invalid NBT: {e}")))?;
    let root = NbtNode::Compound(fields);
    if root.get("Regions").is_none() && crate::schematic::sponge::looks_like_sponge(&root) {
        return crate::schematic::sponge::parse_sponge(&root, "");
    }
    parse_root_compound(&root)
}

/// Разобрать корневой compound `.litematic`.
fn parse_root_compound(root: &NbtNode) -> Result<Schematic, ParseError> {
    let data_version = root.get_int("MinecraftDataVersion").unwrap_or(0);
    let version = root.get_int("Version").unwrap_or(0);

    let mut metadata = SchematicMetadata::default();
    metadata.version = version;
    if let Some(meta) = root.get_compound_node("Metadata") {
        metadata.name = meta.get_string("Name").unwrap_or("").to_string();
        metadata.author = meta.get_string("Author").unwrap_or("").to_string();
        metadata.description = meta.get_string("Description").unwrap_or("").to_string();
        metadata.time_created = meta.get_long("TimeCreated").unwrap_or(0);
        metadata.time_modified = meta.get_long("TimeModified").unwrap_or(0);
        metadata.block_count = meta.get_long("TotalBlocks").unwrap_or(0);
    }

    let regions_node = root
        .get("Regions")
        .ok_or_else(|| corrupt("Missing 'Regions' compound"))?;
    let region_fields = regions_node
        .as_compound()
        .ok_or_else(|| corrupt("'Regions' is not a compound"))?;

    let mut regions = Vec::with_capacity(region_fields.len());
    let mut entities = Vec::new();
    let mut block_entities = Vec::new();
    for (name, region_node) in region_fields {
        if region_node.as_compound().is_none() {
            return Err(corrupt(format!("Region '{name}' is not a compound")));
        }
        let position = read_vec3(region_node, "Position")?;
        let size = read_vec3(region_node, "Size")?;
        let palette_node = region_node
            .get_list("BlockStatePalette")
            .ok_or_else(|| corrupt(format!("Region '{name}' has no BlockStatePalette")))?;
        if palette_node.is_empty() {
            return Err(corrupt(format!("Region '{name}' has an empty palette")));
        }
        let mut palette = Palette::new();
        for entry_node in palette_node {
            let block_id = entry_node
                .get_string("Name")
                .ok_or_else(|| corrupt(format!("Region '{name}' palette entry has no Name")))?
                .to_string();
            let mut properties = Vec::new();
            if let Some(props) = entry_node.get_compound_node("Properties") {
                if let Some(fields) = props.as_compound() {
                    for (key, value) in fields {
                        if let Some(s) = value.as_str() {
                            properties.push((key.clone(), s.to_string()));
                        }
                    }
                }
            }
            palette.add(PaletteEntry::new(block_id, properties));
        }
        let blocks = region_node
            .get_long_array("BlockStates")
            .cloned()
            .unwrap_or_default();
        let region = RegionInfo::from_packed(
            name.clone(),
            position,
            size,
            palette,
            blocks,
        )
        .map_err(|e| corrupt(e))?;
        if let Some(list) = region_node.get_list("TileEntities") {
            block_entities.extend(list.iter().cloned());
        }
        if let Some(list) = region_node.get_list("Entities") {
            entities.extend(list.iter().cloned());
        }
        regions.push(region);
    }

    let mut schematic = Schematic {
        metadata,
        regions,
        entities,
        block_entities,
        raw_root: Some(root.clone()),
        data_version,
        revision: 0,
    };
    if schematic.metadata.block_count == 0 {
        schematic.metadata.block_count = schematic.total_block_count() as i64;
    }
    Ok(schematic)
}

/// Прочитать u16 из big-endian байт (совместимость).
#[allow(dead_code)]
fn read_u16_be(data: &[u8]) -> u16 {
    if data.len() < 2 {
        0
    } else {
        u16::from_be_bytes([data[0], data[1]])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schematic::region::RegionInfo;

    fn sample_schematic() -> Schematic {
        let mut palette = Palette::new();
        palette.add(PaletteEntry::new("minecraft:air".into(), vec![]));
        palette.add(PaletteEntry::new("minecraft:stone".into(), vec![]));
        palette.add(PaletteEntry::new(
            "minecraft:oak_stairs".into(),
            vec![
                ("half".into(), "bottom".into()),
                ("facing".into(), "east".into()),
            ],
        ));
        // 3x2x4 = 24 blocks
        let size = LocalBlockPos::new(3, 2, 4);
        let mut ids = vec![0u32; 24];
        ids[0] = 1;
        ids[5] = 2;
        ids[23] = 1;
        let mut region = RegionInfo::from_ids(
            "Main".into(),
            LocalBlockPos::new(-1, 2, -3),
            size,
            palette,
            &ids,
        )
        .unwrap();
        region.block_count = region.block_count; // already recounted
        let mut schematic = Schematic::from_regions("Test House", vec![region]);
        schematic.metadata.author = "Builder".into();
        schematic.metadata.description = "desc".into();
        schematic.metadata.time_created = 1_700_000_000_000;
        schematic.metadata.time_modified = 1_700_000_000_500;
        schematic.data_version = 3955;
        schematic.entities.push(NbtNode::compound(vec![(
            "id",
            NbtNode::String("minecraft:armor_stand".into()),
        )]));
        schematic.block_entities.push(NbtNode::compound(vec![
            ("id", NbtNode::String("minecraft:chest".into())),
            ("x", NbtNode::Int(-1)),
            ("y", NbtNode::Int(2)),
            ("z", NbtNode::Int(-3)),
        ]));
        schematic
    }

    #[test]
    fn round_trip_litematic_gzip() {
        let original = sample_schematic();
        let bytes = original.to_litematic().unwrap();
        assert_eq!(&bytes[..2], &[0x1f, 0x8b]);
        let decoded = load_schematic(&bytes).unwrap();
        assert_eq!(decoded.metadata.name, "Test House");
        assert_eq!(decoded.metadata.author, "Builder");
        assert_eq!(decoded.metadata.description, "desc");
        assert_eq!(decoded.metadata.time_created, 1_700_000_000_000);
        assert_eq!(decoded.metadata.time_modified, 1_700_000_000_500);
        assert_eq!(decoded.metadata.version, DEFAULT_LITEMATICA_VERSION);
        assert_eq!(decoded.metadata.block_count, 3);
        assert_eq!(decoded.total_block_count(), 3);
        assert_eq!(decoded.data_version, 3955);
        assert_eq!(decoded.regions.len(), 1);
        assert_eq!(decoded.entities.len(), 1);
        assert_eq!(decoded.block_entities.len(), 1);
        let region = &decoded.regions[0];
        assert_eq!(region.name, "Main");
        assert_eq!(region.position, LocalBlockPos::new(-1, 2, -3));
        assert_eq!(region.size, LocalBlockPos::new(3, 2, 4));
        assert_eq!(region.palette.len(), 3);
        // Block index (y * sz + z) * sx + x = 5 -> x=5%3=2, z=(5/3)%4=1, y=5/12=0
        assert_eq!(region.palette_id_at(-1 + 2, 2, -3 + 1), Some(2));
        assert_eq!(region.palette_id_at(-1, 2, -3), Some(1));
        // index 23 -> x=2, z=(23/3)%4=3, y=23/12=1
        assert_eq!(region.palette_id_at(-1 + 2, 3, -3 + 3), Some(1));
        // untouched cell is air
        assert_eq!(region.palette_id_at(-1 + 1, 2, -3 + 1), Some(0));
        let stairs = region.entry_at(-1 + 2, 2, -3 + 1).unwrap();
        assert_eq!(
            stairs.state_string(),
            "minecraft:oak_stairs[facing=east,half=bottom]"
        );
    }

    #[test]
    fn round_trip_plain_nbt() {
        let original = sample_schematic();
        let nbt = original.to_nbt();
        let bytes = write_nbt("", &nbt).unwrap();
        let decoded = load_schematic(&bytes).unwrap();
        assert_eq!(decoded.total_block_count(), 3);
        assert_eq!(decoded.metadata.name, "Test House");
    }

    #[test]
    fn single_palette_region_without_block_states() {
        // Handcrafted NBT: one region with a single palette entry and no BlockStates.
        let mut palette = Palette::new();
        palette.add(PaletteEntry::new("minecraft:stone".into(), vec![]));
        let size = LocalBlockPos::new(2, 2, 2);
        let mut region = RegionInfo::from_ids(
            "Solo".into(),
            LocalBlockPos::new(0, 0, 0),
            size,
            palette,
            &[0; 8],
        )
        .unwrap();
        region.blocks.clear(); // simulate omitted BlockStates
        let schematic = Schematic::from_regions("Solo", vec![region]);
        let bytes = schematic.to_litematic().unwrap();
        let decoded = load_schematic(&bytes).unwrap();
        assert_eq!(decoded.total_block_count(), 8);
        assert_eq!(
            decoded.regions[0].entry_at(1, 1, 1).unwrap().block_id,
            "minecraft:stone"
        );
    }

    #[test]
    fn rejects_corrupt_data() {
        assert!(load_schematic(&[]).is_err());
        assert!(load_schematic(&[0x1f, 0x8b, 0, 1, 2]).is_err());
        assert!(load_schematic(&[10, 0, 0]).is_err()); // truncated compound
        let wrong_root = write_nbt("", &NbtNode::Int(5)).unwrap();
        assert!(load_schematic(&wrong_root).is_err());
    }

    #[test]
    fn large_palette_round_trip() {
        // 40 entries -> 6 bits per block; crosses long boundaries.
        let mut palette = Palette::new();
        for i in 0..40 {
            palette.add(PaletteEntry::new(format!("minecraft:block_{i}"), vec![]));
        }
        let size = LocalBlockPos::new(7, 5, 3);
        let volume = 7 * 5 * 3;
        let ids: Vec<u32> = (0..volume).map(|i| ((i * 17 + 3) % 40) as u32).collect();
        let region = RegionInfo::from_ids(
            "Big".into(),
            LocalBlockPos::new(0, 0, 0),
            size,
            palette,
            &ids,
        )
        .unwrap();
        let schematic = Schematic::from_regions("Big Palette", vec![region]);
        let bytes = schematic.to_litematic().unwrap();
        let decoded = load_schematic(&bytes).unwrap();
        let region = &decoded.regions[0];
        assert_eq!(region.ids(), ids);
    }

    #[test]
    fn bounds_and_size() {
        let s = sample_schematic();
        assert_eq!(s.bounds(), Some((-1, 2, -3, 1, 3, 0)));
        assert_eq!(s.size(), Some((3, 2, 4)));
        assert!(s.is_valid());
        assert!(Schematic::new("empty").bounds().is_none());
    }
}
