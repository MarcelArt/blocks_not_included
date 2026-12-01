# Step 34 · Move matter displaced by player actions

Read [shared conventions](CONVENTIONS.md) and the [Phase 4 scope](../phase-4-plans.md). For game code consult the [Bevy version notes](BEVY-0.20-NOTES.md).

**Prerequisites** — 32.

## Goal

Clear one Cell for exhalation or solid placement while accounting for every gram.

## Implementation

1. Add a Bevy-free operation in crates/sim alongside displacement.rs. Inspect the six distinct face neighbours using canonical coordinates and the sealed Active Region. Plan the entire transfer before committing writes. Preserve Element, Mass and heat and wake affected Chunks. Ordinary gas and liquid flow retain their existing rules.
2. For exhalation move all head-level gas into one lowest-Mass eligible neighbour (Vacuum or the same Element), even at equal or higher Mass. Merge existing Carbon Dioxide in the head Cell directly. Use the existing deterministic Tick/position tie handling.
3. For placement choose Vacuum or same-fluid neighbours with lower pre-transfer Mass than the displaced Cell. Distribute liquid to available room, least-full first, breaking ties deterministically. When room runs out allow temporary overflow among eligible receivers. Later liquid Ticks shed it through existing flow. Gas also needs a representable whole-gram destination. If the full transfer cannot be represented, fail atomically.

## Seams and tests

- In crates/sim/tests cover a uniform 1,000 g Oxygen room, 600 kg of Water with two 350 kg openings, and 600 kg with just one eligible 500 kg Water neighbour. Expect 1,100 kg in the last receiver before ordinary flow resumes.
- Repeat across an X/Z Seam and beside Dormant Chunks. Surround the target with solid Cells and verify failure leaves every Cell unchanged. Track total Mass and temperature mixing per Tick.

## Done when

- [ ] Breathing and placement share verified six-face transfer mechanics with distinct eligibility rules.
