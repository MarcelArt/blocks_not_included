//! Atomic, six-face transfers made between Ticks by player actions.

use crate::chunk::locate;
use crate::transfer::{FACES, TieBreak, pick};
use crate::{Cell, CellPos, ElementId, Phase, Simulation};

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

pub(crate) fn replace(sim: &mut Simulation, tick: u64, pos: CellPos, incoming: Cell) -> bool {
    let bounds = sim.bounds();
    let pos = bounds.canonical_cell(pos);
    let region = sim.active_region();
    let editable = |p: CellPos| bounds.floor_y() != Some(p.y) && region.contains(locate(p).0);
    if !editable(pos)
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

    let mut exits = Vec::new();
    for face in FACES {
        let p = bounds.step(pos, face);
        if p == pos || !editable(p) || exits.iter().any(|&(exit, _)| exit == p) {
            continue;
        }
        let held = sim.get(p);
        if (held.element == ElementId::VACUUM || held.element == source.element)
            && (!placement || held.mass_grams < source.mass_grams)
        {
            exits.push((p, held));
        }
    }
    exits.sort_by_key(|&(_, held)| held.mass_grams);
    for tied in exits.chunk_by_mut(|a, b| a.1.mass_grams == b.1.mass_grams) {
        tied.rotate_left(pick(tied.len(), tick, pos, TieBreak::Exit));
    }
    if phase == Phase::Gas {
        let Some(&(exit, held)) = exits.first() else {
            return false;
        };
        let Some(result) = merged(held, source, source.mass_grams) else {
            return false;
        };
        sim.set(exit, result);
    } else {
        // Reserve normal room first. Only then reserve space beyond liquid Capacity.
        let mut remaining = source.mass_grams;
        let mut portions = [0; FACES.len()];
        for limit in [
            crate::liquid::capacity(source.element, sim.elements()),
            u32::MAX,
        ] {
            for ((_, held), portion) in exits.iter().zip(&mut portions) {
                let room = limit.saturating_sub(held.mass_grams + *portion);
                let grams = remaining.min(room);
                *portion += grams;
                remaining -= grams;
            }
        }
        if remaining != 0 {
            return false;
        }
        for ((exit, held), grams) in exits.into_iter().zip(portions) {
            if grams > 0 {
                sim.set(
                    exit,
                    merged(held, source, grams).expect("reserved whole grams"),
                );
            }
        }
    }
    sim.set(pos, incoming);
    true
}
