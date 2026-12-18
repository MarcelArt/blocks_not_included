//! Solid matter carried between Survival actions.
use crate::{Cell, CellPos, Simulation, chunk::locate};

/// Slots 0–8 are the Hotbar; 9–35 are storage.
pub const HOTBAR_SLOTS: u8 = 9;
pub const INVENTORY_SLOTS: u8 = 36;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Inventory {
    pub slots: [Option<Cell>; INVENTORY_SLOTS as usize],
    /// The Hotbar slot keys 1–9 last selected: 0–8.
    pub selected: u8,
    /// Grams to place from the selected stack.
    pub grams: u32,
}

impl Default for Inventory {
    fn default() -> Self {
        Self {
            slots: [None; INVENTORY_SLOTS as usize],
            selected: 0,
            grams: 1,
        }
    }
}

/// One change the player makes in the inventory screen. Each either applies whole or changes
/// nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrangement {
    /// The stack picked up at `source` is put down on `destination`: into an empty slot, merged
    /// into a stack of the same Element, or swapped with any other.
    Drop { source: u8, destination: u8 },
    /// Shift+click: from the Hotbar into storage, or from storage into the Hotbar. It goes to the
    /// first stack of its Element there that can take all of it, else the first empty slot.
    QuickMove { slot: u8 },
    /// A Hotbar key pressed over `slot`: it swaps with Hotbar slot `key` (0–8).
    SwapWithHotbar { slot: u8, key: u8 },
}

/// One stack holding both `a` and `b`, of `a`'s Element, at their Mass-weighted temperature.
/// `None` if the Mass would overflow `u32`.
fn merge(a: Cell, b: Cell) -> Option<Cell> {
    let sum = a.mass_grams.checked_add(b.mass_grams)?;
    let temperature_k = ((f64::from(a.temperature_k) * f64::from(a.mass_grams)
        + f64::from(b.temperature_k) * f64::from(b.mass_grams))
        / f64::from(sum)) as f32;
    Some(Cell {
        mass_grams: sum,
        temperature_k,
        ..a
    })
}

impl Inventory {
    /// The stack keys 1–9 have selected, if that slot holds one.
    pub fn selected_stack(&self) -> Option<Cell> {
        if self.selected >= HOTBAR_SLOTS {
            return None;
        }
        self.slots[usize::from(self.selected)]
    }

    /// Applies `arrangement`. Returns false, changing nothing, for an index out of range, an
    /// empty source, a Drop onto its own slot, a QuickMove with no room, or a merge whose Mass
    /// would overflow `u32`.
    pub fn arrange(&mut self, arrangement: Arrangement) -> bool {
        match arrangement {
            Arrangement::Drop {
                source,
                destination,
            } => {
                if source >= INVENTORY_SLOTS
                    || destination >= INVENTORY_SLOTS
                    || source == destination
                {
                    return false;
                }
                let (source, destination) = (usize::from(source), usize::from(destination));
                let Some(held) = self.slots[source] else {
                    return false;
                };
                match self.slots[destination] {
                    Some(there) if there.element == held.element => {
                        let Some(merged) = merge(there, held) else {
                            return false;
                        };
                        self.slots[destination] = Some(merged);
                        self.slots[source] = None;
                    }
                    _ => self.slots.swap(source, destination),
                }
                true
            }
            Arrangement::QuickMove { slot } => {
                if slot >= INVENTORY_SLOTS {
                    return false;
                }
                let slot = usize::from(slot);
                let Some(moving) = self.slots[slot] else {
                    return false;
                };
                let hotbar = usize::from(HOTBAR_SLOTS);
                let other_side = if slot < hotbar {
                    hotbar..usize::from(INVENTORY_SLOTS)
                } else {
                    0..hotbar
                };
                let merged = other_side.clone().find_map(|i| {
                    let there = self.slots[i].filter(|there| there.element == moving.element)?;
                    Some((i, merge(there, moving)?))
                });
                let Some((target, stack)) = merged.or_else(|| {
                    other_side
                        .clone()
                        .find(|&i| self.slots[i].is_none())
                        .map(|i| (i, moving))
                }) else {
                    return false;
                };
                self.slots[target] = Some(stack);
                self.slots[slot] = None;
                true
            }
            Arrangement::SwapWithHotbar { slot, key } => {
                if slot >= INVENTORY_SLOTS || key >= HOTBAR_SLOTS || slot == key {
                    return false;
                }
                let (slot, key) = (usize::from(slot), usize::from(key));
                if self.slots[slot].is_none() && self.slots[key].is_none() {
                    return false;
                }
                self.slots.swap(slot, key);
                true
            }
        }
    }

    /// Digs the solid at `pos` into the first stack of its Element, else the first empty slot:
    /// the Hotbar before storage.
    pub fn dig(&mut self, sim: &mut Simulation, pos: CellPos) -> bool {
        let pos = sim.bounds().canonical_cell(pos);
        if sim.bounds().floor_y() == Some(pos.y) || !sim.active_region().contains(locate(pos).0) {
            return false;
        }
        let cell = sim.get(pos);
        if sim.elements().get(cell.element).ticks_to_dig().is_none() || cell.mass_grams == 0 {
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
        let stack = match self.slots[i] {
            Some(old) => match merge(old, cell) {
                Some(merged) => merged,
                None => return false,
            },
            None => cell,
        };
        sim.set(pos, Cell::VACUUM);
        self.slots[i] = Some(stack);
        true
    }

    /// Places `grams` of the selected stack at `pos`.
    pub fn place(&mut self, sim: &mut Simulation, pos: CellPos) -> bool {
        let Some(stack) = self.selected_stack() else {
            return false;
        };
        let rule = sim.elements().get(stack.element);
        if rule.ticks_to_dig().is_none()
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
        self.slots[usize::from(self.selected)] = (stack.mass_grams > self.grams).then(|| Cell {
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
        Some((self.elapsed, sim.elements().get(element).ticks_to_dig()?))
    }

    pub fn target(&mut self, sim: &Simulation, pos: Option<CellPos>) {
        let next = pos.and_then(|p| {
            let pos = sim.bounds().canonical_cell(p);
            let id = sim.get(pos).element;
            sim.elements().get(id).ticks_to_dig()?;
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
            .ticks_to_dig()
            .is_none_or(|ticks| self.elapsed >= ticks)
        {
            *self = Self::default();
            return Some(inventory.dig(sim, pos));
        }
        None
    }
}
