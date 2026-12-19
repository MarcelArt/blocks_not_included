# Blocks Not Included

A first-person voxel sandbox. Every Cell of matter in it is physically simulated: heat, gas, liquid and Phase Transitions, in the spirit of Oxygen Not Included.

## Language

### Matter

**Cell**:
A 1 m cube of the world grid together with the matter in it. Every Cell holds exactly one Element, with a Mass and a temperature.
_Avoid_: voxel, block, tile

**Element**:
A kind of matter with fixed physical properties and exactly one Phase, e.g. Oxygen, Water or Granite.
_Avoid_: material, substance, block type

**Phase**:
Whether an Element is a solid, a liquid, a gas or vacuum. Ice, Water and Steam are three distinct Elements, not one Element in three Phases. Vacuum is the only Element in the vacuum Phase.
_Avoid_: state

**Vacuum**:
The Element of a Cell that contains no matter. It always has zero Mass. A neighbouring gas or liquid can move part of its Mass into a Vacuum Cell, which then becomes that Element.
_Avoid_: air, empty, nothing

**Mass**:
How much of its Element a Cell holds. The smallest amount of matter is one gram. For a gas, Mass is also the Cell's pressure.
_Avoid_: amount, quantity, density

**Density**:
A fixed property of each Element that decides which Element sinks beneath another, and how much Mass a full liquid Cell holds. It never depends on how much Mass a Cell currently holds.
_Avoid_: weight, heaviness

**Capacity**:
The most Mass one liquid Cell holds: its Element's Density × 1 m³, so 1,000,000 g for Water. A liquid Cell can briefly hold more after a Phase Transition or when a placed solid displaces liquid into it. Liquid flow carries the excess away as space becomes available.
_Avoid_: max mass, volume

**Viscosity**:
A fixed property of each liquid Element that decides how slowly it spreads sideways and how thick a layer it leaves when it stops. It never changes how fast a liquid falls.
_Avoid_: thickness, flow rate

**Loose**:
A property of some solid Elements, such as Sand: a Cell of a Loose Element is not held in place, so it falls whenever the Cell below it holds gas, Vacuum or a liquid less dense than it. It never slides sideways.
_Avoid_: granular, unstable, gravity block

**Falling**:
A liquid Cell, or a Cell of a Loose solid, is Falling when its matter can move into, or sink through, the Cell directly below it.
_Avoid_: dropping, pouring

**Phase Transition**:
One Element becoming a different Element when its temperature crosses a threshold that Element defines, e.g. Water above 100 °C becomes Steam. An Element that defines no threshold never transitions.
_Avoid_: state change, phase change

**Displacement**:
A gas or liquid moving part of its Mass into a neighbouring Cell of a different gas, once that gas has left entirely for one of its own neighbours holding the same gas, or for Vacuum. It happens only from a Cell holding more Mass, and never when the displaced gas has nowhere to go.
_Avoid_: pushing aside, shoving

**Clearing**:
Emptying one Cell of its gas or liquid for a player action, such as placing a solid or exhaling. The fluid merges into a neighbour holding the same Element or Vacuum, or else each Cell along a short line of neighbouring fluid Cells takes the place of the next until the last one merges. It keeps every gram, and fails only when the fluid is sealed in with nowhere to merge.
_Avoid_: compaction, making room, overpressure (the refusal message, not the operation)

### World

**World**:
A named playthrough that holds the player's progress and the places they can explore. Worlds that begin with the same terrain change independently.

**Game Mode**:
The rules chosen when creating a World. In Sandbox the player shapes Cells with god tools. In Survival the player must breathe, maintain body temperature and gather the Mass they place.

**Inventory**:
The 36 slots in which a Survival player carries matter: the nine of the Hotbar and 27 for storage. Each occupied slot holds one Element with a Mass and temperature.

**Hotbar**:
The nine selections the player can reach with keys 1–9. In Survival they are the first nine Inventory slots, so a stack moved out of them is no longer on a key. In Sandbox the player fills them from the Element palette.

**World Seed**:
The value that determines a World's initial generation under a given set of rules. The same World Seed can be used to create multiple Worlds.

**Planet**:
A body within a World that the player can visit and explore. Each Planet has its own size, terrain, resources, and local conditions such as temperature and atmosphere.

**Seam**:
Where two opposite edges of a Planet meet, along x or along z. Walking off one edge brings the player back onto the other, with no break in the ground.
_Avoid_: edge, border, wrap line

**Chunk**:
A fixed-size cube of Cells. It is the unit in which the world is generated, loaded and simulated.

**Canonical Address**:
The one position of a Cell or Chunk whose x and z lie within its Planet, from 0 up to the Planet's size. Positions whole laps away along x or z name the same Cell or Chunk.
_Avoid_: true position, real coordinates, wrapped position

**Active Region**:
The box of Chunks around the player that is simulated. Its boundary is sealed and insulated, so no Mass or heat crosses into a Dormant Chunk.
_Avoid_: simulation bubble, sim radius, loaded area

**Focus**:
The Cell the Active Region is centred on, normally the player's. The Active Region follows it with hysteresis, so small moves back and forth don't shift the box.
_Avoid_: centre, anchor, camera

**Dormant Chunk**:
A Chunk outside the Active Region. Its time is stopped, and when it rejoins the Active Region it resumes exactly as it was left.
_Avoid_: frozen chunk, sleeping chunk, unloaded chunk

**Settled Chunk**:
A Chunk inside the Active Region in which nothing changed during the last Tick. It skips work until something nearby changes. Unlike a Dormant Chunk, its time keeps running.
_Avoid_: quiet chunk, idle chunk

**Atmosphere**:
The gas above the terrain. It is made of ordinary gas Cells and simulated like any other. Gas that rises to the top of the world gathers under its sealed ceiling: none leaves the world.
_Avoid_: air, sky, ambient

**Biome**:
A region of a Planet's surface with its own ground Elements and starting temperatures, e.g. Temperate grassland, hot Desert or frozen Tundra. Neighbouring Biomes blend into each other at their borders.
_Avoid_: zone, climate, area

### Simulation

**Tick**:
One step of the simulation on its fixed clock. Ticks are independent of the frame rate.
_Avoid_: frame, update

**Edit**:
A change the player makes to one Cell with a god tool (place, dig, or shift temperature). It applies as soon as no phenomenon is moving matter: between Ticks, or partway through one. Edits are the named exception to Mass conservation.

**Overlay**:
A view the player can toggle that colours Cells by a single property (Element, temperature or Mass) in place of their normal appearance.
_Avoid_: lens, vision mode
