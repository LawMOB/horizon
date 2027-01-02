//! Экран выделения.

/// Состояние экрана выделения.
#[derive(Clone, Debug, Default)]
pub struct SelectionScreen {
    /// Точка 1 (x, y, z).
    pub point1: Option<[i32; 3]>,
    /// Точка 2 (x, y, z).
    pub point2: Option<[i32; 3]>,
    /// Имя выделения.
    pub name: String,
    /// Ручной ввод координат.
    pub manual_input: bool,
}

impl SelectionScreen {
    /// Создать новый.
    pub fn new() -> Self {
        Self::default()
    }

    /// Установить точку 1.
    pub fn set_point1(&mut self, x: i32, y: i32, z: i32) {
        self.point1 = Some([x, y, z]);
    }

    /// Установить точку 2.
    pub fn set_point2(&mut self, x: i32, y: i32, z: i32) {
        self.point2 = Some([x, y, z]);
    }

    /// Очистить.
    pub fn clear(&mut self) {
        self.point1 = None;
        self.point2 = None;
    }

    /// Есть ли полное выделение.
    pub fn is_complete(&self) -> bool {
        self.point1.is_some() && self.point2.is_some()
    }

    /// Размеры выделения.
    pub fn dimensions(&self) -> Option<[i32; 3]> {
        let p1 = self.point1?;
        let p2 = self.point2?;
        Some([
            (p1[0]..=p2[0]).count() as i32,
            (p1[1]..=p2[1]).count() as i32,
            (p1[2]..=p2[2]).count() as i32,
        ])
    }
}
