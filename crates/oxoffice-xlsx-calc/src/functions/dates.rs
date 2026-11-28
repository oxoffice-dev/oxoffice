//! Dates: serial numbers in the workbook's date system, with Excel's
//! 1900-02-29 in the 1900 system.

use oxoffice_numfmt::{DateSystem, DateTime};
use oxoffice_xlsx_formula::ErrorValue;

use crate::registry::{Arg, ArgKind, Body, Eager, Env, FunctionDef, Registry};
use crate::value::Value;

/// A function's name, arity, argument kinds, volatility and body.
type Row = (&'static str, usize, usize, &'static [ArgKind], bool, Eager);

pub(super) fn register(registry: &mut Registry) {
    use ArgKind::{Any, Number};
    let rows: [Row; 9] = [
        ("DATE", 3, 3, &[Number], false, date),
        ("DAY", 1, 1, &[Number], false, |e, a| part(e, a, Part::Day)),
        ("MONTH", 1, 1, &[Number], false, |e, a| {
            part(e, a, Part::Month)
        }),
        ("YEAR", 1, 1, &[Number], false, |e, a| {
            part(e, a, Part::Year)
        }),
        ("TODAY", 0, 0, &[Any], true, |e, _| now(e, false)),
        ("NOW", 0, 0, &[Any], true, |e, _| now(e, true)),
        ("EDATE", 2, 2, &[Number], false, |e, a| shift(e, a, false)),
        ("EOMONTH", 2, 2, &[Number], false, |e, a| shift(e, a, true)),
        ("WEEKDAY", 1, 2, &[Number], false, weekday),
    ];
    for (name, min, max, args, volatile, body) in rows {
        registry.add(FunctionDef {
            name,
            min,
            max,
            args,
            volatile,
            dynamic: false,
            body: Body::Eager(body),
        });
    }
}

fn number(arg: &Arg) -> f64 {
    match arg {
        Arg::Number(number) => *number,
        _ => 0.0,
    }
}

fn error(error: ErrorValue) -> Value {
    Value::Error(error)
}

// Calendar ---------------------------------------------------------------

/// Days since 1970-01-01 of a proleptic Gregorian date.
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let shifted = i64::from((month + 9) % 12);
    let of_year = (153 * shifted + 2) / 5 + i64::from(day) - 1;
    let of_day = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    era * 146_097 + of_day - 719_468
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let of_era = z - era * 146_097;
    let year_of_era = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let day_of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * shifted + 2) / 5 + 1) as u32;
    let month = if shifted < 10 {
        shifted + 3
    } else {
        shifted - 9
    } as u32;
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

const MAX_YEAR: i64 = 9999;

/// The calendar a workbook's serials count in.
#[derive(Clone, Copy)]
struct Calendar(DateSystem);

impl Calendar {
    fn first_year(self) -> i64 {
        match self.0 {
            DateSystem::Date1900 => 1900,
            DateSystem::Date1904 => 1904,
        }
    }

    /// The largest serial (9999-12-31).
    fn last(self) -> i64 {
        let end = days_from_civil(MAX_YEAR, 12, 31);
        match self.0 {
            DateSystem::Date1900 => end - days_from_civil(1899, 12, 31) + 1,
            DateSystem::Date1904 => end - days_from_civil(1904, 1, 1),
        }
    }

    /// The days of a month as the workbook counts them: Excel's 1900 has a
    /// 29th of February.
    fn month_days(self, year: i64, month: u32) -> u32 {
        let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
        match month {
            2 if leap || (year == 1900 && self.0 == DateSystem::Date1900) => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        }
    }

    /// The serial of the first of a month; `None` before the system's
    /// first month or past year 9999.
    fn month_start(self, year: i64, month: u32) -> Option<i64> {
        if !(self.first_year()..=MAX_YEAR).contains(&year) {
            return None;
        }
        Some(match self.0 {
            DateSystem::Date1900 => match (year, month) {
                (1900, 1) => 1,
                (1900, 2) => 32,
                _ => days_from_civil(year, month, 1) - days_from_civil(1899, 12, 31) + 1,
            },
            DateSystem::Date1904 => days_from_civil(year, month, 1) - days_from_civil(1904, 1, 1),
        })
    }

    /// The serial of a day, which may lie outside its month (`DATE`).
    fn serial(self, year: i64, month: u32, day: i64) -> Option<i64> {
        let serial = self.month_start(year, month)? + day - 1;
        (0..=self.last()).contains(&serial).then_some(serial)
    }

    /// Year, month, day (0 for the 1900 system's day 0) and weekday
    /// (0 is Sunday) of a serial.
    fn split(self, serial: i64) -> Option<(i64, u32, u32, u32)> {
        if !(0..=self.last()).contains(&serial) {
            return None;
        }
        let base = days_from_civil(1899, 12, 31);
        Some(match self.0 {
            DateSystem::Date1900 => {
                let weekday = ((serial + 6) % 7) as u32;
                match serial {
                    0 => (1900, 1, 0, weekday),
                    60 => (1900, 2, 29, weekday),
                    1..=59 => {
                        let (y, m, d) = civil_from_days(base + serial);
                        (y, m, d, weekday)
                    }
                    _ => {
                        let (y, m, d) = civil_from_days(base + serial - 1);
                        (y, m, d, weekday)
                    }
                }
            }
            DateSystem::Date1904 => {
                let (y, m, d) = civil_from_days(days_from_civil(1904, 1, 1) + serial);
                (y, m, d, ((serial + 5) % 7) as u32)
            }
        })
    }
}

// Functions --------------------------------------------------------------

fn date(env: &Env, args: &[Arg]) -> Value {
    let calendar = Calendar(env.date_system);
    let (year, month, day) = (
        number(&args[0]).trunc(),
        number(&args[1]).trunc(),
        number(&args[2]).trunc(),
    );
    if !(0.0..=9999.0).contains(&year) || month.abs() > 1e7 || day.abs() > 1e9 {
        return error(ErrorValue::Num);
    }
    let mut year = year as i64;
    if year < 1900 {
        year += 1900;
    }
    let months = year * 12 + month as i64 - 1;
    let (year, month) = (months.div_euclid(12), months.rem_euclid(12) as u32 + 1);
    match calendar.serial(year, month, day as i64) {
        Some(serial) => Value::Number(serial as f64),
        None => error(ErrorValue::Num),
    }
}

enum Part {
    Day,
    Month,
    Year,
}

fn part(env: &Env, args: &[Arg], part: Part) -> Value {
    let serial = number(&args[0]);
    match Calendar(env.date_system).split(whole_day(serial)) {
        Some((year, month, day, _)) if serial >= 0.0 => Value::Number(match part {
            Part::Day => f64::from(day),
            Part::Month => f64::from(month),
            Part::Year => year as f64,
        }),
        _ => error(ErrorValue::Num),
    }
}

/// The day of a serial, which Excel rounds to the millisecond first.
fn whole_day(serial: f64) -> i64 {
    ((serial * 86_400_000.0).round() / 86_400_000.0).floor() as i64
}

fn now(env: &Env, with_time: bool) -> Value {
    let at = if with_time {
        env.now
    } else {
        DateTime {
            hour: 0,
            minute: 0,
            second: 0,
            millisecond: 0,
            ..env.now
        }
    };
    match env.date_system.to_serial(at) {
        Some(serial) => Value::Number(serial),
        None => error(ErrorValue::Num),
    }
}

/// `EDATE` and `EOMONTH`: the date `months` after the start's, on the same
/// day or clipped to the month's end, or on its last day.
fn shift(env: &Env, args: &[Arg], month_end: bool) -> Value {
    let calendar = Calendar(env.date_system);
    let (start, months) = (number(&args[0]), number(&args[1]).trunc());
    if start < 0.0 || months.abs() > 1e7 {
        return error(ErrorValue::Num);
    }
    let Some((year, month, day, _)) = calendar.split(start.floor() as i64) else {
        return error(ErrorValue::Num);
    };
    let total = year * 12 + i64::from(month) - 1 + months as i64;
    let (year, month) = (total.div_euclid(12), total.rem_euclid(12) as u32 + 1);
    if !(calendar.first_year()..=MAX_YEAR).contains(&year) {
        return error(ErrorValue::Num);
    }
    // The functions of the Analysis ToolPak count February 1900 as 28 days.
    let last = match (year, month) {
        (1900, 2) => 28,
        _ => calendar.month_days(year, month),
    };
    let day = if month_end { last } else { day.min(last) };
    match calendar.serial(year, month, i64::from(day)) {
        Some(serial) => Value::Number(serial as f64),
        None => error(ErrorValue::Num),
    }
}

fn weekday(env: &Env, args: &[Arg]) -> Value {
    let serial = number(&args[0]);
    let kind = match args.get(1) {
        None => 1,
        Some(arg) => number(arg).trunc() as i64,
    };
    let Some((_, _, _, day)) = Calendar(env.date_system).split(serial.floor() as i64) else {
        return error(ErrorValue::Num);
    };
    if serial < 0.0 {
        return error(ErrorValue::Num);
    }
    let day = i64::from(day);
    let (first, base) = match kind {
        1 => (0, 1),
        2 => (1, 1),
        3 => (1, 0),
        11..=16 => (kind - 10, 1),
        17 => (0, 1),
        _ => return error(ErrorValue::Num),
    };
    Value::Number(((day - first).rem_euclid(7) + base) as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The 1904 system counts from 1904-01-01 with no 1900-02-29, and its
    /// weekday follows the day.
    #[test]
    fn the_1904_calendar_counts_from_its_own_first_day() {
        let calendar = Calendar(DateSystem::Date1904);
        // (serial, year, month, day, weekday: 0 is Sunday)
        for (serial, year, month, day, weekday) in [
            (0, 1904, 1, 1, 5),
            (1, 1904, 1, 2, 6),
            (59, 1904, 2, 29, 1),
            (60, 1904, 3, 1, 2),
            (1462, 1908, 1, 2, 4),
        ] {
            assert_eq!(
                calendar.split(serial),
                Some((year, month, day, weekday)),
                "{serial}"
            );
            assert_eq!(calendar.serial(year, month, i64::from(day)), Some(serial));
        }
        assert_eq!(calendar.serial(1903, 12, 31), None);
        assert_eq!(calendar.serial(1904, 1, 0), None);
        assert_eq!(calendar.split(-1), None);
        assert_eq!(calendar.split(calendar.last() + 1), None);
        assert_eq!(calendar.month_days(1900, 2), 28);
        assert_eq!(Calendar(DateSystem::Date1900).month_days(1900, 2), 29);
    }
}
