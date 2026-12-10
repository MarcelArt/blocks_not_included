# Fluid visuals are derived from Cell snapshots on the game side

The game draws sloped liquid surfaces, heights that glide between Ticks, rain, swirls, gas clouds and their drift from the Cell snapshots the sim bridge already sends: the latest one and the one before it. The simulation exports no flow, velocity or per-Tick transfer data. Gas is drawn drifting from fuller Cells toward emptier ones, because gas flow in the simulation runs down the Mass gradient. Whether a liquid Cell is Falling comes from one rule exported by `crates/sim`, so the drawing never disagrees with the simulation. We accept motion that matches the direction of flow rather than its exact grams, and in return `crates/sim` stays free of rendering concerns ([ADR 0003](0003-bevy-free-background-sim.md)) and no Chunk update grows.

## Considered Options

- **The simulation reports each Cell's net flow every Tick**: exact, but every Chunk update over the bridge grows by a vector per Cell, and every flow pass in `crates/sim` would have to record what it moved.

## Consequences

- The renderer keeps the previous snapshot of each Chunk it draws, so it can blend from one Tick to the next.
- A flow that the Mass gradient doesn't show, such as gas swapping layers by Density, isn't drawn as drift.
