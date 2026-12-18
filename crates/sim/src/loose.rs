//! Loose solids falling (`CONTEXT.md`, `docs/plans/58-loose-sand-falls.md`): each run of Loose
//! Cells stacked directly on a Cell it can fall into moves down one Cell per Tick, as a whole run,
//! and that Cell's fluid rises to where the run's top was, with its Element, Mass and temperature
//! unchanged.
//!
//! A run falls into gas, Vacuum, or a liquid less dense than the run's bottom Cell. It rests on any
//! solid, on the Active Region's sealed edge, and on a liquid at least as dense as itself. Loose
//! Cells never move sideways.
//!
//! Like every pass, this one plans from the state at its start and then writes everything at once
//! (`grid.rs`). Only the bottom Cell of a run plans, so each fluid Cell is claimed by at most one
//! run and runs never overlap: no Cell is written twice, and the result doesn't depend on the order
//! of the Chunks or the number of threads.

use crate::cell::Cell;
use crate::chunk::ActiveChunks;
use crate::element::{ElementTable, Phase};
use crate::grid::{Cells, Grid, write_cells};
use crate::transfer::{DOWN, UP};

/// Moves every run of Loose Cells that can fall down by one Cell, swapping the fluid below it up
/// to where the run's top was.
pub(crate) fn fall(chunks: &mut ActiveChunks, elements: &ElementTable) {
    let is_loose = |cell: Cell| elements.get(cell.element).loose;
    let writes = {
        let grid = Grid::new(chunks);
        grid.plan(is_loose, |cells, bottom, loose, writes| {
            let below = cells.cell(bottom.offset(DOWN));
            // A Loose Cell resting on another is planned for by the bottom of its run.
            if is_loose(below) || !falls_into(elements, loose, below) {
                return;
            }
            // Every Cell of the run moves down one; the fluid takes the top Cell's place. The
            // run ends at the first Cell above it that isn't Loose, which may be the sealed edge
            // above the Active Region. Its y never wraps, so a plain step up stays canonical.
            let mut pos = bottom;
            let mut cell = loose;
            while is_loose(cell) {
                writes.push((pos.offset(DOWN), cell));
                pos = pos.offset(UP);
                cell = cells.cell(pos);
            }
            writes.push((pos.offset(DOWN), below));
        })
    };
    // Each run writes from the fluid Cell under it up to its own top Cell, so no Cell is written
    // twice, and every write reads the state at the start of the pass.
    write_cells(chunks, writes);
}

/// Whether a Loose Cell of `loose` falls into `below`: gas or Vacuum always, a liquid only if it
/// is less dense. Density alone decides, as for a liquid sinking through another (`liquid.rs`).
fn falls_into(elements: &ElementTable, loose: Cell, below: Cell) -> bool {
    let below_element = elements.get(below.element);
    match below_element.phase {
        Phase::Vacuum | Phase::Gas => true,
        Phase::Liquid => elements.get(loose.element).density > below_element.density,
        Phase::Solid => false,
    }
}
