pub const HELP: &str = "help · get NAME · set NAME VALUE · pause · resume · step
health 0–100 HP (integer) · temperature 0–10000 K · gravity 0–100 m/s² · time HH:MM (00:00–23:59) · rate 0.1–100 Ticks/s";

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WorkerControl {
    Health(Option<u32>),
    Temperature(Option<f32>),
    Time(Option<u32>),
    Rate(Option<f64>),
    Status,
}

#[derive(Debug, PartialEq)]
pub(super) enum Command {
    Help,
    Pause,
    Resume,
    Step,
    Gravity(Option<f32>),
    Worker(WorkerControl),
}

pub(super) fn parse(line: &str) -> Result<Command, &'static str> {
    use Command::*;
    use WorkerControl::*;
    let words: Vec<_> = line.split_whitespace().collect();
    let (name, value) = match words.as_slice() {
        ["help"] => return Ok(Help),
        ["pause"] => return Ok(Pause),
        ["resume"] => return Ok(Resume),
        ["step"] => return Ok(Step),
        ["get", name] => (*name, None),
        ["set", name, value] => (*name, Some(*value)),
        _ => return Err(HELP),
    };
    fn number<T: std::str::FromStr + PartialOrd>(
        value: &str,
        range: std::ops::RangeInclusive<T>,
    ) -> Result<T, &'static str> {
        value.parse().ok().filter(|n| range.contains(n)).ok_or(HELP)
    }
    Ok(match name {
        "health" => Worker(Health(value.map(|v| number(v, 0..=100)).transpose()?)),
        "temperature" => Worker(Temperature(
            value.map(|v| number(v, 0.0..=10000.0)).transpose()?,
        )),
        "gravity" => Gravity(value.map(|v| number(v, 0.0..=100.0)).transpose()?),
        "rate" => Worker(Rate(value.map(|v| number(v, 0.1..=100.0)).transpose()?)),
        "time" => Worker(Time(
            value
                .map(|v| {
                    let (h, m) = v.split_once(':').ok_or(HELP)?;
                    if h.len() != 2
                        || m.len() != 2
                        || !h.bytes().chain(m.bytes()).all(|c| c.is_ascii_digit())
                    {
                        return Err(HELP);
                    }
                    Ok(number(h, 0..=23u32)? * 60 + number(m, 0..=59u32)?)
                })
                .transpose()?,
        )),
        _ => return Err(HELP),
    })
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
        ] {
            assert_eq!(parse(line), Ok(expected));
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
        ] {
            assert!(parse(line).is_err(), "{line}");
        }
    }
}
