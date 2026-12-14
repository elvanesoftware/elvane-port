//! Free-account limits: 3 active apps per iPhone, 10 App IDs per 7 days.

use chrono::{DateTime, Utc};
use isideload::dev::app_ids::ListAppIdsResponse;
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::{
    device::DeviceInfoMutex,
    error::AppError,
    installs::{InstallRecord, mask_email},
    profiles::{MyApp, my_apps_for},
    sideload::{SideloaderGuard, SideloaderMutex},
};

pub const MAX_ACTIVE_APPS: u32 = 3;
pub const DEFAULT_APP_IDS_MAX: u32 = 10;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Limits {
    /// `None` when the phone couldn't be read.
    pub active_apps: Option<u32>,
    pub max_active_apps: u32,
    pub app_ids_used: u32,
    pub app_ids_max: u32,
    pub next_app_id_free_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefreshBlock {
    /// Holds the masked Apple ID the app was installed with.
    DifferentAppleId(String),
}

pub fn compute_limits(
    my_apps: &[MyApp],
    app_ids: &ListAppIdsResponse,
    now: DateTime<Utc>,
) -> Limits {
    let active_apps = if my_apps.iter().any(|a| a.installed.is_none()) {
        None
    } else {
        Some(
            my_apps
                .iter()
                .filter(|a| a.installed == Some(true) && a.expires_at > now)
                .count() as u32,
        )
    };
    let app_ids_max = app_ids
        .max_quantity
        .map(|m| m as u32)
        .unwrap_or(DEFAULT_APP_IDS_MAX);
    let app_ids_used = match app_ids.available_quantity {
        Some(avail) => (app_ids_max as i64 - avail).clamp(0, app_ids_max as i64) as u32,
        None => app_ids.app_ids.len() as u32,
    };
    // A free App ID expires 7 days after it was made; the earliest one still
    // running is the next slot to free up.
    let next_app_id_free_at = app_ids
        .app_ids
        .iter()
        .filter_map(|a| a.expiration_date.clone())
        .map(|d| DateTime::<Utc>::from(std::time::SystemTime::from(d)))
        .filter(|d| *d > now)
        .min();
    Limits {
        active_apps,
        max_active_apps: MAX_ACTIVE_APPS,
        app_ids_used,
        app_ids_max,
        next_app_id_free_at,
    }
}

pub fn can_refresh(
    record: &InstallRecord,
    signed_in_apple_id: &str,
) -> Result<(), RefreshBlock> {
    if record.apple_id.eq_ignore_ascii_case(signed_in_apple_id) {
        Ok(())
    } else {
        Err(RefreshBlock::DifferentAppleId(mask_email(&record.apple_id)))
    }
}

/// `None` when the app can be refreshed, otherwise the reason to show.
#[tauri::command]
pub fn can_refresh_app(
    record: InstallRecord,
    sideloader_state: State<'_, SideloaderMutex>,
) -> Result<Option<String>, AppError> {
    let mut guard = SideloaderGuard::take(&sideloader_state)?;
    let email = guard.get_mut().get_email().to_string();
    Ok(match can_refresh(&record, &email) {
        Ok(()) => None,
        Err(RefreshBlock::DifferentAppleId(masked)) => Some(format!(
            "Signed in as a different Apple ID ({}). Sign in as the one this app was installed with.",
            masked
        )),
    })
}

#[tauri::command]
pub async fn app_limits(
    app: AppHandle,
    sideloader_state: State<'_, SideloaderMutex>,
) -> Result<Limits, AppError> {
    let device = app
        .state::<DeviceInfoMutex>()
        .lock()
        .unwrap()
        .as_ref()
        .map(|d| d.info.clone());
    let apps = my_apps_for(&app, device).await;
    let ids = crate::account::list_app_ids(sideloader_state).await?;
    Ok(compute_limits(&apps, &ids, Utc::now()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;
    use std::path::PathBuf;

    fn rec(apple_id: &str) -> InstallRecord {
        let now = Utc::now();
        InstallRecord {
            udid: "u1".into(),
            original_bundle_id: "com.x.app".into(),
            signed_bundle_id: "com.x.app.TEAM1".into(),
            name: "App".into(),
            apple_id: apple_id.into(),
            team_id: "TEAM1".into(),
            signed_at: now,
            expires_at: now + Duration::days(7),
            ipa_copy: PathBuf::from("x.ipa"),
            catalog_id: None,
        }
    }

    fn app(installed: Option<bool>) -> MyApp {
        let r = rec("a@b.c");
        MyApp {
            expires_at: r.expires_at,
            record: r,
            installed,
        }
    }

    fn ids(max: Option<u64>, avail: Option<i64>) -> ListAppIdsResponse {
        ListAppIdsResponse {
            app_ids: vec![],
            max_quantity: max,
            available_quantity: avail,
        }
    }

    #[test]
    fn limits_counts_active_apps() {
        let apps = vec![app(Some(true)), app(Some(true)), app(Some(false))];
        let l = compute_limits(&apps, &ids(None, None), Utc::now());
        assert_eq!(l.active_apps, Some(2));
        assert_eq!(l.max_active_apps, 3);
    }

    #[test]
    fn limits_active_unknown_when_phone_unreadable() {
        let apps = vec![app(Some(true)), app(None)];
        let l = compute_limits(&apps, &ids(None, None), Utc::now());
        assert_eq!(l.active_apps, None);
    }

    #[test]
    fn limits_uses_server_max() {
        let l = compute_limits(&[], &ids(Some(10), Some(3)), Utc::now());
        assert_eq!(l.app_ids_used, 7);
        assert_eq!(l.app_ids_max, 10);
        assert_eq!(l.next_app_id_free_at, None);
    }

    #[test]
    fn refresh_blocked_when_apple_id_differs() {
        assert_eq!(
            can_refresh(&rec("owner@example.com"), "other@example.com"),
            Err(RefreshBlock::DifferentAppleId("o***@example.com".into()))
        );
    }

    #[test]
    fn refresh_allowed_same_apple_id() {
        assert_eq!(can_refresh(&rec("Owner@Example.com"), "owner@example.COM"), Ok(()));
    }
}
