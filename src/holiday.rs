//! Which holiday the island is decorated for, by the date.

use serde::{Deserialize, Serialize};
use windows::Win32::System::SystemInformation::GetLocalTime;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Holiday {
    NewYear,
    /// The Vietnamese lunar new year
    Tet,
    Halloween,
    Christmas,
}

/// What the user chose
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Holidays {
    /// By the date
    #[default]
    Auto,
    None,
    NewYear,
    Tet,
    Halloween,
    Christmas,
}

/// How many fireworks there are at night
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Fireworks {
    #[default]
    None,
    Some,
    /// Right after midnight
    Many,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Party {
    pub holiday: Option<Holiday>,
    pub fireworks: Fireworks,
}

/// Month and day of Tết in each year from `FIRST` on, by the time in Vietnam.
/// That's sometimes a day before the Chinese new year.
const TET: [(i64, i64); 34] = [
    (2, 6),
    (1, 26),
    (2, 13),
    (2, 2),
    (1, 23),
    (2, 11),
    (1, 31),
    (2, 19),
    (2, 8),
    (1, 28),
    (2, 15),
    (2, 4),
    (1, 24),
    (2, 12),
    (2, 1),
    (1, 22),
    (2, 10),
    (1, 30),
    (2, 17),
    (2, 6),
    (1, 26),
    (2, 14),
    (2, 2),
    (1, 23),
    (2, 11),
    (2, 1),
    (2, 18),
    (2, 8),
    (1, 28),
    (2, 15),
    (2, 4),
    (1, 24),
    (2, 12),
    (2, 2),
];
const FIRST: i64 = 2027;

#[derive(Debug, Clone, Copy)]
struct Time {
    year: i64,
    month: i64,
    day: i64,
    /// From 0 to 24
    hour: f64,
}

impl Time {
    fn now() -> Self {
        let time = unsafe { GetLocalTime() };
        Self {
            year: time.wYear.into(),
            month: time.wMonth.into(),
            day: time.wDay.into(),
            hour: f64::from(time.wHour) + f64::from(time.wMinute) / 60.0,
        }
    }

    /// Days since the first of January, for the first two months, where leap
    /// years make no difference
    fn since_new_year(self) -> i64 {
        (self.month - 1) * 31 + self.day - 1
    }

    /// Days since Tết, below 0 before it. Only for January and February.
    fn since_tet(self) -> Option<i64> {
        let (month, day) = *TET.get(usize::try_from(self.year - FIRST).ok()?)?;
        (self.month <= 2).then(|| self.since_new_year() - Self { month, day, ..self }.since_new_year())
    }

    fn holiday(self) -> Option<Holiday> {
        // From the day of the kitchen gods to the seventh
        if self.since_tet().is_some_and(|days| (-7..=6).contains(&days)) {
            return Some(Holiday::Tet);
        }
        match (self.month, self.day) {
            (12, 29..) | (1, ..=2) => Some(Holiday::NewYear),
            (12, 18..=26) => Some(Holiday::Christmas),
            (10, 25..) => Some(Holiday::Halloween),
            _ => None,
        }
    }

    /// In the night of the new year, either of them
    fn fireworks(self) -> Fireworks {
        let evening = (self.month, self.day) == (12, 31) || self.since_tet() == Some(-1);
        let morning = (self.month, self.day) == (1, 1) || self.since_tet() == Some(0);
        match self.hour {
            19.0.. if evening => Fireworks::Some,
            ..0.25 if morning => Fireworks::Many,
            ..2.0 if morning => Fireworks::Some,
            _ => Fireworks::None,
        }
    }
}

impl Holidays {
    pub fn now(self) -> Party {
        self.at(Time::now())
    }

    fn at(self, time: Time) -> Party {
        let holiday = match self {
            Self::Auto => time.holiday(),
            Self::None => None,
            Self::NewYear => Some(Holiday::NewYear),
            Self::Tet => Some(Holiday::Tet),
            Self::Halloween => Some(Holiday::Halloween),
            Self::Christmas => Some(Holiday::Christmas),
        };
        let fireworks = match (holiday, time.fireworks()) {
            (Some(Holiday::NewYear | Holiday::Tet), by_date) => {
                // Whoever chooses it wants to see them any night
                if self != Self::Auto && by_date == Fireworks::None { Fireworks::Some } else { by_date }
            }
            _ => Fireworks::None,
        };
        Party { holiday, fireworks }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(year: i64, month: i64, day: i64, hour: f64) -> Party {
        Holidays::Auto.at(Time { year, month, day, hour })
    }

    #[test]
    fn knows_the_holidays_by_the_date() {
        let on = |year, month, day| at(year, month, day, 12.0).holiday;
        for (month, day, holiday) in [
            (10, 24, None),
            (10, 25, Some(Holiday::Halloween)),
            (10, 31, Some(Holiday::Halloween)),
            (11, 1, None),
            (12, 17, None),
            (12, 24, Some(Holiday::Christmas)),
            (12, 27, None),
            (12, 29, Some(Holiday::NewYear)),
            (1, 2, Some(Holiday::NewYear)),
            (1, 3, None),
            (7, 14, None),
        ] {
            assert_eq!(on(2027, month, day), holiday, "{day}.{month}.");
        }
        // Tết is on the 6th of February in 2027 and the 26th of January in 2028
        let tet = |year, month| (1..=28).filter(|d| on(year, month, *d) == Some(Holiday::Tet)).collect::<Vec<_>>();
        assert_eq!((tet(2027, 1), tet(2027, 2)), (vec![], (1..=12).collect()));
        assert_eq!((on(2027, 1, 30), on(2027, 1, 29)), (Some(Holiday::Tet), None));
        assert_eq!((on(2028, 1, 18), on(2028, 1, 19), on(2028, 2, 1)), (None, Some(Holiday::Tet), Some(Holiday::Tet)));
        assert_eq!((on(2026, 2, 17), on(2090, 2, 1)), (None, None), "years that aren't in the table");
    }

    #[test]
    fn tet_is_always_between_the_end_of_january_and_the_end_of_february() {
        let days: Vec<i64> = TET.iter().map(|(m, d)| (m - 1) * 31 + d).collect();
        assert!(days.iter().all(|d| (21..=51).contains(d)));
        // The lunar year is 10 to 12 days shorter, or a month longer
        for two in days.windows(2) {
            assert!([-12, -11, -10].contains(&(two[1] - two[0])) || (17..=20).contains(&(two[1] - two[0])), "{two:?}");
        }
    }

    #[test]
    fn fireworks_are_in_the_night_of_the_new_year() {
        use Fireworks::{Many, None, Some};
        let on = |year, month, day, hour| at(year, month, day, hour).fireworks;
        assert_eq!([18.9, 19.0, 23.99].map(|h| on(2026, 12, 31, h)), [None, Some, Some]);
        assert_eq!([0.0, 0.2, 0.3, 1.9, 2.0, 20.0].map(|h| on(2027, 1, 1, h)), [Many, Many, Some, Some, None, None]);
        assert_eq!((on(2027, 2, 5, 23.0), on(2027, 2, 6, 0.1), on(2027, 2, 7, 0.1)), (Some, Many, None));
        assert_eq!(on(2027, 12, 24, 23.0), None);
        // Chosen by hand, every night
        let chosen = |h: Holidays, hour| h.at(Time { year: 2027, month: 7, day: 1, hour }).fireworks;
        assert_eq!((chosen(Holidays::Tet, 22.0), chosen(Holidays::Christmas, 22.0)), (Some, None));
        let off = Holidays::None.at(Time { year: 2027, month: 1, day: 1, hour: 0.0 });
        assert_eq!(off, Party::default());
    }
}
