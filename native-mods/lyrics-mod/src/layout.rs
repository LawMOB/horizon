//! The HUD uses UIKit points so the game viewport never offsets its touch targets.
use mod_api::{ClientHost, ConfigPath};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};

pub(super) const MIN_PERCENT: u8 = 20;
pub(super) const MAX_PERCENT: u8 = 130;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Layout {
    corner: u8,
    percent: u8,
}

impl Default for Layout {
    fn default() -> Self {
        Self { corner: 0, percent: 100 }
    }
}

impl Layout {
    fn path() -> ConfigPath {
        ConfigPath::new("overtone_lyrics-hud.json").expect("fixed HUD settings path")
    }

    pub fn load(host: &dyn ClientHost) -> Self {
        let Ok(bytes) = host.config_files().read(&Self::path()) else { return Self::default() };
        Self::from_bytes(&bytes)
    }

    fn from_bytes(bytes: &[u8]) -> Self {
        let Ok([corner, percent]) = serde_json::from_slice::<[u8; 2]>(bytes) else {
            return Self::default();
        };
        if corner > 3 || !(MIN_PERCENT..=MAX_PERCENT).contains(&percent) || percent % 10 != 0 {
            return Self::default();
        }
        Self { corner, percent }
    }

    pub fn save(self, host: &dyn ClientHost) -> bool {
        let bytes = format!("[{},{}]", self.corner, self.percent);
        host.config_files().write(&Self::path(), bytes.as_bytes()).is_ok()
    }

    pub fn percent(self) -> u8 {
        self.percent
    }

    pub fn change(&mut self, action: &str) -> bool {
        let before = *self;
        match action {
            "move" => self.corner = (self.corner + 1) % 4,
            "smaller" => self.percent = self.percent.saturating_sub(10).max(MIN_PERCENT),
            "larger" => self.percent = self.percent.saturating_add(10).min(MAX_PERCENT),
            _ => return false,
        }
        before != *self
    }

    pub fn frame(self, safe: CGRect) -> CGRect {
        let margin = 6.0;
        let width = (safe.size.width - margin * 2.0).max(1.0);
        let height = (safe.size.height - margin * 2.0).max(1.0);
        let scale = (f64::from(self.percent) / 100.0).min(width / 340.0).min(height / 140.0);
        let (w, h) = (340.0 * scale, 140.0 * scale);
        let x = safe.origin.x + margin + if self.corner < 2 { width - w } else { 0.0 };
        let y = safe.origin.y + margin + if matches!(self.corner, 1 | 2) { height - h } else { 0.0 };
        CGRect::new(CGPoint::new(x, y), CGSize::new(w, h))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_accept_small_sizes_and_preserve_existing_layouts() {
        for (bytes, corner, percent) in [
            (b"[3,20]".as_slice(), 3, 20),
            (b"[1,80]".as_slice(), 1, 80),
            (b"[2,130]".as_slice(), 2, 130),
        ] {
            assert_eq!(Layout::from_bytes(bytes), Layout { corner, percent });
        }
        for bytes in [
            b"[0,10]".as_slice(), b"[0,140]", b"[0,25]", b"[4,100]",
            b"[-1,100]", b"[0,256]", b"[0]", b"not JSON",
        ] {
            assert_eq!(Layout::from_bytes(bytes), Layout::default());
        }
    }

    #[test]
    fn corners_and_resize_stay_inside_the_safe_area() {
        let safe = CGRect::new(CGPoint::new(45.0, 10.0), CGSize::new(720.0, 340.0));
        let mut layout = Layout::default();
        for (x, y) in [(419.0, 16.0), (419.0, 204.0), (51.0, 204.0), (51.0, 16.0)] {
            assert_eq!(layout.frame(safe).origin, CGPoint::new(x, y));
            layout.change("move");
        }
        assert_eq!(layout, Layout::default());
        for _ in 0..10 { layout.change("larger"); }
        assert_eq!(layout.percent, 130);
        assert!(!layout.change("larger"));
        let portrait = CGRect::new(CGPoint::new(0.0, 25.0), CGSize::new(320.0, 550.0));
        let frame = layout.frame(portrait);
        assert!((frame.size.width - 308.0).abs() < 0.01);
        for _ in 0..20 { layout.change("smaller"); }
        assert_eq!(layout.percent, 20);
        assert!(!layout.change("smaller"));
        assert_eq!(layout.frame(safe).size, CGSize::new(68.0, 28.0));
        assert!(layout.change("larger"));
        assert_eq!(layout.percent, 30);
    }
}
