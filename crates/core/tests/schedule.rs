use backup_core::{Project, RunStatus, RunSummary, Schedule, is_due, next_run};
use chrono::{DateTime, FixedOffset, TimeZone, Utc};
use chrono_tz::Europe::Berlin;
use std::path::PathBuf;
use uuid::Uuid;

fn utc(y: i32, m: u32, d: u32, h: u32, mi: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(y, m, d, h, mi, 0).unwrap()
}

fn project(schedule: Schedule, active: bool, last: Option<DateTime<Utc>>) -> Project {
    let id = Uuid::new_v4();
    Project {
        id,
        name: "p".into(),
        source: PathBuf::from("/s"),
        destination: PathBuf::from("/d"),
        template: "general".into(),
        ignore_patterns: vec![],
        respect_gitignore: true,
        schedule,
        active,
        last_run: last.map(|t| RunSummary {
            project_id: id,
            started_at: t,
            finished_at: t,
            status: RunStatus::Success,
            files_scanned: 0,
            files_copied: 0,
            bytes_copied: 0,
            error_count: 0,
            errors: vec![],
            failure: None,
        }),
        last_success_at: None,
    }
}

#[test]
fn manual_never_due() {
    let p = project(Schedule::Manual, true, None);
    assert_eq!(
        next_run(&p.schedule, None, utc(2026, 1, 1, 0, 0), &Utc),
        None
    );
    assert!(!is_due(
        &p,
        utc(2030, 1, 1, 0, 0),
        utc(2026, 1, 1, 0, 0),
        &Utc
    ));
}

#[test]
fn interval_never_run_due_at_app_start() {
    let s = Schedule::Interval { minutes: 60 };
    let app = utc(2026, 1, 1, 8, 0);
    assert_eq!(next_run(&s, None, app, &Utc), Some(app));
    assert!(is_due(&project(s, true, None), app, app, &Utc));
}

#[test]
fn interval_due_after_minutes() {
    let s = Schedule::Interval { minutes: 60 };
    let last = utc(2026, 1, 1, 9, 0);
    let app = utc(2026, 1, 1, 8, 0);
    assert_eq!(
        next_run(&s, Some(last), app, &Utc),
        Some(utc(2026, 1, 1, 10, 0))
    );
    let p = project(s, true, Some(last));
    assert!(!is_due(&p, utc(2026, 1, 1, 9, 59), app, &Utc));
    assert!(is_due(&p, utc(2026, 1, 1, 10, 0), app, &Utc));
}

#[test]
fn daily_missed_while_asleep_runs_once() {
    let tz = FixedOffset::east_opt(2 * 3600).unwrap();
    let s = Schedule::Daily { hour: 2, minute: 0 };
    let app = utc(2026, 1, 1, 0, 0);
    // last = yesterday 02:00 local (= 00:00 UTC), now = today 08:00 local
    let last = utc(2026, 1, 4, 0, 0);
    let now = utc(2026, 1, 5, 6, 0);
    assert_eq!(
        next_run(&s, Some(last), app, &tz),
        Some(utc(2026, 1, 5, 0, 0))
    );
    assert!(is_due(&project(s.clone(), true, Some(last)), now, app, &tz));
    // after a run at 08:00 local the next is tomorrow 02:00 local
    assert_eq!(
        next_run(&s, Some(now), app, &tz),
        Some(utc(2026, 1, 6, 0, 0))
    );
    assert!(!is_due(&project(s, true, Some(now)), now, app, &tz));
}

#[test]
fn daily_never_run_waits_for_next_occurrence() {
    let tz = FixedOffset::east_opt(0).unwrap();
    let s = Schedule::Daily { hour: 2, minute: 0 };
    let app = utc(2026, 1, 1, 10, 0);
    assert_eq!(next_run(&s, None, app, &tz), Some(utc(2026, 1, 2, 2, 0)));
    assert!(!is_due(
        &project(s, true, None),
        utc(2026, 1, 1, 12, 0),
        app,
        &tz
    ));
}

#[test]
fn daily_exact_reference_moves_to_next_day() {
    let s = Schedule::Daily { hour: 2, minute: 0 };
    let t = utc(2026, 1, 1, 2, 0);
    assert_eq!(next_run(&s, Some(t), t, &Utc), Some(utc(2026, 1, 2, 2, 0)));
}

#[test]
fn daily_dst_gap_does_not_panic() {
    let s = Schedule::Daily {
        hour: 2,
        minute: 30,
    };
    // 2026-03-28 12:00 UTC; next 02:30 local is on 2026-03-29, which doesn't exist in Berlin
    let app = utc(2026, 3, 28, 12, 0);
    let r = next_run(&s, None, app, &Berlin).expect("some");
    let local = r.with_timezone(&Berlin);
    assert_eq!(local.date_naive().to_string(), "2026-03-29");
    assert!(local.format("%H:%M").to_string().as_str() >= "03:00");
}

#[test]
fn daily_dst_ambiguous_picks_earliest() {
    let s = Schedule::Daily {
        hour: 2,
        minute: 30,
    };
    // 2026-10-25 02:30 occurs twice in Berlin; earliest is 00:30 UTC
    let app = utc(2026, 10, 24, 12, 0);
    assert_eq!(
        next_run(&s, None, app, &Berlin),
        Some(utc(2026, 10, 25, 0, 30))
    );
}

#[test]
fn invalid_daily_values_give_none() {
    let app = utc(2026, 1, 1, 0, 0);
    assert_eq!(
        next_run(
            &Schedule::Daily {
                hour: 25,
                minute: 0
            },
            None,
            app,
            &Utc
        ),
        None
    );
    assert_eq!(
        next_run(
            &Schedule::Daily {
                hour: 1,
                minute: 60
            },
            None,
            app,
            &Utc
        ),
        None
    );
}

#[test]
fn inactive_not_due() {
    let s = Schedule::Interval { minutes: 1 };
    let app = utc(2026, 1, 1, 0, 0);
    assert!(!is_due(
        &project(s, false, None),
        utc(2027, 1, 1, 0, 0),
        app,
        &Utc
    ));
}
