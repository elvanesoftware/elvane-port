//! Reads whether Developer Mode is on, and opens the log folder for the Help page.

use idevice::{IdeviceService, lockdown::LockdownClient};
use tauri::{AppHandle, Manager};
use tauri_plugin_opener::OpenerExt;

use crate::{
    device::{DeviceInfoMutex, get_provider, get_usbmuxd},
    error::AppError,
};

/// Turns the raw lockdown value into a yes/no. Anything that isn't a boolean
/// (missing, or a type we don't know) is "unknown".
pub fn parse_devmode(v: Option<plist::Value>) -> Option<bool> {
    v.and_then(|v| v.as_boolean())
}

async fn read_devmode(udid: &str, info: &crate::device::DeviceInfo) -> Option<bool> {
    let mut usbmuxd = get_usbmuxd().await.ok()?;
    let pairing_file = usbmuxd.get_pair_record(udid).await.ok()?;
    let provider = get_provider(info).await.ok()?;
    let mut lc = LockdownClient::connect(&provider).await.ok()?;
    lc.start_session(&pairing_file).await.ok()?;
    let value = lc
        .get_value(
            Some("DeveloperModeStatus"),
            Some("com.apple.security.mac.amfi"),
        )
        .await
        .ok();
    parse_devmode(value)
}

/// `Some(true/false)` when the phone reports Developer Mode, `None` otherwise
/// (no phone, locked, or iOS older than 16).
#[tauri::command]
pub async fn developer_mode_enabled(app: AppHandle) -> Option<bool> {
    let info = app
        .state::<DeviceInfoMutex>()
        .lock()
        .unwrap()
        .as_ref()
        .map(|d| d.info.clone())?;
    read_devmode(&info.udid, &info).await
}

#[tauri::command]
pub async fn open_log_folder(app: AppHandle) -> Result<(), AppError> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| AppError::DeviceComs(e.to_string()))?
        .join("logs");
    std::fs::create_dir_all(&dir).ok();
    app.opener()
        .open_path(dir.to_string_lossy(), None::<&str>)
        .map_err(|e| AppError::DeviceComs(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devmode_parses_status() {
        assert_eq!(parse_devmode(Some(plist::Value::Boolean(true))), Some(true));
        assert_eq!(
            parse_devmode(Some(plist::Value::Boolean(false))),
            Some(false)
        );
        assert_eq!(parse_devmode(None), None);
        assert_eq!(parse_devmode(Some(plist::Value::String("x".into()))), None);
    }
}
