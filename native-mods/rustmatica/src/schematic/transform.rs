//! Позиции и трансформации схемы (вращение вокруг Y и отражение).

/// Позиция блока (координаты схемы или мира).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct LocalBlockPos {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl LocalBlockPos {
    /// Создать новую позицию.
    pub const fn new(x: i32, y: i32, z: i32) -> Self {
        Self { x, y, z }
    }

    /// Применить вращение на `rot` четвертей оборота вокруг Y (1 = 90° против часовой).
    pub fn rotated_by(&self, rot: u8) -> Self {
        let r = (rot % 4) as i32;
        match r {
            0 => *self,
            1 => LocalBlockPos::new(-self.z, self.y, self.x),
            2 => LocalBlockPos::new(-self.x, self.y, -self.z),
            3 => LocalBlockPos::new(self.z, self.y, -self.x),
            _ => *self,
        }
    }

    /// Применить отражение.
    pub fn mirrored_by(&self, mirror: &Mirror) -> Self {
        match mirror {
            Mirror::None => *self,
            Mirror::X => LocalBlockPos::new(-self.x, self.y, self.z),
            Mirror::Z => LocalBlockPos::new(self.x, self.y, -self.z),
            Mirror::XZ => LocalBlockPos::new(-self.x, self.y, -self.z),
        }
    }

    /// Применить смещение (origin placement).
    pub fn offset_by(&self, dx: i32, dy: i32, dz: i32) -> Self {
        LocalBlockPos::new(self.x + dx, self.y + dy, self.z + dz)
    }

    /// Прибавить позицию.
    pub fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y, self.z + other.z)
    }

    /// Вычесть позицию.
    pub fn sub(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y, self.z - other.z)
    }

    /// Проверить, что координаты в пределах мира Minecraft (±30 000 000).
    pub fn is_valid(&self) -> bool {
        const LIMIT: i32 = 30_000_000;
        self.x.abs() <= LIMIT && self.y.abs() <= LIMIT && self.z.abs() <= LIMIT
    }
}

/// Отражение схемы.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mirror {
    #[default]
    None,
    X,
    Z,
    XZ,
}

impl Mirror {
    /// Отражение, сопряжённое вращением на 90° (меняет оси X и Z местами).
    pub fn swapped(self) -> Self {
        match self {
            Mirror::None => Mirror::None,
            Mirror::X => Mirror::Z,
            Mirror::Z => Mirror::X,
            Mirror::XZ => Mirror::XZ,
        }
    }

    /// Следующее отражение по кругу (для UI/команд).
    pub fn next(self) -> Self {
        match self {
            Mirror::None => Mirror::X,
            Mirror::X => Mirror::Z,
            Mirror::Z => Mirror::XZ,
            Mirror::XZ => Mirror::None,
        }
    }

    /// Имя режима для команд/конфигурации.
    pub fn as_str(self) -> &'static str {
        match self {
            Mirror::None => "none",
            Mirror::X => "x",
            Mirror::Z => "z",
            Mirror::XZ => "xz",
        }
    }

    /// Разобрать имя режима.
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "none" | "off" => Some(Mirror::None),
            "x" => Some(Mirror::X),
            "z" => Some(Mirror::Z),
            "xz" | "both" => Some(Mirror::XZ),
            _ => None,
        }
    }
}

/// Вращение вокруг оси Y.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rotation {
    #[default]
    R0,
    R90,
    R180,
    R270,
}

impl Rotation {
    /// Повернуть на 90° против часовой.
    pub fn rotate_ccw(&self) -> Self {
        match self {
            Rotation::R0 => Rotation::R90,
            Rotation::R90 => Rotation::R180,
            Rotation::R180 => Rotation::R270,
            Rotation::R270 => Rotation::R0,
        }
    }

    /// Повернуть на 90° по часовой.
    pub fn rotate_cw(&self) -> Self {
        match self {
            Rotation::R0 => Rotation::R270,
            Rotation::R90 => Rotation::R0,
            Rotation::R180 => Rotation::R90,
            Rotation::R270 => Rotation::R180,
        }
    }

    /// Обратное вращение.
    pub fn inverse(&self) -> Self {
        match self {
            Rotation::R0 => Rotation::R0,
            Rotation::R90 => Rotation::R270,
            Rotation::R180 => Rotation::R180,
            Rotation::R270 => Rotation::R90,
        }
    }

    /// Получить градусное значение.
    pub fn degrees(&self) -> u16 {
        match self {
            Rotation::R0 => 0,
            Rotation::R90 => 90,
            Rotation::R180 => 180,
            Rotation::R270 => 270,
        }
    }

    /// Имя режима для команд/конфигурации.
    pub fn as_str(&self) -> &'static str {
        match self {
            Rotation::R0 => "0",
            Rotation::R90 => "90",
            Rotation::R180 => "180",
            Rotation::R270 => "270",
        }
    }

    /// Разобрать строку вида "0", "90", "180", "270".
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim() {
            "0" => Some(Rotation::R0),
            "90" => Some(Rotation::R90),
            "180" => Some(Rotation::R180),
            "270" => Some(Rotation::R270),
            _ => None,
        }
    }
}

/// Трансформация схемы: сначала вращение, затем отражение.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SchematicTransform {
    pub rotation: Rotation,
    pub mirror: Mirror,
}

impl SchematicTransform {
    /// Создать трансформ.
    pub fn new(rotation: Rotation, mirror: Mirror) -> Self {
        Self { rotation, mirror }
    }

    /// Обратный трансформ: `inverse().transform(transform(p)) == p`.
    ///
    /// Прямой трансформ: `M(R(p))`. Обратный: `R^-1(M(p))`,
    /// что представимо как `M'(R^-1(p))`, где `M'` — отражение с переставленными
    /// при вращении на 90°/270° осями X и Z.
    pub fn inverse(&self) -> Self {
        let rot = self.rotation.inverse();
        let mirror = match self.rotation {
            Rotation::R90 | Rotation::R270 => self.mirror.swapped(),
            Rotation::R0 | Rotation::R180 => self.mirror,
        };
        Self { rotation: rot, mirror }
    }

    /// Применить трансформ к позиции.
    pub fn transform(&self, pos: LocalBlockPos) -> LocalBlockPos {
        let pos = pos.rotated_by(((self.rotation.degrees() / 90) % 4) as u8);
        pos.mirrored_by(&self.mirror)
    }

    /// Применить обратный трансформ к позиции.
    pub fn inverse_transform(&self, pos: LocalBlockPos) -> LocalBlockPos {
        self.inverse().transform(pos)
    }

    /// Применить трансформ к точкам границ (8 углов) и вернуть новые границы.
    pub fn transform_bounds(&self, bounds: (i32, i32, i32, i32, i32, i32)) -> (i32, i32, i32, i32, i32, i32) {
        let (min_x, min_y, min_z, max_x, max_y, max_z) = bounds;
        let xs = [min_x, max_x];
        let ys = [min_y, max_y];
        let zs = [min_z, max_z];
        let mut out_min_x = i32::MAX;
        let mut out_min_y = i32::MAX;
        let mut out_min_z = i32::MAX;
        let mut out_max_x = i32::MIN;
        let mut out_max_y = i32::MIN;
        let mut out_max_z = i32::MIN;
        for &x in &xs {
            for &y in &ys {
                for &z in &zs {
                    let t = self.transform(LocalBlockPos::new(x, y, z));
                    out_min_x = out_min_x.min(t.x);
                    out_min_y = out_min_y.min(t.y);
                    out_min_z = out_min_z.min(t.z);
                    out_max_x = out_max_x.max(t.x);
                    out_max_y = out_max_y.max(t.y);
                    out_max_z = out_max_z.max(t.z);
                }
            }
        }
        (out_min_x, out_min_y, out_min_z, out_max_x, out_max_y, out_max_z)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROTATIONS: [Rotation; 4] = [Rotation::R0, Rotation::R90, Rotation::R180, Rotation::R270];
    const MIRRORS: [Mirror; 4] = [Mirror::None, Mirror::X, Mirror::Z, Mirror::XZ];

    #[test]
    fn inverse_round_trip_all_combinations() {
        let positions = [
            LocalBlockPos::new(0, 0, 0),
            LocalBlockPos::new(1, 2, 3),
            LocalBlockPos::new(-5, 7, 11),
            LocalBlockPos::new(13, -4, -9),
        ];
        for rotation in ROTATIONS {
            for mirror in MIRRORS {
                let t = SchematicTransform::new(rotation, mirror);
                let inv = t.inverse();
                for &p in &positions {
                    let q = t.transform(p);
                    assert_eq!(inv.transform(q), p, "t={t:?} p={p:?} q={q:?}");
                    assert_eq!(t.inverse_transform(q), p, "t={t:?} p={p:?}");
                    assert_eq!(t.transform(inv.transform(p)), p, "t={t:?} p={p:?}");
                }
            }
        }
    }

    #[test]
    fn rotation_and_mirror_keep_y() {
        for rotation in ROTATIONS {
            for mirror in MIRRORS {
                let t = SchematicTransform::new(rotation, mirror);
                let p = LocalBlockPos::new(3, 42, -7);
                assert_eq!(t.transform(p).y, 42);
            }
        }
    }

    #[test]
    fn transform_bounds_are_tight() {
        let t = SchematicTransform::new(Rotation::R90, Mirror::None);
        let b = (0, 0, 0, 2, 3, 4);
        // R90: (x,z) -> (-z,x): x in [-4,0], z in [0,2]
        assert_eq!(t.transform_bounds(b), (-4, 0, 0, 0, 3, 2));
        let inv = t.inverse();
        assert_eq!(inv.transform_bounds(t.transform_bounds(b)), b);
    }

    #[test]
    fn parse_and_format() {
        for r in ROTATIONS {
            assert_eq!(Rotation::parse(r.as_str()), Some(r));
        }
        for m in MIRRORS {
            assert_eq!(Mirror::parse(m.as_str()), Some(m));
        }
        assert_eq!(Rotation::R90.inverse(), Rotation::R270);
        assert_eq!(Mirror::X.swapped(), Mirror::Z);
        assert_eq!(Mirror::XZ.swapped(), Mirror::XZ);
    }
}
