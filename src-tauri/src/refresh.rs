//! Re-signing an installed app with the Apple ID it was installed with.
//! The signing itself is `installs::install_ipa_inner`; this module only
//! picks the phone, makes sure we are signed in and keeps the user's own
//! device selection untouched.

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use tauri::{AppHandle, Manager};
use tokio_util::sync::CancellationToken;

use crate::{
    account,
    device::{DeviceInfo, DeviceInfoWithPairing, get_usbmuxd, list_devices},
    error::AppError,
    installs::{InstallRecord, install_ipa_inner, load_records},
    limits::{RefreshBlock, can_refresh},
    pairing::pairing_file,
    scheduler::{BackgroundGate, BackgroundLogin, background_login, notify, preferred_anisette},
    sideload::SideloaderMutex,
};

/// Flip to true once the Wi-Fi refresh test on a real phone has passed. It
/// shows the "Refresh over Wi-Fi automatically" setting and lets the
/// scheduler refresh without the phone on USB.
pub const WIFI_REFRESH_PROVEN: bool = false;

/// Shown when a background sign-in needs the user's 2-step code.
pub const NEEDS_CODE_MESSAGE: &str = "Open Elvane Port to enter your code";
/// Shown when a background sign-in failed and must not be retried.
pub const NEEDS_SIGN_IN_MESSAGE: &str = "Open Elvane Port to sign in again";

/// Prefers the USB connection of `udid` over the Wi-Fi one.
pub fn pick_connection(devs: &[DeviceInfo], udid: &str) -> Option<DeviceInfo> {
    let of_phone = || devs.iter().filter(|d| d.udid == udid);
    of_phone()
        .find(|d| d.connection_type == "USB")
        .or_else(|| of_phone().find(|d| d.connection_type == "Network"))
        .cloned()
}

pub async fn connected_devices() -> Vec<DeviceInfo> {
    match list_devices().await {
        Ok(list) => list.into_iter().filter_map(Result::ok).collect(),
        Err(_) => Vec::new(),
    }
}

pub fn signed_in_email(app: &AppHandle) -> Option<String> {
    // The session, not the sideloader: that is checked out during an install.
    let _ = app;
    crate::sideload::session_get()
}

/// Plain-words title for a refresh failure (same wording as the friendly
/// errors in the UI).
pub fn friendly_title(err: &AppError) -> String {
    let text = err.to_string();
    let lower = text.to_lowercase();
    let title = match err {
        AppError::DifferentAppleId(_) => "Signed in as a different Apple ID",
        AppError::TeamChanged => "Your Apple ID now uses a different team",
        AppError::RefreshBusy => "Another refresh is running",
        AppError::NotLoggedIn => "Sign in with your Apple ID first",
        AppError::NoDeviceSelected => "Your iPhone was disconnected",
        AppError::Anisette(_) => "Can't reach Apple's sign-in helpers",
        AppError::NotEnoughAppIds(_) => "You've used your 10 app slots for this week",
        AppError::MaxApps(_) => "Free Apple IDs can have 3 apps on a phone",
        AppError::LockdownPairing(..) | AppError::RemotePairing(_) => {
            "Your iPhone needs to trust this PC again"
        }
        AppError::Auth(_) if lower.contains("-20101") || lower.contains("incorrect") => {
            "Wrong Apple ID or password"
        }
        _ if lower.contains("disconnected") || lower.contains("broken pipe") => {
            "Your iPhone was disconnected"
        }
        AppError::Misc(_)
            if lower.contains("error sending request")
                || lower.contains("dns error")
                || lower.contains("timed out") =>
        {
            "Can't reach Apple's sign-in helpers"
        }
        _ => "Something went wrong",
    };
    title.to_string()
}

fn block_to_error(b: RefreshBlock) -> AppError {
    match b {
        RefreshBlock::DifferentAppleId(masked) => AppError::DifferentAppleId(masked),
    }
}

/// Makes sure a sideloader for `email` is signed in. Returns the signed-in
/// Apple ID. Background mode never opens a window and never retries a login
/// that already reached 2-step verification.
async fn ensure_signed_in(app: &AppHandle, email: &str, interactive: bool) -> Result<String, AppError> {
    if let Some(e) = signed_in_email(app) {
        return Ok(e);
    }
    let remembered = account::remembered_emails(app)
        .iter()
        .any(|e| e.eq_ignore_ascii_case(email));
    let anisette = preferred_anisette(app);
    if interactive {
        if !remembered {
            return Err(AppError::NotLoggedIn);
        }
        let window = app.get_webview_window("main").map(|w| w.as_ref().window().clone());
        account::login_remembered(app, window, email, anisette, Arc::new(AtomicBool::new(false)))
            .await?;
    } else {
        let gate = app.state::<BackgroundGate>();
        let state = background_login(
            &gate,
            false,
            remembered,
            |past_2fa| account::login_remembered(app, None, email, anisette, past_2fa),
            |text| notify(app, text),
        )
        .await?;
        match state {
            BackgroundLogin::Ready => {}
            BackgroundLogin::NeedsCode => return Err(AppError::Auth(NEEDS_CODE_MESSAGE.into())),
            BackgroundLogin::NeedsSignIn => return Err(AppError::Auth(NEEDS_SIGN_IN_MESSAGE.into())),
            BackgroundLogin::NotRemembered => return Err(AppError::NotLoggedIn),
        }
    }
    signed_in_email(app).ok_or(AppError::NotLoggedIn)
}

/// Re-signs the stored copy of `record` with its own Apple ID and installs it
/// over the old one (data stays). Picks the USB connection if there is one.
pub async fn refresh_app(
    app: &AppHandle,
    record: &InstallRecord,
    interactive: bool,
) -> Result<InstallRecord, AppError> {
    let signed_in = ensure_signed_in(app, &record.apple_id, interactive).await?;
    can_refresh(record, &signed_in).map_err(block_to_error)?;
    let (_, team_id) = crate::installs::identity(&app.state::<SideloaderMutex>()).await?;
    check_record_team(record, &team_id)?;

    let devices = connected_devices().await;
    let info = pick_connection(&devices, &record.udid).ok_or_else(|| {
        AppError::DeviceComs("Your iPhone was disconnected or is locked".into())
    })?;

    let mut usbmuxd = get_usbmuxd().await?;
    let pairing = pairing_file(app, &info, &mut usbmuxd, CancellationToken::new()).await?;

    let sideloader_state = app.state::<SideloaderMutex>();
    // The device is passed explicitly: the user's own selection is never touched.
    let result = install_ipa_inner(
        app,
        DeviceInfoWithPairing { info, pairing },
        &sideloader_state,
        record.ipa_copy.to_string_lossy().into_owned(),
        record.catalog_id.clone(),
        false,
    )
    .await;
    result?;
    find_refreshed(load_records(app)?, record)
        .ok_or_else(|| AppError::Misc("The refreshed app was not saved".into()))
}

/// Refresh keeps the app's own team; a record from an older team would
/// otherwise reinstall the new-team copy and report the old record as done.
pub fn check_record_team(record: &InstallRecord, current_team: &str) -> Result<(), AppError> {
    if record.team_id == current_team {
        Ok(())
    } else {
        Err(AppError::TeamChanged)
    }
}

/// The saved record of the copy that was just refreshed. Looked up by signed
/// bundle ID: two Apple IDs may each have their own copy of the same app.
pub fn find_refreshed(records: Vec<InstallRecord>, record: &InstallRecord) -> Option<InstallRecord> {
    records
        .into_iter()
        .find(|r| r.udid == record.udid && r.signed_bundle_id == record.signed_bundle_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev(udid: &str, kind: &str) -> DeviceInfo {
        DeviceInfo {
            name: "iPhone".into(),
            id: 1,
            udid: udid.into(),
            connection_type: kind.into(),
            version: "17.0".into(),
        }
    }

    #[test]
    fn prefers_usb_over_network() {
        let devs = vec![dev("u1", "Network"), dev("u2", "USB"), dev("u1", "USB")];
        assert_eq!(pick_connection(&devs, "u1").unwrap().connection_type, "USB");
        let only_net = vec![dev("u1", "Network")];
        assert_eq!(pick_connection(&only_net, "u1").unwrap().connection_type, "Network");
        assert!(pick_connection(&devs, "u3").is_none());
        assert!(pick_connection(&[dev("u1", "Unknown")], "u1").is_none());
    }

    #[test]
    fn refresh_finds_record_by_signed_bundle_id() {
        use crate::installs::expiry_for;
        let now = chrono::Utc::now();
        let mk = |signed: &str, apple_id: &str| InstallRecord {
            udid: "u1".into(),
            original_bundle_id: "com.x.app".into(),
            signed_bundle_id: signed.into(),
            name: "App".into(),
            apple_id: apple_id.into(),
            team_id: signed.rsplit('.').next().unwrap().into(),
            signed_at: now,
            expires_at: expiry_for(now),
            ipa_copy: "x.ipa".into(),
            catalog_id: None,
        };
        // Same udid and original bundle id, two Apple IDs: the second copy must win.
        let a = mk("com.x.app.TEAMA", "a@b.c");
        let b = mk("com.x.app.TEAMB", "b@b.c");
        let all = vec![a.clone(), b.clone()];
        assert_eq!(find_refreshed(all.clone(), &b), Some(b.clone()));
        assert_eq!(find_refreshed(all, &a), Some(a));
        assert_eq!(find_refreshed(vec![b.clone()], &mk("com.x.app.TEAMC", "c@b.c")), None);
    }

    #[test]
    fn refresh_refuses_old_team_record() {
        let now = chrono::Utc::now();
        let old = InstallRecord {
            udid: "u1".into(),
            original_bundle_id: "com.x.app".into(),
            signed_bundle_id: "com.x.app.OLD".into(),
            name: "App".into(),
            apple_id: "a@b.c".into(),
            team_id: "OLD".into(),
            signed_at: now,
            expires_at: crate::installs::expiry_for(now),
            ipa_copy: "x.ipa".into(),
            catalog_id: None,
        };
        assert!(matches!(check_record_team(&old, "NEW"), Err(AppError::TeamChanged)));
        assert!(check_record_team(&old, "OLD").is_ok());
    }

    #[test]
    fn friendly_titles() {
        assert_eq!(
            friendly_title(&AppError::DifferentAppleId("a***@b.c".into())),
            "Signed in as a different Apple ID"
        );
        assert_eq!(
            friendly_title(&AppError::DeviceComs("Your iPhone was disconnected or is locked".into())),
            "Your iPhone was disconnected"
        );
        assert_eq!(friendly_title(&AppError::Misc("x".into())), "Something went wrong");
    }
}
