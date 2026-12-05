//! Solid matter carried between Survival actions.
use crate::{Cell, CellPos, Simulation, chunk::locate};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Inventory {
    pub slots: [Option<Cell>; 36],
    pub hotbar: [u8; 9],
    pub selected: u8,
    pub grams: u32,
}

impl Default for Inventory {
    fn default() -> Self {
        Self {
            slots: [None; 36],
            hotbar: std::array::from_fn(|i| i as u8),
            selected: 0,
            grams: 1,
        }
    }
}

impl Inventory {
    /// Reorder stacks without changing which material each shortcut selects.
    pub fn swap_slots(&mut self, source: u8, destination: u8) {
        if source >= 36 || destination >= 36 || self.slots[source as usize].is_none() {
            return;
        }
        self.slots.swap(source as usize, destination as usize);
        for binding in &mut self.hotbar {
            if *binding == source {
                *binding = destination;
            } else if *binding == destination {
                *binding = source;
            }
        }
    }

    pub fn dig(&mut self, sim: &mut Simulation, pos: CellPos) -> bool {
        let pos = sim.bounds().canonical_cell(pos);
        if sim.bounds().floor_y() == Some(pos.y) || !sim.active_region().contains(locate(pos).0) {
            return false;
        }
        let mut cell = sim.get(pos);
        if sim.elements().get(cell.element).dig_ticks().is_none() || cell.mass_grams == 0 {
            return false;
        }
        let index = self
            .slots
            .iter()
            .position(|slot| slot.is_some_and(|s| s.element == cell.element))
            .or_else(|| self.slots.iter().position(Option::is_none));
        let Some(i) = index else {
            return false;
        };
        if let Some(old) = self.slots[i] {
            let Some(sum) = old.mass_grams.checked_add(cell.mass_grams) else {
                return false;
            };
            cell.temperature_k = ((f64::from(old.temperature_k) * f64::from(old.mass_grams)
                + f64::from(cell.temperature_k) * f64::from(cell.mass_grams))
                / f64::from(sum)) as f32;
            cell.mass_grams = sum;
        }
        sim.set(pos, Cell::VACUUM);
        self.slots[i] = Some(cell);
        true
    }

    pub fn place(&mut self, sim: &mut Simulation, pos: CellPos) -> bool {
        let Some(slot) = self
            .hotbar
            .get(usize::from(self.selected))
            .and_then(|&index| self.slots.get_mut(usize::from(index)))
        else {
            return false;
        };
        let Some(stack) = *slot else {
            return false;
        };
        let rule = sim.elements().get(stack.element);
        if rule.dig_ticks().is_none()
            || !(1..=stack.mass_grams.min(rule.full_cell_grams())).contains(&self.grams)
        {
            return false;
        }
        if !sim.place_solid(
            pos,
            Cell {
                mass_grams: self.grams,
                ..stack
            },
        ) {
            return false;
        }
        *slot = (stack.mass_grams > self.grams).then(|| Cell {
            mass_grams: stack.mass_grams - self.grams,
            ..stack
        });
        true
    }
}

/// Progress on one canonical solid Cell while the dig input remains held.
#[derive(Default)]
pub struct DigHold {
    target: Option<(CellPos, crate::ElementId)>,
    elapsed: u32,
}

impl DigHold {
    pub fn progress(&self, sim: &Simulation) -> Option<(u32, u32)> {
        let (_, element) = self.target?;
        Some((self.elapsed, sim.elements().get(element).dig_ticks()?))
    }

    pub fn target(&mut self, sim: &Simulation, pos: Option<CellPos>) {
        let next = pos.and_then(|p| {
            let pos = sim.bounds().canonical_cell(p);
            let id = sim.get(pos).element;
            sim.elements().get(id).dig_ticks()?;
            Some((pos, id))
        });
        if next != self.target {
            self.elapsed = 0;
            self.target = next;
        }
    }

    /// Returns the result of a completed dig, or None while waiting.
    pub fn advance(&mut self, sim: &mut Simulation, inventory: &mut Inventory) -> Option<bool> {
        let (pos, id) = self.target?;
        if sim.get(pos).element != id {
            *self = Self::default();
            return None;
        }
        self.elapsed += 1;
        if sim
            .elements()
            .get(id)
            .dig_ticks()
            .is_none_or(|ticks| self.elapsed >= ticks)
        {
            *self = Self::default();
            return Some(inventory.dig(sim, pos));
        }
        None
    }
}
