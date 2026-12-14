//! Offers to reuse the sign-in an existing iloader install left on this PC.
//! Read-only towards iloader: its keyring entries and files are never changed.
//! Only keys missing on our side are copied.

use isideload::{
    anisette::remote_v3::ANISETTE_STATE_KEY,
    util::{keyring_storage::KeyringStorage, storage::SideloadingStorage},
};
use keyring::Entry;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Listener, Manager, Window};
use tauri_plugin_store::StoreExt;

use crate::{error::AppError, secure_storage::create_sideloading_storage};

/// Keyring service iloader keeps its passwords and signing data under.
const UPSTREAM_SERVICE: &str = "iloader";
/// iloader's app data folder (its Tauri identifier); it keeps `data.json` here.
const UPSTREAM_DATA_DIR: &str = "me.nabdev.iloader";

/// Machine name iloader gave its Apple certificate. isideload only reuses a
/// certificate whose machine name matches, so imported accounts keep this one.
pub const LEGACY_MACHINE_NAME: &str = "iloader";
/// Store key (in `data.json`) listing lowercase emails imported from there.
pub const LEGACY_STORE_KEY: &str = "migrate.legacyMachineFor";

/// Machine name to request/match the certificate with for this account.
pub fn machine_name_for(email: &str, legacy_for: &[String]) -> &'static str {
    let email = email.to_lowercase();
    if legacy_for.iter().any(|e| e.to_lowercase() == email) {
        LEGACY_MACHINE_NAME
    } else {
        crate::brand::MACHINE_NAME
    }
}

/// Machine name for an account, read from the store.
pub fn machine_name_from_store(app: &AppHandle, email: &str) -> &'static str {
    let list: Vec<String> = app
        .store("data.json")
        .ok()
        .and_then(|s| s.get(LEGACY_STORE_KEY))
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect();
    machine_name_for(email, &list)
}

/// Store key listing emails whose sign-in offer was declined.
pub const DECLINED_STORE_KEY: &str = "migrate.declinedFor";

/// Pure decision: offer to reuse iloader's signing key at sign-in?
pub fn should_offer(
    theirs_has_key: bool,
    ours_has_key: bool,
    email: &str,
    legacy_for: &[String],
    declined: &[String],
) -> bool {
    let email = email.to_lowercase();
    let listed = |l: &[String]| l.iter().any(|e| e.to_lowercase() == email);
    theirs_has_key && !ours_has_key && !listed(legacy_for) && !listed(declined)
}

fn store_list(app: &AppHandle, key: &str) -> Vec<String> {
    app.store("data.json")
        .ok()
        .and_then(|s| s.get(key))
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect()
}

fn add_to_store_list(app: &AppHandle, key: &str, email: &str) -> Result<(), AppError> {
    let store = app
        .store("data.json")
        .map_err(|e| AppError::Misc(format!("Failed to get store: {:?}", e)))?;
    let mut list = store
        .get(key)
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    let value = Value::String(email.to_lowercase());
    if !list.contains(&value) {
        list.push(value);
    }
    store.set(key, Value::Array(list));
    Ok(())
}

fn offer_pending(app: &AppHandle, email: &str) -> bool {
    let key = &keys_to_copy(email)[0];
    let theirs = KeyringStorage::new(UPSTREAM_SERVICE.to_string())
        .retrieve_data(key)
        .map(|v| v.is_some())
        .unwrap_or(false);
    if !theirs {
        return false;
    }
    let ours = create_sideloading_storage(app)
        .map_err(|_| ())
        .and_then(|s| s.retrieve_data(key).map(|v| v.is_some()).map_err(|_| ()))
        .unwrap_or(true);
    should_offer(
        theirs,
        ours,
        email,
        &store_list(app, LEGACY_STORE_KEY),
        &store_list(app, DECLINED_STORE_KEY),
    )
}

/// At an interactive sign-in: when iloader left a signing key for this Apple ID
/// and we have none, ask the user (event round trip) and wait. Reuse copies the
/// key and anisette state and marks the account for the legacy machine name;
/// Start fresh remembers the decline. A timeout counts as Start fresh. Never
/// fails the login.
pub async fn ask_at_signin(app: &AppHandle, window: &Window, email: &str) {
    if !offer_pending(app, email) {
        return;
    }
    if window.emit("migrate-offer", ()).is_err() {
        return;
    }
    let (tx, rx) = std::sync::mpsc::channel::<bool>();
    let handler_id = window.listen("migrate-answer", move |event| {
        let _ = tx.send(event.payload().trim_matches('"') == "reuse");
    });
    let answer = tauri::async_runtime::spawn_blocking(move || {
        rx.recv_timeout(Duration::from_secs(120)).ok()
    })
    .await
    .ok()
    .flatten();
    window.unlisten(handler_id);
    match answer {
        Some(true) => {
            let from = KeyringStorage::new(UPSTREAM_SERVICE.to_string());
            let copied = create_sideloading_storage(app)
                .and_then(|to| migrate(&from, to.as_ref(), &keys_to_copy(email)));
            if copied.is_ok() {
                let _ = add_to_store_list(app, LEGACY_STORE_KEY, email);
            }
        }
        Some(false) => {
            let _ = add_to_store_list(app, DECLINED_STORE_KEY, email);
        }
        None => {}
    }
}

/// Only emails that were really found may be imported.
fn check_importable(email: &str, found: &[String]) -> Result<(), AppError> {
    if found.iter().any(|e| e == email) {
        Ok(())
    } else {
        Err(AppError::Misc("That sign-in wasn't found.".into()))
    }
}

/// The `SideloadingStorage` keys of one account's signing identity (the
/// private key isideload files under the SHA-256 of the lowercase email) and
/// the shared anisette state.
pub fn keys_to_copy(email: &str) -> Vec<String> {
    let hash = hex::encode(Sha256::digest(email.to_lowercase().as_bytes()));
    vec![format!("{hash}/key"), ANISETTE_STATE_KEY.to_string()]
}

/// Copies the listed keys that `to` does not have yet. Never writes to or
/// deletes from `from`. Returns how many keys were copied.
pub fn migrate(
    from: &dyn SideloadingStorage,
    to: &dyn SideloadingStorage,
    keys: &[String],
) -> Result<usize, AppError> {
    let mut copied = 0;
    for key in keys {
        if to.retrieve_data(key)?.is_some() {
            continue;
        }
        if let Some(value) = from.retrieve_data(key)? {
            to.store_data(key, &value)?;
            copied += 1;
        }
    }
    Ok(copied)
}

/// Emails listed in iloader's `data.json` (`ids`).
fn emails_from_store_json(json: &str) -> Vec<String> {
    let Ok(value) = serde_json::from_str::<Value>(json) else {
        return Vec::new();
    };
    value
        .get("ids")
        .and_then(|v| v.as_array())
        .map(|ids| {
            ids.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn upstream_store_path(app: &AppHandle) -> Option<PathBuf> {
    Some(
        app.path()
            .data_dir()
            .ok()?
            .join(UPSTREAM_DATA_DIR)
            .join("data.json"),
    )
}

fn found_emails(app: &AppHandle) -> Vec<String> {
    let Some(path) = upstream_store_path(app) else {
        return Vec::new();
    };
    let Ok(json) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    emails_from_store_json(&json)
        .into_iter()
        .filter(|email| {
            Entry::new(UPSTREAM_SERVICE, email)
                .and_then(|e| e.get_password())
                .is_ok()
        })
        .collect()
}

/// Emails of saved iloader sign-ins that still have a password in Credential
/// Manager. Empty when iloader isn't installed.
#[tauri::command]
pub fn existing_signin_found(app: AppHandle) -> Vec<String> {
    found_emails(&app)
}

/// Copies one iloader account into ours: the password (only if we have none),
/// the signing key and anisette state (only the missing ones), and the saved
/// Apple ID entry. Returns how many signing keys were copied.
#[tauri::command]
pub fn import_existing_signin(app: AppHandle, email: String) -> Result<usize, AppError> {
    check_importable(&email, &found_emails(&app))?;

    let keyring_err = |msg: &str, e: keyring::Error| {
        AppError::KeyringWithMessage(msg.to_string(), e.to_string())
    };
    let theirs = Entry::new(UPSTREAM_SERVICE, &email)
        .map_err(|e| keyring_err("Failed to open the saved sign-in", e))?;
    let ours = Entry::new(crate::brand::KEYRING_SERVICE, &email)
        .map_err(|e| keyring_err("Failed to create entry for credentials", e))?;
    if ours.get_password().is_err() {
        let password = theirs
            .get_password()
            .map_err(|e| keyring_err("Failed to get credentials", e))?;
        ours.set_password(&password)
            .map_err(|e| keyring_err("Failed to save credentials", e))?;
    }

    let from = KeyringStorage::new(UPSTREAM_SERVICE.to_string());
    let to = create_sideloading_storage(&app)?;
    let copied = migrate(&from, to.as_ref(), &keys_to_copy(&email))?;

    let store = app
        .store("data.json")
        .map_err(|e| AppError::Misc(format!("Failed to get store: {:?}", e)))?;
    let mut ids = store
        .get("ids")
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    let lower = Value::String(email.to_lowercase());
    let value = Value::String(email);
    if !ids.contains(&value) {
        ids.push(value);
    }
    store.set("ids", Value::Array(ids));

    let mut legacy = store
        .get(LEGACY_STORE_KEY)
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    if !legacy.contains(&lower) {
        legacy.push(lower);
    }
    store.set(LEGACY_STORE_KEY, Value::Array(legacy));
    Ok(copied)
}

#[cfg(test)]
mod tests {
    use super::*;
    use isideload::util::storage::InMemoryStorage;

    fn keys() -> Vec<String> {
        keys_to_copy("a@b.com")
    }

    #[test]
    fn migrate_copies_missing_keys() {
        let from = InMemoryStorage::new();
        let to = InMemoryStorage::new();
        for k in keys() {
            from.store_data(&k, b"secret").unwrap();
        }
        assert_eq!(migrate(&from, &to, &keys()).unwrap(), 2);
        for k in keys() {
            assert_eq!(to.retrieve_data(&k).unwrap().unwrap(), b"secret");
        }
    }

    #[test]
    fn migrate_keeps_existing_keys() {
        let from = InMemoryStorage::new();
        let to = InMemoryStorage::new();
        let ks = keys();
        from.store_data(&ks[0], b"old").unwrap();
        from.store_data(&ks[1], b"state").unwrap();
        to.store_data(&ks[0], b"mine").unwrap();
        assert_eq!(migrate(&from, &to, &ks).unwrap(), 1);
        assert_eq!(to.retrieve_data(&ks[0]).unwrap().unwrap(), b"mine");
        assert_eq!(to.retrieve_data(&ks[1]).unwrap().unwrap(), b"state");
    }

    #[test]
    fn migrate_never_deletes_source() {
        let from = InMemoryStorage::new();
        let to = InMemoryStorage::new();
        for k in keys() {
            from.store_data(&k, b"secret").unwrap();
        }
        migrate(&from, &to, &keys()).unwrap();
        for k in keys() {
            assert_eq!(from.retrieve_data(&k).unwrap().unwrap(), b"secret");
        }
    }

    #[test]
    fn keys_cover_identity_and_anisette_state() {
        let ks = keys_to_copy("A@B.com");
        assert_eq!(ks, keys_to_copy("a@b.com"));
        assert!(ks[0].ends_with("/key") && ks[0].len() == 64 + 4);
        assert!(ks.contains(&ANISETTE_STATE_KEY.to_string()));
    }

    #[test]
    fn machine_name_uses_legacy_for_imported() {
        let list = vec!["a@b.com".to_string()];
        assert_eq!(machine_name_for("A@B.com", &list), LEGACY_MACHINE_NAME);
    }

    #[test]
    fn machine_name_default_otherwise() {
        let list = vec!["a@b.com".to_string()];
        assert_eq!(machine_name_for("c@d.com", &list), crate::brand::MACHINE_NAME);
        assert_eq!(machine_name_for("a@b.com", &[]), crate::brand::MACHINE_NAME);
    }

    #[test]
    fn import_rejects_email_not_in_list() {
        let found = vec!["a@b.com".to_string()];
        assert!(check_importable("a@b.com", &found).is_ok());
        assert!(check_importable("x@y.com", &found).is_err());
        assert!(check_importable("a@b.com", &[]).is_err());
    }

    #[test]
    fn offer_when_iloader_key_and_none_ours() {
        assert!(should_offer(true, false, "A@b.com", &[], &[]));
    }

    #[test]
    fn no_offer_when_declined_or_already_imported() {
        let l = vec!["a@b.com".to_string()];
        assert!(!should_offer(true, false, "A@b.com", &l, &[]));
        assert!(!should_offer(true, false, "A@b.com", &[], &l));
        assert!(!should_offer(true, true, "a@b.com", &[], &[]));
        assert!(!should_offer(false, false, "a@b.com", &[], &[]));
    }

    #[test]
    fn reads_emails_from_store_json() {
        assert_eq!(
            emails_from_store_json(r#"{"ids":["a@b.com","c@d.com",3]}"#),
            vec!["a@b.com", "c@d.com"]
        );
        assert!(emails_from_store_json("not json").is_empty());
        assert!(emails_from_store_json("{}").is_empty());
    }
}
