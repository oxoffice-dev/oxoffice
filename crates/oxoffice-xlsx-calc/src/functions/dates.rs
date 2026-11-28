//! Dates: serial numbers in the workbook's date system, with Excel's
//! 1900-02-29 in the 1900 system.

use oxoffice_numfmt::{DateSystem, DateTime};
use oxoffice_xlsx_formula::ErrorValue;

use crate::registry::{Arg, ArgKind, Body, Eager, Env, FunctionDef, Registry};
use crate::value::Value;

/// A function's name, arity, argument kinds, volatility and body.
type Row = (&'static str, usize, usize, &'static [ArgKind], bool, Eager);

pub(super) fn register(registry: &mut Registry) {
    use ArgKind::{Any, Number, Range};
    let rows: [Row; 13] = [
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
        (
            "NETWORKDAYS",
            2,
            3,
            &[Number, Number, Range],
            false,
            |e, a| networkdays(e, a, false),
        ),
        (
            "NETWORKDAYS.INTL",
            2,
            4,
            &[Number, Number, Any, Range],
            false,
            |e, a| networkdays(e, a, true),
        ),
        ("WORKDAY", 2, 3, &[Number, Number, Range], false, |e, a| {
            workday(e, a, false)
        }),
        (
            "WORKDAY.INTL",
            2,
            4,
            &[Number, Number, Any, Range],
            false,
            |e, a| workday(e, a, true),
        ),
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

// Working days -------------------------------------------------------------

/// The days that are not worked, by weekday (0 is Sunday).
type Weekend = [bool; 7];

/// The weekend `NETWORKDAYS.INTL` and `WORKDAY.INTL` name: a number (1 to 7
/// two days from Saturday-Sunday, 11 to 17 one day from Sunday) or a text of
/// seven `0` and `1`, Monday first, a `1` for a day off.
fn weekend_of(arg: Option<&Arg>) -> Result<Weekend, ErrorValue> {
    let mut days = [false; 7];
    let value = match arg {
        None | Some(Arg::Missing) => {
            days[0] = true;
            days[6] = true;
            return Ok(days);
        }
        Some(Arg::Value(value) | Arg::Direct(value)) => value.clone(),
        Some(Arg::Number(number)) => Value::Number(*number),
        Some(_) => return Err(ErrorValue::Value),
    };
    match value {
        Value::Error(error) => Err(error),
        Value::Text(text) if text.len() == 7 && text.bytes().all(|b| b == b'0' || b == b'1') => {
            for (at, byte) in text.bytes().enumerate() {
                days[(at + 1) % 7] = byte == b'1';
            }
            if days.iter().all(|off| *off) {
                return Err(ErrorValue::Value);
            }
            Ok(days)
        }
        Value::Text(text) => match text.trim().parse::<f64>() {
            Ok(number) => weekend_number(number),
            Err(_) => Err(ErrorValue::Value),
        },
        Value::Number(number) => weekend_number(number),
        Value::Bool(_) | Value::Empty | Value::Array(_) => Err(ErrorValue::Value),
    }
}

fn weekend_number(number: f64) -> Result<Weekend, ErrorValue> {
    let mut days = [false; 7];
    match number.trunc() as i64 {
        kind @ 1..=7 => {
            // 1 is Saturday-Sunday, 2 Sunday-Monday... 7 Friday-Saturday.
            days[(kind - 2).rem_euclid(7) as usize] = true;
            days[((kind - 1) % 7) as usize] = true;
        }
        kind @ 11..=17 => days[(kind - 11) as usize] = true,
        _ => return Err(ErrorValue::Num),
    }
    Ok(days)
}

/// The days off of the holidays argument: whole serials, an error or a
/// text that is no number refuses the call.
fn holidays_of(arg: Option<&Arg>) -> Result<Vec<i64>, ErrorValue> {
    let values: Vec<&Value> = match arg {
        None | Some(Arg::Missing) => return Ok(Vec::new()),
        Some(Arg::Cells(values)) => values.iter().collect(),
        Some(Arg::Direct(value) | Arg::Value(value)) => vec![value],
        Some(Arg::Number(number)) => return Ok(vec![number.floor() as i64]),
        Some(Arg::Array(_)) => return Err(ErrorValue::Value),
    };
    let mut days = Vec::new();
    for value in values {
        match value {
            Value::Number(number) => days.push(number.floor() as i64),
            Value::Error(error) => return Err(*error),
            Value::Empty => {}
            _ => return Err(ErrorValue::Value),
        }
    }
    days.sort_unstable();
    days.dedup();
    Ok(days)
}

fn weekday_index(calendar: Calendar, serial: i64) -> Option<usize> {
    calendar.split(serial).map(|(_, _, _, day)| day as usize)
}

/// Whether a day is worked: not in the weekend, not a holiday.
fn worked(calendar: Calendar, weekend: &Weekend, holidays: &[i64], serial: i64) -> bool {
    weekday_index(calendar, serial).is_some_and(|day| !weekend[day])
        && holidays.binary_search(&serial).is_err()
}

/// `NETWORKDAYS` and its `.INTL` form: the worked days from the start to the
/// end, both counted; negative when the end is before the start.
fn networkdays(env: &Env, args: &[Arg], intl: bool) -> Value {
    let calendar = Calendar(env.date_system);
    let weekend = if intl {
        weekend_of(args.get(2))
    } else {
        weekend_of(None)
    };
    let holidays = holidays_of(args.get(if intl { 3 } else { 2 }));
    let (weekend, holidays) = match (weekend, holidays) {
        (Ok(weekend), Ok(holidays)) => (weekend, holidays),
        (Err(error), _) | (_, Err(error)) => return Value::Error(error),
    };
    let (start, end) = (number(&args[0]).floor(), number(&args[1]).floor());
    if start < 0.0 || end < 0.0 || start.max(end) > calendar.last() as f64 {
        return error(ErrorValue::Num);
    }
    let (first, last) = ((start.min(end)) as i64, (start.max(end)) as i64);
    let per_week = weekend.iter().filter(|off| !**off).count() as i64;
    // Whole weeks count the same wherever they start; the rest is walked.
    let weeks = (last - first + 1) / 7;
    let mut count = weeks * per_week;
    for serial in first + weeks * 7..=last {
        if weekday_index(calendar, serial).is_some_and(|day| !weekend[day]) {
            count += 1;
        }
    }
    count -= holidays
        .iter()
        .filter(|day| (first..=last).contains(day) && worked(calendar, &weekend, &[], **day))
        .count() as i64;
    Value::Number(if start <= end { count } else { -count } as f64)
}

/// `WORKDAY` and its `.INTL` form: the date `days` worked days from the
/// start (the start itself for 0).
fn workday(env: &Env, args: &[Arg], intl: bool) -> Value {
    let calendar = Calendar(env.date_system);
    let weekend = if intl {
        weekend_of(args.get(2))
    } else {
        weekend_of(None)
    };
    let holidays = holidays_of(args.get(if intl { 3 } else { 2 }));
    let (weekend, holidays) = match (weekend, holidays) {
        (Ok(weekend), Ok(holidays)) => (weekend, holidays),
        (Err(error), _) | (_, Err(error)) => return Value::Error(error),
    };
    let (start, days) = (number(&args[0]).floor(), number(&args[1]).trunc());
    if start < 0.0 || start > calendar.last() as f64 || days.abs() > 3_000_000.0 {
        return error(ErrorValue::Num);
    }
    let step = if days < 0.0 { -1 } else { 1 };
    let mut serial = start as i64;
    let mut left = days.abs() as i64;
    while left > 0 {
        serial += step;
        if !(0..=calendar.last()).contains(&serial) {
            return error(ErrorValue::Num);
        }
        if worked(calendar, &weekend, &holidays, serial) {
            left -= 1;
        }
    }
    Value::Number(serial as f64)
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
