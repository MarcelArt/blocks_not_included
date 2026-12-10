//! Turns a Chunk's liquid Cells, and its gas Cells whose Element has a tint, into textured liquid and gas
//! meshes.
//!
//! Each liquid Cell is drawn as a box whose top shows how full it is, as [`liquid_fill`] says: it
//! reaches Mass / Capacity of the way up the Cell, kept between `MIN_SURFACE` and 1, or all the
//! way under more of the same liquid. The player swims in the same surface. A face is left out where the box meets more of the same liquid or a solid, except
//! for the part of a side that rises above a lower neighbour's surface. A tinted gas Cell shows a
//! face wherever it borders a different Element that isn't solid.
//!
//! Heights differ from Cell to Cell, so the faces aren't greedy-merged: each is one Cell wide.
//!
//! Every liquid vertex also records how high it stood a Tick ago, by the same rules applied to
//! the Chunk's previous snapshot, so the liquid material can glide each surface up or down to
//! where it stands now (ADR 0007). A Cell that held none of the liquid a Tick ago rises from its
//! floor. A step between two surfaces of one liquid that shows now or a Tick ago is drawn in
//! both, closed into a line at the Cell's own surface where it doesn't show.

use sim::{Cell, ElementId, ElementTable, Phase};

use super::mesher::{ChunkGeometry, ChunkNeighbourhood, chunk_local};
use crate::world::{capacity_grams, liquid_fill};

/// How opaque a liquid is drawn.
pub const LIQUID_ALPHA: f32 = 0.6;

/// Each artwork row in liquids.png is followed by a copy for sampling its wrap edge. The liquid
/// shader relies on this layout: five rows, flat colour from row 4.
#[derive(Clone, Copy, Debug, PartialEq)]
enum LiquidTile {
    Water,
    Magma,
    Flat,
}

impl LiquidTile {
    fn uv(self, u: f32, v: f32) -> [f32; 2] {
        let row = match self {
            Self::Water => v,
            Self::Magma => 2.0 + v,
            Self::Flat => 4.5,
        };
        [u, row / 5.0]
    }
}

/// How a Cell of each Element takes part in drawing fluids.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Look {
    /// Vacuum, and every gas without a tint: nothing is drawn, and a fluid beside it shows its
    /// face.
    Clear,
    /// A fluid shows no face against it, which would be hidden anyway.
    Solid,
    Liquid {
        tile: LiquidTile,
        /// Linear RGBA.
        color: [f32; 4],
        /// Mass of a full Cell: Density × 1 m³.
        capacity_grams: f32,
    },
    TintedGas {
        /// Linear RGBA, with the tint as alpha.
        color: [f32; 4],
    },
}

/// How each Element is drawn as a fluid, by [`ElementId::index`].
#[derive(Clone, Debug)]
pub struct FluidLooks {
    looks: Vec<Look>,
    /// Whether a Cell of each Element is drawn here: a cheap first look at every Cell of a Chunk,
    /// most of which aren't.
    drawn: Vec<bool>,
}

impl FluidLooks {
    pub fn new(elements: &ElementTable) -> Self {
        let looks = elements
            .iter()
            .map(|(_, element)| {
                let [r, g, b] = element.color;
                match element.phase {
                    Phase::Solid => Look::Solid,
                    Phase::Liquid => Look::Liquid {
                        tile: match element.name.as_str() {
                            "Water" => LiquidTile::Water,
                            "Magma" => LiquidTile::Magma,
                            _ => LiquidTile::Flat,
                        },
                        color: [
                            r,
                            g,
                            b,
                            if element.name == "Magma" {
                                1.0
                            } else {
                                LIQUID_ALPHA
                            },
                        ],
                        capacity_grams: capacity_grams(element),
                    },
                    Phase::Gas if element.tint > 0.0 => Look::TintedGas {
                        color: [r, g, b, element.tint],
                    },
                    Phase::Gas | Phase::Vacuum => Look::Clear,
                }
            })
            .collect::<Vec<_>>();
        let drawn = looks
            .iter()
            .map(|look| matches!(look, Look::Liquid { .. } | Look::TintedGas { .. }))
            .collect();
        Self { looks, drawn }
    }

    fn of(&self, element: ElementId) -> Look {
        self.looks
            .get(usize::from(element.index()))
            .copied()
            .unwrap_or(Look::Clear)
    }

    fn is_drawn(&self, element: ElementId) -> bool {
        self.drawn
            .get(usize::from(element.index()))
            .is_some_and(|&drawn| drawn)
    }
}

/// A Chunk's liquids and tinted gases. They are drawn with
/// different materials.
#[derive(Debug, Default)]
pub struct FluidGeometry {
    pub liquid: ChunkGeometry,
    pub gas: ChunkGeometry,
    pub magma: ChunkGeometry,
}

/// Meshes the liquid and tinted gas Cells of a Chunk as they are `now`, with the height each
/// liquid vertex had `before`, the same Chunk's snapshot a Tick earlier. A Cell a neighbourhood
/// doesn't hold counts as Vacuum: one in a missing neighbour Chunk, or diagonally past an edge of
/// the Chunk, such as the Cell above a liquid neighbour across the Chunk's top edge.
pub fn mesh_fluids(
    now: &ChunkNeighbourhood,
    before: &ChunkNeighbourhood,
    looks: &FluidLooks,
) -> FluidGeometry {
    let mut geometry = FluidGeometry::default();
    let cells = now.cells();
    // Most Chunks hold no fluid that is drawn.
    let Some(first) = cells.iter().position(|cell| looks.is_drawn(cell.element)) else {
        return geometry;
    };
    for (index, &cell) in cells.iter().enumerate().skip(first) {
        if !looks.is_drawn(cell.element) {
            continue;
        }
        let look = looks.of(cell.element);
        let around = Around {
            now,
            before,
            looks,
            look,
            pos: chunk_local(index).map(|c| c as i32),
            cell,
        };
        match look {
            Look::Liquid {
                tile: LiquidTile::Magma,
                color,
                capacity_grams,
            } => around.mesh_liquid(color, capacity_grams, &mut geometry.magma),
            Look::Liquid {
                color,
                capacity_grams,
                ..
            } => around.mesh_liquid(color, capacity_grams, &mut geometry.liquid),
            Look::TintedGas { color } => around.mesh_gas(color, &mut geometry.gas),
            Look::Clear | Look::Solid => {}
        }
    }
    geometry
}

/// One fluid Cell of the Chunk being meshed, and what surrounds it now and a Tick ago.
struct Around<'a> {
    now: &'a ChunkNeighbourhood,
    before: &'a ChunkNeighbourhood,
    looks: &'a FluidLooks,
    look: Look,
    /// Relative to the Chunk's origin.
    pos: [i32; 3],
    cell: Cell,
}

impl Around<'_> {
    /// The box of liquid in this Cell: its faces, except where it meets the same liquid or a
    /// solid. Which faces show is decided by the Cells now; how high each reached a Tick ago,
    /// by the same rules applied to the Cells then.
    fn mesh_liquid(&self, color: [f32; 4], capacity_grams: f32, geometry: &mut ChunkGeometry) {
        let height = self.surface(self.now, self.pos, capacity_grams);
        let height_before = self.surface(self.before, self.pos, capacity_grams);
        // The whole box, from the Cell's floor to its surface.
        let (whole, whole_before) = ([0.0, height], [0.0, height_before]);
        let above = self.next(Facing::UP);
        // A full Cell's top lies flush against a solid above it.
        if !self.is_same(above) && !(self.is_solid(above) && height >= 1.0) {
            self.push_face(geometry, Facing::UP, whole, whole_before, color);
        }
        let below = self.next(Facing::DOWN);
        if !self.is_same(below) && !self.is_solid(below) {
            self.push_face(geometry, Facing::DOWN, whole, whole_before, color);
        }
        for facing in Facing::AROUND {
            let next = self.next(facing);
            if self.is_solid(next) {
                continue;
            }
            if !self.is_same(next) {
                self.push_face(geometry, facing, whole, whole_before, color);
                continue;
            }
            // Only the part of the side above the neighbour's surface shows. Where it doesn't
            // show, now or a Tick ago, both its edges sit at this Cell's surface: as the two
            // surfaces glide past each other, the face opens from a line or closes into one, and
            // no gap shows between them.
            let beside = facing.step(self.pos);
            let step = |low: f32, high: f32| (low < high).then_some([low, high]);
            let shown = step(self.surface(self.now, beside, capacity_grams), height);
            let shown_before = step(
                self.surface(self.before, beside, capacity_grams),
                height_before,
            );
            if shown.is_some() || shown_before.is_some() {
                self.push_face(
                    geometry,
                    facing,
                    shown.unwrap_or([height; 2]),
                    shown_before.unwrap_or([height_before; 2]),
                    color,
                );
            }
        }
    }

    /// A face on each side of this Cell that borders a different Element that isn't solid.
    fn mesh_gas(&self, color: [f32; 4], geometry: &mut ChunkGeometry) {
        for facing in Facing::ALL {
            let next = self.next(facing);
            if !self.is_same(next) && !self.is_solid(next) {
                self.push_face(geometry, facing, [0.0, 1.0], [0.0, 1.0], color);
            }
        }
    }

    /// How high the liquid at `pos`, this Cell or a neighbour, is drawn within its Cell in
    /// `cells`, from 0 to 1: 0, the Cell's floor, where `cells` holds none of this Cell's liquid
    /// there.
    fn surface(&self, cells: &ChunkNeighbourhood, pos: [i32; 3], capacity_grams: f32) -> f32 {
        match cells.cell(pos) {
            Some(cell) if cell.element == self.cell.element => {
                let same_above = self.is_same(cells.cell(Facing::UP.step(pos)));
                liquid_fill(cell.mass_grams, capacity_grams, same_above)
            }
            _ => 0.0,
        }
    }

    /// The neighbouring Cell `facing` points to now, if it is known.
    fn next(&self, facing: Facing) -> Option<Cell> {
        self.now.cell(facing.step(self.pos))
    }

    /// Whether `other` holds this Cell's Element. An unknown Cell counts as Vacuum.
    fn is_same(&self, other: Option<Cell>) -> bool {
        other.is_some_and(|other| other.element == self.cell.element)
    }

    /// Whether `other` is solid. An unknown Cell counts as Vacuum.
    fn is_solid(&self, other: Option<Cell>) -> bool {
        other.is_some_and(|other| self.looks.of(other.element) == Look::Solid)
    }

    /// Adds the face `facing` of the box that fills this Cell from `low` to `high` up its height
    /// now, and from `low_before` to `high_before` a Tick ago, wound counter-clockwise seen from
    /// outside. Only liquid faces record where they stood a Tick ago.
    fn push_face(
        &self,
        geometry: &mut ChunkGeometry,
        facing: Facing,
        [low, high]: [f32; 2],
        [low_before, high_before]: [f32; 2],
        color: [f32; 4],
    ) {
        let [x, y, z] = self.pos.map(|c| c as f32);
        let now = ([x, y + low, z], [x + 1.0, y + high, z + 1.0]);
        let before = ([x, y + low_before, z], [x + 1.0, y + high_before, z + 1.0]);
        // The face lies across `axis`; `u` and `v` follow it in turn, so u × v points along
        // +axis, and corners ordered (0, 0), (1, 0), (1, 1), (0, 1) in (u, v) wind
        // counter-clockwise seen from +axis. The other way round suits a face towards −axis.
        let Facing { axis, positive } = facing;
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        let corner = |(min, max): ([f32; 3], [f32; 3]), along_u: bool, along_v: bool| {
            let mut corner = [0.0; 3];
            corner[axis] = if positive { max[axis] } else { min[axis] };
            corner[u] = if along_u { max[u] } else { min[u] };
            corner[v] = if along_v { max[v] } else { min[v] };
            corner
        };
        let corners = if positive {
            [(false, false), (true, false), (true, true), (false, true)]
        } else {
            [(false, false), (false, true), (true, true), (true, false)]
        };
        let first = u32::try_from(geometry.positions.len()).expect("fewer than 2³² vertices");
        let mut normal = [0.0; 3];
        normal[axis] = if positive { 1.0 } else { -1.0 };
        for (along_u, along_v) in corners {
            let position = corner(now, along_u, along_v);
            if let Look::Liquid { tile, .. } = self.look {
                geometry
                    .previous_y
                    .push(corner(before, along_u, along_v)[1]);
                let [px, py, pz] = position;
                // One repeat per Cell. Vertical faces sample only their visible height.
                let (u, v) = match axis {
                    0 => (pz, py - y),
                    1 => (px, pz - z),
                    _ => (px, py - y),
                };
                geometry.uvs.push(tile.uv(u, v));
            }
            geometry.positions.push(position);
            geometry.normals.push(normal);
            geometry.colors.push(color);
        }
        geometry
            .indices
            .extend([0, 1, 2, 0, 2, 3].map(|corner| first + corner));
    }
}

/// Which way a face of a Cell looks: across `axis` (0 for x, 1 for y, 2 for z), towards its
/// positive or negative end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Facing {
    axis: usize,
    positive: bool,
}

impl Facing {
    const UP: Self = Self::new(1, true);
    const DOWN: Self = Self::new(1, false);
    /// The four sides.
    const AROUND: [Self; 4] = [
        Self::new(0, true),
        Self::new(0, false),
        Self::new(2, true),
        Self::new(2, false),
    ];
    const ALL: [Self; 6] = [
        Self::UP,
        Self::DOWN,
        Self::AROUND[0],
        Self::AROUND[1],
        Self::AROUND[2],
        Self::AROUND[3],
    ];

    const fn new(axis: usize, positive: bool) -> Self {
        Self { axis, positive }
    }

    /// The position one Cell from `pos` this way.
    fn step(self, mut pos: [i32; 3]) -> [i32; 3] {
        pos[self.axis] += if self.positive { 1 } else { -1 };
        pos
    }
}

#[cfg(test)]
mod tests {
    use sim::CellPos;

    use super::*;
    use crate::render::test_support::{
        GlidingQuad, Quad, World, elements, expected_quads, origin_neighbourhood, previous_ys,
        quads_of, world, world_with_mass,
    };

    /// Water's colour at [`LIQUID_ALPHA`].
    const WATER: [f32; 4] = [0.15, 0.35, 0.8, 0.6];
    /// Steam's colour at its tint, 0.15.
    const STEAM: [f32; 4] = [0.95, 0.95, 0.95, 0.15];

    const UP: [f32; 3] = [0.0, 1.0, 0.0];
    const DOWN: [f32; 3] = [0.0, -1.0, 0.0];
    const EAST: [f32; 3] = [1.0, 0.0, 0.0];
    const WEST: [f32; 3] = [-1.0, 0.0, 0.0];
    const SOUTH: [f32; 3] = [0.0, 0.0, 1.0];
    const NORTH: [f32; 3] = [0.0, 0.0, -1.0];

    /// The origin Chunk's fluids in `world`, as they stood a Tick ago too.
    fn geometry(world: &World) -> FluidGeometry {
        gliding(world, world)
    }

    /// The origin Chunk's fluids as they stand in `now`, having stood as in `before` a Tick ago.
    fn gliding(now: &World, before: &World) -> FluidGeometry {
        mesh_fluids(
            &origin_neighbourhood(now),
            &origin_neighbourhood(before),
            &FluidLooks::new(&elements()),
        )
    }

    /// The face of a Cell on the floor of the Chunk, `(x, 0, z)`, across the plane `y = height`:
    /// at `height` now and `before` a Tick ago.
    fn level(normal: [f32; 3], [x, z]: [f32; 2], height: f32, before: f32) -> GlidingQuad {
        GlidingQuad::new(
            normal,
            [
                ([x, height, z], before),
                ([x + 1.0, height, z], before),
                ([x, height, z + 1.0], before),
                ([x + 1.0, height, z + 1.0], before),
            ],
        )
    }

    /// The face across the plane `x`, from `z` to `z + 1`: from `low` to `high` up the floor
    /// Cell now, and from `low_before` to `high_before` a Tick ago.
    fn across_x(
        normal: [f32; 3],
        [x, z]: [f32; 2],
        [low, high]: [f32; 2],
        [low_before, high_before]: [f32; 2],
    ) -> GlidingQuad {
        GlidingQuad::new(
            normal,
            [
                ([x, low, z], low_before),
                ([x, low, z + 1.0], low_before),
                ([x, high, z], high_before),
                ([x, high, z + 1.0], high_before),
            ],
        )
    }

    fn liquid_quads(world: &World) -> Vec<Quad> {
        quads_of(&geometry(world).liquid)
    }

    fn gas_quads(world: &World) -> Vec<Quad> {
        quads_of(&geometry(world).gas)
    }

    /// The four side faces of the Cell whose lowest corner is `(x, y, z)`, from `y + low` to
    /// `y + high`, as `(normal, min, max)`.
    fn sides([x, y, z]: [f32; 3], low: f32, high: f32) -> [([f32; 3], [f32; 3], [f32; 3]); 4] {
        let (bottom, top) = (y + low, y + high);
        [
            (EAST, [x + 1.0, bottom, z], [x + 1.0, top, z + 1.0]),
            (WEST, [x, bottom, z], [x, top, z + 1.0]),
            (SOUTH, [x, bottom, z + 1.0], [x + 1.0, top, z + 1.0]),
            (NORTH, [x, bottom, z], [x + 1.0, top, z]),
        ]
    }

    /// The top face of the Cell whose lowest corner is `(x, y, z)`, at `y + height`.
    fn top([x, y, z]: [f32; 3], height: f32) -> ([f32; 3], [f32; 3], [f32; 3]) {
        (UP, [x, y + height, z], [x + 1.0, y + height, z + 1.0])
    }

    #[test]
    fn water_step_samples_the_upper_three_quarters_of_its_tile() {
        let world = world_with_mass(&[
            (CellPos::new(31, 6, 7), "Water", 1_000_000),
            (CellPos::new(32, 6, 7), "Water", 250_000),
        ]);
        let mesh = geometry(&world).liquid.into_mesh();
        let Some(bevy::mesh::VertexAttributeValues::Float32x2(uvs)) =
            mesh.attribute(bevy::prelude::Mesh::ATTRIBUTE_UV_0)
        else {
            panic!("liquid faces need texture coordinates");
        };
        // Top, underside, then the east face. Water occupies the first of five tile rows.
        assert_eq!(
            &uvs[8..12],
            &[[7.0, 0.05], [7.0, 0.2], [8.0, 0.2], [8.0, 0.05]]
        );
    }

    #[test]
    fn surfaces_repeat_across_chunks_at_both_fill_heights() {
        let world = world_with_mass(&[
            (CellPos::new(31, 6, 7), "Water", 1_000_000),
            (CellPos::new(32, 6, 7), "Water", 250_000),
        ]);
        for (chunk_x, x, height) in [(0, 31.0, 7.0), (1, 0.0, 6.25)] {
            let chunk = ChunkNeighbourhood::gather(sim::ChunkPos::new(chunk_x, 0, 0), |pos| {
                world.get(&pos).cloned()
            })
            .unwrap();
            let liquid = mesh_fluids(&chunk, &chunk, &FluidLooks::new(&elements())).liquid;
            for i in 0..8 {
                let [px, py, pz] = liquid.positions[i];
                assert_eq!(py, if i < 4 { height } else { 6.0 });
                assert!(px == x || px == x + 1.0);
                // x wraps every metre. Both surfaces span exactly Water's first row.
                assert_eq!(liquid.uvs[i], [px, if pz == 7.0 { 0.0 } else { 0.2 }]);
            }
        }
    }

    #[test]
    fn liquid_tiles_follow_element_names_and_gas_keeps_its_tint() {
        let cells = world(&[(CellPos::new(5, 6, 7), "Granite")]);
        let chunk = origin_neighbourhood(&cells);
        for (name, row) in [("Water", 0.0), ("Magma", 0.4), ("Brine", 0.9)] {
            let mut table = ElementTable::new();
            table.add(
                sim::Element::new(name)
                    .phase(Phase::Liquid)
                    .color([0.4, 0.3, 0.7]),
            );
            let fluids = mesh_fluids(&chunk, &chunk, &FluidLooks::new(&table));
            let (liquid, alpha) = if name == "Magma" {
                assert!(fluids.liquid.is_empty());
                let lights = super::super::magma_lights(&fluids.magma);
                assert_eq!(lights.len(), 1);
                assert_eq!(lights[0].x, 5.5);
                assert_eq!(lights[0].z, 7.5);
                assert!(lights[0].y > fluids.magma.positions[0][1]);
                (&fluids.magma, 1.0)
            } else {
                assert!(fluids.magma.is_empty());
                (&fluids.liquid, LIQUID_ALPHA)
            };
            assert_eq!(liquid.uvs[0][1], row);
            assert_eq!(liquid.colors, vec![[0.4, 0.3, 0.7, alpha]; 24]);
            if name == "Brine" {
                assert!(liquid.uvs.iter().all(|uv| uv[1] == 0.9));
            }
        }
        let gas = geometry(&world(&[(CellPos::new(5, 6, 7), "Steam")])).gas;
        assert!(gas.uvs.is_empty());
        assert_eq!(gas.colors, vec![STEAM; 24]);
    }

    #[test]
    fn a_half_full_liquid_cell_has_its_top_face_at_half_height() {
        // 500 kg of Water is half its 1,000 kg Capacity, standing on Granite.
        let world = world_with_mass(&[
            (CellPos::new(5, 6, 7), "Water", 500_000),
            (CellPos::new(5, 5, 7), "Granite", 2_700_000),
        ]);

        // The top lies at y + 0.5 = 6.5, and each side reaches up to it. Nothing faces the
        // Granite below.
        let cell = [5.0, 6.0, 7.0];
        let mut expected = vec![top(cell, 0.5)];
        expected.extend(sides(cell, 0.0, 0.5));
        assert_eq!(liquid_quads(&world), expected_quads(WATER, &expected));
    }

    #[test]
    fn a_liquid_cell_under_the_same_liquid_has_no_top_face() {
        // 900 kg of Water under 1,000 kg more, on Granite.
        let world = world_with_mass(&[
            (CellPos::new(5, 6, 7), "Water", 900_000),
            (CellPos::new(5, 7, 7), "Water", 1_000_000),
            (CellPos::new(5, 5, 7), "Granite", 2_700_000),
        ]);

        // The lower Cell is drawn to its full height, though it holds 0.9 of its Capacity, so
        // its sides meet the upper Cell's at y = 7. Only the upper Cell has a top, at y = 8.
        let mut expected = vec![top([5.0, 7.0, 7.0], 1.0)];
        expected.extend(sides([5.0, 6.0, 7.0], 0.0, 1.0));
        expected.extend(sides([5.0, 7.0, 7.0], 0.0, 1.0));
        assert_eq!(liquid_quads(&world), expected_quads(WATER, &expected));
    }

    #[test]
    fn two_neighbouring_cells_of_the_same_liquid_share_no_side_face() {
        // Two half-full Cells of Water side by side along x, on Granite.
        let world = world_with_mass(&[
            (CellPos::new(5, 6, 7), "Water", 500_000),
            (CellPos::new(6, 6, 7), "Water", 500_000),
            (CellPos::new(5, 5, 7), "Granite", 2_700_000),
            (CellPos::new(6, 5, 7), "Granite", 2_700_000),
        ]);

        // Nothing lies on x = 6 between them. Each Cell has its own top, at y = 6.5.
        let (west, east) = ([5.0, 6.0, 7.0], [6.0, 6.0, 7.0]);
        let [_, west_side, west_south, west_north] = sides(west, 0.0, 0.5);
        let [east_side, _, east_south, east_north] = sides(east, 0.0, 0.5);
        let expected = [
            top(west, 0.5),
            top(east, 0.5),
            west_side,
            west_south,
            west_north,
            east_side,
            east_south,
            east_north,
        ];
        assert_eq!(liquid_quads(&world), expected_quads(WATER, &expected));
    }

    #[test]
    fn a_liquid_cell_next_to_a_solid_has_no_side_face_on_that_side() {
        // A full Cell of Water on Granite, with Granite to its +x side.
        let world = world_with_mass(&[
            (CellPos::new(5, 6, 7), "Water", 1_000_000),
            (CellPos::new(5, 5, 7), "Granite", 2_700_000),
            (CellPos::new(6, 6, 7), "Granite", 2_700_000),
        ]);

        let cell = [5.0, 6.0, 7.0];
        let [_, west, south, north] = sides(cell, 0.0, 1.0);
        let expected = [top(cell, 1.0), west, south, north];
        assert_eq!(liquid_quads(&world), expected_quads(WATER, &expected));
    }

    #[test]
    fn gas_without_a_tint_produces_no_geometry() {
        // Oxygen has no tint. It borders Vacuum, Granite and Steam here.
        let world = world(&[
            (CellPos::new(5, 6, 7), "Oxygen"),
            (CellPos::new(6, 6, 7), "Oxygen"),
            (CellPos::new(5, 5, 7), "Granite"),
            (CellPos::new(31, 6, 7), "Oxygen"),
        ]);

        let geometry = geometry(&world);

        assert!(geometry.liquid.is_empty());
        assert!(geometry.gas.is_empty());
    }

    #[test]
    fn a_liquid_surface_is_drawn_between_5_percent_and_full_height() {
        // 1 g of Water, a thin film, and 1,200 kg, which a Phase Transition can leave over
        // Capacity. Both stand on Granite, apart.
        let world = world_with_mass(&[
            (CellPos::new(5, 6, 7), "Water", 1),
            (CellPos::new(5, 5, 7), "Granite", 2_700_000),
            (CellPos::new(9, 6, 7), "Water", 1_200_000),
            (CellPos::new(9, 5, 7), "Granite", 2_700_000),
        ]);

        // 1 g / 1,000,000 g is far below 0.05, so the film shows at y + 0.05 = 6.05;
        // 1,200,000 g / 1,000,000 g = 1.2 is clamped to 1, at y = 7.
        let (film, full) = ([5.0, 6.0, 7.0], [9.0, 6.0, 7.0]);
        let mut expected = vec![top(film, 0.05), top(full, 1.0)];
        expected.extend(sides(film, 0.0, 0.05));
        expected.extend(sides(full, 0.0, 1.0));
        assert_eq!(liquid_quads(&world), expected_quads(WATER, &expected));
    }

    #[test]
    fn a_step_down_to_the_same_liquid_shows_a_face_above_the_lower_surface() {
        // Spreading Water: a full Cell beside one holding a quarter of its Capacity, on Granite.
        let world = world_with_mass(&[
            (CellPos::new(5, 6, 7), "Water", 1_000_000),
            (CellPos::new(6, 6, 7), "Water", 250_000),
            (CellPos::new(5, 5, 7), "Granite", 2_700_000),
            (CellPos::new(6, 5, 7), "Granite", 2_700_000),
        ]);

        // Between them, at x = 6, the full Cell shows the part of its side above the lower
        // surface: from y + 0.25 = 6.25 up to 7. The lower Cell shows nothing on that side.
        let (high, low) = ([5.0, 6.0, 7.0], [6.0, 6.0, 7.0]);
        let [_, high_west, high_south, high_north] = sides(high, 0.0, 1.0);
        let [step, ..] = sides(high, 0.25, 1.0);
        let [low_east, _, low_south, low_north] = sides(low, 0.0, 0.25);
        let expected = [
            top(high, 1.0),
            top(low, 0.25),
            step,
            high_west,
            high_south,
            high_north,
            low_east,
            low_south,
            low_north,
        ];
        assert_eq!(liquid_quads(&world), expected_quads(WATER, &expected));
    }

    #[test]
    fn a_full_liquid_cell_under_a_solid_has_no_top_face() {
        // Water filling a Cell between a Granite floor and ceiling, and half-filling another.
        let world = world_with_mass(&[
            (CellPos::new(5, 6, 7), "Water", 1_000_000),
            (CellPos::new(5, 5, 7), "Granite", 2_700_000),
            (CellPos::new(5, 7, 7), "Granite", 2_700_000),
            (CellPos::new(9, 6, 7), "Water", 500_000),
            (CellPos::new(9, 5, 7), "Granite", 2_700_000),
            (CellPos::new(9, 7, 7), "Granite", 2_700_000),
        ]);

        // The full Cell's top would lie flush against the ceiling's underside. The half-full
        // Cell's surface, at y + 0.5, is clear of it and shows.
        let (full, half) = ([5.0, 6.0, 7.0], [9.0, 6.0, 7.0]);
        let mut expected = vec![top(half, 0.5)];
        expected.extend(sides(full, 0.0, 1.0));
        expected.extend(sides(half, 0.0, 0.5));
        assert_eq!(liquid_quads(&world), expected_quads(WATER, &expected));
    }

    #[test]
    fn a_liquid_cell_over_gas_shows_its_bottom_face() {
        // A full Cell of Water held above Oxygen, as in a falling stream.
        let world = world_with_mass(&[
            (CellPos::new(5, 6, 7), "Water", 1_000_000),
            (CellPos::new(5, 5, 7), "Oxygen", 1_430),
        ]);

        let cell = [5.0, 6.0, 7.0];
        let mut expected = vec![top(cell, 1.0), (DOWN, [5.0, 6.0, 7.0], [6.0, 6.0, 8.0])];
        expected.extend(sides(cell, 0.0, 1.0));
        assert_eq!(liquid_quads(&world), expected_quads(WATER, &expected));
    }

    #[test]
    fn a_tinted_gas_shows_faces_where_it_borders_a_different_element_that_is_not_solid() {
        // Two Cells of Steam side by side along x, over Granite, with Oxygen to the -z side of
        // the first and Vacuum everywhere else.
        let world = world(&[
            (CellPos::new(5, 6, 7), "Steam"),
            (CellPos::new(6, 6, 7), "Steam"),
            (CellPos::new(5, 5, 7), "Granite"),
            (CellPos::new(6, 5, 7), "Granite"),
            (CellPos::new(5, 6, 6), "Oxygen"),
        ]);

        // No face between the two Cells of Steam, nor against the Granite. Every face is a
        // whole Cell's side.
        let (west, east) = ([5.0, 6.0, 7.0], [6.0, 6.0, 7.0]);
        let [_, west_side, west_south, west_north] = sides(west, 0.0, 1.0);
        let [east_side, _, east_south, east_north] = sides(east, 0.0, 1.0);
        let expected = [
            top(west, 1.0),
            top(east, 1.0),
            west_side,
            west_south,
            west_north,
            east_side,
            east_south,
            east_north,
        ];
        assert_eq!(gas_quads(&world), expected_quads(STEAM, &expected));
        assert!(geometry(&world).liquid.is_empty());
    }

    #[test]
    fn faces_at_the_chunk_border_follow_the_neighbour_chunk() {
        // Full Water in the origin Chunk's +x, +y corner column, at (31, 31, 7). The +x
        // neighbour holds more Water beside it, and the +y neighbour more Water above it.
        let corner = (CellPos::new(31, 31, 7), "Water", 1_000_000);
        let floor = (CellPos::new(31, 30, 7), "Granite", 2_700_000);
        let cell = [31.0, 31.0, 7.0];
        let [east, west, south, north] = sides(cell, 0.0, 1.0);

        let covered = world_with_mass(&[
            corner,
            floor,
            (CellPos::new(32, 31, 7), "Water", 1_000_000),
            (CellPos::new(31, 32, 7), "Water", 1_000_000),
        ]);
        assert_eq!(
            liquid_quads(&covered),
            expected_quads(WATER, &[west, south, north]),
        );

        // Neither neighbour is loaded, so both count as Vacuum.
        let alone = world_with_mass(&[corner, floor]);
        assert_eq!(
            liquid_quads(&alone),
            expected_quads(WATER, &[top(cell, 1.0), east, west, south, north]),
        );
    }

    #[test]
    fn a_rising_surface_records_its_height_a_tick_ago() {
        // Water in the origin Cell: 250 kg a Tick ago and 500 kg now, a quarter and then half of
        // its 1,000 kg Capacity.
        let at = CellPos::new(0, 0, 0);
        let now = world_with_mass(&[(at, "Water", 500_000)]);
        let before = world_with_mass(&[(at, "Water", 250_000)]);

        let quads = previous_ys(&gliding(&now, &before).liquid);

        // A top, an underside over the missing Chunk below, and four sides.
        assert_eq!(quads.len(), 6, "{quads:?}");
        assert!(
            quads.contains(&level(UP, [0.0, 0.0], 0.5, 0.25)),
            "{quads:?}"
        );
        assert!(
            quads.contains(&level(DOWN, [0.0, 0.0], 0.0, 0.0)),
            "{quads:?}"
        );
        // Each side's top corners glide up with the surface; its bottom ones stay on the floor.
        let sides: Vec<_> = quads.iter().filter(|quad| quad.normal[1] == 0.0).collect();
        assert_eq!(sides.len(), 4);
        for side in sides {
            for (position, previous_y) in side.corners {
                let expected = if position[1] == 0.5 { 0.25 } else { 0.0 };
                assert_eq!(previous_y, expected, "{side:?}");
            }
            let tops = side.corners.iter().filter(|(p, _)| p[1] == 0.5).count();
            assert_eq!(tops, 2, "{side:?}");
        }
    }

    #[test]
    fn a_new_liquid_cell_rises_from_its_floor() {
        // Vacuum a Tick ago; 500 kg of Water, half its Capacity, now.
        let now = world_with_mass(&[(CellPos::new(0, 0, 0), "Water", 500_000)]);
        let before = World::new();

        let quads = previous_ys(&gliding(&now, &before).liquid);

        // The top stands at 0.5 now and at the Cell's floor a Tick ago, and so does every other
        // corner.
        assert!(
            quads.contains(&level(UP, [0.0, 0.0], 0.5, 0.0)),
            "{quads:?}"
        );
        for quad in &quads {
            assert!(quad.corners.iter().all(|&(_, y)| y == 0.0), "{quad:?}");
        }
    }

    #[test]
    fn step_faces_glide_with_both_surfaces_even_when_they_cross() {
        // Two Cells of Water side by side along x, with 1,000 kg Capacity: A from 200 kg to
        // 600 kg, B from 800 kg to 400 kg.
        let (a, b) = (CellPos::new(5, 0, 7), CellPos::new(6, 0, 7));
        let now = world_with_mass(&[(a, "Water", 600_000), (b, "Water", 400_000)]);
        let before = world_with_mass(&[(a, "Water", 200_000), (b, "Water", 800_000)]);

        let quads = previous_ys(&gliding(&now, &before).liquid);

        // Both surfaces glide, past each other.
        assert!(
            quads.contains(&level(UP, [5.0, 7.0], 0.6, 0.2)),
            "{quads:?}"
        );
        assert!(
            quads.contains(&level(UP, [6.0, 7.0], 0.4, 0.8)),
            "{quads:?}"
        );
        // Between them, at x = 6: A shows the part of its side above B's surface now, from 0.4
        // to 0.6. A Tick ago A stood below B, and the face is closed at A's surface, 0.2.
        let a_step = across_x(EAST, [6.0, 7.0], [0.4, 0.6], [0.2, 0.2]);
        // B's side shows nothing now: it is closed at B's surface, 0.4. A Tick ago it showed
        // above A's surface, from 0.2 to 0.8.
        let b_step = across_x(WEST, [6.0, 7.0], [0.4, 0.4], [0.2, 0.8]);
        let between: Vec<_> = quads
            .iter()
            .filter(|quad| quad.normal[0] != 0.0 && quad.corners[0].0[0] == 6.0)
            .copied()
            .collect();
        let mut expected = vec![b_step, a_step];
        expected.sort_by(|x, y| x.partial_cmp(y).unwrap());
        assert_eq!(between, expected);
    }

    #[test]
    fn with_no_previous_snapshot_nothing_moves() {
        // A step down between two Cells of Water, Water above one of them, Magma, and Steam.
        let world = world_with_mass(&[
            (CellPos::new(5, 6, 7), "Water", 1_000_000),
            (CellPos::new(6, 6, 7), "Water", 250_000),
            (CellPos::new(5, 7, 7), "Water", 400_000),
            (CellPos::new(5, 5, 7), "Granite", 2_700_000),
            (CellPos::new(9, 6, 7), "Magma", 2_000_000),
            (CellPos::new(12, 6, 7), "Steam", 600),
        ]);

        let fluids = gliding(&world, &world);

        for liquid in [&fluids.liquid, &fluids.magma] {
            assert!(!liquid.is_empty());
            assert_eq!(liquid.previous_y.len(), liquid.positions.len());
            for (position, &previous_y) in liquid.positions.iter().zip(&liquid.previous_y) {
                assert_eq!(previous_y, position[1]);
            }
        }
        // Gas doesn't glide: its mesh carries no heights from a Tick ago.
        assert!(!fluids.gas.is_empty());
        assert!(fluids.gas.previous_y.is_empty());
    }
}
