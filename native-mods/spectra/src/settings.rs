//! Each tab owns its drawing style. Only the block layer has its own distance.
use super::catalog;
use mod_api::{ClientHost, ConfigFileError, ConfigPath};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub(super) enum Style { Outline, Filled, Both }

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Layer {
    pub enabled: bool,
    pub style: Style,
    pub color: u32,
    pub lines: bool,
    pub names: bool,
    pub skeleton: bool,
    pub health: bool,
}

impl Layer {
    fn new(color: u32) -> Self {
        Self {
            enabled: false, style: Style::Outline, color, lines: false,
            names: true, skeleton: false, health: true,
        }
    }
}

pub(super) const PLAYERS: usize = 0;
pub(super) const ENTITIES: usize = 1;
pub(super) const XRAY: usize = 2;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Config {
    pub layers: [Layer; 3],
    pub range: u32,
    pub selected: BTreeSet<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            layers: [Layer::new(0xff649d), Layer::new(0xffc65e), Layer::new(0x53e5ff)],
            range: 8,
            selected: ["diamond_ore", "deepslate_diamond_ore", "ancient_debris", "chest"]
                .into_iter().map(|id| format!("minecraft:{id}")).collect(),
        }
    }
}

impl Config {
    fn path() -> ConfigPath {
        ConfigPath::new("horizon_spectra.json").expect("fixed Spectra path")
    }

    pub fn load(host: &dyn ClientHost) -> Result<Self, ()> {
        let data = match host.config_files().read(&Self::path()) {
            Ok(data) => data,
            Err(ConfigFileError::NotFound) => return Ok(Self::default()),
            Err(_) => return Err(()),
        };
        let mut config: Self = serde_json::from_slice(&data).map_err(|_| ())?;
        config.range = config.range.clamp(3, 1000);
        config.selected.retain(|id| catalog::valid(id));
        for layer in &mut config.layers { layer.color &= 0x00ff_ffff; }
        Ok(config)
    }

    pub fn save(&self, host: &dyn ClientHost) -> bool {
        let Ok(data) = serde_json::to_vec_pretty(self) else { return false };
        host.config_files().write(&Self::path(), &data).is_ok()
    }
}

pub(super) fn parse_range(input: &str) -> Option<u32> {
    input.trim().parse().ok().filter(|n| (3..=1000).contains(n))
}

pub(super) fn parse_color(input: &str) -> Option<u32> {
    let input = input.trim();
    let rgb = input.strip_prefix('#').unwrap_or(input);
    if rgb.len() != 6 || !rgb.bytes().all(|b| b.is_ascii_hexdigit()) { return None; }
    u32::from_str_radix(rgb, 16).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_are_independent_and_persist_across_sessions() {
        let mut config = Config::default();
        config.layers[PLAYERS].style = Style::Both;
        config.layers[ENTITIES].color = parse_color("#00aAff").unwrap();
        config.range = parse_range("1000").unwrap();
        config.selected.clear();
        let loaded: Config = serde_json::from_slice(&serde_json::to_vec(&config).unwrap()).unwrap();
        assert!(config == loaded);
        assert_eq!(loaded.layers[ENTITIES].style, Style::Outline);
        assert_eq!(loaded.layers[ENTITIES].color, 0x00aaff);
        assert!(loaded.selected.is_empty());
        assert_eq!(parse_range("3"), Some(3));
        for bad in ["2", "1001", "", "-1", "10.5"] { assert_eq!(parse_range(bad), None); }
        for bad in ["fff", "#12345g", "FFFF0000"] { assert_eq!(parse_color(bad), None); }
    }
}
