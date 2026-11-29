# Phase 3 · Planet exploration

The Phase 3 prototype made a finite Planet walkable across its X and Z seams, ran the simulation across those seams, and tried seamless planetary flight. The playtest led to keeping the wrapped surface for the main game and dropping orbital takeoff and descent.

## Prototype

| Step | Result |
|---|---|
| [26 · Walkable X/Z wrap](plans/26-wrapped-planet.md) | Walk and fly across both seams, place a landmark, and return to it after a lap. |
| [27 · Simulation across the wrap](plans/27-wrapped-simulation.md) | Water, gas, and heat cross the seams. Bedrock protects the floor. |
| [28 · Seamless takeoff and landing](plans/28-seamless-planetary-flight.md) | Tested orbital flight and the surface handoff. Step 29 removes them. |

## Default wrapped Planets

| Step | What changes |
|---|---|
| [29 · Remove planetary takeoff](plans/29-remove-planetary-takeoff.md) | The player stays in the terrain view at every altitude. Ordinary sandbox flight still works. |
| [30 · Generate seamless wrapped terrain](plans/30-generate-wrapped-terrain.md) | Seeded hills, caves, and resource pockets continue across X and Z. |
| [31 · Use wrapped Planets in New Game and saves](plans/31-default-wrapped-planets.md) | Run `cargo run` and choose **New Game**. Save, reopen, and continue on the same Planet. The prototype launch path is retired. |

The first generated Planet uses the prototype's 512 m × 512 m horizontal size and the current sandbox's Y range. It keeps the existing terrain and Atmosphere profile, with an insulating Bedrock layer beneath the deep Magma. New saves record the Planet's bounds. The catalog reports an older infinite-World save as incompatible and keeps its file available for an older build. [Geometry and save decision](adr/0006-playable-planets-wrap.md)

## Later milestones

1. **Generate Planets worth visiting.** Give Planets different sizes, resources, temperatures, and Atmospheres. Start with an Oxygen- and Water-rich Planet and a smaller, metal-rich Planet with a thin Atmosphere.
2. **Make the first interplanetary round trip.** Decide how travel works separately from the surface simulation. Visit a second Planet, return to the first, and preserve the changes to each in one World.
3. **Add Survival Mode last.** Build mining, inventory, shelter, life support, and supplies around the conditions on each Planet. Give the player a reason to bring a resource home from another Planet.
