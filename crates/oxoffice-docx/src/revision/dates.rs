//! Dates of revisions: parsing, ordering and writing RFC 3339.

use super::*;

impl Instant {
    pub(super) fn parse(value: &str) -> Result<Self> {
        parse_rfc3339(value)
            .ok_or_else(|| Error::Other(format!("invalid RFC 3339 revision timestamp: {value}")))
    }
}

pub(crate) fn parse_rfc3339(value: &str) -> Option<Instant> {
    let separator = value
        .as_bytes()
        .iter()
        .position(|byte| matches!(byte, b'T' | b't'))?;
    if value.as_bytes()[separator + 1..]
        .iter()
        .any(|byte| matches!(byte, b'T' | b't'))
    {
        return None;
    }
    let date = &value[..separator];
    let time_and_zone = &value[separator + 1..];
    let date = date.as_bytes();
    if date.len() != 10
        || date[4] != b'-'
        || date[7] != b'-'
        || !date[..4].iter().all(u8::is_ascii_digit)
        || !date[5..7].iter().all(u8::is_ascii_digit)
        || !date[8..].iter().all(u8::is_ascii_digit)
    {
        return None;
    }
    let year: i64 = std::str::from_utf8(&date[..4]).ok()?.parse().ok()?;
    let month: u32 = std::str::from_utf8(&date[5..7]).ok()?.parse().ok()?;
    let day: u32 = std::str::from_utf8(&date[8..]).ok()?.parse().ok()?;
    if !(1..=12).contains(&month) || day == 0 || day > days_in_month(year, month) {
        return None;
    }

    let (time, offset_seconds) = if let Some(time) = time_and_zone
        .strip_suffix('Z')
        .or_else(|| time_and_zone.strip_suffix('z'))
    {
        (time, 0i64)
    } else {
        if time_and_zone.len() < 6 {
            return None;
        }
        let position = time_and_zone.len() - 6;
        let sign = if time_and_zone.as_bytes()[position] == b'+' {
            1i64
        } else if time_and_zone.as_bytes()[position] == b'-' {
            -1i64
        } else {
            return None;
        };
        let offset = &time_and_zone[position + 1..];
        if offset.len() != 5
            || offset.as_bytes()[2] != b':'
            || !offset[..2].bytes().all(|byte| byte.is_ascii_digit())
            || !offset[3..].bytes().all(|byte| byte.is_ascii_digit())
        {
            return None;
        }
        let (hours, minutes) = offset.split_once(':')?;
        let hours: i64 = hours.parse().ok()?;
        let minutes: i64 = minutes.parse().ok()?;
        if hours > 23 || minutes > 59 {
            return None;
        }
        (
            &time_and_zone[..position],
            sign * (hours * 3600 + minutes * 60),
        )
    };

    let (clock, fraction) = time
        .split_once('.')
        .map_or((time, ""), |(clock, fraction)| (clock, fraction));
    let clock = clock.as_bytes();
    if clock.len() != 8
        || clock[2] != b':'
        || clock[5] != b':'
        || !clock[..2].iter().all(u8::is_ascii_digit)
        || !clock[3..5].iter().all(u8::is_ascii_digit)
        || !clock[6..].iter().all(u8::is_ascii_digit)
        || (time.contains('.')
            && (fraction.is_empty() || !fraction.bytes().all(|byte| byte.is_ascii_digit())))
    {
        return None;
    }
    let hour: i64 = std::str::from_utf8(&clock[..2]).ok()?.parse().ok()?;
    let minute: i64 = std::str::from_utf8(&clock[3..5]).ok()?.parse().ok()?;
    let second: i64 = std::str::from_utf8(&clock[6..]).ok()?.parse().ok()?;
    if hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let days = days_from_civil(year, month, day);
    let seconds = days
        .checked_mul(86_400)?
        .checked_add(hour.checked_mul(3600)?)?
        .checked_add(minute.checked_mul(60)?)?
        .checked_add(second)?
        .checked_sub(offset_seconds)?;
    Some(Instant {
        seconds,
        fraction: fraction.trim_end_matches('0').to_owned(),
    })
}

impl Ord for Instant {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.seconds.cmp(&other.seconds).then_with(|| {
            let length = self.fraction.len().max(other.fraction.len());
            (0..length)
                .map(|index| {
                    self.fraction
                        .as_bytes()
                        .get(index)
                        .copied()
                        .unwrap_or(b'0')
                        .cmp(
                            &other
                                .fraction
                                .as_bytes()
                                .get(index)
                                .copied()
                                .unwrap_or(b'0'),
                        )
                })
                .find(|ordering| !ordering.is_eq())
                .unwrap_or(std::cmp::Ordering::Equal)
        })
    }
}

impl PartialOrd for Instant {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = year - i64::from(month <= 2);
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month = i64::from(month);
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// The year, month and day of `days` since 1970-01-01, the inverse of
/// [`days_from_civil`].
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    (year_of_era + era * 400 + i64::from(month <= 2), month, day)
}

/// A story part's XML with `w16du:dateUtc`, its date in UTC, on each dated
/// revision of these ids that has none, as Word writes it beside the local
/// `w:date` (the part's root then declares `w16du`), `None` when none takes
/// one; and the ids of these the part holds. The revisions are those
/// oxoffice wrote: a producer's own are left as they are, and so are the
/// range marks of a move, which Word writes with `w:date` alone (W7).
pub(crate) fn dated_in_utc(
    xml: &[u8],
    ids: &HashSet<i64>,
) -> Result<(Option<Vec<u8>>, HashSet<i64>)> {
    let tree = XmlTree::parse(xml)?;
    let (mut inserts, mut held) = (Vec::new(), HashSet::new());
    for element in &tree.elements {
        let Some(metadata) = element.revision.as_ref().filter(|_| element.word) else {
            continue;
        };
        if !ids.contains(&metadata.id) {
            continue;
        }
        held.insert(metadata.id);
        let Some(date) = &metadata.timestamp else {
            continue;
        };
        let Some(utc) = utc_rfc3339(date) else {
            continue;
        };
        let tag = oxoffice_core::xml_element::start_tag(&xml[element.start..])?;
        let mut reader = oxoffice_core::xml_reader::Reader::from_reader(
            &xml[element.start..element.start + tag.range.end],
        );
        let dated = match reader
            .verbatim()
            .read_event()
            .map_err(|error| Error::Other(error.to_string()))?
        {
            quick_xml::events::Event::Start(start) | quick_xml::events::Event::Empty(start) => {
                start
                    .attributes()
                    .flatten()
                    .any(|attribute| attribute.key.local_name().as_ref() == b"dateUtc")
            }
            _ => true,
        };
        if !dated {
            inserts.push((element.start + tag.attributes_end, utc));
        }
    }
    if inserts.is_empty() {
        return Ok((None, held));
    }
    let mut out = Vec::with_capacity(xml.len() + inserts.len() * 40);
    let mut cursor = 0;
    for (at, utc) in inserts {
        out.extend_from_slice(&xml[cursor..at]);
        out.extend_from_slice(format!(r#" w16du:dateUtc="{utc}""#).as_bytes());
        cursor = at;
    }
    out.extend_from_slice(&xml[cursor..]);
    Ok((Some(out), held))
}

/// The current time as an RFC 3339 UTC timestamp to the second, the form
/// Word writes in `w:date`.
pub(crate) fn rfc3339_now() -> Result<String> {
    // `SystemTime::now` panics where there is no clock, as in a browser.
    if cfg!(all(target_arch = "wasm32", target_os = "unknown")) {
        return Err(Error::Other(
            "the current time is not available on this platform: pass a date, or none".to_owned(),
        ));
    }
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|error| Error::Other(format!("the system clock is before 1970: {error}")))?
        .as_secs();
    let days = i64::try_from(seconds / 86_400)
        .map_err(|error| Error::Other(format!("the system clock is out of range: {error}")))?;
    let (year, month, day) = civil_from_days(days);
    let second_of_day = seconds % 86_400;
    Ok(format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        second_of_day / 3_600,
        second_of_day % 3_600 / 60,
        second_of_day % 60
    ))
}

/// The instant of RFC 3339 timestamp `value` in UTC, `Z` and its fraction of
/// a second as given, as Word writes a comment's `dateUtc` beside its local
/// `w:date`; `None` for a timestamp that is not RFC 3339 or before year 0.
pub(crate) fn utc_rfc3339(value: &str) -> Option<String> {
    let instant = parse_rfc3339(value)?;
    let (year, month, day) = civil_from_days(instant.seconds.div_euclid(86_400));
    let second_of_day = instant.seconds.rem_euclid(86_400);
    let fraction = match instant.fraction.is_empty() {
        true => String::new(),
        false => format!(".{}", instant.fraction),
    };
    (0..=9999).contains(&year).then(|| {
        format!(
            "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}{fraction}Z",
            second_of_day / 3_600,
            second_of_day % 3_600 / 60,
            second_of_day % 60
        )
    })
}
