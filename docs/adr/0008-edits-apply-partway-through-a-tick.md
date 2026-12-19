# Edits apply partway through a Tick

A Tick takes about half of its 200 ms on its own and longer when the game's threads compete, so an Edit that waited for the Tick in progress reached the screen 100–200 ms late. The simulation thread now runs each Tick as a fixed sequence of stages and, between two stages, applies the Edits and placements that have arrived and sends the game the Chunks they changed. No stage is ever interrupted: each one plans from the state at its own start and conserves Mass, so between two stages the simulation is in a valid state, and an Edit there is the same kind of change as one between Ticks. This amends [ADR 0003](0003-bevy-free-background-sim.md), which applied Edits only between Ticks.

## Considered Options

- **A cheaper Tick only.** It helps everything, but an Edit still waits for whatever Tick is running, and a busier world brings the wait back.
- **Drawing Edits on the game side before the simulation applies them.** Instant for Sandbox Edits, but a Tick finished just before the Edit applies would briefly undo it on screen, and Survival placements can be refused.
- **Sending the game only the Cells an Edit changed, or every Chunk changed so far in the Tick.** The first needs the simulation to list what every command changed. The second makes the game mesh most of the Active Region twice per Tick.

## Consequences

- `Simulation::tick` gives the same result as before for the same state and Tick count. Which stage an Edit lands in depends on when it arrives, just as which Tick it lands in did.
- Only commands that change Cells, the player's Inventory, or the bridge's own records apply mid-Tick. A capture, a freeze, a change of rules or of the clock waits for the Tick to end, and holds back every command sent after it, so a capture still holds every Edit sent before it and none after. The focus is recorded mid-Tick, and the Active Region moves once the Tick ends.
- The game receives the edited Chunk as it stands mid-Tick, partly ahead of its neighbours for less than one Tick. Gas or Sand crossing its border in the stages already run can show on both sides of it, or on neither, until the Tick's own update arrives.
