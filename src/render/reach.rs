//! Which Chunks' meshes a change to one Chunk's Cells reaches, so only those are remeshed, and
//! those reached by a solid Cell changing at once.
//!
//! A Chunk's meshes are drawn from its solid Elements, its liquid Elements and their Mass, and
//! nothing else: gas and Vacuum both look clear, and no mesh shows a temperature. The meshers read
//! each Cell's neighbours, at most one Cell away, so a Cell on a Chunk's border is read by the
//! Chunks across that border too.

use sim::{CHUNK_SIZE, Cell, ChunkPos, Phase};

use super::mesher::chunk_local;

/// A set of the 27 Chunks around one Chunk, itself included, by their offsets from it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Around(u32);

impl Around {
    /// The Chunk alone.
    pub const OWN: Around = Around(1 << 13);

    /// The Chunk and every neighbour.
    pub const ALL: Around = Around((1 << 27) - 1);

    /// Each Chunk in the set, around the one at `pos`.
    pub fn chunks(self, pos: ChunkPos) -> impl Iterator<Item = ChunkPos> {
        (0..27)
            .filter(move |bit| self.0 >> bit & 1 == 1)
            .map(move |bit| {
                let (dx, dy, dz) = (bit / 9 - 1, bit / 3 % 3 - 1, bit % 3 - 1);
                ChunkPos::new(pos.x + dx, pos.y + dy, pos.z + dz)
            })
    }

    /// Whether the set holds the Chunk at `offset`.
    #[cfg(test)]
    pub fn contains(self, (dx, dy, dz): (i32, i32, i32)) -> bool {
        self.0 >> ((dx + 1) * 9 + (dy + 1) * 3 + (dz + 1)) & 1 == 1
    }

    /// The Chunks that read the Cell at `[x, y, z]` within the Chunk: the Chunk itself, and each
    /// across a border the Cell lies on.
    fn reading([x, y, z]: [usize; 3]) -> Around {
        // Along one axis, which of the offsets −1, 0 and +1 read the Cell, as bits 0, 1 and 2.
        let along = |c: usize| {
            let below = if c == 0 { 0b001 } else { 0 };
            let above = if c == CHUNK_SIZE - 1 { 0b100 } else { 0 };
            below | 0b010 | above
        };
        let (xs, ys, zs) = (along(x), along(y), along(z));
        if (xs, ys, zs) == (0b010, 0b010, 0b010) {
            return Self::OWN;
        }
        let mut set = 0;
        for i in 0..3 {
            for j in 0..3 {
                for k in 0..3 {
                    if xs >> i & ys >> j & zs >> k & 1 == 1 {
                        set |= 1 << (i * 9 + j * 3 + k);
                    }
                }
            }
        }
        Around(set)
    }

    #[cfg(test)]
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
}

/// The Chunks whose meshes a change to one Chunk reaches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Reach {
    /// Every Chunk that draws a Cell that changed, or reads one to draw its own.
    pub drawn: Around,
    /// Those of them for which a Cell became solid or stopped being solid.
    pub solid: Around,
}

/// The Chunks whose meshes a Chunk's change from `before` to `now` reaches, with each Element's
/// Phase by [`sim::ElementId::index`] in `phases`. An Element the table lacks counts as Vacuum.
pub(super) fn reach(before: &[Cell], now: &[Cell], phases: &[Phase]) -> Reach {
    let phase = |cell: &Cell| {
        phases
            .get(usize::from(cell.element.index()))
            .copied()
            .unwrap_or(Phase::Vacuum)
    };
    let clear = |phase: Phase| matches!(phase, Phase::Gas | Phase::Vacuum);
    let mut reach = Reach::default();
    for (index, (old, new)) in before.iter().zip(now).enumerate() {
        let solid = if old.element == new.element {
            if old.mass_grams == new.mass_grams || phase(new) != Phase::Liquid {
                continue;
            }
            false
        } else {
            let (old, new) = (phase(old), phase(new));
            if clear(old) && clear(new) {
                continue;
            }
            old == Phase::Solid || new == Phase::Solid
        };
        let reading = Around::reading(chunk_local(index));
        reach.drawn.0 |= reading.0;
        if solid {
            reach.solid.0 |= reading.0;
        }
    }
    reach
}

#[cfg(test)]
mod tests {
    use sim::ElementId;

    use super::*;
    use crate::render::test_support::elements;
    use crate::world::locate;
    use sim::CellPos;

    /// Each Element's Phase in the test table: Vacuum 0, Granite 1, Dirt 2, Water 3, Oxygen 4,
    /// Steam 5, Magma 6, …
    fn phases() -> Vec<Phase> {
        elements()
            .iter()
            .map(|(_, element)| element.phase)
            .collect()
    }

    fn id(name: &str) -> ElementId {
        elements().id_of(name).unwrap()
    }

    fn cell(name: &str, mass_grams: u32, temperature_k: f32) -> Cell {
        Cell {
            element: id(name),
            mass_grams,
            temperature_k,
        }
    }

    /// Chunk 0 full of Oxygen over a floor of Granite from y = 0 to 4, with a pool of Water at
    /// y = 5.
    fn chunk() -> Vec<Cell> {
        let mut cells = vec![cell("Oxygen", 1_400, 293.15); CHUNK_SIZE.pow(3)];
        for x in 0..CHUNK_SIZE as i32 {
            for y in 0..=4 {
                for z in 0..CHUNK_SIZE as i32 {
                    cells[index(x, y, z)] = cell("Granite", 2_700_000, 293.15);
                }
            }
        }
        cells[index(10, 5, 10)] = cell("Water", 600_000, 293.15);
        cells
    }

    fn index(x: i32, y: i32, z: i32) -> usize {
        locate(CellPos::new(x, y, z)).1
    }

    fn offsets(around: Around) -> Vec<(i32, i32, i32)> {
        let mut offsets: Vec<_> = around
            .chunks(ChunkPos::new(0, 0, 0))
            .map(|pos| (pos.x, pos.y, pos.z))
            .collect();
        offsets.sort();
        offsets
    }

    #[test]
    fn a_change_only_to_gas_or_temperature_reaches_no_mesh() {
        let before = chunk();
        let mut now = before.clone();
        // Oxygen flows on, and turns to Steam in one Cell, or leaves another for Vacuum.
        now[index(5, 20, 5)].mass_grams = 1_300;
        now[index(6, 20, 5)] = cell("Steam", 900, 400.0);
        now[index(7, 20, 5)] = Cell::VACUUM;
        // The floor and the pool warm, on the border too.
        now[index(0, 0, 0)].temperature_k = 350.0;
        now[index(10, 5, 10)].temperature_k = 300.0;

        assert_eq!(reach(&before, &now, &phases()), Reach::default());
    }

    #[test]
    fn a_solid_cell_dug_inside_a_chunk_reaches_that_chunk_alone() {
        let before = chunk();
        let mut now = before.clone();
        now[index(10, 4, 10)] = Cell::VACUUM;

        let reach = reach(&before, &now, &phases());
        assert_eq!(offsets(reach.drawn), [(0, 0, 0)]);
        assert_eq!(reach.solid, reach.drawn);
    }

    #[test]
    fn a_solid_cell_placed_in_a_corner_reaches_the_seven_chunks_around_it_too() {
        let before = chunk();
        let mut now = before.clone();
        // The corner at the top of +x and +z, where Chunks (1, 1, 1) and the six between meet.
        now[index(31, 31, 31)] = cell("Dirt", 1_500_000, 293.15);

        let reach = reach(&before, &now, &phases());
        let mut expected = Vec::new();
        for dx in 0..=1 {
            for dy in 0..=1 {
                for dz in 0..=1 {
                    expected.push((dx, dy, dz));
                }
            }
        }
        assert_eq!(offsets(reach.drawn), expected);
        assert_eq!(reach.solid, reach.drawn);
        assert!(reach.solid.contains((1, 1, 1)) && !reach.solid.contains((-1, 0, 0)));
    }

    #[test]
    fn a_liquid_on_a_border_reaches_the_chunk_across_it_but_not_as_a_solid() {
        let before = chunk();
        let mut now = before.clone();
        // Water spreads to the −x border, and the pool's Mass falls.
        now[index(0, 5, 10)] = cell("Water", 100_000, 293.15);
        now[index(10, 5, 10)].mass_grams = 500_000;

        let reach = reach(&before, &now, &phases());
        assert_eq!(offsets(reach.drawn), [(-1, 0, 0), (0, 0, 0)]);
        assert!(reach.solid.is_empty());
    }

    #[test]
    fn a_solid_becoming_a_liquid_is_a_solid_change() {
        let before = chunk();
        let mut now = before.clone();
        // The bottom of the floor melts, on the −y border: Chunk (0, −1, 0) reads it.
        now[index(10, 0, 10)] = cell("Magma", 2_600_000, 1_500.0);

        let reach = reach(&before, &now, &phases());
        assert_eq!(offsets(reach.solid), [(0, -1, 0), (0, 0, 0)]);
        assert_eq!(reach.drawn, reach.solid);
    }
}
