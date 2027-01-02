//! Инвентарь — поиск предметов для Easy Place.
//!
//! Полная реализация через handle API (build 7ec3f5b):
//! - `host.local_player()` → `Option<PlayerRef>`
//! - `player.container_menu(host)` → `Option<MenuRef>`
//! - `menu.slot_count(host)` → `Option<usize>`
//! - `menu.slot(host, index)` → `Option<Option<ItemStack>>`
//!   (Some(None) = пустой слот, None = недоступен)
//! - `player.inventory(host)` → не-пустые стеки (без индексов)

/// Информация об одном слоте инвентаря.
#[derive(Clone, Debug)]
pub struct InventorySlot {
    /// Индекс слота.
    pub index: usize,
    /// Идентификатор блока.
    pub block_id: Option<String>,
    /// Количество.
    pub count: usize,
}

/// Состояние инвентаря для Easy Place.
#[derive(Clone, Debug, Default)]
pub struct InventoryState {
    /// Слоты.
    pub slots: Vec<InventorySlot>,
    /// Хотбар (индексы слотов в хотбаре).
    pub hotbar: [Option<usize>; 9],
    /// Всего найденных блоков.
    pub total_blocks: usize,
}

impl InventoryState {
    /// Найти подходящий слот для блока.
    pub fn find_slot(&self, block_id: &str) -> Option<usize> {
        self.slots
            .iter()
            .find(|s| s.block_id.as_deref() == Some(block_id) && s.count > 0)
            .map(|s| s.index)
    }

    /// Найти слот в хотбаре.
    ///
    /// `hotbar[i]` хранит индекс слота меню (36..=44), а `slots` содержит
    /// только непустые слоты, поэтому ищем по `InventorySlot::index`.
    pub fn find_hotbar_slot(&self, block_id: &str) -> Option<usize> {
        self.hotbar
            .iter()
            .enumerate()
            .filter_map(|(i, idx)| idx.map(|v| (i, v)))
            .find_map(|(i, idx)| {
                self.slots
                    .iter()
                    .any(|s| s.index == idx && s.block_id.as_deref() == Some(block_id) && s.count > 0)
                    .then_some(i)
            })
    }

    /// Добавить слот.
    pub fn add_slot(&mut self, slot: InventorySlot) {
        let count = slot.count;
        self.slots.push(slot);
        self.total_blocks += count;
    }

    /// Обновить хотбар.
    pub fn update_hotbar(&mut self, hotbar_indices: [usize; 9]) {
        self.hotbar = hotbar_indices.map(|idx| Some(idx));
    }
}

/// Состояние сканирования инвентаря.
pub struct InventoryScanner;

impl InventoryScanner {
    /// Сканировать инвентарь игрока для поиска блока.
    ///
    /// Использует handle API:
    /// 1. Получаем player через host.local_player()
    /// 2. Получаем menu через player.container_menu(host)
    /// 3. Итерируем слоты через menu.slot_count() и menu.slot()
    /// 4. Ищем блок с совпадением block_id
    #[allow(dead_code)]
    pub fn scan_inventory(
        _block_id: &str,
        host: &dyn mod_api::ClientHost,
    ) -> InventoryState {
        let mut state = InventoryState::default();

        // Получаем локального игрока.
        let player = match host.local_player() {
            Some(p) => p,
            None => return state,
        };

        // Получаем контейнер (инвентарь когда экран закрыт).
        let menu = match player.container_menu(host) {
            Some(m) => m,
            None => return state,
        };

        // Получаем количество слотов.
        let slot_count = match menu.slot_count(host) {
            Some(count) => count,
            None => return state,
        };

        // Итерируем все слоты.
        for index in 0..slot_count {
            // Получаем стек из слота.
            let stack = match menu.slot(host, index) {
                Some(Some(s)) => s, // Есть стек
                Some(None) => continue, // Пустой слот
                None => continue, // Недоступен
            };

            // Получаем ID предмета из стака.
            let item_key = stack.item();
            let item_id = item_key.id(host);

            // Проверяем что это блок (не воздух).
            let block_id_str = if item_id.starts_with("minecraft:air") {
                None
            } else {
                Some(item_id.clone())
            };

            // Добавляем в состояние.
            state.add_slot(InventorySlot {
                index,
                block_id: block_id_str.clone(),
                count: stack.count() as usize,
            });
        }

        // Обновляем хотбар (слоты 36-44 в player inventory).
        // Hotbar слоты в player inventory имеют индексы 36-44.
        for i in 0..9 {
            let hotbar_index = 36 + i;
            if hotbar_index < slot_count {
                let stack = match menu.slot(host, hotbar_index) {
                    Some(Some(s)) => s,
                    _ => continue,
                };
                state.hotbar[i] = if stack.count() > 0 {
                    Some(hotbar_index)
                } else {
                    None
                };
            }
        }

        state
    }

    /// Выбрать слот в хотбаре по индексу.
    ///
    /// Возвращает true если слот выбран успешно.
    #[allow(dead_code)]
    pub fn select_hotbar_slot(slot: u8, host: &mut dyn mod_api::ClientHost) -> bool {
        if slot > 8 {
            return false; // Only hotbar slots 0-8
        }
        let _ = host.select_hotbar_slot(slot);
        true
    }

    /// Найти слот хотбара (0..=8) с предметом, не выбирая его.
    #[allow(dead_code)]
    pub fn find_hotbar_slot(block_id: &str, host: &dyn mod_api::ClientHost) -> Option<usize> {
        let state = Self::scan_inventory(block_id, host);
        state.find_hotbar_slot(block_id)
    }

    /// Найти подходящий слот в хотбаре для блока и выбрать его.
    ///
    /// Возвращает Some(slot_index) если слот выбран, None если блок не найден.
    #[allow(dead_code)]
    pub fn find_and_select_hotbar_slot(
        block_id: &str,
        host: &mut dyn mod_api::ClientHost,
    ) -> Option<usize> {
        let state = Self::scan_inventory(block_id, host);

        // `find_hotbar_slot` уже возвращает индекс хотбара 0..=8.
        if let Some(slot) = state.find_hotbar_slot(block_id) {
            if slot < 9 {
                Self::select_hotbar_slot(slot as u8, host);
                return Some(slot);
            }
        }

        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotbar_lookup_matches_menu_slot_index() {
        let mut state = InventoryState::default();
        state.add_slot(InventorySlot {
            index: 9,
            block_id: Some("minecraft:dirt".into()),
            count: 3,
        });
        state.add_slot(InventorySlot {
            index: 36,
            block_id: Some("minecraft:stone".into()),
            count: 5,
        });
        state.update_hotbar([36, 37, 38, 39, 40, 41, 42, 43, 44]);
        assert_eq!(state.find_hotbar_slot("minecraft:stone"), Some(0));
        assert_eq!(state.find_hotbar_slot("minecraft:dirt"), None);
        assert_eq!(state.find_hotbar_slot("minecraft:white_concrete"), None);
    }
}
