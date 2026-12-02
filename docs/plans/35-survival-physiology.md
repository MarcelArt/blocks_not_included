# Step 35 · Breathe, exchange heat and respawn

Read [shared conventions](CONVENTIONS.md) and the [Phase 4 scope](../phase-4-plans.md). For game code consult the [Bevy version notes](BEVY-0.20-NOTES.md).

**Prerequisites** — 32 and 34.

## Goal

Survive in breathable terrain and see why health changes in a sealed room or a cold pool.

## Implementation

1. Send head, immersed body and supporting Cell contacts through src/sim_bridge.rs. Resolve against authoritative Cells once per Tick in crates/sim. Exchange heat with contacting gas, liquid and the supporting solid using their thermal properties and a finite body heat capacity. Deduplicate contacts. Limit transfer to prevent overshoot and apply equal and opposite energy changes.
2. Suggested initial tuning: breathe 2 g of Oxygen every 10 Ticks, hold up to one pending exhale of equal Carbon Dioxide Mass, and allow 50 Ticks without a successful breath before health falls. Exhale at head height via step 34. Retry a blocked breath without consuming Oxygen twice. Vacuum, liquid and non-Oxygen gas provide no Oxygen.
3. Start at 100 health and 310 K. Suggested safe core range is 308–312 K, with 1 health lost per unsafe Tick for each active hazard. On zero health return once to the starting position with restored vitals and intact Inventory. Preserve or release pending breath Mass exactly once. Save vitals, breath timing and pending Mass at checkpoint boundaries.

## Seams and tests

- Test a successful breath, blocked exhale then released exit, submerged head, warm ground under cold gas and immersion in Water. Account for Cell plus player Mass, and compare resumed vs uninterrupted Ticks.
- Through tests/sessions.rs and the bridge exercise death while input is held, respawn and a second save/load. Verify Sandbox bypasses physiological damage.

## Done when

- [x] Oxygen deprivation and unsafe body temperature can each cause health loss and a recoverable death.
