//! What the meshers' tests share: a small Element table, worlds built Cell by Cell, and a way to
//! read a [`ChunkGeometry`] back as quads.

use std::collections::HashMap;
use std::sync::Arc;

use sim::{CHUNK_SIZE, Cell, CellPos, ChunkPos, Element, ElementTable, Phase};

use super::mesher::{ChunkGeometry, ChunkNeighbourhood};
use crate::world::locate;

/// Vacuum 0, Granite 1, Dirt 2, Water 3, Oxygen 4, Steam 5, Magma 6, Molten Copper 7, Molten
/// Gold 8. The liquids freeze as they do in `assets/elements.ron`; what they freeze into isn't
/// listed.
pub fn elements() -> ElementTable {
    let mut elements = ElementTable::new();
    elements.add(Element::new("Granite").color([0.55, 0.5, 0.5]));
    elements.add(Element::new("Dirt").color([0.45, 0.3, 0.18]));
    elements.add(
        Element::new("Water")
            .phase(Phase::Liquid)
            .color([0.15, 0.35, 0.8])
            .density(1_000.0),
    );
    elements.add(
        Element::new("Oxygen")
            .phase(Phase::Gas)
            .color([0.75, 0.85, 1.0])
            .density(1.43)
            .tint(0.04),
    );
    elements.add(
        Element::new("Steam")
            .phase(Phase::Gas)
            .color([0.95, 0.95, 0.95])
            .density(0.6)
            .tint(0.25),
    );
    elements.add(
        Element::new("Magma")
            .phase(Phase::Liquid)
            .color([1.0, 0.35, 0.05])
            .density(2_600.0)
            .low(1_400.0, "Igneous Rock"),
    );
    elements.add(
        Element::new("Molten Copper")
            .phase(Phase::Liquid)
            .color([1.0, 0.45, 0.2])
            .density(8_000.0)
            .low(1_357.0, "Copper"),
    );
    elements.add(
        Element::new("Molten Gold")
            .phase(Phase::Liquid)
            .color([1.0, 0.75, 0.25])
            .density(17_300.0)
            .low(1_336.0, "Gold"),
    );
    elements
}

pub type World = HashMap<ChunkPos, Arc<[Cell]>>;

/// A world holding nothing but the Cells listed, each of the named Element and 1 kg. Every Chunk
/// with a listed Cell is loaded; all others are missing.
pub fn world(cells: &[(CellPos, &str)]) -> World {
    let cells: Vec<_> = cells
        .iter()
        .map(|&(pos, name)| (pos, name, 1_000))
        .collect();
    world_with_mass(&cells)
}

/// A world holding nothing but the Cells listed, each of the named Element and Mass in grams.
/// Every Chunk with a listed Cell is loaded; all others are missing.
pub fn world_with_mass(cells: &[(CellPos, &str, u32)]) -> World {
    let cells: Vec<_> = cells
        .iter()
        .map(|&(pos, name, mass_grams)| (pos, name, mass_grams, 293.15))
        .collect();
    world_of(&cells)
}

/// A world holding nothing but the Cells listed, each of the named Element, 1 kg and the
/// temperature in kelvin. Every Chunk with a listed Cell is loaded; all others are missing.
pub fn world_with_temperature(cells: &[(CellPos, &str, f32)]) -> World {
    let cells: Vec<_> = cells
        .iter()
        .map(|&(pos, name, temperature_k)| (pos, name, 1_000, temperature_k))
        .collect();
    world_of(&cells)
}

/// A world holding nothing but the Cells listed, as `(position, Element, Mass in grams,
/// temperature in kelvin)`. Every Chunk with a listed Cell is loaded; all others are missing.
fn world_of(cells: &[(CellPos, &str, u32, f32)]) -> World {
    let elements = elements();
    let mut chunks: HashMap<ChunkPos, Vec<Cell>> = HashMap::new();
    for &(pos, name, mass_grams, temperature_k) in cells {
        let (chunk, index) = locate(pos);
        let element = elements.id_of(name).expect("a test Element");
        chunks
            .entry(chunk)
            .or_insert_with(|| vec![Cell::VACUUM; CHUNK_SIZE.pow(3)])[index] = Cell {
            element,
            mass_grams,
            temperature_k,
        };
    }
    chunks
        .into_iter()
        .map(|(pos, cells)| (pos, Arc::from(cells)))
        .collect()
}

/// The Chunk at the origin, with its neighbours as they are in `world`. The origin Chunk is all
/// Vacuum if `world` lacks it.
pub fn origin_neighbourhood(world: &World) -> ChunkNeighbourhood {
    let origin = ChunkPos::new(0, 0, 0);
    ChunkNeighbourhood::gather(origin, |pos| {
        world
            .get(&pos)
            .cloned()
            .or_else(|| (pos == origin).then(|| Arc::from(vec![Cell::VACUUM; CHUNK_SIZE.pow(3)])))
    })
    .expect("the origin Chunk")
}

/// One quad of a [`ChunkGeometry`]: the box its corners span, which is flat along its normal.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub struct Quad {
    pub normal: [f32; 3],
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub color: [f32; 4],
}

/// One quad of a [`ChunkGeometry`] whose corners may differ in colour: the box its corners span,
/// and each corner's position and colour, sorted by position.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub struct ShadedQuad {
    pub normal: [f32; 3],
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub corners: [([f32; 3], [f32; 4]); 4],
}

/// The quads of `geometry`, sorted, each in a single colour. Checks everything
/// [`shaded_quads`] does, and that every quad's four corners share one colour.
pub fn quads_of(geometry: &ChunkGeometry) -> Vec<Quad> {
    let mut quads: Vec<Quad> = shaded_quads(geometry)
        .into_iter()
        .map(|quad| {
            let color = quad.corners[0].1;
            assert!(
                quad.corners.iter().all(|&(_, c)| c == color),
                "{quad:?} is shaded"
            );
            Quad {
                normal: quad.normal,
                min: quad.min,
                max: quad.max,
                color,
            }
        })
        .collect();
    quads.sort_by(|a, b| a.partial_cmp(b).unwrap());
    quads
}

/// One indexed triangle, with its mesh normal and the direction determined by winding.
#[derive(Debug)]
pub struct Triangle {
    pub indices: [usize; 3],
    pub positions: [[f32; 3]; 3],
    pub normal: [f32; 3],
    pub winding: [f32; 3],
}

/// Reads back triangles and checks that their winding is counter-clockwise seen from outside.
/// Faces that have closed into a line have no winding.
pub fn triangles_of(geometry: &ChunkGeometry) -> Vec<Triangle> {
    use bevy::math::Vec3;

    assert_eq!(geometry.indices.len() % 3, 0);
    assert_eq!(geometry.normals.len(), geometry.positions.len());
    assert_eq!(geometry.colors.len(), geometry.positions.len());

    geometry
        .indices
        .chunks_exact(3)
        .map(|triangle| {
            let indices = [0, 1, 2].map(|i| triangle[i] as usize);
            let positions = indices.map(|i| geometry.positions[i]);
            let [a, b, c] = positions.map(Vec3::from_array);
            let winding = (b - a).cross(c - a);
            let normal = geometry.normals[indices[0]];
            assert!(indices.iter().all(|&i| geometry.normals[i] == normal));
            assert!(
                winding == Vec3::ZERO || winding.dot(Vec3::from(normal)) > 0.0,
                "triangle {positions:?} winds wrong: it faces {winding}"
            );
            Triangle {
                indices,
                positions,
                normal,
                winding: winding.normalize_or_zero().to_array(),
            }
        })
        .collect()
}

/// The quads of `geometry`, sorted. Checks, for every quad, that its four corners share one
/// normal, that it is flat along that normal, and that both its triangles wind
/// counter-clockwise seen from where the normal points, as Bevy needs to show them.
pub fn shaded_quads(geometry: &ChunkGeometry) -> Vec<ShadedQuad> {
    let vertices = geometry.positions.len();
    assert_eq!(vertices % 4, 0);
    assert_eq!(geometry.normals.len(), vertices);
    assert_eq!(geometry.colors.len(), vertices);
    assert_eq!(geometry.indices.len(), vertices / 4 * 6);

    let vec = |p: [f32; 3]| bevy::math::Vec3::from_array(p);
    for triangle in geometry.indices.chunks(3) {
        let [a, b, c] = [0, 1, 2].map(|i| triangle[i] as usize);
        assert_eq!(
            [a / 4, b / 4],
            [c / 4, c / 4],
            "a triangle stays within its quad"
        );
        let [pa, pb, pc] = [a, b, c].map(|i| vec(geometry.positions[i]));
        let facing = (pb - pa).cross(pc - pa).normalize();
        // Heights such as 0.3 aren't exact in `f32`, so neither is the direction.
        assert!(
            facing.abs_diff_eq(vec(geometry.normals[a]), 1e-6),
            "triangle {triangle:?} winds wrong: it faces {facing}"
        );
    }

    let mut quads: Vec<ShadedQuad> = (0..vertices / 4)
        .map(|quad| {
            let first = quad * 4;
            let normal = geometry.normals[first];
            assert!(
                geometry.normals[first..first + 4]
                    .iter()
                    .all(|&n| n == normal)
            );
            let mut corners: [([f32; 3], [f32; 4]); 4] = std::array::from_fn(|i| {
                (geometry.positions[first + i], geometry.colors[first + i])
            });
            corners.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let min = [0, 1, 2].map(|axis| {
                corners
                    .iter()
                    .map(|(p, _)| p[axis])
                    .fold(f32::INFINITY, f32::min)
            });
            let max = [0, 1, 2].map(|axis| {
                corners
                    .iter()
                    .map(|(p, _)| p[axis])
                    .fold(f32::NEG_INFINITY, f32::max)
            });
            let flat_axis = normal.iter().position(|&n| n != 0.0).unwrap();
            assert_eq!(
                min[flat_axis], max[flat_axis],
                "quad is flat along its normal"
            );
            ShadedQuad {
                normal,
                min,
                max,
                corners,
            }
        })
        .collect();
    quads.sort_by(|a, b| a.partial_cmp(b).unwrap());
    quads
}

/// One quad of a liquid [`ChunkGeometry`], with how high each corner stood a Tick ago.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub struct GlidingQuad {
    pub normal: [f32; 3],
    /// Each corner's position now, with its `previous_y`, sorted.
    pub corners: [([f32; 3], f32); 4],
}

impl GlidingQuad {
    /// The quad with `normal` whose corners are as listed, in any order.
    pub fn new(normal: [f32; 3], mut corners: [([f32; 3], f32); 4]) -> Self {
        corners.sort_by(|a, b| a.partial_cmp(b).unwrap());
        Self { normal, corners }
    }
}

/// The quads of `geometry`, sorted, each corner paired with its `previous_y`. Unlike
/// [`shaded_quads`], it doesn't check winding: a face closed into a line, now or a Tick ago,
/// has none.
pub fn previous_ys(geometry: &ChunkGeometry) -> Vec<GlidingQuad> {
    let vertices = geometry.positions.len();
    assert_eq!(vertices % 4, 0);
    assert_eq!(geometry.normals.len(), vertices);
    assert_eq!(geometry.previous_y.len(), vertices);
    assert_eq!(geometry.indices.len(), vertices / 4 * 6);
    let mut quads: Vec<GlidingQuad> = (0..vertices / 4)
        .map(|quad| {
            let first = quad * 4;
            let normal = geometry.normals[first];
            assert!(
                geometry.normals[first..first + 4]
                    .iter()
                    .all(|&n| n == normal)
            );
            GlidingQuad::new(
                normal,
                std::array::from_fn(|i| {
                    (
                        geometry.positions[first + i],
                        geometry.previous_y[first + i],
                    )
                }),
            )
        })
        .collect();
    quads.sort_by(|a, b| a.partial_cmp(b).unwrap());
    quads
}

/// The quad with `normal` spanning `min` to `max`, which is flat along the normal, with each
/// corner in the colour `color` gives its position.
pub fn expected_shaded_quad(
    normal: [f32; 3],
    min: [f32; 3],
    max: [f32; 3],
    color: impl Fn([f32; 3]) -> [f32; 4],
) -> ShadedQuad {
    let flat_axis = normal.iter().position(|&n| n != 0.0).unwrap();
    let [a, b] = [(flat_axis + 1) % 3, (flat_axis + 2) % 3];
    let mut corners =
        [(false, false), (true, false), (false, true), (true, true)].map(|(a_max, b_max)| {
            let mut corner = min;
            corner[a] = if a_max { max[a] } else { min[a] };
            corner[b] = if b_max { max[b] } else { min[b] };
            (corner, color(corner))
        });
    corners.sort_by(|a, b| a.partial_cmp(b).unwrap());
    ShadedQuad {
        normal,
        min,
        max,
        corners,
    }
}

/// The quads `expected` lists as `(normal, min, max)`, all in `color`, sorted as [`quads_of`]
/// sorts them.
pub fn expected_quads(color: [f32; 4], expected: &[([f32; 3], [f32; 3], [f32; 3])]) -> Vec<Quad> {
    let mut quads: Vec<Quad> = expected
        .iter()
        .map(|&(normal, min, max)| Quad {
            normal,
            min,
            max,
            color,
        })
        .collect();
    quads.sort_by(|a, b| a.partial_cmp(b).unwrap());
    quads
}

/// One rain streak of a [`ChunkGeometry`], read back from its four vertices.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Streak {
    /// Where its vertical axis stands, as `[x, z]`.
    pub axis: [f32; 2],
    /// The heights it spans, from its bottom to its top.
    pub span: [f32; 2],
    pub width_m: f32,
    pub scroll_phase_m: f32,
    pub band: f32,
    pub color: [f32; 4],
}

/// The rain streaks of `geometry`, in the order they were added. Checks that each quad is a
/// vertical line segment with a vertex on either side at its bottom and at its top, and that the
/// four share everything but their side.
pub fn streaks(geometry: &ChunkGeometry) -> Vec<Streak> {
    let vertices = geometry.positions.len();
    assert_eq!(vertices % 4, 0);
    assert_eq!(geometry.rain.len(), vertices);
    assert_eq!(geometry.colors.len(), vertices);
    assert_eq!(geometry.normals.len(), vertices);
    assert_eq!(geometry.uvs.len(), vertices);
    assert_eq!(geometry.indices.len(), vertices / 4 * 6);
    (0..vertices / 4)
        .map(|quad| {
            let first = quad * 4;
            let [x, _, z] = geometry.positions[first];
            let [_, width_m, scroll_phase_m, band] = geometry.rain[first];
            let color = geometry.colors[first];
            let mut ends = Vec::new();
            for i in first..first + 4 {
                let [px, py, pz] = geometry.positions[i];
                let [side, width, phase, b] = geometry.rain[i];
                assert_eq!([px, pz], [x, z], "a streak's vertices share its axis");
                assert_eq!([width, phase, b], [width_m, scroll_phase_m, band]);
                assert_eq!(geometry.colors[i], color);
                ends.push((py, side));
            }
            ends.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let [(bottom, left), (bottom_too, right), (top, top_left), (top_too, top_right)] =
                ends[..]
            else {
                unreachable!()
            };
            assert_eq!([bottom, top], [bottom_too, top_too], "{ends:?}");
            assert!(bottom < top, "{ends:?}");
            assert_eq!(
                [left, right, top_left, top_right],
                [-1.0, 1.0, -1.0, 1.0],
                "each end has a vertex on either side"
            );
            Streak {
                axis: [x, z],
                span: [bottom, top],
                width_m,
                scroll_phase_m,
                band,
                color,
            }
        })
        .collect()
}
