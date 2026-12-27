//! When a schedule is due: the five fields of cron, in the time of this computer.

use chrono::{DateTime, Datelike, Days, Duration, Local, TimeZone, Timelike};

#[derive(Debug, PartialEq)]
pub struct Cron {
    minutes: Vec<u32>,
    hours: Vec<u32>,
    days: Vec<u32>,
    months: Vec<u32>,
    /// Sunday is 0.
    weekdays: Vec<u32>,
    any_day: bool,
    any_weekday: bool,
}

/// February 29 can be eight years away.
const MAX_DAYS: u64 = 366 * 8 + 2;

fn field(text: &str, min: u32, max: u32) -> Option<Vec<u32>> {
    let mut all = Vec::new();
    for part in text.split(',') {
        let (range, step) = match part.split_once('/') {
            Some((range, step)) => (range, step.parse().ok().filter(|step| *step > 0)?),
            None => (part, 1),
        };
        let (from, to) = match range.split_once('-') {
            _ if range == "*" => (min, max),
            Some((from, to)) => (from.parse().ok()?, to.parse().ok()?),
            None => {
                let one = range.parse().ok()?;
                (one, if part.contains('/') { max } else { one })
            }
        };
        if from < min || to > max || from > to {
            return None;
        }
        all.extend((from..=to).step_by(step));
    }
    all.sort_unstable();
    all.dedup();
    Some(all)
}

impl Cron {
    pub fn parse(text: &str) -> Option<Self> {
        let fields: Vec<&str> = text.split_whitespace().collect();
        let [minute, hour, day, month, weekday] = fields.as_slice() else { return None };
        let mut weekdays: Vec<u32> = field(weekday, 0, 7)?.into_iter().map(|day| day % 7).collect();
        weekdays.sort_unstable();
        weekdays.dedup();
        Some(Self {
            minutes: field(minute, 0, 59)?,
            hours: field(hour, 0, 23)?,
            days: field(day, 1, 31)?,
            months: field(month, 1, 12)?,
            weekdays,
            any_day: day.starts_with('*'),
            any_weekday: weekday.starts_with('*'),
        })
    }

    pub fn after(&self, time: DateTime<Local>) -> Option<DateTime<Local>> {
        let today = time.date_naive();
        (0..MAX_DAYS).filter_map(|days| today.checked_add_days(Days::new(days))).find_map(|date| {
            let (day, weekday) = (self.days.contains(&date.day()), self.weekdays.contains(&date.weekday().num_days_from_sunday()));
            // With both given, one is enough
            let due = if self.any_day || self.any_weekday { day && weekday } else { day || weekday };
            if !due || !self.months.contains(&date.month()) {
                return None;
            }
            let first = if date == today { time.hour() } else { 0 };
            self.hours.iter().filter(|hour| **hour >= first).find_map(|hour| {
                self.minutes.iter().find_map(|minute| {
                    // Some times do not exist when the clocks change
                    let at = Local.from_local_datetime(&date.and_hms_opt(*hour, *minute, 0)?).earliest()?;
                    (at > time).then_some(at)
                })
            })
        })
    }

    /// The last time that was due from `from` until `to`.
    pub fn last(&self, from: DateTime<Local>, to: DateTime<Local>) -> Option<DateTime<Local>> {
        let mut last = None;
        let mut time = from - Duration::seconds(1);
        while let Some(next) = self.after(time).filter(|next| *next <= to) {
            last = Some(next);
            time = next;
        }
        last
    }

    /// Whether two times are closer together than `gap`.
    pub fn more_often_than(&self, gap: Duration, now: DateTime<Local>) -> bool {
        let mut time = now;
        (0..200).any(|round| {
            let Some(next) = self.after(time) else { return false };
            let close = round > 0 && next - time < gap;
            time = next;
            close
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> DateTime<Local> {
        Local.from_local_datetime(&chrono::NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").unwrap()).unwrap()
    }

    fn next(cron: &str, from: &str) -> DateTime<Local> {
        Cron::parse(cron).unwrap().after(at(from)).unwrap()
    }

    #[test]
    fn finds_the_next_time() {
        // A Friday
        assert_eq!(next("0 9 * * *", "2027-01-01 09:00"), at("2027-01-02 09:00"));
        assert_eq!(next("0 9 * * 1-5", "2027-01-01 10:00"), at("2027-01-04 09:00"));
        assert_eq!(next("30 * * * *", "2027-01-01 23:30"), at("2027-01-02 00:30"));
        assert_eq!(next("0 8-20/4 * * 7", "2027-01-01 00:00"), at("2027-01-03 08:00"));
        assert_eq!(next("0 0 29 2 *", "2027-01-01 00:00"), at("2028-02-29 00:00"));
        // The 13th or a Friday
        assert_eq!(next("0 0 13 * 5", "2027-01-08 00:00"), at("2027-01-13 00:00"));
        assert!(Cron::parse("0 0 31 2 *").unwrap().after(at("2027-01-01 00:00")).is_none());
    }

    #[test]
    fn refuses_what_is_no_cron() {
        for text in ["", "* * * *", "60 * * * *", "* 24 * * *", "* * 0 * *", "a * * * *", "5-1 * * * *", "*/0 * * * *", "* * * * 8", "-1 * * * *"] {
            assert_eq!(Cron::parse(text), None, "{text}");
        }
    }

    #[test]
    fn finds_what_was_missed_last() {
        let cron = Cron::parse("0 9 * * *").unwrap();
        assert_eq!(cron.last(at("2027-01-01 09:00"), at("2027-01-04 08:00")), Some(at("2027-01-03 09:00")));
        assert_eq!(cron.last(at("2027-01-01 09:00"), at("2027-01-01 09:00")), Some(at("2027-01-01 09:00")));
        assert_eq!(cron.last(at("2027-01-01 10:00"), at("2027-01-01 11:00")), None);
    }

    #[test]
    fn knows_what_is_too_often() {
        let often = |cron: &str| Cron::parse(cron).unwrap().more_often_than(Duration::minutes(10), at("2027-01-01 00:00"));
        assert!(often("* * * * *") && often("0,5 9 * * *") && often("59,0 * * * *"));
        assert!(!often("*/10 * * * *") && !often("0 9 * * *"));
    }
}
