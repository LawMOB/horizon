//! Выделенная область (две точки).

/// Выделенная область (две точки).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectionArea {
    /// Название выделения.
    pub name: String,
    /// Точка 1.
    pub point1: (i32, i32, i32),
    /// Точка 2.
    pub point2: (i32, i32, i32),
}

impl SelectionArea {
    /// Создать новое выделение.
    pub fn new(name: String, p1: (i32, i32, i32), p2: (i32, i32, i32)) -> Self {
        Self {
            name,
            point1: p1,
            point2: p2,
        }
    }

    /// Нормализованные границы: `(min_x, min_y, min_z, max_x, max_y, max_z)`.
    pub fn bounds(&self) -> (i32, i32, i32, i32, i32, i32) {
        (
            self.point1.0.min(self.point2.0),
            self.point1.1.min(self.point2.1),
            self.point1.2.min(self.point2.2),
            self.point1.0.max(self.point2.0),
            self.point1.1.max(self.point2.1),
            self.point1.2.max(self.point2.2),
        )
    }

    /// Получить размеры области (в блоках).
    pub fn dimensions(&self) -> (i32, i32, i32) {
        let (min_x, min_y, min_z, max_x, max_y, max_z) = self.bounds();
        (
            max_x.saturating_sub(min_x).saturating_add(1),
            max_y.saturating_sub(min_y).saturating_add(1),
            max_z.saturating_sub(min_z).saturating_add(1),
        )
    }

    /// Объём области в блоках.
    pub fn volume(&self) -> usize {
        let (x, y, z) = self.dimensions();
        (x.max(0) as usize) * (y.max(0) as usize) * (z.max(0) as usize)
    }

    /// Проверить, что точка внутри выделения.
    pub fn contains(&self, x: i32, y: i32, z: i32) -> bool {
        let (min_x, min_y, min_z, max_x, max_y, max_z) = self.bounds();
        (min_x..=max_x).contains(&x)
            && (min_y..=max_y).contains(&y)
            && (min_z..=max_z).contains(&z)
    }

    /// Пустое ли выделение (точки совпадают).
    pub fn is_incomplete(&self) -> bool {
        self.point1 == self.point2
    }

    /// Строковое представление для сохранения в state.json.
    pub fn encode(&self) -> String {
        format!(
            "{}|{}|{}|{}|{}|{}|{}",
            self.name, self.point1.0, self.point1.1, self.point1.2, self.point2.0, self.point2.1, self.point2.2
        )
    }

    /// Разобрать строку из [`Self::encode`].
    pub fn decode(text: &str) -> Option<Self> {
        let parts: Vec<&str> = text.split('|').collect();
        if parts.len() != 7 {
            return None;
        }
        let parse = |s: &str| s.parse::<i32>().ok();
        Some(Self {
            name: parts[0].to_string(),
            point1: (parse(parts[1])?, parse(parts[2])?, parse(parts[3])?),
            point2: (parse(parts[4])?, parse(parts[5])?, parse(parts[6])?),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_and_dimensions_normalize_points() {
        let s = SelectionArea::new("a".into(), (10, 5, -2), (4, 8, 3));
        assert_eq!(s.bounds(), (4, 5, -2, 10, 8, 3));
        assert_eq!(s.dimensions(), (7, 4, 6));
        assert_eq!(s.volume(), 168);
        assert!(s.contains(4, 5, -2));
        assert!(s.contains(10, 8, 3));
        assert!(!s.contains(11, 5, -2));
        assert!(!s.is_incomplete());
        assert!(SelectionArea::new("b".into(), (1, 2, 3), (1, 2, 3)).is_incomplete());
    }

    #[test]
    fn encode_decode_round_trip() {
        let s = SelectionArea::new("house".into(), (-1, 2, -3), (4, 5, 6));
        assert_eq!(SelectionArea::decode(&s.encode()), Some(s));
        assert!(SelectionArea::decode("bad").is_none());
    }
}
