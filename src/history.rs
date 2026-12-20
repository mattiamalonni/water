//! Pure history maths: turns the per-day counts into the bars, title and
//! summary numbers shown in the settings panel. No UI code in here.

use crate::i18n::Strings;
use std::collections::BTreeMap;
use time::{Date, Duration, Month};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Period {
    Week,
    Month,
    Year,
}

/// Per-day counts (`YYYY-MM-DD` → count) for each way a reminder can end.
/// A reminder nobody answered counts as dismissed.
pub struct Data<'a> {
    pub drank: &'a BTreeMap<String, u32>,
    pub snoozed: &'a BTreeMap<String, u32>,
    pub dismissed: &'a BTreeMap<String, u32>,
}

#[derive(Debug, Clone, Default)]
pub struct Bar {
    pub label: String,
    /// Longer name for the hover bubble ("16 Dec", "December").
    pub title: String,
    pub drank: u32,
    pub snoozed: u32,
    pub dismissed: u32,
    /// Starts after today: drawn as an empty slot.
    pub future: bool,
    /// Contains today.
    pub current: bool,
    /// `YYYY-MM-DD` of the day this bar stands for (week and month views, not
    /// future days): the bars that can be edited.
    pub date: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct View {
    pub bars: Vec<Bar>,
    pub title: String,
    pub drank: u32,
    pub snoozed: u32,
    pub dismissed: u32,
    /// Glasses per elapsed day of the period.
    pub average: f64,
    /// Daily goal line (when each bar is one day).
    pub goal: Option<u32>,
    /// Stepping forward would go past the current period.
    pub can_next: bool,
}

pub fn parse_date(text: &str) -> Option<Date> {
    let mut parts = text.split('-');
    let year = parts.next()?.parse().ok()?;
    let month = Month::try_from(parts.next()?.parse::<u8>().ok()?).ok()?;
    let day = parts.next()?.parse().ok()?;
    Date::from_calendar_date(year, month, day).ok()
}

pub fn today() -> Date {
    time::OffsetDateTime::now_local()
        .unwrap_or_else(|_| time::OffsetDateTime::now_utc())
        .date()
}

fn first_of_month(year: i32, month: Month) -> Date {
    Date::from_calendar_date(year, month, 1).expect("valid first of month")
}

/// `offset` periods before the current one (0 = current).
pub fn build(
    data: &Data,
    period: Period,
    offset: u32,
    today: Date,
    goal: u32,
    s: &Strings,
) -> View {
    let offset_i = offset as i32;
    let (start, end, slots) = match period {
        Period::Week => {
            let monday = today
                - Duration::days(today.weekday().number_days_from_monday() as i64)
                - Duration::weeks(offset as i64);
            (monday, monday + Duration::days(6), 7)
        }
        Period::Month => {
            let index = today.year() * 12 + (today.month() as i32 - 1) - offset_i;
            let (year, month) = (
                index.div_euclid(12),
                Month::try_from(index.rem_euclid(12) as u8 + 1).unwrap(),
            );
            let start = first_of_month(year, month);
            let next = if month == Month::December {
                first_of_month(year + 1, Month::January)
            } else {
                first_of_month(year, month.next())
            };
            let end = next - Duration::days(1);
            (start, end, end.day() as usize)
        }
        Period::Year => {
            let year = today.year() - offset_i;
            (
                first_of_month(year, Month::January),
                Date::from_calendar_date(year, Month::December, 31).unwrap(),
                12,
            )
        }
    };

    let mut bars: Vec<Bar> = (0..slots)
        .map(|i| {
            let title = match period {
                Period::Year => s.months[i].to_string(),
                _ => {
                    let day = match period {
                        Period::Week => start + Duration::days(i as i64),
                        _ => start + Duration::days(i as i64),
                    };
                    crate::i18n::fill(
                        s.fmt_day_month,
                        &[
                            ("d", day.day().to_string()),
                            ("m", s.months_short[day.month() as usize - 1].to_string()),
                        ],
                    )
                }
            };
            let (label, first_day) = match period {
                Period::Week => (s.weekdays[i].to_string(), start + Duration::days(i as i64)),
                Period::Month => ((i + 1).to_string(), start + Duration::days(i as i64)),
                Period::Year => (
                    s.months_short[i].to_string(),
                    first_of_month(start.year(), Month::try_from(i as u8 + 1).unwrap()),
                ),
            };
            let last_day = match period {
                Period::Year => {
                    let next = if i == 11 {
                        first_of_month(start.year() + 1, Month::January)
                    } else {
                        first_of_month(start.year(), Month::try_from(i as u8 + 2).unwrap())
                    };
                    next - Duration::days(1)
                }
                _ => first_day,
            };
            Bar {
                label,
                title,
                drank: 0,
                snoozed: 0,
                dismissed: 0,
                future: first_day > today,
                current: first_day <= today && today <= last_day,
                date: (period != Period::Year && first_day <= today).then(|| first_day.to_string()),
            }
        })
        .collect();

    let slot_of = |date: Date| match period {
        Period::Week => (date - start).whole_days() as usize,
        Period::Month => date.day() as usize - 1,
        Period::Year => date.month() as usize - 1,
    };
    let (lo, hi) = (start.to_string(), end.to_string());
    let mut totals = [0u32; 3];
    for (series, map) in [data.drank, data.snoozed, data.dismissed]
        .into_iter()
        .enumerate()
    {
        for (key, &value) in map.range(lo.clone()..=hi.clone()) {
            let Some(date) = parse_date(key) else {
                continue;
            };
            let Some(bar) = bars.get_mut(slot_of(date)) else {
                continue;
            };
            match series {
                0 => bar.drank += value,
                1 => bar.snoozed += value,
                _ => bar.dismissed += value,
            }
            totals[series] += value;
        }
    }
    let [drank, snoozed, dismissed] = totals;

    let elapsed_days = ((end.min(today) - start).whole_days() + 1).max(0) as f64;
    let average = if elapsed_days > 0.0 {
        drank as f64 / elapsed_days
    } else {
        0.0
    };

    let fill = crate::i18n::fill;
    let title = match period {
        Period::Week if start.month() == end.month() => fill(
            s.fmt_week_same,
            &[
                ("d1", start.day().to_string()),
                ("d2", end.day().to_string()),
                ("m", s.months_of[end.month() as usize - 1].to_string()),
                ("y", end.year().to_string()),
            ],
        ),
        Period::Week => fill(
            s.fmt_week_cross,
            &[
                ("d1", start.day().to_string()),
                ("d2", end.day().to_string()),
                ("m1", s.months_short[start.month() as usize - 1].to_string()),
                ("m2", s.months_short[end.month() as usize - 1].to_string()),
                ("y", end.year().to_string()),
            ],
        ),
        Period::Month => {
            let name = s.months[start.month() as usize - 1];
            let mut chars = name.chars();
            let name = chars
                .next()
                .map(|c| c.to_uppercase().collect::<String>() + chars.as_str())
                .unwrap_or_default();
            fill(s.fmt_month, &[("m", name), ("y", start.year().to_string())])
        }
        Period::Year => start.year().to_string(),
    };

    View {
        bars,
        title,
        drank,
        snoozed,
        dismissed,
        average,
        goal: (period != Period::Year).then_some(goal),
        can_next: offset > 0,
    }
}

/// The goal that applied on `day`: the one recorded then, else `fallback`.
fn goal_on(goals: &BTreeMap<String, u32>, day: &str, fallback: u32) -> u32 {
    goals.get(day).copied().unwrap_or(fallback)
}

/// Consecutive days that reached their goal, counting back from today. Each
/// day is judged against the goal in force *that day* (`goals`), so raising
/// the goal today doesn't break last week's streak. Today only extends the
/// streak once its goal is met; until then yesterday's streak still stands.
pub fn streak(
    drank: &BTreeMap<String, u32>,
    goals: &BTreeMap<String, u32>,
    fallback_goal: u32,
    today: Date,
) -> u32 {
    let met = |day: Date| {
        let key = day.to_string();
        drank
            .get(&key)
            .is_some_and(|&n| n >= goal_on(goals, &key, fallback_goal))
    };
    let mut day = if met(today) {
        today
    } else {
        today - Duration::days(1)
    };
    let mut count = 0;
    while met(day) {
        count += 1;
        day -= Duration::days(1);
    }
    count
}

/// Numbers for the Sunday-evening summary of the week that contains `today`.
pub struct WeekSummary {
    pub total: u32,
    pub average: f64,
    pub days_at_goal: u32,
    pub previous_total: u32,
}

pub fn week_summary(
    drank: &BTreeMap<String, u32>,
    goals: &BTreeMap<String, u32>,
    goal: u32,
    today: Date,
    s: &Strings,
) -> WeekSummary {
    let none = BTreeMap::new();
    let data = Data {
        drank,
        snoozed: &none,
        dismissed: &none,
    };
    let this = build(&data, Period::Week, 0, today, goal, s);
    let last = build(&data, Period::Week, 1, today, goal, s);
    WeekSummary {
        total: this.drank,
        average: this.average,
        days_at_goal: this
            .bars
            .iter()
            .filter(|b| {
                b.date
                    .as_deref()
                    .is_some_and(|day| b.drank >= goal_on(goals, day, goal))
            })
            .count() as u32,
        previous_total: last.drank,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n;

    fn map(entries: &[(&str, u32)]) -> BTreeMap<String, u32> {
        entries.iter().map(|(k, v)| (k.to_string(), *v)).collect()
    }

    #[test]
    fn week_runs_monday_to_sunday() {
        i18n::set("en");
        let today = Date::from_calendar_date(2026, Month::December, 18).unwrap(); // Friday
        let drank = map(&[("2026-12-14", 3), ("2026-12-18", 5), ("2026-12-13", 9)]);
        let snoozed = map(&[("2026-12-15", 2)]);
        let dismissed = map(&[("2026-12-16", 4), ("2026-12-13", 7)]);
        let data = Data {
            drank: &drank,
            snoozed: &snoozed,
            dismissed: &dismissed,
        };

        let view = build(&data, Period::Week, 0, today, 8, i18n::t());
        assert_eq!(view.bars.len(), 7);
        assert_eq!(view.bars[0].drank, 3);
        assert_eq!(view.bars[4].drank, 5);
        assert!(view.bars[4].current && view.bars[5].future);
        // Sunday the 13th belongs to the previous week, for every metric.
        assert_eq!((view.drank, view.snoozed, view.dismissed), (8, 2, 4));
        assert_eq!(view.goal, Some(8));
        assert_eq!(view.title, "14–20 December 2026");

        // All three series sit in the same bars.
        assert_eq!(view.bars[1].snoozed, 2);
        assert_eq!(view.bars[2].dismissed, 4);
    }

    #[test]
    fn month_and_year_roll_back_across_years() {
        i18n::set("en");
        let today = Date::from_calendar_date(2026, Month::January, 10).unwrap();
        let drank = map(&[("2025-12-31", 4), ("2025-12-01", 2), ("2025-06-15", 7)]);
        let none = BTreeMap::new();
        let data = Data {
            drank: &drank,
            snoozed: &none,
            dismissed: &none,
        };
        let month = build(&data, Period::Month, 1, today, 8, i18n::t());
        assert_eq!(month.bars.len(), 31);
        assert_eq!(month.drank, 6);
        assert_eq!(month.title, "December 2025");
        assert!(month.can_next);
        let year = build(&data, Period::Year, 1, today, 8, i18n::t());
        assert_eq!(year.bars[5].drank, 7);
        assert_eq!(year.bars[11].drank, 6);
        assert_eq!(year.goal, None);
    }

    #[test]
    fn streak_counts_back_from_today_or_yesterday() {
        let none_goals = BTreeMap::new();
        let today = Date::from_calendar_date(2026, Month::December, 18).unwrap();
        let drank = map(&[
            ("2026-12-14", 9), // met, but the 15th was missed
            ("2026-12-16", 8),
            ("2026-12-17", 10),
        ]);
        // Today not met yet: the streak that ended yesterday still stands.
        assert_eq!(streak(&drank, &none_goals, 8, today), 2);
        // Once today is met it grows.
        let mut with_today = drank.clone();
        with_today.insert("2026-12-18".into(), 8);
        assert_eq!(streak(&with_today, &none_goals, 8, today), 3);
        // Yesterday missed: streak is over.
        assert_eq!(streak(&map(&[("2026-12-16", 9)]), &none_goals, 8, today), 0);
        // Raising the goal shortens it.
        assert_eq!(streak(&drank, &none_goals, 9, today), 1);
        // A day keeps the goal it had: raising today's goal doesn't undo the past.
        let goals = map(&[("2026-12-14", 8), ("2026-12-16", 8), ("2026-12-17", 8)]);
        assert_eq!(streak(&drank, &goals, 12, today), 2);
    }

    #[test]
    fn week_summary_compares_with_previous_week() {
        i18n::set("en");
        let today = Date::from_calendar_date(2026, Month::December, 20).unwrap(); // Sunday
        let drank = map(&[
            ("2026-12-14", 8),
            ("2026-12-15", 9),
            ("2026-12-16", 4),
            ("2026-12-10", 5),
        ]);
        let summary = week_summary(&drank, &BTreeMap::new(), 8, today, i18n::t());
        assert_eq!(summary.total, 21);
        assert_eq!(summary.days_at_goal, 2);
        assert_eq!(summary.previous_total, 5);
        assert!((summary.average - 3.0).abs() < 1e-9);
    }

    #[test]
    fn titles_use_each_language_s_date_pattern() {
        let none = BTreeMap::new();
        let data = Data {
            drank: &none,
            snoozed: &none,
            dismissed: &none,
        };
        let today = Date::from_calendar_date(2026, Month::December, 18).unwrap();
        let week = |code: &str| {
            build(
                &data,
                Period::Week,
                0,
                today,
                8,
                crate::i18n::strings_for(code),
            )
            .title
        };
        assert_eq!(week("pl"), "14–20 grudnia 2026"); // genitive after a day number
        assert_eq!(week("ru"), "14–20 декабря 2026");
        assert_eq!(week("ja"), "2026年12月14日〜20日");
        assert_eq!(week("zh"), "2026年12月14日–20日");
        let month = |code: &str| {
            build(
                &data,
                Period::Month,
                0,
                today,
                8,
                crate::i18n::strings_for(code),
            )
            .title
        };
        assert_eq!(month("ru"), "Декабрь 2026");
        assert_eq!(month("ja"), "2026年12月");
        // Bar titles for single days.
        let bar = build(
            &data,
            Period::Week,
            0,
            today,
            8,
            crate::i18n::strings_for("ja"),
        )
        .bars[4]
            .title
            .clone();
        assert_eq!(bar, "12月18日");
    }
}
