//! Saved world/GUI viewport ratio and validation for the stretched-resolution screen.
//! Width/height are ratio terms: 16/9 and 1920/1080 describe the same view.
//! They do not allocate a render target or change the device's display mode.

use serde::{Deserialize, Serialize};

const MAX_DIMENSION: u32 = 16_384;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Config {
    pub enabled: bool,
    pub width: u32,
    pub height: u32,
}

impl Default for Config {
    fn default() -> Self {
        Self { enabled: false, width: 1920, height: 1080 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Error {
    Numbers,
    DimensionRange,
    AspectRange,
}

impl Error {
    /// Translation suffix below gui.horizon_stretched_resolution.
    pub fn key(self) -> &'static str {
        match self {
            Self::Numbers => "error_numbers",
            Self::DimensionRange => "error_dimensions",
            Self::AspectRange => "error_ratio",
        }
    }
}

impl Config {
    pub fn from_fields(enabled: bool, width: &str, height: &str) -> Result<Self, Error> {
        fn number(value: &str) -> Result<u32, Error> {
            let value = value.trim();
            if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(Error::Numbers);
            }
            value.parse().map_err(|_| Error::Numbers)
        }
        let config = Self { enabled, width: number(width)?, height: number(height)? };
        config.validate()?;
        Ok(config)
    }

    /// Validate loaded data before using it or applying an edit. Disabled
    /// settings are checked too, so enabling them later cannot publish a bad ratio.
    pub fn validate(&self) -> Result<(), Error> {
        if !(1..=MAX_DIMENSION).contains(&self.width)
            || !(1..=MAX_DIMENSION).contains(&self.height)
        {
            return Err(Error::DimensionRange);
        }
        // Integer comparisons keep the inclusive 1:2 and 4:1 boundaries exact.
        if self.width * 2 < self.height || self.width > self.height * 4 {
            return Err(Error::AspectRange);
        }
        Ok(())
    }

    /// None selects the renderer's unmodified window aspect, including for
    /// invalid persisted values. Only checked, enabled values reach the viewport.
    pub fn aspect(&self) -> Option<f32> {
        if !self.enabled || self.validate().is_err() {
            return None;
        }
        Some(self.width as f32 / self.height as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ratio_terms_and_pixel_dimensions_produce_the_same_projection_ratio() {
        let terms = Config::from_fields(true, "16", "9").unwrap();
        let pixels = Config::from_fields(true, " 1920 ", "1080 ").unwrap();
        assert!((terms.aspect().unwrap() - 1.777_777_8).abs() < 0.000_001);
        assert_eq!(terms.aspect(), pixels.aspect());
        let classic = Config::from_fields(true, "1280", "960").unwrap();
        assert!((classic.aspect().unwrap() - 1.333_333_4).abs() < 0.000_001);
        assert_eq!(Config::from_fields(true, "1", "2").unwrap().aspect(), Some(0.5));
        assert_eq!(Config::from_fields(true, "4", "1").unwrap().aspect(), Some(4.0));
    }

    #[test]
    fn invalid_custom_numbers_and_ratios_are_refused_before_apply() {
        for value in ["", "-1", "+16", "1.5", "NaN", "16:9", "4294967296", "１６"] {
            assert_eq!(Config::from_fields(true, value, "9"), Err(Error::Numbers), "{value}");
            assert_eq!(Config::from_fields(false, "16", value), Err(Error::Numbers), "{value}");
        }
        for (width, height) in [("0", "9"), ("16", "0"), ("16385", "9000")] {
            assert_eq!(Config::from_fields(true, width, height), Err(Error::DimensionRange));
        }
        for (width, height) in [("1", "3"), ("5", "1")] {
            assert_eq!(Config::from_fields(true, width, height), Err(Error::AspectRange));
        }
    }

    #[test]
    fn saved_settings_keep_the_ratio_and_bad_or_disabled_data_uses_native_aspect() {
        let expected = Config::from_fields(true, "1440", "1080").unwrap();
        let json = serde_json::to_vec(&expected).unwrap();
        let loaded: Config = serde_json::from_slice(&json).unwrap();
        assert_eq!(loaded, expected);
        assert_eq!(loaded.aspect(), Some(4.0 / 3.0));
        for json in [
            r#"{"enabled":true,"width":0,"height":1080}"#,
            r#"{"enabled":true,"width":16385,"height":1080}"#,
            r#"{"enabled":true,"width":1,"height":10}"#,
            r#"{"enabled":false,"width":1440,"height":1080}"#,
        ] {
            let loaded: Config = serde_json::from_str(json).unwrap();
            assert_eq!(loaded.aspect(), None, "{json}");
        }
        let partial: Config = serde_json::from_str(r#"{"enabled":true}"#).unwrap();
        assert_eq!(partial.aspect(), Some(16.0 / 9.0));
    }
}
