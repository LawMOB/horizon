use super::{Coords, ShapeError, ShapeIdentity, ShapeOp, VoxelShape};
use crate::geometry::{Aabb, Axis, COLLISION_EPSILON};
use std::sync::Arc;

impl VoxelShape {
    /// Shapes.create(AABB): thin-box rejection and up to 1/8 cube quantization.
    pub fn from_box(aabb: Aabb) -> Result<Self, ShapeError> {
        if aabb.has_nan() {
            return Err(ShapeError::InvalidCoordinates);
        }
        if Axis::ALL
            .into_iter()
            .any(|axis| aabb.max(axis) - aabb.min(axis) < COLLISION_EPSILON)
        {
            return Ok(Self::empty());
        }
        let bits = Axis::ALL.map(|axis| find_bits(aabb.min(axis), aabb.max(axis)));
        if bits.iter().any(Option::is_none) {
            // One occupied array cell needs no temporary grids or greedy
            // decomposition. Equal infinities still fail grid validation.
            if Axis::ALL
                .into_iter()
                .any(|axis| aabb.min(axis) >= aabb.max(axis))
            {
                return Err(ShapeError::InvalidCoordinates);
            }
            let min = aabb.min_position();
            let max = aabb.max_position();
            return Ok(Self {
                identity: Arc::new(ShapeIdentity::default()),
                coords: Coords {
                    values: Arc::from([min.x, max.x, min.y, max.y, min.z, max.z]),
                    starts: [0, 2, 4, 6],
                },
                sizes: [1; 3],
                occupancy: Arc::from([1u64]),
                cube: false,
                coordinate_cubes: [false; 3],
                boxes: Arc::from([aabb]),
                bounds: Some(aabb),
                discrete_min: [0; 3],
                discrete_max: [1; 3],
            });
        }
        let bits = bits.map(Option::unwrap);
        if bits == [0, 0, 0] {
            return Ok(Self::block());
        }
        let sizes = bits.map(|bits| 1usize << bits);
        let lo = std::array::from_fn::<_, 3, _>(|i| {
            round_small(aabb.min(Axis::ALL[i]) * sizes[i] as f64) as usize
        });
        let hi = std::array::from_fn::<_, 3, _>(|i| {
            round_small(aabb.max(Axis::ALL[i]) * sizes[i] as f64) as usize
        });
        let mut occupied = Vec::with_capacity(sizes[0] * sizes[1] * sizes[2]);
        for x in 0..sizes[0] {
            for y in 0..sizes[1] {
                for z in 0..sizes[2] {
                    occupied.push(
                        x >= lo[0]
                            && x < hi[0]
                            && y >= lo[1]
                            && y < hi[1]
                            && z >= lo[2]
                            && z < hi[2],
                    );
                }
            }
        }
        Self::from_cube(sizes, &occupied)?
            .with_discrete_bounds(lo.map(|v| v as i32), hi.map(|v| v as i32))
    }
    /// VoxelShape.optimize, reconstructing greedy boxes in vanilla order.
    pub fn optimized(&self) -> Result<Self, ShapeError> {
        let mut result = Self::empty();
        for aabb in self.boxes.iter() {
            let part = Self::from_box(*aabb)?;
            result = result.join_unoptimized(&part, ShapeOp::OR)?;
        }
        Ok(result)
    }
    pub fn join(&self, other: &Self, operation: ShapeOp) -> Result<Self, ShapeError> {
        self.join_unoptimized(other, operation)?.optimized()
    }
}
fn find_bits(min: f64, max: f64) -> Option<u32> {
    if min < -COLLISION_EPSILON || max > 1.0000001 {
        return None;
    }
    for bits in 0..=3 {
        let size = (1usize << bits) as f64;
        let lo = min * size;
        let hi = max * size;
        if (lo - round_small(lo) as f64).abs() < COLLISION_EPSILON * size
            && (hi - round_small(hi) as f64).abs() < COLLISION_EPSILON * size
        {
            return Some(bits);
        }
    }
    None
}
// Values reach this helper only in the small range admitted by find_bits.
// Avoid floor(value + 0.5): addition can round a value just below a tie upward.
fn round_small(value: f64) -> i64 {
    let lower = value.floor();
    (if value - lower >= 0.5 {
        lower + 1.0
    } else {
        lower
    }) as i64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Vec3;
    #[test]
    fn quantization_thin_boxes_and_shared_block_identity() {
        let full = VoxelShape::from_box(Aabb::new(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0))).unwrap();
        assert!(full.same_identity(&VoxelShape::block()));
        let slab = VoxelShape::from_box(Aabb::new(Vec3::ZERO, Vec3::new(1.0, 0.5, 1.0))).unwrap();
        assert!(slab.is_cube());
        assert_eq!(slab.sizes(), [1, 2, 1]);
        assert_eq!(slab.max(Axis::Y), 0.5);
        let thin = VoxelShape::from_box(Aabb::new(Vec3::ZERO, Vec3::new(1e-8, 1.0, 1.0))).unwrap();
        assert!(thin.same_identity(&VoxelShape::empty()));
        assert_eq!(round_small(f64::from_bits(0.5f64.to_bits() - 1)), 0);
    }
    #[test]
    fn array_boxes_match_grid_geometry_and_preserve_edge_cases() {
        let aabb = |lo: [f64; 3], hi: [f64; 3]| {
            Aabb::new(
                Vec3::new(lo[0], lo[1], lo[2]),
                Vec3::new(hi[0], hi[1], hi[2]),
            )
        };
        let bounds_bits = |bounds: Aabb| {
            Axis::ALL.map(|axis| [bounds.min(axis).to_bits(), bounds.max(axis).to_bits()])
        };
        let hit_bits = |hit: Option<crate::geometry::BlockHit>| {
            hit.map(|hit| {
                (
                    hit.location.components().map(f64::to_bits),
                    hit.direction,
                    hit.block,
                    hit.inside,
                )
            })
        };
        let cases = [
            aabb([12.2, 64.0, -2.3], [12.8, 65.8, -1.7]),
            aabb([0.0; 3], [0.6, 1.8, 0.6]),
            aabb([-0.0; 3], [0.6, 1.8, 0.6]),
            aabb([-3.7, -1.2, -4.9], [-3.1, 0.6, -4.3]),
            aabb([0.0; 3], [COLLISION_EPSILON, 2.0, 1.0]),
            aabb([-COLLISION_EPSILON, 0.0, 0.0], [1.0; 3]),
            aabb([0.0; 3], [1.0000001, 1.0, 1.0]),
            aabb([-f64::MAX, -2.0, 0.0], [f64::MAX, 2.0, 1.0]),
            aabb([f64::NEG_INFINITY, -2.0, 0.0], [f64::INFINITY, 2.0, 1.0]),
            aabb([f64::NEG_INFINITY, -1.0, -1.0], [-1.0, 1.0, 1.0]),
        ];
        for bounds in cases {
            assert!(
                Axis::ALL
                    .into_iter()
                    .any(|axis| find_bits(bounds.min(axis), bounds.max(axis)).is_none())
            );
            // The generic grid builder retains validation and decomposition;
            // it is the reference for the direct single-cell construction.
            let grid = VoxelShape::from_grid(
                Axis::ALL.map(|axis| vec![bounds.min(axis), bounds.max(axis)]),
                &[true],
            )
            .unwrap();
            let shape = VoxelShape::from_box(bounds).unwrap();
            assert_eq!(shape.sizes(), grid.sizes());
            assert_eq!(shape.is_cube(), grid.is_cube());
            assert_eq!(shape.cube_coordinate_axes(), grid.cube_coordinate_axes());
            assert_eq!(shape.discrete_bounds(), grid.discrete_bounds());
            assert_eq!(shape.occupancy, grid.occupancy);
            assert_eq!(shape.boxes().len(), 1);
            assert_eq!(bounds_bits(shape.boxes()[0]), bounds_bits(grid.boxes()[0]));
            assert_eq!(
                shape.bounds().map(bounds_bits),
                grid.bounds().map(bounds_bits),
            );
            assert!(!shape.same_identity(&grid));
            assert!(!shape.same_identity(&VoxelShape::block()));
            assert!(!shape.same_identity(&VoxelShape::from_box(bounds).unwrap()));
            for axis in Axis::ALL {
                assert_eq!(
                    shape
                        .coordinates(axis)
                        .iter()
                        .map(|v| v.to_bits())
                        .collect::<Vec<_>>(),
                    grid.coordinates(axis)
                        .iter()
                        .map(|v| v.to_bits())
                        .collect::<Vec<_>>(),
                );
                let body = aabb([-0.8, -0.2, -0.8], [-0.2, 1.6, -0.2]);
                for amount in [-2.0, -0.0, 0.0, 2.0] {
                    assert_eq!(
                        shape.collide(axis, body, amount).to_bits(),
                        grid.collide(axis, body, amount).to_bits(),
                    );
                }
            }
            for (start, end) in [
                (Vec3::new(-8.0, 0.3, 0.5), Vec3::new(8.0, 0.3, 0.5)),
                (Vec3::new(0.3, 8.0, 0.5), Vec3::new(0.3, -8.0, 0.5)),
                (Vec3::ZERO, Vec3::new(2.0, 2.0, 2.0)),
            ] {
                let block = crate::position::BlockPos::default();
                assert_eq!(
                    hit_bits(shape.clip(start, end, block)),
                    hit_bits(grid.clip(start, end, block)),
                );
            }
        }
        for value in [f64::NEG_INFINITY, f64::INFINITY, f64::NAN] {
            assert_eq!(
                VoxelShape::from_box(aabb([value, 0.0, 0.0], [value, 2.0, 1.0]))
                    .unwrap_err(),
                ShapeError::InvalidCoordinates,
            );
        }
        let thin = f64::from_bits(COLLISION_EPSILON.to_bits() - 1);
        assert!(
            VoxelShape::from_box(aabb([0.0; 3], [thin, 2.0, 1.0]))
                .unwrap()
                .same_identity(&VoxelShape::empty())
        );
    }
    #[test]
    fn optimization_restores_composite_shapes() {
        let a = VoxelShape::from_box(Aabb::new(Vec3::ZERO, Vec3::new(1.0, 0.5, 1.0))).unwrap();
        let b = VoxelShape::from_box(Aabb::new(
            Vec3::new(0.5, 0.5, 0.0),
            Vec3::new(1.0, 1.0, 1.0),
        ))
        .unwrap();
        let combined = a.join(&b, ShapeOp::OR).unwrap();
        assert_eq!(combined.boxes().len(), 2);
        assert_eq!(combined.max(Axis::Y), 1.0);
        assert!(
            !combined
                .join_is_not_empty(&a.join_unoptimized(&b, ShapeOp::OR).unwrap(), ShapeOp::XOR)
                .unwrap()
        );
    }
    #[test]
    fn quantized_empty_boxes_keep_independent_axis_extrema() {
        let shape = VoxelShape::from_box(Aabb::new(
            crate::geometry::Vec3::new(1e-8, 0.875, -1e-8),
            crate::geometry::Vec3::new(0.12500001, 1.0, 9e-8),
        ))
        .unwrap();
        assert!(shape.is_empty());
        assert_eq!(shape.min(Axis::Y), 0.875);
        assert_eq!(shape.max(Axis::Y), 1.0);
        assert_eq!(shape.max(Axis::Z), f64::NEG_INFINITY);
        assert_eq!(
            crate::geometry::block_floor_height(&VoxelShape::empty(), || &shape),
            0.0
        );
        assert!(
            shape
                .optimized()
                .unwrap()
                .same_identity(&VoxelShape::empty())
        );
    }
}
