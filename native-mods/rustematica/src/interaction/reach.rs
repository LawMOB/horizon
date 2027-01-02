//! Reach — проверка дистанции.

/// Максимальная дистанция для Easy Place.
pub const MAX_REACH: f32 = 6.0;

/// Проверить, что позиция в досягаемости.
pub fn is_within_reach(player_x: f32, player_y: f32, player_z: f32, target_x: i32, target_y: i32, target_z: i32) -> bool {
    let dx = (target_x as f32 + 0.5 - player_x).abs();
    let dy = (target_y as f32 + 0.5 - player_y).abs();
    let dz = (target_z as f32 + 0.5 - player_z).abs();
    dx + dy + dz <= MAX_REACH
}
