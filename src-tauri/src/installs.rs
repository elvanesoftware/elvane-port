use std::path::{Path, PathBuf};


use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

pub const STORE_FILE: &str = "installs.json";
pub const STORE_KEY: &str = "records";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InstallRecord {
    pub udid: String,
    pub original_bundle_id: String,
    pub signed_bundle_id: String,
    pub name: String,
    pub apple_id: String,
    pub team_id: String,
    pub signed_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub ipa_copy: PathBuf,
    pub catalog_id: Option<String>,
}

/// Free Apple IDs sign apps for 7 days.
pub fn expiry_for(signed_at: DateTime<Utc>) -> DateTime<Utc> {
    signed_at + Duration::days(7)
}

/// Same `udid` + `signed_bundle_id` replaces the old record.
pub fn upsert_record(records: &mut Vec<InstallRecord>, r: InstallRecord) {
    if let Some(existing) = records
        .iter_mut()
        .find(|x| x.udid == r.udid && x.signed_bundle_id == r.signed_bundle_id)
    {
        *existing = r;
    } else {
        records.push(r);
    }
}

pub fn installs_for(records: &[InstallRecord], udid: &str) -> Vec<InstallRecord> {
    records.iter().filter(|r| r.udid == udid).cloned().collect()
}

/// A bundle ID on the device that is the same app as `original` but not our
/// own signed copy (`original.team_id`): installing would make a second copy.
pub fn find_conflicting_copy(
    device_bundle_ids: &[String],
    original: &str,
    team_id: &str,
) -> Option<String> {
    let ours = format!("{original}.{team_id}");
    let prefix = format!("{original}.");
    device_bundle_ids
        .iter()
        .find(|id| (id.as_str() == original || id.starts_with(&prefix)) && **id != ours)
        .cloned()
}

/// "name@example.com" -> "n***@example.com"
pub fn mask_email(email: &str) -> String {
    match email.split_once('@') {
        Some((local, domain)) if !local.is_empty() => {
            let first: String = local.chars().take(1).collect();
            format!("{first}***@{domain}")
        }
        _ => "***".to_string(),
    }
}

pub fn ipa_copy_path(app_data: &Path, original_bundle_id: &str) -> PathBuf {
    app_data.join("ipas").join(format!("{original_bundle_id}.ipa"))
}

// ---- Commands -------------------------------------------------------------

use std::collections::HashMap;

use idevice::{IdeviceService, services::installation_proxy::InstallationProxyClient};
use tauri::{AppHandle, Manager, State, Window, path::BaseDirectory};
use tauri_plugin_store::StoreExt;

use crate::{
    device::{DeviceInfo, DeviceInfoMutex, DeviceInfoWithPairing, get_provider},
    error::AppError,
    ipa::{IpaInfo, read_ipa_info},
    operation::Operation,
    sideload::{SideloaderGuard, SideloaderMutex, sideload_to},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogEntry {
    pub id: String,
    pub name: String,
    pub ipa: String,
    pub icon: String,
    pub blurb: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogApp {
    pub id: String,
    pub name: String,
    pub blurb: String,
    pub ipa_path: String,
    pub icon_data: Option<String>,
    pub bundle_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preflight {
    pub conflicting_copy: Option<String>,
    pub different_apple_id: Option<String>,
    /// The Apple ID now uses another team than its existing copy of this app.
    pub different_team: bool,
    pub active_apps: u32,
}

fn storage_err(what: &str, e: impl ToString) -> AppError {
    AppError::Storage(what.into(), e.to_string())
}

pub fn load_records(app: &AppHandle) -> Result<Vec<InstallRecord>, AppError> {
    let store = app
        .store(STORE_FILE)
        .map_err(|e| storage_err("Failed to open install records", e))?;
    Ok(store
        .get(STORE_KEY)
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default())
}

fn save_records(app: &AppHandle, records: &[InstallRecord]) -> Result<(), AppError> {
    let store = app
        .store(STORE_FILE)
        .map_err(|e| storage_err("Failed to open install records", e))?;
    store.set(
        STORE_KEY,
        serde_json::to_value(records).map_err(|e| storage_err("Failed to save install records", e))?,
    );
    store
        .save()
        .map_err(|e| storage_err("Failed to save install records", e))
}

/// If an app with the same original bundle ID on this phone was installed
/// with another Apple ID, returns that Apple ID masked.
pub fn different_apple_id(
    records: &[InstallRecord],
    udid: &str,
    original: &str,
    current_email: &str,
) -> Option<String> {
    let mut other: Option<&InstallRecord> = None;
    for r in records
        .iter()
        .filter(|r| r.udid == udid && r.original_bundle_id == original)
    {
        // Any copy of its own is enough: the current Apple ID can refresh that one.
        if r.apple_id.eq_ignore_ascii_case(current_email) {
            return None;
        }
        other.get_or_insert(r);
    }
    other.map(|r| mask_email(&r.apple_id))
}

/// True when the current Apple ID already has a copy of this app on the phone,
/// but only under another team: signing now would make a second, empty copy.
pub fn team_changed(
    records: &[InstallRecord],
    udid: &str,
    original: &str,
    current_email: &str,
    team_id: &str,
) -> bool {
    let mut own = records.iter().filter(|r| {
        r.udid == udid
            && r.original_bundle_id == original
            && r.apple_id.eq_ignore_ascii_case(current_email)
    });
    let mut any = false;
    for r in &mut own {
        if r.team_id == team_id {
            return false;
        }
        any = true;
    }
    any
}

pub fn active_app_count(records: &[InstallRecord], udid: &str, now: DateTime<Utc>) -> u32 {
    records
        .iter()
        .filter(|r| r.udid == udid && r.expires_at > now)
        .count() as u32
}

/// Refuses to sign an app under another Apple ID or team than the one it was
/// installed with (that would make a new, empty copy) unless the user agreed.
pub fn guard_apple_id(
    records: &[InstallRecord],
    udid: &str,
    original: &str,
    current_email: &str,
    team_id: &str,
    allow_different: bool,
) -> Result<(), AppError> {
    if allow_different {
        return Ok(());
    }
    if let Some(masked) = different_apple_id(records, udid, original, current_email) {
        return Err(AppError::DifferentAppleId(masked));
    }
    if team_changed(records, udid, original, current_email, team_id) {
        return Err(AppError::TeamChanged);
    }
    Ok(())
}

fn selected_device(device_state: &State<'_, DeviceInfoMutex>) -> Result<DeviceInfo, AppError> {
    Ok(selected_with_pairing(device_state)?.info)
}

fn selected_with_pairing(
    device_state: &State<'_, DeviceInfoMutex>,
) -> Result<DeviceInfoWithPairing, AppError> {
    match &*device_state.lock().unwrap() {
        Some(d) => Ok(d.clone()),
        None => Err(AppError::NoDeviceSelected),
    }
}

pub(crate) async fn identity(sideloader_state: &State<'_, SideloaderMutex>) -> Result<(String, String), AppError> {
    let mut guard = SideloaderGuard::take(sideloader_state)?;
    let email = guard.get_mut().get_email().to_string();
    let team = guard.get_mut().get_team().await?;
    Ok((email, team.team_id))
}

pub(crate) async fn device_bundle_ids(info: &DeviceInfo) -> Result<Vec<String>, AppError> {
    let provider = get_provider(info).await?;
    let mut client = InstallationProxyClient::connect(&provider).await.map_err(|e| {
        AppError::DeviceComsWithMessage("Failed to list apps on the iPhone".into(), e.to_string())
    })?;
    let apps: HashMap<String, plist::Value> = client
        .get_apps(Some("User"), None)
        .await
        .map_err(|e| {
            AppError::DeviceComsWithMessage("Failed to list apps on the iPhone".into(), e.to_string())
        })?;
    Ok(apps.into_keys().collect())
}

#[tauri::command]
pub fn list_catalog(app: AppHandle) -> Result<Vec<CatalogApp>, AppError> {
    let dir = app
        .path()
        .resolve("resources/apps", BaseDirectory::Resource)
        .map_err(|e| storage_err("Failed to find the bundled apps", e))?;
    let text = std::fs::read_to_string(dir.join("catalog.json"))
        .map_err(|e| storage_err("Failed to read the app catalog", e))?;
    let entries: Vec<CatalogEntry> =
        serde_json::from_str(&text).map_err(|e| storage_err("Failed to read the app catalog", e))?;
    use base64::Engine;
    Ok(entries
        .into_iter()
        .map(|e| {
            let ipa_path = dir.join(&e.ipa);
            let icon_data = std::fs::read(dir.join(&e.icon)).ok().map(|b| {
                format!(
                    "data:image/png;base64,{}",
                    base64::engine::general_purpose::STANDARD.encode(b)
                )
            });
            let bundle_id = read_ipa_info(&ipa_path).ok().map(|i| i.bundle_id);
            CatalogApp {
                id: e.id,
                name: e.name,
                blurb: e.blurb,
                ipa_path: ipa_path.to_string_lossy().into_owned(),
                icon_data,
                bundle_id,
            }
        })
        .collect())
}

#[tauri::command]
pub fn inspect_ipa(path: String) -> Result<IpaInfo, AppError> {
    read_ipa_info(Path::new(&path))
}

#[tauri::command]
pub fn list_installs(app: AppHandle, udid: String) -> Result<Vec<InstallRecord>, AppError> {
    Ok(installs_for(&load_records(&app)?, &udid))
}

#[tauri::command]
pub async fn preflight_install(
    app: AppHandle,
    device_state: State<'_, DeviceInfoMutex>,
    sideloader_state: State<'_, SideloaderMutex>,
    path: String,
) -> Result<Preflight, AppError> {
    // Rejects anything that is not an .ipa before touching the phone or Apple.
    let info = read_ipa_info(Path::new(&path))?;
    let device = selected_device(&device_state)?;
    let (email, team_id) = identity(&sideloader_state).await?;
    let on_phone = device_bundle_ids(&device).await?;
    let records = load_records(&app)?;
    Ok(Preflight {
        conflicting_copy: find_conflicting_copy(&on_phone, &info.bundle_id, &team_id),
        different_apple_id: different_apple_id(&records, &device.udid, &info.bundle_id, &email),
        different_team: team_changed(&records, &device.udid, &info.bundle_id, &email, &team_id),
        active_apps: active_app_count(&records, &device.udid, Utc::now()),
    })
}

#[tauri::command]
pub async fn install_ipa(
    app: AppHandle,
    window: Window,
    device_state: State<'_, DeviceInfoMutex>,
    sideloader_state: State<'_, SideloaderMutex>,
    path: String,
    catalog_id: Option<String>,
    allow_different_apple_id: bool,
) -> Result<(), AppError> {
    let op = Operation::new("install_ipa".to_string(), &window);
    op.start("install")?;
    // Keeps the background refresh away from the sideloader while we install.
    let busy = crate::scheduler::BusyGuard::take();
    let result = match (busy, selected_with_pairing(&device_state)) {
        (None, _) => Err(AppError::RefreshBusy),
        (Some(_), Err(e)) => Err(e),
        (Some(_busy), Ok(device)) => {
            install_ipa_inner(&app, device, &sideloader_state, path, catalog_id, allow_different_apple_id).await
        }
    };
    op.fail_if_err("install", result)?;
    op.complete("install")?;
    Ok(())
}

pub(crate) async fn install_ipa_inner(
    app: &AppHandle,
    target: DeviceInfoWithPairing,
    sideloader_state: &State<'_, SideloaderMutex>,
    path: String,
    catalog_id: Option<String>,
    allow_different_apple_id: bool,
) -> Result<(), AppError> {
    let info = read_ipa_info(Path::new(&path))?;
    let device = target.info.clone();
    let (email, team_id) = identity(sideloader_state).await?;
    guard_apple_id(
        &load_records(app)?,
        &device.udid,
        &info.bundle_id,
        &email,
        &team_id,
        allow_different_apple_id,
    )?;

    let data_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| storage_err("Failed to find the app data folder", e))?;
    let copy = ipa_copy_path(&data_dir, &info.bundle_id);
    // Sign from a temp file next to the stored copy and only replace the
    // stored copy once the install worked, so a failed install never destroys
    // the last good ipa.
    let temp = copy.with_file_name(format!("{}.new.ipa", info.bundle_id));
    let same_file = copy == Path::new(&path);
    if !same_file {
        if let Some(parent) = copy.parent() {
            std::fs::create_dir_all(parent).map_err(|e| storage_err("Failed to save a copy of the app", e))?;
        }
        std::fs::copy(&path, &temp).map_err(|e| storage_err("Failed to save a copy of the app", e))?;
    }

    let source = if same_file { &copy } else { &temp };
    let source_str = source.to_string_lossy().into_owned();
    let mut installed =
        sideload_to(target.clone(), sideloader_state.clone(), source_str.clone()).await;
    // Apple sometimes drops a request right after the certificate step. Listing
    // happens before registering, so one retry is safe.
    if let Err(e) = &installed {
        if is_send_failure(&e.to_string()) {
            tracing::warn!("Apple request failed to send; retrying once");
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            installed = sideload_to(target, sideloader_state.clone(), source_str).await;
        }
    }
    if let Err(e) = installed {
        if !same_file {
            std::fs::remove_file(&temp).ok();
        }
        return Err(e);
    }
    if !same_file {
        std::fs::rename(&temp, &copy).map_err(|e| storage_err("Failed to save a copy of the app", e))?;
    }

    let signed_at = Utc::now();
    let record = InstallRecord {
        udid: device.udid.clone(),
        original_bundle_id: info.bundle_id.clone(),
        signed_bundle_id: format!("{}.{}", info.bundle_id, team_id),
        name: info.name,
        apple_id: email,
        team_id,
        signed_at,
        expires_at: expiry_for(signed_at),
        ipa_copy: copy,
        catalog_id,
    };
    let mut records = load_records(app)?;
    upsert_record(&mut records, record.clone());
    save_records(app, &records)?;
    // A fresh 7 days starts now: the expiry reminders may fire again.
    crate::scheduler::clear_notified(app, &record);
    Ok(())
}

/// True when an error is Apple's request failing to send (worth one retry).
pub(crate) fn is_send_failure(err_text: &str) -> bool {
    err_text.contains("error sending request")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn send_failure_detected() {
        assert!(is_send_failure(
            "Failed to list developer app IDs\n● error sending request for url (https://x)"
        ));
    }

    #[test]
    fn other_errors_not_retried() {
        assert!(!is_send_failure("Not enough available app IDs"));
        assert!(!is_send_failure("Wrong password"));
    }

    fn rec(udid: &str, signed: &str, name: &str) -> InstallRecord {
        let now = Utc::now();
        InstallRecord {
            udid: udid.into(),
            original_bundle_id: "com.x.app".into(),
            signed_bundle_id: signed.into(),
            name: name.into(),
            apple_id: "a@b.c".into(),
            team_id: "TEAM1".into(),
            signed_at: now,
            expires_at: expiry_for(now),
            ipa_copy: PathBuf::from("x.ipa"),
            catalog_id: None,
        }
    }

    #[test]
    fn upsert_replaces_same_app() {
        let mut v = vec![rec("u1", "com.x.app.TEAM1", "Old")];
        upsert_record(&mut v, rec("u1", "com.x.app.TEAM1", "New"));
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].name, "New");
        upsert_record(&mut v, rec("u2", "com.x.app.TEAM1", "Other phone"));
        assert_eq!(v.len(), 2);
        assert_eq!(installs_for(&v, "u2").len(), 1);
    }

    #[test]
    fn guard_refuses_different_apple_id_unless_allowed() {
        let v = vec![rec("u1", "com.x.app.TEAM1", "App")];
        let refused = guard_apple_id(&v, "u1", "com.x.app", "other@b.c", "TEAM2", false);
        assert!(matches!(&refused, Err(AppError::DifferentAppleId(m)) if m == "a***@b.c"));
        assert!(guard_apple_id(&v, "u1", "com.x.app", "other@b.c", "TEAM2", true).is_ok());
        assert!(guard_apple_id(&v, "u1", "com.x.app", "A@B.C", "TEAM1", false).is_ok());
        assert!(guard_apple_id(&v, "u1", "com.other", "other@b.c", "TEAM2", false).is_ok());
    }

    #[test]
    fn guard_passes_when_current_id_has_its_own_record() {
        // Installed under a@b.c, then "Install anyway" under other@b.c (another team).
        let mut second = rec("u1", "com.x.app.TEAM2", "App");
        second.apple_id = "other@b.c".into();
        second.team_id = "TEAM2".into();
        let v = vec![rec("u1", "com.x.app.TEAM1", "App"), second];
        // Either Apple ID can refresh or reinstall its own copy.
        assert!(guard_apple_id(&v, "u1", "com.x.app", "other@b.c", "TEAM2", false).is_ok());
        assert!(guard_apple_id(&v, "u1", "com.x.app", "A@B.C", "TEAM1", false).is_ok());
        assert_eq!(different_apple_id(&v, "u1", "com.x.app", "OTHER@b.c"), None);
        // A third Apple ID is still warned about.
        assert!(guard_apple_id(&v, "u1", "com.x.app", "third@b.c", "TEAM3", false).is_err());
    }

    #[test]
    fn guard_refuses_team_change_on_refresh() {
        let v = vec![rec("u1", "com.x.app.TEAM1", "App")];
        let refused = guard_apple_id(&v, "u1", "com.x.app", "a@b.c", "TEAM9", false);
        assert!(matches!(refused, Err(AppError::TeamChanged)));
        assert_eq!(
            AppError::TeamChanged.to_string(),
            "Your Apple ID now uses a different team, so this would make a second, empty copy. Install it from Home if you want that."
        );
        assert_eq!(AppError::TeamChanged.as_ref(), "team_changed");
        assert!(team_changed(&v, "u1", "com.x.app", "A@B.C", "TEAM9"));
        // Same team, an agreed install, another phone or a new app are all fine.
        assert!(guard_apple_id(&v, "u1", "com.x.app", "a@b.c", "TEAM1", false).is_ok());
        assert!(guard_apple_id(&v, "u1", "com.x.app", "a@b.c", "TEAM9", true).is_ok());
        assert!(guard_apple_id(&v, "u2", "com.x.app", "a@b.c", "TEAM9", false).is_ok());
        assert!(guard_apple_id(&v, "u1", "com.new", "a@b.c", "TEAM9", false).is_ok());
    }

    #[test]
    fn refresh_busy_has_its_own_error() {
        assert_eq!(AppError::RefreshBusy.as_ref(), "refresh_busy");
        assert_eq!(
            AppError::RefreshBusy.to_string(),
            "Another refresh is running. Wait a moment and try again."
        );
    }

    #[test]
    fn expiry_is_seven_days() {
        let now = Utc::now();
        assert_eq!(expiry_for(now) - now, Duration::days(7));
    }

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn conflict_found_for_other_suffix() {
        assert_eq!(
            find_conflicting_copy(&ids(&["com.x.app.OTHERTEAM"]), "com.x.app", "TEAM1"),
            Some("com.x.app.OTHERTEAM".to_string())
        );
    }

    #[test]
    fn conflict_none_for_our_copy() {
        assert_eq!(
            find_conflicting_copy(&ids(&["com.x.app.TEAM1", "com.y.other"]), "com.x.app", "TEAM1"),
            None
        );
    }

    #[test]
    fn conflict_found_for_unsuffixed() {
        assert_eq!(
            find_conflicting_copy(&ids(&["com.x.app"]), "com.x.app", "TEAM1"),
            Some("com.x.app".to_string())
        );
    }

    #[test]
    fn masks_email() {
        assert_eq!(mask_email("alex@example.com"), "a***@example.com");
        assert_eq!(mask_email("nonsense"), "***");
    }

    #[test]
    fn different_apple_id_is_masked_and_same_is_ignored() {
        let v = vec![rec("u1", "com.x.app.TEAM1", "App")];
        assert_eq!(
            different_apple_id(&v, "u1", "com.x.app", "other@b.c"),
            Some("a***@b.c".to_string())
        );
        assert_eq!(different_apple_id(&v, "u1", "com.x.app", "A@B.C"), None);
        assert_eq!(different_apple_id(&v, "u2", "com.x.app", "other@b.c"), None);
    }

    #[test]
    fn counts_only_active_apps() {
        let now = Utc::now();
        let mut old = rec("u1", "com.x.old.TEAM1", "Old");
        old.expires_at = now - Duration::days(1);
        let v = vec![rec("u1", "com.x.app.TEAM1", "App"), old];
        assert_eq!(active_app_count(&v, "u1", now), 1);
    }
}
