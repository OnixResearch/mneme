//! Gregorian calendar arithmetic and TZif offset selection, without I/O.
//!
//! The desktop shell reads the local zone file and gives its bytes and the
//! current Unix time to this deterministic decoder.

const DAY_SECONDS: i64 = 86_400;

/// A Gregorian civil date.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    pub year: i64,
    pub month: u8,
    pub day: u8,
}

impl Date {
    /// A valid date, or `None` for an invalid month or day.
    pub fn new(year: i64, month: u8, day: u8) -> Option<Date> {
        let limit = days_in_month(year, month)?;
        (day > 0 && day <= limit).then_some(Date { year, month, day })
    }

    /// Move by calendar days, or `None` if the result cannot be represented.
    pub fn add_days(self, days: i64) -> Option<Date> {
        civil_from_days(days_from_civil(self)?.checked_add(days)?)
    }

    /// Format the date as `YYYY-MM-DD`.
    pub fn iso(self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

/// A Gregorian date and local clock time to minute precision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DateTime {
    pub date: Date,
    pub hour: u8,
    pub minute: u8,
}

impl DateTime {
    /// Convert Unix seconds using the offset in force in `tzif`.
    pub fn from_tzif(tzif: &[u8], timestamp: i64) -> Option<DateTime> {
        Self::from_seconds(timestamp, offset_at(tzif, timestamp)?)
    }

    /// Convert Unix seconds as UTC.
    pub fn utc(timestamp: i64) -> Option<DateTime> {
        Self::from_seconds(timestamp, 0)
    }

    /// Format the date as `YYYY-MM-DD`.
    pub fn date_text(self) -> String {
        self.date.iso()
    }

    /// Format the clock as `HH:mm`.
    pub fn time_text(self) -> String {
        format!("{:02}:{:02}", self.hour, self.minute)
    }

    fn from_seconds(timestamp: i64, offset: i32) -> Option<DateTime> {
        let local = timestamp.checked_add(i64::from(offset))?;
        let date = civil_from_days(local.div_euclid(DAY_SECONDS))?;
        let within = local.rem_euclid(DAY_SECONDS);
        Some(DateTime {
            date,
            hour: u8::try_from(within / 3_600).ok()?,
            minute: u8::try_from(within.rem_euclid(3_600) / 60).ok()?,
        })
    }
}

/// Offset in seconds at `timestamp`, or `None` for a malformed TZif file.
pub fn offset_at(tzif: &[u8], timestamp: i64) -> Option<i32> {
    let (table, footer) = parse_table(tzif)?;
    let mut selected = default_type(&table)?;
    let mut previous = None;
    let mut last = None;
    for position in 0..table.transition_count {
        let transition = transition_at(&table, position)?;
        if previous.is_some_and(|time| transition < time) {
            return None;
        }
        previous = Some(transition);
        if transition > timestamp {
            break;
        }
        selected = usize::from(*table.indices.get(position)?);
        if selected >= table.type_count {
            return None;
        }
        last = Some(transition);
    }
    let is_after = last.map_or(table.transition_count == 0, |time| timestamp > time);
    if is_after
        && let Some(footer) = footer
        && let Some(offset) = footer_offset(footer, timestamp)
    {
        return Some(offset);
    }
    type_at(&table, selected).map(|item| item.offset)
}

#[derive(Clone, Copy)]
struct Counts {
    gmt: usize,
    standard: usize,
    leap: usize,
    transitions: usize,
    types: usize,
    characters: usize,
}

struct Table<'a> {
    times: &'a [u8],
    indices: &'a [u8],
    types: &'a [u8],
    transition_count: usize,
    type_count: usize,
    time_size: usize,
}

#[derive(Clone, Copy)]
struct TypeInfo {
    offset: i32,
    is_dst: bool,
}

fn parse_table(data: &[u8]) -> Option<(Table<'_>, Option<&str>)> {
    let (version, first_counts, first_start) = header(data, 0)?;
    if matches!(version, b'2' | b'3' | b'4') {
        let second_header = block_end(first_start, first_counts, 4)?;
        let (second_version, counts, start) = header(data, second_header)?;
        if !matches!(second_version, b'2' | b'3' | b'4') {
            return None;
        }
        let (table, end) = block(data, start, counts, 8)?;
        Some((table, footer(data, end)))
    } else {
        let (table, _) = block(data, first_start, first_counts, 4)?;
        Some((table, None))
    }
}

fn header(data: &[u8], start: usize) -> Option<(u8, Counts, usize)> {
    let end = start.checked_add(44)?;
    let bytes = data.get(start..end)?;
    if bytes.get(0..4)? != b"TZif" {
        return None;
    }
    let counts = Counts {
        gmt: count(bytes, 20)?,
        standard: count(bytes, 24)?,
        leap: count(bytes, 28)?,
        transitions: count(bytes, 32)?,
        types: count(bytes, 36)?,
        characters: count(bytes, 40)?,
    };
    Some((*bytes.get(4)?, counts, end))
}

fn count(bytes: &[u8], start: usize) -> Option<usize> {
    usize::try_from(u32::from_be_bytes(
        bytes.get(start..start.checked_add(4)?)?.try_into().ok()?,
    ))
    .ok()
}

fn block_end(start: usize, counts: Counts, time_size: usize) -> Option<usize> {
    let times = counts.transitions.checked_mul(time_size)?;
    let types = counts.types.checked_mul(6)?;
    let leap_size = time_size.checked_add(4)?;
    let leaps = counts.leap.checked_mul(leap_size)?;
    start
        .checked_add(times)?
        .checked_add(counts.transitions)?
        .checked_add(types)?
        .checked_add(counts.characters)?
        .checked_add(leaps)?
        .checked_add(counts.standard)?
        .checked_add(counts.gmt)
}

fn block<'a>(
    data: &'a [u8],
    start: usize,
    counts: Counts,
    time_size: usize,
) -> Option<(Table<'a>, usize)> {
    if counts.types == 0 || counts.types > 256 {
        return None;
    }
    let (times, mut cursor) = take(data, start, counts.transitions.checked_mul(time_size)?)?;
    let (indices, next) = take(data, cursor, counts.transitions)?;
    cursor = next;
    let (types, next) = take(data, cursor, counts.types.checked_mul(6)?)?;
    cursor = next;
    cursor = take(data, cursor, counts.characters)?.1;
    let leap_size = time_size.checked_add(4)?;
    cursor = take(data, cursor, counts.leap.checked_mul(leap_size)?)?.1;
    cursor = take(data, cursor, counts.standard)?.1;
    cursor = take(data, cursor, counts.gmt)?.1;
    Some((
        Table {
            times,
            indices,
            types,
            transition_count: counts.transitions,
            type_count: counts.types,
            time_size,
        },
        cursor,
    ))
}

fn take(data: &[u8], start: usize, length: usize) -> Option<(&[u8], usize)> {
    let end = start.checked_add(length)?;
    Some((data.get(start..end)?, end))
}

fn footer(data: &[u8], start: usize) -> Option<&str> {
    let bytes = data.get(start..)?;
    if bytes.first() != Some(&b'\n') {
        return None;
    }
    let body = bytes.get(1..)?;
    let end = body.iter().position(|byte| *byte == b'\n')?;
    std::str::from_utf8(body.get(..end)?).ok()
}

fn transition_at(table: &Table<'_>, position: usize) -> Option<i64> {
    let start = position.checked_mul(table.time_size)?;
    let bytes = table
        .times
        .get(start..start.checked_add(table.time_size)?)?;
    if table.time_size == 8 {
        return Some(i64::from_be_bytes(bytes.try_into().ok()?));
    }
    let seconds = i32::from_be_bytes(bytes.try_into().ok()?);
    Some(i64::from(seconds))
}

fn type_at(table: &Table<'_>, position: usize) -> Option<TypeInfo> {
    let start = position.checked_mul(6)?;
    let record = table.types.get(start..start.checked_add(6)?)?;
    let raw: [u8; 4] = record.get(..4)?.try_into().ok()?;
    let is_dst = match *record.get(4)? {
        0 => false,
        1 => true,
        _ => return None,
    };
    Some(TypeInfo {
        offset: i32::from_be_bytes(raw),
        is_dst,
    })
}

fn default_type(table: &Table<'_>) -> Option<usize> {
    (0..table.type_count)
        .find(|position| type_at(table, *position).is_some_and(|item| !item.is_dst))
        .or(Some(0))
}

#[derive(Clone, Copy)]
enum Basis {
    Wall,
    Standard,
    Utc,
}

#[derive(Clone, Copy)]
enum DayRule {
    JulianNoLeap(u16),
    Julian(u16),
    MonthWeekday { month: u8, week: u8, weekday: u8 },
}

#[derive(Clone, Copy)]
struct Rule {
    day: DayRule,
    seconds: i32,
    basis: Basis,
}

#[derive(Clone, Copy)]
struct Posix {
    standard: i32,
    daylight: Option<i32>,
    start: Option<Rule>,
    end: Option<Rule>,
}

fn footer_offset(text: &str, timestamp: i64) -> Option<i32> {
    let rules = parse_posix(text)?;
    let Some(daylight) = rules.daylight else {
        return Some(rules.standard);
    };
    let year = DateTime::from_seconds(timestamp, rules.standard)?.date.year;
    let start = transition_time(rules.start?, year, rules.standard, rules.standard)?;
    let end = transition_time(rules.end?, year, daylight, rules.standard)?;
    let is_dst = if start < end {
        timestamp >= start && timestamp < end
    } else {
        timestamp >= start || timestamp < end
    };
    Some(if is_dst { daylight } else { rules.standard })
}

fn parse_posix(text: &str) -> Option<Posix> {
    let (_, rest) = abbreviation(text)?;
    let (standard_clock, rest) = clock(rest, 167)?;
    let standard = standard_clock.checked_neg()?;
    if rest.is_empty() {
        return Some(Posix {
            standard,
            daylight: None,
            start: None,
            end: None,
        });
    }
    let (_, rest) = abbreviation(rest)?;
    let (daylight, rest) = if rest.starts_with(',') {
        (standard.checked_add(3_600)?, rest)
    } else {
        let (clock, rest) = clock(rest, 167)?;
        (clock.checked_neg()?, rest)
    };
    let (start, end) = rule_pair(rest)?;
    Some(Posix {
        standard,
        daylight: Some(daylight),
        start: Some(start),
        end: Some(end),
    })
}

fn abbreviation(input: &str) -> Option<(&str, &str)> {
    if let Some(after) = input.strip_prefix('<') {
        let end = after.find('>')?;
        let name = after.get(..end)?;
        return (name.len() >= 3).then_some((name, after.get(end.checked_add(1)?..)?));
    }
    let length = input.bytes().take_while(u8::is_ascii_alphabetic).count();
    (length >= 3).then(|| input.split_at(length))
}

fn digits(input: &str) -> Option<(u32, &str)> {
    let length = input.bytes().take_while(u8::is_ascii_digit).count();
    if length == 0 {
        return None;
    }
    Some((input.get(..length)?.parse().ok()?, input.get(length..)?))
}

fn clock(input: &str, max_hour: u32) -> Option<(i32, &str)> {
    let (sign, rest) = match input.as_bytes().first() {
        Some(b'+') => (1_i32, input.get(1..)?),
        Some(b'-') => (-1_i32, input.get(1..)?),
        Some(_) | None => (1_i32, input),
    };
    let (hours, rest) = digits(rest)?;
    if hours > max_hour {
        return None;
    }
    let (minutes, rest) = optional_clock_field(rest)?;
    let (seconds, rest) = optional_clock_field(rest)?;
    if minutes > 59 || seconds > 59 {
        return None;
    }
    let total = hours
        .checked_mul(3_600)?
        .checked_add(minutes.checked_mul(60)?)?
        .checked_add(seconds)?;
    Some((i32::try_from(total).ok()?.checked_mul(sign)?, rest))
}

fn optional_clock_field(input: &str) -> Option<(u32, &str)> {
    let Some(rest) = input.strip_prefix(':') else {
        return Some((0, input));
    };
    digits(rest)
}

fn rule_pair(input: &str) -> Option<(Rule, Rule)> {
    let input = input.strip_prefix(',')?;
    let (start, end) = input.split_once(',')?;
    Some((rule(start)?, rule(end)?))
}

fn rule(input: &str) -> Option<Rule> {
    let (day, time) = input
        .split_once('/')
        .map_or((input, None), |(day, time)| (day, Some(time)));
    let (seconds, basis) = match time {
        Some(time) => transition_clock(time)?,
        None => (7_200, Basis::Wall),
    };
    Some(Rule {
        day: day_rule(day)?,
        seconds,
        basis,
    })
}

fn transition_clock(input: &str) -> Option<(i32, Basis)> {
    let suffix = input
        .chars()
        .last()
        .filter(|character| matches!(character, 'w' | 's' | 'u' | 'g' | 'z'));
    let clock_text = suffix.map_or(input, |character| {
        input.strip_suffix(character).unwrap_or(input)
    });
    let (seconds, rest) = clock(clock_text, 167)?;
    if !rest.is_empty() {
        return None;
    }
    let basis = match suffix {
        Some('s') => Basis::Standard,
        Some('u' | 'g' | 'z') => Basis::Utc,
        Some('w') | None => Basis::Wall,
        Some(_) => return None,
    };
    Some((seconds, basis))
}

fn day_rule(input: &str) -> Option<DayRule> {
    if let Some(input) = input.strip_prefix('M') {
        let mut fields = input.split('.');
        let (month, week, weekday) = (
            small_number(fields.next()?)?,
            small_number(fields.next()?)?,
            small_number(fields.next()?)?,
        );
        if fields.next().is_some() || !(1..=12).contains(&month) {
            return None;
        }
        return (1..=5)
            .contains(&week)
            .then_some(())
            .filter(|()| weekday <= 6)
            .map(|()| DayRule::MonthWeekday {
                month,
                week,
                weekday,
            });
    }
    if let Some(input) = input.strip_prefix('J') {
        let day = day_number(input)?;
        return (1..=365)
            .contains(&day)
            .then_some(DayRule::JulianNoLeap(day));
    }
    let day = day_number(input)?;
    (day <= 365).then_some(DayRule::Julian(day))
}

fn small_number(input: &str) -> Option<u8> {
    let (value, rest) = digits(input)?;
    if !rest.is_empty() {
        return None;
    }
    u8::try_from(value).ok()
}

fn day_number(input: &str) -> Option<u16> {
    let (value, rest) = digits(input)?;
    if !rest.is_empty() {
        return None;
    }
    u16::try_from(value).ok()
}

fn transition_time(rule: Rule, year: i64, wall_offset: i32, standard: i32) -> Option<i64> {
    let ordinal = ordinal(rule.day, year)?;
    let january = Date::new(year, 1, 1)?;
    let day = days_from_civil(january)?.checked_add(i64::from(ordinal))?;
    let local = day
        .checked_mul(DAY_SECONDS)?
        .checked_add(i64::from(rule.seconds))?;
    let offset = match rule.basis {
        Basis::Wall => wall_offset,
        Basis::Standard => standard,
        Basis::Utc => 0,
    };
    local.checked_sub(i64::from(offset))
}

fn ordinal(rule: DayRule, year: i64) -> Option<u16> {
    match rule {
        DayRule::JulianNoLeap(day) => {
            let is_leap_day = is_leap(year) && day >= 60;
            Some(day - 1 + if is_leap_day { 1 } else { 0 })
        }
        DayRule::Julian(day) => Some(day),
        DayRule::MonthWeekday {
            month,
            week,
            weekday,
        } => {
            let first = Date::new(year, month, 1)?;
            let first_weekday =
                u8::try_from((days_from_civil(first)?.checked_add(4)?).rem_euclid(7)).ok()?;
            let mut day = 1 + (weekday + 7 - first_weekday) % 7 + (week - 1) * 7;
            if week == 5 && day > days_in_month(year, month)? {
                day -= 7;
            }
            let target = Date::new(year, month, day)?;
            let january = Date::new(year, 1, 1)?;
            u16::try_from(days_from_civil(target)?.checked_sub(days_from_civil(january)?)?).ok()
        }
    }
}

fn days_from_civil(date: Date) -> Option<i64> {
    let year = date.year.checked_sub(i64::from(date.month <= 2))?;
    let era = year.div_euclid(400);
    let year_of_era = year.checked_sub(era.checked_mul(400)?)?;
    let month = i64::from(date.month);
    let adjusted_month = month + if month > 2 { -3 } else { 9 };
    let day_of_year = (153 * adjusted_month + 2) / 5 + i64::from(date.day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era.checked_mul(146_097)?
        .checked_add(day_of_era)?
        .checked_sub(719_468)
}

fn civil_from_days(days: i64) -> Option<Date> {
    let shifted = days.checked_add(719_468)?;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.checked_sub(era.checked_mul(146_097)?)?;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era.checked_mul(400)?;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_part = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_part + 2) / 5 + 1;
    let month = month_part + if month_part < 10 { 3 } else { -9 };
    if month <= 2 {
        year = year.checked_add(1)?;
    }
    Date::new(year, u8::try_from(month).ok()?, u8::try_from(day).ok()?)
}

fn days_in_month(year: i64, month: u8) -> Option<u8> {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => Some(31),
        4 | 6 | 9 | 11 => Some(30),
        2 => Some(if is_leap(year) { 29 } else { 28 }),
        _ => None,
    }
}

fn is_leap(year: i64) -> bool {
    year.rem_euclid(4) == 0 && (year.rem_euclid(100) != 0 || year.rem_euclid(400) == 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn timestamp(date: Date, hour: i64) -> i64 {
        days_from_civil(date).expect("date") * DAY_SECONDS + hour * 3_600
    }

    fn header(version: u8, transitions: u32, types: u32) -> Vec<u8> {
        let mut bytes = b"TZif".to_vec();
        bytes.push(version);
        bytes.extend([0; 15]);
        for count in [0, 0, 0, transitions, types, 0] {
            bytes.extend(count.to_be_bytes());
        }
        bytes
    }

    fn type_record(offset: i32, is_dst: u8) -> [u8; 6] {
        let mut record = [0; 6];
        record[..4].copy_from_slice(&offset.to_be_bytes());
        record[4] = is_dst;
        record
    }

    fn fixture() -> Vec<u8> {
        let mut bytes = header(b'2', 0, 1);
        bytes.extend(type_record(0, 0));
        bytes.extend(header(b'2', 2, 2));
        bytes.extend(1_000_i64.to_be_bytes());
        bytes.extend(2_000_i64.to_be_bytes());
        bytes.extend([1, 0]);
        bytes.extend(type_record(0, 0));
        bytes.extend(type_record(3_600, 1));
        bytes.extend(b"\nSTD0DST,M3.2.0/2,M11.1.0/2\n");
        bytes
    }

    #[test]
    fn gregorian_dates_cover_epoch_leap_days_and_year_edges() {
        let epoch = DateTime::utc(0).expect("epoch");
        assert_eq!(epoch.date, Date::new(1970, 1, 1).expect("date"));
        assert_eq!(
            Date::new(2000, 2, 29).expect("leap day").add_days(1),
            Date::new(2000, 3, 1)
        );
        assert_eq!(
            Date::new(1999, 12, 31).expect("year end").add_days(1),
            Date::new(2000, 1, 1)
        );
        assert_eq!(Date::new(1900, 2, 29), None);
        assert_eq!(
            Date::new(2000, 2, 29).expect("leap day").add_days(-1),
            Date::new(2000, 2, 28)
        );
    }

    #[test]
    fn version_two_table_selects_64_bit_transitions_and_footer_rules() {
        let data = fixture();
        assert_eq!(offset_at(&data, 999), Some(0));
        assert_eq!(offset_at(&data, 1_000), Some(3_600));
        assert_eq!(offset_at(&data, 2_000), Some(0));
        let january = timestamp(Date::new(2026, 1, 15).expect("January"), 12);
        let july = timestamp(Date::new(2026, 7, 15).expect("July"), 12);
        assert_eq!(
            DateTime::from_tzif(&data, january).expect("winter").hour,
            12
        );
        assert_eq!(offset_at(&data, january), Some(0));
        assert_eq!(offset_at(&data, july), Some(3_600));
        assert_eq!(DateTime::from_tzif(&data, july).expect("summer").hour, 13);
    }

    #[test]
    fn malformed_tzif_is_not_treated_as_a_zone() {
        assert_eq!(offset_at(b"not a zone", 0), None);
        let mut data = fixture();
        data.truncate(90);
        assert_eq!(offset_at(&data, 10_000), None);
    }
}
