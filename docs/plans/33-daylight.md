# Step 33 · Light the Planet through day and night

Read [shared conventions](CONVENTIONS.md) and the [Phase 4 scope](../phase-4-plans.md). For game code consult the [Bevy version notes](BEVY-0.20-NOTES.md).

**Prerequisites** — 32.

## Goal

See the sun, dusk, stars and dawn from the same landmark.

## Implementation

1. Derive local time from completed Ticks plus a saved time offset. Suggested tuning is 6,000 Ticks per day (20 real minutes at normal speed), starting at morning. Expose a change of local time that preserves simulation Tick history.
2. In src/render/scene.rs drive sun direction, light intensity, sky colour and night stars from local time. Use a continuous transition through midnight and both horizontal Seams. Keep the lighting clock independent of heat exchange.

## Seams and tests

- Test sunrise, midnight wrap, pause, single-step and save/reload at dusk. Compare identical simulation fixtures at noon and midnight after equal Tick counts.
- Inspect the same terrain at midday, twilight and midnight in game. Verify the sun and stars are distinguishable and night terrain remains navigable.

## Done when

- [ ] Time resumes at the saved hour and visibly changes lighting without changing Cell temperatures.
