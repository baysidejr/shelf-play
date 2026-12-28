//! The results next to their targets.

use std::fmt::{self, Display, Formatter};

use serde_json::Value;
use sysinfo::System;

use crate::Result;
use crate::processes::Usage;

/// What measuring itself may add to the time between two frames.
const TOLERANCE: f64 = 0.5;
const HITCH: f64 = 33.3;

pub struct Report {
    lines: Vec<Line>,
    computer: String,
    screen: String,
}

struct Line {
    what: String,
    value: String,
    target: String,
    good: Option<bool>,
}

impl Report {
    pub fn new() -> Result<Self> {
        let mut system = System::new()?;
        system.refresh_cpu_all();
        system.refresh_memory();
        let cores = system.cpus();
        let computer = format!(
            "- System: {}\n- Processor: {}, {} threads\n- Memory: {:.0} GiB",
            System::long_os_version().unwrap_or_default(),
            cores.first().map_or("", |core| core.brand().trim()),
            cores.len(),
            system.total_memory() as f64 / f64::from(1 << 30),
        );
        Ok(Self {
            lines: Vec::new(),
            computer,
            screen: String::new(),
        })
    }

    pub fn is_good(&self) -> bool {
        self.lines.iter().all(|line| line.good != Some(false))
    }

    pub fn note(&mut self, what: &str, value: f64, unit: &str) {
        self.lines.push(Line {
            what: what.into(),
            value: format!("{value:.1} {unit}"),
            target: String::new(),
            good: None,
        });
    }

    pub fn limit(&mut self, what: &str, value: f64, below: f64, unit: &str) {
        self.lines.push(Line {
            what: what.into(),
            value: format!("{value:.1} {unit}"),
            target: format!("under {below} {unit}"),
            good: Some(value < below),
        });
    }

    pub fn screen(&mut self, screen: &Value) {
        self.screen = format!(
            "{}, {}, {} x {} at {:.0} Hz",
            screen["video"].as_str().unwrap_or("unknown graphics"),
            screen["renderer"].as_str().unwrap_or("unknown renderer"),
            screen["width"],
            screen["height"],
            screen["hertz"].as_f64().unwrap_or(0.0),
        );
    }

    pub fn frames(&mut self, frames: &[f64], screen: &Value) {
        // A screen that does not say how fast it is counts as 60 Hz.
        let hertz = screen["hertz"].as_f64().filter(|hertz| *hertz > 1.0);
        let refresh = 1000.0 / hertz.unwrap_or(60.0);
        let late = frames.iter().filter(|time| **time > refresh + TOLERANCE);
        let on_time = 100.0 - late.count() as f64 * 100.0 / frames.len().max(1) as f64;
        self.lines.push(Line {
            what: format!("Frames within {:.1} ms", refresh + TOLERANCE),
            value: format!("{on_time:.2} % of {}", frames.len()),
            target: "at least 99 %".into(),
            good: Some(on_time >= 99.0),
        });
        for part in [50, 95, 99] {
            let what = format!("Time between frames, p{part}");
            self.note(&what, percentile(frames, part), "ms");
        }
        let hitches = frames.iter().filter(|time| **time > HITCH).count();
        self.note(&format!("Frames over {HITCH} ms"), hitches as f64, "");
    }

    pub fn idle(&mut self, state: &str, usage: &Usage) {
        let mut limit = |what: &str, value, below, unit| {
            self.limit(&format!("{what}, {state}"), value, below, unit);
        };
        limit("Private memory of the service", usage.service, 50.0, "MiB");
        limit("Private memory of the TV app", usage.tv, 250.0, "MiB");
        limit(
            "Processor use of both",
            usage.processor,
            1.0,
            "% of one core",
        );
    }
}

impl Display for Report {
    fn fmt(&self, to: &mut Formatter<'_>) -> fmt::Result {
        writeln!(
            to,
            "# Measurements of Media Center {}\n",
            env!("CARGO_PKG_VERSION")
        )?;
        writeln!(to, "{}", self.computer)?;
        writeln!(to, "- Screen: {}", self.screen)?;
        writeln!(to, "- Library: {} made-up titles\n", crate::fill::TITLES)?;
        writeln!(to, "| What | Measured | Target | |\n|---|---|---|---|")?;
        for line in &self.lines {
            let good = match line.good {
                Some(true) => "met",
                Some(false) => "**missed**",
                None => "",
            };
            let (what, value) = (&line.what, line.value.trim_end());
            writeln!(to, "| {what} | {value} | {} | {good} |", line.target)?;
        }
        Ok(())
    }
}

/// The time that so many percent stay within. Zero if there are none.
pub fn percentile(times: &[f64], part: usize) -> f64 {
    let mut sorted = times.to_vec();
    sorted.sort_by(f64::total_cmp);
    let index = (sorted.len() * part).div_ceil(100).saturating_sub(1);
    sorted.get(index).copied().unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::percentile;

    #[test]
    fn a_percentile_is_one_of_the_times() {
        let times: Vec<f64> = (1..=30).rev().map(f64::from).collect();
        assert_eq!(percentile(&times, 95), 29.0);
        assert_eq!(percentile(&times, 50), 15.0);
        assert_eq!(percentile(&[7.0], 99), 7.0);
        assert_eq!(percentile(&[], 95), 0.0);
    }
}
