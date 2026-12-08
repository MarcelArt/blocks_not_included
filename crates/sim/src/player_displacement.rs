//! **Clearing** ([`CONTEXT.md`](../../../CONTEXT.md)): emptying one Cell of its gas or liquid
//! between Ticks, so a player action can put something else there. Placing a solid and exhaling
//! both clear their Cell this way. The fluid goes, in order of preference:
//!
//! 1. **Direct.** It merges into face neighbours holding its own Element or Vacuum, whatever their
//!    Mass. Gas goes whole into the neighbour holding the least Mass. Liquid fills neighbours up
//!    to Capacity, least full first, and then overflows them.
//! 2. **Along a route.** Otherwise each Cell along the shortest line of neighbouring fluid Cells,
//!    at most [`CLEARING_REACH`] Cells long, takes the place of the next, and the last one merges
//!    into a neighbour holding its own Element or Vacuum. Any fluid may take a Cell another fluid
//!    left: ordinary flow and Displacement sort out buoyancy on later Ticks.
//! 3. **Sealed.** Otherwise nothing changes, and the action is refused.
//!
//! A Clearing is planned in full against the Cells as they stand and written only once the plan
//! is complete, so a refusal leaves every Cell as it was. Every gram is kept, and merging Cells
//! mix their temperature by Mass. Clearing sits beside **Displacement** (`displacement.rs`), the
//! rule each Tick runs, and doesn't change it.

use std::collections::HashSet;

use crate::chunk::locate;
use crate::transfer::{FACES, TieBreak, key, pick};
use crate::{Cell, CellPos, ElementId, Phase, Simulation};

/// The most Cells a Clearing route runs through, after the Cell being cleared.
pub const CLEARING_REACH: usize = 8;

/// What Clearing will write: every Cell it changes and what it will hold, planned against the
/// Cells as they stand. `replace` applies it only once it is complete.
struct Plan(Vec<(CellPos, Cell)>);

fn merged(old: Cell, incoming: Cell, grams: u32) -> Option<Cell> {
    let mass_grams = old.mass_grams.checked_add(grams)?;
    let heat = f64::from(old.temperature_k) * f64::from(old.mass_grams)
        + f64::from(incoming.temperature_k) * f64::from(grams);
    Some(Cell {
        element: incoming.element,
        mass_grams,
        temperature_k: (heat / f64::from(mass_grams)) as f32,
    })
}

/// Whether a player action may change the Cell at `pos`: it isn't a Planet's floor, and it lies
/// in the Active Region.
fn editable(sim: &Simulation, pos: CellPos) -> bool {
    sim.bounds().floor_y() != Some(pos.y) && sim.active_region().contains(locate(pos).0)
}

/// Puts `incoming` in the Cell at `pos`, clearing its gas or liquid first. Returns false, with
/// every Cell unchanged, when that can't be done.
pub(crate) fn replace(sim: &mut Simulation, tick: u64, pos: CellPos, incoming: Cell) -> bool {
    let pos = sim.bounds().canonical_cell(pos);
    if !editable(sim, pos)
        || incoming.mass_grams == 0
        || !incoming.temperature_k.is_finite()
        || incoming.temperature_k < 0.0
    {
        return false;
    }
    let source = sim.get(pos);
    if source.element == ElementId::VACUUM {
        sim.set(pos, incoming);
        return true;
    }
    let placement = sim.elements().get(incoming.element).phase == Phase::Solid;
    if !placement && source.element == incoming.element {
        let Some(result) = merged(source, incoming, incoming.mass_grams) else {
            return false;
        };
        sim.set(pos, result);
        return true;
    }
    let phase = sim.elements().get(source.element).phase;
    if !(phase == Phase::Gas || placement && phase == Phase::Liquid) {
        return false;
    }

    let clearing = Clearing {
        sim,
        tick,
        target: pos,
        source,
        phase,
    };
    let Some(Plan(mut writes)) = clearing.direct().or_else(|| clearing.route()) else {
        return false;
    };
    writes.push((pos, incoming));
    // Canonical addresses throughout, so a plan crossing a Seam wakes the Chunks on both sides.
    for (pos, cell) in writes {
        sim.set(pos, cell);
    }
    true
}

/// One Clearing being planned. It reads the Simulation but never writes to it.
struct Clearing<'a> {
    sim: &'a Simulation,
    tick: u64,
    /// The Cell being cleared, by its canonical address.
    target: CellPos,
    /// What the target holds.
    source: Cell,
    /// The source's Phase: gas, or liquid.
    phase: Phase,
}

/// A Cell reached while searching for a route, and the Cell it was first reached from.
#[derive(Clone, Copy)]
struct Reached {
    pos: CellPos,
    /// An index into the Cells reached, or `None` for the target.
    from: Option<usize>,
}

/// Where a usable route ends: `last`, its last fluid Cell, merges into its neighbour `end`.
struct RouteEnd {
    /// The index of the route's last fluid Cell among the Cells reached.
    last: usize,
    end: CellPos,
    /// What `end` holds now.
    held: Cell,
    /// What `end` will hold.
    result: Cell,
}

impl Clearing<'_> {
    /// The distinct, editable face neighbours of `pos`, by canonical address, in `FACES` order.
    fn neighbours(&self, pos: CellPos) -> Vec<CellPos> {
        let bounds = self.sim.bounds();
        let mut found = Vec::with_capacity(FACES.len());
        for face in FACES {
            let p = bounds.step(pos, face);
            if p != pos && !found.contains(&p) && editable(self.sim, p) {
                found.push(p);
            }
        }
        found
    }

    fn is_fluid(&self, cell: Cell) -> bool {
        matches!(
            self.sim.elements().get(cell.element).phase,
            Phase::Gas | Phase::Liquid
        )
    }

    /// The source merging into the target's neighbours holding its own Element or Vacuum,
    /// whatever their Mass, if every gram fits.
    fn direct(&self) -> Option<Plan> {
        let source = self.source;
        let mut exits: Vec<(CellPos, Cell)> = self
            .neighbours(self.target)
            .into_iter()
            .map(|p| (p, self.sim.get(p)))
            .filter(|&(_, held)| {
                held.element == ElementId::VACUUM || held.element == source.element
            })
            .collect();
        exits.sort_by_key(|&(_, held)| held.mass_grams);
        for tied in exits.chunk_by_mut(|a, b| a.1.mass_grams == b.1.mass_grams) {
            tied.rotate_left(pick(tied.len(), self.tick, self.target, TieBreak::Exit));
        }
        if self.phase == Phase::Gas {
            return exits.into_iter().find_map(|(exit, held)| {
                Some(Plan(vec![(exit, merged(held, source, source.mass_grams)?)]))
            });
        }
        // Reserve normal room first. Only then reserve space beyond liquid Capacity.
        let mut remaining = source.mass_grams;
        let mut portions = vec![0; exits.len()];
        for limit in [
            crate::liquid::capacity(source.element, self.sim.elements()),
            u32::MAX,
        ] {
            for ((_, held), portion) in exits.iter().zip(&mut portions) {
                let room = limit.saturating_sub(held.mass_grams + *portion);
                let grams = remaining.min(room);
                *portion += grams;
                remaining -= grams;
            }
        }
        (remaining == 0).then(|| {
            let writes = exits
                .into_iter()
                .zip(portions)
                .filter(|&(_, grams)| grams > 0);
            Plan(
                writes
                    .map(|((exit, held), grams)| {
                        (
                            exit,
                            merged(held, source, grams).expect("reserved whole grams"),
                        )
                    })
                    .collect(),
            )
        })
    }

    /// The shortest route P0, P1, …, Pn out of the target P0, with 1 < n ≤ [`CLEARING_REACH`]:
    /// P1 … P(n-1) hold gas or liquid, and Pn holds Vacuum or the Element P(n-1) holds, with room
    /// in `u32` for all of it. Each Cell along it takes the place of the next, and P(n-1) merges
    /// into Pn.
    ///
    /// The search runs breadth first, and each Cell keeps the first Cell that reached it. Among
    /// the shortest usable routes, the one whose Pn holds the least Mass wins, and a pseudo-random
    /// tie-break settles the rest.
    fn route(&self) -> Option<Plan> {
        let mut reached = vec![Reached {
            pos: self.target,
            from: None,
        }];
        let mut seen = HashSet::from([self.target]);
        // The Cells n − 1 steps from the target, as indices into `reached`.
        let mut level = vec![0];
        for n in 1..=CLEARING_REACH {
            let mut ends = Vec::new();
            let mut next = Vec::new();
            for &last in &level {
                let pos = reached[last].pos;
                let moving = self.sim.get(pos);
                for p in self.neighbours(pos) {
                    let held = self.sim.get(p);
                    if n > 1
                        && (held.element == ElementId::VACUUM || held.element == moving.element)
                        && !on_route(&reached, last, p)
                        && let Some(result) = merged(held, moving, moving.mass_grams)
                    {
                        ends.push(RouteEnd {
                            last,
                            end: p,
                            held,
                            result,
                        });
                    }
                    if n < CLEARING_REACH && self.is_fluid(held) && seen.insert(p) {
                        next.push(reached.len());
                        reached.push(Reached {
                            pos: p,
                            from: Some(last),
                        });
                    }
                }
            }
            if let Some(end) = self.choose(&reached, ends) {
                return Some(self.follow(&reached, end));
            }
            if next.is_empty() {
                return None;
            }
            level = next;
        }
        None
    }

    /// The route end whose Cell holds the least Mass. Ties are sorted by position and settled by
    /// a pseudo-random pick, so no direction is favoured.
    fn choose(&self, reached: &[Reached], mut ends: Vec<RouteEnd>) -> Option<RouteEnd> {
        let least = ends.iter().map(|end| end.held.mass_grams).min()?;
        ends.retain(|end| end.held.mass_grams == least);
        ends.sort_by_key(|end| (key(end.end), key(reached[end.last].pos)));
        let chosen = pick(ends.len(), self.tick, self.target, TieBreak::Exit);
        Some(ends.swap_remove(chosen))
    }

    /// The writes that move every Cell along the route ending at `end` one step outwards.
    fn follow(&self, reached: &[Reached], end: RouteEnd) -> Plan {
        let mut writes = vec![(end.end, end.result)];
        // From P(n-1) back to P0: each Cell moves whole into the Cell it reached.
        let mut into = reached[end.last];
        while let Some(from) = into.from {
            let from = reached[from];
            writes.push((into.pos, self.sim.get(from.pos)));
            into = from;
        }
        Plan(writes)
    }
}

/// Whether `pos` lies on the route from the target to the reached Cell `last`.
fn on_route(reached: &[Reached], last: usize, pos: CellPos) -> bool {
    let mut at = Some(last);
    while let Some(i) = at {
        if reached[i].pos == pos {
            return true;
        }
        at = reached[i].from;
    }
    false
}
