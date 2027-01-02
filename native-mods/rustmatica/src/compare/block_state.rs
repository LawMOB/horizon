//! Сравнение состояний блоков при проверке схемы.

use crate::schematic::palette::{PaletteEntry, is_air_block};

/// Снимок состояния блока (идентификатор + свойства).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockStateSnapshot {
    /// Канонический идентификатор блока.
    pub block_id: String,
    /// Свойства (отсортированы по ключу).
    pub properties: Vec<(String, String)>,
}

impl BlockStateSnapshot {
    /// Создать снимок с нормализованными свойствами.
    pub fn new(block_id: impl Into<String>, mut properties: Vec<(String, String)>) -> Self {
        properties.sort_by(|a, b| a.0.cmp(&b.0));
        Self {
            block_id: block_id.into(),
            properties,
        }
    }

    /// Снимок из записи палитры.
    pub fn from_entry(entry: &PaletteEntry) -> Self {
        Self::new(entry.block_id.clone(), entry.properties.clone())
    }

    /// Разобрать строку состояния `/setblock` (например, `minecraft:oak_stairs[facing=east]`).
    pub fn parse(text: &str) -> Option<Self> {
        let entry = PaletteEntry::parse_state_string(text)?;
        Some(Self::from_entry(&entry))
    }

    /// Является ли блок воздухом.
    pub fn is_air(&self) -> bool {
        is_air_block(&self.block_id)
    }

    /// Сравнить с реальным состоянием блока.
    pub fn compare_status(&self, real_block: &str, real_props: &[(String, String)]) -> CellStatus {
        if self.block_id != real_block {
            return CellStatus::WrongBlock;
        }
        let mut real_sorted: Vec<(&str, &str)> = real_props
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        real_sorted.sort_by(|a, b| a.0.cmp(&b.0));
        let expected: Vec<(&str, &str)> = self
            .properties
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        if expected == real_sorted {
            CellStatus::Match
        } else {
            CellStatus::WrongState
        }
    }
}

/// Статус клетки при сравнении.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellStatus {
    /// Блок совпадает.
    Match,
    /// Ожидаемый блок отсутствует.
    Missing,
    /// Ожидается другой блок.
    WrongBlock,
    /// Блок совпадает, но свойства отличаются.
    WrongState,
    /// Лишний блок в мире.
    Extra,
    /// Неизвестно (незагруженный чанк/вне мира).
    Unknown,
}

impl CellStatus {
    /// Цвет для рендера (ARGB, непрозрачный; прозрачность задаётся отдельно).
    pub fn color(&self) -> u32 {
        match self {
            CellStatus::Match => 0xFF33DD33,
            CellStatus::Missing => 0xFFFF3333,
            CellStatus::WrongBlock => 0xFFFF8800,
            CellStatus::WrongState => 0xFFFF33FF,
            CellStatus::Extra => 0xFFAAAAAA,
            CellStatus::Unknown => 0xFF555555,
        }
    }

    /// Тот же цвет с заданной прозрачностью (0–255).
    pub fn color_with_alpha(&self, alpha: u8) -> u32 {
        (self.color() & 0x00FF_FFFF) | ((alpha as u32) << 24)
    }

    /// Короткое имя статуса (для отчётов/JSON).
    pub fn as_str(&self) -> &'static str {
        match self {
            CellStatus::Match => "match",
            CellStatus::Missing => "missing",
            CellStatus::WrongBlock => "wrong_block",
            CellStatus::WrongState => "wrong_state",
            CellStatus::Extra => "extra",
            CellStatus::Unknown => "unknown",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap() -> BlockStateSnapshot {
        BlockStateSnapshot::new(
            "minecraft:oak_stairs",
            vec![
                ("half".into(), "bottom".into()),
                ("facing".into(), "east".into()),
            ],
        )
    }

    #[test]
    fn compares_full_state() {
        let s = snap();
        assert_eq!(
            s.compare_status(
                "minecraft:oak_stairs",
                &[
                    ("facing".into(), "east".into()),
                    ("half".into(), "bottom".into())
                ]
            ),
            CellStatus::Match
        );
        assert_eq!(
            s.compare_status(
                "minecraft:oak_stairs",
                &[
                    ("facing".into(), "west".into()),
                    ("half".into(), "bottom".into())
                ]
            ),
            CellStatus::WrongState
        );
        // Missing real property -> wrong state
        assert_eq!(
            s.compare_status("minecraft:oak_stairs", &[("facing".into(), "east".into())]),
            CellStatus::WrongState
        );
        // Extra real property -> wrong state
        assert_eq!(
            s.compare_status(
                "minecraft:oak_stairs",
                &[
                    ("facing".into(), "east".into()),
                    ("half".into(), "bottom".into()),
                    ("waterlogged".into(), "false".into())
                ]
            ),
            CellStatus::WrongState
        );
        assert_eq!(
            s.compare_status("minecraft:stone", &[]),
            CellStatus::WrongBlock
        );
    }

    #[test]
    fn parse_state_string() {
        let s = BlockStateSnapshot::parse("minecraft:oak_stairs[half=top,facing=west]").unwrap();
        assert_eq!(s.block_id, "minecraft:oak_stairs");
        assert_eq!(
            s.properties,
            vec![
                ("facing".into(), "west".into()),
                ("half".into(), "top".into())
            ]
        );
        assert!(BlockStateSnapshot::parse("bad state").is_none());
        assert!(BlockStateSnapshot::new("minecraft:air", vec![]).is_air());
    }

    #[test]
    fn alpha_applied_to_color() {
        assert_eq!(CellStatus::Missing.color_with_alpha(0x66), 0x66FF3333);
        assert_eq!(CellStatus::Match.color() >> 24, 0xFF);
    }
}
