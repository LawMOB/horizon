//! Ghost rendering: runtime blockstate parsing, model resolution and helpers.

pub mod baked;
pub mod block_models;
pub mod ghost;
pub mod index;
pub mod layers;
pub mod lod;
pub mod overlays;
pub mod preview;
pub mod section_geometry;
pub mod worker;

pub use baked::{ghost_alpha, status_rgb, tint_index_color};
pub use block_models::{
    candidate_models_for_block, heuristic_models_for_block, model_transform, BlockModelResolver,
    ModelPart, ResolvedPart, ResolvedRenderState,
};
pub use ghost::{
    block_outline_lines, box_lines, build_cube_quads, collect_placement_blocks,
    collect_placement_blocks_indexed, filter_by_layer, is_in_view, is_unplaced_ghost,
    matches_render_style, origin_marker_lines, region_outline_lines, unplaced_block_outline_lines,
    write_cube_quads, CachedPlacementIndex, GhostBlockData, GhostRendererState, ModelStateCache,
};
pub use index::{IndexedCandidate, PlacementRenderIndex, RenderIndexKey, SectionBlock, ViewFrustum};
pub use layers::*;
pub use overlays::*;
pub use worker::{
    collect_snapshot, prepare_ghost_blocks, worker_compare, WorkerState, WorldSnapshot,
};
