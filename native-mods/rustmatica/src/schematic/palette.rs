//! Палитра блок-состояний схемы.

/// Запись палитры: блок-идентификатор + свойства.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaletteEntry {
    /// Идентификатор блока (например, "minecraft:stone").
    pub block_id: String,
    /// Свойства блока (например, {"facing":"north"}).
    pub properties: Vec<(String, String)>,
}

impl PaletteEntry {
    /// Создать новую запись.
    pub fn new(block_id: String, properties: Vec<(String, String)>) -> Self {
        let mut entry = Self {
            block_id,
            properties,
        };
        entry.canonicalize();
        entry
    }

    /// Отсортировать свойства по ключу и убрать дубликаты ключей (остаётся последнее значение).
    pub fn canonicalize(&mut self) {
        let mut props = std::mem::take(&mut self.properties);
        props.sort_by(|a, b| a.0.cmp(&b.0));
        let mut deduped: Vec<(String, String)> = Vec::with_capacity(props.len());
        for (k, v) in props {
            if let Some(last) = deduped.last_mut() {
                if last.0 == k {
                    last.1 = v;
                    continue;
                }
            }
            deduped.push((k, v));
        }
        self.properties = deduped;
    }

    /// Получить ключ палитры.
    pub fn key(&self) -> String {
        self.state_string()
    }

    /// Строка состояния в формате `/setblock`: `minecraft:oak_stairs[facing=east,half=bottom]`.
    /// Свойства отсортированы по имени для детерминированного результата.
    pub fn state_string(&self) -> String {
        if self.properties.is_empty() {
            return self.block_id.clone();
        }
        let mut props: Vec<(&str, &str)> = self
            .properties
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        props.sort_by(|a, b| a.0.cmp(b.0));
        let body = props
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join(",");
        format!("{}[{}]", self.block_id, body)
    }

    /// Разобрать строку состояния вида `minecraft:oak_stairs[facing=east,half=bottom]`.
    /// Возвращает `None`, если строка пуста или имеет некорректный формат.
    pub fn parse_state_string(input: &str) -> Option<Self> {
        let text = input.trim();
        if text.is_empty() {
            return None;
        }
        let (id, props) = match text.find('[') {
            Some(open) => {
                if !text.ends_with(']') {
                    return None;
                }
                let id = text[..open].trim();
                let body = &text[open + 1..text.len() - 1];
                (id, body)
            }
            None => (text, ""),
        };
        if id.is_empty() || id.contains(char::is_whitespace) {
            return None;
        }
        let mut properties = Vec::new();
        if !props.trim().is_empty() {
            for pair in props.split(',') {
                let (k, v) = pair.split_once('=')?;
                let k = k.trim();
                let v = v.trim();
                if k.is_empty() || v.is_empty() {
                    return None;
                }
                properties.push((k.to_string(), v.to_string()));
            }
        }
        Some(Self::new(id.to_string(), properties))
    }

    /// Является ли блок воздухом.
    pub fn is_air(&self) -> bool {
        is_air_block(&self.block_id)
    }
}

/// Воздушные блоки, которые не считаются содержимым схемы.
pub fn is_air_block(block_id: &str) -> bool {
    matches!(
        block_id,
        "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
    )
}

/// Палитра схем.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Palette {
    entries: Vec<PaletteEntry>,
}

impl Palette {
    /// Создать пустую палитру.
    pub fn new() -> Self {
        Self::default()
    }

    /// Создать палитру из готового списка записей (порядок сохраняется).
    pub fn from_entries(entries: Vec<PaletteEntry>) -> Self {
        Self { entries }
    }

    /// Получить количество записей.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Пуста ли палитра.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Добавить запись, вернуть индекс. Дубликаты объединяются по блоку и свойствам.
    pub fn add(&mut self, entry: PaletteEntry) -> u32 {
        let mut entry = entry;
        entry.canonicalize();
        if let Some(idx) = self.index_of(&entry) {
            return idx;
        }
        let idx = self.entries.len() as u32;
        self.entries.push(entry);
        idx
    }

    /// Найти индекс записи.
    pub fn index_of(&self, entry: &PaletteEntry) -> Option<u32> {
        self.entries
            .iter()
            .position(|existing| existing.block_id == entry.block_id && existing.properties == entry.properties)
            .map(|i| i as u32)
    }

    /// Получить запись по индексу.
    pub fn get(&self, idx: u32) -> Option<&PaletteEntry> {
        self.entries.get(idx as usize)
    }

    /// Получить запись по индексу, приведя его к usize.
    pub fn get_usize(&self, idx: usize) -> Option<&PaletteEntry> {
        self.entries.get(idx)
    }

    /// Все записи в порядке индексов.
    pub fn iter(&self) -> impl Iterator<Item = &PaletteEntry> {
        self.entries.iter()
    }

    /// Все записи как срез.
    pub fn entries(&self) -> &[PaletteEntry] {
        &self.entries
    }

    /// Изменяемый доступ к записям палитры (для нормализации версий).
    pub fn entries_mut(&mut self) -> &mut [PaletteEntry] {
        &mut self.entries
    }

    /// Количество не воздушных записей палитры.
    pub fn non_air_count(&self) -> usize {
        self.entries.iter().filter(|e| !e.is_air()).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_string_round_trip() {
        let entry = PaletteEntry::new(
            "minecraft:oak_stairs".into(),
            vec![
                ("half".into(), "bottom".into()),
                ("facing".into(), "east".into()),
            ],
        );
        assert_eq!(
            entry.state_string(),
            "minecraft:oak_stairs[facing=east,half=bottom]"
        );
        let parsed = PaletteEntry::parse_state_string(&entry.state_string()).unwrap();
        assert_eq!(parsed, entry);
        assert_eq!(
            PaletteEntry::parse_state_string("minecraft:stone").unwrap(),
            PaletteEntry::new("minecraft:stone".into(), vec![])
        );
        assert!(PaletteEntry::parse_state_string("").is_none());
        assert!(PaletteEntry::parse_state_string("minecraft:stone[facing]").is_none());
    }

    #[test]
    fn add_deduplicates_regardless_of_property_order() {
        let mut palette = Palette::new();
        let a = PaletteEntry::new(
            "minecraft:oak_stairs".into(),
            vec![("facing".into(), "east".into()), ("half".into(), "top".into())],
        );
        let b = PaletteEntry::new(
            "minecraft:oak_stairs".into(),
            vec![("half".into(), "top".into()), ("facing".into(), "east".into())],
        );
        assert_eq!(palette.add(a), 0);
        assert_eq!(palette.add(b), 0);
        assert_eq!(palette.len(), 1);
    }
}
