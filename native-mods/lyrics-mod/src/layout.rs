//! The HUD uses UIKit points so the game viewport never offsets its touch targets.
use mod_api::{ClientHost, ConfigPath};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};

pub(super) const MIN_PERCENT: u8 = 20;
pub(super) const MAX_PERCENT: u8 = 130;
const POSITION_STEPS: u16 = 10_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Layout {
    corner: u8,
    percent: u8,
    // Fractions of the available travel, not screen pixels. Rotation and a new
    // HUD size therefore preserve placement without allowing an offscreen edge.
    position: Option<[u16; 2]>,
}

impl Default for Layout {
    fn default() -> Self {
        Self { corner: 0, percent: 100, position: None }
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
        // Two fields are the original corner-only format. Free positions add
        // two bounded coordinates; existing files need no manual migration.
        let Ok(values) = serde_json::from_slice::<Vec<u16>>(bytes) else { return Self::default() };
        if !matches!(values.len(), 2 | 4) { return Self::default(); }
        let (corner, percent) = (values[0], values[1]);
        if corner > 3 || !(u16::from(MIN_PERCENT)..=u16::from(MAX_PERCENT)).contains(&percent)
            || percent % 10 != 0
        {
            return Self::default();
        }
        let position = if values.len() == 4 {
            if values[2] > POSITION_STEPS || values[3] > POSITION_STEPS { return Self::default(); }
            Some([values[2], values[3]])
        } else { None };
        Self { corner: corner as u8, percent: percent as u8, position }
    }

    pub fn save(self, host: &dyn ClientHost) -> bool {
        let bytes = if let Some([x, y]) = self.position {
            format!("[{},{},{x},{y}]", self.corner, self.percent)
        } else {
            format!("[{},{}]", self.corner, self.percent)
        };
        host.config_files().write(&Self::path(), bytes.as_bytes()).is_ok()
    }

    pub fn percent(self) -> u8 { self.percent }

    pub fn change(&mut self, action: &str) -> bool {
        let before = *self;
        match action {
            "move" => {
                self.corner = (self.corner + 1) % 4;
                self.position = None;
            }
            "smaller" => self.percent = self.percent.saturating_sub(10).max(MIN_PERCENT),
            "larger" => self.percent = self.percent.saturating_add(10).min(MAX_PERCENT),
            _ => return false,
        }
        before != *self
    }

    fn area(safe: CGRect) -> CGRect {
        let w = if safe.size.width.is_finite() { safe.size.width.max(0.0) } else { 0.0 };
        let h = if safe.size.height.is_finite() { safe.size.height.max(0.0) } else { 0.0 };
        let mx = (w * 0.5).min(6.0);
        let my = (h * 0.5).min(6.0);
        CGRect::new(
            CGPoint::new(safe.origin.x + mx, safe.origin.y + my),
            CGSize::new(w - 2.0 * mx, h - 2.0 * my),
        )
    }

    fn fractions(self) -> [u16; 2] {
        self.position.unwrap_or([
            if self.corner < 2 { POSITION_STEPS } else { 0 },
            if matches!(self.corner, 1 | 2) { POSITION_STEPS } else { 0 },
        ])
    }

    pub fn frame(self, safe: CGRect) -> CGRect {
        let area = Self::area(safe);
        let scale = (f64::from(self.percent) / 100.0)
            .min(area.size.width / 340.0).min(area.size.height / 140.0);
        let (w, h) = (340.0 * scale, 140.0 * scale);
        let [x, y] = self.fractions();
        CGRect::new(
            CGPoint::new(
                area.origin.x + (area.size.width - w).max(0.0) * f64::from(x) / f64::from(POSITION_STEPS),
                area.origin.y + (area.size.height - h).max(0.0) * f64::from(y) / f64::from(POSITION_STEPS),
            ),
            CGSize::new(w, h),
        )
    }

    /// Clamp a requested top-left point and retain its relative position. A
    /// completely filled axis keeps its prior fraction for the next rotation.
    pub fn positioned(mut self, safe: CGRect, origin: CGPoint) -> Self {
        if !origin.x.is_finite() || !origin.y.is_finite() { return self; }
        let area = Self::area(safe);
        let size = self.frame(safe).size;
        let previous = self.fractions();
        let coordinate = |at: f64, start: f64, travel: f64, fallback: u16| {
            if travel <= f64::EPSILON { fallback }
            else { (((at - start) / travel).clamp(0.0, 1.0) * f64::from(POSITION_STEPS)).round() as u16 }
        };
        self.position = Some([
            coordinate(origin.x, area.origin.x, area.size.width - size.width, previous[0]),
            coordinate(origin.y, area.origin.y, area.size.height - size.height, previous[1]),
        ]);
        self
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
            assert_eq!(Layout::from_bytes(bytes), Layout { corner, percent, position: None });
        }
        assert_eq!(Layout::from_bytes(b"[2,50,4000,7500]").position, Some([4000, 7500]));
        for bytes in [
            b"[0,10]".as_slice(), b"[0,140]", b"[0,25]", b"[4,100]", b"[0,100,10001,0]",
            b"[0,100,-1,0]", b"[-1,100]", b"[0,256]", b"[0]", b"not JSON",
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

    #[test]
    fn dragging_clamps_every_edge_and_corner_shortcuts_reset_free_position() {
        let safe = CGRect::new(CGPoint::new(45.0, 10.0), CGSize::new(720.0, 340.0));
        let layout = Layout::default();
        assert_eq!(layout.positioned(safe, CGPoint::new(-1000.0, -1000.0)).frame(safe).origin,
            CGPoint::new(51.0, 16.0));
        assert_eq!(layout.positioned(safe, CGPoint::new(5000.0, 5000.0)).frame(safe).origin,
            CGPoint::new(419.0, 204.0));
        let mut middle = layout.positioned(safe, CGPoint::new(235.0, 110.0));
        assert_eq!(middle.frame(safe).origin, CGPoint::new(235.0, 110.0));
        middle.change("move");
        assert_eq!(middle.position, None);
        assert_eq!(middle.frame(safe).origin, CGPoint::new(419.0, 204.0));
    }

    #[test]
    fn free_positions_remain_bounded_after_rotation_resize_and_tiny_safe_areas() {
        let landscape = CGRect::new(CGPoint::new(45.0, 10.0), CGSize::new(720.0, 340.0));
        let mut layout = Layout::default().positioned(landscape, CGPoint::new(235.0, 110.0));
        let portrait = CGRect::new(CGPoint::new(0.0, 25.0), CGSize::new(320.0, 550.0));
        let frame = layout.frame(portrait);
        assert!((frame.origin.x - 6.0).abs() < 0.01);
        assert!((frame.origin.y - 236.588235294).abs() < 0.01);
        for _ in 0..20 { layout.change("smaller"); }
        let small = layout.frame(landscape);
        assert_eq!(small.origin, CGPoint::new(371.0, 166.0));
        assert_eq!(small.size, CGSize::new(68.0, 28.0));
        for size in [CGSize::new(8.0, 6.0), CGSize::new(0.0, 0.0)] {
            let safe = CGRect::new(CGPoint::new(7.0, 9.0), size);
            let frame = layout.positioned(safe, CGPoint::new(-500.0, 500.0)).frame(safe);
            assert!(frame.origin.x >= 7.0 && frame.origin.y >= 9.0);
            assert!(frame.origin.x + frame.size.width <= 7.0 + size.width);
            assert!(frame.origin.y + frame.size.height <= 9.0 + size.height);
        }
    }
}
