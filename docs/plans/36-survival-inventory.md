# Step 36 · Dig, carry and place solid matter

Read [shared conventions](CONVENTIONS.md) and the [Phase 4 scope](../phase-4-plans.md). For game code consult the [Bevy version notes](BEVY-0.20-NOTES.md).

**Prerequisites** — 34 and 35.

## Goal

Dig a solid Cell, put a chosen Mass back into the World and resume with the remainder.

## Implementation

1. Give Survival 36 slots and nine hotbar bindings to slots. Store Element, whole-gram Mass and temperature. Merge matching Elements by Mass-weighted temperature. Preserve slot assignments, order and selected Mass on save. Use checked arithmetic for full-stack transfers.
2. Define hardness per diggable solid in the Element rules. Suggested starting holds are 5 Ticks for Ice and 20 for Granite. Reject protected Bedrock. Advance progress on the worker while input and target remain valid. Cancel on release, retarget, lost reach or mode/session exit. At completion revalidate the Cell, commit removal and deposit all its Mass together. Reject a full inventory without a matching slot.
3. Place against a targeted face within reach using step 34. Reject overlap with player, protected floor or occupied solid. Use the stack temperature. Proposed range is 1 g through the smaller of available Mass and the solid’s configured maximum placed Mass (initially one full Cell at its Density). Commit inventory and terrain together. Deduplicate queued completions and drop stale session commands.

## Seams and tests

- Through the public sim interface dig 9 kg Granite at 20 °C plus 1 kg at 100 °C. Expect 10 kg at 28 °C. Place 3 kg and verify the 7 kg remainder and both temperatures.
- Test interrupted digging, a changed target, a full inventory, Mass bounds, underwater placement, duplicate submission and save at completion. Check World plus inventory Mass after each action.

## Done when

- [ ] All-or-nothing digging and placement work with the 36-slot inventory, including across a Seam.
