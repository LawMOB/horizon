//! Отчёт о сравнении.

use crate::compare::scan::ChunkScanResult;

/// Агрегированный отчёт о сравнении.
#[derive(Clone, Debug)]
pub struct ComparisonReport {
    /// Всего проверенных блоков.
    pub total_checked: usize,
    /// Совпало.
    pub matches: usize,
    /// Отсутствует.
    pub missing: usize,
    /// Неправильный блок.
    pub wrong_blocks: usize,
    /// Неправильное состояние.
    pub wrong_states: usize,
    /// Лишние блоки.
    pub extras: usize,
    /// Результат по чанкам.
    pub chunk_results: Vec<ChunkScanResult>,
}

impl ComparisonReport {
    /// Создать отчёт из результатов чанков.
    pub fn from_chunk_results(results: Vec<ChunkScanResult>) -> Self {
        let mut report = Self {
            total_checked: 0,
            matches: 0,
            missing: 0,
            wrong_blocks: 0,
            wrong_states: 0,
            extras: 0,
            chunk_results: results,
        };

        for chunk in &report.chunk_results {
            report.total_checked += chunk.total_checked();
            report.matches += chunk.matches;
            report.missing += chunk.missing;
            report.wrong_blocks += chunk.wrong_blocks;
            report.wrong_states += chunk.wrong_states;
            report.extras += chunk.extras;
        }

        report
    }

    /// Процент выполнения (сколько блоков на месте).
    pub fn completion_percent(&self) -> f32 {
        if self.total_checked == 0 {
            return 0.0;
        }
        (self.matches as f32 / self.total_checked as f32) * 100.0
    }

    /// Основной статус.
    pub fn primary_status(&self) -> &str {
        if self.total_checked == 0 {
            "no_data"
        } else if self.wrong_blocks > 0 {
            "wrong_blocks"
        } else if self.missing > 0 {
            "incomplete"
        } else if self.wrong_states > 0 {
            "wrong_states"
        } else if self.extras > 0 {
            "extra_blocks"
        } else {
            "complete"
        }
    }
}
