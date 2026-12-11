//! Turns a Chunk's liquid Cells, and its gas Cells whose Element has a tint, into textured liquid and gas
//! meshes.
//!
//! Each resting liquid Cell has a surface whose centre stands at [`liquid_fill`] and whose
//! corners average the surfaces around them. Sides follow those corners. A face is left out where
//! it meets more of the same liquid at rest or a solid. With slopes off, the surface is a flat
//! quad at the centre height. A tinted gas Cell shows a face wherever it borders a different
//! Element that isn't solid.
//!
//! A liquid Cell that is Falling, by [`sim::is_falling`], is drawn as rain instead ([`push_rain`]),
//! while [`FluidEffects::rain`] is on. Faces don't hide against rain: a resting Cell beside it
//! shows its side, and one above it its bottom. Under rain, a part-full Cell shows its own
//! surface, though the player swims in it to the top of the Cell. A Cell over an unknown Cell, in
//! a Chunk that isn't loaded, counts as resting.
//!
//! Heights differ from Cell to Cell, so the faces aren't greedy-merged: each is one Cell wide.
//!
//! Every liquid vertex also records how high it stood a Tick ago, by the same rules applied to
//! the Chunk's previous snapshot, so the liquid material can glide each surface up or down to
//! where it stands now (ADR 0007). The centre of a Cell that held none of the liquid a Tick ago,
//! or that was Falling then, rises from its floor. A side that shows now or a Tick ago is drawn
//! in both, closed into a line at the upper edge where it doesn't show.

use bevy::math::Vec2;
use sim::{Cell, ElementId, ElementTable, Phase};

use super::FluidEffects;
use super::mesher::{ChunkGeometry, ChunkNeighbourhood, chunk_local};
use super::rain::push_rain;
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

/// How a liquid is drawn, for effects drawn outside its Chunk's meshes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiquidLook {
    /// Linear RGBA.
    pub color: [f32; 4],
    /// Mass of a full Cell: Density × 1 m³.
    pub capacity_grams: f32,
    /// Whether it glows, as Magma does.
    pub glows: bool,
}

/// How each Element is drawn as a fluid, by [`ElementId::index`], and whether Falling liquid is
/// drawn as rain.
#[derive(Clone, Debug)]
pub struct FluidLooks {
    looks: Vec<Look>,
    /// Whether a Cell of each Element is drawn here: a cheap first look at every Cell of a Chunk,
    /// most of which aren't.
    drawn: Vec<bool>,
    /// The table the looks come from, which says which liquid Cells are Falling.
    elements: ElementTable,
    /// [`FluidEffects::rain`].
    rain: bool,
    /// [`FluidEffects::slopes`].
    slopes: bool,
}

impl FluidLooks {
    pub fn new(elements: &ElementTable, effects: FluidEffects) -> Self {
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
        Self {
            looks,
            drawn,
            elements: elements.clone(),
            rain: effects.rain,
            slopes: effects.slopes,
        }
    }

    /// Whether the effects still call for the same geometry.
    pub fn matches_geometry(&self, effects: &FluidEffects) -> bool {
        self.rain == effects.rain && self.slopes == effects.slopes
    }

    /// Whether `cell` is drawn as rain: liquid that is Falling into `below`, while rain is on. An
    /// unknown Cell below counts as not Falling.
    fn is_rain(&self, cell: Cell, below: Option<Cell>) -> bool {
        self.rain && self.is_falling(cell, below)
    }

    /// Whether `cell` is liquid that is Falling into `below`, by [`sim::is_falling`], whether or
    /// not it is drawn as rain. An unknown Cell below counts as not Falling.
    pub fn is_falling(&self, cell: Cell, below: Option<Cell>) -> bool {
        matches!(self.of(cell.element), Look::Liquid { .. })
            && below.is_some_and(|below| {
                // An Element the table doesn't know can't be asked about.
                usize::from(below.element.index()) < self.looks.len()
                    && sim::is_falling(cell, below, &self.elements)
            })
    }

    /// How a liquid Element is drawn; `None` for an Element that isn't liquid.
    pub fn liquid(&self, element: ElementId) -> Option<LiquidLook> {
        match self.of(element) {
            Look::Liquid {
                tile,
                color,
                capacity_grams,
            } => Some(LiquidLook {
                color,
                capacity_grams,
                glows: tile == LiquidTile::Magma,
            }),
            _ => None,
        }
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

/// A Chunk's liquids, tinted gases and rain. They are drawn with different materials.
#[derive(Debug, Default)]
pub struct FluidGeometry {
    pub liquid: ChunkGeometry,
    pub gas: ChunkGeometry,
    pub magma: ChunkGeometry,
    /// Falling Water and every other liquid but Magma.
    pub rain: ChunkGeometry,
    pub magma_rain: ChunkGeometry,
}

/// Meshes the liquid and tinted gas Cells of a Chunk as they are `now`, with the height each
/// liquid vertex had `before`, the same Chunk's snapshot a Tick earlier. A Cell a neighbourhood
/// doesn't hold, in a missing neighbour Chunk, counts as Vacuum, and a Cell above one as
/// resting.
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
                tile,
                color,
                capacity_grams,
            } => {
                let magma = tile == LiquidTile::Magma;
                if looks.is_rain(cell, now.cell(Facing::DOWN.step(around.pos))) {
                    let fraction = (cell.mass_grams as f32 / capacity_grams).clamp(0.0, 1.0);
                    let [r, g, b, _] = color;
                    // A trickle shows faint, and a full pour nearly as solid as the liquid at
                    // rest. Magma glows, so it stays bright.
                    let (layer, alpha) = if magma {
                        (&mut geometry.magma_rain, 0.6 + 0.4 * fraction)
                    } else {
                        (&mut geometry.rain, LIQUID_ALPHA * (0.4 + 0.6 * fraction))
                    };
                    push_rain(layer, around.pos, fraction, [r, g, b, alpha]);
                } else if magma {
                    around.mesh_liquid(color, capacity_grams, &mut geometry.magma);
                } else {
                    around.mesh_liquid(color, capacity_grams, &mut geometry.liquid);
                }
            }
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
    /// Corner offsets in x and z, counter-clockwise seen from above.
    const CORNERS: [[i32; 2]; 4] = [[0, 0], [0, 1], [1, 1], [1, 0]];

    /// The liquid in this resting Cell: its faces, except where it meets the same liquid
    /// at rest or a solid. Which faces show is decided by the Cells now; how high each reached a
    /// Tick ago, by the same rules applied to the Cells then.
    fn mesh_liquid(&self, color: [f32; 4], capacity_grams: f32, geometry: &mut ChunkGeometry) {
        let above = Facing::UP.step(self.pos);
        let covered = self.is_same_at(self.now, above);
        let covered_before = self.is_same_at(self.before, above);
        let height = self.surface(self.now, self.pos, capacity_grams);
        let height_before = self.surface(self.before, self.pos, capacity_grams);
        let corners = self.top_corners(self.now, height, capacity_grams);
        let corners_before = self.top_corners(self.before, height_before, capacity_grams);
        // The whole box, from the Cell's floor to its surface.
        let (whole, whole_before) = ([0.0, height], [0.0, height_before]);
        // A full Cell's top lies flush against a solid above it.
        if !covered
            && !(self.is_solid(self.next(Facing::UP)) && height == 1.0 && corners == [1.0; 4])
        {
            if self.looks.slopes {
                self.push_top(
                    geometry,
                    [height, height_before],
                    [corners, corners_before],
                    color,
                );
            } else {
                self.push_face(geometry, Facing::UP, whole, whole_before, color);
            }
        }
        if !self.is_same_at(self.now, Facing::DOWN.step(self.pos))
            && !self.is_solid(self.next(Facing::DOWN))
        {
            self.push_face(geometry, Facing::DOWN, whole, whole_before, color);
        }
        for facing in Facing::AROUND {
            if self.is_solid(self.next(facing)) {
                continue;
            }
            let beside = facing.step(self.pos);
            if self.looks.slopes {
                let edge = facing.edge();
                let side = |cells, corners: [f32; 4], covered| {
                    let shared = edge.map(|i| corners[i]);
                    let upper = if covered { [1.0; 2] } else { shared };
                    let lower = if !self.is_same_at(cells, beside) {
                        [0.0; 2]
                    } else if self.is_same_at(cells, Facing::UP.step(beside)) {
                        [1.0; 2]
                    } else {
                        shared
                    };
                    // An edge that doesn't show closes against the upper corners.
                    let lower = [0, 1].map(|i| lower[i].min(upper[i]));
                    [lower, upper]
                };
                let now = side(self.now, corners, covered);
                let before = side(self.before, corners_before, covered_before);
                if now[0] != now[1] || before[0] != before[1] {
                    self.push_quad(geometry, facing, now, before, color);
                }
                continue;
            }
            if !self.is_same_at(self.now, beside) {
                self.push_face(geometry, facing, whole, whole_before, color);
                continue;
            }
            // Only the part of the side above the neighbour's surface shows. Where it doesn't
            // show, now or a Tick ago, both its edges sit at this Cell's surface: as the two
            // surfaces glide past each other, the face opens from a line or closes into one, and
            // no gap shows between them.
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

    fn top_corners(
        &self,
        cells: &ChunkNeighbourhood,
        height: f32,
        capacity_grams: f32,
    ) -> [f32; 4] {
        if !self.looks.slopes {
            return [height; 4];
        }
        Self::CORNERS.map(|[x, z]| self.corner_height(cells, x, z, capacity_grams))
    }

    /// The mean surface of the Cells meeting at the corner, leaving out solids. Visit the
    /// Cells in the same order from either side of an edge so its heights agree exactly.
    fn corner_height(
        &self,
        cells: &ChunkNeighbourhood,
        x: i32,
        z: i32,
        capacity_grams: f32,
    ) -> f32 {
        let [x, y, z] = [self.pos[0] + x, self.pos[1], self.pos[2] + z];
        let mut sum = 0.0;
        let mut count = 0;
        for cx in [x - 1, x] {
            for cz in [z - 1, z] {
                let pos = [cx, y, cz];
                if !self.is_solid(cells.cell(pos)) {
                    sum += f64::from(self.surface(cells, pos, capacity_grams));
                    count += 1;
                }
            }
        }
        // All four Cells can be solid in the previous snapshot, where the surface was at 0.
        (sum / f64::from(count.max(1))) as f32
    }

    fn push_top(
        &self,
        geometry: &mut ChunkGeometry,
        [height, height_before]: [f32; 2],
        [corners, corners_before]: [[f32; 4]; 2],
        color: [f32; 4],
    ) {
        let Look::Liquid { tile, .. } = self.look else {
            unreachable!("only liquid has a sloped top");
        };
        let [x, y, z] = self.pos.map(|c| c as f32);
        let [nw, sw, se, ne] = corners;
        let gradient = Vec2::new(((ne + se) - (nw + sw)) * 0.5, ((sw + se) - (nw + ne)) * 0.5);
        let drift = (-2.0 * gradient).clamp_length_max(0.6).to_array();
        let first = u32::try_from(geometry.positions.len()).expect("fewer than 2³² vertices");
        let offsets = Self::CORNERS.map(|offset| offset.map(|c| c as f32));
        for (([dx, dz], top), before) in offsets
            .into_iter()
            .chain([[0.5; 2]])
            .zip(corners.into_iter().chain([height]))
            .zip(corners_before.into_iter().chain([height_before]))
        {
            geometry.positions.push([x + dx, y + top, z + dz]);
            geometry.previous_y.push(y + before);
            geometry.uvs.push(tile.uv(x + dx, dz));
            geometry.drift.push(drift);
            // The fragment shader reads the face normal from the gliding world positions.
            geometry.normals.push([0.0, 1.0, 0.0]);
            geometry.colors.push(color);
        }
        geometry
            .indices
            .extend([4, 0, 1, 4, 1, 2, 4, 2, 3, 4, 3, 0].map(|index| first + index));
    }

    /// A face on each side of this Cell that borders a different Element that isn't solid.
    fn mesh_gas(&self, color: [f32; 4], geometry: &mut ChunkGeometry) {
        for facing in Facing::ALL {
            if !self.is_same_at(self.now, facing.step(self.pos)) && !self.is_solid(self.next(facing))
            {
                self.push_face(geometry, facing, [0.0, 1.0], [0.0, 1.0], color);
            }
        }
    }

    /// How high the liquid at `pos`, this Cell or a neighbour, is drawn within its Cell in
    /// `cells`, from 0 to 1: 0, the Cell's floor, where `cells` holds none of this Cell's liquid
    /// at rest there. Only the same liquid at rest above fills it to the top.
    fn surface(&self, cells: &ChunkNeighbourhood, pos: [i32; 3], capacity_grams: f32) -> f32 {
        match self.same_at(cells, pos) {
            Some(cell) => {
                let same_above = self.is_same_at(cells, Facing::UP.step(pos));
                liquid_fill(cell.mass_grams, capacity_grams, same_above)
            }
            None => 0.0,
        }
    }

    /// The neighbouring Cell `facing` points to now, if it is known.
    fn next(&self, facing: Facing) -> Option<Cell> {
        self.now.cell(facing.step(self.pos))
    }

    /// The Cell at `pos` in `cells`, if it holds this Cell's Element and isn't rain, which faces
    /// don't hide against. An unknown Cell counts as Vacuum.
    fn same_at(&self, cells: &ChunkNeighbourhood, pos: [i32; 3]) -> Option<Cell> {
        cells.cell(pos).filter(|&other| {
            other.element == self.cell.element
                && !self
                    .looks
                    .is_rain(other, cells.cell(Facing::DOWN.step(pos)))
        })
    }

    fn is_same_at(&self, cells: &ChunkNeighbourhood, pos: [i32; 3]) -> bool {
        self.same_at(cells, pos).is_some()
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
        self.push_quad(
            geometry,
            facing,
            [[low; 2], [high; 2]],
            [[low_before; 2], [high_before; 2]],
            color,
        );
    }

    /// Each pair is an edge, ordered along the horizontal axis of the face.
    fn push_quad(
        &self,
        geometry: &mut ChunkGeometry,
        facing: Facing,
        heights: [[f32; 2]; 2],
        heights_before: [[f32; 2]; 2],
        color: [f32; 4],
    ) {
        let [x, y, z] = self.pos.map(|c| c as f32);
        // The face lies across `axis`; `u` and `v` follow it in turn, so u × v points along
        // +axis, and corners ordered (0, 0), (1, 0), (1, 1), (0, 1) in (u, v) wind
        // counter-clockwise seen from +axis. The other way round suits a face towards −axis.
        let Facing { axis, positive } = facing;
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        let corners = if positive {
            [(false, false), (true, false), (true, true), (false, true)]
        } else {
            [(false, false), (false, true), (true, true), (true, false)]
        };
        let first = u32::try_from(geometry.positions.len()).expect("fewer than 2³² vertices");
        let mut normal = [0.0; 3];
        normal[axis] = if positive { 1.0 } else { -1.0 };
        for (along_u, along_v) in corners {
            let mut offset = [0; 3];
            offset[axis] = usize::from(positive);
            offset[u] = usize::from(along_u);
            offset[v] = usize::from(along_v);
            let end = offset[if axis == 0 { 2 } else { 0 }];
            let position = [
                x + offset[0] as f32,
                y + heights[offset[1]][end],
                z + offset[2] as f32,
            ];
            if let Look::Liquid { tile, .. } = self.look {
                geometry.previous_y.push(y + heights_before[offset[1]][end]);
                let [px, py, pz] = position;
                // One repeat per Cell. Vertical faces sample only their visible height.
                let (u, v) = match axis {
                    0 => (pz, py - y),
                    1 => (px, pz - z),
                    _ => (px, py - y),
                };
                geometry.uvs.push(tile.uv(u, v));
                geometry.drift.push([0.0; 2]);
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

    /// The indices in `Around::CORNERS` for the endpoints of this side's upper edge.
    fn edge(self) -> [usize; 2] {
        match (self.axis, self.positive) {
            (0, false) => [0, 1],
            (0, true) => [3, 2],
            (2, false) => [0, 3],
            (2, true) => [1, 2],
            _ => unreachable!("only sides have an upper edge"),
        }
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
        GlidingQuad, Quad, Streak, World, elements, expected_quads, origin_neighbourhood,
        previous_ys, quads_of, streaks, triangles_of, world, world_with_mass,
    };

    /// Falling liquid drawn as boxes, as before step 47: the box tests below use it, and their
    /// geometry is unchanged.
    const BOXES: FluidEffects = FluidEffects {
        glide: true,
        rain: false,
        slopes: false,
        swirls: true,
    };
    /// Falling liquid drawn as rain, with the pre-slope geometry.
    const RAIN: FluidEffects = FluidEffects {
        glide: true,
        rain: true,
        slopes: false,
        swirls: true,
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

    /// The origin Chunk's fluids in `world`, as they stood a Tick ago too, with Falling liquid
    /// drawn as boxes.
    fn geometry(world: &World) -> FluidGeometry {
        gliding(world, world)
    }

    /// The origin Chunk's fluids as they stand in `now`, having stood as in `before` a Tick ago,
    /// with Falling liquid drawn as boxes.
    fn gliding(now: &World, before: &World) -> FluidGeometry {
        meshed(now, before, BOXES)
    }

    /// The origin Chunk's fluids in `world`, as they stood a Tick ago too, with Falling liquid
    /// drawn as rain.
    fn raining(world: &World) -> FluidGeometry {
        meshed(world, world, RAIN)
    }

    fn meshed(now: &World, before: &World, effects: FluidEffects) -> FluidGeometry {
        mesh_fluids(
            &origin_neighbourhood(now),
            &origin_neighbourhood(before),
            &FluidLooks::new(&elements(), effects),
        )
    }

    #[test]
    fn a_lone_half_full_cell_is_a_mound() {
        let world = world_with_mass(&[
            (CellPos::new(0, 0, 0), "Granite", 1_000),
            (CellPos::new(0, 1, 0), "Water", 500_000),
        ]);
        let liquid = meshed(&world, &world, FluidEffects::default()).liquid;
        let tops: Vec<_> = triangles_of(&liquid)
            .into_iter()
            .filter(|triangle| triangle.normal[1] > 0.0)
            .collect();
        assert_eq!(tops.len(), 4);
        for top in tops {
            assert!(top.winding[1] > 0.0 && top.winding[1] < 1.0);
            assert!(top.positions.contains(&[0.5, 1.5, 0.5]), "{top:?}");
            for (index, [x, y, z]) in top.indices.into_iter().zip(top.positions) {
                // 0.5 at the centre, (0.5 + 0 + 0 + 0) / 4 at a corner.
                assert_eq!(y, if [x, z] == [0.5; 2] { 1.5 } else { 1.125 });
                assert_eq!(liquid.previous_y[index], y);
            }
        }
    }

    #[test]
    fn neighbouring_surfaces_meet_at_shared_corners() {
        let world = world_with_mass(&[
            (CellPos::new(0, 0, 0), "Granite", 1_000),
            (CellPos::new(1, 0, 0), "Granite", 1_000),
            (CellPos::new(0, 1, 0), "Water", 800_000),
            (CellPos::new(1, 1, 0), "Water", 400_000),
        ]);
        let liquid = meshed(&world, &world, FluidEffects::default()).liquid;
        let mut tops_at_edge = 0;
        for triangle in triangles_of(&liquid) {
            assert!(
                !triangle.positions.iter().all(|p| p[0] == 1.0),
                "unexpected side between the two Cells: {triangle:?}"
            );
            if triangle.normal[1] > 0.0 {
                for [x, y, _] in triangle.positions {
                    if x == 1.0 {
                        // (0.8 + 0.4 + 0 + 0) / 4 above the floor at y = 1.
                        assert_near(y, 1.3);
                        tops_at_edge += 1;
                    }
                }
            }
        }
        assert_eq!(tops_at_edge, 8);
    }

    #[test]
    fn a_side_follows_its_sloped_top_edge() {
        let world = world_with_mass(&[
            (CellPos::new(0, 0, 0), "Granite", 1_000),
            (CellPos::new(0, 1, 0), "Water", 500_000),
        ]);
        let liquid = meshed(&world, &world, FluidEffects::default()).liquid;
        let mut east: Vec<_> = triangles_of(&liquid)
            .into_iter()
            .filter(|triangle| triangle.normal == EAST)
            .flat_map(|triangle| triangle.positions)
            .collect();
        east.sort_by(|a, b| a.partial_cmp(b).unwrap());
        east.dedup();
        // The floor is y = 1, and both upper corners are 0.5 / 4 above it.
        assert_eq!(
            east,
            [
                [1.0, 1.0, 0.0],
                [1.0, 1.0, 1.0],
                [1.0, 1.125, 0.0],
                [1.0, 1.125, 1.0]
            ]
        );
    }

    #[test]
    fn a_side_glides_closed_when_the_two_tops_join() {
        let mut cells = vec![
            (CellPos::new(0, 0, 0), "Granite", 1_000),
            (CellPos::new(1, 0, 0), "Granite", 1_000),
            (CellPos::new(0, 1, 0), "Water", 1_000_000),
            (CellPos::new(1, 1, 0), "Water", 400_000),
        ];
        let now = world_with_mass(&cells);
        cells.push((CellPos::new(0, 2, 0), "Water", 500_000));
        let before = world_with_mass(&cells);
        let liquid = meshed(&now, &before, FluidEffects::default()).liquid;
        let side: Vec<_> = triangles_of(&liquid)
            .into_iter()
            .filter(|triangle| triangle.normal == EAST && triangle.positions[0][0] == 1.0)
            .collect();
        assert_eq!(side.len(), 2);
        for triangle in &side {
            assert_eq!(triangle.winding, [0.0; 3]);
            for [_, y, _] in triangle.positions {
                // The joined edge stands at (1 + 0.4 + 0 + 0) / 4 above the floor.
                assert_near(y, 1.35);
            }
        }
        let mut old_edge: Vec<_> = side
            .iter()
            .flat_map(|triangle| triangle.indices.map(|i| liquid.previous_y[i]))
            .collect();
        old_edge.sort_by(f32::total_cmp);
        old_edge.dedup();
        // Before, the lower edge stood at the same mean and the upper edge under the next Cell.
        assert_eq!(old_edge.len(), 2);
        assert_near(old_edge[0], 1.35);
        assert_eq!(old_edge[1], 2.0);
    }

    #[test]
    fn a_corner_beside_rain_counts_it_as_empty() {
        let world = world_with_mass(&[
            (CellPos::new(0, 0, 0), "Granite", 1_000),
            (CellPos::new(0, 1, 0), "Water", 500_000),
            (CellPos::new(1, 1, 0), "Water", 1_000_000),
        ]);
        let fluids = meshed(&world, &world, FluidEffects::default());
        assert_eq!(streaks(&fluids.rain).len(), 2);
        let tops = top_vertices(&fluids.liquid);
        // The Falling Cell adds 0, so both +x corners are 0.5 / 4 above y = 1.
        assert_eq!(tops.len(), 5);
        assert!(
            tops.iter()
                .any(|&i| fluids.liquid.positions[i] == [1.0, 1.125, 0.0])
        );
        assert!(
            tops.iter()
                .any(|&i| fluids.liquid.positions[i] == [1.0, 1.125, 1.0])
        );
    }

    #[test]
    fn corners_glide_from_heights_worked_out_a_tick_ago() {
        let cells = |mass| {
            world_with_mass(&[
                (CellPos::new(0, 0, 0), "Granite", 1_000),
                (CellPos::new(0, 1, 0), "Water", mass),
            ])
        };
        let liquid = meshed(&cells(500_000), &cells(250_000), FluidEffects::default()).liquid;
        let tops = top_vertices(&liquid);
        assert_eq!(tops.len(), 5);
        for i in tops {
            let [x, y, z] = liquid.positions[i];
            // The centre rose from 0.25 to 0.5 above y = 1, and the corners from 0.25 / 4 to 0.5 / 4.
            let (now, before) = if [x, z] == [0.5; 2] {
                (1.5, 1.25)
            } else {
                (1.125, 1.0625)
            };
            assert_eq!((y, liquid.previous_y[i]), (now, before));
        }
    }

    fn top_vertices(geometry: &ChunkGeometry) -> Vec<usize> {
        let mut tops: Vec<_> = triangles_of(geometry)
            .into_iter()
            .filter(|triangle| triangle.normal == UP)
            .flat_map(|triangle| triangle.indices)
            .collect();
        tops.sort_unstable();
        tops.dedup();
        tops
    }

    fn level_pool() -> ChunkGeometry {
        let mut cells = Vec::new();
        for x in 0..5 {
            for z in 0..5 {
                cells.push((CellPos::new(x, 0, z), "Granite", 1_000));
                cells.push(if x == 0 || x == 4 || z == 0 || z == 4 {
                    (CellPos::new(x, 1, z), "Granite", 1_000)
                } else {
                    (CellPos::new(x, 1, z), "Water", 600_000)
                });
            }
        }
        let world = world_with_mass(&cells);
        meshed(&world, &world, FluidEffects::default()).liquid
    }

    #[test]
    fn a_level_pool_is_flat_against_walls_and_inside() {
        let liquid = level_pool();
        let tops = top_vertices(&liquid);
        assert_eq!(tops.len(), 9 * 5);
        for i in tops {
            // Granite contributes neither height nor a share of the mean.
            assert_near(liquid.positions[i][1], 1.6);
        }
    }

    #[test]
    fn drift_points_downhill_and_is_zero_on_a_level_pool() {
        let mut cells = Vec::new();
        for x in 0..5 {
            for z in 0..3 {
                cells.push((CellPos::new(x, 0, z), "Granite", 1_000));
                cells.push(if x == 0 || x == 4 || z != 1 {
                    (CellPos::new(x, 1, z), "Granite", 1_000)
                } else {
                    let mass = [900_000, 600_000, 300_000][x as usize - 1];
                    (CellPos::new(x, 1, z), "Water", mass)
                });
            }
        }
        let world = world_with_mass(&cells);
        let liquid = meshed(&world, &world, FluidEffects::default()).liquid;
        let mid: Vec<_> = triangles_of(&liquid)
            .into_iter()
            .filter(|triangle| {
                triangle.normal == UP && triangle.positions.contains(&[2.5, 1.6, 1.5])
            })
            .collect();
        assert_eq!(mid.len(), 4);
        assert_eq!(liquid.drift.len(), liquid.positions.len());
        for triangle in mid {
            for i in triangle.indices {
                let [x, y, _] = liquid.positions[i];
                // The corner means are (0.9 + 0.6) / 2 and (0.6 + 0.3) / 2.
                assert_near(
                    y,
                    if x == 2.0 {
                        1.75
                    } else if x == 3.0 {
                        1.45
                    } else {
                        1.6
                    },
                );
                // Downhill in +x: -2 × (0.45 - 0.75) = 0.6 m/s.
                assert_near(liquid.drift[i][0], 0.6);
                assert_eq!(liquid.drift[i][1], 0.0);
            }
        }
        let flat = level_pool();
        assert_eq!(flat.drift, vec![[0.0; 2]; flat.positions.len()]);
    }

    #[test]
    fn with_slopes_off_tops_are_flat_quads() {
        let world = world_with_mass(&[
            (CellPos::new(0, 0, 0), "Granite", 1_000),
            (CellPos::new(0, 1, 0), "Water", 500_000),
        ]);
        let liquid = raining(&world).liquid;
        let tops: Vec<_> = quads_of(&liquid)
            .into_iter()
            .filter(|quad| quad.normal == UP)
            .collect();
        assert_eq!(tops, expected_quads(WATER, &[top([0.0, 1.0, 0.0], 0.5)]));
        assert_eq!(liquid.drift, vec![[0.0; 2]; liquid.positions.len()]);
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
            let liquid = mesh_fluids(&chunk, &chunk, &FluidLooks::new(&elements(), BOXES)).liquid;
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
            let fluids = mesh_fluids(&chunk, &chunk, &FluidLooks::new(&table, RAIN));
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

    // Rain (step 47).

    /// Asserts that `actual` and `expected` differ by less than `f32` rounding.
    fn assert_near(actual: f32, expected: f32) {
        assert!((actual - expected).abs() < 1e-6, "{actual} ≠ {expected}");
    }

    #[test]
    fn a_falling_cell_draws_two_streaks_and_no_box() {
        // Water over Vacuum, in the loaded origin Chunk.
        let world = world_with_mass(&[(CellPos::new(4, 5, 4), "Water", 500_000)]);

        let fluids = raining(&world);

        assert!(fluids.liquid.is_empty());
        let streaks = streaks(&fluids.rain);
        assert_eq!(streaks.len(), 2, "{streaks:?}");
        for streak in &streaks {
            assert_eq!(streak.span, [5.0, 6.0]);
            let [x, z] = streak.axis;
            assert!((4.0..5.0).contains(&x) && (4.0..5.0).contains(&z), "{streak:?}");
        }
        // `streaks` checks that each has a vertex on either side, −1 and +1, at both ends.
        let sides: Vec<f32> = fluids.rain.rain.iter().map(|rain| rain[0]).collect();
        assert_eq!(sides.iter().filter(|&&side| side == -1.0).count(), 4);
        assert_eq!(sides.iter().filter(|&&side| side == 1.0).count(), 4);
        assert!(fluids.magma_rain.is_empty());
    }

    #[test]
    fn rain_density_band_and_opacity_follow_mass() {
        // Four columns of Water over Vacuum, from a trickle to a full pour: Mass / Capacity of
        // 0.1, 0.3, 0.6 and 1.0 of 1,000,000 g.
        let pours = [(2, 100_000), (4, 300_000), (6, 600_000), (8, 1_000_000)];
        let cells: Vec<_> = pours
            .iter()
            .map(|&(x, grams)| (CellPos::new(x, 5, 4), "Water", grams))
            .collect();

        let streaks = streaks(&raining(&world_with_mass(&cells)).rain);

        let of_column = |x: i32| -> Vec<Streak> {
            let x = x as f32;
            streaks
                .iter()
                .filter(|streak| (x..x + 1.0).contains(&streak.axis[0]))
                .copied()
                .collect()
        };
        // min(3, ⌊fraction × 4⌋): ⌊0.4⌋, ⌊1.2⌋, ⌊2.4⌋, and 4 kept to 3.
        // Alpha: 0.6 × (0.4 + 0.6 × fraction).
        for ((x, _), (band, alpha)) in pours.into_iter().zip([
            (0.0, 0.6 * (0.4 + 0.06)),
            (1.0, 0.6 * (0.4 + 0.18)),
            (2.0, 0.6 * (0.4 + 0.36)),
            (3.0, 0.6),
        ]) {
            let column = of_column(x);
            assert_eq!(column.len(), 2, "{streaks:?}");
            for streak in column {
                assert_eq!(streak.band, band, "{streak:?}");
                assert_near(streak.color[3], alpha);
                assert_eq!(streak.color[..3], WATER[..3]);
            }
        }
        // The worked example: 0.6 × (0.4 + 0.06) = 0.276.
        assert_near(of_column(2)[0].color[3], 0.276);
    }

    #[test]
    fn a_resting_cell_beside_rain_shows_its_side() {
        // Half-full Water resting on Granite, beside Water holding 200 kg that is Falling into
        // Vacuum on its +x side.
        let world = world_with_mass(&[
            (CellPos::new(5, 6, 7), "Water", 500_000),
            (CellPos::new(5, 5, 7), "Granite", 2_700_000),
            (CellPos::new(6, 6, 7), "Water", 200_000),
        ]);
        let cell = [5.0, 6.0, 7.0];

        // Its side toward the rain shows whole, from 0 to its surface at 0.5, like its other
        // three.
        let mut expected = vec![top(cell, 0.5)];
        expected.extend(sides(cell, 0.0, 0.5));
        assert_eq!(
            quads_of(&raining(&world).liquid),
            expected_quads(WATER, &expected)
        );

        // Drawn as a box, the Falling Cell hides that side up to its own surface at 0.2.
        let [_, west, south, north] = sides(cell, 0.0, 0.5);
        let [east_step, ..] = sides(cell, 0.2, 0.5);
        let resting: Vec<Quad> = quads_of(&geometry(&world).liquid)
            .into_iter()
            .filter(|quad| quad.min[0] >= 5.0 && quad.max[0] <= 6.0)
            .collect();
        assert_eq!(
            resting,
            expected_quads(WATER, &[top(cell, 0.5), east_step, west, south, north])
        );
    }

    #[test]
    fn a_part_full_cell_under_rain_shows_its_own_surface() {
        // 300 kg of Water on Granite, with 400 kg more Falling into it from above.
        let world = world_with_mass(&[
            (CellPos::new(5, 6, 7), "Water", 300_000),
            (CellPos::new(5, 5, 7), "Granite", 2_700_000),
            (CellPos::new(5, 7, 7), "Water", 400_000),
        ]);

        let fluids = raining(&world);

        // Its top sits at 300,000 / 1,000,000 = 0.3 up the Cell, not at the top.
        let cell = [5.0, 6.0, 7.0];
        let mut expected = vec![top(cell, 0.3)];
        expected.extend(sides(cell, 0.0, 0.3));
        assert_eq!(quads_of(&fluids.liquid), expected_quads(WATER, &expected));
        assert_eq!(streaks(&fluids.rain).len(), 2);
        // The player still swims in it to the top, under the same liquid.
        assert_eq!(liquid_fill(300_000, 1_000_000.0, true), 1.0);
    }

    #[test]
    fn an_unknown_cell_below_is_not_falling() {
        // Water on the origin Chunk's floor, over a Chunk that isn't loaded, and Water a Cell
        // higher, over Vacuum in the origin Chunk.
        let world = world_with_mass(&[
            (CellPos::new(5, 0, 7), "Water", 500_000),
            (CellPos::new(9, 1, 7), "Water", 500_000),
        ]);

        let fluids = raining(&world);

        // The first is a box, with an underside, as a Cell over Vacuum shows. Only the second
        // rains.
        let cell = [5.0, 0.0, 7.0];
        let mut expected = vec![top(cell, 0.5), (DOWN, [5.0, 0.0, 7.0], [6.0, 0.0, 8.0])];
        expected.extend(sides(cell, 0.0, 0.5));
        assert_eq!(quads_of(&fluids.liquid), expected_quads(WATER, &expected));
        let streaks = streaks(&fluids.rain);
        assert_eq!(streaks.len(), 2);
        assert!(streaks.iter().all(|streak| streak.span == [1.0, 2.0]));
    }

    #[test]
    fn rain_into_the_chunk_below_is_known_from_its_cells() {
        // Full Water on the origin Chunk's floor over Water Falling in the Chunk below, at
        // y = −1, which is over Vacuum at y = −2.
        let world = world_with_mass(&[
            (CellPos::new(5, 0, 7), "Water", 1_000_000),
            (CellPos::new(5, -1, 7), "Water", 1_000_000),
        ]);

        // The Cell on the floor rests on full Water, but that Water is rain, so it shows its
        // underside.
        let cell = [5.0, 0.0, 7.0];
        let mut expected = vec![top(cell, 1.0), (DOWN, [5.0, 0.0, 7.0], [6.0, 0.0, 8.0])];
        expected.extend(sides(cell, 0.0, 1.0));
        assert_eq!(
            quads_of(&raining(&world).liquid),
            expected_quads(WATER, &expected)
        );
    }

    #[test]
    fn magma_rain_goes_to_its_own_layer() {
        // 1,300 kg of Magma over Vacuum: half its 2,600 kg Capacity.
        let world = world_with_mass(&[(CellPos::new(5, 6, 7), "Magma", 1_300_000)]);

        let fluids = raining(&world);

        assert!(fluids.magma.is_empty());
        assert!(fluids.rain.is_empty());
        assert!(fluids.liquid.is_empty());
        let streaks = streaks(&fluids.magma_rain);
        assert_eq!(streaks.len(), 2);
        for streak in streaks {
            // ⌊0.5 × 4⌋ = 2. Alpha 0.6 + 0.4 × 0.5 = 0.8.
            assert_eq!(streak.band, 2.0);
            assert_eq!(streak.color, [1.0, 0.35, 0.05, 0.8]);
        }
        // Rain is no surface to light from.
        assert!(super::super::magma_lights(&fluids.magma).is_empty());
    }

    #[test]
    fn with_rain_off_falling_cells_are_boxes_again() {
        // Full Water Falling into Vacuum, into Oxygen, and into a part-full Cell of Water on
        // Granite. The box tests above all draw with rain off.
        let world = world_with_mass(&[
            (CellPos::new(2, 6, 7), "Water", 1_000_000),
            (CellPos::new(5, 6, 7), "Water", 1_000_000),
            (CellPos::new(5, 5, 7), "Oxygen", 1_430),
            (CellPos::new(9, 6, 7), "Water", 1_000_000),
            (CellPos::new(9, 5, 7), "Water", 500_000),
            (CellPos::new(9, 4, 7), "Granite", 2_700_000),
        ]);

        let boxes = geometry(&world);
        let rain = raining(&world);

        assert!(boxes.rain.is_empty() && boxes.magma_rain.is_empty());
        assert_eq!(streaks(&rain.rain).len(), 6);
        // Each Falling Cell is a whole box with rain off. Over its own liquid, the upper Cell
        // hides its underside, and the lower one is drawn to the top under it.
        let (vacuum, oxygen, upper, lower) = (
            [2.0, 6.0, 7.0],
            [5.0, 6.0, 7.0],
            [9.0, 6.0, 7.0],
            [9.0, 5.0, 7.0],
        );
        let mut expected = vec![
            top(vacuum, 1.0),
            (DOWN, vacuum, [3.0, 6.0, 8.0]),
            top(oxygen, 1.0),
            (DOWN, oxygen, [6.0, 6.0, 8.0]),
            top(upper, 1.0),
        ];
        for (cell, height) in [(vacuum, 1.0), (oxygen, 1.0), (upper, 1.0), (lower, 1.0)] {
            expected.extend(sides(cell, 0.0, height));
        }
        assert_eq!(quads_of(&boxes.liquid), expected_quads(WATER, &expected));
        // With rain on, only the lower Cell is a box, showing its own surface at 0.5.
        let mut expected = vec![top(lower, 0.5)];
        expected.extend(sides(lower, 0.0, 0.5));
        assert_eq!(quads_of(&rain.liquid), expected_quads(WATER, &expected));
    }

    #[test]
    fn a_cell_that_was_falling_a_tick_ago_rises_from_its_floor() {
        // A Tick ago, 500 kg of Water was Falling into 500 kg more below it. Now the lower Cell is
        // full, and the 200 kg left above rest on it. Both stand on Granite.
        let (upper, lower) = (CellPos::new(5, 6, 7), CellPos::new(5, 5, 7));
        let floor = (CellPos::new(5, 4, 7), "Granite", 2_700_000);
        let now = world_with_mass(&[
            (upper, "Water", 200_000),
            (lower, "Water", 1_000_000),
            floor,
        ]);
        let before = world_with_mass(&[
            (upper, "Water", 500_000),
            (lower, "Water", 500_000),
            floor,
        ]);

        let quads = previous_ys(&meshed(&now, &before, RAIN).liquid);

        // The upper Cell's surface rises from its floor to 0.2. Under rain, the lower Cell's
        // stood at its own 0.5; now it is full under resting Water, so its sides glide up to 1.
        let surface = GlidingQuad::new(
            UP,
            [
                ([5.0, 6.2, 7.0], 6.0),
                ([6.0, 6.2, 7.0], 6.0),
                ([5.0, 6.2, 8.0], 6.0),
                ([6.0, 6.2, 8.0], 6.0),
            ],
        );
        assert!(quads.contains(&surface), "{quads:?}");
        let lower_east = across_x(EAST, [6.0, 7.0], [5.0, 6.0], [5.0, 5.5]);
        assert!(quads.contains(&lower_east), "{quads:?}");
    }
}
