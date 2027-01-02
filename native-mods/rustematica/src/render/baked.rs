//! Pure colour/alpha helpers shared by the ghost renderer.

use crate::compare::block_state::CellStatus;

/// Apply the placement opacity and status rules to a ghost's alpha.
pub fn ghost_alpha(status: Option<CellStatus>, opacity: u8) -> u8 {
    if opacity == 0 {
        return 0;
    }
    match status {
        Some(CellStatus::Match) => opacity.max(235),
        Some(CellStatus::WrongBlock) | Some(CellStatus::WrongState) => opacity.max(240),
        Some(CellStatus::Unknown) => {
            ((opacity as u16 * 45 / 100) as u8).max(20).min(opacity)
        }
        _ => opacity,
    }
}

/// Status colour as 0x00RRGGBB.
pub fn status_rgb(status: Option<CellStatus>) -> u32 {
    match status {
        None => 0x00FF_FFFF,
        Some(CellStatus::Match) => 0x009C_FF9C,
        Some(CellStatus::Missing) => 0x00FF_8F8F,
        Some(CellStatus::WrongBlock) | Some(CellStatus::WrongState) => 0x00FF_2424,
        Some(CellStatus::Extra) => 0x00D0_D0D0,
        Some(CellStatus::Unknown) => 0x00B0_B0B0,
    }
}

/// Approximate tint colour for tinted model faces (0xAARRGGBB).
/// The renderer prefers the host's runtime block tint colour when available;
/// this fallback keeps common vegetation and fluids readable.
pub fn tint_index_color(block_id: &str, tint_index: i32) -> u32 {
    if tint_index < 0 {
        return 0xFFFF_FFFF;
    }
    if block_id.contains("water") {
        return 0xFF3F_76E4;
    }
    if block_id.contains("leaves")
        || block_id.contains("vine")
        || block_id.contains("moss")
        || block_id.contains("lily_pad")
    {
        return 0xFF6F_B53C;
    }
    if block_id.contains("grass")
        || block_id.contains("fern")
        || block_id.contains("sugar_cane")
        || block_id.contains("potted")
    {
        return 0xFF7F_BF4F;
    }
    if block_id.contains("redstone") {
        return 0xFFFF_4040;
    }
    0xFFFF_FFFF
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ghost_alpha_separates_missing_and_match() {
        assert_eq!(ghost_alpha(None, 170), 170);
        assert_eq!(ghost_alpha(Some(CellStatus::Missing), 170), 170);
        let matched = ghost_alpha(Some(CellStatus::Match), 170);
        assert!(matched > ghost_alpha(Some(CellStatus::Missing), 170));
        assert!(matched >= 235);
        assert_eq!(ghost_alpha(Some(CellStatus::WrongBlock), 170), 240);
        assert_eq!(ghost_alpha(Some(CellStatus::Missing), 0), 0);
    }

    #[test]
    fn status_colours_and_tints() {
        assert_eq!(status_rgb(None), 0x00FF_FFFF);
        assert_eq!(status_rgb(Some(CellStatus::Match)), 0x009C_FF9C);
        assert_eq!(status_rgb(Some(CellStatus::WrongBlock)), 0x00FF_2424);
        assert_eq!(tint_index_color("minecraft:stone", -1), 0xFFFF_FFFF);
        assert_eq!(tint_index_color("minecraft:water", 0), 0xFF3F_76E4);
        assert_eq!(tint_index_color("minecraft:oak_leaves", 0), 0xFF6F_B53C);
    }
}
