//! Expiry reminders and background refresh. `due_actions` decides what to do;
//! the tick in this file does it every 30 minutes.

use std::collections::HashMap;
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration as StdDuration;

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_store::StoreExt;
use tracing::{info, warn};

use crate::{
    account,
    error::AppError,
    installs::{InstallRecord, load_records},
    limits::can_refresh,
    refresh::{
        NEEDS_CODE_MESSAGE, NEEDS_SIGN_IN_MESSAGE, WIFI_REFRESH_PROVEN, connected_devices, friendly_title, pick_connection,
        refresh_app, signed_in_email,
    },
};

pub const TICK_MINUTES: u64 = 30;
const REMINDERS_FILE: &str = "reminders.json";
const REMINDERS_KEY: &str = "notified";
const WIFI_PREF_KEY: &str = "refreshOverWifi";
const ANISETTE_PREF_KEY: &str = "anisetteServer3-1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum NotifyLevel {
    TwoDays,
    OneDay,
    Expired,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Notify { record_key: String, level: NotifyLevel },
    AutoRefresh { record_key: String },
}

pub fn record_key(r: &InstallRecord) -> String {
    format!("{}:{}", r.udid, r.signed_bundle_id)
}

fn level_for(remaining: Duration) -> Option<NotifyLevel> {
    if remaining <= Duration::zero() {
        Some(NotifyLevel::Expired)
    } else if remaining <= Duration::days(1) {
        Some(NotifyLevel::OneDay)
    } else if remaining <= Duration::days(2) {
        Some(NotifyLevel::TwoDays)
    } else {
        None
    }
}

/// Notify once per level per record; auto-refresh inside the last 2 days when
/// the phone can be reached and the password is remembered.
pub fn due_actions(
    now: DateTime<Utc>,
    records: &[InstallRecord],
    notified: &HashMap<String, NotifyLevel>,
    wifi_auto: bool,
    device_reachable: bool,
    remembered: bool,
) -> Vec<Action> {
    let mut out = Vec::new();
    for r in records {
        let remaining = r.expires_at - now;
        let Some(level) = level_for(remaining) else {
            continue;
        };
        let key = record_key(r);
        if notified.get(&key).is_none_or(|done| *done < level) {
            out.push(Action::Notify { record_key: key.clone(), level });
        }
        if wifi_auto && device_reachable && remembered {
            out.push(Action::AutoRefresh { record_key: key });
        }
    }
    out
}

pub fn notification_text(name: &str, level: NotifyLevel, wifi_auto: bool) -> String {
    let what = match level {
        NotifyLevel::TwoDays => format!("{name} expires in 2 days."),
        NotifyLevel::OneDay => format!("{name} expires in 1 day."),
        NotifyLevel::Expired => format!("{name} has expired."),
    };
    if wifi_auto {
        format!("{what} It will refresh over Wi-Fi.")
    } else {
        format!("{what} Plug in your iPhone and press Refresh.")
    }
}

// ---- Background sign-in ----------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackgroundLogin {
    Ready,
    NeedsCode,
    /// A background sign-in failed (wrong password, locked): do not retry.
    NeedsSignIn,
    NotRemembered,
}

/// Why background sign-in is paused. Saved to a file so a restart (or an
/// autostart) does not sign in again and make Apple send another code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pause {
    NeedsCode,
    NeedsSignIn,
}

#[derive(Default)]
pub struct BackgroundGate {
    state: Mutex<Option<Pause>>,
    file: Option<PathBuf>,
}

impl BackgroundGate {
    /// Loads the saved pause (if any) from `file`.
    pub fn load(file: PathBuf) -> Self {
        // Fail safe: only a missing file means "not paused". Anything unreadable,
        // empty or garbled stays paused (the user clears it by signing in), because
        // signing in again would make Apple send another code.
        let saved = match std::fs::read_to_string(&file).as_deref().map(str::trim) {
            Ok("NeedsCode") => Some(Pause::NeedsCode),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            _ => Some(Pause::NeedsSignIn),
        };
        BackgroundGate { state: Mutex::new(saved), file: Some(file) }
    }
    pub fn pause(&self) -> Option<Pause> {
        *self.state.lock().unwrap()
    }
    pub fn needs_code(&self) -> bool {
        self.pause() == Some(Pause::NeedsCode)
    }
    /// Called when the user signs in themselves in the window.
    pub fn reset(&self) {
        self.store(None);
    }
    fn set(&self, p: Pause) {
        self.store(Some(p));
    }
    fn store(&self, p: Option<Pause>) {
        *self.state.lock().unwrap() = p;
        if let Some(file) = &self.file {
            let result = match p {
                Some(Pause::NeedsCode) => write_atomic(file, "NeedsCode"),
                Some(Pause::NeedsSignIn) => write_atomic(file, "NeedsSignIn"),
                None => match std::fs::remove_file(file) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                    _ => Ok(()),
                },
            };
            if let Err(e) = result {
                warn!("Could not save the sign-in pause: {}", e);
            }
        }
    }
}

/// Writes to a temp file and renames it over `file`, so a crash never leaves
/// a half-written pause file.
fn write_atomic(file: &std::path::Path, text: &str) -> std::io::Result<()> {
    let temp = file.with_extension("tmp");
    std::fs::write(&temp, text)?;
    std::fs::rename(&temp, file)
}

/// `attempt` receives the "reached 2-step" flag and must not open any window.
/// If that flag is set when it fails, the gate pauses as NeedsCode; a failed
/// sign-in (wrong password, locked) pauses as NeedsSignIn so we never keep
/// retrying a login that could lock the Apple ID. `notify` runs once with the
/// text to show. Network or anisette failures are returned and may be retried.
pub async fn background_login<F, Fut, N>(
    gate: &BackgroundGate,
    signed_in: bool,
    remembered: bool,
    attempt: F,
    notify: N,
) -> Result<BackgroundLogin, AppError>
where
    F: FnOnce(Arc<AtomicBool>) -> Fut,
    Fut: Future<Output = Result<(), AppError>>,
    N: FnOnce(&str),
{
    if signed_in {
        return Ok(BackgroundLogin::Ready);
    }
    match gate.pause() {
        Some(Pause::NeedsCode) => return Ok(BackgroundLogin::NeedsCode),
        Some(Pause::NeedsSignIn) => return Ok(BackgroundLogin::NeedsSignIn),
        None => {}
    }
    if !remembered {
        return Ok(BackgroundLogin::NotRemembered);
    }
    let past_2fa = Arc::new(AtomicBool::new(false));
    match attempt(past_2fa.clone()).await {
        Ok(()) => Ok(BackgroundLogin::Ready),
        Err(_) if past_2fa.load(Ordering::SeqCst) => {
            gate.set(Pause::NeedsCode);
            notify(NEEDS_CODE_MESSAGE);
            Ok(BackgroundLogin::NeedsCode)
        }
        Err(AppError::Auth(_) | AppError::AccountLocked(_)) => {
            gate.set(Pause::NeedsSignIn);
            notify(NEEDS_SIGN_IN_MESSAGE);
            Ok(BackgroundLogin::NeedsSignIn)
        }
        Err(e) => Err(e),
    }
}

// ---- Stores and notifications ---------------------------------------------

pub fn load_notified(app: &AppHandle) -> HashMap<String, NotifyLevel> {
    app.store(REMINDERS_FILE)
        .ok()
        .and_then(|s| s.get(REMINDERS_KEY))
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default()
}

fn save_notified(app: &AppHandle, map: &HashMap<String, NotifyLevel>) {
    if let Ok(store) = app.store(REMINDERS_FILE)
        && let Ok(v) = serde_json::to_value(map)
    {
        store.set(REMINDERS_KEY, v);
        if let Err(e) = store.save() {
            warn!("Failed to save reminders: {}", e);
        }
    }
}

/// A new signing starts a fresh 7 days: forget what we already told the user.
pub fn forget_reminders(map: &mut HashMap<String, NotifyLevel>, record: &InstallRecord) -> bool {
    map.remove(&record_key(record)).is_some()
}

pub fn clear_notified(app: &AppHandle, record: &InstallRecord) {
    let mut map = load_notified(app);
    if forget_reminders(&mut map, record) {
        save_notified(app, &map);
    }
}

fn pref(app: &AppHandle, key: &str) -> Option<serde_json::Value> {
    app.store("preferences.json").ok().and_then(|s| s.get(key))
}

pub fn preferred_anisette(app: &AppHandle) -> Option<String> {
    pref(app, ANISETTE_PREF_KEY)
        .and_then(|v| v.as_str().map(str::to_string))
        .filter(|s| !s.trim().is_empty())
}

fn wifi_auto_enabled(app: &AppHandle) -> bool {
    WIFI_REFRESH_PROVEN && pref(app, WIFI_PREF_KEY).and_then(|v| v.as_bool()).unwrap_or(false)
}

pub fn notify(app: &AppHandle, body: &str) {
    use tauri_plugin_notification::NotificationExt;
    if let Err(e) = app
        .notification()
        .builder()
        .title(crate::brand::APP_NAME)
        .body(body)
        .show()
    {
        warn!("Could not show a notification: {}", e);
    }
}

// ---- The tick --------------------------------------------------------------

static BUSY: AtomicBool = AtomicBool::new(false);

pub struct BusyGuard;

impl BusyGuard {
    pub fn take() -> Option<Self> {
        if BUSY.swap(true, Ordering::SeqCst) {
            None
        } else {
            Some(BusyGuard)
        }
    }
}

impl Drop for BusyGuard {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::SeqCst);
    }
}

pub fn start(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            tick(&app).await;
            tokio::time::sleep(StdDuration::from_secs(TICK_MINUTES * 60)).await;
        }
    });
}

pub async fn tick(app: &AppHandle) {
    let Some(_busy) = BusyGuard::take() else {
        return;
    };
    let records = match load_records(app) {
        Ok(r) if !r.is_empty() => r,
        _ => return,
    };
    let wifi_auto = wifi_auto_enabled(app);
    let remembered = !account::remembered_emails(app).is_empty();
    let devices = connected_devices().await;
    let mut notified = load_notified(app);
    let now = Utc::now();
    for record in &records {
        let reachable = pick_connection(&devices, &record.udid).is_some();
        let actions = due_actions(
            now,
            std::slice::from_ref(record),
            &notified,
            wifi_auto,
            reachable,
            remembered,
        );
        for action in actions {
            match action {
                Action::Notify { record_key, level } => {
                    notify(app, &notification_text(&record.name, level, wifi_auto));
                    notified.insert(record_key, level);
                    save_notified(app, &notified);
                }
                Action::AutoRefresh { .. } => match refresh_app(app, record, false).await {
                    Ok(_) => {
                        // install_ipa_inner already cleared the saved reminders.
                        notified = load_notified(app);
                        info!("Refreshed {} in the background", record.name);
                        let _ = app.emit("installs-changed", ());
                    }
                    Err(e) => warn!("Background refresh of {} failed: {}", record.name, e),
                },
            }
        }
    }
}

pub fn show_main_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// Result of a "Refresh all" run.
pub enum RefreshAllOutcome {
    /// One-line summary to show the user.
    Summary(String),
    /// Another refresh or install is already running.
    Busy,
    /// Nothing to say (the Apple ID screen was opened, or a code is needed and
    /// its notification was already shown).
    Silent,
}

/// Tray "Refresh all": runs it without any prompt and shows the summary as a
/// notification. Sign-in stays non-interactive and respects the saved pause.
pub async fn refresh_all(app: &AppHandle) {
    if let RefreshAllOutcome::Summary(text) = refresh_all_summary(app, false).await {
        notify(app, &text);
    }
}

/// In-app "Refresh all" button: the user is at the window, so signing in may
/// show the normal 2-step prompt. The summary goes back to the page.
#[tauri::command]
pub async fn refresh_all_apps(app: AppHandle) -> String {
    match refresh_all_summary(&app, true).await {
        RefreshAllOutcome::Summary(text) => text,
        RefreshAllOutcome::Busy => AppError::RefreshBusy.to_string(),
        RefreshAllOutcome::Silent => String::new(),
    }
}

/// After a failed refresh in "Refresh all": stop (do not try the next app) when
/// a code is needed, or when we are still signed out, because that means the
/// sign-in itself failed and trying again per app would only repeat it.
pub fn stop_refresh_all(err: &AppError, signed_in: bool) -> bool {
    !signed_in || matches!(err.to_string().as_str(), NEEDS_CODE_MESSAGE | NEEDS_SIGN_IN_MESSAGE)
}

const SIGN_IN_TO_REFRESH: &str = "Sign in with your Apple ID to refresh";

/// Every app whose phone is connected and whose Apple ID we can use, one
/// after another. `interactive` is the in-app button (may show the 2-step
/// prompt); the tray stays non-interactive.
pub async fn refresh_all_summary(app: &AppHandle, interactive: bool) -> RefreshAllOutcome {
    use RefreshAllOutcome::{Busy, Silent, Summary};
    let Some(_busy) = BusyGuard::take() else {
        return Busy;
    };
    let records = load_records(app).unwrap_or_default();
    if records.is_empty() {
        return Summary("No apps to refresh yet. Install one first.".into());
    }
    let signed = signed_in_email(app);
    let remembered = account::remembered_emails(app);
    let paused = app.state::<BackgroundGate>().pause().is_some();
    // The tray never signs in while paused; the button signs in itself, so only
    // a missing remembered Apple ID stops it.
    if signed.is_none() && (remembered.is_empty() || (paused && !interactive)) {
        show_main_window(app);
        let _ = app.emit("open-apple-id", ());
        return if interactive {
            Summary(SIGN_IN_TO_REFRESH.into())
        } else {
            Silent
        };
    }
    let devices = connected_devices().await;
    let eligible = |r: &InstallRecord| match &signed {
        Some(email) => can_refresh(r, email).is_ok(),
        None => remembered.iter().any(|e| e.eq_ignore_ascii_case(&r.apple_id)),
    };
    let connected: Vec<&InstallRecord> = records
        .iter()
        .filter(|r| pick_connection(&devices, &r.udid).is_some())
        .collect();
    if connected.is_empty() {
        return Summary("Plug in your iPhone, unlock it and try again.".into());
    }
    let targets: Vec<&InstallRecord> = connected.into_iter().filter(|r| eligible(r)).collect();
    if targets.is_empty() {
        return Summary(if signed.is_some() {
            "Signed in as a different Apple ID".into()
        } else {
            SIGN_IN_TO_REFRESH.into()
        });
    }
    let mut done = 0;
    let mut failed = 0;
    let mut first_error: Option<String> = None;
    let mut needs_code = false;
    for record in targets {
        match refresh_app(app, record, interactive).await {
            Ok(_) => done += 1,
            Err(e) => {
                warn!("Refresh of {} failed: {}", record.name, e);
                if matches!(e.to_string().as_str(), NEEDS_CODE_MESSAGE | NEEDS_SIGN_IN_MESSAGE) {
                    needs_code = true;
                    break;
                }
                failed += 1;
                first_error.get_or_insert_with(|| friendly_title(&e));
                if stop_refresh_all(&e, signed_in_email(app).is_some()) {
                    break;
                }
            }
        }
    }
    let _ = app.emit("installs-changed", ());
    let apps = |n: u32| if n == 1 { "1 app".to_string() } else { format!("{n} apps") };
    let summary = match (done, failed, first_error) {
        (0, 0, _) if needs_code => return Silent, // the "enter your code" notification was already shown
        (d, 0, _) => format!("Refreshed {}", apps(d)),
        (0, _, Some(title)) => title,
        (d, f, Some(title)) => format!("Refreshed {}, {f} failed: {title}", apps(d)),
        (_, _, None) => "Something went wrong".to_string(),
    };
    Summary(summary)
}
#[cfg(test)]
mod tests {
    use super::*;
    use futures::executor::block_on;
    use std::cell::Cell;
    use std::path::PathBuf;

    fn rec(expires_in: Duration) -> (InstallRecord, DateTime<Utc>) {
        let now = Utc::now();
        (
            InstallRecord {
                udid: "u1".into(),
                original_bundle_id: "com.x.app".into(),
                signed_bundle_id: "com.x.app.TEAM1".into(),
                name: "App".into(),
                apple_id: "a@b.c".into(),
                team_id: "TEAM1".into(),
                signed_at: now,
                expires_at: now + expires_in,
                ipa_copy: PathBuf::from("x.ipa"),
                catalog_id: None,
            },
            now,
        )
    }

    const KEY: &str = "u1:com.x.app.TEAM1";

    #[test]
    fn notify_two_days_once() {
        let (r, now) = rec(Duration::hours(47));
        let none = HashMap::new();
        assert_eq!(
            due_actions(now, &[r.clone()], &none, false, false, false),
            vec![Action::Notify { record_key: KEY.into(), level: NotifyLevel::TwoDays }]
        );
        let done = HashMap::from([(KEY.to_string(), NotifyLevel::TwoDays)]);
        assert!(due_actions(now, &[r], &done, false, false, false).is_empty());
    }

    #[test]
    fn notify_one_day() {
        let (r, now) = rec(Duration::hours(20));
        let two = HashMap::from([(KEY.to_string(), NotifyLevel::TwoDays)]);
        assert_eq!(
            due_actions(now, &[r.clone()], &two, false, false, false),
            vec![Action::Notify { record_key: KEY.into(), level: NotifyLevel::OneDay }]
        );
        let one = HashMap::from([(KEY.to_string(), NotifyLevel::OneDay)]);
        assert!(due_actions(now, &[r], &one, false, false, false).is_empty());
    }

    #[test]
    fn notify_expired_and_nothing_when_far() {
        let (r, now) = rec(Duration::hours(-1));
        let one = HashMap::from([(KEY.to_string(), NotifyLevel::OneDay)]);
        assert_eq!(
            due_actions(now, &[r], &one, false, false, false),
            vec![Action::Notify { record_key: KEY.into(), level: NotifyLevel::Expired }]
        );
        let (far, now) = rec(Duration::days(5));
        assert!(due_actions(now, &[far], &HashMap::new(), true, true, true).is_empty());
    }

    #[test]
    fn auto_refresh_only_when_remembered() {
        let (r, now) = rec(Duration::hours(30));
        let done = HashMap::from([(KEY.to_string(), NotifyLevel::TwoDays)]);
        assert!(due_actions(now, &[r.clone()], &done, true, true, false).is_empty());
        assert_eq!(
            due_actions(now, &[r], &done, true, true, true),
            vec![Action::AutoRefresh { record_key: KEY.into() }]
        );
    }

    #[test]
    fn auto_refresh_needs_device() {
        let (r, now) = rec(Duration::hours(30));
        let done = HashMap::from([(KEY.to_string(), NotifyLevel::TwoDays)]);
        assert!(due_actions(now, &[r.clone()], &done, true, false, true).is_empty());
        assert!(due_actions(now, &[r], &done, false, true, true).is_empty());
    }

    #[test]
    fn notification_wording() {
        assert_eq!(
            notification_text("My App", NotifyLevel::TwoDays, false),
            "My App expires in 2 days. Plug in your iPhone and press Refresh."
        );
        assert_eq!(
            notification_text("My App", NotifyLevel::OneDay, true),
            "My App expires in 1 day. It will refresh over Wi-Fi."
        );
    }

    #[test]
    fn background_2fa_notifies_once_and_pauses() {
        let gate = BackgroundGate::default();
        let attempts = Cell::new(0);
        let notes = Cell::new(0);
        for _tick in 0..2 {
            let state = block_on(background_login(
                &gate,
                false,
                true,
                |past_2fa| {
                    attempts.set(attempts.get() + 1);
                    // What the non-interactive 2FA callback does: flag it and fail at once.
                    past_2fa.store(true, Ordering::SeqCst);
                    async { Err(AppError::Auth("two-step code needed".into())) }
                },
                |_| notes.set(notes.get() + 1),
            ))
            .unwrap();
            assert_eq!(state, BackgroundLogin::NeedsCode);
        }
        assert_eq!(attempts.get(), 1, "second tick must not sign in again");
        assert_eq!(notes.get(), 1, "only one notification");

        // The user signs in themselves: the scheduler may sign in again.
        gate.reset();
        let state = block_on(background_login(&gate, false, true, |_| async { Ok(()) }, |_| {})).unwrap();
        assert_eq!(state, BackgroundLogin::Ready);
    }

    #[test]
    fn background_login_not_remembered_and_plain_failure() {
        let gate = BackgroundGate::default();
        let state = block_on(background_login(&gate, false, false, |_| async { Ok(()) }, |_| {})).unwrap();
        assert_eq!(state, BackgroundLogin::NotRemembered);
        let res = block_on(background_login(
            &gate,
            false,
            true,
            |_| async { Err(AppError::Misc("dns error".into())) },
            |_| panic!("no notification for a network failure"),
        ));
        assert!(res.is_err());
        assert!(gate.pause().is_none(), "network failures may retry next tick");
    }

    #[test]
    fn background_auth_failure_pauses() {
        let gate = BackgroundGate::default();
        let attempts = Cell::new(0);
        let notes = Cell::new(0);
        for _tick in 0..3 {
            let state = block_on(background_login(
                &gate,
                false,
                true,
                |_| {
                    attempts.set(attempts.get() + 1);
                    async { Err(AppError::Auth("-20101 incorrect".into())) }
                },
                |text| {
                    assert_eq!(text, "Open Elvane Port to sign in again");
                    notes.set(notes.get() + 1)
                },
            ))
            .unwrap();
            assert_eq!(state, BackgroundLogin::NeedsSignIn);
        }
        assert_eq!(attempts.get(), 1, "a wrong password must not be retried");
        assert_eq!(notes.get(), 1);
        gate.reset();
        assert!(gate.pause().is_none());
    }

    #[test]
    fn needs_code_survives_restart() {
        let dir = std::env::temp_dir().join(format!("elvane-gate-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("sign-in-pause.txt");
        let gate = BackgroundGate::load(file.clone());
        block_on(background_login(
            &gate,
            false,
            true,
            |past| {
                past.store(true, Ordering::SeqCst);
                async { Err(AppError::Misc("2fa".into())) }
            },
            |_| {},
        ))
        .unwrap();
        // "Restart": a new gate reads the saved pause and makes no login attempt.
        let after = BackgroundGate::load(file.clone());
        assert!(after.needs_code());
        let attempts = Cell::new(0);
        let state = block_on(background_login(
            &after,
            false,
            true,
            |_| {
                attempts.set(attempts.get() + 1);
                async { Ok(()) }
            },
            |_| {},
        ))
        .unwrap();
        assert_eq!(state, BackgroundLogin::NeedsCode);
        assert_eq!(attempts.get(), 0);
        // Only an interactive sign-in clears it, also on disk.
        after.reset();
        assert!(!BackgroundGate::load(file).needs_code());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn pause_file_garbled_is_paused() {
        let dir = std::env::temp_dir().join(format!("elvane-gate-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("sign-in-pause.txt");
        assert_eq!(BackgroundGate::load(file.clone()).pause(), None, "no file = not paused");
        for garbled in ["", "NeedsCo", "\u{0}\u{0}", "something else"] {
            std::fs::write(&file, garbled).unwrap();
            assert!(
                BackgroundGate::load(file.clone()).pause().is_some(),
                "{garbled:?} must stay paused"
            );
        }
        // An unreadable path (a folder instead of a file) is paused too.
        let as_dir = dir.join("folder");
        std::fs::create_dir_all(&as_dir).unwrap();
        assert!(BackgroundGate::load(as_dir).pause().is_some());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn reminders_are_keyed_per_signed_copy() {
        let (a, _) = rec(Duration::hours(30));
        let mut b = a.clone();
        b.signed_bundle_id = "com.x.app.TEAM2".into();
        assert_ne!(record_key(&a), record_key(&b));
        assert_eq!(record_key(&a), KEY);
    }

    #[test]
    fn refresh_all_stops_after_sign_in_failure() {
        // Still signed out after an error: the sign-in failed, do not retry per app.
        assert!(stop_refresh_all(&AppError::Auth("incorrect -20101".into()), false));
        assert!(stop_refresh_all(&AppError::Auth(NEEDS_CODE_MESSAGE.into()), false));
        // Signed in: one app failing must not stop the others.
        assert!(!stop_refresh_all(&AppError::DeviceComs("gone".into()), true));
        assert!(stop_refresh_all(&AppError::Auth(NEEDS_SIGN_IN_MESSAGE.into()), true));
    }

    #[test]
    fn install_success_clears_notified() {
        let (r, _) = rec(Duration::days(7));
        let mut map = HashMap::from([(KEY.to_string(), NotifyLevel::Expired)]);
        assert!(forget_reminders(&mut map, &r));
        assert!(map.is_empty());
        assert!(!forget_reminders(&mut map, &r));
    }
}
