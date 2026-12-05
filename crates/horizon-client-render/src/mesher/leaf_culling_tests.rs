//! Leaf culling through the real mesher: face counts, the opaque layer and the
//! conservative cases (cavities, partial neighbours, missing chunks, column
//! ends). Needs prepared resources, like the other mesher geometry tests.
use super::*;
use crate::{
    assets::{Assets, RenderAssets},
    biome::Biomes,
    blocks::BlockFacts,
    chunk::{Chunk, ColumnLayout},
    graphics::LeafCullingMode,
    models,
};

struct Fixture {
    assets: Assets,
    facts: BlockFacts,
    biomes: Biomes,
    render: RenderAssets,
    visibility: horizon_world::block_render::FaceVisibility,
    tables: MeshTables,
}

fn fixture() -> Fixture {
    let root = std::env::var_os("HORIZON_MESH_TEST_RESOURCES")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../.local/horizon-client/26.3")
        });
    let assets = Assets::load(&root).unwrap();
    let facts = BlockFacts::load(&root, assets.registry).unwrap();
    let biomes = Biomes::load(&horizon_assets::resource_source::ResourceRoot::directory(
        root.to_path_buf(),
    ))
    .unwrap();
    let render = assets
        .reload(&horizon_assets::resource_source::ResourceRoot::directory(
            root.to_path_buf(),
        ))
        .unwrap();
    let visibility = models::load_visibility(&root, assets.registry).unwrap();
    let tables = MeshTables::new(&assets, &render, &facts, visibility.clone(), None).unwrap();
    Fixture {
        assets,
        facts,
        biomes,
        render,
        visibility,
        tables,
    }
}

fn state(f: &Fixture, name: &str) -> u32 {
    f.assets.registry.default_state(name).unwrap().0
}

fn leaves_cube(chunk: &mut Chunk, min: i32, max: i32, y: i32, state: u32) {
    for z in min..=max {
        for x in min..=max {
            chunk.set(x, y, z, state);
        }
    }
}

fn leaf_cube(f: &Fixture, min: i32, max: i32, base: i32, name: &str) -> Chunk {
    let mut chunk = Chunk::empty(0, 0);
    let state = state(f, name);
    for y in base..base + (max - min + 1) {
        leaves_cube(&mut chunk, min, max, y, state);
    }
    chunk
}

fn mesher(f: &Fixture, mode: LeafCullingMode) -> Mesher<'_> {
    Mesher {
        nether_shading: false,
        shader_pack_lighting: false,
        separate_ao: false,
        shader_pack: false,
        looks: false,
        assets: &f.assets,
        render: &f.render,
        tables: &f.tables,
        biomes: &f.biomes,
        visibility: f.visibility.clone(),
        zoom: BiomeZoom::new(0),
        blend_radius: 0,
        smooth_lighting: false,
        cutout_leaves: true,
        opaque_ice: false,
        translucent_layers: &[],
        leaf_culling: mode,
        hidden_states: &[],
        part_tables: Default::default(),
    }
}

fn mesh(
    f: &Fixture,
    _chunk: &Chunk,
    region: [[Option<&Chunk>; 3]; 3],
    sy: i32,
    mode: LeafCullingMode,
) -> SectionMesh {
    mesher(f, mode).mesh(&region, sy)
}

fn around(chunk: &Chunk) -> [[Option<&Chunk>; 3]; 3] {
    [[Some(chunk); 3]; 3]
}

/// (opaque, cutout) leaf quads, rejecting a quad whose four vertices disagree.
fn quads(mesh: &SectionMesh) -> (usize, usize) {
    let mut opaque = 0;
    let mut cutout = 0;
    for quad in mesh.solid.as_chunks::<4>().0 {
        let flags = quad
            .iter()
            .map(|v| v.layer & OPAQUE_LAYER != 0)
            .collect::<Vec<_>>();
        assert!(
            flags.iter().all(|flag| *flag == flags[0]),
            "a quad mixed opaque and cutout vertices: {flags:?}"
        );
        if flags[0] {
            opaque += 1;
        } else {
            cutout += 1;
        }
    }
    assert_eq!(mesh.solid.len() % 4, 0);
    (opaque, cutout)
}

const BASE: i32 = MIN_Y + 4;

#[test]
#[ignore = "daily"]
fn off_draws_every_fancy_leaf_face() {
    let f = fixture();
    let chunk = leaf_cube(&f, 6, 8, BASE, "minecraft:oak_leaves");
    let mesh = mesh(&f, &chunk, around(&chunk), 0, LeafCullingMode::Off);
    // 27 blocks, six quads each: vanilla's fancy leaves keep the inside.
    assert_eq!(quads(&mesh), (0, 162));
    assert_eq!(mesh.translucent.len(), 0);
}

#[test]
#[ignore = "daily"]
fn solid_draws_the_fully_enclosed_leaf_opaque() {
    let f = fixture();
    let chunk = leaf_cube(&f, 6, 8, BASE, "minecraft:oak_leaves");
    let solid = mesh(&f, &chunk, around(&chunk), 0, LeafCullingMode::Solid);
    // Only the centre has all six sides covered: its six quads go opaque.
    assert_eq!(quads(&solid), (6, 156));

    let aggressive = mesh(
        &f,
        &chunk,
        around(&chunk),
        0,
        LeafCullingMode::SolidAggressive,
    );
    // Aggressive also takes the six face-centre leaves: seven blocks opaque.
    assert_eq!(quads(&aggressive), (42, 120));
}

#[test]
#[ignore = "daily"]
fn aggressive_solidifies_the_next_shell_layer_of_a_five_cube() {
    let f = fixture();
    let chunk = leaf_cube(&f, 5, 9, BASE, "minecraft:oak_leaves");
    let solid = mesh(&f, &chunk, around(&chunk), 0, LeafCullingMode::Solid);
    // The 3x3x3 inside the surface: 27 blocks, six quads each.
    assert_eq!(quads(&solid), (162, 588));
    let aggressive = mesh(
        &f,
        &chunk,
        around(&chunk),
        0,
        LeafCullingMode::SolidAggressive,
    );
    // The 3x3x3 inside plus the 3x3 face centre of each of the six sides.
    assert_eq!(quads(&aggressive), (486, 264));
}

#[test]
#[ignore = "daily"]
fn hollow_drops_only_the_faces_two_leaves_share() {
    let f = fixture();
    let chunk = leaf_cube(&f, 6, 8, BASE, "minecraft:oak_leaves");
    let hollow = mesh(&f, &chunk, around(&chunk), 0, LeafCullingMode::Hollow);
    // 162 quads minus the 54 shared pairs' 108 faces: the 3x3x3 shell.
    assert_eq!(quads(&hollow), (0, 54));
}

#[test]
#[ignore = "daily"]
fn mixed_species_count_as_one_leaf_volume() {
    let f = fixture();
    let oak = state(&f, "minecraft:oak_leaves");
    let birch = state(&f, "minecraft:birch_leaves");
    let mut chunk = Chunk::empty(0, 0);
    for y in BASE..BASE + 3 {
        for z in 6..=8 {
            for x in 6..=8 {
                chunk.set(x, y, z, if (x + y + z) % 2 == 0 { oak } else { birch });
            }
        }
    }
    let solid = mesh(&f, &chunk, around(&chunk), 0, LeafCullingMode::Solid);
    assert_eq!(quads(&solid), (6, 156));
    let hollow = mesh(&f, &chunk, around(&chunk), 0, LeafCullingMode::Hollow);
    assert_eq!(quads(&hollow), (0, 54));
}

#[test]
#[ignore = "daily"]
fn a_cavity_keeps_its_six_faces_and_its_rim_stays_cutout() {
    let f = fixture();
    let mut chunk = leaf_cube(&f, 5, 9, BASE, "minecraft:oak_leaves");
    chunk.set(7, BASE + 2, 7, 0);
    let hollow = mesh(&f, &chunk, around(&chunk), 0, LeafCullingMode::Hollow);
    // Five-cube shell (150) plus the six faces around the one-block cavity.
    assert_eq!(quads(&hollow), (0, 156));
    let solid = mesh(&f, &chunk, around(&chunk), 0, LeafCullingMode::Solid);
    // The six leaves around the cavity are exposed, so they stay cutout; the
    // other 20 inner leaves draw solid. The cavity block itself has no quads.
    assert_eq!(quads(&solid), (120, 624));
}

#[test]
#[ignore = "daily"]
fn section_boundary_faces_stay_with_a_loaded_neighbour() {
    let f = fixture();
    let leaf = state(&f, "minecraft:oak_leaves");
    let chunk = leaf_cube(&f, 12, 15, BASE, "minecraft:oak_leaves");
    // A loaded east chunk whose x=0 column continues the canopy.
    let mut east = Chunk::empty(1, 0);
    for y in BASE..BASE + 4 {
        for z in 12..=15 {
            east.set(0, y, z, leaf);
        }
    }
    let mut region = around(&chunk);
    region[1][2] = Some(&east);
    let joined = mesh(&f, &chunk, region, 0, LeafCullingMode::Hollow);
    let mut region = around(&chunk);
    region[1][2] = None;
    let missing = mesh(&f, &chunk, region, 0, LeafCullingMode::Hollow);
    // The east faces of the x=15 leaves are on the section boundary: a loaded
    // neighbour does not let Hollow drop them, and a missing one does not
    // change the mesh either.
    assert_eq!(joined.solid.len(), missing.solid.len());
    let off = mesh(&f, &chunk, around(&chunk), 0, LeafCullingMode::Off);
    assert!(joined.solid.len() < off.solid.len());
}

#[test]
#[ignore = "daily"]
fn the_top_of_a_one_section_column_stays_visible() {
    let f = fixture();
    let leaf = state(&f, "minecraft:oak_leaves");
    let layout = ColumnLayout::new(0, 16).unwrap();
    let mut chunk = Chunk::with_layout(0, 0, layout);
    for y in 13..16 {
        leaves_cube(&mut chunk, 5, 7, y, leaf);
    }
    let hollow = mesh(&f, &chunk, around(&chunk), 0, LeafCullingMode::Hollow);
    let solid = mesh(&f, &chunk, around(&chunk), 0, LeafCullingMode::Solid);
    // y=15 is the column's top: the faces toward y=16 are unknown, so they
    // stay, and the y=15 leaves are not enclosed.
    assert!(!hollow.solid.is_empty());
    assert!(solid.solid.iter().any(|v| v.pos[1] == 16.0));
    assert!(
        solid
            .solid
            .iter()
            .filter(|v| v.pos[1] == 16.0)
            .all(|v| v.layer & OPAQUE_LAYER == 0)
    );
}

#[test]
#[ignore = "daily"]
fn a_world_without_leaves_meshes_identically_in_every_mode() {
    let f = fixture();
    let mut chunk = Chunk::empty(0, 0);
    for y in BASE..BASE + 3 {
        leaves_cube(&mut chunk, 6, 8, y, state(&f, "minecraft:stone"));
    }
    let off = mesh(&f, &chunk, around(&chunk), 0, LeafCullingMode::Off);
    for mode in LeafCullingMode::ALL {
        let other = mesh(&f, &chunk, around(&chunk), 0, mode);
        assert_eq!(off.solid.len(), other.solid.len(), "{mode:?}");
        assert_eq!(off.translucent.len(), other.translucent.len(), "{mode:?}");
        for (a, b) in off.solid.iter().zip(&other.solid) {
            assert_eq!(
                (a.pos, a.uv, a.layer, a.light, a.color),
                (b.pos, b.uv, b.layer, b.light, b.color),
                "{mode:?}"
            );
        }
        for (a, b) in off.translucent.iter().zip(&other.translucent) {
            assert_eq!(
                (a.pos, a.uv, a.layer, a.light, a.color),
                (b.pos, b.uv, b.layer, b.light, b.color),
                "{mode:?}"
            );
        }
    }
}

/// A state a mod hides is air to the mesher: its own faces vanish and the neighbour's face
/// toward it shows, where a solid block covered it.
#[test]
#[ignore = "daily"]
fn a_hidden_state_draws_nothing_and_shows_its_neighbours_face() {
    let f = fixture();
    let (stone, dirt) = (state(&f, "minecraft:stone"), state(&f, "minecraft:dirt"));
    let mut chunk = Chunk::empty(0, 0);
    chunk.set(8, 8, 8, stone);
    chunk.set(9, 8, 8, dirt);
    let mut hidden = vec![false; f.assets.registry.len()];
    let faces = |hidden: &[bool]| {
        let mut mesher = Mesher {
            nether_shading: false,
            shader_pack_lighting: false,
            separate_ao: false,
            shader_pack: false,
            looks: false,
            assets: &f.assets,
            render: &f.render,
            tables: &f.tables,
            biomes: &f.biomes,
            visibility: f.visibility.clone(),
            zoom: BiomeZoom::new(0),
            blend_radius: 0,
            smooth_lighting: false,
            cutout_leaves: true,
            opaque_ice: false,
            translucent_layers: &[],
            leaf_culling: LeafCullingMode::Off,
            hidden_states: hidden,
            part_tables: Default::default(),
        };
        mesher.mesh(&around(&chunk), 4).solid.len() / 4
    };
    assert_eq!(faces(&[]), 10, "two touching blocks show five faces each");
    hidden[stone as usize] = true;
    assert_eq!(
        faces(&hidden),
        6,
        "the stone is gone and the dirt shows the face toward it"
    );
    hidden[dirt as usize] = true;
    assert_eq!(faces(&hidden), 0);
}

#[test]
#[ignore = "daily"]
fn opaque_leaves_keep_the_same_mesh_across_modes_and_reused_scratch() {
    let f = fixture();
    let chunk = leaf_cube(&f, 5, 9, BASE, "minecraft:oak_leaves");
    let region = around(&chunk);
    let mut mesher = mesher(&f, LeafCullingMode::SolidAggressive);
    let mut scratch = MeshScratch::default();
    let mut reused = mesher.mesh_reusing(&region, 0, SectionMesh::default(), &mut scratch);
    assert_eq!(quads(&reused), (486, 264));

    mesher.cutout_leaves = false;
    mesher.leaf_culling = LeafCullingMode::Off;
    let expected = mesher.mesh(&region, 0);
    assert_eq!(quads(&expected), (150, 0));
    for mode in LeafCullingMode::ALL {
        mesher.leaf_culling = mode;
        reused = mesher.mesh_reusing(&region, 0, reused, &mut scratch);
        assert_eq!(
            bytemuck::cast_slice::<_, u8>(&expected.solid),
            bytemuck::cast_slice::<_, u8>(&reused.solid),
            "opaque leaves in {mode:?}"
        );
        assert_eq!(
            bytemuck::cast_slice::<_, u8>(&expected.translucent),
            bytemuck::cast_slice::<_, u8>(&reused.translucent),
            "opaque leaves in {mode:?}"
        );
        assert_eq!(expected.visibility, reused.visibility);
        assert_eq!(expected.block_entities, reused.block_entities);
        assert_eq!(expected.lights, reused.lights);
    }

    // The worker may return to fancy leaves after skipping the mask for fast leaves.
    mesher.cutout_leaves = true;
    mesher.leaf_culling = LeafCullingMode::SolidAggressive;
    reused = mesher.mesh_reusing(&region, 0, reused, &mut scratch);
    assert_eq!(quads(&reused), (486, 264));
}

#[test]
#[ignore = "daily"]
fn crossed_grass_keeps_its_unculled_faces_beside_opaque_blocks() {
    let f = fixture();
    let mut chunk = Chunk::empty(0, 0);
    let (x, y, z) = (8, BASE + 2, 8);
    chunk.set(x, y, z, state(&f, "minecraft:short_grass"));
    let alone = mesh(&f, &chunk, around(&chunk), 0, LeafCullingMode::Off);
    // Two crossed, double-sided planes: none of their four quads has a cullface.
    assert_eq!(alone.solid.len(), 16);
    let layer = alone.solid[0].layer;
    let stone = state(&f, "minecraft:stone");
    for (direction, [dx, dy, dz], _) in DIRECTIONS {
        if direction != Direction::Up {
            chunk.set(x + dx, y + dy, z + dz, stone);
        }
    }
    let surrounded = mesh(&f, &chunk, around(&chunk), 0, LeafCullingMode::Off);
    let grass: Vec<_> = surrounded
        .solid
        .iter()
        .copied()
        .filter(|vertex| vertex.layer == layer)
        .collect();
    assert_eq!(
        bytemuck::cast_slice::<_, u8>(&alone.solid),
        bytemuck::cast_slice::<_, u8>(&grass)
    );
}

#[test]
#[ignore = "daily"]
fn fast_leaf_cubes_seal_section_visibility_but_keep_light_facts() {
    let f = fixture();
    let leaf = state(&f, "minecraft:oak_leaves");
    let facts = f.tables.facts(BlockStateId(leaf)).unwrap();
    assert!(!facts.solid_render);
    assert!(facts.light_permeable);
    let mut chunk = Chunk::empty(0, 0);
    // One complete leaf wall disconnects west from east only with fast leaves.
    for y in 0..16 {
        for z in 0..16 {
            chunk.set(8, MIN_Y + y, z, leaf);
        }
    }
    let mut mesher = mesher(&f, LeafCullingMode::Off);
    assert_eq!(mesher.mesh(&around(&chunk), 0).visibility, ALL_VISIBLE);
    mesher.cutout_leaves = false;
    let visibility = mesher.mesh(&around(&chunk), 0).visibility;
    let west_east = 1u64 << (Direction::West as u8 * 6 + Direction::East as u8);
    let east_west = 1u64 << (Direction::East as u8 * 6 + Direction::West as u8);
    assert_eq!(visibility & (west_east | east_west), 0);
    assert_ne!(visibility, 0, "the spaces on either side remain connected");
    mesher.shader_pack = true;
    assert_eq!(mesher.mesh(&around(&chunk), 0).visibility, ALL_VISIBLE);
    mesher.shader_pack = false;
    // A single real opening must restore the flood-fill connection.
    chunk.set(8, MIN_Y + 8, 8, 0);
    assert_eq!(mesher.mesh(&around(&chunk), 0).visibility, ALL_VISIBLE);
}

#[test]
#[ignore = "daily"]
fn fast_leaf_cubes_hide_the_opaque_neighbours_shared_face() {
    let f = fixture();
    let mut chunk = Chunk::empty(0, 0);
    chunk.set(8, BASE, 8, state(&f, "minecraft:stone"));
    chunk.set(9, BASE, 8, state(&f, "minecraft:oak_leaves"));
    let mut mesher = mesher(&f, LeafCullingMode::Off);
    assert_eq!(quads(&mesher.mesh(&around(&chunk), 0)), (6, 5));
    mesher.cutout_leaves = false;
    // The leaf face toward stone was already hidden; now stone's face toward
    // the guaranteed opaque cube is hidden as well.
    assert_eq!(quads(&mesher.mesh(&around(&chunk), 0)), (10, 0));
}

/// Rebuild per-face geometry caches as resource-pack baking does.
fn transform_faces(
    f: &mut Fixture,
    model_name: &str,
    mut transform: impl FnMut(&mut horizon_assets::bake::ModelQuad),
) {
    let mut changed = 0;
    for (variant, model) in f.render.model_catalog.models_mut() {
        if variant.model != model_name {
            continue;
        }
        for face in &mut model.faces {
            let mut quad = face.quad.clone();
            transform(&mut quad);
            *face = crate::models::catalog::BakedFace::new(
                quad,
                face.layer,
                face.opaque,
                face.translucent,
                face.fusion,
            );
        }
        model.cube = None;
        changed += 1;
    }
    assert!(changed > 0, "fixture did not change {model_name}");
    f.tables = MeshTables::new(&f.assets, &f.render, &f.facts, f.visibility.clone(), None).unwrap();
}

#[test]
#[ignore = "daily"]
fn fast_leaf_cubes_keep_their_boundary_toward_partial_leaf_models_in_every_mode() {
    let mut f = fixture();
    transform_faces(&mut f, "minecraft:block/birch_leaves", |quad| {
        for p in &mut quad.positions {
            p[1] *= 0.5;
        }
    });
    let oak = state(&f, "minecraft:oak_leaves");
    let birch = state(&f, "minecraft:birch_leaves");
    assert!(f.tables.solid_with_fast_leaves[oak as usize]);
    assert!(!f.tables.solid_with_fast_leaves[birch as usize]);
    let (x, y, z) = (8, BASE + 2, 8);
    let mut chunk = Chunk::empty(0, 0);
    chunk.set(x, y, z, oak);
    let mut mesher = mesher(&f, LeafCullingMode::Off);
    mesher.cutout_leaves = false;
    let oak_layer = mesher.mesh(&around(&chunk), 0).solid[0].layer;
    for (_, [dx, dy, dz], _) in DIRECTIONS {
        // Back every partial leaf with another leaf to exercise Hidden too.
        for distance in [1, 2] {
            chunk.set(x + distance * dx, y + distance * dy, z + distance * dz, birch);
        }
    }
    for mode in LeafCullingMode::ALL {
        mesher.leaf_culling = mode;
        let mesh = mesher.mesh(&around(&chunk), 0);
        let oak_faces = mesh
            .solid
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|face| face[0].layer == oak_layer)
            .count();
        assert_eq!(oak_faces, 6, "partial leaves opened the opaque cube in {mode:?}");
    }
}

#[test]
#[ignore = "daily"]
fn fast_leaf_neighbours_keep_protruding_solid_model_faces() {
    let mut f = fixture();
    transform_faces(&mut f, "minecraft:block/stone", |quad| {
        for p in &mut quad.positions {
            p[0] += 2.0;
        }
        quad.cull = None;
    });
    let stone = state(&f, "minecraft:stone");
    let leaf = state(&f, "minecraft:oak_leaves");
    let (x, y, z) = (8, BASE + 2, 8);
    let mut chunk = Chunk::empty(0, 0);
    chunk.set(x, y, z, stone);
    let mut mesher = mesher(&f, LeafCullingMode::Off);
    mesher.cutout_leaves = false;
    let alone = mesher.mesh(&around(&chunk), 0);
    assert_eq!(alone.solid.len(), 24);
    let stone_layer = alone.solid[0].layer;
    for (_, [dx, dy, dz], _) in DIRECTIONS {
        chunk.set(x + dx, y + dy, z + dz, leaf);
    }
    for mode in LeafCullingMode::ALL {
        mesher.leaf_culling = mode;
        let surrounded = mesher.mesh(&around(&chunk), 0);
        let stone: Vec<_> = surrounded
            .solid
            .iter()
            .copied()
            .filter(|vertex| vertex.layer == stone_layer)
            .collect();
        assert_eq!(
            bytemuck::cast_slice::<_, u8>(&alone.solid),
            bytemuck::cast_slice::<_, u8>(&stone),
            "opaque leaves skipped a protruding stone model in {mode:?}"
        );
    }
}
