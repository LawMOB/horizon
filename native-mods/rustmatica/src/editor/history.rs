//! Undo/redo история редактирования схемы.

use crate::schematic::litematic::Schematic;

/// Запись истории: состояние схемы до и после операции.
#[derive(Clone, Debug)]
pub struct HistoryEntry {
    /// Описание операции.
    pub label: String,
    /// Схема до операции.
    pub before: Schematic,
    /// Схема после операции.
    pub after: Schematic,
}

/// Стек undo/redo.
#[derive(Default, Clone)]
pub struct History {
    /// Undo стек.
    undo: Vec<HistoryEntry>,
    /// Redo стек.
    redo: Vec<HistoryEntry>,
    /// Максимальная глубина.
    max_depth: usize,
}

impl History {
    /// Создать историю с максимальной глубиной (минимум 1).
    pub fn new(max_depth: usize) -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            max_depth: max_depth.max(1),
        }
    }

    /// Записать новую операцию (очищает redo).
    pub fn record(&mut self, entry: HistoryEntry) {
        self.undo.push(entry);
        while self.undo.len() > self.max_depth {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// Отменить операцию, применив состояние `before` к схеме.
    pub fn undo(&mut self, schematic: &mut Schematic) -> Option<String> {
        let entry = self.undo.pop()?;
        *schematic = entry.before.clone();
        let label = entry.label.clone();
        self.redo.push(entry);
        Some(label)
    }

    /// Повторить отменённую операцию, применив состояние `after`.
    pub fn redo(&mut self, schematic: &mut Schematic) -> Option<String> {
        let entry = self.redo.pop()?;
        *schematic = entry.after.clone();
        let label = entry.label.clone();
        self.undo.push(entry);
        Some(label)
    }

    /// Есть ли что отменять.
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Есть ли что повторять.
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Количество записей в undo.
    pub fn undo_depth(&self) -> usize {
        self.undo.len()
    }

    /// Количество записей в redo.
    pub fn redo_depth(&self) -> usize {
        self.redo.len()
    }

    /// Очистить историю.
    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}
