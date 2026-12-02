use chrono::{DateTime, Duration, LocalResult, NaiveDate, NaiveDateTime, TimeZone, Utc};

use crate::model::{Project, Schedule};

/// Next instant at which a project with `schedule` should run.
/// `None` for manual schedules and invalid values.
pub fn next_run<Tz: TimeZone>(
    schedule: &Schedule,
    last_started: Option<DateTime<Utc>>,
    app_started: DateTime<Utc>,
    tz: &Tz,
) -> Option<DateTime<Utc>> {
    match schedule {
        Schedule::Manual => None,
        Schedule::Interval { minutes } => match last_started {
            Some(last) => last.checked_add_signed(Duration::minutes(i64::from(*minutes))),
            None => Some(app_started),
        },
        Schedule::Daily { hour, minute } => {
            if *hour > 23 || *minute > 59 {
                return None;
            }
            let reference = last_started.unwrap_or(app_started);
            let date = reference.with_timezone(tz).date_naive();
            let candidate = resolve_local(tz, date, *hour, *minute)?;
            if candidate > reference {
                return Some(candidate);
            }
            let next_date = date.succ_opt()?;
            resolve_local(tz, next_date, *hour, *minute)
        }
    }
}

fn resolve_local<Tz: TimeZone>(
    tz: &Tz,
    date: NaiveDate,
    hour: u8,
    minute: u8,
) -> Option<DateTime<Utc>> {
    let naive = date.and_hms_opt(u32::from(hour), u32::from(minute), 0)?;
    let local = match tz.from_local_datetime(&naive) {
        LocalResult::None => {
            let shifted: NaiveDateTime = naive.checked_add_signed(Duration::hours(1))?;
            tz.from_local_datetime(&shifted).earliest()?
        }
        other => other.earliest()?,
    };
    Some(local.with_timezone(&Utc))
}

/// True when the project is active and its next run is at or before `now`.
pub fn is_due<Tz: TimeZone>(
    project: &Project,
    now: DateTime<Utc>,
    app_started: DateTime<Utc>,
    tz: &Tz,
) -> bool {
    if !project.active {
        return false;
    }
    let last_started = project.last_run.as_ref().map(|r| r.started_at);
    next_run(&project.schedule, last_started, app_started, tz).is_some_and(|t| t <= now)
}
