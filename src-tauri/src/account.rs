use futures::FutureExt;
use isideload::{
    anisette::{
        AnisetteClientInfo,
        remote_v3::{ANISETTE_STATE_KEY, RemoteV3AnisetteProvider},
    },
    auth::apple_account::{AppleAccount, TwoFactorCallbackParams, TwoFactorCallbackResponse},
    dev::{
        app_ids::{AppIdsApi, ListAppIdsResponse},
        certificates::{CertificatesApi, DevelopmentCertificate},
        developer_session::DeveloperSession,
    },
    sideload::{
        SideloaderBuilder,
        builder::{ExtensionsBehavior, ExtensionsBehaviorSelection, MaxCertsBehavior},
        sideloader::Sideloader,
    },
    util::callbacks::{ExtensionsBehaviorCallbackBox, MaxCertsCallbackBox},
};
use keyring::Entry;
use rootcause::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Listener, Manager, State, Window};
use tauri_plugin_store::StoreExt;
use tracing::debug;

use crate::{
    error::AppError,
    secure_storage::create_sideloading_storage,
    scheduler::BackgroundGate,
    sideload::{SideloaderGuard, SideloaderMutex},
};

#[tauri::command]
pub async fn login_new(
    handle: AppHandle,
    window: Window,
    sideloader_state: State<'_, SideloaderMutex>,
    email: String,
    password: String,
    anisette_server: Option<String>,
    save_credentials: bool,
) -> Result<(), AppError> {
    let account = login(
        &handle,
        Some(window),
        &email,
        &password,
        anisette_server,
        Arc::new(AtomicBool::new(false)),
    )
    .await?;
    {
        let mut sideloader_guard = sideloader_state.lock().unwrap();
        crate::sideload::session_set(account.get_email());
        *sideloader_guard = Some(account);
    }
    handle.state::<BackgroundGate>().reset();
    // Tell the window (it re-reads who is signed in) whichever path signed in.
    let _ = handle.emit("signed-in", ());

    if save_credentials {
        let pass_entry = Entry::new(crate::brand::KEYRING_SERVICE, &email).map_err(|e| {
            AppError::KeyringWithMessage(
                "Failed to create entry for credentials".into(),
                e.to_string(),
            )
        })?;
        if pass_entry.get_password().ok().as_deref() != Some(password.as_str()) {
            pass_entry.set_password(&password).map_err(|e| {
                AppError::KeyringWithMessage("Failed to save credentials".into(), e.to_string())
            })?;
        }
        let store = handle
            .store("data.json")
            .map_err(|e| AppError::Misc(format!("Failed to get store: {:?}", e)))?;
        let mut existing_ids = store
            .get("ids")
            .unwrap_or_else(|| Value::Array(vec![]))
            .as_array()
            .cloned()
            .unwrap_or_else(std::vec::Vec::new);
        let value = Value::String(email.clone());
        if !existing_ids.contains(&value) {
            existing_ids.push(value);
        }
        store.set("ids", Value::Array(existing_ids));
    }
    Ok(())
}

#[tauri::command]
pub async fn login_stored(
    handle: AppHandle,
    window: Window,
    email: String,
    anisette_server: Option<String>,
) -> Result<(), AppError> {
    login_remembered(
        &handle,
        Some(window),
        &email,
        anisette_server,
        Arc::new(AtomicBool::new(false)),
    )
    .await
}

/// Signs in with the password kept in Credential Manager. `window` None means
/// background mode: no prompt is shown, a 2-step request fails at once (and
/// `past_2fa` is set so the caller can tell).
pub async fn login_remembered(
    handle: &AppHandle,
    window: Option<Window>,
    email: &str,
    anisette_server: Option<String>,
    past_2fa: Arc<AtomicBool>,
) -> Result<(), AppError> {
    let pass_entry = Entry::new(crate::brand::KEYRING_SERVICE, email).map_err(|e| {
        AppError::KeyringWithMessage(
            "Failed to create keyring entry for credentials".to_string(),
            e.to_string(),
        )
    })?;
    let password = pass_entry.get_password().map_err(|e| {
        AppError::KeyringWithMessage("Failed to get credentials".to_string(), e.to_string())
    })?;
    let account = login(handle, window, email, &password, anisette_server, past_2fa).await?;
    {
        let sideloader_state = handle.state::<SideloaderMutex>();
        let mut sideloader_guard = sideloader_state.lock().unwrap();
        crate::sideload::session_set(account.get_email());
        *sideloader_guard = Some(account);
    }
    handle.state::<BackgroundGate>().reset();
    // Tell the window (it re-reads who is signed in) whichever path signed in.
    let _ = handle.emit("signed-in", ());
    Ok(())
}

/// Saved Apple IDs whose password is really in Credential Manager.
pub fn remembered_emails(app: &AppHandle) -> Vec<String> {
    let Ok(store) = app.store("data.json") else {
        return Vec::new();
    };
    store
        .get("ids")
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|v| v.as_str().map(str::to_string))
        .filter(|email| {
            Entry::new(crate::brand::KEYRING_SERVICE, email)
                .and_then(|e| e.get_password())
                .is_ok()
        })
        .collect()
}

#[tauri::command]
pub fn delete_account(handle: AppHandle, email: String) -> Result<(), AppError> {
    let store = handle
        .store("data.json")
        .map_err(|e| AppError::Misc(format!("Failed to get store: {:?}", e)))?;
    let mut existing_ids = store
        .get("ids")
        .unwrap_or_else(|| Value::Array(vec![]))
        .as_array()
        .cloned()
        .unwrap_or_else(std::vec::Vec::new);
    existing_ids.retain(|v| v.as_str().is_none_or(|s| s != email));
    store.set("ids", Value::Array(existing_ids));
    let pass_entry = Entry::new(crate::brand::KEYRING_SERVICE, &email).map_err(|e| {
        AppError::KeyringWithMessage(
            "Failed to create keyring entry for credentials".into(),
            e.to_string(),
        )
    })?;
    pass_entry.delete_credential().map_err(|e| {
        AppError::KeyringWithMessage("Failed to delete credentials".into(), e.to_string())
    })?;
    Ok(())
}

#[tauri::command]
pub fn logged_in_as() -> Option<String> {
    // Not the sideloader: that is checked out while an install runs.
    crate::sideload::session_get()
}

#[tauri::command]
pub fn invalidate_account(app: AppHandle, sideloader_state: State<'_, SideloaderMutex>) {
    let mut sideloader_guard = sideloader_state.lock().unwrap();
    *sideloader_guard = None;
    crate::sideload::session_clear();
    let _ = app.emit("signed-in", ());
}

#[tauri::command]
pub fn reset_anisette_state(
    app: AppHandle, // sideloader_state: State<'_, SideloaderMutex>,
) -> Result<bool, AppError> {
    // I failed to consider when designing the api like this that it would require you to be signed in...
    // maybe i should try thinking ahead
    // let mut sideloader = SideloaderGuard::take(&sideloader_state)?;
    // let provider_guard = sideloader
    //     .get_mut()
    //     .get_dev_session()
    //     .get_anisette_provider();
    // let provider = provider_guard.read().await;
    // let res = provider.reset_anisette_state()?;

    let storage = create_sideloading_storage(&app)?;
    let res = storage.delete(ANISETTE_STATE_KEY)?;
    Ok(res)
}

type LoggedIn = Sideloader<MaxCertsCallbackBox, ExtensionsBehaviorCallbackBox>;

/// `anisette_server` None = automatic: try the last good server, then the others, once each.
async fn login(
    app: &AppHandle,
    window: Option<Window>,
    email: &str,
    password: &str,
    anisette_server: Option<String>,
    past_2fa: Arc<AtomicBool>,
) -> Result<LoggedIn, AppError> {
    // Interactive sign-in only: offer to reuse an old signing key before any
    // certificate is requested. Background logins never ask.
    if let Some(w) = &window {
        crate::migrate::ask_at_signin(app, w, email).await;
    }
    let servers = crate::anisette::ordered_servers(
        crate::anisette::read_last_good(app).as_deref(),
        anisette_server.as_deref(),
    );
    let (account, used) = crate::anisette::login_with_fallback(servers, past_2fa.clone(), |server| {
        let window = window.clone();
        let past_2fa = past_2fa.clone();
        async move {
            let res = login_once(app, window, email, password, server, past_2fa).await;
            // Only wipe the saved anisette state when it looks broken, not on network errors.
            if let Err(e) = &res
                && crate::anisette::needs_state_reset(e)
                && let Err(reset_err) = reset_anisette_state(app.clone())
            {
                debug!("Failed to reset anisette state: {}", reset_err);
            }
            res
        }
    })
    .await?;
    crate::anisette::write_last_good(app, &used);
    Ok(account)
}

async fn login_once(
    app: &AppHandle,
    window: Option<Window>,
    email: &str,
    password: &str,
    anisette_server: String,
    past_2fa: Arc<AtomicBool>,
) -> Result<LoggedIn, AppError> {
    let tfa_closure = {
        let window_clone = window.clone();
        move |params: TwoFactorCallbackParams| {
            let window_clone = window_clone.clone();
            past_2fa.store(true, Ordering::SeqCst);

            async move {
                // Background mode: never show a window; fail at once so the
                // caller can ask the user to open the app.
                let Some(window_clone) = window_clone else {
                    return Err(rootcause::report!("A 2-step code is needed"));
                };
                window_clone
                    .emit("2fa-required", params)
                    .context("Failed to emit 2fa-required event")?;

                let (tx, rx) = std::sync::mpsc::channel::<String>();
                let handler_id = window_clone.listen("2fa-recieved", move |event| {
                    let code = event.payload();
                    let _ = tx.send(code.to_string());
                });

                let result = rx.recv_timeout(Duration::from_secs(120))?;
                window_clone.unlisten(handler_id);

                let code = result.trim_matches('"').to_string();
                Ok(TwoFactorCallbackResponse::SubmitCode(code))
            }
            .boxed()
        }
    };

    let anisette_url = if !anisette_server.starts_with("http") {
        format!("https://{}", anisette_server)
    } else {
        anisette_server
    };

    let mut account = AppleAccount::builder(&email.to_lowercase())
        .anisette_provider(
            RemoteV3AnisetteProvider::default_provider()?
                .set_serial_number("0".to_string())
                .set_storage(create_sideloading_storage(app)?)
                // just temporary while waiting for the anisette servers to start reporting this
                .set_client_info_override(Some(AnisetteClientInfo {
                    client_info:
                        "<MacBookPro17,1> <Mac OS X;27.2.1;26B131> <com.apple.AuthKit/1 (com.apple.akd/1.0)>"
                            .to_string(),
                    user_agent: "akd/1.0 CFNetwork/3896.200.61 Darwin/27.2.0".to_string(),
                }))
                .set_url(&anisette_url),
        )
        .login(password, Box::new(tfa_closure))
        .await?;

    debug!("Logged in");

    let dev_session = DeveloperSession::from_account(&mut account).await?;

    debug!("Created developer session");

    let max_certs_callback: MaxCertsCallbackBox =
        Box::new(move |certs: Vec<DevelopmentCertificate>| {
            let window_clone = window.clone();
            Box::pin(async move {
                let Some(window_clone) = window_clone else {
                    return Ok(None);
                };
                let cert_infos: Vec<CertificateInfo> = certs
                    .iter()
                    .map(|cert| CertificateInfo {
                        name: cert.name.clone(),
                        certificate_id: cert.certificate_id.clone(),
                        serial_number: cert.serial_number.clone(),
                        machine_name: cert.machine_name.clone(),
                        machine_id: cert.machine_id.clone(),
                    })
                    .collect();
                window_clone.emit("max-certs-reached", cert_infos)?;

                let (tx, rx) = std::sync::mpsc::channel::<Option<Vec<String>>>();
                let handler_id = window_clone.listen("max-certs-response", move |event| {
                    let certs = event.payload();
                    let certs = serde_json::from_str::<Option<Vec<String>>>(certs).unwrap_or(None);
                    let _ = tx.send(certs);
                });

                let result = rx.recv_timeout(Duration::from_secs(300));
                window_clone.unlisten(handler_id);
                Ok(result?)
            })
        });

    // TODO: Team Selection

    let sideloader = SideloaderBuilder::new(dev_session, email.to_lowercase())
        .machine_name(crate::migrate::machine_name_from_store(app, email).into())
        .storage(create_sideloading_storage(app)?)
        .extensions_behavior(ExtensionsBehaviorSelection::Fixed(
            ExtensionsBehavior::ReuseMain,
        ))
        .max_certs_behavior(MaxCertsBehavior::Prompt(max_certs_callback))
        .build();

    debug!("Built sideloader");

    Ok(sideloader)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CertificateInfo {
    pub name: Option<String>,
    pub certificate_id: Option<String>,
    pub serial_number: Option<String>,
    pub machine_name: Option<String>,
    pub machine_id: Option<String>,
}

#[tauri::command]
pub async fn get_certificates(
    sideloader_state: State<'_, SideloaderMutex>,
) -> Result<Vec<CertificateInfo>, AppError> {
    let mut sideloader = SideloaderGuard::take(&sideloader_state)?;

    let team = sideloader.get_mut().get_team().await?;
    let dev_session = sideloader.get_mut().get_dev_session();

    let certificates = dev_session.list_all_development_certs(&team, None).await?;

    Ok(certificates
        .into_iter()
        .map(|cert| CertificateInfo {
            name: cert.name,
            certificate_id: cert.certificate_id,
            serial_number: cert.serial_number,
            machine_name: cert.machine_name,
            machine_id: cert.machine_id,
        })
        .collect())
}

#[tauri::command]
pub async fn revoke_certificate(
    serial_number: String,
    sideloader_state: State<'_, SideloaderMutex>,
) -> Result<(), AppError> {
    let mut sideloader = SideloaderGuard::take(&sideloader_state)?;

    let team = sideloader.get_mut().get_team().await?;
    let dev_session = sideloader.get_mut().get_dev_session();

    dev_session
        .revoke_development_cert(&team, &serial_number, None)
        .await?;

    Ok(())
}

#[tauri::command]
pub async fn list_app_ids(
    sideloader_state: State<'_, SideloaderMutex>,
) -> Result<ListAppIdsResponse, AppError> {
    let mut sideloader = SideloaderGuard::take(&sideloader_state)?;

    let team = sideloader.get_mut().get_team().await?;
    let dev_session = sideloader.get_mut().get_dev_session();

    let response = dev_session.list_app_ids(&team, None).await?;

    Ok(response.clone())
}

#[tauri::command]
pub async fn delete_app_id(
    app_id_id: String,
    sideloader_state: State<'_, SideloaderMutex>,
) -> Result<(), AppError> {
    let mut sideloader = SideloaderGuard::take(&sideloader_state)?;

    let team = sideloader.get_mut().get_team().await?;
    let dev_session = sideloader.get_mut().get_dev_session();

    dev_session.delete_app_id(&team, &app_id_id, None).await?;

    Ok(())
}
