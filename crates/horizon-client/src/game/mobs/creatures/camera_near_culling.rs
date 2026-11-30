//! Avoid drawing a mob whose model crosses the third-person camera's near plane.
use horizon_client::{camera::CameraType, mobs::Mob};
use horizon_core::geometry::{Aabb, Vec3};

const NEAR_PLANE_MARGIN: f64 = 0.1;

pub(super) fn hide_mob_near_camera(
    camera_type: CameraType,
    is_player: bool,
    camera: glam::DVec3,
    mob: &Mob,
    alpha: f64,
) -> bool {
    if camera_type.is_first_person() || is_player {
        return false;
    }
    let position = mob.previous.lerp(mob.position, alpha);
    let bounds = mob.bounds_at(position);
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
    fn camera_inside_or_crossing_a_mob_bounds_hits_the_near_plane_margin() {
        assert!(camera_near_bounds(glam::DVec3::new(0.0, 1.6, 0.0), bounds()));
        assert!(camera_near_bounds(glam::DVec3::new(0.35, 1.6, 0.0), bounds()));
        assert!(!camera_near_bounds(glam::DVec3::new(0.41, 1.6, 0.0), bounds()));
    }

    #[test]
    fn near_camera_culling_preserves_first_person_and_player_models() {
        let camera = glam::DVec3::new(0.0, 1.6, 0.0);
        assert!(!should_hide(CameraType::FirstPerson, false, camera));
        assert!(!should_hide(CameraType::ThirdPersonBack, true, camera));
        assert!(should_hide(CameraType::ThirdPersonBack, false, camera));
        assert!(should_hide(CameraType::ThirdPersonFront, false, camera));
    }

    fn should_hide(camera_type: CameraType, is_player: bool, camera: glam::DVec3) -> bool {
        !camera_type.is_first_person() && !is_player && camera_near_bounds(camera, bounds())
    }
}
