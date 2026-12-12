//! The Debug Console's commands, and everything it keeps apart from drawing: its log, the
//! history of what was submitted, and completion. `draw_console` draws it and runs what
//! [`ConsoleState::submit`] parses.

use std::collections::VecDeque;

/// A command, as `help`, `cmdlist`, `find` and completion list it.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct CommandInfo {
    pub name: &'static str,
    /// Shown by `help`, `cmdlist` and `find`, e.g. "health [0–100]".
    pub usage: &'static str,
    pub about: &'static str,
}

impl CommandInfo {
    /// The command's usage and what it does, aligned for the monospace log.
    pub fn described(&self) -> String {
        format!("{:<22} {}", self.usage, self.about)
    }
}

const fn info(name: &'static str, usage: &'static str, about: &'static str) -> CommandInfo {
    CommandInfo { name, usage, about }
}

/// Every command, in the order `help` and `cmdlist` list them.
pub(super) const COMMANDS: &[CommandInfo] = &[
    info("help", "help", "Show how to use every command"),
    info("cmdlist", "cmdlist", "List every command and what it does"),
    info(
        "find",
        "find TEXT",
        "List the commands whose name or description contains TEXT",
    ),
    info("clear", "clear", "Empty the console's log"),
    info("pause", "pause", "Stop the simulation's clock"),
    info("resume", "resume", "Start the simulation's clock again"),
    info("step", "step", "Run one Tick while the clock is stopped"),
    info(
        "get",
        "get NAME",
        "Show a variable: health, temperature, gravity, time, rate, glide, rain, slopes, swirls, \
         clouds, cloud_distance or fog",
    ),
    info(
        "set",
        "set NAME VALUE",
        "Change a variable, e.g. set health 50",
    ),
    info(
        "health",
        "health [0–100]",
        "The player's health, in whole HP",
    ),
    info(
        "temperature",
        "temperature [0–10000]",
        "The player's body temperature, in K",
    ),
    info("gravity", "gravity [0–100]", "Gravity, in m/s²"),
    info("time", "time [HH:MM]", "The local time of day, 00:00–23:59"),
    info(
        "rate",
        "rate [0.1–100]",
        "The simulation's target Ticks per second",
    ),
    info(
        "glide",
        "glide [0|1]",
        "Whether liquid surfaces glide between Ticks",
    ),
    info(
        "rain",
        "rain [0|1]",
        "Whether Falling liquid is drawn as rain, or as boxes",
    ),
    info(
        "slopes",
        "slopes [0|1]",
        "Whether liquid surfaces slope between Cells",
    ),
    info(
        "swirls",
        "swirls [0|1]",
        "Whether swirls churn where liquid spills and lands",
    ),
    info("clouds", "clouds [0|1]", "Whether gases are drawn as clouds"),
    info(
        "cloud_distance",
        "cloud_distance [16–192]",
        "How far clouds are drawn, in m",
    ),
    info(
        "fog",
        "fog [0|1]",
        "Whether the view fogs in the fluid the eyes are in",
    ),
];

/// The values that `get`, `set` and the Source form read and write.
pub(super) const VARIABLES: [&str; 12] = [
    "health",
    "temperature",
    "gravity",
    "time",
    "rate",
    "glide",
    "rain",
    "slopes",
    "swirls",
    "clouds",
    "cloud_distance",
    "fog",
];

/// The commands whose name or description contains `filter`, ignoring case; every command for
/// `None`.
pub(super) fn matching(filter: Option<&str>) -> impl Iterator<Item = &'static CommandInfo> {
    let filter = filter.map(str::to_lowercase);
    COMMANDS.iter().filter(move |command| {
        filter.as_ref().is_none_or(|text| {
            command.name.to_lowercase().contains(text)
                || command.about.to_lowercase().contains(text)
        })
    })
}

/// What the simulation's worker reads and writes for the console.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WorkerControl {
    Health(Option<u32>),
    Temperature(Option<f32>),
    Time(Option<u32>),
    Rate(Option<f64>),
    Status,
}

/// Which fluid effects are drawn, read and written on the game's side.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum FluidControl {
    Glide(Option<bool>),
    Rain(Option<bool>),
    Slopes(Option<bool>),
    Swirls(Option<bool>),
    Clouds(Option<bool>),
    /// In metres.
    CloudDistance(Option<f32>),
    Fog(Option<bool>),
}

#[derive(Debug, PartialEq)]
pub(super) enum Command {
    Help,
    /// `cmdlist`, or `find TEXT`: the commands that [`matching`] returns.
    List(Option<String>),
    Clear,
    Pause,
    Resume,
    Step,
    Gravity(Option<f32>),
    Fluid(FluidControl),
    Worker(WorkerControl),
}

/// What `name` takes, for when it is given the wrong arguments.
fn wrong_use(name: &str) -> String {
    match name {
        "health" => "health takes 0–100 (whole HP)".into(),
        "temperature" => "temperature takes 0–10000 (K)".into(),
        "gravity" => "gravity takes 0–100 (m/s²)".into(),
        "time" => "time takes HH:MM, from 00:00 to 23:59".into(),
        "rate" => "rate takes 0.1–100 (Ticks per second)".into(),
        "glide" => "glide takes 0 or 1".into(),
        "rain" => "rain takes 0 or 1".into(),
        "slopes" => "slopes takes 0 or 1".into(),
        "swirls" => "swirls takes 0 or 1".into(),
        "clouds" => "clouds takes 0 or 1".into(),
        "cloud_distance" => "cloud_distance takes 16–192 (m)".into(),
        "fog" => "fog takes 0 or 1".into(),
        _ => match COMMANDS.iter().find(|command| command.name == name) {
            Some(command) => format!("Usage: {}", command.usage),
            None => format!("Unknown command \"{name}\". Type help, or find TEXT"),
        },
    }
}

pub(super) fn parse(line: &str) -> Result<Command, String> {
    use Command::*;
    use FluidControl::*;
    use WorkerControl::*;
    let words: Vec<_> = line.split_whitespace().collect();
    let (name, value) = match words.as_slice() {
        [] => return Err("Type help to see the commands".into()),
        ["help"] => return Ok(Help),
        ["cmdlist"] => return Ok(List(None)),
        ["find", text @ ..] if !text.is_empty() => return Ok(List(Some(text.join(" ")))),
        ["clear"] => return Ok(Clear),
        ["pause"] => return Ok(Pause),
        ["resume"] => return Ok(Resume),
        ["step"] => return Ok(Step),
        ["get", name] => (*name, None),
        ["set", name, value] => (*name, Some(*value)),
        // The Source form: `gravity` reads it, `gravity 12` writes it.
        [name] if VARIABLES.contains(name) => (*name, None),
        [name, value] if VARIABLES.contains(name) => (*name, Some(*value)),
        [name, ..] => return Err(wrong_use(name)),
    };
    Ok(match name {
        "health" => Worker(Health(read(name, value, |v| number(v, 0..=100))?)),
        "temperature" => Worker(Temperature(read(name, value, |v| {
            number(v, 0.0..=10000.0)
        })?)),
        "gravity" => Gravity(read(name, value, |v| number(v, 0.0..=100.0))?),
        "rate" => Worker(Rate(read(name, value, |v| number(v, 0.1..=100.0))?)),
        "time" => Worker(Time(read(name, value, clock_time)?)),
        "glide" => Fluid(Glide(read(name, value, switch)?)),
        "rain" => Fluid(Rain(read(name, value, switch)?)),
        "slopes" => Fluid(Slopes(read(name, value, switch)?)),
        "swirls" => Fluid(Swirls(read(name, value, switch)?)),
        "clouds" => Fluid(Clouds(read(name, value, switch)?)),
        "cloud_distance" => Fluid(CloudDistance(read(name, value, |v| {
            number(v, 16.0..=192.0)
        })?)),
        "fog" => Fluid(Fog(read(name, value, switch)?)),
        _ => {
            return Err(format!(
                "\"{name}\" isn't a variable. The variables are {}",
                VARIABLES.join(", ")
            ));
        }
    })
}

/// `value`, if there is one, as `read_one` reads it; what `name` takes if it can't.
fn read<T>(
    name: &str,
    value: Option<&str>,
    read_one: impl FnOnce(&str) -> Option<T>,
) -> Result<Option<T>, String> {
    value
        .map(|v| read_one(v).ok_or_else(|| wrong_use(name)))
        .transpose()
}

fn number<T: std::str::FromStr + PartialOrd>(
    value: &str,
    range: std::ops::RangeInclusive<T>,
) -> Option<T> {
    value.parse().ok().filter(|n| range.contains(n))
}

/// On or off, from "1" or "on", or "0" or "off".
fn switch(value: &str) -> Option<bool> {
    match value {
        "1" | "on" => Some(true),
        "0" | "off" => Some(false),
        _ => None,
    }
}

/// Minutes since midnight, from "HH:MM".
fn clock_time(value: &str) -> Option<u32> {
    let (h, m) = value.split_once(':')?;
    if h.len() != 2 || m.len() != 2 || !h.bytes().chain(m.bytes()).all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some(number(h, 0..=23u32)? * 60 + number(m, 0..=59u32)?)
}

/// How many lines the log keeps; the oldest go first.
pub(super) const LOG_LINES: usize = 1_000;
/// How many submitted lines Up and Down can bring back.
const HISTORY: usize = 100;
/// How many suggestions show under the line.
const SUGGESTIONS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LineKind {
    /// A submitted line, as `] line`.
    Echo,
    Reply,
    Error,
}

/// The console apart from drawing: the line being typed, the log, and the history that Up and
/// Down walk.
#[derive(Default)]
pub(super) struct ConsoleState {
    pub line: String,
    log: VecDeque<(LineKind, String)>,
    /// Oldest first, with no entry twice in a row.
    history: Vec<String>,
    /// Where Up and Down are in `history`; `None` past the newest entry.
    recall: Option<usize>,
}

impl ConsoleState {
    /// Echoes `] line`, records it in history and returns what to run. An empty line does
    /// nothing.
    pub fn submit(&mut self) -> Option<Result<Command, String>> {
        let line = std::mem::take(&mut self.line);
        self.recall = None;
        let line = line.trim();
        if line.is_empty() {
            return None;
        }
        self.print(LineKind::Echo, format!("] {line}"));
        if self.history.last().is_none_or(|last| last != line) {
            if self.history.len() == HISTORY {
                self.history.remove(0);
            }
            self.history.push(line.to_owned());
        }
        Some(parse(line))
    }

    pub fn print(&mut self, kind: LineKind, text: impl Into<String>) {
        if self.log.len() == LOG_LINES {
            self.log.pop_front();
        }
        self.log.push_back((kind, text.into()));
    }

    pub fn clear(&mut self) {
        self.log.clear();
    }

    /// Up: the previous entry, starting from the newest. Down: the next one; past the newest,
    /// back to an empty line.
    pub fn recall_older(&mut self) {
        let Some(newest) = self.history.len().checked_sub(1) else {
            return;
        };
        let index = self.recall.map_or(newest, |index| index.saturating_sub(1));
        self.recall = Some(index);
        self.line.clone_from(&self.history[index]);
    }

    pub fn recall_newer(&mut self) {
        let Some(index) = self.recall else { return };
        self.recall = Some(index + 1).filter(|&next| next < self.history.len());
        match self.recall {
            Some(next) => self.line.clone_from(&self.history[next]),
            None => self.line.clear(),
        }
    }

    /// Up to 8 commands (or variables after `get `/`set `) that start with the word being typed.
    pub fn suggestions(&self) -> Vec<&'static CommandInfo> {
        self.candidates().take(SUGGESTIONS).collect()
    }

    /// Tab: completes to the only suggestion plus a space, or to the suggestions' longest
    /// common prefix.
    pub fn complete(&mut self) {
        let candidates: Vec<_> = self.candidates().collect();
        match candidates.as_slice() {
            [] => {}
            [only] => self.choose(only),
            [first, rest @ ..] => {
                let common = rest.iter().fold(first.name, |common, command| {
                    let shared = common
                        .bytes()
                        .zip(command.name.bytes())
                        .take_while(|(a, b)| a == b)
                        .count();
                    &common[..shared]
                });
                self.line = self.with_word(common);
            }
        }
    }

    /// Puts `command` in place of the word being typed, followed by a space.
    pub fn choose(&mut self, command: &CommandInfo) {
        self.line = self.with_word(command.name) + " ";
    }

    pub fn log(&self) -> impl Iterator<Item = &(LineKind, String)> {
        self.log.iter()
    }

    /// The word being typed, and the command before it when it is a variable after `get` or
    /// `set`. `None` when nothing is being typed that completion could finish.
    fn word(&self) -> Option<(Option<&str>, &str)> {
        let words: Vec<_> = self.line.split_whitespace().collect();
        let typing = !self.line.ends_with(char::is_whitespace);
        match (words.as_slice(), typing) {
            ([word], true) => Some((None, word)),
            ([command @ ("get" | "set")], false) => Some((Some(command), "")),
            ([command @ ("get" | "set"), word], true) => Some((Some(command), word)),
            _ => None,
        }
    }

    /// Every command, or variable after `get`/`set`, that starts with the word being typed.
    fn candidates(&self) -> impl Iterator<Item = &'static CommandInfo> + '_ {
        let word = self.word();
        COMMANDS.iter().filter(move |command| {
            word.is_some_and(|(before, word)| {
                command.name.starts_with(word)
                    && (before.is_none() || VARIABLES.contains(&command.name))
            })
        })
    }

    /// The line with `word` in place of the word being typed.
    fn with_word(&self, word: &str) -> String {
        match self.word() {
            Some((Some(command), _)) => format!("{command} {word}"),
            _ => word.to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_writes_and_clock_commands_use_the_units_in_help() {
        use Command::*;
        use WorkerControl::*;
        for (line, expected) in [
            ("help", Help),
            ("pause", Pause),
            ("resume", Resume),
            ("step", Step),
            ("set health 0", Worker(Health(Some(0)))),
            ("get rate", Worker(Rate(None))),
            ("set temperature 310.5", Worker(Temperature(Some(310.5)))),
            ("set gravity 12.5", Gravity(Some(12.5))),
            ("set time 23:59", Worker(Time(Some(1439)))),
            // The Source forms: a variable alone reads it, with a value it writes it.
            ("gravity 12.5", Gravity(Some(12.5))),
            ("gravity", Gravity(None)),
            ("health 0", Worker(Health(Some(0)))),
            // 23 × 60 + 59 = 1,439 minutes.
            ("time 23:59", Worker(Time(Some(1439)))),
            ("clear", Clear),
            ("cmdlist", List(None)),
            ("find temp", List(Some("temp".into()))),
        ] {
            assert_eq!(parse(line), Ok(expected), "{line}");
        }
    }

    #[test]
    fn commands_reject_bad_values_and_extra_arguments() {
        for line in [
            "set health 101",
            "set temperature NaN",
            "set gravity -1",
            "set rate inf",
            "set time 24:00",
            "step now",
            "get fish",
            "health 101",
            "gravity -1",
            "rate inf",
            "time 24:00",
            "health 1 2",
            "fish",
            "find",
        ] {
            assert!(parse(line).is_err(), "{line}");
        }
    }

    #[test]
    fn glide_reads_and_sets_0_or_1() {
        use Command::Fluid;
        use FluidControl::Glide;
        assert_eq!(parse("glide"), Ok(Fluid(Glide(None))));
        assert_eq!(parse("get glide"), Ok(Fluid(Glide(None))));
        assert_eq!(parse("glide 0"), Ok(Fluid(Glide(Some(false)))));
        assert_eq!(parse("glide 1"), Ok(Fluid(Glide(Some(true)))));
        assert_eq!(parse("glide off"), Ok(Fluid(Glide(Some(false)))));
        assert_eq!(parse("set glide on"), Ok(Fluid(Glide(Some(true)))));
        assert_eq!(parse("glide 2"), Err("glide takes 0 or 1".into()));
    }

    #[test]
    fn rain_reads_and_sets_0_or_1() {
        use Command::Fluid;
        use FluidControl::Rain;
        assert_eq!(parse("rain"), Ok(Fluid(Rain(None))));
        assert_eq!(parse("get rain"), Ok(Fluid(Rain(None))));
        assert_eq!(parse("rain 0"), Ok(Fluid(Rain(Some(false)))));
        assert_eq!(parse("rain 1"), Ok(Fluid(Rain(Some(true)))));
        assert_eq!(parse("set rain off"), Ok(Fluid(Rain(Some(false)))));
        assert_eq!(parse("rain 2"), Err("rain takes 0 or 1".into()));
    }

    #[test]
    fn slopes_reads_and_sets_0_or_1() {
        use Command::Fluid;
        use FluidControl::Slopes;
        assert_eq!(parse("slopes"), Ok(Fluid(Slopes(None))));
        assert_eq!(parse("get slopes"), Ok(Fluid(Slopes(None))));
        assert_eq!(parse("slopes 0"), Ok(Fluid(Slopes(Some(false)))));
        assert_eq!(parse("slopes 1"), Ok(Fluid(Slopes(Some(true)))));
        assert_eq!(parse("set slopes on"), Ok(Fluid(Slopes(Some(true)))));
        assert_eq!(parse("slopes 2"), Err("slopes takes 0 or 1".into()));
    }

    #[test]
    fn swirls_reads_and_sets_0_or_1() {
        use Command::Fluid;
        use FluidControl::Swirls;
        assert_eq!(parse("swirls"), Ok(Fluid(Swirls(None))));
        assert_eq!(parse("get swirls"), Ok(Fluid(Swirls(None))));
        assert_eq!(parse("swirls 0"), Ok(Fluid(Swirls(Some(false)))));
        assert_eq!(parse("swirls 1"), Ok(Fluid(Swirls(Some(true)))));
        assert_eq!(parse("set swirls off"), Ok(Fluid(Swirls(Some(false)))));
        assert_eq!(parse("swirls 2"), Err("swirls takes 0 or 1".into()));
    }

    #[test]
    fn fog_reads_and_sets_0_or_1() {
        use Command::Fluid;
        use FluidControl::Fog;
        assert_eq!(parse("fog"), Ok(Fluid(Fog(None))));
        assert_eq!(parse("get fog"), Ok(Fluid(Fog(None))));
        assert_eq!(parse("fog 0"), Ok(Fluid(Fog(Some(false)))));
        assert_eq!(parse("fog 1"), Ok(Fluid(Fog(Some(true)))));
        assert_eq!(parse("set fog off"), Ok(Fluid(Fog(Some(false)))));
        assert_eq!(parse("fog 2"), Err("fog takes 0 or 1".into()));
    }

    #[test]
    fn clouds_and_cloud_distance_parse_and_check_their_ranges() {
        use Command::Fluid;
        use FluidControl::{CloudDistance, Clouds};
        assert_eq!(parse("clouds"), Ok(Fluid(Clouds(None))));
        assert_eq!(parse("get clouds"), Ok(Fluid(Clouds(None))));
        assert_eq!(parse("clouds 0"), Ok(Fluid(Clouds(Some(false)))));
        assert_eq!(parse("set clouds on"), Ok(Fluid(Clouds(Some(true)))));
        assert_eq!(parse("clouds 2"), Err("clouds takes 0 or 1".into()));
        assert_eq!(parse("cloud_distance"), Ok(Fluid(CloudDistance(None))));
        assert_eq!(
            parse("cloud_distance 32"),
            Ok(Fluid(CloudDistance(Some(32.0))))
        );
        assert_eq!(
            parse("set cloud_distance 64.5"),
            Ok(Fluid(CloudDistance(Some(64.5))))
        );
        // Both ends of 16–192 m are allowed.
        assert_eq!(
            parse("cloud_distance 16"),
            Ok(Fluid(CloudDistance(Some(16.0))))
        );
        assert_eq!(
            parse("cloud_distance 192"),
            Ok(Fluid(CloudDistance(Some(192.0))))
        );
        for line in ["cloud_distance 8", "cloud_distance 200", "cloud_distance NaN"] {
            assert_eq!(
                parse(line),
                Err("cloud_distance takes 16–192 (m)".into()),
                "{line}"
            );
        }
    }

    #[test]
    fn a_rejected_value_names_what_its_command_takes() {
        assert_eq!(
            parse("health 500"),
            Err("health takes 0–100 (whole HP)".into())
        );
    }

    fn submitted(lines: &[&str]) -> ConsoleState {
        let mut console = ConsoleState::default();
        for line in lines {
            console.line = (*line).into();
            console.submit();
        }
        console
    }

    #[test]
    fn up_and_down_walk_the_history_without_repeats() {
        let mut console = submitted(&["a", "b", "b", "c"]);
        let mut seen = Vec::new();
        for _ in 0..3 {
            console.recall_older();
            seen.push(console.line.clone());
        }
        assert_eq!(seen, ["c", "b", "a"]);
        seen.clear();
        for _ in 0..3 {
            console.recall_newer();
            seen.push(console.line.clone());
        }
        assert_eq!(seen, ["b", "c", ""]);
    }

    #[test]
    fn an_empty_submit_runs_and_records_nothing() {
        let mut console = submitted(&["a"]);
        console.line = "   ".into();
        assert!(console.submit().is_none());
        assert_eq!(console.log().count(), 1);
        console.recall_older();
        assert_eq!(console.line, "a");
        console.recall_older();
        assert_eq!(console.line, "a");
    }

    #[test]
    fn a_submit_echoes_the_line_and_returns_what_to_run() {
        let mut console = ConsoleState {
            line: "set health 50".into(),
            ..Default::default()
        };
        assert_eq!(
            console.submit(),
            Some(Ok(Command::Worker(WorkerControl::Health(Some(50)))))
        );
        assert_eq!(console.line, "");
        assert_eq!(
            console.log().collect::<Vec<_>>(),
            [&(LineKind::Echo, "] set health 50".to_owned())]
        );
    }

    #[test]
    fn the_log_keeps_the_newest_lines_until_cleared() {
        let mut console = ConsoleState::default();
        for n in 0..=LOG_LINES {
            console.print(LineKind::Reply, n.to_string());
        }
        // 1,001 lines printed: the first, "0", is dropped.
        assert_eq!(console.log().count(), 1_000);
        assert_eq!(console.log().next().unwrap().1, "1");
        assert_eq!(console.log().last().unwrap().1, "1000");
        console.clear();
        assert_eq!(console.log().count(), 0);
    }

    fn names(console: &ConsoleState) -> Vec<&'static str> {
        let mut names: Vec<_> = console.suggestions().iter().map(|c| c.name).collect();
        names.sort();
        names
    }

    fn completed(line: &str) -> String {
        let mut console = ConsoleState {
            line: line.into(),
            ..Default::default()
        };
        console.complete();
        console.line
    }

    #[test]
    fn tab_completes_commands_and_variables() {
        let console = ConsoleState {
            line: "he".into(),
            ..Default::default()
        };
        assert_eq!(names(&console), ["health", "help"]);
        // "health" and "help" share only "he".
        assert_eq!(completed("he"), "he");
        assert_eq!(completed("hea"), "health ");
        assert_eq!(completed("set te"), "set temperature ");
        let console = ConsoleState {
            line: "zz".into(),
            ..Default::default()
        };
        assert!(console.suggestions().is_empty());
        assert_eq!(completed("zz"), "zz");
    }

    #[test]
    fn find_matches_names_and_descriptions_ignoring_case() {
        let found: Vec<_> = matching(Some("TEMP")).map(|c| c.name).collect();
        assert!(found.contains(&"temperature"), "{found:?}");
        assert_eq!(matching(Some("zzz")).count(), 0);
        assert_eq!(
            matching(None).collect::<Vec<_>>(),
            COMMANDS.iter().collect::<Vec<_>>()
        );
    }
}
