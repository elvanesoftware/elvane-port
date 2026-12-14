#[macro_use]
mod account;
#[macro_use]
mod device;
#[macro_use]
mod sideload;
#[macro_use]
mod pairing;
#[macro_use]
mod secure_storage;
mod anisette;
mod brand;
mod checks;
mod devmode;
mod error;
mod installs;
mod ipa;
mod limits;
mod logging;
mod migrate;
mod operation;
mod profiles;
mod refresh;
mod scheduler;
mod tray;

use crate::{
    account::{
        delete_account, delete_app_id, get_certificates, invalidate_account, list_app_ids,
        logged_in_as, login_new, login_stored, reset_anisette_state, revoke_certificate,
    },
    device::{
        DeviceInfoMutex, PairingCancelToken, cancel_pairing, list_devices, set_selected_device,
    },
    pairing::{delete_stored_rppairing, has_stored_rppairing},
    secure_storage::{force_disable_keyring, keyring_available},
    sideload::{SideloaderMutex, sideload_operation},
};
use tauri::Manager;
use tracing_subscriber::{Layer, Registry, fmt, layer::SubscriberExt, util::SubscriberInitExt};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // Must be first: a second launch just brings the first window forward.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            scheduler::show_main_window(app);
        }))
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--hidden"]),
        ))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_store::Builder::new().build())
        .on_window_event(|window, event| {
            // Closing the window keeps the app in the tray; Quit in the tray menu exits.
            if window.label() == "main"
                && let tauri::WindowEvent::CloseRequested { api, .. } = event
            {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .setup(|app| {
            let log_dir = app
                .path()
                .app_data_dir()
                .expect("failed to get app data dir")
                .join("logs");

            std::fs::create_dir_all(&log_dir).ok();

            let file_appender = tracing_appender::rolling::RollingFileAppender::builder()
                .rotation(tracing_appender::rolling::Rotation::DAILY)
                .filename_prefix(brand::LOG_FILE_PREFIX)
                .filename_suffix("log")
                .max_log_files(2)
                .build(&log_dir)
                .expect("failed to create log file appender");

            let level = if std::env::var("ELVANE_PORT_DEBUG").as_deref() == Ok("1") {
                tracing_subscriber::filter::LevelFilter::DEBUG
            } else {
                tracing_subscriber::filter::LevelFilter::INFO
            };

            let file_layer = fmt::layer()
                .with_writer(logging::RedactingMakeWriter(file_appender))
                .with_target(true)
                .with_ansi(false)
                .with_filter(level);

            let frontend_layer = logging::FrontendLoggingLayer::new(app.handle().clone())
                .with_filter(level);

            Registry::default()
                .with(file_layer)
                .with(frontend_layer)
                .init();

            std::panic::set_hook(Box::new(|panic_info| {
                let thread = std::thread::current();
                let thread_name = thread.name().unwrap_or("<unnamed>");

                let message = if let Some(s) = panic_info.payload().downcast_ref::<&str>() {
                    s.to_string()
                } else if let Some(s) = panic_info.payload().downcast_ref::<String>() {
                    s.clone()
                } else {
                    "<non-string panic payload>".to_string()
                };

                let location = panic_info
                    .location()
                    .map(|loc| format!("{}:{}", loc.file(), loc.line()))
                    .unwrap_or_else(|| "<unknown>".to_string());

                let backtrace = std::backtrace::Backtrace::capture();

                tracing::error!(
                    target: "panic",
                    thread = thread_name,
                    location = location,
                    message = message,
                    backtrace = %backtrace,
                    "panic captured"
                );
            }));

            app.manage(DeviceInfoMutex::new(None));
            app.manage(SideloaderMutex::new(None));
            app.manage(PairingCancelToken::new(None));
            app.manage(scheduler::BackgroundGate::load(
                app.path()
                    .app_data_dir()
                    .expect("failed to get app data dir")
                    .join("sign-in-pause.txt"),
            ));

            tray::build(app.handle())?;
            // Autostart launches with --hidden: stay in the tray.
            if !std::env::args().any(|a| a == "--hidden") {
                scheduler::show_main_window(app.handle());
            }
            scheduler::start(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            login_new,
            anisette::anisette_servers,
            invalidate_account,
            logged_in_as,
            login_stored,
            delete_account,
            list_devices,
            sideload_operation,
            set_selected_device,
            get_certificates,
            revoke_certificate,
            list_app_ids,
            delete_app_id,
            reset_anisette_state,
            delete_stored_rppairing,
            keyring_available,
            force_disable_keyring,
            cancel_pairing,
            has_stored_rppairing,
            checks::pc_check,
            devmode::developer_mode_enabled,
            devmode::open_log_folder,
            installs::list_catalog,
            installs::inspect_ipa,
            installs::list_installs,
            installs::preflight_install,
            installs::install_ipa,
            profiles::my_apps,
            limits::app_limits,
            limits::can_refresh_app,
            tray::autostart_enabled,
            tray::set_autostart,
            tray::wifi_refresh_proven,
            scheduler::refresh_all_apps,
            migrate::existing_signin_found,
            migrate::import_existing_signin,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
