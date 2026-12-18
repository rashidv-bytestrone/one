use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use cpui::{Date, Waker};
use serde::{Deserialize, Serialize};

pub const DEFAULT_START_HOUR: u8 = 18;
pub const DEFAULT_START_MINUTE: u8 = 0;
pub const DEFAULT_END_HOUR: u8 = 18;
pub const DEFAULT_END_MINUTE: u8 = 30;
pub const DEFAULT_SNOOZE_MINUTES: u32 = 10;
pub const MAX_TIMER_SLEEP_SECS: u64 = 30;

/// Explicit local calendar date, wall-clock time, and epoch timestamp (allows pure fake-clock testing).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalDateTime {
    pub date: Date,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub unix_secs: i64,
}

impl LocalDateTime {
    #[cfg(test)]
    pub fn from_hms(
        date: Date,
        hour: u8,
        minute: u8,
        second: u8,
        unix_secs: i64,
    ) -> Option<Self> {
        if hour < 24 && minute < 60 && second < 60 {
            Some(Self {
                date,
                hour,
                minute,
                second,
                unix_secs,
            })
        } else {
            None
        }
    }

    pub fn tod_secs(&self) -> u32 {
        u32::from(self.hour) * 3600 + u32::from(self.minute) * 60 + u32::from(self.second)
    }

    pub fn now() -> Self {
        let unix_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        local_datetime_from_unix(unix_secs)
    }
}

/// Configurable timesheet reminder schedule (defaults to weekdays 18:00–18:30 local time).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScheduleConfig {
    pub enabled: bool,
    pub weekdays_only: bool,
    pub active_days: Option<[bool; 7]>,
    pub start_hour: u8,
    pub start_minute: u8,
    pub end_hour: u8,
    pub end_minute: u8,
    pub snooze_minutes: u32,
}

impl Default for ScheduleConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            weekdays_only: true,
            active_days: None,
            start_hour: DEFAULT_START_HOUR,
            start_minute: DEFAULT_START_MINUTE,
            end_hour: DEFAULT_END_HOUR,
            end_minute: DEFAULT_END_MINUTE,
            snooze_minutes: DEFAULT_SNOOZE_MINUTES,
        }
    }
}

impl ScheduleConfig {
    /// Resolved Monday (`0`) through Sunday (`6`) active flags.
    pub fn effective_days(&self) -> [bool; 7] {
        if let Some(days) = self.active_days {
            days
        } else if self.weekdays_only {
            [true, true, true, true, true, false, false]
        } else {
            [true; 7]
        }
    }

    pub fn is_day_enabled(&self, weekday_0_mon: u8) -> bool {
        self.effective_days()
            .get(usize::from(weekday_0_mon))
            .copied()
            .unwrap_or(false)
    }

    /// Returns `(start_secs, end_secs)` in local seconds since midnight, or `None` if invalid.
    pub fn window_bounds_secs(&self) -> Option<(u32, u32)> {
        if self.start_hour >= 24 || self.start_minute >= 60 {
            return None;
        }
        if self.end_hour > 24 || (self.end_hour == 24 && self.end_minute > 0) || self.end_minute >= 60 {
            return None;
        }
        let start = u32::from(self.start_hour) * 3600 + u32::from(self.start_minute) * 60;
        let end = u32::from(self.end_hour) * 3600 + u32::from(self.end_minute) * 60;
        (start <= end).then_some((start, end))
    }

    pub fn snooze_secs(&self) -> i64 {
        i64::from(self.snooze_minutes.max(1)) * 60
    }
}

/// Persisted daily scheduler state saved atomically as JSON in the app data directory.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScheduleState {
    pub done_date: Option<String>,
    pub shown_date: Option<String>,
    pub snoozed_until_unix: Option<i64>,
    pub snooze_date: Option<String>,
    pub daily_target_date: Option<String>,
    pub daily_target_tod_secs: Option<u32>,
    pub last_checked_date: Option<String>,
    pub last_checked_unix: Option<i64>,
}

/// Pure decision function evaluating whether the buddy reminder should show at `now`.
///
/// Rules:
/// - Must be enabled and within configured day-of-week (`weekdays_only` -> Mon..Fri)
/// - `now` must fall inside `[start, end]` local time (still shows if started inside window;
///   does not show if started before window/daily target or after window end)
/// - Never shows if already marked done today
/// - Never shows while a snooze is active
/// - Shows at most once per window (unless explicitly snoozed and re-armed inside the window)
pub fn should_show(now: LocalDateTime, state: &ScheduleState, config: &ScheduleConfig) -> bool {
    if !config.enabled {
        return false;
    }
    if !config.is_day_enabled(now.date.weekday()) {
        return false;
    }
    let Some((start_secs, end_secs)) = config.window_bounds_secs() else {
        return false;
    };

    let tod = now.tod_secs();
    if tod < start_secs || tod > end_secs {
        return false;
    }

    let today = now.date.to_string();
    if state.done_date.as_deref() == Some(&today) {
        return false;
    }

    if let Some(until) = state.snoozed_until_unix {
        let same_day_or_unset =
            state.snooze_date.as_deref().is_none_or(|d| d == today);
        let max_reasonable = config.snooze_secs() + 120;
        let backward_clock_skew = until.saturating_sub(now.unix_secs) > max_reasonable;
        if same_day_or_unset && !backward_clock_skew && now.unix_secs < until {
            return false;
        }
    }

    if state.shown_date.as_deref() == Some(&today) {
        return false;
    }

    if state.daily_target_date.as_deref() == Some(&today)
        && let Some(target_tod) = state.daily_target_tod_secs
        && tod < target_tod
    {
        return false;
    }

    true
}

/// Reconciles persisted state across sleep/wake jumps, midnight rollovers, and backward clock
/// changes, and assigns today's randomized daily target time inside the configured window.
pub fn reconcile_state(
    state: &mut ScheduleState,
    now: LocalDateTime,
    config: &ScheduleConfig,
    seed: u64,
) {
    let today = now.date.to_string();

    // Handle backward clock jumps or timezone changes that leave future dates/deadlines around.
    if let Some(last_unix) = state.last_checked_unix
        && now.unix_secs + 60 < last_unix
    {
        if state.done_date.as_deref().is_some_and(|d| d > today.as_str()) {
            state.done_date = None;
        }
        if state.shown_date.as_deref().is_some_and(|d| d > today.as_str()) {
            state.shown_date = None;
        }
        if let Some(until) = state.snoozed_until_unix {
            let max_until = now.unix_secs + config.snooze_secs();
            if until > max_until {
                state.snoozed_until_unix = Some(max_until);
            }
        }
    }

    if state.snooze_date.as_deref().is_some_and(|d| d != today.as_str()) {
        state.snoozed_until_unix = None;
        state.snooze_date = None;
    }

    if let Some((start_secs, end_secs)) = config.window_bounds_secs() {
        let needs_new_target = state.daily_target_date.as_deref() != Some(&today)
            || state
                .daily_target_tod_secs
                .is_none_or(|t| t < start_secs || t > end_secs);

        if needs_new_target {
            let tod = now.tod_secs();
            let target = if tod >= start_secs && tod <= end_secs {
                // App started (or woke) inside today's window: allow showing immediately.
                tod
            } else {
                daily_target_tod_secs(now.date, start_secs, end_secs, seed)
            };
            state.daily_target_date = Some(today.clone());
            state.daily_target_tod_secs = Some(target);
        }
    }

    state.last_checked_date = Some(today);
    state.last_checked_unix = Some(now.unix_secs);
}

/// Computes a deterministic per-day varied trigger time inside `[start_secs, end_secs]` so the
/// reminder does not repeat the exact same second every weekday.
pub fn daily_target_tod_secs(date: Date, start_secs: u32, end_secs: u32, seed: u64) -> u32 {
    if end_secs <= start_secs {
        return start_secs;
    }
    let usable_span = if end_secs - start_secs > 120 {
        end_secs - start_secs - 60
    } else {
        end_secs - start_secs
    };
    let mut hasher = DefaultHasher::new();
    date.year().hash(&mut hasher);
    date.month().hash(&mut hasher);
    date.day().hash(&mut hasher);
    seed.hash(&mut hasher);
    let offset = (hasher.finish() % u64::from(usable_span + 1)) as u32;
    start_secs + offset
}

pub fn mark_shown(state: &mut ScheduleState, now: LocalDateTime) {
    state.shown_date = Some(now.date.to_string());
    state.snoozed_until_unix = None;
    state.snooze_date = None;
    state.last_checked_date = Some(now.date.to_string());
    state.last_checked_unix = Some(now.unix_secs);
}

pub fn mark_done_today(state: &mut ScheduleState, now: LocalDateTime) {
    let today = now.date.to_string();
    state.done_date = Some(today.clone());
    state.shown_date = Some(today.clone());
    state.snoozed_until_unix = None;
    state.snooze_date = None;
    state.last_checked_date = Some(today);
    state.last_checked_unix = Some(now.unix_secs);
}

pub fn mark_snoozed(state: &mut ScheduleState, now: LocalDateTime, config: &ScheduleConfig) {
    let today = now.date.to_string();
    state.shown_date = None;
    state.snoozed_until_unix = Some(now.unix_secs + config.snooze_secs());
    state.snooze_date = Some(today.clone());
    state.last_checked_date = Some(today);
    state.last_checked_unix = Some(now.unix_secs);
}

/// Computes how long a background scheduler thread should sleep before the next check, capped at
/// `MAX_TIMER_SLEEP_SECS` (so sleep/wake and clock jumps are noticed promptly without busy-looping).
pub fn next_wake_delay(
    now: LocalDateTime,
    state: &ScheduleState,
    config: &ScheduleConfig,
) -> Duration {
    if !config.enabled {
        return Duration::from_secs(MAX_TIMER_SLEEP_SECS);
    }
    if should_show(now, state, config) {
        return Duration::from_secs(1);
    }

    let mut wait_secs: u64 = MAX_TIMER_SLEEP_SECS;
    let today = now.date.to_string();

    if let Some(until) = state.snoozed_until_unix
        && state.snooze_date.as_deref().is_none_or(|d| d == today)
        && until > now.unix_secs
    {
        wait_secs = wait_secs.min((until - now.unix_secs) as u64);
    }

    if config.is_day_enabled(now.date.weekday())
        && state.done_date.as_deref() != Some(&today)
        && state.shown_date.as_deref() != Some(&today)
        && let Some((start_secs, _)) = config.window_bounds_secs()
    {
        let target = if state.daily_target_date.as_deref() == Some(&today) {
            state.daily_target_tod_secs.unwrap_or(start_secs)
        } else {
            start_secs
        };
        let tod = now.tod_secs();
        if tod < target {
            wait_secs = wait_secs.min(u64::from(target - tod));
        }
    }

    Duration::from_secs(wait_secs.clamp(1, MAX_TIMER_SLEEP_SECS))
}

/// Loads persisted `ScheduleState` from JSON, recovering cleanly with `ScheduleState::default()`
/// if the file is missing or corrupt.
pub fn load_state_from_path(path: &Path) -> ScheduleState {
    let Ok(bytes) = fs::read(path) else {
        return ScheduleState::default();
    };
    match serde_json::from_slice::<ScheduleState>(&bytes) {
        Ok(state) => state,
        Err(_) => {
            // Quarantine corrupt file for inspection without breaking startup.
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                let backup = path.with_file_name(format!("{name}.corrupt"));
                let _ = fs::rename(path, backup);
            }
            ScheduleState::default()
        }
    }
}

/// Writes `ScheduleState` atomically using a temporary file + sync + rename.
pub fn save_state_atomic(path: &Path, state: &ScheduleState) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("cannot create schedule dir: {e}"))?;
    }
    let json = serde_json::to_vec_pretty(state)
        .map_err(|e| format!("cannot serialize schedule state: {e}"))?;
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("schedule.json");
    let tmp = path.with_file_name(format!(".{file_name}.{}.{}.tmp", std::process::id(), nonce));

    fs::write(&tmp, json).map_err(|e| format!("cannot write temp schedule file: {e}"))?;
    if let Ok(file) = fs::File::open(&tmp) {
        let _ = file.sync_all();
    }
    if let Err(err) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("cannot replace schedule file: {err}"));
    }
    Ok(())
}

/// Shared background scheduler coordinator waking the UI loop only when a reminder should fire.
pub struct BuddyScheduler {
    inner: Arc<(Mutex<SchedulerShared>, Condvar)>,
    stopped: Arc<std::sync::atomic::AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

struct SchedulerShared {
    config: ScheduleConfig,
    state: ScheduleState,
    seed: u64,
    store_path: std::path::PathBuf,
}

impl BuddyScheduler {
    pub fn start(
        store_path: std::path::PathBuf,
        config: ScheduleConfig,
        waker: Waker,
    ) -> Self {
        let mut state = load_state_from_path(&store_path);
        let seed = stable_device_seed(&store_path);
        let now = LocalDateTime::now();
        reconcile_state(&mut state, now, &config, seed);
        let _ = save_state_atomic(&store_path, &state);

        let inner = Arc::new((
            Mutex::new(SchedulerShared {
                config,
                state,
                seed,
                store_path,
            }),
            Condvar::new(),
        ));
        let stopped = Arc::new(std::sync::atomic::AtomicBool::new(false));

        let thread_inner = Arc::clone(&inner);
        let thread_stopped = Arc::clone(&stopped);
        let handle = thread::Builder::new()
            .name("oneapp-buddy-scheduler".to_owned())
            .spawn(move || {
                let (lock, cvar) = &*thread_inner;
                while !thread_stopped.load(std::sync::atomic::Ordering::Relaxed) {
                    let delay = {
                        let mut guard = match lock.lock() {
                            Ok(g) => g,
                            Err(poisoned) => poisoned.into_inner(),
                        };
                        let now = LocalDateTime::now();
                        let cfg = guard.config.clone();
                        let seed = guard.seed;
                        reconcile_state(&mut guard.state, now, &cfg, seed);
                        if should_show(now, &guard.state, &cfg) {
                            waker.wake();
                            Duration::from_secs(MAX_TIMER_SLEEP_SECS)
                        } else {
                            next_wake_delay(now, &guard.state, &cfg)
                        }
                    };

                    let guard = match lock.lock() {
                        Ok(g) => g,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                    let _ = cvar.wait_timeout(guard, delay);
                }
            })
            .ok();

        Self {
            inner,
            stopped,
            handle,
        }
    }

    /// Evaluates whether the scheduled buddy should appear right now; if so, marks it shown,
    /// saves atomically, and returns `true`.
    pub fn poll_should_trigger(&self) -> bool {
        let (lock, _) = &*self.inner;
        let mut guard = match lock.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        let now = LocalDateTime::now();
        let cfg = guard.config.clone();
        let seed = guard.seed;
        reconcile_state(&mut guard.state, now, &cfg, seed);
        if should_show(now, &guard.state, &cfg) {
            mark_shown(&mut guard.state, now);
            let path = guard.store_path.clone();
            let state = guard.state.clone();
            let _ = save_state_atomic(&path, &state);
            true
        } else {
            false
        }
    }

    pub fn update_config(&self, config: ScheduleConfig) {
        let (lock, cvar) = &*self.inner;
        let mut guard = match lock.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.config = config.clone();
        let now = LocalDateTime::now();
        let seed = guard.seed;
        reconcile_state(&mut guard.state, now, &config, seed);
        let path = guard.store_path.clone();
        let state = guard.state.clone();
        let _ = save_state_atomic(&path, &state);
        cvar.notify_all();
    }

    pub fn record_done_today(&self) {
        let (lock, cvar) = &*self.inner;
        let mut guard = match lock.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        let now = LocalDateTime::now();
        mark_done_today(&mut guard.state, now);
        let path = guard.store_path.clone();
        let state = guard.state.clone();
        let _ = save_state_atomic(&path, &state);
        cvar.notify_all();
    }

    pub fn record_snooze(&self) {
        let (lock, cvar) = &*self.inner;
        let mut guard = match lock.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        let now = LocalDateTime::now();
        let cfg = guard.config.clone();
        mark_snoozed(&mut guard.state, now, &cfg);
        let path = guard.store_path.clone();
        let state = guard.state.clone();
        let _ = save_state_atomic(&path, &state);
        cvar.notify_all();
    }
}

impl Drop for BuddyScheduler {
    fn drop(&mut self) {
        self.stopped
            .store(true, std::sync::atomic::Ordering::Relaxed);
        let (_, cvar) = &*self.inner;
        cvar.notify_all();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn stable_device_seed(path: &Path) -> u64 {
    let mut hasher = DefaultHasher::new();
    path.hash(&mut hasher);
    hasher.finish()
}

#[cfg(unix)]
fn local_datetime_from_unix(unix_secs: i64) -> LocalDateTime {
    #[repr(C)]
    struct Tm {
        tm_sec: i32,
        tm_min: i32,
        tm_hour: i32,
        tm_mday: i32,
        tm_mon: i32,
        tm_year: i32,
        tm_wday: i32,
        tm_yday: i32,
        tm_isdst: i32,
        tm_gmtoff: isize,
        tm_zone: *const std::ffi::c_char,
    }

    unsafe extern "C" {
        fn localtime_r(timep: *const isize, result: *mut Tm) -> *mut Tm;
    }

    let time = unix_secs as isize;
    // SAFETY: `Tm` matches Darwin/Unix `struct tm` layout and `localtime_r` is thread-safe.
    let mut tm: Tm = unsafe { std::mem::zeroed() };
    let ptr = unsafe { localtime_r(&time, &mut tm) };
    if ptr.is_null() {
        return utc_datetime_from_unix(unix_secs);
    }
    let year = tm.tm_year + 1900;
    let month = (tm.tm_mon + 1).clamp(1, 12) as u8;
    let day = tm.tm_mday.clamp(1, 31) as u8;
    let date = Date::new(year, month, day).unwrap_or_else(|| utc_date_from_unix(unix_secs));
    LocalDateTime {
        date,
        hour: tm.tm_hour.clamp(0, 23) as u8,
        minute: tm.tm_min.clamp(0, 59) as u8,
        second: tm.tm_sec.clamp(0, 59) as u8,
        unix_secs,
    }
}

#[cfg(not(unix))]
fn local_datetime_from_unix(unix_secs: i64) -> LocalDateTime {
    utc_datetime_from_unix(unix_secs)
}

fn utc_datetime_from_unix(unix_secs: i64) -> LocalDateTime {
    let day_secs = unix_secs.rem_euclid(86_400) as u32;
    LocalDateTime {
        date: utc_date_from_unix(unix_secs),
        hour: (day_secs / 3600) as u8,
        minute: ((day_secs % 3600) / 60) as u8,
        second: (day_secs % 60) as u8,
        unix_secs,
    }
}

fn utc_date_from_unix(unix_secs: i64) -> Date {
    let days = unix_secs.div_euclid(86_400);
    Date::new(1970, 1, 1)
        .expect("epoch valid")
        .add_days(days.clamp(-365_000, 365_000))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn mon() -> Date {
        // 2026-12-14 is a Monday (weekday == 0)
        let d = Date::new(2026, 12, 14).unwrap();
        assert_eq!(d.weekday(), 0);
        d
    }

    fn sat() -> Date {
        // 2026-12-19 is a Saturday (weekday == 5)
        let d = Date::new(2026, 12, 19).unwrap();
        assert_eq!(d.weekday(), 5);
        d
    }

    fn fake_time(date: Date, hour: u8, minute: u8, second: u8, base_unix: i64) -> LocalDateTime {
        let offset = i64::from(hour) * 3600 + i64::from(minute) * 60 + i64::from(second);
        LocalDateTime::from_hms(date, hour, minute, second, base_unix + offset).unwrap()
    }

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(prefix: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let dir = std::env::temp_dir().join(format!(
                "onebytestrone_sched_{prefix}_{}_{}",
                std::process::id(),
                nanos
            ));
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn weekday_and_window_bounds_rules() {
        let cfg = ScheduleConfig::default();
        let state = ScheduleState::default();
        let base = 1_797_206_400_i64; // arbitrary day base

        // Before 18:00 -> false
        assert!(!should_show(fake_time(mon(), 17, 59, 59, base), &state, &cfg));
        // Inside 18:00-18:30 on Monday -> true (started inside window)
        assert!(should_show(fake_time(mon(), 18, 0, 0, base), &state, &cfg));
        assert!(should_show(fake_time(mon(), 18, 15, 0, base), &state, &cfg));
        assert!(should_show(fake_time(mon(), 18, 30, 0, base), &state, &cfg));
        // After 18:30 -> false (started after window)
        assert!(!should_show(fake_time(mon(), 18, 30, 1, base), &state, &cfg));
        // Weekend inside 18:00-18:30 -> false
        assert!(!should_show(fake_time(sat(), 18, 15, 0, base), &state, &cfg));

        // Configurable window + weekend override
        let custom = ScheduleConfig {
            enabled: true,
            weekdays_only: false,
            active_days: None,
            start_hour: 10,
            start_minute: 15,
            end_hour: 10,
            end_minute: 45,
            snooze_minutes: 5,
        };
        assert!(should_show(fake_time(sat(), 10, 20, 0, base), &state, &custom));
        assert!(!should_show(fake_time(sat(), 10, 14, 59, base), &state, &custom));

        // Per-weekday selection overrides Monday off / Saturday on
        let sat_only = ScheduleConfig {
            active_days: Some([false, false, false, false, false, true, false]),
            ..ScheduleConfig::default()
        };
        assert!(!should_show(fake_time(mon(), 18, 15, 0, base), &state, &sat_only));
        assert!(should_show(fake_time(sat(), 18, 15, 0, base), &state, &sat_only));
    }

    #[test]
    fn already_done_today_and_show_once_per_window() {
        let cfg = ScheduleConfig::default();
        let base = 1_797_206_400_i64;
        let t1 = fake_time(mon(), 18, 10, 0, base);
        let t2 = fake_time(mon(), 18, 25, 0, base);

        let mut state = ScheduleState::default();
        assert!(should_show(t1, &state, &cfg));

        // Shown once per window: second call inside same window must return false
        mark_shown(&mut state, t1);
        assert!(!should_show(t2, &state, &cfg));

        // Done today stays false even across rest of window, then allows next weekday
        mark_done_today(&mut state, t1);
        assert!(!should_show(t2, &state, &cfg));

        let tue = mon().add_days(1);
        let t_tue = fake_time(tue, 18, 10, 0, base + 86_400);
        assert!(should_show(t_tue, &state, &cfg));
    }

    #[test]
    fn snooze_blocks_until_deadline_then_rearms_if_still_in_window() {
        let cfg = ScheduleConfig::default(); // 10 min snooze
        let base = 1_797_206_400_i64;
        let t_show = fake_time(mon(), 18, 5, 0, base);
        let mut state = ScheduleState::default();

        mark_shown(&mut state, t_show);
        mark_snoozed(&mut state, t_show, &cfg);

        // During snooze (18:05..18:14:59) -> false
        assert!(!should_show(fake_time(mon(), 18, 5, 1, base), &state, &cfg));
        assert!(!should_show(fake_time(mon(), 18, 14, 59, base), &state, &cfg));
        // Once snooze expires at 18:15:00 inside window -> true
        assert!(should_show(fake_time(mon(), 18, 15, 0, base), &state, &cfg));

        // If snooze expires AFTER 18:30 (e.g. snoozed at 18:25 -> 18:35), does not show
        mark_snoozed(&mut state, fake_time(mon(), 18, 25, 0, base), &cfg);
        assert!(!should_show(fake_time(mon(), 18, 35, 0, base), &state, &cfg));
    }

    #[test]
    fn daily_target_varies_across_weekdays_and_respects_startup_inside_window() {
        let cfg = ScheduleConfig::default();
        let base = 1_797_206_400_i64;
        let seed = 42_u64;

        let mut targets = Vec::new();
        for offset in 0..5 {
            let day = mon().add_days(offset);
            let mut state = ScheduleState::default();
            // Starting before window picks randomized daily time inside [18:00, 18:30]
            reconcile_state(&mut state, fake_time(day, 9, 0, 0, base + offset * 86_400), &cfg, seed);
            let target = state.daily_target_tod_secs.unwrap();
            assert!((18 * 3600..=18 * 3600 + 30 * 60).contains(&target));
            targets.push(target);

            // Before daily target -> false; at target -> true
            if target > 18 * 3600 {
                let sec_before = target - 1;
                assert!(!should_show(
                    fake_time(
                        day,
                        (sec_before / 3600) as u8,
                        ((sec_before % 3600) / 60) as u8,
                        (sec_before % 60) as u8,
                        base + offset * 86_400
                    ),
                    &state,
                    &cfg
                ));
            }
            assert!(should_show(
                fake_time(
                    day,
                    (target / 3600) as u8,
                    ((target % 3600) / 60) as u8,
                    (target % 60) as u8,
                    base + offset * 86_400
                ),
                &state,
                &cfg
            ));
        }
        // Not identical every day
        assert!(targets.windows(2).any(|w| w[0] != w[1]));

        // Starting INSIDE window assigns current time so it triggers immediately
        let mut inside_state = ScheduleState::default();
        let inside_now = fake_time(mon(), 18, 12, 0, base);
        reconcile_state(&mut inside_state, inside_now, &cfg, seed);
        assert!(should_show(inside_now, &inside_state, &cfg));
    }

    #[test]
    fn sleep_wake_and_backward_clock_jump_recovery() {
        let cfg = ScheduleConfig::default();
        let base = 1_797_206_400_i64;
        let seed = 99_u64;

        // Sleep from 17:50 across target until 18:28 (still inside window) -> triggers!
        let mut state = ScheduleState::default();
        reconcile_state(&mut state, fake_time(mon(), 17, 50, 0, base), &cfg, seed);
        let wake_in_window = fake_time(mon(), 18, 28, 0, base);
        reconcile_state(&mut state, wake_in_window, &cfg, seed);
        assert!(should_show(wake_in_window, &state, &cfg));

        // Sleep past window end (wakes at 19:15) -> does not trigger!
        let wake_after = fake_time(mon(), 19, 15, 0, base);
        reconcile_state(&mut state, wake_after, &cfg, seed);
        assert!(!should_show(wake_after, &state, &cfg));

        // Backward clock jump clears future done_date and clamps oversized snooze
        let mut future_state = ScheduleState::default();
        let future_day = mon().add_days(2);
        future_state.done_date = Some(future_day.to_string());
        future_state.last_checked_unix = Some(base + 3 * 86_400);
        future_state.snoozed_until_unix = Some(base + 3 * 86_400);
        future_state.snooze_date = Some(mon().to_string());

        let jumped_back = fake_time(mon(), 18, 15, 0, base);
        reconcile_state(&mut future_state, jumped_back, &cfg, seed);
        assert_eq!(future_state.done_date, None);
        assert!(future_state.snoozed_until_unix.unwrap() <= jumped_back.unix_secs + cfg.snooze_secs());
    }

    #[test]
    fn atomic_persistence_and_corrupt_file_recovery() {
        let tmp = TempDir::new("persist");
        let path = tmp.0.join("buddy").join("schedule.json");

        let state = ScheduleState {
            done_date: Some("2026-12-17".to_owned()),
            daily_target_tod_secs: Some(65_123),
            ..Default::default()
        };
        save_state_atomic(&path, &state).expect("atomic save succeeds");

        let loaded = load_state_from_path(&path);
        assert_eq!(loaded, state);

        // Write corrupt JSON and verify graceful recovery + quarantine
        fs::write(&path, b"{broken json!!!").unwrap();
        let recovered = load_state_from_path(&path);
        assert_eq!(recovered, ScheduleState::default());
        assert!(path.with_file_name("schedule.json.corrupt").is_file());
    }

    #[test]
    fn next_wake_delay_is_bounded_and_never_busy_loops() {
        let cfg = ScheduleConfig::default();
        let base = 1_797_206_400_i64;
        let state = ScheduleState::default();

        // 5 seconds before 18:00 -> wakes in 5s
        let d1 = next_wake_delay(fake_time(mon(), 17, 59, 55, base), &state, &cfg);
        assert_eq!(d1, Duration::from_secs(5));

        // 4 hours before 18:00 -> capped to MAX_TIMER_SLEEP_SECS (30s)
        let d2 = next_wake_delay(fake_time(mon(), 14, 0, 0, base), &state, &cfg);
        assert_eq!(d2, Duration::from_secs(MAX_TIMER_SLEEP_SECS));

        // Never returns Duration::ZERO (no busy spin)
        let d3 = next_wake_delay(fake_time(mon(), 18, 10, 0, base), &state, &cfg);
        assert!(d3 >= Duration::from_secs(1));
    }
}
