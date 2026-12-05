//! Solid draws grouped by vertex arena page within distance bands.
//!
//! Sections sit in arena pages of 256 MiB, so render distance 32 spreads
//! them over half a dozen pages, and a list sorted only by distance switches
//! page every few sections: about a thousand indirect multi-draws of two or
//! three entries a frame. Mesa's Intel driver (and wgpu-core, for each
//! vertex buffer change) pays per call, and below four entries Mesa unrolls
//! the call on the CPU entry by entry. Grouping the sections of one band of
//! distance by page keeps the list front to back to within the band (what
//! the depth test needs to reject hidden fragments early) with one call per
//! page and band.
//!
//! The picture does not change: solid draws write depth and are tested
//! against it, so their order only decides which of two fragments at the
//! same depth stays, and sections do not share faces.

/// The width of a band, in blocks.
const BAND: f64 = 64.0;
/// Where a run's group sits in its sort key, above band and page.
const GROUP_SHIFT: u32 = 62;

/// One section's draws: `start..start + len` of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Run {
    key: u64,
    pub start: u32,
    pub len: u32,
    /// The caller's data, carried along (occlusion culling's test inputs).
    pub tag: [u32; 3],
}

#[derive(Default)]
pub(super) struct PageRuns {
    runs: Vec<Run>,
    scratch: Vec<([u32; 5], (u32, Option<u32>))>,
}

impl PageRuns {
    pub fn clear(&mut self) {
        self.runs.clear();
    }

    /// The draws `start..start + len` of a section `distance` from the
    /// camera (squared, as bits) in arena `page`; runs come nearest first.
    pub fn push(&mut self, distance: u64, page: u32, start: usize, len: usize, tag: [u32; 3]) {
        self.push_in(0, distance, page, start, len, tag);
    }

    /// As `push`, in `group` (0 to 3): regrouping puts each group's runs
    /// before the next group's, then bands and pages within it.
    pub fn push_in(
        &mut self,
        group: u8,
        distance: u64,
        page: u32,
        start: usize,
        len: usize,
        tag: [u32; 3],
    ) {
        if len > 0 {
            let band = (f64::from_bits(distance).sqrt() / BAND) as u64;
            self.runs.push(Run {
                key: u64::from(group) << GROUP_SHIFT | band << 32 | u64::from(page),
                start: start as u32,
                len: len as u32,
                tag,
            });
        }
    }

    /// Reorders `draws[base..]` and their `pages`, which the pushed runs
    /// cover in order, so that each band's runs in one page are adjacent
    /// (in distance order); returns the runs at their new places.
    pub fn regroup(
        &mut self,
        draws: &mut [[u32; 5]],
        pages: &mut [(u32, Option<u32>)],
        base: usize,
    ) -> &[Run] {
        // Ordered keys need no sorting or draw copies, even across pages.
        // One group and page also needs no regrouping.
        let page = |r: &Run| r.key & (3 << GROUP_SHIFT | u64::from(u32::MAX));
        if self.runs.windows(2).all(|w| w[0].key <= w[1].key)
            || self.runs.windows(2).all(|w| page(&w[0]) == page(&w[1]))
        {
            return &self.runs;
        }
        // Nonempty runs cover the draw list in order, so their distinct
        // starts break key ties in input order. Keep the stable sort's
        // nearest-first order without its temporary allocation.
        self.runs.sort_unstable_by_key(|r| (r.key, r.start));
        self.scratch.clear();
        for r in &mut self.runs {
            let (s, e) = (r.start as usize, (r.start + r.len) as usize);
            r.start = (base + self.scratch.len()) as u32;
            self.scratch
                .extend(draws[s..e].iter().copied().zip(pages[s..e].iter().copied()));
        }
        for (i, &(draw, p)) in self.scratch.iter().enumerate() {
            draws[base + i] = draw;
            pages[base + i] = p;
        }
        &self.runs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bits(blocks: f64) -> u64 {
        (blocks * blocks).to_bits()
    }

    /// Runs of (distance in blocks, page, draws), as the list builder pushes them.
    fn list(runs: &[(f64, u32, u32)]) -> (PageRuns, Vec<[u32; 5]>, Vec<(u32, Option<u32>)>) {
        let mut grouped = PageRuns::default();
        let (mut draws, mut pages) = (Vec::new(), Vec::new());
        for (n, &(distance, page, count)) in runs.iter().enumerate() {
            let start = draws.len();
            for k in 0..count {
                draws.push([n as u32, k, 0, 0, 0]);
                pages.push((page, None));
            }
            grouped.push(
                bits(distance),
                page,
                start,
                count as usize,
                [n as u32, 0, 0],
            );
        }
        (grouped, draws, pages)
    }

    #[test]
    fn a_band_draws_each_page_once_keeping_the_order_inside_it() {
        let (mut grouped, mut draws, mut pages) = list(&[
            (10.0, 1, 2),
            (20.0, 0, 1),
            (30.0, 1, 3),
            (40.0, 0, 2),
            (70.0, 1, 1),
        ]);
        let runs: Vec<_> = grouped
            .regroup(&mut draws, &mut pages, 0)
            .iter()
            .map(|r| (r.tag[0], r.start, r.len))
            .collect();
        assert_eq!(
            runs,
            [(1, 0, 1), (3, 1, 2), (0, 3, 2), (2, 5, 3), (4, 8, 1)]
        );
        let order: Vec<_> = draws.iter().map(|d| (d[0], d[1])).collect();
        assert_eq!(
            order,
            [
                (1, 0),
                (3, 0),
                (3, 1),
                (0, 0),
                (0, 1),
                (2, 0),
                (2, 1),
                (2, 2),
                (4, 0)
            ]
        );
        let pages: Vec<_> = pages.iter().map(|p| p.0).collect();
        assert_eq!(pages, [0, 0, 0, 1, 1, 1, 1, 1, 1]);
    }

    #[test]
    fn bands_stay_in_distance_order() {
        let (mut grouped, mut draws, mut pages) =
            list(&[(10.0, 1, 1), (100.0, 0, 1), (200.0, 0, 1)]);
        grouped.regroup(&mut draws, &mut pages, 0);
        let order: Vec<_> = draws.iter().map(|d| d[0]).collect();
        assert_eq!(order, [0, 1, 2]);
    }

    /// Metal's two solid passes draw a prefix and a suffix of the list:
    /// groups come whole and in order, whatever their distance and page.
    #[test]
    fn groups_come_before_bands_and_pages() {
        let mut grouped = PageRuns::default();
        let mut draws: Vec<_> = (0..5).map(|n| [n, 0, 0, 0, 0]).collect();
        let mut pages = vec![(0, None); 5];
        for (n, (group, distance)) in [(2, 10.0), (0, 300.0), (1, 20.0), (0, 30.0), (2, 5.0)]
            .into_iter()
            .enumerate()
        {
            grouped.push_in(group, bits(distance), 0, n, 1, [0; 3]);
        }
        grouped.regroup(&mut draws, &mut pages, 0);
        let order: Vec<_> = draws.iter().map(|d| d[0]).collect();
        assert_eq!(order, [3, 1, 2, 0, 4]);
    }

    #[test]
    fn one_page_and_an_offset_list() {
        let (mut grouped, mut draws, mut pages) = list(&[(10.0, 3, 2), (90.0, 3, 1)]);
        let before = draws.clone();
        assert_eq!(grouped.regroup(&mut draws, &mut pages, 0)[1].start, 2);
        assert_eq!(draws, before);
        // A list after other draws: starts are absolute.
        let mut grouped = PageRuns::default();
        let mut draws = vec![[9; 5], [7, 0, 0, 0, 0], [8, 0, 0, 0, 0]];
        let mut pages = vec![(5, None), (1, None), (0, None)];
        grouped.push(bits(5.0), 1, 1, 1, [0; 3]);
        grouped.push(bits(6.0), 0, 2, 1, [1, 0, 0]);
        let runs = grouped.regroup(&mut draws, &mut pages, 1).to_vec();
        assert_eq!(draws, [[9; 5], [8, 0, 0, 0, 0], [7, 0, 0, 0, 0]]);
        assert_eq!(pages, [(5, None), (0, None), (1, None)]);
        assert_eq!((runs[0].tag[0], runs[0].start), (1, 1));
        // Empty runs are left out.
        grouped.clear();
        grouped.push(bits(1.0), 0, 0, 0, [0; 3]);
        assert!(grouped.regroup(&mut [], &mut [], 0).is_empty());
    }

    #[test]
    fn mixed_keys_preserve_the_input_order_of_equal_keys() {
        let mut grouped = PageRuns::default();
        let (mut draws, mut pages) = (Vec::new(), Vec::new());
        for n in 0..96 {
            let page = n / 6 % 2;
            let start = draws.len();
            draws.push([n, 0, 0, 0, 0]);
            pages.push((page, Some(n + 100)));
            grouped.push_in(
                (n % 3) as u8,
                bits(10.0 + 64.0 * f64::from(n / 3 % 2)),
                page,
                start,
                1,
                [n, 0, 0],
            );
        }
        let before_draws = draws.clone();
        let before_pages = pages.clone();
        let expected = [
            [0, 12, 24, 36, 48, 60, 72, 84],
            [6, 18, 30, 42, 54, 66, 78, 90],
            [3, 15, 27, 39, 51, 63, 75, 87],
            [9, 21, 33, 45, 57, 69, 81, 93],
            [1, 13, 25, 37, 49, 61, 73, 85],
            [7, 19, 31, 43, 55, 67, 79, 91],
            [4, 16, 28, 40, 52, 64, 76, 88],
            [10, 22, 34, 46, 58, 70, 82, 94],
            [2, 14, 26, 38, 50, 62, 74, 86],
            [8, 20, 32, 44, 56, 68, 80, 92],
            [5, 17, 29, 41, 53, 65, 77, 89],
            [11, 23, 35, 47, 59, 71, 83, 95],
        ]
        .concat();
        let runs = grouped.regroup(&mut draws, &mut pages, 0);
        let order: Vec<_> = runs.iter().map(|r| r.tag[0]).collect();
        assert_eq!(order, expected);
        for (start, &n) in expected.iter().enumerate() {
            assert_eq!((runs[start].start, runs[start].len), (start as u32, 1));
            assert_eq!(draws[start], before_draws[n as usize]);
            assert_eq!(pages[start], before_pages[n as usize]);
        }
    }

    #[test]
    fn ordered_keys_with_repeated_pages_preserve_runs_and_draws() {
        let (mut grouped, mut draws, mut pages) = list(&[
            (10.0, 0, 2),
            (20.0, 0, 1),
            (30.0, 1, 2),
            (40.0, 1, 1),
            (70.0, 0, 2),
            (80.0, 1, 1),
        ]);
        let before_runs = grouped.runs.clone();
        let before_draws = draws.clone();
        let before_pages = pages.clone();
        let runs = grouped.regroup(&mut draws, &mut pages, 0);
        assert_eq!(runs, before_runs.as_slice());
        assert_eq!(draws, before_draws);
        assert_eq!(pages, before_pages);
    }

    #[test]
    fn empty_runs_do_not_split_equal_keys_or_reuse_their_starts() {
        let (mut grouped, mut draws, mut pages) = list(&[
            (5.0, 2, 0),
            (10.0, 1, 1),
            (15.0, 0, 0),
            (20.0, 0, 2),
            (25.0, 1, 0),
            (30.0, 1, 1),
            (35.0, 0, 0),
            (40.0, 0, 1),
            (80.0, 3, 0),
        ]);
        let runs: Vec<_> = grouped
            .regroup(&mut draws, &mut pages, 0)
            .iter()
            .map(|r| (r.tag[0], r.start, r.len))
            .collect();
        assert_eq!(runs, [(3, 0, 2), (7, 2, 1), (1, 3, 1), (5, 4, 1)]);
        let order: Vec<_> = draws.iter().map(|d| (d[0], d[1])).collect();
        assert_eq!(order, [(3, 0), (3, 1), (7, 0), (1, 0), (5, 0)]);
        assert_eq!(pages, [(0, None), (0, None), (0, None), (1, None), (1, None)]);
    }
}
