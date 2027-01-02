//! Валидация схем.

use super::litematic::Schematic;

/// Результат валидации.
#[derive(Debug)]
pub struct ValidationReport {
    /// Проходит валидацию.
    pub valid: bool,
    /// Список предупреждений.
    pub warnings: Vec<String>,
    /// Список ошибок.
    pub errors: Vec<String>,
}

impl ValidationReport {
    /// Создать новую пустую отчётность.
    pub fn new() -> Self {
        Self {
            valid: true,
            warnings: Vec::new(),
            errors: Vec::new(),
        }
    }

    /// Добавить предупреждение.
    pub fn warn(&mut self, msg: String) {
        self.warnings.push(msg);
    }

    /// Добавить ошибку.
    pub fn error(&mut self, msg: String) {
        self.errors.push(msg);
        self.valid = false;
    }
}

/// Проверить схему.
pub fn validate(schematic: &Schematic) -> ValidationReport {
    let mut report = ValidationReport::new();

    if schematic.regions.is_empty() {
        if schematic.entities.is_empty() && schematic.block_entities.is_empty() {
            report.warn("No regions, entities, or block entities found".to_string());
        }
    }

    for (i, region) in schematic.regions.iter().enumerate() {
        if region.position.x < i32::MIN / 2 || region.position.x > i32::MAX / 2 {
            report.error(format!("Region {i}: X position out of range"));
        }
        if region.position.z < i32::MIN / 2 || region.position.z > i32::MAX / 2 {
            report.error(format!("Region {i}: Z position out of range"));
        }
        if region.size.x <= 0 || region.size.y <= 0 || region.size.z <= 0 {
            report.error(format!("Region {i}: invalid size"));
        }
        if region.size.x > super::region::REGION_SIZE {
            report.warn(format!("Region {i}: unusually large width ({})", region.size.x));
        }
    }

    if schematic.metadata.block_count < 0 {
        report.error("Negative block count in metadata".to_string());
    }

    report
}
