//! Команды редактора схем с записью в историю (undo/redo).

use crate::editor::history::{History, HistoryEntry};
use crate::editor::operations;
use crate::schematic::litematic::Schematic;
use crate::schematic::palette::PaletteEntry;
use crate::schematic::transform::Mirror;

/// Результат команды редактора.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditResult {
    /// Успех с сообщением.
    Ok(String),
    /// Ошибка с сообщением.
    Error(String),
}

impl EditResult {
    /// Успешно ли выполнено.
    pub fn is_ok(&self) -> bool {
        matches!(self, EditResult::Ok(_))
    }

    /// Текст результата.
    pub fn message(&self) -> &str {
        match self {
            EditResult::Ok(msg) | EditResult::Error(msg) => msg,
        }
    }
}

fn apply<F>(schematic: &mut Schematic, history: &mut History, label: &str, f: F) -> EditResult
where
    F: FnOnce(&mut Schematic) -> Result<String, String>,
{
    let before = schematic.clone();
    match f(schematic) {
        Ok(message) => {
            let after = schematic.clone();
            history.record(HistoryEntry {
                label: label.to_string(),
                before,
                after,
            });
            EditResult::Ok(message)
        }
        Err(err) => {
            *schematic = before;
            EditResult::Error(err)
        }
    }
}

/// Установить блок в точке схемы по строке состояния (например `minecraft:stone`).
pub fn set_block(
    schematic: &mut Schematic,
    history: &mut History,
    x: i32,
    y: i32,
    z: i32,
    state: &str,
) -> EditResult {
    let Some(entry) = PaletteEntry::parse_state_string(state) else {
        return EditResult::Error(format!("Invalid block state: '{state}'"));
    };
    let label = format!("Set block ({x}, {y}, {z}) = {}", entry.state_string());
    let state_label = entry.state_string();
    apply(schematic, history, &label, move |s| {
        let changed = operations::set_block(s, x, y, z, entry)?;
        if changed {
            Ok(format!("Set ({x}, {y}, {z}) to {state_label}"))
        } else {
            Err(format!("Block at ({x}, {y}, {z}) already {state_label}"))
        }
    })
}

/// Удалить блок (заменить воздухом).
pub fn remove_block(
    schematic: &mut Schematic,
    history: &mut History,
    x: i32,
    y: i32,
    z: i32,
) -> EditResult {
    let label = format!("Remove block ({x}, {y}, {z})");
    apply(schematic, history, &label, move |s| {
        let changed = operations::remove_block(s, x, y, z)?;
        if changed {
            Ok(format!("Removed block at ({x}, {y}, {z})"))
        } else {
            Err(format!("Block at ({x}, {y}, {z}) is already air"))
        }
    })
}

/// Заменить блок (то же, что `set_block`, отдельная команда для UI).
pub fn replace_block(
    schematic: &mut Schematic,
    history: &mut History,
    x: i32,
    y: i32,
    z: i32,
    state: &str,
) -> EditResult {
    set_block(schematic, history, x, y, z, state)
}

/// Массовая замена блоков.
pub fn mass_replace(
    schematic: &mut Schematic,
    history: &mut History,
    from: &str,
    to: &str,
) -> EditResult {
    let Some(to_entry) = PaletteEntry::parse_state_string(to) else {
        return EditResult::Error(format!("Invalid target block state: '{to}'"));
    };
    let label = format!("Mass replace {from} -> {}", to_entry.state_string());
    apply(schematic, history, &label, move |s| {
        let count = operations::mass_replace(s, from, &to_entry)?;
        if count == 0 {
            Err(format!("No blocks matching '{from}' were found"))
        } else {
            Ok(format!("Replaced {count} block(s) '{from}' -> {}", to_entry.state_string()))
        }
    })
}

/// Повернуть схему на 90° против часовой.
pub fn rotate_schematic(schematic: &mut Schematic, history: &mut History) -> EditResult {
    apply(schematic, history, "Rotate schematic 90°", |s| {
        operations::rotate_schematic(s, 1)?;
        Ok("Rotated schematic by 90°".to_string())
    })
}

/// Отразить схему по оси X.
pub fn mirror_schematic(schematic: &mut Schematic, history: &mut History) -> EditResult {
    apply(schematic, history, "Mirror schematic (X)", |s| {
        operations::mirror_schematic(s, Mirror::X)?;
        Ok("Mirrored schematic along X".to_string())
    })
}

/// Отразить схему по оси Z.
pub fn mirror_schematic_z(schematic: &mut Schematic, history: &mut History) -> EditResult {
    apply(schematic, history, "Mirror schematic (Z)", |s| {
        operations::mirror_schematic(s, Mirror::Z)?;
        Ok("Mirrored schematic along Z".to_string())
    })
}

/// Отменить последнее действие.
pub fn undo(schematic: &mut Schematic, history: &mut History) -> EditResult {
    match history.undo(schematic) {
        Some(label) => EditResult::Ok(format!("Undid: {label}")),
        None => EditResult::Error("Nothing to undo".to_string()),
    }
}

/// Повторить отменённое действие.
pub fn redo(schematic: &mut Schematic, history: &mut History) -> EditResult {
    match history.redo(schematic) {
        Some(label) => EditResult::Ok(format!("Redid: {label}")),
        None => EditResult::Error("Nothing to redo".to_string()),
    }
}

/// Сохранить схему в указанный файл.
pub fn save_as(schematic: &Schematic, path: &std::path::Path) -> EditResult {
    match operations::save_as(schematic, path) {
        Ok(()) => EditResult::Ok(format!("Saved schematic to {}", path.display())),
        Err(err) => EditResult::Error(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schematic::palette::{Palette, PaletteEntry};
    use crate::schematic::region::RegionInfo;
    use crate::schematic::transform::LocalBlockPos;

    fn test_schematic() -> Schematic {
        let mut palette = Palette::new();
        palette.add(PaletteEntry::new("minecraft:air".into(), vec![]));
        palette.add(PaletteEntry::new("minecraft:stone".into(), vec![]));
        palette.add(PaletteEntry::new("minecraft:dirt".into(), vec![]));
        // 2x2x2 with stones at (0,0,0),(1,0,0), dirt at (0,1,0)
        let ids = vec![1u32, 1, 2, 0, 0, 0, 0, 0];
        let region = RegionInfo::from_ids(
            "Main".into(),
            LocalBlockPos::new(0, 0, 0),
            LocalBlockPos::new(2, 2, 2),
            palette,
            &ids,
        )
        .unwrap();
        Schematic::from_regions("Edit Test", vec![region])
    }

    fn count_id(s: &Schematic, block: &str) -> usize {
        s.regions
            .iter()
            .flat_map(|r| r.iter_blocks())
            .filter(|(_, _, _, _, e)| e.block_id == block)
            .count()
    }

    #[test]
    fn set_remove_and_undo_redo() {
        let mut s = test_schematic();
        let mut h = History::new(16);
        assert_eq!(count_id(&s, "minecraft:stone"), 2);
        // set air cell (0,0,1) to stone
        let r = set_block(&mut s, &mut h, 0, 0, 1, "minecraft:stone");
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(count_id(&s, "minecraft:stone"), 3);
        assert!(h.can_undo());
        assert!(!h.can_redo());
        // undo restores
        let r = undo(&mut s, &mut h);
        assert!(r.is_ok());
        assert_eq!(count_id(&s, "minecraft:stone"), 2);
        assert!(h.can_redo());
        // redo re-applies
        let r = redo(&mut s, &mut h);
        assert!(r.is_ok());
        assert_eq!(count_id(&s, "minecraft:stone"), 3);
        // remove block
        let r = remove_block(&mut s, &mut h, 0, 0, 0);
        assert!(r.is_ok());
        assert_eq!(count_id(&s, "minecraft:stone"), 2);
        // new action clears redo
        let _ = set_block(&mut s, &mut h, 1, 1, 1, "minecraft:oak_stairs[facing=east,half=top]");
        assert!(!h.can_redo());
        // outside schematic -> error and no history entry
        let depth = h.undo_depth();
        let r = set_block(&mut s, &mut h, 99, 0, 0, "minecraft:stone");
        assert!(!r.is_ok());
        assert_eq!(h.undo_depth(), depth);
    }

    #[test]
    fn mass_replace_by_id_and_state() {
        let mut s = test_schematic();
        let mut h = History::new(8);
        let r = mass_replace(&mut s, &mut h, "minecraft:stone", "minecraft:oak_planks");
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(count_id(&s, "minecraft:stone"), 0);
        assert_eq!(count_id(&s, "minecraft:oak_planks"), 2);
        assert!(r.message().contains('2'));
        // undo restores stones
        let _ = undo(&mut s, &mut h);
        assert_eq!(count_id(&s, "minecraft:stone"), 2);
        // state-specific replace only touches matching properties
        let _ = set_block(&mut s, &mut h, 0, 0, 1, "minecraft:oak_stairs[facing=east,half=bottom]");
        let _ = set_block(&mut s, &mut h, 1, 0, 1, "minecraft:oak_stairs[facing=west,half=bottom]");
        let r = mass_replace(&mut s, &mut h, "minecraft:oak_stairs[facing=east,half=bottom]", "minecraft:gold_block");
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(count_id(&s, "minecraft:gold_block"), 1);
        assert_eq!(count_id(&s, "minecraft:oak_stairs"), 1);
        // no matches -> error
        let r = mass_replace(&mut s, &mut h, "minecraft:bedrock", "minecraft:stone");
        assert!(!r.is_ok());
    }

    #[test]
    fn rotate_and_mirror_preserve_blocks() {
        let mut s = test_schematic();
        let mut h = History::new(4);
        let before_bounds = s.bounds().unwrap();
        let r = rotate_schematic(&mut s, &mut h);
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(count_id(&s, "minecraft:stone"), 2);
        assert_eq!(count_id(&s, "minecraft:dirt"), 1);
        // R90 maps (x,z)->(-z,x): bounds (0..1, 0..1) -> x in -1..0, z in 0..1
        assert_eq!(s.bounds().unwrap(), (-1, 0, 0, 0, 1, 1));
        assert_eq!(before_bounds.2, 0);
        // four rotations return to original
        let _ = rotate_schematic(&mut s, &mut h);
        let _ = rotate_schematic(&mut s, &mut h);
        let _ = rotate_schematic(&mut s, &mut h);
        assert_eq!(s.bounds().unwrap(), before_bounds);
        assert_eq!(count_id(&s, "minecraft:stone"), 2);
        // mirror X preserves count
        let r = mirror_schematic(&mut s, &mut h);
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(count_id(&s, "minecraft:stone"), 2);
        assert_eq!(count_id(&s, "minecraft:dirt"), 1);
    }

    #[test]
    fn history_depth_limit() {
        let mut s = test_schematic();
        let mut h = History::new(2);
        let _ = set_block(&mut s, &mut h, 0, 0, 1, "minecraft:stone");
        let _ = set_block(&mut s, &mut h, 1, 0, 1, "minecraft:stone");
        let _ = set_block(&mut s, &mut h, 1, 1, 1, "minecraft:dirt");
        assert_eq!(h.undo_depth(), 2);
        let _ = undo(&mut s, &mut h);
        let _ = undo(&mut s, &mut h);
        assert!(undo(&mut s, &mut h).message().contains("Nothing"));
    }
}
