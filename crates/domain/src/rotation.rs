use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::Id;

/// When a profile gets another theme.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Always this one.
    Fixed(Id),
    /// At each new TV session. Coming back from a game or a crash is not a new session.
    Startup,
    /// At the first session after local midnight.
    Daily,
    /// At the first session of each ISO week.
    Weekly,
}

/// A date where the TV is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Day {
    year: i32,
    month: u32,
    day: u32,
}

/// One profile's choice of themes. Profiles never share one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Rotation {
    pub mode: Mode,
    /// The themes to choose from. It can name themes that are not installed at the moment.
    pub pool: BTreeSet<Id>,
    pub avoid_repeat: bool,
    /// The theme chosen last, and the day or week that it was for.
    pub last: Option<Id>,
    pub period: Option<String>,
}

impl Rotation {
    pub fn new(mode: Mode, pool: BTreeSet<Id>) -> Self {
        Self {
            mode,
            pool,
            avoid_repeat: true,
            last: None,
            period: None,
        }
    }

    /// Chooses the theme for a new TV session, out of the `usable` ones. `random` gets a number
    /// above zero and returns one below it. Returns `None` if there is nothing to choose, and then
    /// the caller shows recovery.
    pub fn choose(
        &mut self,
        usable: &BTreeSet<Id>,
        today: Day,
        random: impl FnOnce(usize) -> usize,
    ) -> Option<Id> {
        let period = match &self.mode {
            Mode::Fixed(id) => return usable.get(id).cloned(),
            Mode::Startup => None,
            Mode::Daily => Some(today.date()),
            Mode::Weekly => Some(today.week()),
        };
        let mut choices: Vec<_> = self.pool.intersection(usable).collect();
        if period.is_some()
            && period == self.period
            && let Some(last) = self.last.as_ref().filter(|last| choices.contains(last))
        {
            return Some(last.clone());
        }
        if self.avoid_repeat && choices.len() > 1 {
            choices.retain(|id| Some(*id) != self.last.as_ref());
        }
        if choices.is_empty() {
            return None;
        }
        let chosen = choices[random(choices.len()) % choices.len()].clone();
        self.last = Some(chosen.clone());
        self.period = period;
        Some(chosen)
    }
}

impl Day {
    /// Returns `None` for a date that doesn't exist.
    pub fn new(year: i32, month: u32, day: u32) -> Option<Self> {
        let date = Self { year, month, day };
        let exists = (1..=12).contains(&month) && (1..=date.days_in(month)).contains(&day);
        exists.then_some(date)
    }

    fn date(self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    /// The ISO week, such as `2026-W53`. A week belongs to the year that has its Thursday.
    fn week(self) -> String {
        let ordinal = (1..self.month).map(|m| self.days_in(m)).sum::<u32>() + self.day;
        let thursday = i64::from(ordinal) + 3 - i64::from(self.weekday());
        let length = |year| if is_leap(year) { 366 } else { 365 };
        let (year, thursday) = if thursday < 1 {
            (self.year - 1, thursday + length(self.year - 1))
        } else if thursday > length(self.year) {
            (self.year + 1, thursday - length(self.year))
        } else {
            (self.year, thursday)
        };
        format!("{year:04}-W{:02}", (thursday - 1) / 7 + 1)
    }

    /// Monday is 0.
    fn weekday(self) -> u32 {
        // Sakamoto's method, where Sunday is 0.
        const SHIFT: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
        let year = if self.month < 3 {
            self.year - 1
        } else {
            self.year
        };
        let sum = year + year.div_euclid(4) - year.div_euclid(100)
            + year.div_euclid(400)
            + SHIFT[self.month as usize - 1]
            + self.day as i32;
        (sum + 6).rem_euclid(7) as u32
    }

    fn days_in(self, month: u32) -> u32 {
        match month {
            2 if is_leap(self.year) => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        }
    }
}

fn is_leap(year: i32) -> bool {
    year % 4 == 0 && year % 100 != 0 || year % 400 == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(names: &[&str]) -> BTreeSet<Id> {
        names
            .iter()
            .map(|name| (*name).try_into().unwrap())
            .collect()
    }

    fn day(year: i32, month: u32, day: u32) -> Day {
        Day::new(year, month, day).unwrap()
    }

    /// Chooses, and always takes the first of what is left.
    fn first(rotation: &mut Rotation, usable: &[&str], today: Day) -> Option<String> {
        rotation
            .choose(&ids(usable), today, |_| 0)
            .map(String::from)
    }

    #[test]
    fn weeks_follow_the_iso_calendar() {
        for (year, month, date, week) in [
            (2026, 12, 27, "2026-W52"),
            (2026, 12, 28, "2026-W53"),
            (2027, 1, 3, "2026-W53"),
            (2027, 1, 4, "2027-W01"),
            (2024, 12, 30, "2025-W01"),
            (2024, 2, 29, "2024-W09"),
            (2023, 1, 1, "2022-W52"),
            (2021, 1, 3, "2020-W53"),
        ] {
            assert_eq!(day(year, month, date).week(), week);
        }
        assert_eq!(Day::new(2026, 2, 29), None);
        assert_eq!(Day::new(2026, 13, 1), None);
    }

    /// AC-11
    #[test]
    fn a_fixed_theme_never_changes() {
        let mut family = Rotation::new(Mode::Fixed("stadia".try_into().unwrap()), ids(&[]));
        for date in [day(2026, 12, 31), day(2027, 1, 1), day(2027, 1, 4)] {
            let chosen = first(&mut family, &["column", "stadia"], date);
            assert_eq!(chosen.as_deref(), Some("stadia"));
        }
        assert_eq!(first(&mut family, &["column"], day(2027, 1, 5)), None);
    }

    /// AC-11
    #[test]
    fn a_choice_lasts_for_its_period() {
        for (mode, same, next) in [
            (Mode::Daily, day(2026, 12, 27), day(2026, 12, 28)),
            // Sunday and Monday.
            (Mode::Weekly, day(2027, 1, 3), day(2027, 1, 4)),
        ] {
            let start = day(2026, 12, if mode == Mode::Daily { 27 } else { 28 });
            let both = ["column", "stadia"];
            let mut rotation = Rotation::new(mode, ids(&both));
            let chosen = first(&mut rotation, &both, start);
            assert_eq!(chosen.as_deref(), Some("column"));
            assert_eq!(first(&mut rotation, &both, same), chosen);
            let chosen = first(&mut rotation, &both, next);
            assert_eq!(chosen.as_deref(), Some("stadia"));
            // The choice is gone, so the period can't hold it.
            let chosen = first(&mut rotation, &["column"], next);
            assert_eq!(chosen.as_deref(), Some("column"));
        }
    }

    /// AC-11
    #[test]
    fn a_new_session_avoids_the_last_theme_when_it_can() {
        let today = day(2026, 12, 27);
        let all = ["column", "neon", "stadia"];
        let mut rotation = Rotation::new(Mode::Startup, ids(&all));
        let mut last = None;
        for turn in 0..12 {
            let chosen = rotation.choose(&ids(&all), today, |count| {
                assert_eq!(count, if last.is_none() { 3 } else { 2 });
                turn % count
            });
            assert_ne!(chosen, last);
            last = chosen;
        }
        for _ in 0..2 {
            let chosen = first(&mut rotation, &["neon"], today);
            assert_eq!(chosen.as_deref(), Some("neon"));
        }
        assert_eq!(first(&mut rotation, &["other"], today), None);
        assert_eq!(rotation.pool, ids(&all), "missing themes stay in the pool");
        let chosen = first(&mut rotation, &all, today);
        assert_eq!(chosen.as_deref(), Some("column"));
    }
}
