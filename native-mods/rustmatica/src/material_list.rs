//! Список материалов (подсчёт блоков схемы).

use std::collections::BTreeMap;

use crate::placement::placement::Placement;
use crate::schematic::litematic::Schematic;

/// Запись материала.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaterialEntry {
    /// Канонический идентификатор блока.
    pub block_id: String,
    /// Сколько всего нужно.
    pub total: usize,
    /// Сколько найдено в инвентаре.
    pub found: usize,
    /// Сколько не хватает.
    pub missing: usize,
}

impl MaterialEntry {
    /// Создать запись.
    pub fn new(block_id: String, total: usize, found: usize) -> Self {
        Self {
            block_id,
            total,
            found,
            missing: total.saturating_sub(found),
        }
    }

    /// Достаточно ли блоков.
    pub fn has_enough(&self) -> bool {
        self.found >= self.total
    }
}

/// Агрегированный список материалов (детерминированный порядок по `block_id`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MaterialList {
    entries: BTreeMap<String, MaterialEntry>,
}

impl MaterialList {
    /// Создать пустой список.
    pub fn new() -> Self {
        Self::default()
    }

    /// Добавить блоки.
    pub fn add_block(&mut self, block_id: &str, amount: usize, found: usize) {
        let entry = self
            .entries
            .entry(block_id.to_string())
            .or_insert_with(|| MaterialEntry::new(block_id.to_string(), 0, 0));
        entry.total = entry.total.saturating_add(amount);
        entry.found = entry.found.saturating_add(found);
        entry.missing = entry.total.saturating_sub(entry.found);
    }

    /// Учесть все не воздушные блоки схемы.
    pub fn add_schematic(&mut self, schematic: &Schematic) {
        for region in &schematic.regions {
            for (_, _, _, _, entry) in region.iter_blocks() {
                self.add_block(&entry.block_id, 1, 0);
            }
        }
    }

    /// Построить список по схеме.
    pub fn from_schematic(schematic: &Schematic) -> Self {
        let mut list = Self::new();
        list.add_schematic(schematic);
        list
    }

    /// Построить список по размещению (с учётом всех его регионов).
    pub fn from_placement(placement: &Placement) -> Self {
        Self::from_schematic(&placement.schematic)
    }

    /// Итератор по записям в порядке `block_id`.
    pub fn iter(&self) -> impl Iterator<Item = &MaterialEntry> {
        self.entries.values()
    }

    /// Количество уникальных блоков.
    pub fn unique_count(&self) -> usize {
        self.entries.len()
    }

    /// Общее количество блоков.
    pub fn total_blocks(&self) -> usize {
        self.entries.values().map(|e| e.total).sum()
    }

    /// Найти запись.
    pub fn get(&self, block_id: &str) -> Option<&MaterialEntry> {
        self.entries.get(block_id)
    }

    /// Экспорт в JSON (валидный, детерминированный).
    pub fn to_json(&self) -> String {
        if self.entries.is_empty() {
            return "[]".to_string();
        }
        let mut json = String::from("[\n");
        let len = self.entries.len();
        for (i, entry) in self.entries.values().enumerate() {
            json.push_str("  {\n");
            json.push_str(&format!(
                "    \"block\": \"{}\",\n",
                escape_json(&entry.block_id)
            ));
            json.push_str(&format!("    \"total\": {},\n", entry.total));
            json.push_str(&format!("    \"found\": {},\n", entry.found));
            json.push_str(&format!("    \"missing\": {}\n", entry.missing));
            json.push_str(if i + 1 < len { "  },\n" } else { "  }\n" });
        }
        json.push(']');
        json
    }

    /// Экспорт в CSV (с заголовком, детерминированный).
    pub fn to_csv(&self) -> String {
        let mut csv = String::from("block,total,found,missing\n");
        for entry in self.entries.values() {
            csv.push_str(&format!(
                "\"{}\",{},{},{}\n",
                entry.block_id.replace('"', "\"\""),
                entry.total,
                entry.found,
                entry.missing
            ));
        }
        csv
    }
}

fn escape_json(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schematic::palette::{Palette, PaletteEntry};
    use crate::schematic::region::RegionInfo;
    use crate::schematic::transform::LocalBlockPos;
    use std::sync::Arc;

    fn simple_schematic() -> Schematic {
        let mut palette = Palette::new();
        palette.add(PaletteEntry::new("minecraft:air".into(), vec![]));
        palette.add(PaletteEntry::new("minecraft:stone".into(), vec![]));
        palette.add(PaletteEntry::new(
            "minecraft:oak_planks".into(),
            vec![("axis".into(), "y".into())],
        ));
        // ids: stone x3, oak_planks x2, air x1
        let ids = vec![1, 1, 1, 2, 2, 0];
        let region = RegionInfo::from_ids(
            "Main".into(),
            LocalBlockPos::new(0, 0, 0),
            LocalBlockPos::new(2, 1, 3),
            palette,
            &ids,
        )
        .unwrap();
        Schematic::from_regions("Test", vec![region])
    }

    #[test]
    fn counts_materials_deterministically() {
        let mut list = MaterialList::from_schematic(&simple_schematic());
        assert_eq!(list.unique_count(), 2);
        assert_eq!(list.total_blocks(), 5);
        assert_eq!(list.get("minecraft:stone").unwrap().total, 3);
        assert_eq!(list.get("minecraft:oak_planks").unwrap().total, 2);
        assert!(list.get("minecraft:air").is_none());
        list.add_block("minecraft:stone", 0, 2);
        assert_eq!(list.get("minecraft:stone").unwrap().found, 2);
        assert_eq!(list.get("minecraft:stone").unwrap().missing, 1);
        assert!(!list.get("minecraft:stone").unwrap().has_enough());
    }

    #[test]
    fn json_and_csv_are_valid() {
        let list = MaterialList::from_schematic(&simple_schematic());
        let json = list.to_json();
        assert!(json.starts_with('['));
        assert!(json.ends_with(']'));
        // No trailing commas before closing brackets/braces.
        assert!(!json.contains(",\n]"));
        assert!(!json.contains(",\n  ]"));
        assert!(!json.contains(",\n  }"));
        // Ordering: oak_planks before stone alphabetically
        let a = json.find("minecraft:oak_planks").unwrap();
        let b = json.find("minecraft:stone").unwrap();
        assert!(a < b);
        let csv = list.to_csv();
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines[0], "block,total,found,missing");
        assert_eq!(lines[1], "\"minecraft:oak_planks\",2,0,2");
        assert_eq!(lines[2], "\"minecraft:stone\",3,0,3");
        let empty = MaterialList::new();
        assert_eq!(empty.to_json(), "[]");
        assert_eq!(empty.to_csv(), "block,total,found,missing\n");
    }

    #[test]
    fn from_placement_matches_schematic() {
        let schematic = Arc::new(simple_schematic());
        let placement = Placement::new(schematic, LocalBlockPos::new(0, 0, 0));
        let list = MaterialList::from_placement(&placement);
        assert_eq!(list.get("minecraft:stone").unwrap().total, 3);
    }
}
