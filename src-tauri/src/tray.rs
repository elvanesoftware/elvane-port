//! Tray icon: Open, Refresh all, Start with Windows, Quit.

use tauri::{
    AppHandle, Manager,
    menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};
use tauri_plugin_autostart::ManagerExt;
use tracing::warn;

use crate::{error::AppError, scheduler};

/// The "Start with Windows" menu entry, kept so Settings can update its tick.
pub struct AutostartCheck(pub CheckMenuItem<tauri::Wry>);

pub fn build(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open", true, None::<&str>)?;
    let refresh = MenuItem::with_id(app, "refresh", "Refresh all", true, None::<&str>)?;
    let enabled = app.autolaunch().is_enabled().unwrap_or(false);
    let auto = CheckMenuItem::with_id(app, "autostart", "Start with Windows", true, enabled, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &refresh, &auto, &separator, &quit])?;

    let mut builder = TrayIconBuilder::with_id("main")
        .tooltip(crate::brand::APP_NAME)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => scheduler::show_main_window(app),
            "refresh" => {
                let app = app.clone();
                tauri::async_runtime::spawn(async move { scheduler::refresh_all(&app).await });
            }
            "autostart" => {
                let want = app
                    .try_state::<AutostartCheck>()
                    .and_then(|c| c.0.is_checked().ok())
                    .unwrap_or(false);
                if let Err(e) = apply_autostart(app, want) {
                    warn!("Could not change Start with Windows: {}", e);
                    sync_check(app);
                }
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                scheduler::show_main_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    app.manage(AutostartCheck(auto));
    Ok(())
}

fn apply_autostart(app: &AppHandle, enabled: bool) -> Result<(), AppError> {
    let launch = app.autolaunch();
    let result = if enabled { launch.enable() } else { launch.disable() };
    result.map_err(|e| AppError::Misc(format!("Could not change Start with Windows: {e}")))
}

fn sync_check(app: &AppHandle) {
    if let Some(check) = app.try_state::<AutostartCheck>() {
        let _ = check.0.set_checked(app.autolaunch().is_enabled().unwrap_or(false));
    }
}

#[tauri::command]
pub fn autostart_enabled(app: AppHandle) -> bool {
    app.autolaunch().is_enabled().unwrap_or(false)
}

#[tauri::command]
pub fn set_autostart(app: AppHandle, enabled: bool) -> Result<(), AppError> {
    let result = apply_autostart(&app, enabled);
    sync_check(&app);
    result
}

/// Whether the Wi-Fi refresh test passed (shows the Settings toggle).
#[tauri::command]
pub fn wifi_refresh_proven() -> bool {
    crate::refresh::WIFI_REFRESH_PROVEN
}
