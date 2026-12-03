//! Bounded submission: the light and mesh stages hand the workers only the
//! nearest of what is ready.

use crate::{section_mask::SectionMask, world::DirtySections};

/// The nearest `room` of the `candidates`, ordered: the light and mesh
/// stages submit bounded work, chosen from everything that is ready each
/// `update`, so what runs is always the nearest of what is left — chosen
/// again, from the current centre, as capacity frees, the way vanilla's
/// chunk task queues follow the current ticket levels. The selection is
/// O(n); the sort orders only what is submitted.
pub(super) fn nearest_first<T: Ord>(candidates: &mut Vec<T>, room: usize) {
    if candidates.len() > room {
        candidates.select_nth_unstable(room);
        candidates.truncate(room);
    }
    candidates.sort_unstable();
}

/// Sections may leave meshing before the caller uploads their finished meshes.
/// Keep their credit occupied until neither upload batch holds them.
pub(super) fn mesh_room(
    capacity: usize,
    meshing: usize,
    upload_backlog: usize,
    completed: usize,
) -> usize {
    capacity
        .saturating_sub(meshing)
        .saturating_sub(upload_backlog)
        .saturating_sub(completed)
}

/// Take only the sections of `column` that fit, leaving every other section
/// dirty for a later update. A column may hold more sections than the room.
pub(super) fn take_mesh_sections(
    dirty: &mut DirtySections,
    column: (i32, i32),
    room: &mut usize,
) -> SectionMask {
    let sections = dirty.take_column(column.0, column.1);
    let count = sections.len();
    if count <= *room {
        *room -= count;
        return sections;
    }
    let taken: SectionMask = sections.iter().take(*room).collect();
    *room -= taken.len();
    let remaining = sections & !taken;
    if !remaining.is_empty() {
        dirty.insert_column_mask(column, remaining);
    }
    taken
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The light and mesh stages submit bounded work, the nearest first:
    /// what exceeds the room stays dirty, to be chosen again — from the
    /// current centre — as capacity frees. Submitted whole, the queue once
    /// held every ready column's jobs and grew with the render distance
    /// (#3629); ties break by position, so the choice is deterministic.
    #[test]
    fn bounded_submission_takes_the_nearest_first() {
        let candidates: Vec<(i64, i32, i32, u32)> = (0..40i32)
            .map(|i| {
                let (x, z) = (i / 8 - 2, i % 8 - 3);
                (
                    i64::from((x - 3).pow(2) + (z - 2).pow(2)),
                    x,
                    z,
                    1 << (i % 24),
                )
            })
            .collect();
        let mut expected = candidates.clone();
        expected.sort_unstable();
        let mut none = candidates.clone();
        nearest_first(&mut none, 0);
        assert!(none.is_empty());
        let mut nearest = candidates;
        nearest_first(&mut nearest, 5);
        assert_eq!(nearest, expected[..5]);
        let mut past = expected.clone();
        nearest_first(&mut past, expected.len() + 10);
        assert_eq!(past, expected);
    }

    /// Completed jobs still hold meshes: moving them between the meshing,
    /// fresh-upload and queued-upload stages must not release capacity.
    #[test]
    fn completed_meshes_keep_their_credit_until_uploads_drain() {
        assert_eq!(mesh_room(32, 24, 6, 0), 2);
        assert_eq!(mesh_room(32, 14, 6, 10), 2);
        assert_eq!(mesh_room(32, 14, 16, 0), 2);
        assert_eq!(mesh_room(32, 14, 6, 0), 12);

        // Existing work can exhaust or exceed the allowance.
        assert_eq!(mesh_room(32, 24, 10, 0), 0);
        assert_eq!(mesh_room(32, 14, 10, 10), 0);
        assert_eq!(mesh_room(32, 40, 10, 10), 0);
    }

    /// A section budget may end partway through a column: the remaining
    /// sections stay dirty and all are admitted as later budgets allow.
    #[test]
    fn mesh_submission_keeps_unadmitted_sections_dirty() {
        let mut dirty = DirtySections::default();
        dirty.insert_column_mask((0, 0), [0, 3, 70].into_iter().collect());
        dirty.insert_column_mask((1, 0), [1, 2, 65, 130].into_iter().collect());
        dirty.insert_column_mask((2, 0), [4, 6].into_iter().collect());

        let mut room = 5;
        assert_eq!(
            take_mesh_sections(&mut dirty, (0, 0), &mut room),
            [0, 3, 70].into_iter().collect::<SectionMask>()
        );
        assert_eq!(
            take_mesh_sections(&mut dirty, (1, 0), &mut room),
            [1, 2].into_iter().collect::<SectionMask>()
        );
        assert_eq!(room, 0);
        assert!(take_mesh_sections(&mut dirty, (2, 0), &mut room).is_empty());
        assert_eq!(dirty.len(), 4);
        for section in [(1, 65, 0), (1, 130, 0), (2, 4, 0), (2, 6, 0)] {
            assert!(dirty.contains(&section));
        }

        let mut room = 3;
        assert_eq!(
            take_mesh_sections(&mut dirty, (1, 0), &mut room),
            [65, 130].into_iter().collect::<SectionMask>()
        );
        assert_eq!(
            take_mesh_sections(&mut dirty, (2, 0), &mut room),
            SectionMask::single(4)
        );
        assert_eq!(room, 0);
        assert_eq!(dirty.len(), 1);
        assert!(dirty.contains(&(2, 6, 0)));

        let mut room = 1;
        assert_eq!(
            take_mesh_sections(&mut dirty, (2, 0), &mut room),
            SectionMask::single(6)
        );
        assert_eq!(room, 0);
        assert!(dirty.is_empty());
    }
}
