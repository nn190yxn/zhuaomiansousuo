use std::{
    sync::{Arc, Condvar, Mutex, Weak},
    thread::JoinHandle,
    time::Duration as StdDuration,
};

use chrono::{DateTime, Days, Duration, Local, LocalResult, NaiveTime, TimeZone, Utc};
use serde::Serialize;

use crate::{
    domain::error::{DomainError, ErrorCode},
    services::{
        backup_service::validate_scan_schedule, ProgressSink, ScanCoordinator, ScanSchedule,
    },
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduledScanState {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_scheduled_scan_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_skipped_reason: Option<String>,
}

struct SchedulerState {
    schedule: ScanSchedule,
    next_scheduled_scan_at: Option<DateTime<Utc>>,
    last_skipped_reason: Option<String>,
    generation: u64,
    shutting_down: bool,
}

pub struct ScanScheduler {
    coordinator: Arc<ScanCoordinator>,
    progress_sink: ProgressSink,
    state: Mutex<SchedulerState>,
    wake: Condvar,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl ScanScheduler {
    pub fn new(coordinator: Arc<ScanCoordinator>, progress_sink: ProgressSink) -> Arc<Self> {
        let scheduler = Arc::new(Self {
            coordinator,
            progress_sink,
            state: Mutex::new(SchedulerState {
                schedule: ScanSchedule::default(),
                next_scheduled_scan_at: None,
                last_skipped_reason: None,
                generation: 0,
                shutting_down: false,
            }),
            wake: Condvar::new(),
            worker: Mutex::new(None),
        });
        let weak = Arc::downgrade(&scheduler);
        let handle = std::thread::spawn(move || worker_loop(weak));
        *scheduler
            .worker
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(handle);
        scheduler
    }

    pub fn configure(&self, schedule: ScanSchedule) -> Result<ScheduledScanState, DomainError> {
        validate_scan_schedule(&schedule)?;
        let next_scheduled_scan_at = next_scheduled_at(&schedule, Local::now())?;
        let mut state = self.state.lock().map_err(|_| scheduler_lock_error())?;
        state.schedule = schedule;
        state.next_scheduled_scan_at = next_scheduled_scan_at;
        state.last_skipped_reason = None;
        state.generation = state.generation.wrapping_add(1);
        let snapshot = state_snapshot(&state);
        drop(state);
        self.wake.notify_one();
        Ok(snapshot)
    }

    pub fn state(&self) -> ScheduledScanState {
        let state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state_snapshot(&state)
    }

    pub fn shutdown(&self) {
        {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if state.shutting_down {
                return;
            }
            state.shutting_down = true;
            state.generation = state.generation.wrapping_add(1);
        }
        self.wake.notify_one();
        if let Some(handle) = self
            .worker
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
        {
            let _ = handle.join();
        }
    }

    fn run_due_scan(&self, generation: u64, schedule: ScanSchedule) {
        let skipped_reason = self
            .coordinator
            .start_scan(Vec::new(), Arc::clone(&self.progress_sink))
            .err()
            .map(|error| match error.code {
                ErrorCode::ScanAlreadyRunning => "已有扫描正在运行，本次计划已跳过。".to_owned(),
                ErrorCode::InvalidInput => "没有可扫描的索引位置，本次计划已跳过。".to_owned(),
                _ => "计划扫描启动失败，本次计划已跳过。".to_owned(),
            });

        let Ok(next_scheduled_scan_at) = next_scheduled_at(&schedule, Local::now()) else {
            return;
        };
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        if state.shutting_down || state.generation != generation {
            return;
        }
        state.next_scheduled_scan_at = next_scheduled_scan_at;
        state.last_skipped_reason = skipped_reason;
    }
}

fn worker_loop(scheduler: Weak<ScanScheduler>) {
    loop {
        let Some(scheduler) = scheduler.upgrade() else {
            return;
        };
        let mut state = scheduler
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if state.shutting_down {
            return;
        }
        let Some(deadline) = state.next_scheduled_scan_at else {
            drop(scheduler.wake.wait(state));
            continue;
        };
        let remaining = deadline.signed_duration_since(Utc::now());
        if remaining > Duration::zero() {
            let timeout = remaining.to_std().unwrap_or(StdDuration::from_secs(1));
            drop(scheduler.wake.wait_timeout(state, timeout));
            continue;
        }
        let generation = state.generation;
        let schedule = state.schedule.clone();
        state.next_scheduled_scan_at = None;
        drop(state);
        scheduler.run_due_scan(generation, schedule);
    }
}

fn state_snapshot(state: &SchedulerState) -> ScheduledScanState {
    ScheduledScanState {
        next_scheduled_scan_at: state.next_scheduled_scan_at.map(|value| value.to_rfc3339()),
        last_skipped_reason: state.last_skipped_reason.clone(),
    }
}

fn next_scheduled_at(
    schedule: &ScanSchedule,
    now: DateTime<Local>,
) -> Result<Option<DateTime<Utc>>, DomainError> {
    validate_scan_schedule(schedule)?;
    if !schedule.enabled {
        return Ok(None);
    }
    if schedule.mode.as_deref() == Some("interval") {
        let hours = schedule.interval_hours.expect("validated interval hours");
        return Ok(Some((now + Duration::hours(i64::from(hours))).to_utc()));
    }

    let local_time = schedule
        .local_time
        .as_deref()
        .expect("validated local time");
    let time = NaiveTime::parse_from_str(local_time, "%H:%M").map_err(|_| DomainError {
        code: ErrorCode::InvalidInput,
        message: "扫描计划无效。".into(),
        field: Some("scanSchedule".into()),
    })?;
    for day_offset in 0..=2 {
        let Some(date) = now.date_naive().checked_add_days(Days::new(day_offset)) else {
            continue;
        };
        let target = date.and_time(time);
        for minute_offset in 0..=180 {
            let candidate = target + Duration::minutes(minute_offset);
            let next = match Local.from_local_datetime(&candidate) {
                LocalResult::Single(value) if value > now => Some(value),
                LocalResult::Ambiguous(first, second) => [first, second]
                    .into_iter()
                    .filter(|value| *value > now)
                    .min(),
                _ => None,
            };
            if let Some(next) = next {
                return Ok(Some(next.to_utc()));
            }
        }
    }
    Err(DomainError {
        code: ErrorCode::InternalError,
        message: "无法计算下一次计划扫描时间。".into(),
        field: None,
    })
}

fn scheduler_lock_error() -> DomainError {
    DomainError {
        code: ErrorCode::InternalError,
        message: "扫描计划状态暂时不可用。".into(),
        field: None,
    }
}

#[cfg(test)]
mod tests {
    use chrono::Timelike;

    use super::*;

    #[test]
    fn disabled_schedule_has_no_deadline() {
        assert_eq!(
            next_scheduled_at(&ScanSchedule::default(), Local::now()).unwrap(),
            None
        );
    }

    #[test]
    fn interval_schedule_is_strictly_after_now() {
        let now = Local::now();
        for hours in [6, 12, 24] {
            let schedule = ScanSchedule {
                enabled: true,
                mode: Some("interval".into()),
                local_time: None,
                interval_hours: Some(hours),
            };
            let next = next_scheduled_at(&schedule, now).unwrap().unwrap();
            assert_eq!(
                next.signed_duration_since(now.to_utc()),
                Duration::hours(hours.into())
            );
        }
    }

    #[test]
    fn daily_schedule_moves_to_the_next_local_occurrence() {
        let now = Local::now();
        let next_minute = now + Duration::minutes(1);
        let schedule = ScanSchedule {
            enabled: true,
            mode: Some("daily".into()),
            local_time: Some(format!(
                "{:02}:{:02}",
                next_minute.hour(),
                next_minute.minute()
            )),
            interval_hours: None,
        };
        let next = next_scheduled_at(&schedule, now).unwrap().unwrap();
        assert!(next > now.to_utc());
        assert!(next <= (now + Duration::days(1) + Duration::minutes(180)).to_utc());
    }
}
