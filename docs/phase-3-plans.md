# Phase 3 · Planet exploration

Blocks Not Included is growing from a sandbox into a survival game set across Planets. The first goal is to feel the wrap from the ground. The next is to recognize a landmark from space, steer toward it, and touch down beside it. Planets will eventually differ in size, resources, temperature, and Atmosphere.

## Implementation order

| Step | What you can try |
|---|---|
| [26 · Walkable X/Z wrap](plans/26-wrapped-planet.md) | Walk and fly across both seams. Place a landmark, circle the test Planet, and come back to it. |
| [27 · Simulation across the wrap](plans/27-wrapped-simulation.md) | Watch Water, gas, and heat cross the same seams. Dig down to a floor that cannot be broken and conducts no heat. |
| [28 · Seamless takeoff and landing](plans/28-seamless-planetary-flight.md) | Lift off from one landmark, fly around the Planet, and descend toward a second landmark near the Z seam. Keep steering throughout. |

Start with one temporary Planet in the development build. Use the current first-person controls and god tools to keep these checks quick to repeat. Both axes wrap throughout the test. A World remains the named playthrough. A Planet is a destination within it. [Glossary](../CONTEXT.md#world)

## Geometry review after step 28

Test the Z seam twice. Cross it on the ground, then approach each side from space. Compare the terrain you expected to reach with where you arrived. Also lift off from a landmark and return from the same direction.

- If the Planet feels convincing, keep the X/Z wrap and document where its spherical view approximates the surface. The Z seam joins edges shown toward opposite poles.
- If geography needs to agree everywhere between orbital and ground travel, plan spherical adjacency. A cubed sphere is a candidate. Its six connected faces would change how Chunks meet and how movement, rendering, and simulation follow their neighbours. [Cubed-sphere grid description](https://gmao.gsfc.nasa.gov/gmaoftp/ops/GEOSIT_sample/doc/CS_Description_c180_v1.pdf)

Record that choice in an ADR before defining the durable Planet save format. The prototype is an explicit exception to the infinite horizontal terrain in ADR 0001. It retains the bounded Active Region and the background simulation. The current sandbox continues to open through its existing save path. [Active Region decision](adr/0001-infinite-world-active-region.md) · [Simulation boundary](adr/0003-bevy-free-background-sim.md) · [Save baseline](adr/0005-world-saves-store-chunk-overrides.md)

## Later milestones

1. **Persist one Planet.** Turn the chosen geometry into a Planet that can be created, saved, and reopened. Save its bounds and generation inputs alongside Chunk overrides. Check that an edited landmark survives reopening and can be found from orbit.
2. **Make two Planets worth visiting.** Start with an Oxygen- and Water-rich Planet and a smaller, metal-rich Planet with a thin Atmosphere. Give each a distinct resource layout and its own simulation state. Broaden to hot and cold Planets once their conditions make a difference worth playing.
3. **Make the first interplanetary round trip.** Lift off, travel to the second Planet, land, and return to the original landmark. Save the current destination and both Planets' changes in one World. Start by pausing a Planet's simulation while the player is away.
4. **Add Survival Mode last.** Use that round trip as the first progression goal. Add mining into an inventory, building and life support, then ship construction and supplies. Give the player a reason to bring a resource home from the second Planet.
