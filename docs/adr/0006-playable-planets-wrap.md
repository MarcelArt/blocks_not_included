# Playable Planets wrap along X and Z

New Worlds start on a finite Planet whose terrain wraps along X and Z. Each Planet has one Canonical Address per Cell and Chunk, a bounded Active Region, finite Y limits, and an unbreakable floor that conducts no heat. The Phase 3 playtest settled on the wrapped surface and ended the experiment with seamless planetary flight.

Planet bounds belong in the saved generation inputs alongside the seed. Chunk differences from the generator still follow [ADR 0005](0005-world-saves-store-chunk-overrides.md). An old infinite World can have distinct Edits at coordinates that now name the same Cell, so the new format treats those saves as incompatible and leaves their files intact.

Implementation is tracked in [Steps 29–31](../phase-3-plans.md#default-wrapped-planets).
