//! Размещение схемы.
//!
//! Одно размещение содержит ссылку на схему + настройки отображения.

use std::sync::Arc;
use uuid::Uuid;

use crate::placement::selection::SelectionArea;
use crate::schematic::litematic::Schematic;
use crate::schematic::palette::PaletteEntry;
use crate::schematic::transform::{LocalBlockPos, Mirror, Rotation, SchematicTransform};

/// Режим фильтрации слоёв.
///
/// Номера слоёв отсчитываются от нижней границы схемы (`0` — самый нижний слой).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayerMode {
    /// Один слой.
    Single { layer: i32 },
    /// Диапазон слоёв.
    Range { min_layer: i32, max_layer: i32 },
    /// Все над.
    AllAbove { min_layer: i32 },
    /// Все под.
    AllBelow { max_layer: i32 },
    /// Текущий слой игрока.
    PlayerLayer,
    /// Все слои.
    All,
}

impl Default for LayerMode {
    fn default() -> Self {
        Self::All
    }
}

/// Режим перемещения размещения.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlacementMode {
    /// Свободное размещение: ставится по позиции игрока и смещается по X/Y/Z.
    Free,
    /// Привязка к прицелу: край схемы ставится на блок под прицелом.
    Crosshair,
}

impl Default for PlacementMode {
    fn default() -> Self {
        Self::Free
    }
}

impl PlacementMode {
    /// Имя режима для сохранения/команд.
    pub fn as_str(&self) -> &'static str {
        match self {
            PlacementMode::Free => "free",
            PlacementMode::Crosshair => "crosshair",
        }
    }

    /// Разобрать имя режима.
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "free" | "player" => Some(PlacementMode::Free),
            "crosshair" | "aim" | "bind" | "look" => Some(PlacementMode::Crosshair),
            _ => None,
        }
    }

    /// Следующий режим по кругу.
    pub fn next(&self) -> Self {
        match self {
            PlacementMode::Free => PlacementMode::Crosshair,
            PlacementMode::Crosshair => PlacementMode::Free,
        }
    }
}

/// Стиль рендера.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RenderStyle {
    /// Все блоки.
    All,
    /// Только отсутствующие.
    Missing,
    /// Только неправильные.
    WrongBlock,
    /// Контур региона.
    RegionOutline,
    /// Маркер начала.
    OriginMarker,
}

impl Default for RenderStyle {
    fn default() -> Self {
        Self::All
    }
}

impl RenderStyle {
    /// Имя стиля для команд.
    pub fn as_str(&self) -> &'static str {
        match self {
            RenderStyle::All => "all",
            RenderStyle::Missing => "missing",
            RenderStyle::WrongBlock => "wrong",
            RenderStyle::RegionOutline => "outline",
            RenderStyle::OriginMarker => "origin",
        }
    }

    /// Разобрать имя стиля.
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "all" => Some(RenderStyle::All),
            "missing" => Some(RenderStyle::Missing),
            "wrong" | "wrong_block" | "wrongblock" => Some(RenderStyle::WrongBlock),
            "outline" | "region" | "region_outline" => Some(RenderStyle::RegionOutline),
            "origin" | "marker" => Some(RenderStyle::OriginMarker),
            _ => None,
        }
    }
}

/// Режим сравнения.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ComparisonMode {
    #[default]
    Off,
    On,
    OnHighlight,
}

impl ComparisonMode {
    /// Имя режима для команд.
    pub fn as_str(&self) -> &'static str {
        match self {
            ComparisonMode::Off => "off",
            ComparisonMode::On => "on",
            ComparisonMode::OnHighlight => "highlight",
        }
    }

    /// Разобрать имя режима.
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "off" | "none" => Some(ComparisonMode::Off),
            "on" | "check" => Some(ComparisonMode::On),
            "highlight" | "only" => Some(ComparisonMode::OnHighlight),
            _ => None,
        }
    }
}

/// Один не воздушный блок размещения с мировыми и схемными координатами.
#[derive(Clone, Copy, Debug)]
pub struct PlacementBlock<'a> {
    /// Координаты в мире.
    pub world: LocalBlockPos,
    /// Координаты в схеме (до трансформации).
    pub schematic: LocalBlockPos,
    /// Слой схемы (0 — нижний).
    pub layer: i32,
    /// Запись палитры.
    pub entry: &'a PaletteEntry,
}

/// Размещение одной схемы.
#[derive(Clone, Debug)]
pub struct Placement {
    /// Уникальный ID размещения.
    pub id: Uuid,
    /// Ссылка на схему.
    pub schematic: Arc<Schematic>,
    /// Измерение.
    pub dimension: String,
    /// Начало координат в мире (куда попадает (0,0,0) схемы).
    pub origin: LocalBlockPos,
    /// Вращение.
    pub rotation: Rotation,
    /// Отражение.
    pub mirror: Mirror,
    /// Прозрачность (0–255).
    pub opacity: u8,
    /// Режим слоёв.
    pub layer_mode: LayerMode,
    /// Стиль рендера.
    pub render_style: RenderStyle,
    /// Режим сравнения.
    pub comparison_mode: ComparisonMode,
    /// Выделенная область (если есть).
    pub selection: Option<SelectionArea>,
    /// Активно ли размещение.
    pub visible: bool,
    /// Режим перемещения (Free / Crosshair).
    pub placement_mode: PlacementMode,
    /// Идёт ли сейчас позиционирование (не сохраняется в state.json).
    pub moving: bool,
}

impl Placement {
    /// Создать новое размещение.
    pub fn new(schematic: Arc<Schematic>, origin: LocalBlockPos) -> Self {
        Self {
            id: Uuid::new_v4(),
            schematic,
            dimension: "minecraft:overworld".to_string(),
            origin,
            rotation: Rotation::R0,
            mirror: Mirror::None,
            opacity: 255,
            layer_mode: LayerMode::default(),
            render_style: RenderStyle::All,
            comparison_mode: ComparisonMode::Off,
            selection: None,
            visible: true,
            placement_mode: PlacementMode::default(),
            moving: false,
        }
    }

    /// Повернуть на 90° против часовой.
    pub fn rotate_ccw(&mut self) {
        self.rotation = self.rotation.rotate_ccw();
    }

    /// Повернуть на 90° по часовой.
    pub fn rotate_cw(&mut self) {
        self.rotation = self.rotation.rotate_cw();
    }

    /// Поменять отражение.
    pub fn toggle_mirror(&mut self) {
        self.mirror = self.mirror.next();
    }

    /// Изменить непрозрачность.
    pub fn set_opacity(&mut self, opacity: u8) {
        self.opacity = opacity;
    }

    /// Установить режим слоёв.
    pub fn set_layer_mode(&mut self, mode: LayerMode) {
        self.layer_mode = mode;
    }

    /// Изменить стиль рендера.
    pub fn set_render_style(&mut self, style: RenderStyle) {
        self.render_style = style;
    }

    /// Изменить режим сравнения.
    pub fn set_comparison_mode(&mut self, mode: ComparisonMode) {
        self.comparison_mode = mode;
    }

    /// Переключить видимость.
    pub fn toggle_visibility(&mut self) {
        self.visible = !self.visible;
    }

    /// Установить режим перемещения.
    pub fn set_placement_mode(&mut self, mode: PlacementMode) {
        self.placement_mode = mode;
    }

    /// Сместить origin на delta по X/Y/Z.
    pub fn shift_origin(&mut self, dx: i32, dy: i32, dz: i32) {
        self.origin = LocalBlockPos::new(
            self.origin.x.saturating_add(dx),
            self.origin.y.saturating_add(dy),
            self.origin.z.saturating_add(dz),
        );
    }

    /// Origin, при котором минимальный угол (край) схемы в мире попадает в `target`.
    pub fn origin_for_world_min(&self, target: LocalBlockPos) -> LocalBlockPos {
        match self.schematic.bounds() {
            Some(bounds) => {
                let tb = self.transform().transform_bounds(bounds);
                LocalBlockPos::new(
                    target.x.saturating_sub(tb.0),
                    target.y.saturating_sub(tb.1),
                    target.z.saturating_sub(tb.2),
                )
            }
            None => target,
        }
    }

    /// Текущая трансформация схемы.
    pub fn transform(&self) -> SchematicTransform {
        SchematicTransform::new(self.rotation, self.mirror)
    }

    /// Прямое преобразование: координаты схемы -> координаты мира.
    pub fn schematic_to_world(&self, sx: i32, sy: i32, sz: i32) -> (i32, i32, i32) {
        let t = self
            .transform()
            .transform(LocalBlockPos::new(sx, sy, sz));
        (
            self.origin.x.saturating_add(t.x),
            self.origin.y.saturating_add(t.y),
            self.origin.z.saturating_add(t.z),
        )
    }

    /// Обратное преобразование: мировые координаты -> координаты схемы.
    /// Точная инверсия [`Self::schematic_to_world`].
    pub fn world_to_schematic(&self, wx: i32, wy: i32, wz: i32) -> Option<(i32, i32, i32)> {
        let dx = wx.checked_sub(self.origin.x)?;
        let dy = wy.checked_sub(self.origin.y)?;
        let dz = wz.checked_sub(self.origin.z)?;
        let p = LocalBlockPos::new(dx, dy, dz);
        let inv = self.transform().inverse();
        let s = inv.transform(p);
        Some((s.x, s.y, s.z))
    }

    /// Границы схемы в её собственных координатах.
    pub fn schematic_bounds(&self) -> Option<(i32, i32, i32, i32, i32, i32)> {
        self.schematic.bounds()
    }

    /// Границы размещения в мировых координатах.
    pub fn world_bounds(&self) -> Option<(i32, i32, i32, i32, i32, i32)> {
        let bounds = self.schematic.bounds()?;
        let (min_x, min_y, min_z, max_x, max_y, max_z) = self.transform().transform_bounds(bounds);
        Some((
            self.origin.x.saturating_add(min_x),
            self.origin.y.saturating_add(min_y),
            self.origin.z.saturating_add(min_z),
            self.origin.x.saturating_add(max_x),
            self.origin.y.saturating_add(max_y),
            self.origin.z.saturating_add(max_z),
        ))
    }

    /// Проверить, что мировая позиция внутри размещённой схемы.
    pub fn contains(&self, wx: i32, wy: i32, wz: i32) -> bool {
        let Some((min_x, min_y, min_z, max_x, max_y, max_z)) = self.schematic_bounds() else {
            return false;
        };
        let Some((sx, sy, sz)) = self.world_to_schematic(wx, wy, wz) else {
            return false;
        };
        (min_x..=max_x).contains(&sx)
            && (min_y..=max_y).contains(&sy)
            && (min_z..=max_z).contains(&sz)
    }

    /// Локальный слой схемы для схемной Y-координаты.
    pub fn layer_of_schematic_y(&self, sy: i32) -> i32 {
        let min_y = self.schematic.bounds().map(|b| b.1).unwrap_or(0);
        sy - min_y
    }

    /// Локальный слой схемы для мировой Y-координаты (если Y в схеме).
    pub fn layer_of_world_y(&self, wy: i32) -> i32 {
        let sy = wy - self.origin.y;
        self.layer_of_schematic_y(sy)
    }

    /// Проверить локальный слой схемы (без учёта позиции игрока).
    pub fn passes_layer_filter(&self, local_layer: i32) -> bool {
        match self.layer_mode {
            LayerMode::Single { layer } => local_layer == layer,
            LayerMode::Range {
                min_layer,
                max_layer,
            } => {
                let (lo, hi) = if min_layer <= max_layer {
                    (min_layer, max_layer)
                } else {
                    (max_layer, min_layer)
                };
                (lo..=hi).contains(&local_layer)
            }
            LayerMode::AllAbove { min_layer } => local_layer >= min_layer,
            LayerMode::AllBelow { max_layer } => local_layer <= max_layer,
            LayerMode::PlayerLayer => true,
            LayerMode::All => true,
        }
    }

    /// Проверить слой с учётом мировой Y игрока (для режима `PlayerLayer`).
    pub fn layer_matches(&self, local_layer: i32, player_world_y: Option<i32>) -> bool {
        match self.layer_mode {
            LayerMode::PlayerLayer => match player_world_y {
                Some(py) => local_layer == self.layer_of_world_y(py),
                None => true,
            },
            _ => self.passes_layer_filter(local_layer),
        }
    }

    /// Проверить мировую Y-координату по фильтру слоёв (без игрока).
    pub fn passes_layer_filter_world_y(&self, wy: i32) -> bool {
        self.passes_layer_filter(self.layer_of_world_y(wy))
    }

    /// Допустимый диапазон Y-координат схемы (включительно) для текущего
    /// фильтра слоёв. `min_schematic_y` — нижняя граница схемы.
    pub fn schematic_y_range(
        &self,
        player_world_y: Option<i32>,
        min_schematic_y: i32,
    ) -> (i32, i32) {
        match &self.layer_mode {
            LayerMode::Single { layer } => {
                let y = min_schematic_y.saturating_add(*layer);
                (y, y)
            }
            LayerMode::Range {
                min_layer,
                max_layer,
            } => {
                let (lo, hi) = if min_layer <= max_layer {
                    (*min_layer, *max_layer)
                } else {
                    (*max_layer, *min_layer)
                };
                (
                    min_schematic_y.saturating_add(lo),
                    min_schematic_y.saturating_add(hi),
                )
            }
            LayerMode::AllAbove { min_layer } => (
                min_schematic_y.saturating_add(*min_layer),
                i32::MAX,
            ),
            LayerMode::AllBelow { max_layer } => (
                i32::MIN,
                min_schematic_y.saturating_add(*max_layer),
            ),
            LayerMode::PlayerLayer => match player_world_y {
                Some(py) => {
                    let y = py.saturating_sub(self.origin.y);
                    (y, y)
                }
                None => (i32::MIN, i32::MAX),
            },
            LayerMode::All => (i32::MIN, i32::MAX),
        }
    }

    /// Итератор по не воздушным блокам размещения с учётом слоёв и видимости.
    pub fn iter_blocks(&self, player_world_y: Option<i32>) -> PlacementBlockIter<'_> {
        PlacementBlockIter::new(self, player_world_y, false)
    }

    /// Итератор по всем не воздушным блокам размещения без фильтра слоёв
    /// (используется для построения пространственного кэша рендера).
    pub fn iter_blocks_unfiltered(&self) -> PlacementBlockIter<'_> {
        PlacementBlockIter::new(self, None, true)
    }
}

/// Итератор по видимым не воздушным блокам размещения.
pub struct PlacementBlockIter<'a> {
    placement: &'a Placement,
    region_index: usize,
    index: usize,
    origin: LocalBlockPos,
    transform: SchematicTransform,
    min_schematic_y: i32,
    layer_min_sy: i32,
    layer_max_sy: i32,
    ignore_layers: bool,
    identity_transform: bool,
}

impl<'a> PlacementBlockIter<'a> {
    fn new(placement: &'a Placement, player_world_y: Option<i32>, ignore_layers: bool) -> Self {
        let min_schematic_y = placement
            .schematic
            .bounds()
            .map(|b| b.1)
            .unwrap_or(0);
        let (layer_min_sy, layer_max_sy) = if ignore_layers {
            (i32::MIN, i32::MAX)
        } else {
            placement.schematic_y_range(player_world_y, min_schematic_y)
        };
        let transform = placement.transform();
        let identity_transform =
            transform.rotation == Rotation::R0 && transform.mirror == Mirror::None;
        Self {
            placement,
            region_index: 0,
            index: 0,
            origin: placement.origin,
            transform,
            min_schematic_y,
            layer_min_sy,
            layer_max_sy,
            ignore_layers,
            identity_transform,
        }
    }
}

/// Результат одного шага итератора блоков с бюджетом по сырым клеткам.
pub enum BlockIterStep<'a> {
    /// Очередной не воздушный видимый блок.
    Block(PlacementBlock<'a>),
    /// Бюджет клеток исчерпан; курсор сохранён, можно продолжить позже.
    Pending,
    /// Все регионы пройдены.
    Done,
}

impl<'a> PlacementBlockIter<'a> {
    /// Текущий курсор `(region_index, cell_index)` для возобновления обхода.
    pub fn cursor(&self) -> (usize, usize) {
        (self.region_index, self.index)
    }

    /// Создать итератор, продолжающий обход с сохранённого курсора.
    pub fn from_cursor(
        placement: &'a Placement,
        player_world_y: Option<i32>,
        region_index: usize,
        index: usize,
    ) -> Self {
        let mut iter = Self::new(placement, player_world_y, false);
        iter.region_index = region_index;
        iter.index = index;
        iter
    }

    /// Шаг обхода с бюджетом по числу просмотренных клеток региона (включая
    /// воздух и отфильтрованные слои). Позволяет сканировать огромные схемы
    /// порциями, не зависая на разреженных регионах.
    pub fn step_budgeted(&mut self, budget: &mut usize) -> BlockIterStep<'a> {
        let regions = &self.placement.schematic.regions;
        loop {
            if self.region_index >= regions.len() {
                return BlockIterStep::Done;
            }
            if *budget == 0 {
                return BlockIterStep::Pending;
            }
            let region = &regions[self.region_index];
            let volume = region.volume();
            if self.index >= volume {
                self.region_index += 1;
                self.index = 0;
                continue;
            }
            let index = self.index;
            self.index += 1;
            *budget = budget.saturating_sub(1);
            let id = if region.palette.len() <= 1 {
                0
            } else {
                crate::schematic::region::packed_get(&region.blocks, region.bits(), index)
            };
            let Some(entry) = region.palette.get(id) else {
                continue;
            };
            if entry.is_air() {
                continue;
            }
            let sx_size = region.size.x as usize;
            let sz_size = region.size.z as usize;
            if sx_size == 0 || sz_size == 0 {
                continue;
            }
            let lx = (index % sx_size) as i32;
            let lz = ((index / sx_size) % sz_size) as i32;
            let ly = (index / (sx_size * sz_size)) as i32;
            let sx = region.position.x + lx;
            let sy = region.position.y + ly;
            let sz = region.position.z + lz;
            if !self.ignore_layers && (sy < self.layer_min_sy || sy > self.layer_max_sy) {
                continue;
            }
            let (tx, ty, tz) = if self.identity_transform {
                (sx, sy, sz)
            } else {
                let t = self.transform.transform(LocalBlockPos::new(sx, sy, sz));
                (t.x, t.y, t.z)
            };
            let wx = self.origin.x.saturating_add(tx);
            let wy = self.origin.y.saturating_add(ty);
            let wz = self.origin.z.saturating_add(tz);
            let layer = sy - self.min_schematic_y;
            return BlockIterStep::Block(PlacementBlock {
                world: LocalBlockPos::new(wx, wy, wz),
                schematic: LocalBlockPos::new(sx, sy, sz),
                layer,
                entry,
            });
        }
    }
}

impl<'a> Iterator for PlacementBlockIter<'a> {
    type Item = PlacementBlock<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        let mut budget = usize::MAX;
        match self.step_budgeted(&mut budget) {
            BlockIterStep::Block(block) => Some(block),
            BlockIterStep::Pending | BlockIterStep::Done => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schematic::palette::{Palette, PaletteEntry};
    use crate::schematic::region::RegionInfo;

    fn test_placement() -> Placement {
        let mut palette = Palette::new();
        palette.add(PaletteEntry::new("minecraft:air".into(), vec![]));
        palette.add(PaletteEntry::new("minecraft:stone".into(), vec![]));
        // 2x3x2 region at position (0,0,0), with some non-air blocks
        let size = LocalBlockPos::new(2, 3, 2);
        let mut ids = vec![0u32; 12];
        ids[0] = 1; // (0,0,0)
        ids[1] = 1; // (1,0,0)
        ids[6] = 1; // (0,1,0)? index (y*sz+z)*sx+x: 6 -> y=1,z=1,x=0
        ids[10] = 1; // y=2,z=1,x=0
        let region = RegionInfo::from_ids(
            "Main".into(),
            LocalBlockPos::new(0, 0, 0),
            size,
            palette,
            &ids,
        )
        .unwrap();
        let schematic = Arc::new(Schematic::from_regions("Test", vec![region]));
        Placement::new(schematic, LocalBlockPos::new(100, 64, -20))
    }

    #[test]
    fn world_to_schematic_is_exact_inverse() {
        let mut p = test_placement();
        p.origin = LocalBlockPos::new(10, 70, -5);
        for rotation in [Rotation::R0, Rotation::R90, Rotation::R180, Rotation::R270] {
            for mirror in [Mirror::None, Mirror::X, Mirror::Z, Mirror::XZ] {
                p.rotation = rotation;
                p.mirror = mirror;
                for x in -2..=3 {
                    for y in 0..=3 {
                        for z in -2..=3 {
                            let (wx, wy, wz) = p.schematic_to_world(x, y, z);
                            let back = p.world_to_schematic(wx, wy, wz).unwrap();
                            assert_eq!(back, (x, y, z), "{rotation:?} {mirror:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn contains_matches_transformed_bounds() {
        let mut p = test_placement();
        p.origin = LocalBlockPos::new(10, 70, -5);
        for rotation in [Rotation::R0, Rotation::R90, Rotation::R180, Rotation::R270] {
            for mirror in [Mirror::None, Mirror::X, Mirror::Z, Mirror::XZ] {
                p.rotation = rotation;
                p.mirror = mirror;
                let (min_x, min_y, min_z, max_x, max_y, max_z) = p.world_bounds().unwrap();
                // block (0,0,0) of schematic
                let inside = p.schematic_to_world(0, 0, 0);
                assert!(p.contains(inside.0, inside.1, inside.2));
                // schematic max corner must be the opposite corner of world bounds
                let far = p.schematic_to_world(1, 2, 1);
                assert_eq!(
                    (min_x, min_y, min_z, max_x, max_y, max_z),
                    (
                        inside.0.min(far.0),
                        inside.1.min(far.1),
                        inside.2.min(far.2),
                        inside.0.max(far.0),
                        inside.1.max(far.1),
                        inside.2.max(far.2),
                    )
                );
                assert!(!p.contains(max_x + 1, inside.1, inside.2));
                assert!(!p.contains(inside.0, min_y - 1, inside.2));
            }
        }
    }

    #[test]
    fn layer_filter_uses_local_layers() {
        let mut p = test_placement();
        p.origin = LocalBlockPos::new(0, 64, 0);
        p.set_layer_mode(LayerMode::Single { layer: 1 });
        // world y=65 is schematic y=1 -> local layer 1
        assert!(p.passes_layer_filter_world_y(65));
        assert!(!p.passes_layer_filter_world_y(64));
        assert!(!p.passes_layer_filter_world_y(66));
        p.set_layer_mode(LayerMode::Range {
            min_layer: 1,
            max_layer: 2,
        });
        assert!(p.passes_layer_filter_world_y(65));
        assert!(p.passes_layer_filter_world_y(66));
        assert!(!p.passes_layer_filter_world_y(64));
        p.set_layer_mode(LayerMode::AllAbove { min_layer: 2 });
        assert!(p.passes_layer_filter_world_y(66));
        assert!(!p.passes_layer_filter_world_y(65));
        p.set_layer_mode(LayerMode::AllBelow { max_layer: 0 });
        assert!(p.passes_layer_filter_world_y(64));
        assert!(!p.passes_layer_filter_world_y(65));
        p.set_layer_mode(LayerMode::PlayerLayer);
        assert!(p.layer_matches(2, Some(66)));
        assert!(!p.layer_matches(1, Some(66)));
    }

    #[test]
    fn origin_for_world_min_aligns_edge_for_all_transforms() {
        let mut p = test_placement();
        p.origin = LocalBlockPos::new(10, 70, -5);
        let target = LocalBlockPos::new(3, 64, 8);
        for rotation in [Rotation::R0, Rotation::R90, Rotation::R180, Rotation::R270] {
            for mirror in [Mirror::None, Mirror::X, Mirror::Z, Mirror::XZ] {
                p.rotation = rotation;
                p.mirror = mirror;
                let old_origin = p.origin;
                let new_origin = p.origin_for_world_min(target);
                p.origin = new_origin;
                let (min_x, min_y, min_z, _, _, _) = p.world_bounds().unwrap();
                assert_eq!((min_x, min_y, min_z), (target.x, target.y, target.z));
                p.origin = old_origin;
            }
        }
        p.shift_origin(2, -3, 5);
        assert_eq!(p.origin, LocalBlockPos::new(12, 67, 0));
        assert_eq!(PlacementMode::parse("crosshair"), Some(PlacementMode::Crosshair));
        assert_eq!(PlacementMode::parse("aim"), Some(PlacementMode::Crosshair));
        assert_eq!(PlacementMode::parse("free"), Some(PlacementMode::Free));
        assert_eq!(PlacementMode::Free.next(), PlacementMode::Crosshair);
        assert_eq!(PlacementMode::Crosshair.next(), PlacementMode::Free);
    }

    #[test]
    fn iter_blocks_filters_air_and_layers() {
        let mut p = test_placement();
        p.origin = LocalBlockPos::new(0, 64, 0);
        let all: Vec<_> = p.iter_blocks(Some(64)).collect();
        assert_eq!(all.len(), 4);
        assert!(all.iter().all(|b| b.entry.block_id == "minecraft:stone"));
        p.set_layer_mode(LayerMode::Single { layer: 0 });
        let bottom: Vec<_> = p.iter_blocks(Some(64)).collect();
        assert_eq!(bottom.len(), 2);
        assert!(bottom.iter().all(|b| b.layer == 0));
        p.set_layer_mode(LayerMode::PlayerLayer);
        // player at world y 65 -> layer 1 -> one block at (0,1,0) in schematic (index 6 => x=0,y=1,z=1)
        let player_layer: Vec<_> = p.iter_blocks(Some(65)).collect();
        assert_eq!(player_layer.len(), 1);
        assert_eq!(player_layer[0].schematic, LocalBlockPos::new(0, 1, 1));
    }
}
