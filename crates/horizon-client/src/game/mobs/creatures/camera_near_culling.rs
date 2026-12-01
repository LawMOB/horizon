//! Avoid drawing a mob whose model crosses the third-person camera's near plane.
use horizon_client::{camera::CameraType, mobs::Mob};
use horizon_core::geometry::{Aabb, Vec3};

// Entity render culling grows bounds by half a block. Use the same conservative margin
// here so the camera does not sit inside a rendered model whose collision box is narrower.
const NEAR_PLANE_MARGIN: f64 = 0.5;

pub(super) fn hide_mob_near_camera(
    camera_type: CameraType,
    is_player: bool,
    camera: glam::DVec3,
    mob: &Mob,
    alpha: f64,
) -> bool {
    let position = mob.previous.lerp(mob.position, alpha);
    should_hide_mob_near_camera(camera_type, is_player, camera, mob.bounds_at(position))
}

fn should_hide_mob_near_camera(
    camera_type: CameraType,
    is_player: bool,
    camera: glam::DVec3,
    bounds: Aabb,
) -> bool {
    if camera_type.is_first_person() || is_player {
        return false;
    }
    camera_near_bounds(camera, bounds)
}

fn camera_near_bounds(camera: glam::DVec3, bounds: Aabb) -> bool {
    let margin = Vec3::new(NEAR_PLANE_MARGIN, NEAR_PLANE_MARGIN, NEAR_PLANE_MARGIN);
    bounds
        .inflate(margin)
        .contains(Vec3::new(camera.x, camera.y, camera.z))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds() -> Aabb {
        Aabb::new(Vec3::new(-0.3, 0.0, -0.3), Vec3::new(0.3, 1.8, 0.3))
    }

    #[test]
    fn camera_near_entity_render_bounds_is_hidden_with_half_block_margin() {
        let box_bounds = bounds();
        assert!(camera_near_bounds(glam::DVec3::new(0.0, 1.6, 0.0), box_bounds));
        assert!(camera_near_bounds(glam::DVec3::new(0.79, 1.6, 0.0), box_bounds));
        assert!(!camera_near_bounds(glam::DVec3::new(0.81, 1.6, 0.0), box_bounds));
    }

    #[test]
    fn production_near_camera_rule_preserves_first_person_and_player_models() {
        let camera = glam::DVec3::new(0.0, 1.6, 0.0);
        let box_bounds = bounds();
        assert!(!should_hide_mob_near_camera(
            CameraType::FirstPerson, false, camera, box_bounds,
        ));
        assert!(!should_hide_mob_near_camera(
            CameraType::ThirdPersonBack, true, camera, box_bounds,
        ));
        assert!(should_hide_mob_near_camera(
            CameraType::ThirdPersonBack, false, camera, box_bounds,
        ));
        assert!(should_hide_mob_near_camera(
            CameraType::ThirdPersonFront, false, camera, box_bounds,
        ));
    }
}
