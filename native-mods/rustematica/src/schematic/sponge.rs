//! Формат `.schem` (Sponge Schematic, версии 2 и 3; WorldEdit 7.x).
//!
//! Корневой compound называется `Schematic` и содержит размеры `Width`/`Height`/`Length`,
//! палитру и данные блоков. В версии 3 палитра и данные лежат во вложенном compound `Blocks`
//! (`Palette`, `Data`), в версии 2 — в корне (`Palette`, `BlockData`).
//! Данные — массив varint-ов, по одному id палитры на блок, в порядке YZX
//! (`x + z * Width + y * Width * Length`).

use crate::errors::{codes, ParseError};
use crate::schematic::metadata::SchematicMetadata;
use crate::schematic::nbt::NbtNode;
use crate::schematic::palette::{Palette, PaletteEntry};
use crate::schematic::region::RegionInfo;
use crate::schematic::transform::LocalBlockPos;

/// Версия Sponge-формата по умолчанию (при отсутствии поля `Version`).
pub const DEFAULT_SPONGE_VERSION: i32 = 3;

fn corrupt(detail: impl Into<String>) -> ParseError {
    ParseError {
        code: codes::SCHEMA_CORRUPT,
        detail: detail.into(),
    }
}

/// Похож ли корневой NBT на Sponge `.schem` (версии 2/3).
pub fn looks_like_sponge(root: &NbtNode) -> bool {
    let body = root.get_compound_node("Schematic").unwrap_or(root);
    if body.get("Width").is_none() || body.get("Height").is_none() || body.get("Length").is_none() {
        return false;
    }
    if let Some(blocks) = body.get_compound_node("Blocks") {
        if blocks.get("Palette").is_some() && blocks.get("Data").is_some() {
            return true;
        }
    }
    body.get("Palette").is_some() && body.get("BlockData").is_some()
}

/// Разобрать Sponge `.schem` из корневого compound.
pub fn parse_sponge(root: &NbtNode, root_name: &str) -> Result<crate::schematic::litematic::Schematic, ParseError> {
    let wrapped = root.get_compound_node("Schematic");
    let body = wrapped.unwrap_or(root);

    let width = body
        .get_int("Width")
        .ok_or_else(|| corrupt("Sponge schematic has no 'Width'"))?;
    let height = body
        .get_int("Height")
        .ok_or_else(|| corrupt("Sponge schematic has no 'Height'"))?;
    let length = body
        .get_int("Length")
        .ok_or_else(|| corrupt("Sponge schematic has no 'Length'"))?;
    if width <= 0 || height <= 0 || length <= 0 {
        return Err(corrupt(format!(
            "Sponge schematic has invalid size {width}x{height}x{length}"
        )));
    }
    let volume = (width as usize)
        .checked_mul(height as usize)
        .and_then(|v| v.checked_mul(length as usize))
        .ok_or_else(|| corrupt("Sponge schematic volume overflows"))?;
    if volume > crate::schematic::region::MAX_REGION_VOLUME {
        return Err(corrupt(format!(
            "Sponge schematic volume {volume} exceeds limit {}",
            crate::schematic::region::MAX_REGION_VOLUME
        )));
    }

    let version = body.get_int("Version").unwrap_or(DEFAULT_SPONGE_VERSION);
    let (blocks_node, data_field) = if let Some(blocks) = body.get_compound_node("Blocks") {
        if blocks.get("Palette").is_none() {
            return Err(corrupt("Sponge schematic 'Blocks' has no 'Palette'"));
        }
        (blocks, "Data")
    } else if body.get("Palette").is_some() {
        (body, "BlockData")
    } else {
        return Err(corrupt("Sponge schematic has no 'Blocks' or 'Palette'"));
    };

    // Палитра: compound "state string" -> integer id.
    let palette_node = blocks_node
        .get_compound_node("Palette")
        .ok_or_else(|| corrupt("Sponge schematic 'Palette' is not a compound"))?;
    let palette_fields = palette_node
        .as_compound()
        .ok_or_else(|| corrupt("Sponge schematic 'Palette' is not a compound"))?;
    if palette_fields.is_empty() {
        return Err(corrupt("Sponge schematic has an empty palette"));
    }
    let mut parsed: Vec<(usize, PaletteEntry)> = Vec::with_capacity(palette_fields.len());
    let mut max_id = 0usize;
    for (state, node) in palette_fields {
        let raw_id = node
            .as_i64()
            .ok_or_else(|| corrupt(format!("Sponge palette id for '{state}' is not an integer")))?;
        if raw_id < 0 || raw_id > 1_000_000 {
            return Err(corrupt(format!("Sponge palette id {raw_id} is out of range")));
        }
        let id = raw_id as usize;
        let entry = PaletteEntry::parse_state_string(state)
            .ok_or_else(|| corrupt(format!("Invalid Sponge palette state '{state}'")))?;
        max_id = max_id.max(id);
        parsed.push((id, entry));
    }
    // Слоты с пропущенными id заполняем воздухом, чтобы индекс палитры совпадал с id.
    let mut slots: Vec<Option<PaletteEntry>> = vec![None; max_id + 1];
    for (id, entry) in parsed {
        slots[id] = Some(entry);
    }
    let palette = Palette::from_entries(
        slots
            .into_iter()
            .map(|slot| slot.unwrap_or_else(|| PaletteEntry::new("minecraft:air".to_string(), Vec::new())))
            .collect(),
    );

    // Байты varint-ов.
    let data_bytes: Vec<u8> = match blocks_node.get(data_field) {
        Some(NbtNode::ByteArray(bytes)) => bytes.iter().map(|&b| b as u8).collect(),
        Some(NbtNode::IntArray(values)) => {
            // Некоторые генераторы пишут уже готовые id в IntArray.
            let mut ids = Vec::with_capacity(volume);
            for &value in values {
                if value < 0 {
                    return Err(corrupt("Negative block id in Sponge schematic"));
                }
                ids.push(value as u32);
            }
            if ids.len() != volume {
                return Err(corrupt(format!(
                    "Sponge schematic has {} block ids, expected {volume}",
                    ids.len()
                )));
            }
            return finish_schematic(root, root_name, body, version, width, height, length, palette, ids, blocks_node);
        }
        Some(_) => return Err(corrupt(format!("Sponge schematic '{data_field}' has unsupported type"))),
        None => return Err(corrupt(format!("Sponge schematic has no '{data_field}'"))),
    };
    let ids = decode_varints(&data_bytes, volume)?;
    if ids.len() != volume {
        return Err(corrupt(format!(
            "Sponge schematic has {} block ids, expected {volume}",
            ids.len()
        )));
    }
    finish_schematic(root, root_name, body, version, width, height, length, palette, ids, blocks_node)
}

#[allow(clippy::too_many_arguments)]
fn finish_schematic(
    root: &NbtNode,
    _root_name: &str,
    body: &NbtNode,
    version: i32,
    width: i32,
    height: i32,
    length: i32,
    palette: Palette,
    ids: Vec<u32>,
    blocks_node: &NbtNode,
) -> Result<crate::schematic::litematic::Schematic, ParseError> {
    let region = RegionInfo::from_ids(
        "Main".to_string(),
        LocalBlockPos::new(0, 0, 0),
        LocalBlockPos::new(width, height, length),
        palette,
        &ids,
    )
    .map_err(|e| corrupt(e))?;

    let mut metadata = SchematicMetadata::default();
    metadata.version = version;
    if let Some(meta) = body.get_compound_node("Metadata") {
        metadata.name = meta.get_string("Name").unwrap_or("").to_string();
        metadata.author = meta.get_string("Author").unwrap_or("").to_string();
        metadata.description = meta.get_string("Description").unwrap_or("").to_string();
        metadata.time_created = meta.get_long("Date").unwrap_or(0);
    }
    let mut block_entities = Vec::new();
    if let Some(list) = blocks_node.get_list("BlockEntities") {
        block_entities.extend(list.iter().cloned());
    }
    let mut entities = Vec::new();
    if let Some(list) = body.get_list("Entities") {
        entities.extend(list.iter().cloned());
    }
    let mut schematic = crate::schematic::litematic::Schematic {
        metadata,
        regions: vec![region],
        entities,
        block_entities,
        raw_root: Some(root.clone()),
        data_version: body.get_int("DataVersion").unwrap_or(0),
        revision: 0,
    };
    schematic.metadata.block_count = schematic.total_block_count() as i64;
    Ok(schematic)
}

/// Декодировать массив varint-ов (unsigned LEB128) в id палитры.
fn decode_varints(bytes: &[u8], limit: usize) -> Result<Vec<u32>, ParseError> {
    let mut out = Vec::with_capacity(limit.min(bytes.len()));
    let mut value: u32 = 0;
    let mut shift = 0u32;
    for &byte in bytes {
        value |= ((byte & 0x7f) as u32)
            .checked_shl(shift)
            .ok_or_else(|| corrupt("Sponge varint overflows"))?;
        if byte & 0x80 == 0 {
            out.push(value);
            if out.len() > limit {
                return Err(corrupt(format!(
                    "Sponge schematic has more than {limit} block ids"
                )));
            }
            value = 0;
            shift = 0;
        } else {
            shift += 7;
            if shift >= 35 {
                return Err(corrupt("Sponge varint is too long"));
            }
        }
    }
    if shift != 0 {
        return Err(corrupt("Truncated Sponge varint at end of data"));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schematic::litematic::load_schematic;
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use std::io::Write;

    fn varint(mut value: u32, out: &mut Vec<u8>) {
        loop {
            let mut byte = (value & 0x7f) as u8;
            value >>= 7;
            if value != 0 {
                byte |= 0x80;
            }
            out.push(byte);
            if value == 0 {
                break;
            }
        }
    }

    fn sample_schem_v3() -> Vec<u8> {
        // 2x2x2: id 0 air, 1 stone, 2 oak_stairs[facing=east,half=bottom]
        let palette = NbtNode::compound(vec![
            ("minecraft:air".to_string(), NbtNode::Int(0)),
            ("minecraft:stone".to_string(), NbtNode::Int(1)),
            (
                "minecraft:oak_stairs[facing=east,half=bottom]".to_string(),
                NbtNode::Int(2),
            ),
        ]);
        let mut data = Vec::new();
        // YZX order: index = x + z*2 + y*4
        let ids = [0u32, 1, 0, 0, 2, 0, 0, 0];
        for id in ids {
            varint(id, &mut data);
        }
        let blocks = NbtNode::compound(vec![
            ("Palette", palette),
            (
                "Data",
                NbtNode::ByteArray(data.into_iter().map(|b| b as i8).collect()),
            ),
        ]);
        let body = NbtNode::compound(vec![
            ("Version", NbtNode::Int(3)),
            ("DataVersion", NbtNode::Int(3955)),
            ("Width", NbtNode::Int(2)),
            ("Height", NbtNode::Int(2)),
            ("Length", NbtNode::Int(2)),
            (
                "Metadata",
                NbtNode::compound(vec![
                    ("Name", NbtNode::String("Schem House".into())),
                    ("Author", NbtNode::String("Builder".into())),
                    ("Date", NbtNode::Long(1_700_000_000_000)),
                ]),
            ),
            ("Blocks", blocks),
        ]);
        let root = NbtNode::compound(vec![("Schematic", body)]);
        let raw = crate::schematic::nbt::write_nbt("", &root).unwrap();
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&raw).unwrap();
        encoder.finish().unwrap()
    }

    #[test]
    fn loads_sponge_v3_gzip() {
        let bytes = sample_schem_v3();
        let decoded = load_schematic(&bytes).unwrap();
        assert_eq!(decoded.regions.len(), 1);
        assert_eq!(decoded.metadata.name, "Schem House");
        assert_eq!(decoded.metadata.author, "Builder");
        assert_eq!(decoded.metadata.time_created, 1_700_000_000_000);
        assert_eq!(decoded.metadata.version, 3);
        assert_eq!(decoded.data_version, 3955);
        assert_eq!(decoded.total_block_count(), 2);
        let region = &decoded.regions[0];
        assert_eq!(region.size, LocalBlockPos::new(2, 2, 2));
        assert_eq!(region.entry_at(1, 0, 0).unwrap().block_id, "minecraft:stone");
        let stairs = region.entry_at(0, 1, 0).unwrap();
        assert_eq!(
            stairs.state_string(),
            "minecraft:oak_stairs[facing=east,half=bottom]"
        );
        assert_eq!(region.entry_at(0, 0, 0).unwrap().block_id, "minecraft:air");
    }

    #[test]
    fn loads_sponge_v2_unwrapped() {
        let palette = NbtNode::compound(vec![
            ("minecraft:air".to_string(), NbtNode::Int(0)),
            ("minecraft:stone".to_string(), NbtNode::Int(1)),
        ]);
        let mut data = Vec::new();
        for id in [0u32, 1, 0, 0, 0, 0, 0, 0] {
            varint(id, &mut data);
        }
        let root = NbtNode::compound(vec![
            ("Version", NbtNode::Int(2)),
            ("Width", NbtNode::Int(2)),
            ("Height", NbtNode::Int(2)),
            ("Length", NbtNode::Int(2)),
            ("Palette", palette),
            (
                "BlockData",
                NbtNode::ByteArray(data.into_iter().map(|b| b as i8).collect()),
            ),
        ]);
        let raw = crate::schematic::nbt::write_nbt("Schematic", &root).unwrap();
        let decoded = load_schematic(&raw).unwrap();
        assert_eq!(decoded.total_block_count(), 1);
        assert_eq!(decoded.metadata.version, 2);
        assert_eq!(
            decoded.regions[0].entry_at(1, 0, 0).unwrap().block_id,
            "minecraft:stone"
        );
    }

    #[test]
    fn rejects_truncated_varint_and_missing_ids() {
        // Проверяем varint-декодер напрямую: обрезанный varint и лишние id.
        assert!(decode_varints(&[0x80], 4).is_err());
        assert!(decode_varints(&[0, 0, 0], 2).is_err());
        assert!(decode_varints(&[0, 1, 2], 3).is_ok());
    }
}
