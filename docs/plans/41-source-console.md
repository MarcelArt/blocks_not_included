# Step 41 · Make the Debug Console work like a Source engine console

Read [shared conventions](CONVENTIONS.md) and the [Bevy version notes](BEVY-0.20-NOTES.md). Index: [Phase 4 follow-ups](README.md#phase-4-follow-ups).

**Prerequisites**: step 38 (the console and its commands). Step 40 should land first, so font sizes are judged at the scale players see, but nothing here depends on its code.

## Goal

The console should behave like Half-Life's: a movable, resizable window with a scrolling monospace log. Each command is echoed as `] set health 50`, followed by its reply, and errors show in red. Below the log are an input line with a Submit button, Up/Down history, Tab completion and a suggestion list. The colours stay Field Atlas (paper and ink), and the text becomes Liberation Mono. The step ends at console behaviour. It adds no gameplay commands, mirrors no game log messages, and saves no history to disk (all deferred).

## Starting point

- [src/debug_panel/console.rs](../../src/debug_panel/console.rs): `HELP`, `WorkerControl` (health, temperature, time, rate, status), `Command`, and `parse(&str) -> Result<Command, &'static str>`, which only accepts `help`, `pause`, `resume`, `step`, `get NAME` and `set NAME VALUE`. It has unit tests for parsing.
- [src/debug_panel.rs](../../src/debug_panel.rs): `Console` resource (`line`, a single `output` string, one `reply` receiver, `opened`). It is inserted fresh on `OnEnter(Session::Open)` in `DebugPanelPlugin`. `draw_console` draws an `egui::Window` anchored at the top centre that can't be moved or resized. The window holds the help text, a singleline field, the latest output and "Esc closes the console". A new submission drops any reply still pending (`console.reply = None`).
- [src/input_policy.rs](../../src/input_policy.rs): `toggle_panels` opens the console when `Action::Console` (default Backquote, rebindable in Settings) is pressed and no panel is open. Only Esc closes it, through `apply_input_policy`.
- [src/menu/atlas.rs](../../src/menu/atlas.rs): `style` installs `LiberationSerif-Bold.ttf` for headings only. egui's built-in monospace font is used everywhere else (e.g. the hotbar key digits in [src/tools/slots.rs](../../src/tools/slots.rs)).
- [tests/sessions.rs](../../tests/sessions.rs): the Sandbox controls test already taps Backquote and checks `InputPolicy::panel == Some(InputPanel::Console)`.

Files to create: `assets/fonts/LiberationMono-Regular.ttf`, copied from `/usr/share/fonts/liberation/LiberationMono-Regular.ttf`. It is covered by the existing `assets/fonts/Liberation-LICENSE.txt`; check that the copied file's version matches the licence text.
Files to modify: `src/debug_panel/console.rs`, `src/debug_panel.rs`, `src/input_policy.rs`, `src/menu/atlas.rs`, `tests/sessions.rs`.

## Design

1. **Monospace font** (`atlas::style`). Register `"Liberation Mono"` from `include_bytes!("../../assets/fonts/LiberationMono-Regular.ttf")` and insert it first in the `egui::FontFamily::Monospace` list. Set the `TextStyle::Monospace` size to 14 points. Every monospace text in the game then uses Liberation Mono, including the hotbar key digits.

2. **Command table and parsing** (`console.rs`). Replace the free-form `HELP` with a table that `help`, `cmdlist`, `find` and completion all read, so they can't disagree:

   ```rust
   pub(super) struct CommandInfo {
       pub name: &'static str,
       /// Shown by `help`, `cmdlist` and `find`, e.g. "health [0–100]".
       pub usage: &'static str,
       pub about: &'static str,
   }

   pub(super) const COMMANDS: &[CommandInfo] = &[
       // help, cmdlist, find, clear, pause, resume, step, get, set,
       // health, temperature, gravity, time, rate
   ];

   /// The values that `get`, `set` and the Source form read and write.
   pub(super) const VARIABLES: [&str; 5] = ["health", "temperature", "gravity", "time", "rate"];
   ```

   Add `Command::Clear` and `Command::List(Option<String>)` (for `cmdlist`, and for `find TEXT`), and keep the existing variants. Add `pub(super) fn matching(filter: Option<&str>) -> impl Iterator<Item = &'static CommandInfo>`: every command for `None`, otherwise those whose name or `about` contains the text, ignoring case. In `parse`, treat `[variable]` as `get variable` and `[variable, value]` as `set variable value`, so `gravity 12` and `gravity` work alongside `set gravity 12` and `get gravity`. Ranges, units and the reject-without-change rules stay exactly as step 38 set them. `Err` now carries a short message for that command, e.g. `"health takes 0–100 (whole HP)"`, instead of the whole help text.

3. **Console state that tests can reach** (`console.rs`, new `ConsoleState`). Move everything that isn't drawing out of `draw_console`, so it can be unit-tested:

   ```rust
   #[derive(Clone, Copy, Debug, PartialEq, Eq)]
   pub(super) enum LineKind { Echo, Reply, Error }

   #[derive(Default)]
   pub(super) struct ConsoleState {
       pub line: String,
       log: VecDeque<(LineKind, String)>,   // at most LOG_LINES = 1,000; oldest dropped
       history: Vec<String>,                // at most HISTORY = 100; no consecutive duplicates
       recall: Option<usize>,               // where Up/Down is in `history`
   }

   impl ConsoleState {
       /// Echoes `] line`, records it in history and returns what to run. An empty line does
       /// nothing.
       pub fn submit(&mut self) -> Option<Result<Command, String>>;
       pub fn print(&mut self, kind: LineKind, text: impl Into<String>);
       pub fn clear(&mut self);
       /// Up: the previous entry, starting from the newest. Down: the next one; past the newest,
       /// back to an empty line.
       pub fn recall_older(&mut self);
       pub fn recall_newer(&mut self);
       /// Up to 8 commands (or variables after `get `/`set `) that start with the word being typed.
       pub fn suggestions(&self) -> Vec<&'static CommandInfo>;
       /// Tab: completes to the only suggestion plus a space, or to the suggestions' longest
       /// common prefix.
       pub fn complete(&mut self);
       pub fn log(&self) -> impl Iterator<Item = &(LineKind, String)>;
   }
   ```

   Make `Console` in `debug_panel.rs` hold `state: ConsoleState`, `replies: VecDeque<Receiver<String>>` and `opened`. Initialize it once with `init_resource` in `DebugPanelPlugin::build`, and remove its insertion on `OnEnter(Session::Open)`, so the log and history last for the app run. Poll `replies` in order and print each answer as `Reply`, so a second command no longer discards the first one's answer.

4. **Window** (`draw_console`). Use `egui::Window::new("Debug Console")` with `.resizable(true)` and no `.anchor` (anchored windows can't be moved). Give it `.default_rect` at 5% from the top-left of `viewport_rect()`, 60% wide and 50% tall, and a minimum of 320 × 180 points. egui keeps a moved or resized window's rectangle in its memory for the app run, so reopening restores it. Inside, from top to bottom:
   - a `ScrollArea::vertical().stick_to_bottom(true)` filling the space above the input. Each log line is a monospace `Label`: `Echo` in weak ink, `Reply` in ink, `Error` in `ui.visuals().error_fg_color`;
   - a row with `TextEdit::singleline(&mut state.line).font(TextStyle::Monospace)`, filling the width, and a `Submit` button. Enter or Submit runs `submit()`;
   - while the field has focus and `suggestions()` isn't empty, an `egui::Area` (`Order::Foreground`) just below the field. It lists each suggestion's `usage` and `about`, and clicking one puts it in the line.

   Use `ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp))` (and `ArrowDown`, `Tab`) before drawing the field, so egui doesn't also move the text cursor or focus. Keep the field focused after submitting, as step 38 does.

5. **Running a command.** As in `draw_console` today, but writing to the log. `Clear` empties the log. `List(filter)` prints one `Reply` line per `CommandInfo` that `matching(filter)` returns. `Help` prints the usage of every command. A parse error prints `Error`. A worker command queues its reply receiver.

6. **The console key closes it too** (`toggle_panels` in `src/input_policy.rs`). Add a branch: when `policy.panel == Some(InputPanel::Console)` and `actions.shortcut_pressed(Action::Console, …)`, set `policy.panel = None`. This branch must not require `!wants_any_keyboard_input()`, since the field holds keyboard focus. `draw_console` doesn't run on a frame when the panel is closed, so the backquote character never reaches the field. Esc keeps closing it.

## Tests

Unit tests in `src/debug_panel/console.rs` (`Command` and `ConsoleState` are `pub(super)`). Run with `cargo test -p blocks_not_included --lib console`.

- **Parsing** (extend `reads_writes_and_clock_commands_use_the_units_in_help`): `gravity 12.5` → `Gravity(Some(12.5))`; `gravity` → `Gravity(None)`; `health 0` → `Worker(Health(Some(0)))`; `time 23:59` → `Worker(Time(Some(1439)))`; `clear` → `Clear`; `cmdlist` → `List(None)`; `find temp` → `List(Some("temp"))`. The old `get`/`set` forms still parse.
- **Rejection** (extend `commands_reject_bad_values_and_extra_arguments`): `health 101`, `gravity -1`, `rate inf`, `time 24:00`, `health 1 2`, `fish` and `find` with no text are `Err`.
- **History** (new): submit `a`, `b`, `b`, `c`. Then Up, Up, Up shows `c`, `b`, `a` (the repeated `b` is stored once); Down, Down, Down shows `b`, `c` and then an empty line. An empty submit records nothing.
- **Log** (new): `submit()` on `set health 50` echoes `(Echo, "] set health 50")`. 1,001 prints keep the newest 1,000. `clear()` empties it.
- **Completion** (new): line `he` suggests `health` and `help`, and Tab leaves `he` unchanged (the common prefix). `hea` + Tab gives `health `. `set te` + Tab gives `set temperature `. `zz` has no suggestions, and Tab leaves it as it is.
- **find** (new): `matching(Some("TEMP"))` includes `temperature`, so matching ignores case. `matching(Some("zzz"))` is empty, and `matching(None)` yields every entry of `COMMANDS`.

`tests/sessions.rs` (new test `the_console_key_opens_and_closes_the_console`). Use `session_app()` and `open(&mut app, new_world(None))`. `tap(&mut app, KeyCode::Backquote)` → panel is `Some(InputPanel::Console)`; tap again → `None`; tap again, then `tap(&mut app, KeyCode::Escape)` → `None` and `play(&app)` is still `Some(Play::Running)` (Esc closed the console, not the World). Run with `cargo test --test sessions console`.

Manual checks (`cargo run`, open a World, press `` ` ``):

1. The console opens at the top left, about 60% × 50% of the screen, in Field Atlas colours with monospace text. Drag it and resize it, then close and reopen it: it comes back where you left it. Leave the World and open another: the log and history are still there.
2. Type `set health 50`, then Enter: the log shows `] set health 50`, then `50 HP`. Type `health` and press Submit: it prints `50 HP`. Type `health 500`: a red error line appears and health is unchanged.
3. Type `te`: a list shows `temperature [0–10000]`. Press Tab: the line becomes `temperature `. Press Up twice: the earlier commands come back in order.
4. `cmdlist` lists every command, `find time` lists `time`, and `clear` empties the log.
5. Press `` ` `` while typing: the console closes, and no backquote is left in the line when it reopens.

## Done when

- [x] The console is a movable, resizable Field Atlas window with a Liberation Mono scrollback log, echoed commands, red errors, Submit, history, Tab completion and suggestions.
- [x] `cmdlist`, `find`, `clear` and the Source forms (`gravity 12`, `gravity`) work, and `get`/`set` still do.
- [x] The log and history last for the app run, and the console key toggles the console in both directions.
- [x] The tests above pass; `cargo test --workspace` and `cargo clippy --workspace --all-targets` are clean.

## Results

Checked in the real game with a temporary harness, since removed. It used scratch XDG folders, opened a Sandbox World, typed through `KeyboardInput` messages, clicked and dragged through `WindowEvent`s, and took screenshots at 1280 × 720:

1. The console opens at (64, 36) points, 768 × 360, in paper and ink with a Liberation Mono log. Dragging the title bar moved it, the right edge narrowed it by 250 points and the corner grew it; the line and Submit reflow. Closed and reopened, it came back where it was moved. In the next World the log was still there (the history is kept in the same resource, and its unit tests cover it).
2. `set health 50` echoed `] set health 50` in weak ink, then `50 HP`. `health` with Submit clicked printed `50 HP`. `health 500` printed `health takes 0–100 (whole HP)` in red.
3. `te` listed `temperature [0–10000]` with its description under the line; Tab made it `temperature `; Up twice brought back the earlier commands, newest first.
4. `cmdlist` listed every command, `find time` listed `time` (and `get`, whose description names time), `help` listed every usage, and `clear` emptied the log.
5. With `abc` typed, the console key closed the console; reopened, the line read `abc`, with no backquote.

Differences from the plan:

- egui moves focus on Tab when its pass begins, before any widget runs, so `consume_key` alone can't stop Tab from leaving the line. The line also uses `TextEdit::lock_focus(true)`; a single-line field doesn't insert a tab character.
- A click on a suggestion takes focus from the line while the line is drawn, before the list is. The list therefore shows when the line had focus at the start of the frame or has it after, and choosing a suggestion gives the focus back.
- The suggestion list and `cmdlist` share one format, `CommandInfo::described`. `help` prints every usage on one wrapped line, then a hint about `cmdlist` and `find`. `find` with several words searches for them together (`find local time`), and a search with no match says so.
- Changing the line by Up, Down, Tab or a suggestion puts the text cursor at its end.
- egui keeps the window's position and size for one World, not for the app run as the design above says: each World's camera spawns with `PrimaryEguiContext`, which brings a new egui context. The log and history are the game's own and do last for the app run.

Every Debug Console command still goes through the existing worker messages; nothing in `crates/sim` changed. The console key closes the console even when it is rebound to a letter, so a Console binding on a letter key can't be typed in the console. Its default, Backquote, isn't affected.
