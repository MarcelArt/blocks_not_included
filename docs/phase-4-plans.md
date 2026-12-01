## Day/Night Cycle
- Day time sky has sun
- Night time sky has stars
## UI Improvement
- Use `huashu-design` skill to make a better game ui
- Use `imagegen` skill if necessary to make game assets
## Debug Console
- Set player health
- Set player temperature
- Set gravity
- Set time
- Set tick rate
- and others that might be useful
## Survival Mode Prototype
- Player inhales oxygen and exhales carbon dioxide (emit carbon dioxide on head level)
- Player has temperature too and will exchange heat with surrounding (solid block they standing on, water and gas block they are immersed with) 
- Inventory system
- Player can dig solid block, when broke all of the mass into inventory (one inventory cell contain one item/block with mass as the amount)
- Time to dig are based on block hardness
- Player can place block and can set amount of mass to be placed (has min and max mass)
- 1-9 keys to select item/block
## Sandbox Mode Rework
- Make it similar to minecraft's creative mode, left click dig, right click place block
- Move the heat brush into a different key

## Implementation sequence

Phase 4 starts on the wrapped Planet delivered by step 31. Both Game Modes are chosen during World creation. The day/night cycle affects lighting only. Ordinary six-face flow continues between player actions. The player interactions and temporary liquid overflow are specified below. Numeric gameplay values in the steps are initial tuning proposals.

- [32 · Choose a Game Mode at World creation](plans/32-world-modes.md)
- [33 · Light the Planet through day and night](plans/33-daylight.md)
- [34 · Move matter displaced by player actions](plans/34-player-displacement.md)
- [35 · Breathe, exchange heat and respawn](plans/35-survival-physiology.md)
- [36 · Dig, carry and place solid matter](plans/36-survival-inventory.md)
- [37 · Connect the hotbar, palette and tool controls](plans/37-mode-controls.md)
- [38 · Control play through the Debug Console](plans/38-debug-console.md)
- [39 · Redesign the complete game interface](plans/39-phase-four-interface.md)
