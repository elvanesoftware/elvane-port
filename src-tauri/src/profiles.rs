//! Reads the provisioning profiles on the iPhone to get the real expiry of each app.

use chrono::{DateTime, Utc};
use idevice::{IdeviceService, services::misagent::MisagentClient};
use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::{
    device::{DeviceInfo, DeviceInfoMutex, get_provider},
    installs::{InstallRecord, device_bundle_ids, installs_for, load_records},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileInfo {
    /// `application-identifier` without the leading "TEAMID."
    pub app_id: String,
    pub team_id: String,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MyApp {
    pub record: InstallRecord,
    pub expires_at: DateTime<Utc>,
    /// `None` when the phone couldn't be read (locked, unplugged).
    pub installed: Option<bool>,
}

/// Pulls the XML plist out of the CMS blob that wraps a `.mobileprovision`.
pub fn parse_profile(bytes: &[u8]) -> Option<ProfileInfo> {
    let start = find(bytes, b"<?xml")?;
    let end = rfind(bytes, b"</plist>")? + b"</plist>".len();
    if end <= start {
        return None;
    }
    let value = plist::Value::from_reader_xml(std::io::Cursor::new(&bytes[start..end])).ok()?;
    let dict = value.as_dictionary()?;
    let team_id = dict
        .get("TeamIdentifier")?
        .as_array()?
        .first()?
        .as_string()?
        .to_string();
    let full = dict
        .get("Entitlements")?
        .as_dictionary()?
        .get("application-identifier")?
        .as_string()?;
    let app_id = full.strip_prefix(&format!("{team_id}."))?.to_string();
    let expires_at: DateTime<Utc> = std::time::SystemTime::from(
        dict.get("ExpirationDate")?.as_date()?,
    )
    .into();
    Some(ProfileInfo {
        app_id,
        team_id,
        expires_at,
    })
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

fn rfind(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).rposition(|w| w == needle)
}

/// Joins the stored records with what is really on the phone. The profile's
/// expiry wins over the one we computed at signing time.
pub fn merge_apps(
    records: Vec<InstallRecord>,
    profiles: &[ProfileInfo],
    on_phone: Option<&[String]>,
) -> Vec<MyApp> {
    records
        .into_iter()
        .map(|record| {
            let expires_at = profiles
                .iter()
                .filter(|p| p.app_id == record.signed_bundle_id)
                .map(|p| p.expires_at)
                .max()
                .unwrap_or(record.expires_at);
            let installed =
                on_phone.map(|list| list.iter().any(|b| *b == record.signed_bundle_id));
            MyApp {
                record,
                expires_at,
                installed,
            }
        })
        .collect()
}

async fn device_profiles(info: &DeviceInfo) -> Option<Vec<ProfileInfo>> {
    let provider = get_provider(info).await.ok()?;
    let mut client = MisagentClient::connect(&provider).await.ok()?;
    let all = client.copy_all().await.ok()?;
    Some(all.iter().filter_map(|b| parse_profile(b)).collect())
}

pub async fn my_apps_for(app: &AppHandle, device: Option<DeviceInfo>) -> Vec<MyApp> {
    let records = load_records(app).unwrap_or_default();
    let Some(device) = device else {
        return merge_apps(records, &[], Some(&[]));
    };
    let mine = installs_for(&records, &device.udid);
    let on_phone = device_bundle_ids(&device).await.ok();
    let profiles = device_profiles(&device).await.unwrap_or_default();
    merge_apps(mine, &profiles, on_phone.as_deref())
}

/// Apps we installed on the selected iPhone. Without a phone (or if it can't be
/// read) the records are still returned, with `installed: false`.
#[tauri::command]
pub async fn my_apps(app: AppHandle) -> Vec<MyApp> {
    let device = app
        .state::<DeviceInfoMutex>()
        .lock()
        .unwrap()
        .as_ref()
        .map(|d| d.info.clone());
    my_apps_for(&app, device).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn parse_profile_reads_expiry() {
        let bytes = include_bytes!("../tests/fixtures/sample.mobileprovision");
        let p = parse_profile(bytes).expect("profile");
        assert_eq!(p.app_id, "com.example.app.ABCDE12345");
        assert_eq!(p.team_id, "ABCDE12345");
        assert_eq!(
            p.expires_at,
            Utc.with_ymd_and_hms(2026, 12, 20, 10, 30, 0).unwrap()
        );
    }

    fn rec(signed: &str, expires: DateTime<Utc>) -> InstallRecord {
        InstallRecord {
            udid: "u1".into(),
            original_bundle_id: "com.x.app".into(),
            signed_bundle_id: signed.into(),
            name: "App".into(),
            apple_id: "a@b.c".into(),
            team_id: "TEAM1".into(),
            signed_at: expires - chrono::Duration::days(7),
            expires_at: expires,
            ipa_copy: std::path::PathBuf::from("x.ipa"),
            catalog_id: None,
        }
    }

    fn prof(app_id: &str, expires_at: DateTime<Utc>) -> ProfileInfo {
        ProfileInfo {
            app_id: app_id.into(),
            team_id: "TEAM1".into(),
            expires_at,
        }
    }

    #[test]
    fn merge_apps_uses_latest_profile() {
        let old = Utc.with_ymd_and_hms(2026, 12, 1, 0, 0, 0).unwrap();
        let new = Utc.with_ymd_and_hms(2026, 12, 20, 0, 0, 0).unwrap();
        let r = rec("com.x.app.TEAM1", old);
        let profiles = vec![prof("com.x.app.TEAM1", new), prof("com.x.app.TEAM1", old)];
        let out = merge_apps(vec![r.clone()], &profiles, Some(&["com.x.app.TEAM1".to_string()]));
        assert_eq!(out[0].expires_at, new);
        assert_eq!(out[0].installed, Some(true));
    }

    #[test]
    fn merge_apps_unreadable_phone_is_unknown() {
        let t = Utc.with_ymd_and_hms(2026, 12, 20, 0, 0, 0).unwrap();
        let out = merge_apps(vec![rec("com.x.app.TEAM1", t)], &[], None);
        assert_eq!(out[0].installed, None);
        assert_eq!(out[0].expires_at, t);
    }

    #[test]
    fn parse_profile_garbage_is_none() {
        assert_eq!(parse_profile(b""), None);
        assert_eq!(parse_profile(&[0x30, 0x82, 0xff, 0x00, 0x91]), None);
        assert_eq!(parse_profile(b"<?xml junk </plist>"), None);
    }
}
